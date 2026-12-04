#include "../src/utils/i18n.h"
#include "../src/utils/log.h"
#include <criterion/criterion.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

Test(i18n, builtin_cli_english_is_available) {
  cr_assert_str_eq(tr("cli.usage.main"),
                   "Usage: cdm cli <command> [args...]");
}

Test(i18n, builtin_gui_english_is_available) {
  cr_assert_str_eq(tr("gui.settings.title"), "Settings");
  cr_assert_str_eq(tr("gui.browser.review"), "Review download");
}

Test(i18n, builtin_native_host_error_is_available) {
  cr_assert_str_eq(tr("host.error.invalid_json"), "invalid JSON");
}

Test(i18n, builtin_notification_titles_are_available) {
  cr_assert_str_eq(tr("notify.download_complete"), "Download Complete");
  cr_assert_str_eq(tr("notify.download_failed"), "Download Failed");
}

Test(i18n, missing_keys_return_the_key_and_are_logged_once) {
  char log_path[] = "/tmp/cdm-i18n-log-XXXXXX";
  int log_fd = mkstemp(log_path);
  cr_assert_geq(log_fd, 0);
  close(log_fd);
  LogConfig log_config = {.level = "debug", .file = log_path,
                          .stderr_copy = false};
  LogInitOptions log_options = {.role = "tests", .config = &log_config};
  cr_assert(log_init(&log_options));
  cr_assert_str_eq(tr("missing.key"), "missing.key");
  cr_assert_str_eq(tr("missing.key"), "missing.key");
  log_close();
  FILE *file = fopen(log_path, "r");
  cr_assert_not_null(file);
  char line[512];
  int occurrences = 0;
  while (fgets(line, sizeof(line), file))
    if (strstr(line, "missing translation key: missing.key"))
      occurrences++;
  fclose(file);
  cr_assert_eq(occurrences, 1);
  unlink(log_path);
}
