//! Settings model shared by the settings dialog and the daemon config IPC.
//!
//! The daemon owns `config.toml`; this module never writes it. It converts the
//! daemon's JSON view into editable fields and validates edits before sending
//! them back with `MSG_CONFIG_SET_V1`.

use std::fs;
use std::path::PathBuf;

use serde_json::{Value, json};

use crate::model::default_download_folder;

/// Defaults and ranges from `src/utils/config.c`.
const DEFAULT_MAX_CONCURRENT: &str = "3";
const DEFAULT_MAX_CONNECTIONS: &str = "8";
const DEFAULT_CONNECT_TIMEOUT: &str = "10";
const DEFAULT_TRANSFER_TIMEOUT: &str = "30";
const DEFAULT_RETRY_ATTEMPTS: &str = "5";
const DEFAULT_RETRY_BASE_DELAY: &str = "2";
const DEFAULT_RETRY_MAX_DELAY: &str = "60";
const DEFAULT_MAX_SPEED: &str = "0";
const DEFAULT_USER_AGENT: &str = "cdm/0.1";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UiSettings {
    pub default_directory: String,
    pub clipboard_monitor: bool,
    pub proxy_mode: u8,
    pub proxy_url: String,
    pub proxy_username: String,
    /// Never populated from the daemon; an empty value means "keep the stored
    /// password". Typing a value replaces it.
    pub proxy_password: String,
    /// Whether the daemon reports a stored proxy password.
    pub has_stored_password: bool,
    pub theme: String,
    /// Numeric fields are kept as text so partially typed values survive a
    /// repaint; [`UiSettings::to_request_config`] validates them.
    pub max_concurrent: String,
    pub max_connections: String,
    pub connect_timeout: String,
    pub transfer_timeout: String,
    pub user_agent: String,
    pub retry_attempts: String,
    pub retry_base_delay: String,
    pub retry_max_delay: String,
    pub max_speed: String,
}

impl Default for UiSettings {
    fn default() -> Self {
        Self {
            default_directory: default_download_folder(),
            clipboard_monitor: false,
            proxy_mode: 0,
            proxy_url: String::new(),
            proxy_username: String::new(),
            proxy_password: String::new(),
            has_stored_password: false,
            theme: "system".to_string(),
            max_concurrent: DEFAULT_MAX_CONCURRENT.to_string(),
            max_connections: DEFAULT_MAX_CONNECTIONS.to_string(),
            connect_timeout: DEFAULT_CONNECT_TIMEOUT.to_string(),
            transfer_timeout: DEFAULT_TRANSFER_TIMEOUT.to_string(),
            user_agent: DEFAULT_USER_AGENT.to_string(),
            retry_attempts: DEFAULT_RETRY_ATTEMPTS.to_string(),
            retry_base_delay: DEFAULT_RETRY_BASE_DELAY.to_string(),
            retry_max_delay: DEFAULT_RETRY_MAX_DELAY.to_string(),
            max_speed: DEFAULT_MAX_SPEED.to_string(),
        }
    }
}

impl UiSettings {
    /// Build editable fields from the `config` object of a daemon reply.
    pub fn from_config(config: &Value) -> Self {
        let mut settings = Self::default();

        if let Some(downloads) = group(config, "downloads") {
            if let Some(directory) = downloads
                .get("default_directory")
                .and_then(Value::as_str)
                .filter(|directory| !directory.is_empty())
            {
                settings.default_directory = directory.to_string();
            }
            read_number(
                downloads,
                "max_concurrent",
                1,
                64,
                &mut settings.max_concurrent,
            );
            read_number(
                downloads,
                "max_connections_per_download",
                1,
                16,
                &mut settings.max_connections,
            );
            if let Some(agent) = downloads
                .get("user_agent")
                .and_then(Value::as_str)
                .filter(|agent| !agent.is_empty())
            {
                settings.user_agent = agent.to_string();
            }
        }
        if let Some(retry) = group(config, "retry") {
            read_number(retry, "max_attempts", 0, 100, &mut settings.retry_attempts);
            read_number(
                retry,
                "base_delay_sec",
                1,
                3600,
                &mut settings.retry_base_delay,
            );
            read_number(
                retry,
                "max_delay_sec",
                1,
                86400,
                &mut settings.retry_max_delay,
            );
            // The daemon clamps the maximum delay up to the base delay.
            let base = settings.retry_base_delay.parse::<i64>().unwrap_or(1);
            let maximum = settings.retry_max_delay.parse::<i64>().unwrap_or(base);
            if maximum < base {
                settings.retry_max_delay = base.to_string();
            }
        }
        if let Some(throttle) = group(config, "throttle") {
            read_number(
                throttle,
                "max_speed_bytes_per_sec",
                0,
                1_000_000_000,
                &mut settings.max_speed,
            );
        }
        if let Some(timeouts) = group(config, "timeouts") {
            read_number(
                timeouts,
                "connect_sec",
                1,
                600,
                &mut settings.connect_timeout,
            );
            read_number(
                timeouts,
                "transfer_sec",
                1,
                3600,
                &mut settings.transfer_timeout,
            );
        }
        if let Some(ui) = group(config, "ui") {
            if let Some(monitor) = ui.get("clipboard_monitor").and_then(Value::as_bool) {
                settings.clipboard_monitor = monitor;
            }
            if let Some(theme) = ui
                .get("theme")
                .and_then(Value::as_str)
                .filter(|theme| ["system", "light", "dark"].contains(theme))
            {
                settings.theme = theme.to_string();
            }
        }
        if let Some(proxy) = group(config, "proxy") {
            if let Some(mode) = proxy.get("mode").and_then(Value::as_u64)
                && (0..=2).contains(&mode)
            {
                settings.proxy_mode = mode as u8;
            }
            if let Some(url) = proxy.get("url").and_then(Value::as_str) {
                settings.proxy_url = url.to_string();
            }
            if let Some(username) = proxy.get("username").and_then(Value::as_str) {
                settings.proxy_username = username.to_string();
            }
            settings.has_stored_password = proxy
                .get("has_password")
                .and_then(Value::as_bool)
                .unwrap_or(false);
        }

        settings
    }

    /// Validate the edited fields and return the JSON groups to send.
    ///
    /// Groups the dialog does not edit (post actions, security, locale) are
    /// omitted; the daemon preserves their stored values.
    pub fn to_request_config(&self) -> Result<Value, String> {
        let values = self.validate()?;
        let mut proxy = json!({
            "mode": self.proxy_mode,
            "url": self.proxy_url,
            "username": self.proxy_username,
        });
        if !self.proxy_password.is_empty() {
            proxy["password"] = json!(self.proxy_password);
        }
        Ok(json!({
            "downloads": {
                "default_directory": self.default_directory,
                "max_concurrent": values.max_concurrent,
                "max_connections_per_download": values.max_connections,
                "user_agent": self.user_agent,
            },
            "retry": {
                "max_attempts": values.retry_attempts,
                "base_delay_sec": values.retry_base_delay,
                "max_delay_sec": values.retry_max_delay,
            },
            "throttle": {
                "max_speed_bytes_per_sec": values.max_speed,
            },
            "timeouts": {
                "connect_sec": values.connect_timeout,
                "transfer_sec": values.transfer_timeout,
            },
            "ui": {
                "clipboard_monitor": self.clipboard_monitor,
                "theme": self.theme,
            },
            "proxy": proxy,
        }))
    }

    fn validate(&self) -> Result<ValidatedSettings, String> {
        if self.default_directory.trim().is_empty() {
            return Err("Choose a default download directory.".to_string());
        }
        validate_download_directory(&self.default_directory)?;
        if self.proxy_mode > 2 {
            return Err("Choose a valid proxy mode.".to_string());
        }
        if self.proxy_mode != 0 && !valid_proxy_url(&self.proxy_url) {
            return Err("Proxy URL must include a scheme and host.".to_string());
        }
        if !["system", "light", "dark"].contains(&self.theme.as_str()) {
            return Err("Choose a valid theme.".to_string());
        }
        if self.user_agent.trim().is_empty() {
            return Err("User agent must not be empty.".to_string());
        }
        let max_concurrent = parse_range(&self.max_concurrent, 1, 64)
            .ok_or_else(|| "Maximum concurrent downloads must be between 1 and 64.".to_string())?;
        let max_connections = parse_range(&self.max_connections, 1, 16)
            .ok_or_else(|| "Connections per download must be between 1 and 16.".to_string())?;
        let connect_timeout = parse_range(&self.connect_timeout, 1, 600)
            .ok_or_else(|| "Connect timeout must be between 1 and 600 seconds.".to_string())?;
        let transfer_timeout = parse_range(&self.transfer_timeout, 1, 3600)
            .ok_or_else(|| "Transfer timeout must be between 1 and 3600 seconds.".to_string())?;
        let retry_attempts = parse_range(&self.retry_attempts, 0, 100)
            .ok_or_else(|| "Maximum retry attempts must be between 0 and 100.".to_string())?;
        let retry_base_delay = parse_range(&self.retry_base_delay, 1, 3600)
            .ok_or_else(|| "Retry base delay must be between 1 and 3600 seconds.".to_string())?;
        let retry_max_delay = parse_range(&self.retry_max_delay, 1, 86400).ok_or_else(|| {
            "Retry maximum delay must be between 1 and 86400 seconds.".to_string()
        })?;
        if retry_max_delay < retry_base_delay {
            return Err("Retry maximum delay must not be shorter than the base delay.".to_string());
        }
        let max_speed = parse_range(&self.max_speed, 0, 1_000_000_000).ok_or_else(|| {
            "Global speed limit must be between 0 and 1000000000 bytes/sec.".to_string()
        })?;
        Ok(ValidatedSettings {
            max_concurrent,
            max_connections,
            connect_timeout,
            transfer_timeout,
            retry_attempts,
            retry_base_delay,
            retry_max_delay,
            max_speed,
        })
    }
}

struct ValidatedSettings {
    max_concurrent: i64,
    max_connections: i64,
    connect_timeout: i64,
    transfer_timeout: i64,
    retry_attempts: i64,
    retry_base_delay: i64,
    retry_max_delay: i64,
    max_speed: i64,
}

/// Parse a config reply (`{"ok":true,"version":N,"config":{...}}`) into the
/// editable settings plus the version used for optimistic concurrency.
pub fn parse_config_response(response: &Value) -> Result<(u64, UiSettings), String> {
    let ok = response.get("ok").and_then(Value::as_bool).unwrap_or(false);
    if !ok {
        return Err(response
            .get("error")
            .and_then(Value::as_str)
            .unwrap_or("The daemon rejected the settings.")
            .to_string());
    }
    let version = response
        .get("version")
        .and_then(Value::as_u64)
        .ok_or_else(|| "The daemon reply has no settings version.".to_string())?;
    let config = response
        .get("config")
        .ok_or_else(|| "The daemon reply has no settings object.".to_string())?;
    Ok((version, UiSettings::from_config(config)))
}

/// Build the `MSG_CONFIG_SET_V1` request for an edited settings snapshot.
pub fn config_request(base_version: u64, config: Value) -> Value {
    json!({
        "base_version": base_version,
        "config": config,
    })
}

fn group<'a>(value: &'a Value, key: &str) -> Option<&'a Value> {
    value.get(key).filter(|group| group.is_object())
}

/// Read an integer within `min..=max`, replacing `out` only when valid.
fn read_number(table: &Value, key: &str, min: i64, max: i64, out: &mut String) {
    if let Some(value) = table.get(key).and_then(Value::as_i64)
        && (min..=max).contains(&value)
    {
        *out = value.to_string();
    }
}

/// Whole-number parsing for the settings text fields.
fn parse_range(text: &str, min: i64, max: i64) -> Option<i64> {
    let trimmed = text.trim_start();
    if trimmed.is_empty() {
        return None;
    }
    let value = trimmed.parse::<i64>().ok()?;
    (min..=max).contains(&value).then_some(value)
}

fn validate_download_directory(directory: &str) -> Result<(), String> {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .ok_or_else(|| "HOME is not set; cannot validate the download directory.".to_string())?;
    let home = fs::canonicalize(&home)
        .map_err(|error| format!("Could not resolve the home directory: {error}"))?;
    let path = PathBuf::from(directory);
    if !path.is_absolute() {
        return Err("The default download directory must be an absolute path.".to_string());
    }
    fs::create_dir_all(&path)
        .map_err(|error| format!("Could not create download directory: {error}"))?;
    let resolved = fs::canonicalize(&path)
        .map_err(|error| format!("Could not resolve download directory: {error}"))?;
    if !resolved.starts_with(&home) {
        return Err(
            "The default download directory must be inside your home directory.".to_string(),
        );
    }
    Ok(())
}

fn valid_proxy_url(url: &str) -> bool {
    let Some((scheme, remainder)) = url.split_once("://") else {
        return false;
    };
    if !scheme
        .chars()
        .next()
        .is_some_and(|first| first.is_ascii_alphabetic())
        || !scheme.chars().all(|character| {
            character.is_ascii_alphanumeric() || matches!(character, '+' | '-' | '.')
        })
    {
        return false;
    }
    let Some(host) = remainder.split(['/', '?', '#']).next() else {
        return false;
    };
    !host.is_empty() && !host.starts_with(':')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn proxy_url_requires_scheme_and_host() {
        assert!(valid_proxy_url("http://localhost:8080"));
        assert!(valid_proxy_url("socks5://127.0.0.1:1080"));
        assert!(!valid_proxy_url("localhost:8080"));
        assert!(!valid_proxy_url("http:///path"));
    }

    #[test]
    fn config_reply_populates_fields_and_version() {
        let response = json!({
            "ok": true,
            "version": 12,
            "config": {
                "downloads": {
                    "default_directory": "/tmp",
                    "max_concurrent": 6,
                    "max_connections_per_download": 4,
                    "user_agent": "test/1"
                },
                "retry": {"max_attempts": 7, "base_delay_sec": 3, "max_delay_sec": 30},
                "throttle": {"max_speed_bytes_per_sec": 2048},
                "timeouts": {"connect_sec": 20, "transfer_sec": 90},
                "ui": {"clipboard_monitor": true, "theme": "dark"},
                "proxy": {"mode": 1, "url": "http://proxy:8080", "username": "u", "has_password": true}
            }
        });
        let (version, settings) = parse_config_response(&response).unwrap();
        assert_eq!(version, 12);
        assert_eq!(settings.default_directory, "/tmp");
        assert_eq!(settings.max_concurrent, "6");
        assert_eq!(settings.max_connections, "4");
        assert_eq!(settings.user_agent, "test/1");
        assert_eq!(settings.retry_attempts, "7");
        assert_eq!(settings.max_speed, "2048");
        assert_eq!(settings.connect_timeout, "20");
        assert!(settings.clipboard_monitor);
        assert_eq!(settings.theme, "dark");
        assert_eq!(settings.proxy_mode, 1);
        assert!(settings.has_stored_password);
        assert!(settings.proxy_password.is_empty());
    }

    #[test]
    fn config_reply_error_is_reported() {
        let response = json!({"ok": false, "version": 3, "error": "nope"});
        assert_eq!(parse_config_response(&response).unwrap_err(), "nope");
    }

    #[test]
    fn request_omits_password_when_field_is_empty() {
        let mut settings = UiSettings::default();
        settings.default_directory = "/tmp".to_string();
        // /tmp is outside HOME on most systems; use HOME instead.
        settings.default_directory = std::env::var("HOME").unwrap();
        let config = settings.to_request_config().unwrap();
        assert!(config["proxy"].get("password").is_none());
        assert!(config.get("post_actions").is_none());
    }

    #[test]
    fn request_includes_new_password() {
        let mut settings = UiSettings::default();
        settings.default_directory = std::env::var("HOME").unwrap();
        settings.proxy_password = "secret".to_string();
        let config = settings.to_request_config().unwrap();
        assert_eq!(config["proxy"]["password"], "secret");
    }

    #[test]
    fn request_rejects_out_of_range_numbers() {
        let mut settings = UiSettings::default();
        settings.default_directory = std::env::var("HOME").unwrap();
        settings.max_concurrent = "0".to_string();
        assert!(settings.to_request_config().is_err());
    }
}
