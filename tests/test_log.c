#include "../src/utils/log.h"
#include "../src/vendor/cJSON.h"

#include <criterion/criterion.h>
#include <fcntl.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <threads.h>
#include <time.h>
#include <unistd.h>

static void make_temp_dir(char out[64]) {
  strcpy(out, "/tmp/cdm-log-test-XXXXXX");
  cr_assert_not_null(mkdtemp(out));
}

static void path_in(const char *directory, const char *name, char *out,
                    size_t out_size) {
  int written = snprintf(out, out_size, "%s/%s", directory, name);
  cr_assert_gt(written, 0);
  cr_assert_lt((size_t)written, out_size);
}

static void cleanup_dir(const char *directory, const char *name) {
  char path[512];
  for (int i = 0; i <= 12; i++) {
    if (i == 0)
      path_in(directory, name, path, sizeof(path));
    else
      snprintf(path, sizeof(path), "%s/%s.%d", directory, name, i);
    unlink(path);
  }
  char capture[512];
  snprintf(capture, sizeof(capture), "%s/capture.log", directory);
  unlink(capture);
  snprintf(capture, sizeof(capture), "%s/blocker", directory);
  unlink(capture);
  rmdir(directory);
}

static bool init_log(const char *path, const char *level,
                     const char *categories, const char *format,
                     unsigned long long max_bytes, unsigned max_files,
                     bool stderr_copy) {
  LogConfig config = {0};
  config.level = level;
  config.categories = categories;
  config.file = path;
  config.format = format;
  config.max_bytes = max_bytes;
  config.max_files = max_files;
  config.stderr_copy = stderr_copy;
  LogInitOptions options = {.role = "tests", .config = &config};
  return log_init(&options);
}

static char *read_text(const char *path) {
  FILE *file = fopen(path, "rb");
  if (!file)
    return NULL;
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

static int count_lines(const char *text) {
  int lines = 0;
  for (const char *p = text; *p; p++) {
    if (*p == '\n')
      lines++;
  }
  return lines;
}

static int saved_stderr = -1;

static void capture_stderr(const char *path) {
  fflush(stderr);
  saved_stderr = dup(STDERR_FILENO);
  cr_assert_geq(saved_stderr, 0);
  int fd = open(path, O_WRONLY | O_CREAT | O_TRUNC, 0600);
  cr_assert_geq(fd, 0);
  cr_assert_geq(dup2(fd, STDERR_FILENO), 0);
  close(fd);
}

static void restore_stderr(void) {
  fflush(stderr);
  if (saved_stderr >= 0) {
    cr_assert_geq(dup2(saved_stderr, STDERR_FILENO), 0);
    close(saved_stderr);
    saved_stderr = -1;
  }
}

static void clear_log_env(void) {
  unsetenv("CDM_LOG_LEVEL");
  unsetenv("CDM_LOG");
  unsetenv("CDM_LOG_FILE");
  unsetenv("CDM_LOG_FORMAT");
  unsetenv("CDM_LOG_STDERR");
}

Test(log, filter_parsing_and_precedence) {
  clear_log_env();
  char directory[64];
  make_temp_dir(directory);
  char path[512];
  path_in(directory, "filter.log", path, sizeof(path));

  cr_assert(init_log(path, "info",
                     "engine=debug, platform=warn, ipc=warn, future=error",
                     "text", 0, 0, false));
  cr_assert(log_enabled(LOG_DEBUG, "src/engine/engine_runner.c", NULL));
  cr_assert(log_enabled(LOG_WARN, "src/platform/ipc_socket.c", NULL));
  cr_assert(!log_enabled(LOG_INFO, "src/platform/ipc_socket.c", NULL));
  cr_assert(log_enabled(LOG_WARN, "src/platform/ipc_socket.c", "ipc"));
  cr_assert(!log_enabled(LOG_DEBUG, "src/platform/ipc_socket.c", "ipc"));
  cr_assert(log_enabled(LOG_ERROR, "src/daemon/daemon.c", NULL));
  cr_assert(!log_enabled(LOG_DEBUG, "src/daemon/daemon.c", NULL));
  cr_assert(log_enabled(LOG_ERROR, "src/core/other.c", NULL));
  cr_assert(log_enabled(LOG_ERROR, "anything", "future"));

  cr_assert(init_log(path, "off", NULL, "text", 0, 0, false));
  cr_assert(!log_enabled(LOG_ERROR, "src/daemon/daemon.c", NULL));

  cr_assert(init_log(path, "info", NULL, "text", 0, 0, false));
  cr_assert(!log_enabled(LOG_DEBUG, "src/daemon/daemon.c", NULL));
  cr_assert_eq(setenv("CDM_LOG_LEVEL", "debug", 1), 0);
  cr_assert(init_log(path, "info", NULL, "text", 0, 0, false));
  cr_assert(log_enabled(LOG_DEBUG, "src/daemon/daemon.c", NULL));

  cr_assert_eq(setenv("CDM_LOG", "engine=error", 1), 0);
  cr_assert(init_log(path, "debug", "engine=debug", "text", 0, 0, false));
  cr_assert(!log_enabled(LOG_DEBUG, "src/engine/engine_runner.c", NULL));
  cr_assert(log_enabled(LOG_ERROR, "src/engine/engine_runner.c", NULL));

  clear_log_env();
  log_close();
  cleanup_dir(directory, "filter.log");
}

Test(log, filter_parser_validation) {
  cr_assert(log_filter_valid(""));
  cr_assert(log_filter_valid(NULL));
  cr_assert(log_filter_valid(" engine = debug , ipc=warn "));
  cr_assert(log_filter_valid("future=debug"));
  cr_assert(log_filter_valid("off=off"));
  cr_assert(!log_filter_valid("engine=loud"));
  cr_assert(!log_filter_valid("engine"));
  cr_assert(!log_filter_valid("=debug"));
  cr_assert(!log_filter_valid(", ,"));
}

Test(log, category_derivation) {
  cr_assert_str_eq(log_category("src/engine/engine_runner.c", NULL), "engine");
  cr_assert_str_eq(log_category("/home/u/project/src/persistence/db.c", NULL),
                   "db");
  cr_assert_str_eq(
      log_category("C:\\build\\src\\platform\\ipc_socket.c", NULL),
      "platform");
  cr_assert_str_eq(log_category("../src/native_host/main_host.c", NULL), "host");
  cr_assert_str_eq(log_category("src/gui/browser_popup.c", NULL), "popup");
  cr_assert_str_eq(log_category("src/main.c", NULL), "main");
  cr_assert_str_eq(log_category("src/utils/log.c", NULL), "utils");
  cr_assert_str_eq(log_category("src/cli/cli.c", NULL), "cli");
  cr_assert_str_eq(log_category("src/core/scheduler.c", NULL), "core");
  cr_assert_str_eq(log_category("src/daemon/daemon.c", NULL), "daemon");
  cr_assert_str_eq(log_category("other/file.c", NULL), "app");
  cr_assert_str_eq(log_category("src/engine/engine_runner.c", "ipc"), "ipc");
  cr_assert_str_eq(log_category("src/engine/engine_runner.c", ""), "engine");
}

Test(log, text_format_and_escaping) {
  char directory[64];
  make_temp_dir(directory);
  char path[512];
  path_in(directory, "text.log", path, sizeof(path));
  cr_assert(init_log(path, "debug", NULL, "text", 0, 0, false));

  LOG_INFO("He said \"hi\" \\ back\nnew line\ttab\001control caf\303\251");
  log_close();

  char *text = read_text(path);
  cr_assert_not_null(text);
  cr_assert_eq(count_lines(text), 1);
  cr_assert(strstr(text, "INFO ") != NULL);
  cr_assert(strstr(text, "app pid=") != NULL);
  cr_assert(strstr(text, "test_log.c:") != NULL);
  cr_assert(strstr(text, "He said \"hi\" \\ back new line tab control caf\303\251") !=
            NULL);
  cr_assert_null(strchr(text, '\t'));
  cr_assert_null(strchr(text, '\001'));

  free(text);
  cleanup_dir(directory, "text.log");
}

Test(log, json_format_is_valid_and_escaped) {
  char directory[64];
  make_temp_dir(directory);
  char path[512];
  path_in(directory, "json.log", path, sizeof(path));
  cr_assert(init_log(path, "info", "engine=debug", "json", 0, 0, false));

  log_context_set("download", "42");
  LOG_INFO("He said \"hi\" \\ and\nnew line\ttab caf\303\251");
  log_context_clear();
  log_close();

  char *text = read_text(path);
  cr_assert_not_null(text);
  cr_assert_eq(count_lines(text), 1);
  cJSON *root = cJSON_Parse(text);
  cr_assert_not_null(root);
  cJSON *level = cJSON_GetObjectItemCaseSensitive(root, "level");
  cJSON *category = cJSON_GetObjectItemCaseSensitive(root, "cat");
  cJSON *pid = cJSON_GetObjectItemCaseSensitive(root, "pid");
  cJSON *tid = cJSON_GetObjectItemCaseSensitive(root, "tid");
  cJSON *source = cJSON_GetObjectItemCaseSensitive(root, "src");
  cJSON *message = cJSON_GetObjectItemCaseSensitive(root, "msg");
  cJSON *ctx = cJSON_GetObjectItemCaseSensitive(root, "ctx");
  cr_assert(cJSON_IsString(level));
  cr_assert_str_eq(level->valuestring, "INFO");
  cr_assert(cJSON_IsString(category));
  cr_assert_str_eq(category->valuestring, "app");
  cr_assert(cJSON_IsNumber(pid));
  cr_assert(cJSON_IsNumber(tid));
  cr_assert(cJSON_IsString(source));
  cr_assert(strstr(source->valuestring, "test_log.c:") != NULL);
  cr_assert(cJSON_IsString(message));
  cr_assert_str_eq(message->valuestring,
                   "He said \"hi\" \\ and new line\ttab caf\303\251");
  cr_assert(cJSON_IsObject(ctx));
  cJSON *download = cJSON_GetObjectItemCaseSensitive(ctx, "download");
  cr_assert(cJSON_IsString(download));
  cr_assert_str_eq(download->valuestring, "42");

  cJSON_Delete(root);
  free(text);
  cleanup_dir(directory, "json.log");
}

Test(log, message_truncation) {
  char directory[64];
  make_temp_dir(directory);
  char path[512];
  path_in(directory, "truncate.log", path, sizeof(path));
  cr_assert(init_log(path, "info", NULL, "text", 0, 0, false));

  char message[6000];
  memset(message, 'x', sizeof(message) - 1);
  message[sizeof(message) - 1] = '\0';
  LOG_INFO("%s", message);
  log_close();

  char *text = read_text(path);
  cr_assert_not_null(text);
  cr_assert_eq(count_lines(text), 1);
  cr_assert(strstr(text, "...[truncated]") != NULL);
  cr_assert_lt(strlen(text), 5000);
  free(text);
  cleanup_dir(directory, "truncate.log");
}

Test(log, file_mode_and_rotation) {
  char directory[64];
  make_temp_dir(directory);
  char path[512];
  path_in(directory, "rotate.log", path, sizeof(path));
  int fd = open(path, O_WRONLY | O_CREAT | O_TRUNC, 0644);
  cr_assert_geq(fd, 0);
  cr_assert_eq(fchmod(fd, 0644), 0);
  close(fd);

  cr_assert(init_log(path, "info", NULL, "text", 1024, 3, false));
  for (int i = 0; i < 200; i++)
    LOG_INFO("rotation line %03d padding padding padding padding", i);
  log_close();

  struct stat info;
  cr_assert_eq(stat(path, &info), 0);
  cr_assert_eq(info.st_mode & 0777, 0600);

  char backup[1024];
  for (int i = 1; i <= 3; i++) {
    snprintf(backup, sizeof(backup), "%s.%d", path, i);
    cr_assert_eq(access(backup, F_OK), 0, "missing %s", backup);
  }
  snprintf(backup, sizeof(backup), "%s.4", path);
  cr_assert_neq(access(backup, F_OK), 0);
  cr_assert(init_log(path, "info", NULL, "text", 1024, 2, false));
  for (int i = 0; i < 200; i++)
    LOG_INFO("second rotation line %03d padding padding padding", i);
  log_close();

  snprintf(backup, sizeof(backup), "%s.2", path);
  cr_assert_eq(access(backup, F_OK), 0);
  snprintf(backup, sizeof(backup), "%s.3", path);
  cr_assert_neq(access(backup, F_OK), 0);

  cleanup_dir(directory, "rotate.log");
}

Test(log, sighup_reopens_the_active_file) {
#ifndef _WIN32
  char directory[64];
  make_temp_dir(directory);
  char path[512];
  path_in(directory, "hup.log", path, sizeof(path));
  cr_assert(init_log(path, "info", NULL, "text", 10 * 1024 * 1024, 5, false));
  LOG_INFO("before SIGHUP");

  char moved[1024];
  snprintf(moved, sizeof(moved), "%s.moved", path);
  cr_assert_eq(rename(path, moved), 0);
  cr_assert_eq(raise(SIGHUP), 0);
  LOG_INFO("after SIGHUP");
  log_close();

  char *text = read_text(path);
  cr_assert_not_null(text);
  cr_assert(strstr(text, "after SIGHUP") != NULL);
  cr_assert_null(strstr(text, "before SIGHUP"));
  free(text);

  text = read_text(moved);
  cr_assert_not_null(text);
  cr_assert(strstr(text, "before SIGHUP") != NULL);
  free(text);

  unlink(moved);
  cleanup_dir(directory, "hup.log");
#endif
}

Test(log, reconfigure_keeps_same_path_and_rotates_immediately) {
  char directory[64];
  make_temp_dir(directory);
  char path[512];
  path_in(directory, "reconfigure.log", path, sizeof(path));
  cr_assert(init_log(path, "info", NULL, "text", 1024 * 1024, 2, false));
  LOG_INFO("first line for inode");
  struct stat before;
  cr_assert_eq(stat(path, &before), 0);

  LogConfig config = {.level = "info",
                      .file = path,
                      .format = "text",
                      .max_bytes = 1024 * 1024,
                      .max_files = 2,
                      .stderr_copy = false};
  cr_assert(log_reconfigure(&config));
  struct stat after;
  cr_assert_eq(stat(path, &after), 0);
  cr_assert_eq(before.st_ino, after.st_ino);

  config.max_bytes = 1;
  cr_assert(log_reconfigure(&config));
  char backup[1024];
  snprintf(backup, sizeof(backup), "%s.1", path);
  cr_assert_eq(access(backup, F_OK), 0);
  struct stat rotated;
  cr_assert_eq(stat(path, &rotated), 0);
  cr_assert_eq(rotated.st_size, 0);

  log_close();
  cleanup_dir(directory, "reconfigure.log");
}

Test(log, reconfigure_rejects_invalid_level_and_keeps_sink) {
  char directory[64];
  make_temp_dir(directory);
  char path[512];
  path_in(directory, "invalid.log", path, sizeof(path));
  cr_assert(init_log(path, "info", NULL, "text", 0, 0, false));
  LOG_INFO("before invalid reconfigure");

  LogConfig config = {.level = "loud", .file = path, .stderr_copy = false};
  cr_assert_not(log_reconfigure(&config));
  LOG_INFO("after invalid reconfigure");
  log_close();

  char *text = read_text(path);
  cr_assert_not_null(text);
  cr_assert(strstr(text, "before invalid reconfigure") != NULL);
  cr_assert(strstr(text, "after invalid reconfigure") != NULL);
  free(text);
  cleanup_dir(directory, "invalid.log");
}

Test(log, console_to_file_transition) {
  char directory[64];
  make_temp_dir(directory);
  char path[512];
  char capture[512];
  path_in(directory, "transition.log", path, sizeof(path));
  path_in(directory, "capture.log", capture, sizeof(capture));

  LogConfig initial = {.level = "info", .file = "", .stderr_copy = false};
  LogInitOptions options = {.role = "tests", .config = &initial};
  cr_assert(log_init(&options));

  capture_stderr(capture);
  LOG_INFO("console only line");
  restore_stderr();

  LogConfig file_config = {.level = "info",
                           .file = path,
                           .format = "text",
                           .max_bytes = 0,
                           .max_files = 0,
                           .stderr_copy = false};
  cr_assert(log_reconfigure(&file_config));
  LOG_INFO("file line");
  log_close();

  char *file_text = read_text(path);
  cr_assert_not_null(file_text);
  cr_assert(strstr(file_text, "file line") != NULL);
  cr_assert_null(strstr(file_text, "console only line"));
  free(file_text);

  char *capture_text = read_text(capture);
  cr_assert_not_null(capture_text);
  cr_assert(strstr(capture_text, "console only line") != NULL);
  free(capture_text);

  cleanup_dir(directory, "transition.log");
}

Test(log, open_failure_falls_back_to_stderr) {
  char directory[64];
  make_temp_dir(directory);
  char blocker[1024];
  char path[2048];
  char capture[512];
  path_in(directory, "blocker", blocker, sizeof(blocker));
  path_in(directory, "capture.log", capture, sizeof(capture));
  int fd = open(blocker, O_WRONLY | O_CREAT | O_TRUNC, 0600);
  cr_assert_geq(fd, 0);
  close(fd);
  snprintf(path, sizeof(path), "%s/nested/daemon.log", blocker);

  capture_stderr(capture);
  cr_assert_not(init_log(path, "info", NULL, "text", 0, 0, false));
  LOG_ERROR("fallback line");
  log_close();
  restore_stderr();

  char *text = read_text(capture);
  cr_assert_not_null(text);
  cr_assert(strstr(text, "could not open log file") != NULL);
  cr_assert(strstr(text, "fallback line") != NULL);
  free(text);
  cleanup_dir(directory, "transition.log");
}

Test(log, context_is_set_and_cleared) {
  char directory[64];
  make_temp_dir(directory);
  char path[512];
  path_in(directory, "context.log", path, sizeof(path));
  cr_assert(init_log(path, "info", NULL, "text", 0, 0, false));

  log_context_set("download", "42");
  LOG_INFO("with context");
  log_context_clear();
  LOG_INFO("without context");
  log_close();

  char *text = read_text(path);
  cr_assert_not_null(text);
  char *with = strstr(text, "with context");
  char *without = strstr(text, "without context");
  cr_assert_not_null(with);
  cr_assert_not_null(without);
  char *first_newline = strchr(text, '\n');
  cr_assert_not_null(first_newline);
  cr_assert(first_newline < without);
  cr_assert(strstr(text, "[download=42]") != NULL);
  char *second_newline = strchr(with, '\n');
  cr_assert_not_null(second_newline);
  *second_newline = '\0';
  cr_assert_null(strstr(with, "[download=42]"));

  free(text);
  cleanup_dir(directory, "context.log");
}

struct writer_args {
  int count;
};

static int writer_thread(void *raw) {
  struct writer_args *args = raw;
  for (int i = 0; i < args->count; i++)
    LOG_INFO("concurrent line %d", i);
  return 0;
}

Test(log, concurrent_writers_are_serialised) {
  char directory[64];
  make_temp_dir(directory);
  char path[512];
  path_in(directory, "concurrent.log", path, sizeof(path));
  cr_assert(init_log(path, "info", NULL, "text", 10 * 1024 * 1024, 5, false));

  enum { THREADS = 4 };
  struct writer_args args = {.count = 100};
  thrd_t threads[THREADS];
  for (int i = 0; i < THREADS; i++)
    cr_assert_eq(thrd_create(&threads[i], writer_thread, &args), thrd_success);
  for (int i = 0; i < THREADS; i++) {
    int result = 0;
    cr_assert_eq(thrd_join(threads[i], &result), thrd_success);
    cr_assert_eq(result, 0);
  }
  log_close();

  char *text = read_text(path);
  cr_assert_not_null(text);
  cr_assert_eq(count_lines(text), THREADS * args.count);
  free(text);
  cleanup_dir(directory, "concurrent.log");
}

static int endless_writer(void *unused) {
  (void)unused;
  for (int i = 0; i < 100000; i++)
    LOG_INFO("close race line %d", i);
  return 0;
}

Test(log, close_during_writes_is_safe) {
  char directory[64];
  make_temp_dir(directory);
  char path[512];
  path_in(directory, "close-race.log", path, sizeof(path));
  cr_assert(init_log(path, "info", NULL, "text", 0, 0, false));

  thrd_t thread;
  cr_assert_eq(thrd_create(&thread, endless_writer, NULL), thrd_success);
  struct timespec delay = {.tv_sec = 0, .tv_nsec = 10 * 1000 * 1000};
  thrd_sleep(&delay, NULL);
  log_close();
  int result = 0;
  cr_assert_eq(thrd_join(thread, &result), thrd_success);
  cr_assert_eq(result, 0);
  cleanup_dir(directory, "close-race.log");
}

Test(log, timestamp_uses_rfc3339_with_colon_offset) {
  clear_log_env();
  char directory[64];
  make_temp_dir(directory);
  char path[512];
  path_in(directory, "time-utc.log", path, sizeof(path));

  cr_assert_eq(setenv("TZ", "UTC", 1), 0);
  tzset();
  cr_assert(init_log(path, "info", NULL, "text", 0, 0, false));
  LOG_INFO("utc timestamp");
  log_close();

  char *text = read_text(path);
  cr_assert_not_null(text);
  int year = 0, month = 0, day = 0, hour = 0, minute = 0, second = 0,
      millis = 0;
  char zone[16] = {0};
  int fields = sscanf(text, "%4d-%2d-%2dT%2d:%2d:%2d.%3d%15s", &year, &month,
                      &day, &hour, &minute, &second, &millis, zone);
  cr_assert_eq(fields, 8, "line was: %s", text);
  cr_assert_geq(year, 2024);
  cr_assert_leq(year, 2100);
  cr_assert(strcmp(zone, "Z") == 0 || strcmp(zone, "+00:00") == 0);
  cr_assert_null(strstr(text, "+0000"));
  cr_assert_null(strstr(text, " UTC"));
  free(text);

  cr_assert_eq(setenv("TZ", "America/Los_Angeles", 1), 0);
  tzset();
  path_in(directory, "time-pacific.log", path, sizeof(path));
  cr_assert(init_log(path, "info", NULL, "text", 0, 0, false));
  LOG_INFO("pacific timestamp");
  log_close();

  text = read_text(path);
  cr_assert_not_null(text);
  fields = sscanf(text, "%4d-%2d-%2dT%2d:%2d:%2d.%3d%15s", &year, &month,
                  &day, &hour, &minute, &second, &millis, zone);
  cr_assert_eq(fields, 8, "line was: %s", text);
  cr_assert_eq(zone[0], '-');
  cr_assert_eq(strlen(zone), 6);
  cr_assert_eq(zone[3], ':');
  cr_assert_null(strstr(text, "PST"));
  cr_assert_null(strstr(text, "PDT"));
  free(text);

  cleanup_dir(directory, "time-utc.log");
  cleanup_dir(directory, "time-pacific.log");
}

Test(log, golden_record_matches_shared_fixture) {
  char fixture_path[512];
  snprintf(fixture_path, sizeof(fixture_path),
           "%s/fixtures/log_golden.txt", CDM_TEST_SOURCE_DIR);
  char *fixture = read_text(fixture_path);
  cr_assert_not_null(fixture, "could not read %s", fixture_path);

  char *expected_json = strchr(fixture, '\n');
  cr_assert_not_null(expected_json);
  *expected_json++ = '\0';
  char *expected_text = fixture;
  size_t json_length = strlen(expected_json);
  if (json_length > 0 && expected_json[json_length - 1] == '\n')
    expected_json[json_length - 1] = '\0';

  char text[1024];
  char json[1024];
  cr_assert(log_render_record(text, sizeof(text),
                              "2026-12-03T14:02:11.384+01:00", LOG_INFO,
                              "engine", 1234, 5678, "download=42",
                              "src/engine/engine_runner.c", 394,
                              "Download complete: /home/u/Downloads/file.iso",
                              false));
  cr_assert(log_render_record(json, sizeof(json),
                              "2026-12-03T14:02:11.384+01:00", LOG_INFO,
                              "engine", 1234, 5678, "download=42",
                              "src/engine/engine_runner.c", 394,
                              "Download complete: /home/u/Downloads/file.iso",
                              true));

  size_t text_length = strlen(text);
  if (text_length > 0 && text[text_length - 1] == '\n')
    text[text_length - 1] = '\0';
  size_t rendered_json_length = strlen(json);
  if (rendered_json_length > 0 && json[rendered_json_length - 1] == '\n')
    json[rendered_json_length - 1] = '\0';

  cr_assert_str_eq(text, expected_text);
  cr_assert_str_eq(json, expected_json);
  free(fixture);
}

Test(log, file_sink_works_when_stdin_is_closed) {
  char directory[64];
  make_temp_dir(directory);
  char path[512];
  path_in(directory, "fd-zero.log", path, sizeof(path));

  close(STDIN_FILENO);
  cr_assert(init_log(path, "info", NULL, "text", 0, 0, false));
  LOG_INFO("descriptor zero");
  log_close();

  char *text = read_text(path);
  cr_assert_not_null(text);
  cr_assert(strstr(text, "descriptor zero") != NULL);
  free(text);

  int null_fd = open("/dev/null", O_RDONLY);
  if (null_fd >= 0) {
    (void)dup2(null_fd, STDIN_FILENO);
    close(null_fd);
  }
  cleanup_dir(directory, "fd-zero.log");
}
