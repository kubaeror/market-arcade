#!/usr/bin/env node
// Tests for scripts/sim_analytics.mjs (deterministic fixture report + validation).
import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "../..");
const script = join(root, "scripts/sim_analytics.mjs");
const fixtureDir = join(root, "scripts/fixtures/sim_analytics");
const shortFixture = join(fixtureDir, "short_seed730.json");
const longFixture = join(fixtureDir, "long_seed730.json");
const committedReport = join(fixtureDir, "report.json");

function run(args) {
  return spawnSync(process.execPath, [script, ...args], {
    cwd: root,
    encoding: "utf8",
  });
}

// 1. Fixture run is deterministic, passes strict calibration and matches the
// committed report byte-for-byte.
const first = run(["--input", shortFixture, "--input", longFixture, "--strict"]);
assert.equal(first.status, 0, first.stderr);
const second = run(["--input", shortFixture, "--input", longFixture, "--strict"]);
assert.equal(second.status, 0, second.stderr);
assert.equal(first.stdout, second.stdout, "analytics output must be deterministic");
assert.equal(
  first.stdout,
  readFileSync(committedReport, "utf8"),
  "committed fixture report must match script output",
);
const report = JSON.parse(first.stdout);
assert.equal(report.schema, "sim_analytics.v1");
assert.equal(report.scenarios.length, 2);
assert.deepEqual(
  report.scenarios.map((scenario) => scenario.label),
  ["long_seed730", "short_seed730"],
);
for (const scenario of report.scenarios) {
  assert.equal(scenario.calibration.status, "pass", scenario.label);
  assert.equal(scenario.calibration.participants_ok, true, scenario.label);
  assert.ok(scenario.calibration.wealth_participants_min > 0);
  assert.equal(scenario.invariant_ok, true);
  assert.ok(scenario.input_sha256.length === 64);
  assert.ok(scenario.agents.length === 3);
}
assert.equal(report.comparison.baseline_label, "long_seed730");
assert.equal(report.comparison.rows.length, 2);
assert.ok(
  report.comparison.rows[1].deltas.total_net_worth_cents_max < 0,
  "short scenario vs long baseline delta should reflect lower net worth",
);
console.log("ok - deterministic analytics fixture report and schema");

// 2. Malformed/missing input schema fails non-zero with a clear error.
const temp = mkdtempSync(join(tmpdir(), "vault730-analytics-"));
try {
  const bad = join(temp, "bad.json");
  writeFileSync(bad, JSON.stringify({ seed: "not-a-number", days: 1, agents: [] }));
  const malformed = run(["--input", bad]);
  assert.notEqual(malformed.status, 0);
  assert.match(malformed.stderr, /invalid input/i);
  const missing = run(["--input", join(temp, "missing.json")]);
  assert.notEqual(missing.status, 0);
  assert.match(missing.stderr, /cannot read|not found/i);

  // 3. Calibration warning: high wealth Gini/inflation report is marked warn
  // and --strict exits non-zero while non-strict still emits the report.
  const warnInput = JSON.parse(readFileSync(shortFixture, "utf8"));
  warnInput.agents[0].deep.wealth_gini_bps = 9900;
  warnInput.agents[0].inflation_supply_growth_bps = 50000;
  const warn = join(temp, "warn.json");
  writeFileSync(warn, JSON.stringify(warnInput));
  const nonStrict = run(["--input", warn]);
  assert.equal(nonStrict.status, 0, nonStrict.stderr);
  const warnReport = JSON.parse(nonStrict.stdout);
  assert.equal(warnReport.scenarios[0].calibration.status, "warn");
  assert.equal(warnReport.scenarios[0].calibration.invariants_ok, true);
  assert.equal(warnReport.scenarios[0].calibration.wealth_gini_ok, false);
  assert.equal(warnReport.scenarios[0].calibration.inflation_ok, false);
  const strict = run(["--input", warn, "--strict"]);
  assert.notEqual(strict.status, 0);
  assert.match(strict.stderr, /calibration/i);

  // 3b. Zero wealth participants is a calibration warning and --strict fails.
  const zeroParticipantsInput = JSON.parse(readFileSync(shortFixture, "utf8"));
  for (const agent of zeroParticipantsInput.agents) {
    agent.deep.wealth_participants = 0;
  }
  const zeroParticipants = join(temp, "zero-participants.json");
  writeFileSync(zeroParticipants, JSON.stringify(zeroParticipantsInput));
  const zeroNonStrict = run(["--input", zeroParticipants]);
  assert.equal(zeroNonStrict.status, 0, zeroNonStrict.stderr);
  const zeroReport = JSON.parse(zeroNonStrict.stdout);
  assert.equal(zeroReport.scenarios[0].calibration.participants_ok, false);
  assert.equal(zeroReport.scenarios[0].calibration.status, "warn");
  const zeroStrict = run(["--input", zeroParticipants, "--strict"]);
  assert.notEqual(zeroStrict.status, 0);
  assert.match(zeroStrict.stderr, /calibration/i);

  // 4. Hard invariant failure always exits non-zero (even non-strict).
  const broken = JSON.parse(readFileSync(shortFixture, "utf8"));
  broken.invariant_matrix.money_conservation.passed = false;
  broken.invariant_matrix.money_conservation.failures = 1;
  const brokenPath = join(temp, "broken.json");
  writeFileSync(brokenPath, JSON.stringify(broken));
  const hard = run(["--input", brokenPath]);
  assert.notEqual(hard.status, 0);
  assert.match(hard.stderr, /invariant/i);

  // 5. --output writes the same deterministic report to a file.
  const outPath = join(temp, "report.json");
  const outRun = run([
    "--input",
    shortFixture,
    "--input",
    longFixture,
    "--strict",
    "--output",
    outPath,
  ]);
  assert.equal(outRun.status, 0, outRun.stderr);
  assert.equal(readFileSync(outPath, "utf8"), first.stdout);
} finally {
  rmSync(temp, { recursive: true, force: true });
}
console.log("ok - malformed input, calibration warning, hard failure and --output");
console.log("sim analytics tests passed");
