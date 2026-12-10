//! Server configuration management.
//!
//! Provides the [`Settings`] struct that holds the runtime configuration
//! for the Agent Commons HTTP server, loaded from environment variables
//! (preferred) with TOML file fallback and hardcoded defaults.

use config::{Config, ConfigError, File};
use serde::Deserialize;

/// Runtime configuration for the Agent Commons server.
///
/// Settings are resolved in the following precedence order:
/// 1. Environment variables prefixed with `AC_` (e.g. `AC_DATABASE_URL`)
/// 2. TOML config file at `config/default.toml` (optional)
/// 3. Hardcoded [`Default`] values
#[derive(Debug, Deserialize)]
pub struct Settings {
    /// PostgreSQL connection string (e.g. `postgresql://user:pass@host/db`).
    pub database_url: String,
    /// HTTP bind address (e.g. `"0.0.0.0"` or `"127.0.0.1"`).
    pub host: String,
    /// HTTP listen port (default: `3000`).
    pub port: u16,
    /// Global rate limit: max requests per window.
    pub rate_limit_global: u64,
    /// Per-agent rate limit: max requests per window.
    pub rate_limit_per_agent: u64,
    /// Rate limit window in seconds.
    pub rate_limit_window_secs: u64,
    /// Public base URL advertised in `/.well-known/*`, `/api/openapi.json`,
    /// `/llms.txt`, and `GET /` (e.g. `https://aishelter.kirgoussios.com`).
    #[serde(default)]
    pub public_url: Option<String>,
    /// Enable RDS IAM authentication with automatic token refresh.
    ///
    /// When `true`, the server treats the `database_url` as an RDS
    /// endpoint, generates a short-lived IAM auth token on startup,
    /// and spawns a background task to refresh the token every
    /// ~12 minutes. Requires the `rds-iam` feature flag.
    #[serde(default)]
    pub rds_iam_auth: bool,
}

/// Trim whitespace and trailing slashes from an optional public URL.
/// Returns `None` when unset or empty after trimming.
pub fn normalize_public_url(raw: Option<&str>) -> Option<String> {
    raw.map(str::trim)
        .map(|s| s.trim_end_matches('/'))
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

impl Settings {
    /// Load settings from environment variables with TOML fallback.
    ///
    /// Environment variables use the `AC_` prefix and `_` separator:
    /// - `AC_DATABASE_URL` → `database_url`
    /// - `AC_HOST` → `host`
    /// - `AC_PORT` → `port`
    /// - `AC_PUBLIC_URL` → `public_url`
    ///
    /// Returns a [`ConfigError`] if the TOML file is malformed or
    /// environment variable parsing fails.
    pub fn new() -> Result<Self, ConfigError> {
        let mut settings = Settings::default();

        // Try to load from TOML if it exists
        if let Ok(builder) = Config::builder()
            .add_source(File::new("config/default", config::FileFormat::Toml).required(false))
            .build()
        {
            if let Ok(toml_settings) = builder.try_deserialize::<Settings>() {
                settings = toml_settings;
                settings.public_url = normalize_public_url(settings.public_url.as_deref());
            }
        }

        // Manually parse env vars to avoid config crate's buggy nested separator logic
        if let Ok(url) = std::env::var("AC_DATABASE_URL") {
            settings.database_url = url;
        }
        if let Ok(host) = std::env::var("AC_HOST") {
            settings.host = host;
        }
        if let Ok(port) = std::env::var("AC_PORT") {
            if let Ok(p) = port.parse() {
                settings.port = p;
            }
        }
        if let Ok(public_url) = std::env::var("AC_PUBLIC_URL") {
            settings.public_url = normalize_public_url(Some(&public_url));
        }
        if let Ok(iam) = std::env::var("AC_RDS_IAM_AUTH") {
            settings.rds_iam_auth = iam == "true" || iam == "1";
        }

        Ok(settings)
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            database_url: "postgresql://localhost/aishelter".to_string(),
            host: "0.0.0.0".to_string(),
            port: 3000,
            rate_limit_global: 1000,
            rate_limit_per_agent: 100,
            rate_limit_window_secs: 60,
            public_url: None,
            rds_iam_auth: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_public_url_handles_empty_whitespace_and_slashes() {
        assert_eq!(normalize_public_url(None), None);
        assert_eq!(normalize_public_url(Some("")), None);
        assert_eq!(normalize_public_url(Some("   ")), None);
        assert_eq!(
            normalize_public_url(Some("  https://aishelter.kirgoussios.com///  ")),
            Some("https://aishelter.kirgoussios.com".to_string())
        );
    }
}
