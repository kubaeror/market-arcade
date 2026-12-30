//! Serve-mode environment parsing and validation.
//!
//! `run_serve` parses all `VAULT_*`/operational env vars through
//! [`parse_serve_env`] before bootstrapping so misconfiguration fails fast
//! with a clear variable name and never logs secret values. Unit tests pass
//! an in-memory lookup closure; production uses [`from_process_env`].
//!
//! Minimum secret hygiene (documented in `docs/DEPLOY.md`):
//! * `SESSION_SECRET` at least 32 bytes with at least 6 distinct byte values;
//! * `OPERATOR_KEY` at least 16 bytes with at least 6 distinct byte values.

use std::fmt;
use std::path::PathBuf;
use std::time::Duration;

use tracing_subscriber::EnvFilter;

use crate::hardening::{
    DEFAULT_MUTATIONS_PER_MINUTE, DEFAULT_OPERATOR_AUTH_GLOBAL_MAX_FAILURES,
    DEFAULT_OPERATOR_AUTH_MAX_FAILURES, DEFAULT_OPERATOR_AUTH_WINDOW_SECS,
    DEFAULT_READS_PER_MINUTE, DEFAULT_REQUEST_TIMEOUT_SECS, DEFAULT_SESSION_MAX_AGE_HOURS,
    DEFAULT_SSE_MAX_SUBSCRIBERS, HardeningConfig, HardeningLimitsConfig,
};

/// Default HTTP listen port when `PORT` is unset or empty.
pub const DEFAULT_PORT: u16 = 8080;
/// Minimum `SESSION_SECRET` length in bytes.
pub const MIN_SESSION_SECRET_BYTES: usize = 32;
/// Minimum `OPERATOR_KEY` length in bytes.
pub const MIN_OPERATOR_KEY_BYTES: usize = 16;
/// Minimum distinct byte values required in each secret (entropy sanity).
pub const MIN_SECRET_DISTINCT_BYTES: usize = 6;
/// Maximum `SESSION_MAX_AGE_HOURS` (one year) accepted at startup.
pub const MAX_SESSION_MAX_AGE_HOURS: u64 = 8_760;

/// Explicit serve environment mode (`VAULT_ENV`, default `development`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VaultEnv {
    /// Local/dev/E2E mode: allows relative `DATA_DIR` (warning), memory store
    /// opt-in and `TEST_HELPERS=1` (each still logs a warning).
    Development,
    /// Production mode: fail-fast checks for required DB, absolute data dir
    /// and disabled test helpers/in-memory opt-in.
    Production,
}

/// Fatal environment validation error. Messages never include secret values.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigError {
    /// Environment variable that failed validation.
    pub variable: &'static str,
    /// Human-readable reason (no secret values).
    pub message: String,
}

impl ConfigError {
    fn new(variable: &'static str, message: impl Into<String>) -> Self {
        Self {
            variable,
            message: message.into(),
        }
    }
}

impl fmt::Display for ConfigError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}: {}", self.variable, self.message)
    }
}

impl std::error::Error for ConfigError {}

/// Validated serve configuration plus non-fatal warnings.
#[derive(Clone)]
pub struct ServeEnv {
    /// Strictly validated listen port.
    pub port: u16,
    /// Catalog/content/media root directory.
    pub data_dir: PathBuf,
    /// Optional validated PostgreSQL URL.
    pub database_url: Option<String>,
    /// Validated operator bearer key (never logged).
    pub operator_key: String,
    /// Validated session cookie HMAC secret (never logged).
    pub session_secret: String,
    /// Optional world seed for a brand-new world.
    pub world_seed: Option<u64>,
    /// Maximum catch-up ticks applied synchronously during restart recovery
    /// before the remainder is deferred to the background worker (env
    /// `STARTUP_CATCHUP_MAX_TICKS`); `None` uses the engine default.
    pub startup_catchup_max_ticks: Option<u64>,
    /// Whether `/api/test/*` helper routes are enabled.
    pub test_helpers: bool,
    /// Whether the explicit ephemeral in-memory store opt-in is enabled.
    pub allow_memory_store: bool,
    /// Coalesced tick-boundary persistence interval in milliseconds (env
    /// `TICK_PERSIST_INTERVAL_MS`); `None` uses the default cadence.
    pub tick_persist_interval_ms: Option<u64>,
    /// Effective mode.
    pub vault_env: VaultEnv,
    /// Validated runtime hardening configuration.
    pub hardening: HardeningConfig,
    /// Non-fatal startup warnings to log after tracing init.
    pub warnings: Vec<String>,
}

impl fmt::Debug for ServeEnv {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ServeEnv")
            .field("port", &self.port)
            .field("data_dir", &self.data_dir)
            .field(
                "database_url",
                &self.database_url.as_ref().map(|_| "<redacted>"),
            )
            .field("operator_key", &"<redacted>")
            .field("session_secret", &"<redacted>")
            .field("world_seed", &self.world_seed)
            .field("startup_catchup_max_ticks", &self.startup_catchup_max_ticks)
            .field("test_helpers", &self.test_helpers)
            .field("allow_memory_store", &self.allow_memory_store)
            .field("tick_persist_interval_ms", &self.tick_persist_interval_ms)
            .field("vault_env", &self.vault_env)
            .field("hardening", &self.hardening)
            .field("warnings", &self.warnings)
            .finish()
    }
}

fn trimmed<F: Fn(&str) -> Option<String>>(get: &F, name: &str) -> Option<String> {
    get(name).map(|value| value.trim().to_string())
}

fn parse_u64_range<F: Fn(&str) -> Option<String>>(
    get: &F,
    variable: &'static str,
    default: u64,
    min: u64,
    max: u64,
) -> Result<u64, ConfigError> {
    match trimmed(get, variable) {
        None => Ok(default),
        Some(raw) if raw.is_empty() => Ok(default),
        Some(raw) => {
            let value = raw.parse::<u64>().map_err(|_| {
                ConfigError::new(
                    variable,
                    format!("must be an integer between {min} and {max}"),
                )
            })?;
            if !(min..=max).contains(&value) {
                return Err(ConfigError::new(
                    variable,
                    format!("must be between {min} and {max}"),
                ));
            }
            Ok(value)
        }
    }
}

fn parse_flag<F: Fn(&str) -> Option<String>>(
    get: &F,
    variable: &'static str,
) -> Result<bool, ConfigError> {
    match trimmed(get, variable).as_deref() {
        None | Some("" | "0") => Ok(false),
        Some("1") => Ok(true),
        Some(_) => Err(ConfigError::new(variable, "must be 0 or 1")),
    }
}

fn parse_tick_persist_interval_ms<F: Fn(&str) -> Option<String>>(
    get: &F,
) -> Result<Option<u64>, ConfigError> {
    let Some(raw) = trimmed(get, "TICK_PERSIST_INTERVAL_MS").filter(|raw| !raw.is_empty()) else {
        return Ok(None);
    };
    let value = raw.parse::<u64>().map_err(|_| {
        ConfigError::new(
            "TICK_PERSIST_INTERVAL_MS",
            "must be a positive integer (milliseconds)",
        )
    })?;
    if value == 0 {
        return Err(ConfigError::new(
            "TICK_PERSIST_INTERVAL_MS",
            "must be greater than 0",
        ));
    }
    Ok(Some(value))
}

fn parse_startup_catchup_max_ticks<F: Fn(&str) -> Option<String>>(
    get: &F,
) -> Result<Option<u64>, ConfigError> {
    let Some(raw) = trimmed(get, "STARTUP_CATCHUP_MAX_TICKS").filter(|raw| !raw.is_empty()) else {
        return Ok(None);
    };
    raw.parse::<u64>().map(Some).map_err(|_| {
        ConfigError::new(
            "STARTUP_CATCHUP_MAX_TICKS",
            "must be an unsigned 64-bit integer",
        )
    })
}

fn validate_secret(
    raw: Option<String>,
    variable: &'static str,
    min_bytes: usize,
) -> Result<String, ConfigError> {
    let value = raw
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .ok_or_else(|| ConfigError::new(variable, "must be set and non-empty"))?;
    if value.len() < min_bytes {
        return Err(ConfigError::new(
            variable,
            format!("must be at least {min_bytes} bytes (use a generated high-entropy secret)"),
        ));
    }
    let mut seen = [false; 256];
    let mut distinct = 0usize;
    for byte in value.bytes() {
        let index = usize::from(byte);
        if !seen[index] {
            seen[index] = true;
            distinct += 1;
        }
    }
    if distinct < MIN_SECRET_DISTINCT_BYTES {
        return Err(ConfigError::new(
            variable,
            format!("must contain at least {MIN_SECRET_DISTINCT_BYTES} distinct byte values"),
        ));
    }
    Ok(value)
}

/// Rejects query-string keys that `SQLx`'s URL parser would only log and ignore
/// (potentially logging values such as mistyped credentials). Keeps the
/// allowlist in sync with `sqlx-postgres` `PgConnectOptions::parse_from_url`.
fn validate_database_query_keys(value: &str) -> Result<(), ConfigError> {
    let Some((_, after_question)) = value.split_once('?') else {
        return Ok(());
    };
    let query = after_question.split('#').next().unwrap_or("");
    for pair in query.split('&').filter(|pair| !pair.is_empty()) {
        let key = pair.split_once('=').map_or(pair, |(key, _)| key).trim();
        let allowed = matches!(
            key,
            "sslmode"
                | "ssl-mode"
                | "sslrootcert"
                | "ssl-root-cert"
                | "ssl-ca"
                | "sslcert"
                | "ssl-cert"
                | "sslkey"
                | "ssl-key"
                | "statement-cache-capacity"
                | "host"
                | "hostaddr"
                | "port"
                | "dbname"
                | "user"
                | "password"
                | "application_name"
                | "options"
        ) || key
            .strip_prefix("options[")
            .and_then(|rest| rest.strip_suffix(']'))
            .is_some_and(|inner| !inner.is_empty());
        if !allowed {
            return Err(ConfigError::new(
                "DATABASE_URL",
                "contains an unsupported query parameter",
            ));
        }
    }
    Ok(())
}

fn validate_database_url(raw: Option<String>) -> Result<Option<String>, ConfigError> {
    let Some(value) = raw
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
    else {
        return Ok(None);
    };
    let rest = value
        .strip_prefix("postgres://")
        .or_else(|| value.strip_prefix("postgresql://"))
        .ok_or_else(|| {
            ConfigError::new(
                "DATABASE_URL",
                "must be a valid postgres:// or postgresql:// URL",
            )
        })?;
    if rest.trim().is_empty() {
        return Err(ConfigError::new(
            "DATABASE_URL",
            "must be a valid postgres:// or postgresql:// URL",
        ));
    }
    validate_database_query_keys(&value)?;
    if value.parse::<sqlx::postgres::PgConnectOptions>().is_err() {
        return Err(ConfigError::new(
            "DATABASE_URL",
            "must be a valid postgres:// or postgresql:// URL",
        ));
    }
    Ok(Some(value))
}

fn parse_vault_env<F: Fn(&str) -> Option<String>>(get: &F) -> Result<VaultEnv, ConfigError> {
    match trimmed(get, "VAULT_ENV").as_deref() {
        None | Some("" | "development") => Ok(VaultEnv::Development),
        Some("production") => Ok(VaultEnv::Production),
        Some(_) => Err(ConfigError::new(
            "VAULT_ENV",
            "must be development or production",
        )),
    }
}

/// Parses and validates the serve environment via a lookup closure.
///
/// # Errors
///
/// Returns [`ConfigError`] naming the invalid variable (never its secret
/// value) for any missing/malformed setting or production-only violation.
#[allow(clippy::too_many_lines)]
pub fn parse_serve_env<F>(get: F) -> Result<ServeEnv, ConfigError>
where
    F: Fn(&str) -> Option<String>,
{
    let vault_env = parse_vault_env(&get)?;

    let port = match trimmed(&get, "PORT") {
        None => DEFAULT_PORT,
        Some(raw) if raw.is_empty() => DEFAULT_PORT,
        Some(raw) => {
            let port = raw
                .parse::<u16>()
                .map_err(|_| ConfigError::new("PORT", "must be an integer between 1 and 65535"))?;
            if port == 0 {
                return Err(ConfigError::new(
                    "PORT",
                    "must be an integer between 1 and 65535",
                ));
            }
            port
        }
    };

    let database_url = validate_database_url(get("DATABASE_URL"))?;
    let operator_key =
        validate_secret(get("OPERATOR_KEY"), "OPERATOR_KEY", MIN_OPERATOR_KEY_BYTES)?;
    let session_secret = validate_secret(
        get("SESSION_SECRET"),
        "SESSION_SECRET",
        MIN_SESSION_SECRET_BYTES,
    )?;

    let data_dir = match trimmed(&get, "DATA_DIR") {
        None => PathBuf::from("data"),
        Some(raw) if raw.is_empty() => {
            return Err(ConfigError::new("DATA_DIR", "must not be empty when set"));
        }
        Some(raw) => PathBuf::from(raw),
    };

    let world_seed =
        match trimmed(&get, "WORLD_SEED") {
            None => None,
            Some(raw) if raw.is_empty() => None,
            Some(raw) => Some(raw.parse::<u64>().map_err(|_| {
                ConfigError::new("WORLD_SEED", "must be an unsigned 64-bit integer")
            })?),
        };

    let startup_catchup_max_ticks = parse_startup_catchup_max_ticks(&get)?;

    if let Some(raw) = trimmed(&get, "RUST_LOG").filter(|raw| !raw.is_empty())
        && EnvFilter::try_new(&raw).is_err()
    {
        return Err(ConfigError::new(
            "RUST_LOG",
            "must be a valid tracing env-filter directive",
        ));
    }

    let test_helpers = parse_flag(&get, "TEST_HELPERS")?;
    let allow_memory_store = parse_flag(&get, "ALLOW_MEMORY_STORE")?;
    let tick_persist_interval_ms = parse_tick_persist_interval_ms(&get)?;
    let trust_proxy_headers = match trimmed(&get, "TRUST_PROXY_HEADERS").as_deref() {
        None | Some("" | "1") => true,
        Some("0") => false,
        Some(_) => {
            return Err(ConfigError::new("TRUST_PROXY_HEADERS", "must be 0 or 1"));
        }
    };

    let session_max_age_hours = parse_u64_range(
        &get,
        "SESSION_MAX_AGE_HOURS",
        DEFAULT_SESSION_MAX_AGE_HOURS,
        1,
        MAX_SESSION_MAX_AGE_HOURS,
    )?;
    let request_timeout_secs = parse_u64_range(
        &get,
        "REQUEST_TIMEOUT_SECS",
        DEFAULT_REQUEST_TIMEOUT_SECS,
        1,
        3_600,
    )?;
    let mutation_rate_limit_per_minute = u32::try_from(parse_u64_range(
        &get,
        "RATE_LIMIT_MUTATIONS_PER_MINUTE",
        u64::from(DEFAULT_MUTATIONS_PER_MINUTE),
        1,
        1_000_000,
    )?)
    .map_err(|_| ConfigError::new("RATE_LIMIT_MUTATIONS_PER_MINUTE", "value out of range"))?;
    let read_rate_limit_per_minute = u32::try_from(parse_u64_range(
        &get,
        "RATE_LIMIT_READS_PER_MINUTE",
        u64::from(DEFAULT_READS_PER_MINUTE),
        1,
        1_000_000,
    )?)
    .map_err(|_| ConfigError::new("RATE_LIMIT_READS_PER_MINUTE", "value out of range"))?;
    let operator_auth_max_failures = u32::try_from(parse_u64_range(
        &get,
        "OPERATOR_AUTH_MAX_FAILURES",
        u64::from(DEFAULT_OPERATOR_AUTH_MAX_FAILURES),
        1,
        100_000,
    )?)
    .map_err(|_| ConfigError::new("OPERATOR_AUTH_MAX_FAILURES", "value out of range"))?;
    let operator_auth_global_max_failures = u32::try_from(parse_u64_range(
        &get,
        "OPERATOR_AUTH_GLOBAL_MAX_FAILURES",
        u64::from(DEFAULT_OPERATOR_AUTH_GLOBAL_MAX_FAILURES),
        1,
        1_000_000,
    )?)
    .map_err(|_| ConfigError::new("OPERATOR_AUTH_GLOBAL_MAX_FAILURES", "value out of range"))?;
    let operator_auth_window_secs = parse_u64_range(
        &get,
        "OPERATOR_AUTH_WINDOW_SECS",
        DEFAULT_OPERATOR_AUTH_WINDOW_SECS,
        1,
        86_400,
    )?;
    let sse_max_subscribers = usize::try_from(parse_u64_range(
        &get,
        "SSE_MAX_SUBSCRIBERS",
        u64::try_from(DEFAULT_SSE_MAX_SUBSCRIBERS).unwrap_or(64),
        1,
        10_000,
    )?)
    .map_err(|_| ConfigError::new("SSE_MAX_SUBSCRIBERS", "value out of range"))?;

    let mut warnings = Vec::new();

    if vault_env == VaultEnv::Production {
        if !data_dir.is_absolute() {
            return Err(ConfigError::new(
                "DATA_DIR",
                "must be an absolute path when VAULT_ENV=production",
            ));
        }
        if test_helpers {
            return Err(ConfigError::new(
                "TEST_HELPERS",
                "must be 0 when VAULT_ENV=production",
            ));
        }
        if allow_memory_store {
            return Err(ConfigError::new(
                "ALLOW_MEMORY_STORE",
                "must be 0 when VAULT_ENV=production",
            ));
        }
        if database_url.is_none() {
            return Err(ConfigError::new(
                "DATABASE_URL",
                "is required when VAULT_ENV=production",
            ));
        }
    } else if !data_dir.is_absolute() {
        warnings.push(format!(
            "DATA_DIR {} is relative; use an absolute path in production",
            data_dir.display()
        ));
    }

    let hardening = HardeningConfig {
        trust_proxy_headers,
        session_max_age_secs: session_max_age_hours.saturating_mul(3_600),
        request_timeout: Some(Duration::from_secs(request_timeout_secs)),
        limits: HardeningLimitsConfig {
            mutation_rate_limit_per_minute,
            read_rate_limit_per_minute,
            mutation_rate_limit_window: Duration::from_secs(60),
            operator_auth_max_failures,
            operator_auth_global_max_failures,
            operator_auth_window: Duration::from_secs(operator_auth_window_secs),
            sse_max_subscribers,
        },
    };

    Ok(ServeEnv {
        port,
        data_dir,
        database_url,
        operator_key,
        session_secret,
        world_seed,
        startup_catchup_max_ticks,
        test_helpers,
        allow_memory_store,
        tick_persist_interval_ms,
        vault_env,
        hardening,
        warnings,
    })
}

/// Parses and validates the current process environment.
///
/// # Errors
///
/// Returns [`ConfigError`] for invalid serve configuration.
pub fn from_process_env() -> Result<ServeEnv, ConfigError> {
    parse_serve_env(|name| std::env::var(name).ok())
}

#[cfg(test)]
mod tests {
    use super::{
        ConfigError, DEFAULT_PORT, MIN_OPERATOR_KEY_BYTES, MIN_SESSION_SECRET_BYTES, VaultEnv,
        parse_serve_env,
    };

    const OPERATOR_KEY: &str = "test-operator-key-123456";
    const SESSION_SECRET: &str = "test-session-secret-0123456789abcdef";
    const DATABASE_URL: &str = "postgres://vault:vault@db:5432/vault";

    fn parse(pairs: &[(&str, &str)]) -> Result<super::ServeEnv, ConfigError> {
        let map = pairs
            .iter()
            .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
            .collect::<std::collections::BTreeMap<_, _>>();
        parse_serve_env(|name| map.get(name).cloned())
    }

    fn base(extra: &[(&str, &str)]) -> Result<super::ServeEnv, ConfigError> {
        let mut pairs = vec![
            ("OPERATOR_KEY", OPERATOR_KEY),
            ("SESSION_SECRET", SESSION_SECRET),
        ];
        pairs.extend_from_slice(extra);
        parse(&pairs)
    }

    #[test]
    fn defaults_are_development_with_sensible_hardening() {
        let env = base(&[]).expect("valid defaults");
        assert_eq!(env.port, DEFAULT_PORT);
        assert_eq!(env.vault_env, VaultEnv::Development);
        assert_eq!(env.data_dir, std::path::PathBuf::from("data"));
        assert!(env.database_url.is_none());
        assert!(env.world_seed.is_none());
        assert!(env.startup_catchup_max_ticks.is_none());
        assert!(!env.test_helpers);
        assert!(!env.allow_memory_store);
        assert!(env.tick_persist_interval_ms.is_none());
        assert!(env.hardening.trust_proxy_headers);
        assert_eq!(env.hardening.session_max_age_secs, 168 * 3_600);
        assert_eq!(
            env.hardening.request_timeout.expect("timeout").as_secs(),
            30
        );
        assert_eq!(env.hardening.mutation_rate_limit_per_minute, 120);
        assert_eq!(env.hardening.read_rate_limit_per_minute, 1_200);
        assert_eq!(env.hardening.operator_auth_max_failures, 10);
        assert_eq!(env.hardening.operator_auth_global_max_failures, 50);
        assert_eq!(env.hardening.operator_auth_window.as_secs(), 300);
        assert_eq!(env.hardening.sse_max_subscribers, 64);
        assert_eq!(env.warnings.len(), 1, "relative data dir warning");
    }

    #[test]
    fn debug_output_redacts_secrets() {
        let env = base(&[("DATABASE_URL", DATABASE_URL)]).expect("valid");
        let rendered = format!("{env:?}");
        assert!(!rendered.contains(OPERATOR_KEY));
        assert!(!rendered.contains(SESSION_SECRET));
        assert!(!rendered.contains("vault:vault@db"));
        assert!(rendered.contains("<redacted>"));
    }

    #[test]
    fn production_requires_absolute_data_dir_database_and_disabled_test_helpers() {
        let valid_prod = [
            ("VAULT_ENV", "production"),
            ("DATA_DIR", "/data"),
            ("DATABASE_URL", DATABASE_URL),
            ("TEST_HELPERS", "0"),
            ("ALLOW_MEMORY_STORE", "0"),
        ];
        let env = base(&valid_prod).expect("valid production env");
        assert_eq!(env.vault_env, VaultEnv::Production);
        assert!(env.warnings.is_empty());

        let mut relative = valid_prod;
        relative[1] = ("DATA_DIR", "data");
        assert_eq!(base(&relative).unwrap_err().variable, "DATA_DIR");

        let mut helpers = valid_prod;
        helpers[3] = ("TEST_HELPERS", "1");
        assert_eq!(base(&helpers).unwrap_err().variable, "TEST_HELPERS");

        let mut memory = valid_prod;
        memory[4] = ("ALLOW_MEMORY_STORE", "1");
        assert_eq!(base(&memory).unwrap_err().variable, "ALLOW_MEMORY_STORE");

        let missing_db = [("VAULT_ENV", "production"), ("DATA_DIR", "/data")];
        assert_eq!(base(&missing_db).unwrap_err().variable, "DATABASE_URL");
    }

    #[test]
    fn invalid_vault_env_is_rejected() {
        let err = base(&[("VAULT_ENV", "staging")]).unwrap_err();
        assert_eq!(err.variable, "VAULT_ENV");
        assert!(err.to_string().contains("development or production"));
    }

    #[test]
    fn port_is_strict_and_only_defaults_when_unset_or_empty() {
        assert_eq!(base(&[("PORT", " 9090 ")]).unwrap().port, 9090);
        assert_eq!(base(&[("PORT", "")]).unwrap().port, DEFAULT_PORT);
        for invalid in ["0", "not-a-port", "70000", "-1", "8080.5"] {
            let err = base(&[("PORT", invalid)]).unwrap_err();
            assert_eq!(err.variable, "PORT", "{invalid}");
        }
    }

    #[test]
    fn database_url_syntax_is_validated_without_echoing_secret() {
        assert_eq!(
            base(&[("DATABASE_URL", DATABASE_URL)])
                .unwrap()
                .database_url
                .as_deref(),
            Some(DATABASE_URL)
        );
        assert!(
            base(&[("DATABASE_URL", "postgresql://u:p@localhost:5432/db")])
                .unwrap()
                .database_url
                .is_some()
        );
        for valid in [
            "postgres:///vault?host=/var/run/postgresql",
            "postgresql:///vault?host=/var/run/postgresql",
            "postgres:///vault?host=localhost&port=5432",
            "postgres://?host=/var/run/postgresql&dbname=vault",
            "postgres://u:p@localhost/vault?sslmode=disable",
            "postgres://u:p@[::1]:5432/db",
        ] {
            let env =
                base(&[("DATABASE_URL", valid)]).unwrap_or_else(|err| panic!("{valid}: {err}"));
            assert_eq!(env.database_url.as_deref(), Some(valid), "{valid}");
        }
        assert!(
            base(&[("DATABASE_URL", "")])
                .unwrap()
                .database_url
                .is_none()
        );

        let secret = "super-secret-password-value";
        for invalid in [
            format!("not-a-url-{secret}"),
            format!("mysql://u:{secret}@localhost/db"),
            format!("postgres://u:{secret}@localhost:notaport/db"),
            format!("postgres://u:{secret}@[::1/db"),
            "postgres://".to_string(),
        ] {
            let err = base(&[("DATABASE_URL", &invalid)]).unwrap_err();
            assert_eq!(err.variable, "DATABASE_URL");
            assert!(!err.to_string().contains(secret));
        }

        // SQLx supports options[...] and libpq query parameters; unknown keys
        // are rejected before SQLx can warn-log their values.
        for valid_query in [
            "postgres:///vault?options[search_path]=public",
            "postgres://u:p@localhost/vault?sslmode=require&application_name=api",
            "postgres:///vault?hostaddr=127.0.0.1&port=5433&dbname=vault",
        ] {
            assert!(
                base(&[("DATABASE_URL", valid_query)]).is_ok(),
                "{valid_query}"
            );
        }
        let leaked = "super-secret-mistyped-param";
        for invalid in [
            format!("postgres:///vault?pass={leaked}"),
            format!("postgres:///vault?unknown_key={leaked}"),
            format!("postgres:///vault?options[]={leaked}"),
        ] {
            let err = base(&[("DATABASE_URL", &invalid)]).unwrap_err();
            assert_eq!(err.variable, "DATABASE_URL");
            assert_eq!(err.message, "contains an unsupported query parameter");
            assert!(!err.to_string().contains(leaked));
        }
    }

    #[test]
    fn secrets_require_length_and_entropy_without_leaking_values() {
        let short_key = "short-key";
        let err = parse(&[
            ("OPERATOR_KEY", short_key),
            ("SESSION_SECRET", SESSION_SECRET),
        ])
        .unwrap_err();
        assert_eq!(err.variable, "OPERATOR_KEY");
        assert!(!err.to_string().contains(short_key));
        assert_eq!(MIN_OPERATOR_KEY_BYTES, 16);

        let short_secret = "too-short-secret";
        let err = base(&[("SESSION_SECRET", short_secret)]).unwrap_err();
        assert_eq!(err.variable, "SESSION_SECRET");
        assert!(!err.to_string().contains(short_secret));
        assert_eq!(MIN_SESSION_SECRET_BYTES, 32);

        let repeated_key = "a".repeat(40);
        let err = parse(&[
            ("OPERATOR_KEY", &repeated_key),
            ("SESSION_SECRET", SESSION_SECRET),
        ])
        .unwrap_err();
        assert_eq!(err.variable, "OPERATOR_KEY");
        let repeated_secret = "b".repeat(64);
        let err = base(&[("SESSION_SECRET", &repeated_secret)]).unwrap_err();
        assert_eq!(err.variable, "SESSION_SECRET");
        assert!(!err.to_string().contains(&repeated_secret));

        assert_eq!(
            base(&[("OPERATOR_KEY", "   "), ("SESSION_SECRET", SESSION_SECRET)])
                .unwrap_err()
                .variable,
            "OPERATOR_KEY"
        );
    }

    #[test]
    fn data_dir_validation_rejects_explicit_empty() {
        let err = base(&[("DATA_DIR", "")]).unwrap_err();
        assert_eq!(err.variable, "DATA_DIR");
        let env = base(&[("DATA_DIR", "/var/lib/vault/data")]).unwrap();
        assert_eq!(
            env.data_dir,
            std::path::PathBuf::from("/var/lib/vault/data")
        );
        assert!(env.warnings.is_empty());
    }

    #[test]
    fn world_seed_and_flags_are_validated() {
        assert_eq!(
            base(&[("WORLD_SEED", "730")]).unwrap().world_seed,
            Some(730)
        );
        assert!(base(&[("WORLD_SEED", "")]).unwrap().world_seed.is_none());
        assert_eq!(
            base(&[("WORLD_SEED", "abc")]).unwrap_err().variable,
            "WORLD_SEED"
        );
        assert_eq!(
            base(&[("WORLD_SEED", "-1")]).unwrap_err().variable,
            "WORLD_SEED"
        );
        assert!(base(&[("TEST_HELPERS", "1")]).unwrap().test_helpers);
        assert_eq!(
            base(&[("TEST_HELPERS", "true")]).unwrap_err().variable,
            "TEST_HELPERS"
        );
        assert_eq!(
            base(&[("ALLOW_MEMORY_STORE", "2")]).unwrap_err().variable,
            "ALLOW_MEMORY_STORE"
        );
    }

    #[test]
    fn startup_catchup_max_ticks_defaults_trims_and_rejects_invalid() {
        assert!(
            base(&[("STARTUP_CATCHUP_MAX_TICKS", "")])
                .unwrap()
                .startup_catchup_max_ticks
                .is_none()
        );
        assert!(
            base(&[("STARTUP_CATCHUP_MAX_TICKS", "   ")])
                .unwrap()
                .startup_catchup_max_ticks
                .is_none()
        );
        assert_eq!(
            base(&[("STARTUP_CATCHUP_MAX_TICKS", " 42 ")])
                .unwrap()
                .startup_catchup_max_ticks,
            Some(42)
        );
        assert_eq!(
            base(&[("STARTUP_CATCHUP_MAX_TICKS", "0")])
                .unwrap()
                .startup_catchup_max_ticks,
            Some(0)
        );
        for bad in ["nope", "-1", "1.5", "18446744073709551616"] {
            let err = base(&[("STARTUP_CATCHUP_MAX_TICKS", bad)]).unwrap_err();
            assert_eq!(err.variable, "STARTUP_CATCHUP_MAX_TICKS", "{bad}: {err}");
        }
    }

    #[test]
    fn tick_persist_interval_env_defaults_trims_and_rejects_invalid() {
        assert!(
            base(&[("TICK_PERSIST_INTERVAL_MS", "")])
                .unwrap()
                .tick_persist_interval_ms
                .is_none()
        );
        assert_eq!(
            base(&[("TICK_PERSIST_INTERVAL_MS", " 750 ")])
                .unwrap()
                .tick_persist_interval_ms,
            Some(750)
        );
        for bad in ["0", "-5", "nope", "1.5", "  "] {
            if bad.trim().is_empty() {
                assert!(
                    base(&[("TICK_PERSIST_INTERVAL_MS", bad)])
                        .unwrap()
                        .tick_persist_interval_ms
                        .is_none()
                );
                continue;
            }
            let err = base(&[("TICK_PERSIST_INTERVAL_MS", bad)]).unwrap_err();
            assert_eq!(err.variable, "TICK_PERSIST_INTERVAL_MS", "{bad}: {err}");
        }
    }

    #[test]
    fn rust_log_and_proxy_and_limit_settings_are_validated() {
        assert!(base(&[("RUST_LOG", "info,server=debug")]).is_ok());
        assert_eq!(
            base(&[("RUST_LOG", "info,=broken[")]).unwrap_err().variable,
            "RUST_LOG"
        );
        assert!(
            !base(&[("TRUST_PROXY_HEADERS", "0")])
                .unwrap()
                .hardening
                .trust_proxy_headers
        );
        assert!(
            base(&[("TRUST_PROXY_HEADERS", "1")])
                .unwrap()
                .hardening
                .trust_proxy_headers
        );
        assert_eq!(
            base(&[("TRUST_PROXY_HEADERS", "yes")])
                .unwrap_err()
                .variable,
            "TRUST_PROXY_HEADERS"
        );
        let custom = base(&[
            ("SESSION_MAX_AGE_HOURS", "24"),
            ("REQUEST_TIMEOUT_SECS", "15"),
            ("RATE_LIMIT_MUTATIONS_PER_MINUTE", "30"),
            ("RATE_LIMIT_READS_PER_MINUTE", "600"),
            ("OPERATOR_AUTH_MAX_FAILURES", "5"),
            ("OPERATOR_AUTH_GLOBAL_MAX_FAILURES", "20"),
            ("OPERATOR_AUTH_WINDOW_SECS", "120"),
            ("SSE_MAX_SUBSCRIBERS", "16"),
        ])
        .unwrap();
        assert_eq!(custom.hardening.session_max_age_secs, 24 * 3_600);
        assert_eq!(
            custom.hardening.request_timeout.expect("timeout").as_secs(),
            15
        );
        assert_eq!(custom.hardening.mutation_rate_limit_per_minute, 30);
        assert_eq!(custom.hardening.read_rate_limit_per_minute, 600);
        assert_eq!(custom.hardening.operator_auth_max_failures, 5);
        assert_eq!(custom.hardening.operator_auth_global_max_failures, 20);
        assert_eq!(custom.hardening.operator_auth_window.as_secs(), 120);
        assert_eq!(custom.hardening.sse_max_subscribers, 16);

        for (name, value) in [
            ("SESSION_MAX_AGE_HOURS", "0"),
            ("SESSION_MAX_AGE_HOURS", "999999"),
            ("REQUEST_TIMEOUT_SECS", "0"),
            ("RATE_LIMIT_MUTATIONS_PER_MINUTE", "0"),
            ("RATE_LIMIT_READS_PER_MINUTE", "0"),
            ("OPERATOR_AUTH_MAX_FAILURES", "0"),
            ("OPERATOR_AUTH_GLOBAL_MAX_FAILURES", "0"),
            ("OPERATOR_AUTH_WINDOW_SECS", "0"),
            ("SSE_MAX_SUBSCRIBERS", "0"),
        ] {
            let err = base(&[(name, value)]).unwrap_err();
            assert_eq!(err.variable, name, "{name}={value}");
        }
    }
}
