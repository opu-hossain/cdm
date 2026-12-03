use std::fs::{self, OpenOptions};
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::PathBuf;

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
    pub proxy_password: String,
    pub theme: String,
    /// Numeric fields are kept as text so partially typed values survive a
    /// repaint; [`UiSettings::save`] validates them.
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
    pub fn load() -> Self {
        let mut settings = Self::default();
        let Ok(text) = fs::read_to_string(config_path()) else {
            return settings;
        };
        let Ok(config) = text.parse::<toml::Value>() else {
            return settings;
        };
        let Some(table) = config.as_table() else {
            return settings;
        };

        if let Some(downloads) = table.get("downloads").and_then(toml::Value::as_table) {
            if let Some(directory) = downloads
                .get("default_directory")
                .and_then(toml::Value::as_str)
                && validate_download_directory(directory).is_ok()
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
            if let Some(agent) = downloads.get("user_agent").and_then(toml::Value::as_str)
                && !agent.is_empty()
            {
                settings.user_agent = agent.to_string();
            }
        }
        if let Some(retry) = table.get("retry").and_then(toml::Value::as_table) {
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
            // `config_init()` clamps the maximum delay up to the base delay.
            let base = settings.retry_base_delay.parse::<i64>().unwrap_or(1);
            let maximum = settings.retry_max_delay.parse::<i64>().unwrap_or(base);
            if maximum < base {
                settings.retry_max_delay = base.to_string();
            }
        }
        if let Some(throttle) = table.get("throttle").and_then(toml::Value::as_table) {
            read_number(
                throttle,
                "max_speed_bytes_per_sec",
                0,
                1_000_000_000,
                &mut settings.max_speed,
            );
        }
        if let Some(timeouts) = table.get("timeouts").and_then(toml::Value::as_table) {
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
        if let Some(ui) = table.get("ui").and_then(toml::Value::as_table) {
            if let Some(monitor) = ui.get("clipboard_monitor").and_then(toml::Value::as_bool) {
                settings.clipboard_monitor = monitor;
            }
            if let Some(theme) = ui.get("theme").and_then(toml::Value::as_str)
                && ["system", "light", "dark"].contains(&theme)
            {
                settings.theme = theme.to_string();
            }
        }
        if let Some(proxy) = table.get("proxy").and_then(toml::Value::as_table) {
            if let Some(mode) = proxy.get("mode").and_then(toml::Value::as_integer)
                && (0..=2).contains(&mode)
            {
                settings.proxy_mode = mode as u8;
            }
            if let Some(url) = proxy.get("url").and_then(toml::Value::as_str) {
                settings.proxy_url = url.to_string();
            }
            if let Some(username) = proxy.get("username").and_then(toml::Value::as_str) {
                settings.proxy_username = username.to_string();
            }
            if let Some(password) = proxy.get("password").and_then(toml::Value::as_str) {
                settings.proxy_password = password.to_string();
            }
        }
        settings
    }

    pub fn save(&self) -> Result<(), String> {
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

        let path = config_path();
        let mut config = match fs::read_to_string(&path) {
            Ok(text) => text
                .parse::<toml::Value>()
                .map_err(|error| format!("Could not parse config.toml: {error}"))?,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                toml::Value::Table(toml::Table::new())
            }
            Err(error) => return Err(format!("Could not read config.toml: {error}")),
        };
        let root = config
            .as_table_mut()
            .ok_or_else(|| "config.toml root must be a table.".to_string())?;

        let downloads = root
            .entry("downloads")
            .or_insert_with(|| toml::Value::Table(toml::Table::new()))
            .as_table_mut()
            .ok_or_else(|| "[downloads] must be a table.".to_string())?;
        downloads.insert(
            "default_directory".to_string(),
            toml::Value::String(self.default_directory.clone()),
        );
        downloads.insert(
            "max_concurrent".to_string(),
            toml::Value::Integer(max_concurrent),
        );
        downloads.insert(
            "max_connections_per_download".to_string(),
            toml::Value::Integer(max_connections),
        );
        downloads.insert(
            "user_agent".to_string(),
            toml::Value::String(self.user_agent.clone()),
        );

        let retry = root
            .entry("retry")
            .or_insert_with(|| toml::Value::Table(toml::Table::new()))
            .as_table_mut()
            .ok_or_else(|| "[retry] must be a table.".to_string())?;
        retry.insert(
            "max_attempts".to_string(),
            toml::Value::Integer(retry_attempts),
        );
        retry.insert(
            "base_delay_sec".to_string(),
            toml::Value::Integer(retry_base_delay),
        );
        retry.insert(
            "max_delay_sec".to_string(),
            toml::Value::Integer(retry_max_delay),
        );

        let throttle = root
            .entry("throttle")
            .or_insert_with(|| toml::Value::Table(toml::Table::new()))
            .as_table_mut()
            .ok_or_else(|| "[throttle] must be a table.".to_string())?;
        throttle.insert(
            "max_speed_bytes_per_sec".to_string(),
            toml::Value::Integer(max_speed),
        );

        let timeouts = root
            .entry("timeouts")
            .or_insert_with(|| toml::Value::Table(toml::Table::new()))
            .as_table_mut()
            .ok_or_else(|| "[timeouts] must be a table.".to_string())?;
        timeouts.insert(
            "connect_sec".to_string(),
            toml::Value::Integer(connect_timeout),
        );
        timeouts.insert(
            "transfer_sec".to_string(),
            toml::Value::Integer(transfer_timeout),
        );

        let ui = root
            .entry("ui")
            .or_insert_with(|| toml::Value::Table(toml::Table::new()))
            .as_table_mut()
            .ok_or_else(|| "[ui] must be a table.".to_string())?;
        ui.insert(
            "clipboard_monitor".to_string(),
            toml::Value::Boolean(self.clipboard_monitor),
        );
        ui.insert("theme".to_string(), toml::Value::String(self.theme.clone()));

        let proxy = root
            .entry("proxy")
            .or_insert_with(|| toml::Value::Table(toml::Table::new()))
            .as_table_mut()
            .ok_or_else(|| "[proxy] must be a table.".to_string())?;
        proxy.insert(
            "mode".to_string(),
            toml::Value::Integer(self.proxy_mode.into()),
        );
        proxy.insert(
            "url".to_string(),
            toml::Value::String(self.proxy_url.clone()),
        );
        proxy.insert(
            "username".to_string(),
            toml::Value::String(self.proxy_username.clone()),
        );
        proxy.insert(
            "password".to_string(),
            toml::Value::String(self.proxy_password.clone()),
        );

        let serialized = toml::to_string(&config)
            .map_err(|error| format!("Could not serialize config.toml: {error}"))?;
        let parent = path
            .parent()
            .ok_or_else(|| "Config path has no parent directory.".to_string())?;
        fs::create_dir_all(parent)
            .map_err(|error| format!("Could not create config directory: {error}"))?;
        let temporary = path.with_extension(format!("toml.{}.tmp", std::process::id()));
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&temporary)
            .map_err(|error| format!("Could not create temporary config: {error}"))?;
        let result = file
            .write_all(serialized.as_bytes())
            .and_then(|_| file.sync_all())
            .and_then(|_| fs::rename(&temporary, &path));
        if let Err(error) = result {
            let _ = fs::remove_file(&temporary);
            return Err(format!("Could not save config.toml: {error}"));
        }
        Ok(())
    }
}

/// Read an integer within `min..=max`, replacing `out` only when valid.
fn read_number(table: &toml::Table, key: &str, min: i64, max: i64, out: &mut String) {
    if let Some(value) = table.get(key).and_then(toml::Value::as_integer)
        && (min..=max).contains(&value)
    {
        *out = value.to_string();
    }
}

/// `strtol`-style whole number parsing for the settings text fields.
fn parse_range(text: &str, min: i64, max: i64) -> Option<i64> {
    let trimmed = text.trim_start();
    if trimmed.is_empty() {
        return None;
    }
    let value = trimmed.parse::<i64>().ok()?;
    (min..=max).contains(&value).then_some(value)
}

fn config_path() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/tmp"))
        .join(".local/share/cdm/config.toml")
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
    !host.is_empty()
        && !host.starts_with(':')
        && !host.chars().any(|character| {
            character.is_ascii_whitespace() || character.is_ascii_control() || character == '@'
        })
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
}
