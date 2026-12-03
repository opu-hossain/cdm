#include "../src/platform/paths.h"
#include "../src/vendor/cJSON.h"
#include <criterion/criterion.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>

static char test_root[128];

static void setup(void) {
  strcpy(test_root, "/tmp/cdm-platform-paths-XXXXXX");
  cr_assert_not_null(mkdtemp(test_root));
  cr_assert_eq(setenv("HOME", test_root, 1), 0);
  unsetenv("XDG_CONFIG_HOME");
  unsetenv("XDG_DATA_HOME");
  unsetenv("XDG_CACHE_HOME");
  unsetenv("XDG_STATE_HOME");
  unsetenv("CDM_CONFIG_HOME");
  unsetenv("CDM_DATA_HOME");
  unsetenv("CDM_CACHE_HOME");
  unsetenv("CDM_STATE_HOME");
  unsetenv("CDM_RUNTIME_DIR");
  unsetenv("XDG_RUNTIME_DIR");
}

static void teardown(void) {
  const char *relative[] = {".config", ".local/share", ".cache",
                            ".local/state"};
  for (size_t i = 0; i < sizeof(relative) / sizeof(relative[0]); i++) {
    char path[512];
    snprintf(path, sizeof(path), "%s/%s", test_root, relative[i]);
    rmdir(path);
    if (i == 3) {
      snprintf(path, sizeof(path), "%s/.local", test_root);
      rmdir(path);
    }
  }
  rmdir(test_root);
}

TestSuite(platform_paths, .init = setup, .fini = teardown);

Test(platform_paths, honours_cdm_home_overrides) {
  char path[512];
  snprintf(path, sizeof(path), "%s/custom config", test_root);
  cr_assert_eq(setenv("CDM_CONFIG_HOME", path, 1), 0);
  char out[1024];
  cdm_path_config_file(out, sizeof(out));
  char expected[1024];
  snprintf(expected, sizeof(expected), "%s/config.toml", path);
  cr_assert_str_eq(out, expected);

  snprintf(path, sizeof(path), "%s/custom-data", test_root);
  cr_assert_eq(setenv("CDM_DATA_HOME", path, 1), 0);
  cdm_path_data_file("downloads.db", out, sizeof(out));
  snprintf(expected, sizeof(expected), "%s/downloads.db", path);
  cr_assert_str_eq(out, expected);
}

Test(platform_paths, cdm_overrides_win_over_xdg) {
  char cdm[512];
  char xdg[512];
  snprintf(cdm, sizeof(cdm), "%s/cdm-config", test_root);
  snprintf(xdg, sizeof(xdg), "%s/xdg-config", test_root);
  cr_assert_eq(setenv("CDM_CONFIG_HOME", cdm, 1), 0);
  cr_assert_eq(setenv("XDG_CONFIG_HOME", xdg, 1), 0);
  char out[1024];
  cdm_path_dir(CDM_PATH_CONFIG, out, sizeof(out));
  cr_assert_str_eq(out, cdm);
}

Test(platform_paths, falls_back_to_xdg_then_home) {
  char xdg[512];
  snprintf(xdg, sizeof(xdg), "%s/xdg", test_root);
  cr_assert_eq(setenv("XDG_CONFIG_HOME", xdg, 1), 0);
  char out[1024];
  cdm_path_dir(CDM_PATH_CONFIG, out, sizeof(out));
  char expected[1024];
  snprintf(expected, sizeof(expected), "%s/cdm", xdg);
  cr_assert_str_eq(out, expected);

  unsetenv("XDG_CONFIG_HOME");
  cdm_path_dir(CDM_PATH_CONFIG, out, sizeof(out));
  snprintf(expected, sizeof(expected), "%s/.config/cdm", test_root);
  cr_assert_str_eq(out, expected);

  cdm_path_dir(CDM_PATH_STATE, out, sizeof(out));
  snprintf(expected, sizeof(expected), "%s/.local/state/cdm", test_root);
  cr_assert_str_eq(out, expected);
}

Test(platform_paths, state_file_uses_state_directory) {
  char out[1024];
  cdm_path_state_file("daemon.log", out, sizeof(out));
  char expected[1024];
  snprintf(expected, sizeof(expected), "%s/.local/state/cdm/daemon.log",
           test_root);
  cr_assert_str_eq(out, expected);
}

Test(platform_paths, runtime_dir_override_and_fallback) {
  char runtime[512];
  snprintf(runtime, sizeof(runtime), "%s/runtime", test_root);
  cr_assert_eq(setenv("CDM_RUNTIME_DIR", runtime, 1), 0);
  char out[1024];
  cdm_path_runtime_dir(out, sizeof(out));
  cr_assert_str_eq(out, runtime);

  unsetenv("CDM_RUNTIME_DIR");
  cr_assert_eq(setenv("XDG_RUNTIME_DIR", runtime, 1), 0);
  cdm_path_runtime_dir(out, sizeof(out));
  cr_assert_str_eq(out, runtime);

  unsetenv("XDG_RUNTIME_DIR");
  cdm_path_runtime_dir(out, sizeof(out));
  char expected[1024];
  snprintf(expected, sizeof(expected), "%s/.local/share/cdm", test_root);
  cr_assert_str_eq(out, expected);
}

Test(platform_paths, create_uses_owner_only_mode) {
  char directory[512];
  snprintf(directory, sizeof(directory), "%s/a/b/c", test_root);
  cr_assert_eq(cdm_path_create(directory), 0);
  struct stat info;
  cr_assert_eq(stat(directory, &info), 0);
  cr_assert_eq(info.st_mode & 0777, 0700);
  /* Leave no nested directories behind for teardown. */
  char path[512];
  snprintf(path, sizeof(path), "%s/a/b/c", test_root);
  rmdir(path);
  snprintf(path, sizeof(path), "%s/a/b", test_root);
  rmdir(path);
  snprintf(path, sizeof(path), "%s/a", test_root);
  rmdir(path);
}

Test(platform_paths, legacy_config_path_stays_stable) {
  char out[1024];
  cdm_path_legacy_config_file(out, sizeof(out));
  char expected[1024];
  snprintf(expected, sizeof(expected), "%s/.local/share/cdm/config.toml",
           test_root);
  cr_assert_str_eq(out, expected);
}

static char *read_fixture(const char *name) {
  char path[512];
  snprintf(path, sizeof(path), "%s/fixtures/%s", CDM_TEST_SOURCE_DIR, name);
  FILE *file = fopen(path, "rb");
  cr_assert_not_null(file, "could not read %s", path);
  cr_assert_eq(fseek(file, 0, SEEK_END), 0);
  long length = ftell(file);
  cr_assert_geq(length, 0);
  rewind(file);
  char *text = calloc((size_t)length + 1, 1);
  cr_assert_not_null(text);
  cr_assert_eq(fread(text, 1, (size_t)length, file), (size_t)length);
  fclose(file);
  return text;
}

static const char *json_string(const cJSON *object, const char *key) {
  const cJSON *field = cJSON_GetObjectItemCaseSensitive(object, key);
  return cJSON_IsString(field) ? field->valuestring : NULL;
}

Test(platform_paths, state_paths_match_the_shared_golden_table) {
  char *text = read_fixture("log_paths.json");
  cJSON *cases = cJSON_Parse(text);
  cr_assert_not_null(cases, "invalid log_paths.json");
  cr_assert(cJSON_IsArray(cases));

  const cJSON *item = NULL;
  cJSON_ArrayForEach(item, cases) {
    const char *os = json_string(item, "os");
    const char *expected = json_string(item, "expected");
    const char *portable = json_string(item, "portable");
    cr_assert_not_null(os);
    cr_assert_not_null(expected);
#if defined(__APPLE__)
    const char *current_os = "macos";
#elif defined(_WIN32)
    const char *current_os = "windows";
#else
    const char *current_os = "linux";
#endif
    if (strcmp(os, current_os) != 0 || portable)
      continue;

    const char *home = json_string(item, "home");
    const char *xdg = json_string(item, "xdg_state");
    const char *cdm = json_string(item, "cdm_state");
    const char *appdata = json_string(item, "appdata");
    if (home)
      cr_assert_eq(setenv("HOME", home, 1), 0);
    else
      unsetenv("HOME");
#ifdef _WIN32
    if (home)
      cr_assert_eq(setenv("USERPROFILE", home, 1), 0);
    else
      unsetenv("USERPROFILE");
#endif
    if (xdg)
      cr_assert_eq(setenv("XDG_STATE_HOME", xdg, 1), 0);
    else
      unsetenv("XDG_STATE_HOME");
    if (cdm)
      cr_assert_eq(setenv("CDM_STATE_HOME", cdm, 1), 0);
    else
      unsetenv("CDM_STATE_HOME");
    if (appdata)
      cr_assert_eq(setenv("APPDATA", appdata, 1), 0);
    else
      unsetenv("APPDATA");

    char out[1024];
    cdm_path_dir(CDM_PATH_STATE, out, sizeof(out));
    cr_assert_str_eq(out, expected, "case for %s", os);
  }

  cJSON_Delete(cases);
  free(text);
  cr_assert_eq(setenv("HOME", test_root, 1), 0);
  unsetenv("XDG_STATE_HOME");
  unsetenv("CDM_STATE_HOME");
}
