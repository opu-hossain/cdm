#include "../src/utils/config.h"
#include <criterion/criterion.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>

static void isolated_home(char out[64]) {
  strcpy(out, "/tmp/cdm-config-XXXXXX");
  cr_assert_not_null(mkdtemp(out));
  cr_assert_eq(setenv("HOME", out, 1), 0);
  config_init(NULL);
}

static void remove_home(const char *home) {
  char path[256];
  snprintf(path, sizeof(path), "%s/.local/share/cdm/config.toml", home);
  unlink(path);
  snprintf(path, sizeof(path), "%s/.local/share/cdm", home);
  rmdir(path);
  snprintf(path, sizeof(path), "%s/.local/share", home);
  rmdir(path);
  snprintf(path, sizeof(path), "%s/.local", home);
  rmdir(path);
  snprintf(path, sizeof(path), "%s/Downloads", home);
  rmdir(path);
  rmdir(home);
}

Test(config, proxy_modes_round_trip_without_losing_credentials) {
  char home[64];
  isolated_home(home);
  struct {
    ProxyMode mode;
    const char *url;
  } cases[] = {{PROXY_NONE, ""},
               {PROXY_HTTP, "http://127.0.0.1:3128"},
               {PROXY_SOCKS5, "socks5h://127.0.0.1:1080"}};
  for (size_t i = 0; i < sizeof(cases) / sizeof(cases[0]); i++) {
    DownloadManagerConfig config;
    config_get(&config);
    config.proxy_mode = cases[i].mode;
    snprintf(config.proxy_url, sizeof(config.proxy_url), "%s", cases[i].url);
    snprintf(config.proxy_username, sizeof(config.proxy_username),
             "example-user");
    snprintf(config.proxy_password, sizeof(config.proxy_password),
             "example\"value\\end");
    cr_assert(config_save(&config));
    config_init(NULL);
    DownloadManagerConfig loaded;
    config_get(&loaded);
    cr_assert_eq(loaded.proxy_mode, cases[i].mode);
    cr_assert_str_eq(loaded.proxy_url, cases[i].url);
    cr_assert_str_eq(loaded.proxy_username, "example-user");
    cr_assert_str_eq(loaded.proxy_password, "example\"value\\end");
  }
  remove_home(home);
}

Test(config, post_actions_default_off_and_round_trip) {
  char home[64];
  isolated_home(home);
  cr_assert_not(config_post_action_enabled("shutdown"));
  cr_assert_not(config_post_action_enabled("sleep"));
  cr_assert_not(config_post_action_enabled("command"));
  cr_assert_not(config_post_action_enabled("unknown"));
  DownloadManagerConfig config;
  config_get(&config);
  config.allow_command = true;
  cr_assert(config_save(&config));
  config_init(NULL);
  cr_assert(config_post_action_enabled("command"));
  cr_assert_not(config_post_action_enabled("shutdown"));
  cr_assert_not(config_post_action_enabled("sleep"));
  remove_home(home);
}

Test(config, clipboard_monitor_defaults_off_and_round_trips) {
  char home[64];
  isolated_home(home);
  DownloadManagerConfig config;
  config_get(&config);
  cr_assert_not(config.clipboard_monitor);
  config.clipboard_monitor = true;
  cr_assert(config_save(&config));
  config_init(NULL);
  config_get(&config);
  cr_assert(config.clipboard_monitor);
  remove_home(home);
}

Test(config, theme_defaults_to_system_and_round_trips) {
  char home[64];
  isolated_home(home);
  DownloadManagerConfig config;
  config_get(&config);
  cr_assert_str_eq(config.ui_theme, "system");
  strcpy(config.ui_theme, "dark");
  cr_assert(config_save(&config));
  config_init(NULL);
  config_get(&config);
  cr_assert_str_eq(config.ui_theme, "dark");
  strcpy(config.ui_theme, "invalid");
  cr_assert_not(config_save(&config));
  char path[256];
  snprintf(path, sizeof(path), "%s/invalid-theme.toml", home);
  FILE *file = fopen(path, "w");
  cr_assert_not_null(file);
  fputs("[ui]\ntheme = \"solarized\"\n", file);
  fclose(file);
  config_init(path);
  config_get(&config);
  cr_assert_str_eq(config.ui_theme, "system");
  unlink(path);
  remove_home(home);
}

Test(config, locale_defaults_to_english_and_round_trips) {
  char home[64];
  isolated_home(home);
  DownloadManagerConfig config;
  config_get(&config);
  cr_assert_str_eq(config.ui_locale, "en");
  strcpy(config.ui_locale, "es");
  cr_assert(config_save(&config));
  config_init(NULL);
  config_get(&config);
  cr_assert_str_eq(config.ui_locale, "es");
  strcpy(config.ui_locale, "../es");
  cr_assert_not(config_save(&config));
  char path[256];
  int written = snprintf(path, sizeof(path), "%s/invalid-locale.toml", home);
  cr_assert_geq(written, 0);
  cr_assert_lt((size_t)written, sizeof(path));
  FILE *file = fopen(path, "w");
  cr_assert_not_null(file);
  cr_assert_gt(fputs("[ui]\nlocale = \"xx\"\n", file), 0);
  cr_assert_eq(fclose(file), 0);
  config_init(path);
  config_get(&config);
  cr_assert_str_eq(config.ui_locale, "en");
  unlink(path);
  remove_home(home);
}

Test(config, scanner_defaults_disabled_and_round_trips) {
  char home[64];
  isolated_home(home);
  DownloadManagerConfig config;
  config_get(&config);
  cr_assert_str_empty(config.scanner_command);
  cr_assert_str_empty(config.scanner_args);
  strcpy(config.scanner_command, "/bin/true");
  strcpy(config.scanner_args, "--quiet --check");
  cr_assert(config_save(&config));
  config_init(NULL);
  config_get(&config);
  cr_assert_str_eq(config.scanner_command, "/bin/true");
  cr_assert_str_eq(config.scanner_args, "--quiet --check");
  memset(config.scanner_command, 'x', sizeof(config.scanner_command));
  cr_assert_not(config_save(&config));
  remove_home(home);
}

Test(config, invalid_mode_and_missing_proxy_host_fall_back_to_none) {
  char home[64];
  isolated_home(home);
  char path[256];
  snprintf(path, sizeof(path), "%s/proxy.toml", home);
  FILE *fp = fopen(path, "w");
  cr_assert_not_null(fp);
  fputs("[proxy]\nmode = 99\nurl = \"http://127.0.0.1:3128\"\n", fp);
  fclose(fp);
  config_init(path);
  DownloadManagerConfig loaded;
  config_get(&loaded);
  cr_assert_eq(loaded.proxy_mode, PROXY_NONE);

  fp = fopen(path, "w");
  cr_assert_not_null(fp);
  fputs("[proxy]\nmode = 1\nurl = \"http://\"\n", fp);
  fclose(fp);
  config_init(path);
  config_get(&loaded);
  cr_assert_eq(loaded.proxy_mode, PROXY_NONE);

  fp = fopen(path, "w");
  cr_assert_not_null(fp);
  fputs("[proxy]\nmode = 1\nurl = \"\"\n", fp);
  fclose(fp);
  config_init(path);
  config_get(&loaded);
  cr_assert_eq(loaded.proxy_mode, PROXY_NONE);

  fp = fopen(path, "w");
  cr_assert_not_null(fp);
  fputs("[proxy]\nmode = 1\nurl = \"127.0.0.1:3128\"\n", fp);
  fclose(fp);
  config_init(path);
  config_get(&loaded);
  cr_assert_eq(loaded.proxy_mode, PROXY_NONE);
  unlink(path);
  remove_home(home);
}

Test(config, network_controls_round_trip_and_clamp_on_load) {
  char home[64];
  isolated_home(home);
  DownloadManagerConfig config;
  config_get(&config);
  cr_assert_eq(config.max_connections_per_download, 8);
  cr_assert_str_eq(config.user_agent, "cdm/0.1");
  cr_assert_eq(config.connect_timeout_sec, 10);
  cr_assert_eq(config.transfer_timeout_sec, 30);
  config.max_connections_per_download = 12;
  snprintf(config.user_agent, sizeof(config.user_agent), "cdm-test/1.0");
  config.connect_timeout_sec = 45;
  config.transfer_timeout_sec = 240;
  cr_assert(config_save(&config));
  config_init(NULL);
  config_get(&config);
  cr_assert_eq(config.max_connections_per_download, 12);
  cr_assert_str_eq(config.user_agent, "cdm-test/1.0");
  cr_assert_eq(config.connect_timeout_sec, 45);
  cr_assert_eq(config.transfer_timeout_sec, 240);

  char path[256];
  snprintf(path, sizeof(path), "%s/network.toml", home);
  FILE *fp = fopen(path, "w");
  cr_assert_not_null(fp);
  fputs("[downloads]\nmax_connections_per_download = -3\n"
        "user_agent = \"\"\n[timeouts]\nconnect_sec = 0\n"
        "transfer_sec = 99999\n", fp);
  cr_assert_eq(fclose(fp), 0);
  config_init(path);
  config_get(&config);
  cr_assert_eq(config.max_connections_per_download, 1);
  cr_assert_str_eq(config.user_agent, "cdm/0.1");
  cr_assert_eq(config.connect_timeout_sec, 1);
  cr_assert_eq(config.transfer_timeout_sec, 3600);

  fp = fopen(path, "w");
  cr_assert_not_null(fp);
  fputs("[downloads]\nmax_connections_per_download = 99\n"
        "[timeouts]\nconnect_sec = 999\ntransfer_sec = -2\n", fp);
  cr_assert_eq(fclose(fp), 0);
  config_init(path);
  config_get(&config);
  cr_assert_eq(config.max_connections_per_download, 16);
  cr_assert_eq(config.connect_timeout_sec, 600);
  cr_assert_eq(config.transfer_timeout_sec, 1);
  unlink(path);
  remove_home(home);
}

Test(config, json_apply_round_trips_and_bumps_version) {
  char home[64];
  isolated_home(home);

  uint64_t before = config_version();
  char request[2048];
  snprintf(request, sizeof(request),
           "{\"base_version\":%llu,\"config\":{"
           "\"downloads\":{\"max_concurrent\":7,"
           "\"default_directory\":\"%s/Downloads\","
           "\"max_connections_per_download\":4,"
           "\"user_agent\":\"cdm-json/2\"},"
           "\"retry\":{\"max_attempts\":9,\"base_delay_sec\":3,"
           "\"max_delay_sec\":30},"
           "\"throttle\":{\"max_speed_bytes_per_sec\":12345},"
           "\"timeouts\":{\"connect_sec\":20,\"transfer_sec\":90},"
           "\"ui\":{\"clipboard_monitor\":true}}}",
           (unsigned long long)before, home);

  char *response = NULL;
  char error[256] = {0};
  cr_assert(config_apply_json(request, &response, error, sizeof(error)), "%s",
            error);
  cr_assert_not_null(response);
  cr_assert(strstr(response, "\"ok\":true") != NULL);
  free(response);

  cr_assert_gt(config_version(), before);
  DownloadManagerConfig config;
  config_get(&config);
  cr_assert_eq(config.max_concurrent_downloads, 7);
  cr_assert_eq(config.max_connections_per_download, 4);
  cr_assert_str_eq(config.user_agent, "cdm-json/2");
  cr_assert_eq(config.retry_max_attempts, 9);
  cr_assert_eq(config.retry_base_delay_sec, 3);
  cr_assert_eq(config.retry_max_delay_sec, 30);
  cr_assert_eq(config.max_speed_bytes_per_sec, 12345);
  cr_assert_eq(config.connect_timeout_sec, 20);
  cr_assert_eq(config.transfer_timeout_sec, 90);
  cr_assert(config.clipboard_monitor);

  char path[256];
  snprintf(path, sizeof(path), "%s/.local/share/cdm/config.toml", home);
  struct stat info;
  cr_assert_eq(stat(path, &info), 0);
  cr_assert_eq(info.st_mode & 0777, 0600);
  remove_home(home);
}

Test(config, json_apply_rejects_stale_base_version) {
  char home[64];
  isolated_home(home);
  DownloadManagerConfig config;
  config_get(&config);
  config.max_concurrent_downloads = 5;
  cr_assert(config_save(&config));

  char *response = NULL;
  char error[256] = {0};
  cr_assert_not(config_apply_json(
      "{\"base_version\":0,\"config\":{\"downloads\":{\"max_concurrent\":1}}}",
      &response, error, sizeof(error)));
  cr_assert_not_null(response);
  cr_assert(strstr(response, "version_conflict") != NULL);
  free(response);

  config_get(&config);
  cr_assert_eq(config.max_concurrent_downloads, 5);
  remove_home(home);
}

Test(config, json_apply_rejects_wrong_types) {
  char home[64];
  isolated_home(home);
  char request[256];
  snprintf(request, sizeof(request),
           "{\"base_version\":%llu,\"config\":{\"downloads\":{"
           "\"max_concurrent\":\"many\"}}}",
           (unsigned long long)config_version());
  char *response = NULL;
  char error[256] = {0};
  cr_assert_not(config_apply_json(request, &response, error, sizeof(error)));
  cr_assert_not_null(response);
  cr_assert(strstr(response, "invalid_field") != NULL);
  cr_assert(strstr(response, "downloads.max_concurrent") != NULL);
  free(response);
  remove_home(home);
}

Test(config, json_describe_redacts_password_and_preserves_it_on_update) {
  char home[64];
  isolated_home(home);
  DownloadManagerConfig config;
  config_get(&config);
  config.proxy_mode = PROXY_HTTP;
  snprintf(config.proxy_url, sizeof(config.proxy_url), "http://127.0.0.1:3128");
  snprintf(config.proxy_username, sizeof(config.proxy_username), "alice");
  snprintf(config.proxy_password, sizeof(config.proxy_password), "secret");
  cr_assert(config_save(&config));

  char *described = config_describe_json();
  cr_assert_not_null(described);
  cr_assert(strstr(described, "\"has_password\":true") != NULL);
  cr_assert(strstr(described, "\"password\"") == NULL);
  free(described);

  char request[512];
  snprintf(request, sizeof(request),
           "{\"base_version\":%llu,\"config\":{\"proxy\":{"
           "\"mode\":1,\"url\":\"http://127.0.0.1:3129\","
           "\"username\":\"bob\"}}}",
           (unsigned long long)config_version());
  char *response = NULL;
  char error[256] = {0};
  cr_assert(config_apply_json(request, &response, error, sizeof(error)), "%s",
            error);
  free(response);

  config_get(&config);
  cr_assert_str_eq(config.proxy_url, "http://127.0.0.1:3129");
  cr_assert_str_eq(config.proxy_username, "bob");
  cr_assert_str_eq(config.proxy_password, "secret");
  remove_home(home);
}

Test(config, json_apply_can_replace_password) {
  char home[64];
  isolated_home(home);
  DownloadManagerConfig config;
  config_get(&config);
  config.proxy_mode = PROXY_HTTP;
  snprintf(config.proxy_url, sizeof(config.proxy_url), "http://127.0.0.1:3128");
  snprintf(config.proxy_password, sizeof(config.proxy_password), "old");
  cr_assert(config_save(&config));

  char request[512];
  snprintf(request, sizeof(request),
           "{\"base_version\":%llu,\"config\":{\"proxy\":{"
           "\"password\":\"new-secret\"}}}",
           (unsigned long long)config_version());
  char *response = NULL;
  char error[256] = {0};
  cr_assert(config_apply_json(request, &response, error, sizeof(error)), "%s",
            error);
  free(response);

  config_get(&config);
  cr_assert_str_eq(config.proxy_password, "new-secret");
  remove_home(home);
}
