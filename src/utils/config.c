// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Opu Hossain

#include "config.h"
#include "../platform/file_io.h"
#include "../platform/thread.h"
#include "../vendor/cJSON.h"
#include "../vendor/tomlc17.h"
#include "log.h"

#include <ctype.h>
#include <fcntl.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <threads.h>
#include <unistd.h>

/* Defaults */
#define DEFAULT_MAX_CONCURRENT 3
#define DEFAULT_RETRY_MAX_ATTEMPTS 5
#define DEFAULT_RETRY_BASE_DELAY_SEC 2
#define DEFAULT_RETRY_MAX_DELAY_SEC 60
#define DEFAULT_MAX_SPEED_BPS 0
#define DEFAULT_MAX_CONNECTIONS 8
#define DEFAULT_CONNECT_TIMEOUT_SEC 10
#define DEFAULT_TRANSFER_TIMEOUT_SEC 30
#define DEFAULT_USER_AGENT "cdm/0.1"

/* Global state (initialised once) */
static int g_max_concurrent = DEFAULT_MAX_CONCURRENT;
static char g_default_dir[1024] = {0};
static int g_retry_max_attempts = DEFAULT_RETRY_MAX_ATTEMPTS;
static int g_retry_base_delay_sec = DEFAULT_RETRY_BASE_DELAY_SEC;
static int g_retry_max_delay_sec = DEFAULT_RETRY_MAX_DELAY_SEC;
static uint64_t g_max_speed_bps = DEFAULT_MAX_SPEED_BPS;
static ProxyMode g_proxy_mode = PROXY_NONE;
static char g_proxy_url[512];
static char g_proxy_username[128];
static char g_proxy_password[256];
static int g_max_connections = DEFAULT_MAX_CONNECTIONS;
static char g_user_agent[256] = DEFAULT_USER_AGENT;
/* Config reload writes, engine workers read, under g_network_mutex. */
static int g_connect_timeout_sec = DEFAULT_CONNECT_TIMEOUT_SEC;
static int g_transfer_timeout_sec = DEFAULT_TRANSFER_TIMEOUT_SEC;
/* Daemon scheduler and GUI config writes each run on their process main thread. */
static bool g_allow_shutdown;
static bool g_allow_sleep;
static bool g_allow_command;
/* Daemon-owned; read by the clipboard monitor under the config lock. */
static bool g_clipboard_monitor;
/* Shared config snapshots and reload protect this setting with g_network_mutex. */
static char g_ui_theme[8] = "system";
static char g_ui_locale[8] = "en";
/* Config reload writes and engine workers read under g_network_mutex. */
static char g_scanner_command[1024];
static char g_scanner_args[2048];
static dm_mutex_t g_network_mutex;
static once_flag g_network_once = ONCE_FLAG_INIT;
/* Bumped whenever a configuration is applied; guarded by g_network_mutex. */
static uint64_t g_config_version = 0;
/* Config path used by the last init/save; guarded by g_network_mutex. */
static char g_config_path[1024] = {0};

static void init_network_mutex(void) { dm_mutex_init(&g_network_mutex); }
static void ensure_network_mutex(void) {
  call_once(&g_network_once, init_network_mutex);
}

/* Bounded string copy: always NUL-terminates and never writes past dst_size. */
static void copy_string(char *dst, size_t dst_size, const char *src) {
  if (dst == NULL || dst_size == 0)
    return;
  snprintf(dst, dst_size, "%s", src != NULL ? src : "");
}

static void default_download_dir(char *out, size_t out_size) {
#ifdef _WIN32
  const char *home = getenv("USERPROFILE");
  const char sep = '\\';
#else
  const char *home = getenv("HOME");
  const char sep = '/';
#endif
  snprintf(out, out_size, "%s%cDownloads", home ? home : ".", sep);
  file_ensure_directory(out);
}

static void defaults_for(DownloadManagerConfig *config, char *dir,
                         size_t dir_size) {
  memset(config, 0, sizeof(*config));
  default_download_dir(dir, dir_size);
  config->default_download_dir = dir;
  config->max_concurrent_downloads = DEFAULT_MAX_CONCURRENT;
  config->retry_max_attempts = DEFAULT_RETRY_MAX_ATTEMPTS;
  config->retry_base_delay_sec = DEFAULT_RETRY_BASE_DELAY_SEC;
  config->retry_max_delay_sec = DEFAULT_RETRY_MAX_DELAY_SEC;
  config->max_speed_bytes_per_sec = DEFAULT_MAX_SPEED_BPS;
  config->max_connections_per_download = DEFAULT_MAX_CONNECTIONS;
  snprintf(config->user_agent, sizeof(config->user_agent), "%s",
           DEFAULT_USER_AGENT);
  config->connect_timeout_sec = DEFAULT_CONNECT_TIMEOUT_SEC;
  config->transfer_timeout_sec = DEFAULT_TRANSFER_TIMEOUT_SEC;
  snprintf(config->ui_theme, sizeof(config->ui_theme), "%s", "system");
  snprintf(config->ui_locale, sizeof(config->ui_locale), "%s", "en");
}

static void get_config_path(char *out, size_t out_size) {
#ifdef _WIN32
  const char *home = getenv("USERPROFILE");
#else
  const char *home = getenv("HOME");
#endif
  snprintf(out, out_size, "%s/.local/share/cdm/config.toml",
           home ? home : "/tmp");
}

/* Helpers */

static void read_int(toml_datum_t tab, const char *key, int *out) {
  if (tab.type != TOML_TABLE)
    return;
  toml_datum_t d = toml_get(tab, key);
  if (d.type == TOML_INT64)
    *out = (int)d.u.int64;
}

static void read_u64(toml_datum_t tab, const char *key, uint64_t *out) {
  if (tab.type != TOML_TABLE)
    return;
  toml_datum_t d = toml_get(tab, key);
  if (d.type == TOML_INT64)
    *out = (uint64_t)d.u.int64;
}

static void read_bool(toml_datum_t tab, const char *key, bool *out) {
  if (tab.type != TOML_TABLE)
    return;
  toml_datum_t value = toml_get(tab, key);
  if (value.type == TOML_BOOLEAN)
    *out = value.u.boolean;
}

static void read_string(toml_datum_t tab, const char *key, char *out,
                        size_t out_size) {
  if (tab.type != TOML_TABLE)
    return;
  toml_datum_t d = toml_get(tab, key);
  if (d.type == TOML_STRING) {
    copy_string(out, out_size, d.u.str.ptr);
    /* tomlc17 owns the string memory; freed via toml_free() */
  }
}

static bool proxy_url_valid(const char *url) {
  if (!url || !isalpha((unsigned char)url[0]))
    return false;
  const char *separator = strstr(url, "://");
  if (!separator || separator == url)
    return false;
  for (const char *p = url; p < separator; p++)
    if (!isalnum((unsigned char)*p) && *p != '+' && *p != '-' && *p != '.')
      return false;
  const char *host = separator + 3;
  if (!*host || *host == ':' || *host == '/' || *host == '?' || *host == '#')
    return false;
  for (const char *p = host; *p; p++) {
    if (isspace((unsigned char)*p) || (unsigned char)*p < 32 || *p == '@')
      return false;
    if (*p == '/' || *p == '?' || *p == '#')
      break;
  }
  return true;
}

static bool write_toml_string(FILE *fp, const char *value) {
  if (fputc('"', fp) == EOF)
    return false;
  for (const unsigned char *p = (const unsigned char *)value; *p; p++) {
    const char *escape = NULL;
    if (*p == '"')
      escape = "\\\"";
    else if (*p == '\\')
      escape = "\\\\";
    else if (*p == '\n')
      escape = "\\n";
    else if (*p == '\r')
      escape = "\\r";
    else if (*p == '\t')
      escape = "\\t";
    if (escape) {
      if (fputs(escape, fp) == EOF)
        return false;
    } else if (*p < 32 || fputc(*p, fp) == EOF) {
      return false;
    }
  }
  return fputc('"', fp) != EOF;
}

static bool default_dir_is_usable(const char *path) {
  if (!path || path[0] == '\0')
    return false;

  const char *home = getenv("HOME");
  if (!home || home[0] == '\0')
    return false;

  size_t home_len = strlen(home);
  if (strncmp(path, home, home_len) != 0)
    return false;
  if (path[home_len] != '\0' && path[home_len] != '/')
    return false;

  if (file_ensure_directory(path) != 0)
    return false;

  char *resolved = realpath(path, NULL);
  if (!resolved)
    return false;
  free(resolved);
  return true;
}

/* Public API */

static void clamp_config(DownloadManagerConfig *config) {
  if (config->max_concurrent_downloads < 1)
    config->max_concurrent_downloads = 1;
  if (config->max_concurrent_downloads > 64)
    config->max_concurrent_downloads = 64;
  if (config->retry_max_attempts < 0)
    config->retry_max_attempts = 0;
  if (config->retry_max_attempts > 100)
    config->retry_max_attempts = 100;
  if (config->retry_base_delay_sec < 1)
    config->retry_base_delay_sec = 1;
  if (config->retry_base_delay_sec > 3600)
    config->retry_base_delay_sec = 3600;
  if (config->retry_max_delay_sec < config->retry_base_delay_sec)
    config->retry_max_delay_sec = config->retry_base_delay_sec;
  if (config->retry_max_delay_sec > 86400)
    config->retry_max_delay_sec = 86400;
  if (config->max_connections_per_download < 1)
    config->max_connections_per_download = 1;
  if (config->max_connections_per_download > 16)
    config->max_connections_per_download = 16;
  if (!config->user_agent[0])
    copy_string(config->user_agent, sizeof(config->user_agent),
                DEFAULT_USER_AGENT);
  if (config->connect_timeout_sec < 1)
    config->connect_timeout_sec = 1;
  if (config->connect_timeout_sec > 600)
    config->connect_timeout_sec = 600;
  if (config->transfer_timeout_sec < 1)
    config->transfer_timeout_sec = 1;
  if (config->transfer_timeout_sec > 3600)
    config->transfer_timeout_sec = 3600;
}

/**
 * Publish a complete configuration under one lock and bump the version.
 * Readers always observe one consistent snapshot, never a half-applied file.
 */
static void apply_config(const char *path,
                         const DownloadManagerConfig *config) {
  ensure_network_mutex();
  dm_mutex_lock(&g_network_mutex);
  g_max_concurrent = config->max_concurrent_downloads;
  copy_string(g_default_dir, sizeof(g_default_dir),
              config->default_download_dir);
  g_retry_max_attempts = config->retry_max_attempts;
  g_retry_base_delay_sec = config->retry_base_delay_sec;
  g_retry_max_delay_sec = config->retry_max_delay_sec;
  g_max_speed_bps = config->max_speed_bytes_per_sec;
  g_allow_shutdown = config->allow_shutdown;
  g_allow_sleep = config->allow_sleep;
  g_allow_command = config->allow_command;
  g_clipboard_monitor = config->clipboard_monitor;
  copy_string(g_ui_theme, sizeof(g_ui_theme), config->ui_theme);
  copy_string(g_ui_locale, sizeof(g_ui_locale), config->ui_locale);
  copy_string(g_scanner_command, sizeof(g_scanner_command),
              config->scanner_command);
  copy_string(g_scanner_args, sizeof(g_scanner_args), config->scanner_args);
  g_proxy_mode = config->proxy_mode;
  copy_string(g_proxy_url, sizeof(g_proxy_url), config->proxy_url);
  copy_string(g_proxy_username, sizeof(g_proxy_username),
              config->proxy_username);
  copy_string(g_proxy_password, sizeof(g_proxy_password),
              config->proxy_password);
  g_max_connections = config->max_connections_per_download;
  copy_string(g_user_agent, sizeof(g_user_agent), config->user_agent);
  g_connect_timeout_sec = config->connect_timeout_sec;
  g_transfer_timeout_sec = config->transfer_timeout_sec;
  if (path)
    copy_string(g_config_path, sizeof(g_config_path), path);
  g_config_version++;
  dm_mutex_unlock(&g_network_mutex);
}

void config_init(const char *path) {
  char resolved_path[1024];
  if (!path) {
    get_config_path(resolved_path, sizeof(resolved_path));
    path = resolved_path;
  }

  char default_dir[1024];
  DownloadManagerConfig loaded;
  defaults_for(&loaded, default_dir, sizeof(default_dir));

  FILE *fp = fopen(path, "r");
  if (!fp) {
    LOG_INFO("No config file at %s, using defaults", path);
    clamp_config(&loaded);
    apply_config(path, &loaded);
    return;
  }

  toml_result_t result = toml_parse_file(fp);
  fclose(fp);

  if (!result.ok) {
    LOG_WARN("Config file %s failed to parse (%s), using defaults", path,
             result.errmsg);
    clamp_config(&loaded);
    apply_config(path, &loaded);
    return;
  }

  toml_datum_t root = result.toptab;

  toml_datum_t downloads = toml_get(root, "downloads");
  read_int(downloads, "max_concurrent", &loaded.max_concurrent_downloads);
  read_int(downloads, "max_connections_per_download",
           &loaded.max_connections_per_download);
  read_string(downloads, "user_agent", loaded.user_agent,
              sizeof(loaded.user_agent));
  char configured_default_dir[sizeof(default_dir)] = {0};
  read_string(downloads, "default_directory", configured_default_dir,
              sizeof(configured_default_dir));
  if (configured_default_dir[0] != '\0' &&
      default_dir_is_usable(configured_default_dir)) {
    copy_string(default_dir, sizeof(default_dir), configured_default_dir);
  } else if (configured_default_dir[0] != '\0') {
    LOG_WARN("Ignoring invalid default_directory '%s'; using '%s'",
             configured_default_dir, default_dir);
  }

  toml_datum_t retry = toml_get(root, "retry");
  read_int(retry, "max_attempts", &loaded.retry_max_attempts);
  read_int(retry, "base_delay_sec", &loaded.retry_base_delay_sec);
  read_int(retry, "max_delay_sec", &loaded.retry_max_delay_sec);

  toml_datum_t throttle = toml_get(root, "throttle");
  read_u64(throttle, "max_speed_bytes_per_sec",
           &loaded.max_speed_bytes_per_sec);

  toml_datum_t actions = toml_get(root, "post_actions");
  read_bool(actions, "allow_shutdown", &loaded.allow_shutdown);
  read_bool(actions, "allow_sleep", &loaded.allow_sleep);
  read_bool(actions, "allow_command", &loaded.allow_command);

  toml_datum_t ui = toml_get(root, "ui");
  read_bool(ui, "clipboard_monitor", &loaded.clipboard_monitor);
  char ui_theme[8] = {0};
  read_string(ui, "theme", ui_theme, sizeof(ui_theme));
  if (strcmp(ui_theme, "system") == 0 || strcmp(ui_theme, "light") == 0 ||
      strcmp(ui_theme, "dark") == 0)
    copy_string(loaded.ui_theme, sizeof(loaded.ui_theme), ui_theme);
  char ui_locale[sizeof(loaded.ui_locale)] = {0};
  read_string(ui, "locale", ui_locale, sizeof(ui_locale));
  if (strcmp(ui_locale, "en") == 0 || strcmp(ui_locale, "es") == 0)
    copy_string(loaded.ui_locale, sizeof(loaded.ui_locale), ui_locale);

  toml_datum_t security = toml_get(root, "security");
  read_string(security, "scanner_command", loaded.scanner_command,
              sizeof(loaded.scanner_command));
  read_string(security, "scanner_args", loaded.scanner_args,
              sizeof(loaded.scanner_args));

  toml_datum_t timeouts = toml_get(root, "timeouts");
  read_int(timeouts, "connect_sec", &loaded.connect_timeout_sec);
  read_int(timeouts, "transfer_sec", &loaded.transfer_timeout_sec);

  toml_datum_t proxy = toml_get(root, "proxy");
  ProxyMode proxy_mode = PROXY_NONE;
  char proxy_url[sizeof(loaded.proxy_url)] = {0};
  char proxy_username[sizeof(loaded.proxy_username)] = {0};
  char proxy_password[sizeof(loaded.proxy_password)] = {0};
  if (proxy.type == TOML_TABLE) {
    toml_datum_t mode = toml_get(proxy, "mode");
    if (mode.type == TOML_INT64) {
      if (mode.u.int64 >= PROXY_NONE && mode.u.int64 <= PROXY_SOCKS5)
        proxy_mode = (ProxyMode)mode.u.int64;
      else
        LOG_WARN("Invalid proxy mode; using no proxy");
    }
    read_string(proxy, "url", proxy_url, sizeof(proxy_url));
    read_string(proxy, "username", proxy_username, sizeof(proxy_username));
    read_string(proxy, "password", proxy_password, sizeof(proxy_password));
    if (proxy_mode != PROXY_NONE && !proxy_url_valid(proxy_url)) {
      LOG_WARN("Proxy URL needs a scheme and host; using no proxy");
      proxy_mode = PROXY_NONE;
    }
  }
  loaded.proxy_mode = proxy_mode;
  copy_string(loaded.proxy_url, sizeof(loaded.proxy_url), proxy_url);
  copy_string(loaded.proxy_username, sizeof(loaded.proxy_username),
              proxy_username);
  copy_string(loaded.proxy_password, sizeof(loaded.proxy_password),
              proxy_password);

  toml_free(result);

  clamp_config(&loaded);
  apply_config(path, &loaded);
  LOG_INFO("Loaded config from %s", path);
}

uint64_t config_version(void) {
  ensure_network_mutex();
  dm_mutex_lock(&g_network_mutex);
  uint64_t version = g_config_version;
  dm_mutex_unlock(&g_network_mutex);
  return version;
}

void config_get_file_path(char *out, size_t out_size) {
  if (!out || out_size == 0)
    return;
  ensure_network_mutex();
  dm_mutex_lock(&g_network_mutex);
  if (g_config_path[0] != '\0')
    copy_string(out, out_size, g_config_path);
  else
    get_config_path(out, out_size);
  dm_mutex_unlock(&g_network_mutex);
}

int config_get_max_concurrent_downloads(void) {
  ensure_network_mutex();
  dm_mutex_lock(&g_network_mutex);
  int value = g_max_concurrent;
  dm_mutex_unlock(&g_network_mutex);
  return value;
}

const char *config_get_default_download_dir(void) {
  /* Returned pointer remains valid until the next successful config apply. */
  ensure_network_mutex();
  dm_mutex_lock(&g_network_mutex);
  const char *value = g_default_dir;
  dm_mutex_unlock(&g_network_mutex);
  return value;
}

int config_get_retry_max_attempts(void) {
  ensure_network_mutex();
  dm_mutex_lock(&g_network_mutex);
  int value = g_retry_max_attempts;
  dm_mutex_unlock(&g_network_mutex);
  return value;
}

int config_get_retry_base_delay_sec(void) {
  ensure_network_mutex();
  dm_mutex_lock(&g_network_mutex);
  int value = g_retry_base_delay_sec;
  dm_mutex_unlock(&g_network_mutex);
  return value;
}

int config_get_retry_max_delay_sec(void) {
  ensure_network_mutex();
  dm_mutex_lock(&g_network_mutex);
  int value = g_retry_max_delay_sec;
  dm_mutex_unlock(&g_network_mutex);
  return value;
}

uint64_t config_get_max_speed_bytes_per_sec(void) {
  ensure_network_mutex();
  dm_mutex_lock(&g_network_mutex);
  uint64_t value = g_max_speed_bps;
  dm_mutex_unlock(&g_network_mutex);
  return value;
}

bool config_post_action_enabled(const char *action) {
  if (!action)
    return false;
  ensure_network_mutex();
  dm_mutex_lock(&g_network_mutex);
  bool enabled = strcmp(action, "shutdown") == 0   ? g_allow_shutdown
                 : strcmp(action, "sleep") == 0    ? g_allow_sleep
                 : strcmp(action, "command") == 0  ? g_allow_command
                                                   : false;
  dm_mutex_unlock(&g_network_mutex);
  return enabled;
}

void config_get(DownloadManagerConfig *out) {
  if (!out)
    return;
  ensure_network_mutex();
  dm_mutex_lock(&g_network_mutex);
  out->max_concurrent_downloads = g_max_concurrent;
  out->default_download_dir = g_default_dir;
  out->retry_max_attempts = g_retry_max_attempts;
  out->retry_base_delay_sec = g_retry_base_delay_sec;
  out->retry_max_delay_sec = g_retry_max_delay_sec;
  out->max_speed_bytes_per_sec = g_max_speed_bps;
  out->allow_shutdown = g_allow_shutdown;
  out->allow_sleep = g_allow_sleep;
  out->allow_command = g_allow_command;
  out->clipboard_monitor = g_clipboard_monitor;
  copy_string(out->ui_theme, sizeof(out->ui_theme), g_ui_theme);
  copy_string(out->ui_locale, sizeof(out->ui_locale), g_ui_locale);
  copy_string(out->scanner_command, sizeof(out->scanner_command),
              g_scanner_command);
  copy_string(out->scanner_args, sizeof(out->scanner_args), g_scanner_args);
  out->proxy_mode = g_proxy_mode;
  copy_string(out->proxy_url, sizeof(out->proxy_url), g_proxy_url);
  copy_string(out->proxy_username, sizeof(out->proxy_username),
              g_proxy_username);
  copy_string(out->proxy_password, sizeof(out->proxy_password),
              g_proxy_password);
  out->max_connections_per_download = g_max_connections;
  copy_string(out->user_agent, sizeof(out->user_agent), g_user_agent);
  out->connect_timeout_sec = g_connect_timeout_sec;
  out->transfer_timeout_sec = g_transfer_timeout_sec;
  dm_mutex_unlock(&g_network_mutex);
}

/**
 * Copy a fully owned snapshot, including the default directory string. The
 * caller-owned buffer keeps `default_download_dir` valid after the lock is
 * released, which `config_get()` cannot guarantee because it points at the
 * shared buffer.
 */
static void config_snapshot(DownloadManagerConfig *out, char *directory,
                            size_t directory_size) {
  ensure_network_mutex();
  dm_mutex_lock(&g_network_mutex);
  copy_string(directory, directory_size, g_default_dir);
  out->default_download_dir = directory;
  out->max_concurrent_downloads = g_max_concurrent;
  out->retry_max_attempts = g_retry_max_attempts;
  out->retry_base_delay_sec = g_retry_base_delay_sec;
  out->retry_max_delay_sec = g_retry_max_delay_sec;
  out->max_speed_bytes_per_sec = g_max_speed_bps;
  out->allow_shutdown = g_allow_shutdown;
  out->allow_sleep = g_allow_sleep;
  out->allow_command = g_allow_command;
  out->clipboard_monitor = g_clipboard_monitor;
  copy_string(out->ui_theme, sizeof(out->ui_theme), g_ui_theme);
  copy_string(out->ui_locale, sizeof(out->ui_locale), g_ui_locale);
  copy_string(out->scanner_command, sizeof(out->scanner_command),
              g_scanner_command);
  copy_string(out->scanner_args, sizeof(out->scanner_args), g_scanner_args);
  out->proxy_mode = g_proxy_mode;
  copy_string(out->proxy_url, sizeof(out->proxy_url), g_proxy_url);
  copy_string(out->proxy_username, sizeof(out->proxy_username),
              g_proxy_username);
  copy_string(out->proxy_password, sizeof(out->proxy_password),
              g_proxy_password);
  out->max_connections_per_download = g_max_connections;
  copy_string(out->user_agent, sizeof(out->user_agent), g_user_agent);
  out->connect_timeout_sec = g_connect_timeout_sec;
  out->transfer_timeout_sec = g_transfer_timeout_sec;
  dm_mutex_unlock(&g_network_mutex);
}

bool config_validate(const DownloadManagerConfig *config) {
  if (!config || !config->default_download_dir)
    return false;
  return !(config->max_concurrent_downloads < 1 ||
      config->max_concurrent_downloads > 64 ||
      config->retry_max_attempts < 0 ||
      config->retry_max_attempts > 100 ||
      config->retry_base_delay_sec < 1 ||
      config->retry_base_delay_sec > 3600 ||
      config->retry_max_delay_sec < config->retry_base_delay_sec ||
      config->retry_max_delay_sec > 86400 ||
      config->default_download_dir[0] == '\0' ||
      !default_dir_is_usable(config->default_download_dir) ||
      config->proxy_mode < PROXY_NONE || config->proxy_mode > PROXY_SOCKS5 ||
      !memchr(config->proxy_url, '\0', sizeof(config->proxy_url)) ||
      !memchr(config->proxy_username, '\0', sizeof(config->proxy_username)) ||
      !memchr(config->proxy_password, '\0', sizeof(config->proxy_password)) ||
      (config->proxy_mode != PROXY_NONE &&
       !proxy_url_valid(config->proxy_url)) ||
      config->max_connections_per_download < 1 ||
      config->max_connections_per_download > 16 ||
      !memchr(config->user_agent, '\0', sizeof(config->user_agent)) ||
      !config->user_agent[0] ||
      !memchr(config->ui_theme, '\0', sizeof(config->ui_theme)) ||
      (strcmp(config->ui_theme, "system") != 0 &&
       strcmp(config->ui_theme, "light") != 0 &&
       strcmp(config->ui_theme, "dark") != 0) ||
      !memchr(config->ui_locale, '\0', sizeof(config->ui_locale)) ||
      (strcmp(config->ui_locale, "en") != 0 &&
       strcmp(config->ui_locale, "es") != 0) ||
      !memchr(config->scanner_command, '\0',
              sizeof(config->scanner_command)) ||
      !memchr(config->scanner_args, '\0', sizeof(config->scanner_args)) ||
      config->connect_timeout_sec < 1 ||
      config->connect_timeout_sec > 600 ||
      config->transfer_timeout_sec < 1 ||
      config->transfer_timeout_sec > 3600);
}

static bool write_config_toml(FILE *fp, const DownloadManagerConfig *config) {
  if (fprintf(fp, "[downloads]\nmax_concurrent = %d\ndefault_directory = ",
              config->max_concurrent_downloads) < 0 ||
      !write_toml_string(fp, config->default_download_dir) ||
      fprintf(fp,
              "\nmax_connections_per_download = %d\nuser_agent = ",
              config->max_connections_per_download) < 0 ||
      !write_toml_string(fp, config->user_agent))
    return false;
  if (fprintf(fp,
              "\n\n[retry]\nmax_attempts = %d\nbase_delay_sec = %d\n"
              "max_delay_sec = %d\n\n[throttle]\nmax_speed_bytes_per_sec = %llu\n"
              "\n[timeouts]\nconnect_sec = %d\ntransfer_sec = %d\n",
              config->retry_max_attempts, config->retry_base_delay_sec,
              config->retry_max_delay_sec,
              (unsigned long long)config->max_speed_bytes_per_sec,
              config->connect_timeout_sec,
              config->transfer_timeout_sec) < 0)
    return false;
  if (fprintf(fp,
              "\n[post_actions]\nallow_shutdown = %s\n"
              "allow_sleep = %s\nallow_command = %s\n",
              config->allow_shutdown ? "true" : "false",
              config->allow_sleep ? "true" : "false",
              config->allow_command ? "true" : "false") < 0)
    return false;
  if (fprintf(fp,
              "\n[ui]\nclipboard_monitor = %s\ntheme = ",
              config->clipboard_monitor ? "true" : "false") < 0 ||
      !write_toml_string(fp, config->ui_theme) || fputs("\nlocale = ", fp) == EOF ||
      !write_toml_string(fp, config->ui_locale))
    return false;
  if (fputs("\n\n[security]\nscanner_command = ", fp) == EOF ||
      !write_toml_string(fp, config->scanner_command) ||
      fputs("\nscanner_args = ", fp) == EOF ||
      !write_toml_string(fp, config->scanner_args))
    return false;
  if (fputs("\n\n[proxy]\nmode = ", fp) == EOF ||
      fprintf(fp, "%d\nurl = ", (int)config->proxy_mode) < 0 ||
      !write_toml_string(fp, config->proxy_url) ||
      fputs("\nusername = ", fp) == EOF ||
      !write_toml_string(fp, config->proxy_username) ||
      fputs("\npassword = ", fp) == EOF ||
      !write_toml_string(fp, config->proxy_password) || fputc('\n', fp) == EOF)
    return false;
  return true;
}

/**
 * Write config.toml through a same-directory temporary file, fsync, and
 * rename. A crash leaves either the old file or the new one, never a torn
 * file. The file is created 0600 because it can hold proxy credentials.
 */
static bool write_config_atomic(const DownloadManagerConfig *config) {
  char path[1024];
  get_config_path(path, sizeof(path));
  char directory[1024];
#ifdef _WIN32
  const char *home = getenv("USERPROFILE");
#else
  const char *home = getenv("HOME");
#endif
  snprintf(directory, sizeof(directory), "%s/.local/share/cdm",
           home ? home : "/tmp");
  if (file_ensure_directory(directory) != 0)
    return false;

  char temporary[1200];
  int written = snprintf(temporary, sizeof(temporary), "%s.tmp.XXXXXX", path);
  if (written < 0 || (size_t)written >= sizeof(temporary))
    return false;

  int fd = mkstemp(temporary);
  if (fd < 0)
    return false;
  (void)fchmod(fd, S_IRUSR | S_IWUSR);

  FILE *fp = fdopen(fd, "w");
  if (!fp) {
    close(fd);
    unlink(temporary);
    return false;
  }
  bool ok = write_config_toml(fp, config);
  if (ok && fflush(fp) != 0)
    ok = false;
  if (ok && fsync(fileno(fp)) != 0)
    ok = false;
  if (fclose(fp) != 0)
    ok = false;
  if (ok && rename(temporary, path) != 0)
    ok = false;
  if (!ok) {
    unlink(temporary);
    return false;
  }

  int dirfd = open(directory, O_RDONLY);
  if (dirfd >= 0) {
    (void)fsync(dirfd);
    close(dirfd);
  }
  return true;
}

bool config_save(const DownloadManagerConfig *config) {
  if (!config_validate(config))
    return false;
  if (!write_config_atomic(config))
    return false;
  config_init(NULL);
  return true;
}

/* JSON representation ---------------------------------------------------- */

static cJSON *config_json_object(const DownloadManagerConfig *config,
                                 bool include_password) {
  cJSON *root = cJSON_CreateObject();
  if (!root)
    return NULL;

  cJSON *downloads = cJSON_AddObjectToObject(root, "downloads");
  cJSON_AddNumberToObject(downloads, "max_concurrent",
                          config->max_concurrent_downloads);
  cJSON_AddStringToObject(downloads, "default_directory",
                          config->default_download_dir);
  cJSON_AddNumberToObject(downloads, "max_connections_per_download",
                          config->max_connections_per_download);
  cJSON_AddStringToObject(downloads, "user_agent", config->user_agent);

  cJSON *retry = cJSON_AddObjectToObject(root, "retry");
  cJSON_AddNumberToObject(retry, "max_attempts", config->retry_max_attempts);
  cJSON_AddNumberToObject(retry, "base_delay_sec",
                          config->retry_base_delay_sec);
  cJSON_AddNumberToObject(retry, "max_delay_sec",
                          config->retry_max_delay_sec);

  cJSON *throttle = cJSON_AddObjectToObject(root, "throttle");
  cJSON_AddNumberToObject(throttle, "max_speed_bytes_per_sec",
                          (double)config->max_speed_bytes_per_sec);

  cJSON *timeouts = cJSON_AddObjectToObject(root, "timeouts");
  cJSON_AddNumberToObject(timeouts, "connect_sec", config->connect_timeout_sec);
  cJSON_AddNumberToObject(timeouts, "transfer_sec",
                          config->transfer_timeout_sec);

  cJSON *actions = cJSON_AddObjectToObject(root, "post_actions");
  cJSON_AddBoolToObject(actions, "allow_shutdown", config->allow_shutdown);
  cJSON_AddBoolToObject(actions, "allow_sleep", config->allow_sleep);
  cJSON_AddBoolToObject(actions, "allow_command", config->allow_command);

  cJSON *ui = cJSON_AddObjectToObject(root, "ui");
  cJSON_AddBoolToObject(ui, "clipboard_monitor", config->clipboard_monitor);
  cJSON_AddStringToObject(ui, "theme", config->ui_theme);
  cJSON_AddStringToObject(ui, "locale", config->ui_locale);

  cJSON *security = cJSON_AddObjectToObject(root, "security");
  cJSON_AddStringToObject(security, "scanner_command",
                          config->scanner_command);
  cJSON_AddStringToObject(security, "scanner_args", config->scanner_args);

  cJSON *proxy = cJSON_AddObjectToObject(root, "proxy");
  cJSON_AddNumberToObject(proxy, "mode", (int)config->proxy_mode);
  cJSON_AddStringToObject(proxy, "url", config->proxy_url);
  cJSON_AddStringToObject(proxy, "username", config->proxy_username);
  cJSON_AddBoolToObject(proxy, "has_password", config->proxy_password[0] != 0);
  if (include_password)
    cJSON_AddStringToObject(proxy, "password", config->proxy_password);

  return root;
}

char *config_describe_json(void) {
  DownloadManagerConfig config;
  char directory[1024];
  config_snapshot(&config, directory, sizeof(directory));
  cJSON *root = cJSON_CreateObject();
  if (!root)
    return NULL;
  cJSON_AddBoolToObject(root, "ok", true);
  cJSON_AddNumberToObject(root, "version", (double)config_version());
  cJSON_AddItemToObject(root, "config",
                        config_json_object(&config, false));
  char *text = cJSON_PrintUnformatted(root);
  cJSON_Delete(root);
  return text;
}

char *config_json_error(const char *code, const char *message) {
  cJSON *root = cJSON_CreateObject();
  if (!root)
    return NULL;
  cJSON_AddBoolToObject(root, "ok", false);
  cJSON_AddNumberToObject(root, "version", (double)config_version());
  if (code)
    cJSON_AddStringToObject(root, "code", code);
  cJSON_AddStringToObject(root, "error", message ? message : "Invalid request");
  char *text = cJSON_PrintUnformatted(root);
  cJSON_Delete(root);
  return text;
}

static cJSON *json_group(cJSON *root, const char *name, bool *ok, char *error,
                         size_t error_size) {
  cJSON *group = cJSON_GetObjectItemCaseSensitive(root, name);
  if (!group)
    return NULL;
  if (!cJSON_IsObject(group)) {
    *ok = false;
    snprintf(error, error_size, "%s must be an object", name);
    return NULL;
  }
  return group;
}

static void json_read_int(cJSON *group, const char *group_name, const char *key,
                          int *out, bool *ok, char *error,
                          size_t error_size) {
  if (!group || !*ok)
    return;
  cJSON *item = cJSON_GetObjectItemCaseSensitive(group, key);
  if (!item)
    return;
  if (!cJSON_IsNumber(item)) {
    *ok = false;
    snprintf(error, error_size, "%s.%s must be a number", group_name, key);
    return;
  }
  double value = item->valuedouble;
  if (value < -2147483648.0 || value > 2147483647.0 ||
      value != (double)(int)value) {
    *ok = false;
    snprintf(error, error_size, "%s.%s must be a whole number", group_name,
             key);
    return;
  }
  *out = (int)value;
}

static void json_read_u64(cJSON *group, const char *group_name, const char *key,
                          uint64_t *out, bool *ok, char *error,
                          size_t error_size) {
  if (!group || !*ok)
    return;
  cJSON *item = cJSON_GetObjectItemCaseSensitive(group, key);
  if (!item)
    return;
  if (!cJSON_IsNumber(item) || item->valuedouble < 0 ||
      item->valuedouble > 9007199254740991.0 ||
      item->valuedouble != (double)(uint64_t)item->valuedouble) {
    *ok = false;
    snprintf(error, error_size, "%s.%s must be a non-negative whole number",
             group_name, key);
    return;
  }
  *out = (uint64_t)item->valuedouble;
}

static void json_read_bool(cJSON *group, const char *group_name,
                           const char *key, bool *out, bool *ok, char *error,
                           size_t error_size) {
  if (!group || !*ok)
    return;
  cJSON *item = cJSON_GetObjectItemCaseSensitive(group, key);
  if (!item)
    return;
  if (!cJSON_IsBool(item)) {
    *ok = false;
    snprintf(error, error_size, "%s.%s must be true or false", group_name,
             key);
    return;
  }
  *out = cJSON_IsTrue(item);
}

static void json_read_string(cJSON *group, const char *group_name,
                             const char *key, char *out, size_t out_size,
                             bool *ok, char *error, size_t error_size) {
  if (!group || !*ok)
    return;
  cJSON *item = cJSON_GetObjectItemCaseSensitive(group, key);
  if (!item)
    return;
  if (!cJSON_IsString(item) || !item->valuestring) {
    *ok = false;
    snprintf(error, error_size, "%s.%s must be a string", group_name, key);
    return;
  }
  size_t length = strlen(item->valuestring);
  if (length >= out_size) {
    *ok = false;
    snprintf(error, error_size, "%s.%s is too long", group_name, key);
    return;
  }
  memcpy(out, item->valuestring, length + 1);
}

static bool overlay_config_json(cJSON *root, DownloadManagerConfig *next,
                                char *directory, size_t directory_size,
                                char *error, size_t error_size) {
  bool ok = true;
  cJSON *group;

  group = json_group(root, "downloads", &ok, error, error_size);
  json_read_int(group, "downloads", "max_concurrent",
                &next->max_concurrent_downloads, &ok, error, error_size);
  json_read_string(group, "downloads", "default_directory", directory,
                   directory_size, &ok, error, error_size);
  json_read_int(group, "downloads", "max_connections_per_download",
                &next->max_connections_per_download, &ok, error, error_size);
  json_read_string(group, "downloads", "user_agent", next->user_agent,
                   sizeof(next->user_agent), &ok, error, error_size);

  group = json_group(root, "retry", &ok, error, error_size);
  json_read_int(group, "retry", "max_attempts", &next->retry_max_attempts, &ok,
                error, error_size);
  json_read_int(group, "retry", "base_delay_sec",
                &next->retry_base_delay_sec, &ok, error, error_size);
  json_read_int(group, "retry", "max_delay_sec", &next->retry_max_delay_sec,
                &ok, error, error_size);

  group = json_group(root, "throttle", &ok, error, error_size);
  json_read_u64(group, "throttle", "max_speed_bytes_per_sec",
                &next->max_speed_bytes_per_sec, &ok, error, error_size);

  group = json_group(root, "timeouts", &ok, error, error_size);
  json_read_int(group, "timeouts", "connect_sec", &next->connect_timeout_sec,
                &ok, error, error_size);
  json_read_int(group, "timeouts", "transfer_sec",
                &next->transfer_timeout_sec, &ok, error, error_size);

  group = json_group(root, "post_actions", &ok, error, error_size);
  json_read_bool(group, "post_actions", "allow_shutdown",
                 &next->allow_shutdown, &ok, error, error_size);
  json_read_bool(group, "post_actions", "allow_sleep", &next->allow_sleep,
                 &ok, error, error_size);
  json_read_bool(group, "post_actions", "allow_command",
                 &next->allow_command, &ok, error, error_size);

  group = json_group(root, "ui", &ok, error, error_size);
  json_read_bool(group, "ui", "clipboard_monitor", &next->clipboard_monitor,
                 &ok, error, error_size);
  json_read_string(group, "ui", "theme", next->ui_theme,
                   sizeof(next->ui_theme), &ok, error, error_size);
  json_read_string(group, "ui", "locale", next->ui_locale,
                   sizeof(next->ui_locale), &ok, error, error_size);

  group = json_group(root, "security", &ok, error, error_size);
  json_read_string(group, "security", "scanner_command",
                   next->scanner_command, sizeof(next->scanner_command), &ok,
                   error, error_size);
  json_read_string(group, "security", "scanner_args", next->scanner_args,
                   sizeof(next->scanner_args), &ok, error, error_size);

  group = json_group(root, "proxy", &ok, error, error_size);
  int mode = (int)next->proxy_mode;
  json_read_int(group, "proxy", "mode", &mode, &ok, error, error_size);
  next->proxy_mode = (ProxyMode)mode;
  json_read_string(group, "proxy", "url", next->proxy_url,
                   sizeof(next->proxy_url), &ok, error, error_size);
  json_read_string(group, "proxy", "username", next->proxy_username,
                   sizeof(next->proxy_username), &ok, error, error_size);
  /* An omitted password keeps the stored one; it never travels in GET. */
  json_read_string(group, "proxy", "password", next->proxy_password,
                   sizeof(next->proxy_password), &ok, error, error_size);

  next->default_download_dir = directory;
  return ok;
}

bool config_apply_json(const char *request, char **response_json, char *error,
                       size_t error_size) {
  if (response_json)
    *response_json = NULL;
  if (error && error_size)
    error[0] = '\0';

  if (!request || request[0] == '\0') {
    if (error && error_size)
      snprintf(error, error_size, "Empty request");
    if (response_json)
      *response_json = config_json_error("invalid_request", "Empty request");
    return false;
  }

  cJSON *root = cJSON_Parse(request);
  if (!root) {
    if (error && error_size)
      snprintf(error, error_size, "Invalid JSON");
    if (response_json)
      *response_json = config_json_error("invalid_json", "Invalid JSON");
    return false;
  }

  cJSON *base = cJSON_GetObjectItemCaseSensitive(root, "base_version");
  cJSON *config = cJSON_GetObjectItemCaseSensitive(root, "config");
  bool ok = true;
  if (!cJSON_IsNumber(base) || base->valuedouble < 0) {
    ok = false;
    snprintf(error, error_size, "base_version is required");
  } else if (!cJSON_IsObject(config)) {
    ok = false;
    snprintf(error, error_size, "config must be an object");
  } else if ((uint64_t)base->valuedouble != config_version()) {
    ok = false;
    snprintf(error, error_size,
             "Settings changed elsewhere (base version %llu, current %llu)",
             (unsigned long long)base->valuedouble,
             (unsigned long long)config_version());
    cJSON_Delete(root);
    if (response_json)
      *response_json = config_json_error("version_conflict", error);
    return false;
  }
  if (!ok) {
    cJSON_Delete(root);
    if (response_json)
      *response_json = config_json_error("invalid_request", error);
    return false;
  }

  DownloadManagerConfig next;
  char directory[1024];
  config_snapshot(&next, directory, sizeof(directory));
  ok = overlay_config_json(config, &next, directory, sizeof(directory), error,
                           error_size);
  cJSON_Delete(root);

  if (!ok) {
    if (response_json)
      *response_json = config_json_error("invalid_field", error);
    return false;
  }
  if (!config_validate(&next)) {
    if (error && error_size)
      snprintf(error, error_size, "Configuration values are out of range");
    if (response_json)
      *response_json = config_json_error(
          "invalid_field", "Configuration values are out of range");
    return false;
  }
  if (!config_save(&next)) {
    if (error && error_size)
      snprintf(error, error_size, "Could not write config.toml");
    if (response_json)
      *response_json =
          config_json_error("write_failed", "Could not write config.toml");
    return false;
  }

  if (response_json)
    *response_json = config_describe_json();
  return true;
}
