#include "../src/update/state.h"
#include <criterion/criterion.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>

static char root[128];
static char state_path[256];

static void setup(void) {
  snprintf(root, sizeof(root), "/tmp/cdm-update-state-XXXXXX");
  cr_assert_not_null(mkdtemp(root));
  snprintf(state_path, sizeof(state_path), "%s/nested/%s", root,
           CDM_UPDATE_FILE_NAME);
}

static void teardown(void) {
  char nested[192];
  snprintf(nested, sizeof(nested), "%s/nested", root);
  unlink(state_path);
  rmdir(nested);
  rmdir(root);
}

TestSuite(update_state, .init = setup, .fini = teardown);

Test(update_state, save_load_round_trip_and_mode) {
  CdmUpdateState state;
  cdm_update_state_init(&state);
  state.last_check = 1234567;
  snprintf(state.etag, sizeof(state.etag), "\"v1\"");
  snprintf(state.latest_version, sizeof(state.latest_version), "0.4.0");
  snprintf(state.channel, sizeof(state.channel), "stable");
  state.latest_kill_switch = true;
  snprintf(state.skipped_version, sizeof(state.skipped_version), "0.3.9");
  snprintf(state.notified_version, sizeof(state.notified_version), "0.4.0");
  state.install_salt = 424242;
  snprintf(state.latest_asset_format, sizeof(state.latest_asset_format),
           "tarball");
  state.latest_asset_size = 123456;
  snprintf(state.latest_asset_sha256, sizeof(state.latest_asset_sha256), "%064d",
           0);
  snprintf(state.latest_asset_signature,
           sizeof(state.latest_asset_signature), "c2ln");
  snprintf(state.downloaded_version, sizeof(state.downloaded_version), "0.4.0");
  snprintf(state.downloaded_path, sizeof(state.downloaded_path),
           "/tmp/cdm-0.4.0.tar.gz");
  snprintf(state.installed_version, sizeof(state.installed_version), "0.4.0");
  snprintf(state.previous_version, sizeof(state.previous_version), "0.3.1");
  state.previous_path[0] = '\0';

  cr_assert(cdm_update_state_save(state_path, &state));
  struct stat info;
  cr_assert_eq(stat(state_path, &info), 0);
  cr_assert_eq(info.st_mode & 0777, 0600);

  CdmUpdateState loaded;
  cr_assert(cdm_update_state_load(state_path, &loaded));
  cr_assert_eq(loaded.last_check, 1234567);
  cr_assert_str_eq(loaded.etag, "\"v1\"");
  cr_assert_str_eq(loaded.latest_version, "0.4.0");
  cr_assert_str_eq(loaded.channel, "stable");
  cr_assert(loaded.latest_kill_switch);
  cr_assert_str_eq(loaded.skipped_version, "0.3.9");
  cr_assert_str_eq(loaded.notified_version, "0.4.0");
  cr_assert_eq(loaded.install_salt, 424242);
  cr_assert_str_eq(loaded.latest_asset_format, "tarball");
  cr_assert_eq(loaded.latest_asset_size, 123456);
  cr_assert_str_eq(loaded.latest_asset_signature, "c2ln");
  cr_assert_str_eq(loaded.downloaded_version, "0.4.0");
  cr_assert_str_eq(loaded.downloaded_path, "/tmp/cdm-0.4.0.tar.gz");
  cr_assert_str_eq(loaded.installed_version, "0.4.0");
  cr_assert_str_eq(loaded.previous_version, "0.3.1");
}

Test(update_state, missing_file_uses_empty_state) {
  CdmUpdateState state;
  state.last_check = 99;
  cr_assert_not(cdm_update_state_load(state_path, &state));
  cr_assert_eq(state.last_check, 0);
  cr_assert_str_empty(state.etag);
}

Test(update_state, corrupt_file_is_ignored) {
  char nested[192];
  snprintf(nested, sizeof(nested), "%s/nested", root);
  cr_assert_eq(mkdir(nested, 0700), 0);
  FILE *file = fopen(state_path, "w");
  cr_assert_not_null(file);
  cr_assert_gt(fputs("{not json", file), 0);
  cr_assert_eq(fclose(file), 0);

  CdmUpdateState state;
  cr_assert_not(cdm_update_state_load(state_path, &state));
  cr_assert_eq(state.last_check, 0);

  /* A later save repairs the file. */
  state.last_check = 5;
  cr_assert(cdm_update_state_save(state_path, &state));
  cr_assert(cdm_update_state_load(state_path, &state));
  cr_assert_eq(state.last_check, 5);
}

Test(update_state, ensure_salt_is_stable_and_nonzero) {
  CdmUpdateState state;
  cdm_update_state_init(&state);
  uint32_t salt = cdm_update_state_ensure_salt(&state);
  cr_assert_neq(salt, 0);
  cr_assert_eq(cdm_update_state_ensure_salt(&state), salt);
}
