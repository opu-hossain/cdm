/* The override must be defined before including log.h. */
#define LOG_CATEGORY "ipc"
#include "../src/utils/log.h"

#include <criterion/criterion.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

Test(log_category, override_is_compiled_into_the_macros) {
  char directory[] = "/tmp/cdm-log-category-XXXXXX";
  cr_assert_not_null(mkdtemp(directory));
  char path[256];
  int written = snprintf(path, sizeof(path), "%s/override.log", directory);
  cr_assert_gt(written, 0);
  cr_assert_lt((size_t)written, sizeof(path));

  LogConfig config = {.level = "debug", .file = path, .stderr_copy = false};
  LogInitOptions options = {.role = "tests", .config = &config};
  cr_assert(log_init(&options));
  LOG_INFO("override category record");
  log_close();

  FILE *file = fopen(path, "rb");
  cr_assert_not_null(file);
  char text[1024] = {0};
  size_t used = fread(text, 1, sizeof(text) - 1, file);
  fclose(file);
  cr_assert_gt(used, 0);
  cr_assert(strstr(text, " ipc pid=") != NULL, "line was: %s", text);
  cr_assert_null(strstr(text, " app pid="));

  unlink(path);
  rmdir(directory);
}
