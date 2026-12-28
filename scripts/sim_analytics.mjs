#!/usr/bin/env node
// Deterministic simulation analytics / calibration report generator (T63).
//
// Consumes `importer harness --json` reports (or bounded fixture files with the
// same required subset), validates the schema, compares scenarios, and emits a
// stable canonical JSON report. No network/production access; built-in Node
// modules only.
//
// Usage:
//   node scripts/sim_analytics.mjs --input REPORT.json [--input REPORT.json ...]
//        [--strict] [--output REPORT.json]
//
// Exit codes: 0 report written; 1 invalid input/hard invariance failure or
// strict calibration warning; 2 CLI usage error.

import { createHash } from "node:crypto";
import { readFileSync, writeFileSync } from "node:fs";
import { basename } from "node:path";

const SCHEMA = "sim_analytics.v1";
const WEALTH_GINI_MAX_BPS = 9500;
const WEALTH_TOP1_MAX_BPS = 8000;
const WEALTH_TOP10_MAX_BPS = 9500;
const INFLATION_DAILY_MAX_BPS = 1000;

class InputError extends Error {}

function parseArgs(argv) {
  const opts = { inputs: [], output: null, strict: false };
  for (let i = 0; i < argv.length; i += 1) {
    const arg = argv[i];
    if (arg === "--help" || arg === "-h") {
      opts.help = true;
    } else if (arg === "--strict") {
      opts.strict = true;
    } else if (arg === "--input") {
      if (i + 1 >= argv.length) throw new InputError("--input requires a value");
      opts.inputs.push(argv[++i]);
    } else if (arg.startsWith("--input=")) {
      opts.inputs.push(arg.slice("--input=".length));
    } else if (arg === "--output") {
      if (i + 1 >= argv.length) throw new InputError("--output requires a value");
      opts.output = argv[++i];
    } else if (arg.startsWith("--output=")) {
      opts.output = arg.slice("--output=".length);
    } else {
      throw new InputError(`unknown option: ${arg}`);
    }
  }
  if (opts.help) return opts;
  if (opts.inputs.length === 0) throw new InputError("at least one --input is required");
  return opts;
}

function compareStrings(a, b) {
  // Code-point comparison independent of locale/platform collation.
  return a < b ? -1 : a > b ? 1 : 0;
}

function isObject(value) {
  return value !== null && typeof value === "object" && !Array.isArray(value);
}

function requireObject(value, path) {
  if (!isObject(value)) throw new InputError(`${path} must be an object`);
  return value;
}

function requireArray(value, path) {
  if (!Array.isArray(value)) throw new InputError(`${path} must be an array`);
  return value;
}

function requireString(value, path) {
  if (typeof value !== "string" || value.trim() === "") {
    throw new InputError(`${path} must be a non-empty string`);
  }
  return value;
}

function requireBool(value, path) {
  if (typeof value !== "boolean") throw new InputError(`${path} must be a boolean`);
  return value;
}

function requireInt(value, path, { min = null } = {}) {
  if (typeof value !== "number" || !Number.isSafeInteger(value)) {
    throw new InputError(`${path} must be a safe integer`);
  }
  if (min !== null && value < min) {
    throw new InputError(`${path} must be >= ${min}`);
  }
  return value;
}

function requireNumber(value, path, { min = null } = {}) {
  if (typeof value !== "number" || !Number.isFinite(value)) {
    throw new InputError(`${path} must be a finite number`);
  }
  if (min !== null && value < min) {
    throw new InputError(`${path} must be >= ${min}`);
  }
  return value;
}

function validateNumberMap(value, path) {
  const obj = requireObject(value, path);
  const result = {};
  for (const key of Object.keys(obj).sort()) {
    if (key === "") throw new InputError(`${path} contains an empty key`);
    result[key] = requireInt(obj[key], `${path}.${key}`, { min: 0 });
  }
  return result;
}

function validateAgent(agent, path) {
  const obj = requireObject(agent, path);
  const deep = requireObject(obj.deep, `${path}.deep`);
  const normalized = {
    difficulty: requireString(obj.difficulty, `${path}.difficulty`),
    ticks: requireInt(obj.ticks, `${path}.ticks`, { min: 0 }),
    realized_profit_cents: requireInt(obj.realized_profit_cents, `${path}.realized_profit_cents`),
    net_worth_cents: requireInt(obj.net_worth_cents, `${path}.net_worth_cents`),
    bot_active: requireInt(obj.bot_active, `${path}.bot_active`, { min: 0 }),
    bot_actions: requireInt(obj.bot_actions, `${path}.bot_actions`, { min: 0 }),
    quiet_share_bps: requireInt(obj.quiet_share_bps, `${path}.quiet_share_bps`),
    inflation_supply_growth_bps: requireInt(
      obj.inflation_supply_growth_bps,
      `${path}.inflation_supply_growth_bps`,
    ),
    snapshot_compressed_bytes: requireInt(
      obj.snapshot_compressed_bytes,
      `${path}.snapshot_compressed_bytes`,
      { min: 0 },
    ),
    tape_fills_total: requireInt(obj.tape_fills_total, `${path}.tape_fills_total`, { min: 0 }),
    population_bands: validateNumberMap(obj.population_bands, `${path}.population_bands`),
    venue_fills: validateNumberMap(obj.venue_fills, `${path}.venue_fills`),
    venue_volume_cents: validateNumberMap(obj.venue_volume_cents, `${path}.venue_volume_cents`),
    deep: {
      scenario: typeof deep.scenario === "string" ? deep.scenario : normalizedDifficulty(obj, path),
      cash_conservation_residual_cents: requireInt(
        deep.cash_conservation_residual_cents,
        `${path}.deep.cash_conservation_residual_cents`,
      ),
      supply_total_cents: requireInt(deep.supply_total_cents, `${path}.deep.supply_total_cents`, {
        min: 0,
      }),
      external_net_inflow_cents: requireInt(
        deep.external_net_inflow_cents,
        `${path}.deep.external_net_inflow_cents`,
      ),
      house_fees_cents: requireInt(deep.house_fees_cents, `${path}.deep.house_fees_cents`, {
        min: 0,
      }),
      snapshot_compressed_bytes: requireInt(
        deep.snapshot_compressed_bytes,
        `${path}.deep.snapshot_compressed_bytes`,
        { min: 0 },
      ),
      snapshot_uncompressed_bytes: requireInt(
        deep.snapshot_uncompressed_bytes,
        `${path}.deep.snapshot_uncompressed_bytes`,
        { min: 0 },
      ),
      snapshot_roundtrip_equal: requireBool(
        deep.snapshot_roundtrip_equal,
        `${path}.deep.snapshot_roundtrip_equal`,
      ),
      deadline_ticks: requireInt(deep.deadline_ticks, `${path}.deep.deadline_ticks`, { min: 0 }),
      deadline_stage_runs: requireInt(deep.deadline_stage_runs, `${path}.deep.deadline_stage_runs`, {
        min: 0,
      }),
      deadline_late_skips: requireInt(deep.deadline_late_skips, `${path}.deep.deadline_late_skips`, {
        min: 0,
      }),
      deadline_missed_stage_ticks: requireInt(
        deep.deadline_missed_stage_ticks,
        `${path}.deep.deadline_missed_stage_ticks`,
        { min: 0 },
      ),
      tape_entries: requireInt(deep.tape_entries, `${path}.deep.tape_entries`, { min: 0 }),
      ledger_entries: requireInt(deep.ledger_entries, `${path}.deep.ledger_entries`, { min: 0 }),
      archived_agents: requireInt(deep.archived_agents, `${path}.deep.archived_agents`, { min: 0 }),
      frozen_agents: requireInt(deep.frozen_agents, `${path}.deep.frozen_agents`, { min: 0 }),
      wealth_participants: requireInt(deep.wealth_participants, `${path}.deep.wealth_participants`, {
        min: 0,
      }),
      wealth_gini_bps: requireInt(deep.wealth_gini_bps, `${path}.deep.wealth_gini_bps`),
      wealth_top_1_share_bps: requireInt(
        deep.wealth_top_1_share_bps,
        `${path}.deep.wealth_top_1_share_bps`,
      ),
      wealth_top_10_share_bps: requireInt(
        deep.wealth_top_10_share_bps,
        `${path}.deep.wealth_top_10_share_bps`,
      ),
      wealth_total_net_worth_cents: requireInt(
        deep.wealth_total_net_worth_cents,
        `${path}.deep.wealth_total_net_worth_cents`,
      ),
    },
  };
  return normalized;
}

function normalizedDifficulty(obj, path) {
  return requireString(obj.difficulty, `${path}.difficulty`);
}

function validateInvariantMatrix(value, path) {
  const matrix = requireObject(value, path);
  const keys = Object.keys(matrix).sort();
  if (keys.length === 0) throw new InputError(`${path} must not be empty`);
  const result = {};
  for (const key of keys) {
    const entry = requireObject(matrix[key], `${path}.${key}`);
    result[key] = {
      category: typeof entry.category === "string" ? entry.category : "",
      passed: requireBool(entry.passed, `${path}.${key}.passed`),
      failures: requireInt(entry.failures, `${path}.${key}.failures`, { min: 0 }),
      runs: requireInt(entry.runs, `${path}.${key}.runs`, { min: 0 }),
      samples: requireInt(entry.samples, `${path}.${key}.samples`, { min: 0 }),
    };
  }
  return result;
}

function validateReport(raw, label) {
  const obj = requireObject(raw, `${label} report`);
  const seed = requireInt(obj.seed, `${label}.seed`, { min: 0 });
  const days = requireInt(obj.days, `${label}.days`, { min: 1 });
  if (days > 90) throw new InputError(`${label}.days must be <= 90`);
  const long = requireBool(obj.long, `${label}.long`);
  const totalMs = requireNumber(obj.total_ms, `${label}.total_ms`, { min: 0 });
  const agentsRaw = requireArray(obj.agents, `${label}.agents`);
  if (agentsRaw.length === 0) throw new InputError(`${label}.agents must not be empty`);
  const agents = agentsRaw.map((agent, index) =>
    validateAgent(agent, `${label}.agents[${index}]`),
  );
  const seenDifficulties = new Set();
  for (const agent of agents) {
    if (seenDifficulties.has(agent.difficulty)) {
      throw new InputError(`${label}.agents has duplicate difficulty ${agent.difficulty}`);
    }
    seenDifficulties.add(agent.difficulty);
  }
  agents.sort((a, b) => compareStrings(a.difficulty, b.difficulty));
  const invariantMatrix = validateInvariantMatrix(obj.invariant_matrix, `${label}.invariant_matrix`);
  return { seed, days, long, total_ms: totalMs, agents, invariantMatrix };
}

function sum(values) {
  return values.reduce((acc, value) => acc + value, 0);
}

function maxOrZero(values) {
  if (values.length === 0) return 0;
  return Math.max(...values);
}

function buildScenario(label, inputPath, rawBytes, parsed) {
  const failedInvariants = Object.entries(parsed.invariantMatrix)
    .filter(([, entry]) => !entry.passed || entry.failures > 0)
    .map(([key]) => key);
  const invariantOk = failedInvariants.length === 0;
  const cashOk = parsed.agents.every(
    (agent) => agent.deep.cash_conservation_residual_cents === 0,
  );
  const deadlineClean = parsed.agents.every(
    (agent) =>
      agent.deep.deadline_late_skips === 0 && agent.deep.deadline_missed_stage_ticks === 0,
  );
  const inflationBoundBps = parsed.days * INFLATION_DAILY_MAX_BPS;
  const inflationAbsList = parsed.agents.map((agent) =>
    Math.abs(agent.inflation_supply_growth_bps),
  );
  const inflationAbsMax = maxOrZero(inflationAbsList);
  const giniMax = maxOrZero(parsed.agents.map((agent) => agent.deep.wealth_gini_bps));
  const top1Max = maxOrZero(parsed.agents.map((agent) => agent.deep.wealth_top_1_share_bps));
  const top10Max = maxOrZero(parsed.agents.map((agent) => agent.deep.wealth_top_10_share_bps));
  const participantsMin = parsed.agents.length
    ? Math.min(...parsed.agents.map((agent) => agent.deep.wealth_participants))
    : 0;
  const snapshotRoundtripOk = parsed.agents.every(
    (agent) => agent.deep.snapshot_roundtrip_equal,
  );
  const activityOk =
    parsed.agents.every((agent) => agent.bot_active > 0 && agent.bot_actions > 0) &&
    sum(parsed.agents.map((agent) => agent.tape_fills_total)) > 0;
  const populationOk = parsed.agents.every(
    (agent) => sum(Object.values(agent.population_bands)) > 0,
  );
  const calibration = {
    cash_conservation_ok: cashOk,
    deadline_clean: deadlineClean,
    invariants_ok: invariantOk,
    snapshot_roundtrip_ok: snapshotRoundtripOk,
    activity_ok: activityOk,
    population_ok: populationOk,
    participants_ok: participantsMin > 0,
    wealth_gini_ok: giniMax <= WEALTH_GINI_MAX_BPS,
    wealth_gini_bps_max: giniMax,
    wealth_gini_bound_bps: WEALTH_GINI_MAX_BPS,
    wealth_top_1_share_ok: top1Max <= WEALTH_TOP1_MAX_BPS,
    wealth_top_1_share_bps_max: top1Max,
    wealth_top_1_share_bound_bps: WEALTH_TOP1_MAX_BPS,
    wealth_top_10_share_ok: top10Max <= WEALTH_TOP10_MAX_BPS,
    wealth_top_10_share_bps_max: top10Max,
    wealth_top_10_share_bound_bps: WEALTH_TOP10_MAX_BPS,
    inflation_ok: inflationAbsMax <= inflationBoundBps,
    inflation_bps_max_abs: inflationAbsMax,
    inflation_bound_bps: inflationBoundBps,
    wealth_participants_min: participantsMin,
  };
  const checks = [
    "cash_conservation_ok",
    "deadline_clean",
    "invariants_ok",
    "snapshot_roundtrip_ok",
    "activity_ok",
    "population_ok",
    "participants_ok",
    "wealth_gini_ok",
    "wealth_top_1_share_ok",
    "wealth_top_10_share_ok",
    "inflation_ok",
  ];
  calibration.status = checks.every((key) => calibration[key] === true) ? "pass" : "warn";

  const venueFills = {};
  const venueVolume = {};
  for (const agent of parsed.agents) {
    for (const [venue, fills] of Object.entries(agent.venue_fills)) {
      venueFills[venue] = (venueFills[venue] || 0) + fills;
    }
    for (const [venue, volume] of Object.entries(agent.venue_volume_cents)) {
      venueVolume[venue] = (venueVolume[venue] || 0) + volume;
    }
  }
  const sortedVenueFills = {};
  for (const venue of Object.keys(venueFills).sort()) sortedVenueFills[venue] = venueFills[venue];
  const sortedVenueVolume = {};
  for (const venue of Object.keys(venueVolume).sort()) sortedVenueVolume[venue] = venueVolume[venue];
  const activityDistribution = Object.keys(sortedVenueFills).map((venue) => ({
    venue,
    fills: sortedVenueFills[venue],
    volume_cents: sortedVenueVolume[venue] || 0,
  }));
  const wealthDistribution = parsed.agents
    .map((agent) => ({
      difficulty: agent.difficulty,
      net_worth_cents: agent.net_worth_cents,
      realized_profit_cents: agent.realized_profit_cents,
      wealth_participants: agent.deep.wealth_participants,
      wealth_gini_bps: agent.deep.wealth_gini_bps,
      wealth_top_1_share_bps: agent.deep.wealth_top_1_share_bps,
      wealth_top_10_share_bps: agent.deep.wealth_top_10_share_bps,
      wealth_total_net_worth_cents: agent.deep.wealth_total_net_worth_cents,
    }))
    .sort(
      (a, b) =>
        b.net_worth_cents - a.net_worth_cents ||
        compareStrings(a.difficulty, b.difficulty),
    );

  const totals = {
    total_net_worth_cents_max: maxOrZero(parsed.agents.map((agent) => agent.net_worth_cents)),
    realized_profit_cents_sum: sum(parsed.agents.map((agent) => agent.realized_profit_cents)),
    bot_actions_total: sum(parsed.agents.map((agent) => agent.bot_actions)),
    tape_fills_total: sum(parsed.agents.map((agent) => agent.tape_fills_total)),
    volume_cents_total: sum(Object.values(sortedVenueVolume)),
    max_gini_bps: giniMax,
    max_top_1_share_bps: top1Max,
    max_top_10_share_bps: top10Max,
    max_abs_inflation_bps: inflationAbsMax,
    snapshot_compressed_bytes_max: maxOrZero(
      parsed.agents.map((agent) => agent.snapshot_compressed_bytes),
    ),
  };

  return {
    label,
    input: basename(inputPath),
    input_sha256: createHash("sha256").update(rawBytes).digest("hex"),
    seed: parsed.seed,
    days: parsed.days,
    long: parsed.long,
    total_ms: parsed.total_ms,
    total_ticks: sum(parsed.agents.map((agent) => agent.ticks)),
    invariant_ok: invariantOk,
    failed_invariants: failedInvariants,
    calibration,
    totals,
    agents: parsed.agents.map((agent) => ({
      difficulty: agent.difficulty,
      ticks: agent.ticks,
      realized_profit_cents: agent.realized_profit_cents,
      net_worth_cents: agent.net_worth_cents,
      bot_active: agent.bot_active,
      bot_actions: agent.bot_actions,
      quiet_share_bps: agent.quiet_share_bps,
      inflation_supply_growth_bps: agent.inflation_supply_growth_bps,
      snapshot_compressed_bytes: agent.snapshot_compressed_bytes,
      tape_fills_total: agent.tape_fills_total,
      population_bands: agent.population_bands,
      venue_fills: agent.venue_fills,
      venue_volume_cents: agent.venue_volume_cents,
      deep: {
        cash_conservation_residual_cents: agent.deep.cash_conservation_residual_cents,
        supply_total_cents: agent.deep.supply_total_cents,
        external_net_inflow_cents: agent.deep.external_net_inflow_cents,
        house_fees_cents: agent.deep.house_fees_cents,
        snapshot_compressed_bytes: agent.deep.snapshot_compressed_bytes,
        snapshot_uncompressed_bytes: agent.deep.snapshot_uncompressed_bytes,
        snapshot_roundtrip_equal: agent.deep.snapshot_roundtrip_equal,
        deadline_ticks: agent.deep.deadline_ticks,
        deadline_stage_runs: agent.deep.deadline_stage_runs,
        deadline_late_skips: agent.deep.deadline_late_skips,
        deadline_missed_stage_ticks: agent.deep.deadline_missed_stage_ticks,
        tape_entries: agent.deep.tape_entries,
        ledger_entries: agent.deep.ledger_entries,
        archived_agents: agent.deep.archived_agents,
        frozen_agents: agent.deep.frozen_agents,
        wealth_participants: agent.deep.wealth_participants,
        wealth_gini_bps: agent.deep.wealth_gini_bps,
        wealth_top_1_share_bps: agent.deep.wealth_top_1_share_bps,
        wealth_top_10_share_bps: agent.deep.wealth_top_10_share_bps,
        wealth_total_net_worth_cents: agent.deep.wealth_total_net_worth_cents,
      },
    })),
    wealth_distribution: wealthDistribution,
    activity_distribution: activityDistribution,
    venue_fills: sortedVenueFills,
    venue_volume_cents: sortedVenueVolume,
  };
}

function buildReport(scenarios) {
  const ordered = [...scenarios].sort((a, b) => compareStrings(a.label, b.label));
  const baseline = ordered[0];
  const rows = ordered.map((scenario) => ({
    label: scenario.label,
    baseline_label: baseline.label,
    same_scenario_input:
      scenario.seed === baseline.seed &&
      scenario.long === baseline.long &&
      scenario.days === baseline.days,
    deltas: {
      days: scenario.days - baseline.days,
      total_net_worth_cents_max:
        scenario.totals.total_net_worth_cents_max - baseline.totals.total_net_worth_cents_max,
      realized_profit_cents_sum:
        scenario.totals.realized_profit_cents_sum - baseline.totals.realized_profit_cents_sum,
      bot_actions_total: scenario.totals.bot_actions_total - baseline.totals.bot_actions_total,
      tape_fills_total: scenario.totals.tape_fills_total - baseline.totals.tape_fills_total,
      volume_cents_total: scenario.totals.volume_cents_total - baseline.totals.volume_cents_total,
      max_gini_bps: scenario.totals.max_gini_bps - baseline.totals.max_gini_bps,
      max_top_1_share_bps:
        scenario.totals.max_top_1_share_bps - baseline.totals.max_top_1_share_bps,
      max_top_10_share_bps:
        scenario.totals.max_top_10_share_bps - baseline.totals.max_top_10_share_bps,
      max_abs_inflation_bps:
        scenario.totals.max_abs_inflation_bps - baseline.totals.max_abs_inflation_bps,
    },
  }));
  return {
    schema: SCHEMA,
    generated_by: "scripts/sim_analytics.mjs",
    calibration_bounds: {
      wealth_gini_max_bps: WEALTH_GINI_MAX_BPS,
      wealth_top_1_share_max_bps: WEALTH_TOP1_MAX_BPS,
      wealth_top_10_share_max_bps: WEALTH_TOP10_MAX_BPS,
      inflation_daily_max_bps: INFLATION_DAILY_MAX_BPS,
    },
    scenarios: ordered,
    comparison: {
      baseline_label: baseline.label,
      rows,
    },
  };
}

function main() {
  let opts;
  try {
    opts = parseArgs(process.argv.slice(2));
  } catch (err) {
    console.error(`sim-analytics: ${err.message}`);
    return 2;
  }
  if (opts.help) {
    console.log(
      "Usage: node scripts/sim_analytics.mjs --input REPORT.json [--input REPORT.json ...] [--strict] [--output REPORT.json]",
    );
    return 0;
  }
  const loaded = [];
  const labels = new Set();
  for (const inputPath of opts.inputs) {
    let bytes;
    try {
      bytes = readFileSync(inputPath);
    } catch (err) {
      console.error(`sim-analytics: cannot read input ${inputPath}: ${err.message}`);
      return 1;
    }
    let raw;
    try {
      raw = JSON.parse(bytes.toString("utf8"));
    } catch (err) {
      console.error(`sim-analytics: invalid input JSON ${inputPath}: ${err.message}`);
      return 1;
    }
    const label = basename(inputPath).replace(/\.json$/i, "") || basename(inputPath);
    const key = label.toLowerCase();
    if (labels.has(key)) {
      console.error(`sim-analytics: duplicate input label ${label}`);
      return 1;
    }
    labels.add(key);
    let parsed;
    try {
      parsed = validateReport(raw, label);
    } catch (err) {
      console.error(`sim-analytics: invalid input ${label}: ${err.message}`);
      return 1;
    }
    loaded.push({ label, path: inputPath, bytes, parsed });
  }
  const scenarios = loaded.map((entry) =>
    buildScenario(entry.label, entry.path, entry.bytes, entry.parsed),
  );
  const report = buildReport(scenarios);
  const output = `${JSON.stringify(report, null, 2)}\n`;
  if (opts.output) {
    writeFileSync(opts.output, output);
  } else {
    process.stdout.write(output);
  }

  const hardFailures = [];
  const warnings = [];
  for (const scenario of report.scenarios) {
    if (!scenario.invariant_ok) {
      hardFailures.push(
        `${scenario.label}: invariants failed (${scenario.failed_invariants.join(",")})`,
      );
    }
    if (!scenario.calibration.cash_conservation_ok) {
      hardFailures.push(`${scenario.label}: cash conservation residual`);
    }
    if (!scenario.calibration.deadline_clean) {
      hardFailures.push(`${scenario.label}: deadline late/missed skips`);
    }
    if (scenario.calibration.status !== "pass") {
      warnings.push(`${scenario.label}: calibration status ${scenario.calibration.status}`);
    }
  }
  if (hardFailures.length > 0) {
    for (const failure of hardFailures) console.error(`sim-analytics: hard failure: ${failure}`);
    return 1;
  }
  if (opts.strict && warnings.length > 0) {
    for (const warning of warnings) console.error(`sim-analytics: calibration: ${warning}`);
    return 1;
  }
  if (opts.output) {
    console.error(`sim-analytics: wrote ${report.scenarios.length} scenario(s) to ${opts.output}`);
  }
  return 0;
}

process.exitCode = main();
