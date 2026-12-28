//! Offline config-gated scenario CLI helper (Task T52).
//!
//! Reads a strict scenario batch JSON file, loads the local catalog/content,
//! runs isolated deterministic engine worlds (never touching any database or
//! live server state) and prints JSON metrics or capped/redacted telemetry.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::Context;
use domain::content::{CONTENT_FILES, ContentBundle, parse_content};
use engine::scenario::{
    ScenarioError, TELEMETRY_FORMAT_VERSION, TELEMETRY_REDACTION, parse_scenario_batch_json,
    run_scenarios,
};
use serde_json::{Value, json};

fn load_domain_content(data_dir: &Path) -> anyhow::Result<ContentBundle> {
    let content_dir = data_dir.join("content");
    let mut documents = BTreeMap::new();
    for stem in CONTENT_FILES {
        let path = content_dir.join(format!("{stem}.json"));
        let text = std::fs::read_to_string(&path)
            .with_context(|| format!("read content file `{}`", path.display()))?;
        documents.insert(stem.to_string(), text);
    }
    parse_content(&documents)
        .map_err(|err| anyhow::anyhow!("parse content pack `{}`: {err}", content_dir.display()))
}

/// Options for the `vault730-importer scenario` CLI command.
#[derive(Debug, Clone)]
pub struct ScenarioCliOptions {
    /// Data directory containing `catalog.json` and `content/`.
    pub data_dir: PathBuf,
    /// Path to a strict scenario batch JSON file (`{"scenarios":[...]}`).
    pub input: PathBuf,
    /// Emit bounded/redacted telemetry exports instead of metrics only.
    pub telemetry: bool,
    /// Pretty-print JSON output.
    pub pretty: bool,
}

#[allow(clippy::needless_pass_by_value)]
fn scenario_error(err: ScenarioError) -> anyhow::Error {
    anyhow::anyhow!("{err} [{}]", err.code())
}

/// Runs the offline scenario CLI and returns the JSON output string.
///
/// # Errors
///
/// Returns an error when the input file/data cannot be loaded, the scenario
/// feature/telemetry flag is disabled, validation fails or a scenario world
/// fails deterministically.
pub fn run_scenario_cli(options: &ScenarioCliOptions) -> anyhow::Result<String> {
    let input = std::fs::read_to_string(&options.input)
        .with_context(|| format!("read scenario file `{}`", options.input.display()))?;
    let batch = parse_scenario_batch_json(&input).map_err(scenario_error)?;
    let catalog = crate::validate::load_catalog(&options.data_dir)
        .with_context(|| format!("load catalog from `{}`", options.data_dir.display()))?;
    let content = load_domain_content(&options.data_dir)?;
    if options.telemetry && !content.config.simulation.telemetry.enabled {
        return Err(anyhow::anyhow!(
            "{}",
            scenario_error(ScenarioError::TelemetryDisabled)
        ));
    }
    let mut results =
        run_scenarios(&catalog, &content, &batch.scenarios).map_err(scenario_error)?;
    let value = if options.telemetry {
        let mut exports = Vec::with_capacity(results.len());
        for result in &mut results {
            let telemetry = result.telemetry.take().ok_or_else(|| {
                anyhow::anyhow!("{}", scenario_error(ScenarioError::TelemetryDisabled))
            })?;
            let rendered = telemetry.to_json_string_bounded().map_err(scenario_error)?;
            let parsed: Value =
                serde_json::from_str(&rendered).context("parse bounded telemetry export JSON")?;
            exports.push(parsed);
        }
        json!({
            "count": exports.len(),
            "format_version": TELEMETRY_FORMAT_VERSION,
            "redaction": TELEMETRY_REDACTION,
            "exports": exports,
        })
    } else {
        for result in &mut results {
            result.telemetry = None;
        }
        json!({
            "count": results.len(),
            "redaction": TELEMETRY_REDACTION,
            "live_world_untouched": true,
            "results": results,
        })
    };
    if options.pretty {
        serde_json::to_string_pretty(&value).context("serialize scenario output")
    } else {
        serde_json::to_string(&value).context("serialize scenario output")
    }
}

#[cfg(test)]
mod tests {
    use super::{
        ScenarioCliOptions, TELEMETRY_FORMAT_VERSION, TELEMETRY_REDACTION, run_scenario_cli,
    };
    use domain::content::{CONTENT_FILES, parse_content};
    use std::path::Path;

    fn copy_curated_fixture(
        dir: &Path,
        scenario_enabled: bool,
        telemetry_enabled: bool,
    ) -> anyhow::Result<()> {
        let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata/curated");
        std::fs::create_dir_all(dir.join("content"))?;
        std::fs::copy(source.join("catalog.json"), dir.join("catalog.json"))?;
        for stem in CONTENT_FILES {
            let mut text =
                std::fs::read_to_string(source.join("content").join(format!("{stem}.json")))?;
            if stem == "config" {
                let mut value: serde_json::Value = serde_json::from_str(&text)?;
                let root = value.as_object_mut().expect("config object");
                let simulation = root
                    .entry("simulation")
                    .or_insert_with(|| serde_json::json!({}))
                    .as_object_mut()
                    .expect("simulation object");
                simulation.insert(
                    "scenario".to_string(),
                    serde_json::json!({
                        "enabled": scenario_enabled,
                        "max_scenarios": 4,
                        "max_concurrent_runs": 1,
                        "max_days": 2,
                        "max_events_per_run": 100
                    }),
                );
                simulation.insert(
                    "telemetry".to_string(),
                    serde_json::json!({
                        "enabled": telemetry_enabled,
                        "sample_interval_ticks": 1,
                        "max_events_per_tick": 50,
                        "retention_ticks": 1,
                        "max_series": 16
                    }),
                );
                text = serde_json::to_string(&value)?;
            }
            std::fs::write(dir.join("content").join(format!("{stem}.json")), text)?;
        }
        // Sanity: fixture still parses through typed domain parser.
        let mut docs = std::collections::BTreeMap::new();
        for stem in CONTENT_FILES {
            docs.insert(
                stem.to_string(),
                std::fs::read_to_string(dir.join("content").join(format!("{stem}.json")))?,
            );
        }
        let _ = parse_content(&docs)?;
        Ok(())
    }

    fn valid_scenario_json() -> &'static str {
        r#"{"scenarios":[{"id":"cli","seed":9,"days":1,"population":{"enabled":true,"include_founders":false,"bands":{"market_maker":1,"flipper":1,"sniper":1,"collector_fund":1,"whale":1,"unboxer_alchemist":1,"casual_cohort":1,"analyst":1}},"rules":{"tick_ms":43200000}}]}"#
    }

    #[test]
    fn scenario_cli_gate_invalid_input_and_telemetry_disabled_fail_structured() -> anyhow::Result<()>
    {
        let temp = tempfile::tempdir()?;
        let scenario_disabled_dir = temp.path().join("disabled");
        copy_curated_fixture(&scenario_disabled_dir, false, false)?;
        let telemetry_disabled_dir = temp.path().join("telemetry-disabled");
        copy_curated_fixture(&telemetry_disabled_dir, true, false)?;
        let valid_input = temp.path().join("valid.json");
        std::fs::write(&valid_input, valid_scenario_json())?;
        let invalid_json = temp.path().join("invalid-json.json");
        std::fs::write(&invalid_json, "{not-json")?;
        let unknown_field = temp.path().join("unknown-field.json");
        std::fs::write(
            &unknown_field,
            r#"{"scenarios":[{"id":"cli","seed":9,"days":1,"extra":true}]}"#,
        )?;

        let err = run_scenario_cli(&ScenarioCliOptions {
            data_dir: scenario_disabled_dir.clone(),
            input: invalid_json,
            telemetry: false,
            pretty: false,
        })
        .expect_err("malformed input rejected");
        assert!(err.to_string().contains("invalid_scenario"), "{err:#}");

        let err = run_scenario_cli(&ScenarioCliOptions {
            data_dir: scenario_disabled_dir.clone(),
            input: unknown_field,
            telemetry: false,
            pretty: false,
        })
        .expect_err("unknown field rejected");
        assert!(err.to_string().contains("invalid_scenario"), "{err:#}");

        let err = run_scenario_cli(&ScenarioCliOptions {
            data_dir: scenario_disabled_dir,
            input: valid_input.clone(),
            telemetry: false,
            pretty: false,
        })
        .expect_err("disabled scenario gate rejected");
        assert!(err.to_string().contains("scenario_disabled"), "{err:#}");

        let err = run_scenario_cli(&ScenarioCliOptions {
            data_dir: telemetry_disabled_dir,
            input: valid_input,
            telemetry: true,
            pretty: false,
        })
        .expect_err("disabled telemetry gate rejected");
        assert!(err.to_string().contains("telemetry_disabled"), "{err:#}");
        Ok(())
    }

    #[test]
    fn scenario_cli_outputs_offline_metrics_and_bounded_telemetry() -> anyhow::Result<()> {
        let temp = tempfile::tempdir()?;
        copy_curated_fixture(temp.path(), true, true)?;
        let input = temp.path().join("scenarios.json");
        std::fs::write(&input, valid_scenario_json())?;
        let output = run_scenario_cli(&ScenarioCliOptions {
            data_dir: temp.path().to_path_buf(),
            input: input.clone(),
            telemetry: false,
            pretty: false,
        })?;
        let parsed: serde_json::Value = serde_json::from_str(&output)?;
        assert_eq!(parsed["count"], 1);
        assert_eq!(parsed["results"][0]["scenario_id"], "cli");
        assert_eq!(parsed["results"][0]["metrics"]["ticks_processed"], 2);
        assert!(parsed["results"][0].get("telemetry").is_none());
        assert!(parsed["results"][0]["metrics"]["state_fingerprint"].is_u64());

        let telemetry_output = run_scenario_cli(&ScenarioCliOptions {
            data_dir: temp.path().to_path_buf(),
            input,
            telemetry: true,
            pretty: true,
        })?;
        let telemetry: serde_json::Value = serde_json::from_str(&telemetry_output)?;
        assert_eq!(telemetry["redaction"], TELEMETRY_REDACTION);
        assert_eq!(telemetry["format_version"], TELEMETRY_FORMAT_VERSION);
        assert_eq!(telemetry["exports"][0]["scenario_id"], "cli");
        assert!(telemetry["exports"][0]["samples"].as_array().is_some());
        Ok(())
    }
}
