// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Opu Hossain

#include "cli.h"

#include "../persistence/export.h"
#include "../platform/ipc_socket.h"
#include "../platform/log_sink.h"
#include "../platform/paths.h"
#include "../platform/thread.h"
#include "../utils/config.h"
#include "../utils/i18n.h"
#include "../utils/log.h"
#include "../utils/path.h"
#include "../vendor/cJSON.h"
#include "platform/ipc_protocol.h"

#include <errno.h>
#include <ctype.h>
#include <fcntl.h>
#include <limits.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>

#ifndef CDM_VERSION
#define CDM_VERSION "unknown"
#endif

/* Helpers */

/**
 * Parse --cookie, --referrer, --sha256, --limit, --header from
 * argv[i..argc-1] and fill *opts_out.
 *
 * @return true if any option was present (so opts_out is meaningful)
 */
static bool parse_u64(const char *text, uint64_t *out) {
  if (!text || text[0] == '\0' || text[0] == '-')
    return false;
  errno = 0;
  char *end = NULL;
  unsigned long long value = strtoull(text, &end, 10);
  if (errno == ERANGE || end == text || *end != '\0')
    return false;
  *out = (uint64_t)value;
  return true;
}

static bool parse_id(const char *text, uint32_t *out) {
  uint64_t value = 0;
  if (!parse_u64(text, &value) || value == 0 || value > UINT32_MAX)
    return false;
  *out = (uint32_t)value;
  return true;
}

static bool parse_add_options(int argc, char **argv, int first_opt_index,
                              char *headers_buf, size_t headers_capacity,
                              IpcDownloadOptions *opts_out, bool *valid_out) {
  const char *cookie = NULL;
  const char *referrer = NULL;
  const char *sha256 = NULL;
  uint64_t speed_limit = 0;
  bool has_options = false;
  bool valid = (argc - first_opt_index) % 2 == 0;

  for (int i = first_opt_index; i + 1 < argc; i += 2) {
    if (strcmp(argv[i], "--cookie") == 0) {
      cookie = argv[i + 1];
      has_options = true;
    } else if (strcmp(argv[i], "--referrer") == 0) {
      referrer = argv[i + 1];
      has_options = true;
    } else if (strcmp(argv[i], "--sha256") == 0) {
      sha256 = argv[i + 1];
      has_options = true;
    } else if (strcmp(argv[i], "--limit") == 0) {
      if (!parse_u64(argv[i + 1], &speed_limit)) {
        LOG_WARN("Invalid speed limit: %s", argv[i + 1]);
        valid = false;
      }
      has_options = true;
    } else if (strcmp(argv[i], "--header") == 0) {
      size_t current_len = strlen(headers_buf);
      size_t value_len = strlen(argv[i + 1]);
      size_t separator_len = headers_buf[0] ? 1 : 0;
      if (current_len + separator_len + value_len >= headers_capacity) {
        LOG_WARN("Header is too long");
        valid = false;
      } else {
        if (separator_len)
          headers_buf[current_len++] = '\n';
        memcpy(headers_buf + current_len, argv[i + 1], value_len + 1);
      }
      has_options = true;
    } else {
      LOG_WARN("Unknown flag: %s", argv[i]);
      valid = false;
    }
  }

  *opts_out = (IpcDownloadOptions){
      .cookie = cookie,
      .referrer = referrer,
      .extra_headers = headers_buf[0] ? headers_buf : NULL,
      .expected_sha256 = sha256,
      .speed_limit_bps = speed_limit,
  };

  *valid_out = valid;
  return has_options;
}

static void print_list_row(const IpcDownloadRecord *row) {
  const char *filename = strrchr(row->dest_path, '/');
  filename = filename ? filename + 1 : row->dest_path;
  char percent[16], size[32];
  if (row->progress < 0)
    snprintf(percent, sizeof(percent), "?");
  else
    snprintf(percent, sizeof(percent), "%.0f%%", row->progress * 100.0f);
  if (row->total_size)
    snprintf(size, sizeof(size), "%llu",
             (unsigned long long)row->total_size);
  else
    snprintf(size, sizeof(size), "?");
  printf("%u\t%s\t%s\t%s\t", row->id, row->status, percent, size);
  for (const char *p = filename; *p; p++)
    putchar(*p == '\t' || *p == '\n' || *p == '\r' ? ' ' : *p);
  putchar('\n');
}

static int run_list(int sock, uint16_t daemon_version, int argc, char **argv) {
  uint32_t offset = 0, limit = 100;
  char status[16] = {0};
  if ((argc - 2) % 2 != 0) {
    fprintf(stderr, "%s\n", tr("cli.usage.list"));
    return 1;
  }
  for (int i = 2; i < argc; i += 2) {
    uint64_t value;
    if (strcmp(argv[i], "--offset") == 0) {
      if (!parse_u64(argv[i + 1], &value) || value > UINT32_MAX) {
        fprintf(stderr, "%s %s\n", tr("cli.error.invalid_offset"), argv[i + 1]);
        return 1;
      }
      offset = (uint32_t)value;
    } else if (strcmp(argv[i], "--limit") == 0) {
      if (!parse_u64(argv[i + 1], &value) || value == 0 ||
          value > IPC_LIST_PAGE_MAX) {
        fprintf(stderr, "%s%d\n", tr("cli.error.invalid_limit"), IPC_LIST_PAGE_MAX);
        return 1;
      }
      limit = (uint32_t)value;
    } else if (strcmp(argv[i], "--status") == 0) {
      size_t length = strlen(argv[i + 1]);
      if (length == 0 || length >= sizeof(status)) {
        fprintf(stderr, "%s\n", tr("cli.error.invalid_status"));
        return 1;
      }
      for (size_t j = 0; j < length; j++)
        status[j] = (char)toupper((unsigned char)argv[i + 1][j]);
      if (strcmp(status, "QUEUED") && strcmp(status, "ACTIVE") &&
          strcmp(status, "PAUSED") && strcmp(status, "DONE") &&
          strcmp(status, "ERROR") && strcmp(status, "CANCELED")) {
        fprintf(stderr, "%s: %s\n", tr("cli.error.invalid_status"), argv[i + 1]);
        return 1;
      }
    } else {
      fprintf(stderr, "%s %s\n", tr("cli.error.unknown_list_flag"), argv[i]);
      return 1;
    }
  }

  if (daemon_version < 2) {
    fprintf(stderr, "%s\n", tr("cli.error.list_size_unsupported"));
    return 1;
  }
  IpcDownloadRecord *rows = calloc(IPC_LIST_PAGE_MAX, sizeof(*rows));
  if (!rows)
    return 1;
  uint32_t raw_offset = status[0] ? 0 : offset;
  uint64_t matched = 0;
  uint32_t printed = 0;
  bool header_printed = false;
  int result = 0;
  while (printed < limit) {
    uint32_t total = 0;
    uint32_t request_limit = status[0] ? IPC_LIST_PAGE_MAX : limit;
    int count = ipc_send_list_page_with_size(sock, raw_offset, request_limit,
                                              rows, IPC_LIST_PAGE_MAX, &total);
    if (count < 0) {
      fprintf(stderr, "%s\n", tr("cli.error.list_ipc"));
      result = 1;
      break;
    }
    if (!header_printed) {
      puts(tr("cli.list.header"));
      header_printed = true;
    }
    for (int i = 0; i < count && printed < limit; i++) {
      if (status[0] && strcmp(rows[i].status, status) != 0)
        continue;
      if (status[0] && matched++ < offset)
        continue;
      print_list_row(&rows[i]);
      printed++;
    }
    uint64_t next_offset = (uint64_t)raw_offset + (uint32_t)count;
    if (count == 0 || next_offset >= total || !status[0])
      break;
    raw_offset = (uint32_t)next_offset;
  }
  free(rows);
  return result;
}

static int run_export(int sock, uint16_t daemon_version, int argc,
                      char **argv) {
  const char *destination = NULL;
  bool history = false, secrets = false;
  for (int i = 2; i < argc; i++) {
    if (strcmp(argv[i], "--out") == 0 && i + 1 < argc && !destination)
      destination = argv[++i];
    else if (strcmp(argv[i], "--include-history") == 0 && !history)
      history = true;
    else if (strcmp(argv[i], "--include-secrets") == 0 && !secrets)
      secrets = true;
    else {
      fprintf(stderr, "%s\n", tr("cli.usage.export"));
      return 1;
    }
  }
  if (!destination || !destination[0]) {
    fprintf(stderr, "%s\n", tr("cli.usage.export"));
    return 1;
  }
  if (secrets)
    fprintf(stderr, "%s\n", tr("cli.warn.export_secrets"));
  if (history)
    fprintf(stderr, "%s\n", tr("cli.warn.export_history"));
  if (export_json_file(sock, daemon_version, destination, history, secrets) != 0) {
    fprintf(stderr, "%s\n", tr("cli.error.export"));
    return 1;
  }
  printf("%s %s\n", tr("cli.exported"), destination);
  return 0;
}

static int run_import(int sock, uint16_t daemon_version, int argc,
                      char **argv) {
  const char *source = NULL;
  bool replace = false, mode_set = false, yes = false;
  for (int i = 2; i < argc; i++) {
    if (strcmp(argv[i], "--in") == 0 && i + 1 < argc && !source)
      source = argv[++i];
    else if (strcmp(argv[i], "--merge") == 0 && !mode_set)
      mode_set = true;
    else if (strcmp(argv[i], "--replace") == 0 && !mode_set) {
      mode_set = true;
      replace = true;
    } else if (strcmp(argv[i], "--yes") == 0 && !yes)
      yes = true;
    else {
      fprintf(stderr, "%s\n", tr("cli.usage.import"));
      return 1;
    }
  }
  if (!source || !source[0] || (yes && !replace)) {
    fprintf(stderr, "%s\n", tr("cli.usage.import"));
    return 1;
  }
  if (daemon_version < 12) {
    fprintf(stderr, "%s\n", tr("cli.error.import_version"));
    return 1;
  }
  if (replace && !yes) {
    if (!isatty(STDIN_FILENO)) {
      fprintf(stderr, "%s\n", tr("cli.error.import_yes"));
      return 1;
    }
    char answer[16];
    fputs(tr("cli.import.confirm"), stderr);
    if (!fgets(answer, sizeof(answer), stdin) ||
        (strcmp(answer, "y\n") != 0 && strcmp(answer, "yes\n") != 0))
      return 1;
  }
  /* TODO(platform): choose the native path canonicalization/console prompt. */
  char resolved[PATH_MAX];
  if (!realpath(source, resolved)) {
    fprintf(stderr, "%s %s\n", tr("cli.error.import_file"), strerror(errno));
    return 1;
  }
  IpcResult result = IPC_RESULT_ERROR;
  if (ipc_send_import_json_v1(sock, resolved, replace, &result) != 0 ||
      result != IPC_RESULT_OK) {
    fprintf(stderr, "%s (%s)\n", tr("cli.error.import"),
            result == IPC_RESULT_REJECTED ? tr("cli.error.import_rejected")
                                          : tr("cli.error.import_daemon"));
    return 1;
  }
  puts(tr(replace ? "cli.import.replaced" : "cli.import.merged"));
  return 0;
}

static int submit_add(int sock, uint16_t daemon_version, const char *url,
                      const char *dest_dir, const IpcDownloadOptions *opts) {
  IpcDownloadOptions selected_opts = opts ? *opts : (IpcDownloadOptions){0};
  selected_opts.auto_directory = !dest_dir || !dest_dir[0];
  char filename[512];
  char full_path[IPC_MAX_PATH_LEN];
  char unique_path[IPC_MAX_PATH_LEN];
  if (!dest_dir || !dest_dir[0])
    dest_dir = config_get_default_download_dir();
  path_filename_from_url(url, filename, sizeof(filename));
  bool prepared = path_join(dest_dir, filename, full_path, sizeof(full_path));
  if (prepared && selected_opts.auto_directory && daemon_version >= 6)
    memcpy(unique_path, full_path, strlen(full_path) + 1);
  else if (prepared)
    prepared = path_make_unique(full_path, unique_path, sizeof(unique_path));
  if (!prepared) {
    fprintf(stderr, "%s\n", tr("cli.error.destination"));
    return 1;
  }
  IpcAddResponse add = {0};
  if (daemon_version >= 6) {
    if (ipc_send_add_download_v3(sock, url, unique_path, &selected_opts,
                                 true, &add) != 0)
      add.result = IPC_RESULT_ERROR;
  } else if (daemon_version >= 3) {
    if (ipc_send_add_download_v2(sock, url, unique_path, opts, true, &add) != 0)
      add.result = IPC_RESULT_ERROR;
  } else {
    add.id = ipc_send_add_download_auto(sock, url, unique_path, opts);
    add.result = add.id ? IPC_RESULT_OK : IPC_RESULT_ERROR;
  }
  if (!add.id) {
    fprintf(stderr, "%s\n", tr("cli.error.add_rejected"));
    return 1;
  }
  if (add.result == IPC_RESULT_REJECTED)
    printf("%s %u)\n", tr("cli.add.duplicate"), add.id);
  else
    printf("%s %u%s %s%s\n", tr("cli.add.created"), add.id,
           tr("cli.add.initial_path"), unique_path,
           tr("cli.add.final_note"));
  return 0;
}

static bool batch_url_valid(const char *url) {
  const char *host = NULL;
  if (strncmp(url, "https://", 8) == 0)
    host = url + 8;
  else if (strncmp(url, "http://", 7) == 0)
    host = url + 7;
  if (!host || !*host || *host == '/' || *host == '?' || *host == '#')
    return false;
  for (const unsigned char *p = (const unsigned char *)url; *p; ++p)
    if (isspace(*p) || iscntrl(*p))
      return false;
  return true;
}

static int run_batch_add(int sock, uint16_t daemon_version, const char *file,
                         const char *dest_dir) {
  FILE *fp = fopen(file, "r");
  if (!fp) {
    fprintf(stderr, "%s %s\n", tr("cli.error.url_file"), strerror(errno));
    return 2;
  }
  char line[4096];
  unsigned long line_number = 0;
  int result = 0;
  while (fgets(line, sizeof(line), fp)) {
    line_number++;
    size_t length = strlen(line);
    bool complete = length && line[length - 1] == '\n';
    if (!complete && !feof(fp)) {
      int ch;
      while ((ch = fgetc(fp)) != '\n' && ch != EOF) {}
      fprintf(stderr, "%s %lu: %s\n", tr("cli.batch.line"), line_number,
              tr("cli.error.url_long"));
      result = 1;
      continue;
    }
    while (length && (line[length - 1] == '\n' ||
                      line[length - 1] == '\r' ||
                      isspace((unsigned char)line[length - 1])))
      line[--length] = '\0';
    char *url = line;
    while (isspace((unsigned char)*url))
      url++;
    if (!*url || *url == '#')
      continue;
    printf("%s %lu: ", tr("cli.batch.line"), line_number);
    if (!batch_url_valid(url) ||
        submit_add(sock, daemon_version, url, dest_dir, NULL) != 0) {
      puts(tr("cli.batch.failed"));
      result = 1;
    }
  }
  if (ferror(fp)) {
    fprintf(stderr, "%s %s\n", tr("cli.error.url_file"), strerror(errno));
    result = 2;
  }
  fclose(fp);
  return result;
}
/* Configuration commands ------------------------------------------------- */

#define CONFIG_JSON_MAX 65536

/** Send a config request and read the daemon's length-prefixed JSON reply. */
static char *config_exchange(int sock, MsgType type, const char *payload) {
  uint32_t length = payload ? (uint32_t)strlen(payload) : 0;
  MsgHeader header = {.length = length, .type = type};
  if (ipc_write_exact(sock, &header, sizeof(header)) != 0)
    return NULL;
  if (length > 0 && ipc_write_exact(sock, payload, length) != 0)
    return NULL;

  uint32_t reply_length = 0;
  if (ipc_read_exact(sock, &reply_length, sizeof(reply_length)) != 0 ||
      reply_length == 0 || reply_length > CONFIG_JSON_MAX)
    return NULL;
  char *reply = malloc((size_t)reply_length + 1);
  if (!reply)
    return NULL;
  if (ipc_read_exact(sock, reply, reply_length) != 0) {
    free(reply);
    return NULL;
  }
  reply[reply_length] = '\0';
  return reply;
}

/** Fetch the full config response object, or NULL on transport/parse error. */
static cJSON *config_fetch(int sock) {
  char *reply = config_exchange(sock, MSG_CONFIG_GET_V1, NULL);
  if (!reply)
    return NULL;
  cJSON *root = cJSON_Parse(reply);
  free(reply);
  return root;
}

/** Look up a dotted `group.key` path inside a JSON object. */
static cJSON *config_lookup(cJSON *root, const char *path) {
  if (!root || !path)
    return NULL;
  char buffer[256];
  snprintf(buffer, sizeof(buffer), "%s", path);
  cJSON *node = root;
  char *save = NULL;
  for (char *part = strtok_r(buffer, ".", &save); part;
       part = strtok_r(NULL, ".", &save)) {
    if (!cJSON_IsObject(node))
      return NULL;
    node = cJSON_GetObjectItemCaseSensitive(node, part);
    if (!node)
      return NULL;
  }
  return node;
}

static void config_print_value(const cJSON *node) {
  if (cJSON_IsString(node) && node->valuestring)
    printf("%s\n", node->valuestring);
  else if (cJSON_IsBool(node))
    puts(cJSON_IsTrue(node) ? "true" : "false");
  else if (cJSON_IsNumber(node)) {
    double value = node->valuedouble;
    if (value == (double)(long long)value)
      printf("%lld\n", (long long)value);
    else
      printf("%g\n", value);
  } else {
    char *text = cJSON_PrintUnformatted(node);
    if (text) {
      puts(text);
      free(text);
    }
  }
}

/**
 * Replace `path` in `config` with `text`, keeping the existing scalar type.
 * Only paths that already exist are accepted, except `proxy.password`, which
 * is intentionally absent from GET replies.
 */
static bool config_assign(cJSON *config, const char *path, const char *text,
                          char *error, size_t error_size) {
  char buffer[256];
  snprintf(buffer, sizeof(buffer), "%s", path);
  char *save = NULL;
  char *part = strtok_r(buffer, ".", &save);
  if (!part) {
    snprintf(error, error_size, "Setting name is empty");
    return false;
  }
  cJSON *parent = config;
  char *leaf = part;
  while ((part = strtok_r(NULL, ".", &save))) {
    if (!cJSON_IsObject(parent)) {
      snprintf(error, error_size, "%s is not a settings group", leaf);
      return false;
    }
    parent = cJSON_GetObjectItemCaseSensitive(parent, leaf);
    if (!parent) {
      snprintf(error, error_size, "Unknown setting '%s'", path);
      return false;
    }
    leaf = part;
  }

  cJSON *current = cJSON_GetObjectItemCaseSensitive(parent, leaf);
  if (!current) {
    if (strcmp(path, "proxy.password") != 0) {
      snprintf(error, error_size, "Unknown setting '%s'", path);
      return false;
    }
    cJSON_AddStringToObject(parent, leaf, text);
    return true;
  }

  if (cJSON_IsBool(current)) {
    bool value;
    if (strcmp(text, "true") == 0 || strcmp(text, "1") == 0 ||
        strcmp(text, "yes") == 0)
      value = true;
    else if (strcmp(text, "false") == 0 || strcmp(text, "0") == 0 ||
             strcmp(text, "no") == 0)
      value = false;
    else {
      snprintf(error, error_size, "%s must be true or false", path);
      return false;
    }
    cJSON_ReplaceItemInObjectCaseSensitive(parent, leaf,
                                           cJSON_CreateBool(value));
    return true;
  }
  if (cJSON_IsNumber(current)) {
    errno = 0;
    char *end = NULL;
    long long value = strtoll(text, &end, 10);
    if (errno == ERANGE || end == text || *end != '\0') {
      snprintf(error, error_size, "%s must be a whole number", path);
      return false;
    }
    cJSON_ReplaceItemInObjectCaseSensitive(parent, leaf,
                                           cJSON_CreateNumber((double)value));
    return true;
  }
  if (cJSON_IsString(current)) {
    cJSON_ReplaceItemInObjectCaseSensitive(parent, leaf,
                                           cJSON_CreateString(text));
    return true;
  }
  snprintf(error, error_size, "%s cannot be edited", path);
  return false;
}

static bool config_write_json_file(const char *destination, cJSON *root) {
  size_t length = strlen(destination);
  if (length == 0 || length > 4000)
    return false;
  char temporary[4096];
  int written = snprintf(temporary, sizeof(temporary), "%s.tmp.XXXXXX",
                         destination);
  if (written < 0 || (size_t)written >= sizeof(temporary))
    return false;
  int fd = mkstemp(temporary);
  if (fd < 0)
    return false;
  bool ok = fchmod(fd, 0600) == 0;
  FILE *file = ok ? fdopen(fd, "wb") : NULL;
  if (!file) {
    close(fd);
    unlink(temporary);
    return false;
  }
  char *text = cJSON_Print(root);
  ok = text != NULL && fputs(text, file) != EOF && fputc('\n', file) != EOF &&
       fflush(file) == 0 && fsync(fileno(file)) == 0;
  if (text)
    cJSON_free(text);
  if (fclose(file) != 0)
    ok = false;
  if (ok)
    ok = rename(temporary, destination) == 0;
  if (!ok)
    unlink(temporary);
  return ok;
}

#define CONFIG_IMPORT_MAX (1024 * 1024)

static void config_usage(void);

static char *config_read_json_file(const char *source, char *error,
                                   size_t error_size) {
  int fd = open(source, O_RDONLY | O_CLOEXEC | O_NOFOLLOW);
  struct stat info;
  if (fd < 0 || fstat(fd, &info) != 0 || !S_ISREG(info.st_mode) ||
      info.st_size <= 0 || info.st_size > CONFIG_IMPORT_MAX) {
    if (fd >= 0)
      close(fd);
    snprintf(error, error_size, "Could not read settings file");
    return NULL;
  }
  size_t length = (size_t)info.st_size;
  char *buffer = malloc(length + 1);
  if (!buffer) {
    close(fd);
    snprintf(error, error_size, "Out of memory");
    return NULL;
  }
  size_t used = 0;
  while (used < length) {
    ssize_t got = read(fd, buffer + used, length - used);
    if (got < 0 && errno == EINTR)
      continue;
    if (got <= 0) {
      free(buffer);
      close(fd);
      snprintf(error, error_size, "Could not read settings file");
      return NULL;
    }
    used += (size_t)got;
  }
  close(fd);
  buffer[length] = '\0';
  return buffer;
}

/** Reject unknown groups/keys before handing the patch to the daemon. */
static bool config_keys_known(const cJSON *reference, const cJSON *candidate,
                              const char *prefix, char *error,
                              size_t error_size) {
  if (!cJSON_IsObject(candidate)) {
    snprintf(error, error_size, "Setting group '%s' must be an object",
             prefix[0] ? prefix : "settings");
    return false;
  }
  for (const cJSON *item = candidate->child; item; item = item->next) {
    if (!item->string || !item->string[0]) {
      snprintf(error, error_size, "Settings contain an unnamed value");
      return false;
    }
    char path[256];
    int written = prefix[0]
                      ? snprintf(path, sizeof(path), "%s.%s", prefix,
                                 item->string)
                      : snprintf(path, sizeof(path), "%s", item->string);
    if (written < 0 || (size_t)written >= sizeof(path)) {
      snprintf(error, error_size, "Setting name is too long");
      return false;
    }
    const cJSON *existing =
        cJSON_GetObjectItemCaseSensitive(reference, item->string);
    if (!existing) {
      /* The password is intentionally absent from GET replies. */
      if (strcmp(path, "proxy.password") == 0)
        continue;
      snprintf(error, error_size, "Unknown setting '%s'", path);
      return false;
    }
    if (cJSON_IsObject(existing)) {
      if (!config_keys_known(existing, item, path, error, error_size))
        return false;
    } else if (cJSON_IsObject(item) || cJSON_IsArray(item) ||
               cJSON_IsNull(item)) {
      snprintf(error, error_size, "Invalid value for '%s'", path);
      return false;
    }
  }
  return true;
}

static int config_export(int sock, int argc, char **argv) {
  const char *destination = NULL;
  for (int i = 3; i < argc; i++) {
    if (strcmp(argv[i], "--out") == 0 && i + 1 < argc && !destination)
      destination = argv[++i];
    else if (argv[i][0] != '-' && !destination)
      destination = argv[i];
    else {
      config_usage();
      return 1;
    }
  }
  if (!destination || !destination[0]) {
    config_usage();
    return 1;
  }

  cJSON *reply = config_fetch(sock);
  cJSON *settings =
      reply ? cJSON_GetObjectItemCaseSensitive(reply, "config") : NULL;
  if (!cJSON_IsObject(settings)) {
    LOG_DEBUG("Config export: daemon reply has no config object");
    fprintf(stderr, "Could not read settings from the daemon.\n");
    cJSON_Delete(reply);
    return 1;
  }

  cJSON *document = cJSON_CreateObject();
  cJSON *copy = cJSON_Duplicate(settings, 1);
  if (copy) {
    /* Scanner arguments are marked secret in config/schema.toml. They stay
     * in the daemon/GET view for local editing, but ordinary exports omit
     * them; `cdm export --include-secrets` is the explicit archive path. */
    cJSON *security = cJSON_GetObjectItemCaseSensitive(copy, "security");
    if (security)
      cJSON_DeleteItemFromObjectCaseSensitive(security, "scanner_args");
  }
  bool ok = document && cJSON_AddNumberToObject(document, "version", 1) &&
            copy && cJSON_AddItemToObject(document, "settings", copy);
  ok = ok && config_write_json_file(destination, document);
  cJSON_Delete(document);
  cJSON_Delete(reply);
  if (!ok) {
    LOG_DEBUG("Config export failed for %s", destination);
    fputs("Could not export settings (output path or write error).\n", stderr);
    return 1;
  }
  printf("Exported settings to %s\n", destination);
  return 0;
}

static int config_import(int sock, int argc, char **argv) {
  const char *source = NULL;
  for (int i = 3; i < argc; i++) {
    if (strcmp(argv[i], "--in") == 0 && i + 1 < argc && !source)
      source = argv[++i];
    else if (argv[i][0] != '-' && !source)
      source = argv[i];
    else {
      config_usage();
      return 1;
    }
  }
  if (!source || !source[0]) {
    config_usage();
    return 1;
  }

  char error[256] = {0};
  char *text = config_read_json_file(source, error, sizeof(error));
  if (!text) {
    fprintf(stderr, "%s\n", error);
    return 1;
  }
  cJSON *document = cJSON_Parse(text);
  free(text);
  if (!document) {
    LOG_DEBUG("Config import: invalid JSON in %s", source);
    fputs("Settings file is not valid JSON.\n", stderr);
    return 1;
  }

  bool has_version = false, has_settings = false;
  for (const cJSON *item = document->child; item; item = item->next) {
    const char *name = item->string;
    if (name && strcmp(name, "version") == 0) {
      if (!cJSON_IsNumber(item) || item->valuedouble != 1) {
        fputs("Settings file has an unsupported version.\n", stderr);
        cJSON_Delete(document);
        return 1;
      }
      has_version = true;
    } else if (name && strcmp(name, "settings") == 0) {
      if (!cJSON_IsObject(item)) {
        fputs("Settings file has no settings object.\n", stderr);
        cJSON_Delete(document);
        return 1;
      }
      has_settings = true;
    } else {
      fprintf(stderr, "Unknown top-level key in settings file: %s\n",
              name ? name : "(unnamed)");
      cJSON_Delete(document);
      return 1;
    }
  }
  if (!has_version || !has_settings) {
    fputs("Settings file needs version and settings.\n", stderr);
    cJSON_Delete(document);
    return 1;
  }

  cJSON *reply = config_fetch(sock);
  cJSON *current =
      reply ? cJSON_GetObjectItemCaseSensitive(reply, "config") : NULL;
  cJSON *version = reply ? cJSON_GetObjectItemCaseSensitive(reply, "version")
                         : NULL;
  if (!cJSON_IsObject(current) || !cJSON_IsNumber(version)) {
    LOG_DEBUG("Config import: daemon reply has no config/version");
    fputs("Could not read settings from the daemon.\n", stderr);
    cJSON_Delete(document);
    cJSON_Delete(reply);
    return 1;
  }
  cJSON *settings = cJSON_GetObjectItemCaseSensitive(document, "settings");
  if (!config_keys_known(current, settings, "", error, sizeof(error))) {
    fprintf(stderr, "%s\n", error);
    cJSON_Delete(document);
    cJSON_Delete(reply);
    return 1;
  }

  cJSON *request = cJSON_CreateObject();
  bool ok = request &&
            cJSON_AddNumberToObject(request, "base_version",
                                    version->valuedouble) &&
            cJSON_AddItemToObject(request, "config",
                                  cJSON_Duplicate(settings, 1));
  char *body = ok ? cJSON_PrintUnformatted(request) : NULL;
  cJSON_Delete(request);
  cJSON_Delete(document);
  cJSON_Delete(reply);
  if (!body) {
    LOG_DEBUG("Config import: could not encode the settings update");
    fputs("Could not encode the settings update.\n", stderr);
    return 1;
  }

  char *answer = config_exchange(sock, MSG_CONFIG_SET_V1, body);
  free(body);
  if (!answer) {
    LOG_DEBUG("Config import: daemon did not answer the settings update");
    fputs("The daemon did not answer the settings update.\n", stderr);
    return 1;
  }
  cJSON *response = cJSON_Parse(answer);
  free(answer);
  if (!response) {
    LOG_DEBUG("Config import: daemon returned malformed settings JSON");
    fputs("The daemon returned malformed settings JSON.\n", stderr);
    return 1;
  }
  cJSON *accepted = cJSON_GetObjectItemCaseSensitive(response, "ok");
  cJSON *saved = cJSON_GetObjectItemCaseSensitive(response, "version");
  if (cJSON_IsTrue(accepted)) {
    printf("Imported settings (version %lld).\n",
           cJSON_IsNumber(saved) ? (long long)saved->valuedouble : 0);
    cJSON_Delete(response);
    return 0;
  }
  cJSON *message = cJSON_GetObjectItemCaseSensitive(response, "error");
  fprintf(stderr, "%s\n",
          cJSON_IsString(message) ? message->valuestring
                                  : "The daemon rejected the settings.");
  cJSON_Delete(response);
  return 1;
}

static void config_usage(void) {
  puts("Usage: cdm config <command>");
  puts("  path                           Print the active config.toml path");
  puts("  get [section.key]              Show the daemon's live configuration");
  puts("  set <section.key> <value> ...  Validate, save, and apply settings");
  puts("  check                          Verify the daemon's configuration loads");
  puts("  export FILE                    Write versioned, redacted settings JSON");
  puts("  import FILE                    Validate and apply a settings JSON file");
}

static int run_config(int sock, int argc, char **argv) {
  const char *sub = argc >= 3 ? argv[2] : "";
  if (strcmp(sub, "path") == 0) {
    char path[1024];
    config_get_file_path(path, sizeof(path));
    puts(path);
    return 0;
  }

  if (strcmp(sub, "get") == 0) {
    cJSON *root = config_fetch(sock);
    if (!root) {
      fputs("Could not read settings from the daemon.\n", stderr);
      return 1;
    }
    if (argc >= 4) {
      cJSON *node = config_lookup(root, argv[3]);
      if (!node) {
        /* Accept both `version` (envelope) and `downloads.max_concurrent`
         * (relative to the config object). */
        node = config_lookup(
            cJSON_GetObjectItemCaseSensitive(root, "config"), argv[3]);
      }
      if (!node) {
        fprintf(stderr, "Unknown setting '%s'\n", argv[3]);
        cJSON_Delete(root);
        return 1;
      }
      config_print_value(node);
    } else {
      cJSON *config = cJSON_GetObjectItemCaseSensitive(root, "config");
      char *text = cJSON_Print(config ? config : root);
      if (text) {
        puts(text);
        free(text);
      }
    }
    cJSON_Delete(root);
    return 0;
  }

  if (strcmp(sub, "check") == 0) {
    cJSON *root = config_fetch(sock);
    if (!root) {
      fputs("Could not read settings from the daemon.\n", stderr);
      return 1;
    }
    cJSON *ok = cJSON_GetObjectItemCaseSensitive(root, "ok");
    cJSON *version = cJSON_GetObjectItemCaseSensitive(root, "version");
    if (cJSON_IsTrue(ok))
      printf("Configuration is valid (version %lld).\n",
             cJSON_IsNumber(version) ? (long long)version->valuedouble : 0);
    else {
      cJSON *message = cJSON_GetObjectItemCaseSensitive(root, "error");
      fprintf(stderr, "Configuration is invalid: %s\n",
              cJSON_IsString(message) ? message->valuestring : "unknown error");
      cJSON_Delete(root);
      return 1;
    }
    cJSON_Delete(root);
    return 0;
  }

  if (strcmp(sub, "set") == 0) {
    if (argc < 5 || (argc - 3) % 2 != 0) {
      fputs("Usage: cdm config set <section.key> <value> "
            "[<section.key> <value> ...]\n",
            stderr);
      return 1;
    }
    cJSON *root = config_fetch(sock);
    if (!root) {
      fputs("Could not read settings from the daemon.\n", stderr);
      return 1;
    }
    cJSON *config = cJSON_GetObjectItemCaseSensitive(root, "config");
    cJSON *version = cJSON_GetObjectItemCaseSensitive(root, "version");
    if (!cJSON_IsObject(config) || !cJSON_IsNumber(version)) {
      fputs("Daemon returned an unexpected settings reply.\n", stderr);
      cJSON_Delete(root);
      return 1;
    }

    char error[256] = {0};
    for (int i = 3; i + 1 < argc; i += 2) {
      if (!config_assign(config, argv[i], argv[i + 1], error,
                         sizeof(error))) {
        fprintf(stderr, "%s\n", error);
        cJSON_Delete(root);
        return 1;
      }
    }

    cJSON *request = cJSON_CreateObject();
    cJSON_AddNumberToObject(request, "base_version", version->valuedouble);
    cJSON_AddItemToObject(request, "config", cJSON_Duplicate(config, 1));
    char *body = cJSON_PrintUnformatted(request);
    cJSON_Delete(request);
    cJSON_Delete(root);
    if (!body) {
      fputs("Could not encode the settings update.\n", stderr);
      return 1;
    }

    char *reply = config_exchange(sock, MSG_CONFIG_SET_V1, body);
    free(body);
    if (!reply) {
      fputs("The daemon did not answer the settings update.\n", stderr);
      return 1;
    }
    cJSON *response = cJSON_Parse(reply);
    free(reply);
    if (!response) {
      fputs("The daemon returned malformed settings JSON.\n", stderr);
      return 1;
    }
    cJSON *ok = cJSON_GetObjectItemCaseSensitive(response, "ok");
    cJSON *saved = cJSON_GetObjectItemCaseSensitive(response, "version");
    if (cJSON_IsTrue(ok)) {
      printf("Saved settings (version %lld).\n",
             cJSON_IsNumber(saved) ? (long long)saved->valuedouble : 0);
      cJSON_Delete(response);
      return 0;
    }
    cJSON *message = cJSON_GetObjectItemCaseSensitive(response, "error");
    fprintf(stderr, "%s\n",
            cJSON_IsString(message) ? message->valuestring
                                    : "The daemon rejected the update.");
    cJSON_Delete(response);
    return 1;
  }

  if (strcmp(sub, "export") == 0)
    return config_export(sock, argc, argv);

  if (strcmp(sub, "import") == 0)
    return config_import(sock, argc, argv);

  config_usage();
  return 1;
}

/* Log discovery and tailing ---------------------------------------------- */

static int print_log_paths(void) {
  static const char *const roles[] = {"daemon", "gui", "native-host",
                                      "browser-popup", "cli"};
  for (size_t i = 0; i < sizeof(roles) / sizeof(roles[0]); i++) {
    char path[1024];
    log_default_path(roles[i], path, sizeof(path));
    if (!path[0])
      printf("%s\t(stderr)\t-\n", roles[i]);
    else
      printf("%s\t%s\t%s\n", roles[i], path,
             access(path, F_OK) == 0 ? "present" : "missing");
  }
  const char *override = getenv("CDM_LOG_FILE");
  if (override && override[0])
    printf("override\t%s\t%s\n", override,
           access(override, F_OK) == 0 ? "present" : "missing");
  return 0;
}

static bool parse_tail_count(const char *text, int *out) {
  if (!text || text[0] == '\0' || text[0] == '-')
    return false;
  errno = 0;
  char *end = NULL;
  long value = strtol(text, &end, 10);
  if (errno == ERANGE || end == text || *end != '\0' || value <= 0 ||
      value > 100000)
    return false;
  *out = (int)value;
  return true;
}

/** Find the byte offset where the last `count` lines begin. */
static long tail_start_offset(FILE *file, long size, int count) {
  if (size <= 0)
    return 0;

  int threshold = count;
  if (fseek(file, size - 1, SEEK_SET) == 0 && fgetc(file) == '\n')
    threshold++;

  long position = size;
  int newlines = 0;
  char buffer[4096];
  while (position > 0) {
    long chunk = position < (long)sizeof(buffer) ? position
                                                 : (long)sizeof(buffer);
    position -= chunk;
    if (fseek(file, position, SEEK_SET) != 0)
      return 0;
    size_t got = fread(buffer, 1, (size_t)chunk, file);
    for (size_t i = got; i > 0; i--) {
      if (buffer[i - 1] == '\n') {
        newlines++;
        if (newlines == threshold)
          return position + (long)i;
      }
    }
  }
  return 0;
}

static bool copy_from(FILE *file, long start) {
  if (fseek(file, start, SEEK_SET) != 0)
    return false;
  char buffer[8192];
  size_t got;
  while ((got = fread(buffer, 1, sizeof(buffer), file)) > 0) {
    if (fwrite(buffer, 1, got, stdout) != got)
      return false;
  }
  fflush(stdout);
  return true;
}

static int tail_file(const char *path, int count, bool follow) {
  FILE *file = fopen(path, "rb");
  if (!file) {
    fprintf(stderr, "cdm log: no log file at %s\n", path);
    return 1;
  }

  if (fseek(file, 0, SEEK_END) != 0) {
    fclose(file);
    fprintf(stderr, "cdm log: could not read %s\n", path);
    return 1;
  }
  long size = ftell(file);
  if (size < 0)
    size = 0;
  long start = tail_start_offset(file, size, count);
  if (!copy_from(file, start)) {
    fclose(file);
    fprintf(stderr, "cdm log: could not read %s\n", path);
    return 1;
  }
  if (!follow) {
    fclose(file);
    return 0;
  }

  struct stat info;
  if (fstat(fileno(file), &info) != 0) {
    fclose(file);
    fprintf(stderr, "cdm log: could not stat %s\n", path);
    return 1;
  }
  long position = ftell(file);
  if (position < 0)
    position = size;

  for (;;) {
    if (!file) {
      file = fopen(path, "rb");
      if (!file) {
        dm_thread_sleep_ms(250);
        continue;
      }
      position = 0;
      if (fstat(fileno(file), &info) != 0) {
        fclose(file);
        file = NULL;
        continue;
      }
      continue;
    }

    dm_thread_sleep_ms(250);
    struct stat current;
    if (stat(path, &current) != 0) {
      fclose(file);
      file = NULL;
      continue;
    }
    if (current.st_ino != info.st_ino || current.st_size < position) {
      fclose(file);
      file = NULL;
      continue;
    }
    if (current.st_size > position) {
      if (!copy_from(file, position))
        break;
      position = ftell(file);
      if (position < 0)
        position = current.st_size;
      info = current;
    }
  }

  if (file)
    fclose(file);
  return 0;
}

static const char *platform_name(void) {
#if defined(__linux__)
  return "linux";
#elif defined(__APPLE__)
  return "macos";
#elif defined(_WIN32)
  return "windows";
#elif defined(__FreeBSD__)
  return "freebsd";
#else
  return "unknown";
#endif
}

static const char *arch_name(void) {
#if defined(__x86_64__) || defined(_M_X64)
  return "x86_64";
#elif defined(__aarch64__) || defined(_M_ARM64)
  return "aarch64";
#elif defined(__i386__) || defined(_M_IX86)
  return "x86";
#else
  return "unknown";
#endif
}

static void doctor_path(const char *label, const char *path) {
  printf("  %-12s %s (%s)\n", label, path,
         access(path, F_OK) == 0 ? "present" : "missing");
}

static int run_doctor(void) {
  printf("version: %s\n", CDM_VERSION);
  printf("platform: %s %s\n", platform_name(), arch_name());
  printf("protocol: %d\n", IPC_PROTOCOL_VERSION);

  char config_path[1024];
  char data_dir[1024];
  char state_dir[1024];
  char socket_path[1024];
  config_get_file_path(config_path, sizeof(config_path));
  cdm_path_dir(CDM_PATH_DATA, data_dir, sizeof(data_dir));
  cdm_path_dir(CDM_PATH_STATE, state_dir, sizeof(state_dir));
  ipc_socket_path(socket_path, sizeof(socket_path));

  puts("paths:");
  doctor_path("config", config_path);
  doctor_path("data", data_dir);
  doctor_path("state", state_dir);
  doctor_path("socket", socket_path);

  pid_t pid = 0;
  int daemon = ipc_server_get_pid(&pid);
  if (daemon == 1)
    printf("daemon: running (pid %ld)\n", (long)pid);
  else if (daemon == 0)
    puts("daemon: not running");
  else
    printf("daemon: probe failed (%s)\n", strerror(errno));

  if (access(config_path, F_OK) != 0) {
    puts("config: missing (defaults apply)");
  } else {
    char error[256] = {0};
    if (config_check_file(config_path, error, sizeof(error)))
      printf("config: ok (schema version %d)\n", config_schema_version());
    else
      printf("config: invalid: %s\n", error);
  }

  bool sink_available = cdm_log_sink_available();
  const char *native = getenv("CDM_LOG_NATIVE");
  bool sink_enabled = native && strcmp(native, "1") == 0;
  printf("native log sink: %s, %s\n",
         sink_available ? "available" : "unavailable",
         sink_enabled ? "enabled" : "disabled (CDM_LOG_NATIVE=1)");

  puts("logs:");
  print_log_paths();

  char daemon_log[1024];
  log_default_path("daemon", daemon_log, sizeof(daemon_log));
  puts("recent daemon log (last 100 lines):");
  if (daemon_log[0] && access(daemon_log, F_OK) == 0)
    (void)tail_file(daemon_log, 100, false);
  else
    puts("(missing)");
  return 0;
}

static int run_log(int argc, char **argv) {
  const char *sub = argc >= 3 ? argv[2] : "";
  if (strcmp(sub, "path") == 0 && argc == 3)
    return print_log_paths();

  if (strcmp(sub, "tail") == 0) {
    int count = 50;
    bool follow = false;
    for (int i = 3; i < argc; i++) {
      if (strcmp(argv[i], "-f") == 0) {
        follow = true;
      } else if (strcmp(argv[i], "-n") == 0 && i + 1 < argc) {
        if (!parse_tail_count(argv[++i], &count)) {
          fprintf(stderr, "cdm log: -n needs a positive line count\n");
          return 1;
        }
      } else {
        fprintf(stderr, "Usage: cdm log <path|tail> [-n N] [-f]\n");
        return 1;
      }
    }
    const char *path = getenv("CDM_LOG_FILE");
    char default_path[1024];
    if (!path || !path[0]) {
      log_default_path("daemon", default_path, sizeof(default_path));
      path = default_path;
    }
    if (!path[0]) {
      fprintf(stderr, "cdm log: no daemon log path\n");
      return 1;
    }
    return tail_file(path, count, follow);
  }

  fprintf(stderr, "Usage: cdm log <path|tail> [-n N] [-f]\n");
  return 1;
}

/* Public API */

int run_cli(int argc, char **argv) {
  if (argc >= 2)
    log_context_set("cmd", argv[1]);

  /* `config path` is local state and works without a running daemon. */
  if (argc >= 3 && strcmp(argv[1], "config") == 0 &&
      strcmp(argv[2], "path") == 0) {
    char path[1024];
    config_get_file_path(path, sizeof(path));
    puts(path);
    return 0;
  }

  /* Log discovery and tailing are local; no daemon is required. */
  if (argc >= 2 && strcmp(argv[1], "log") == 0)
    return run_log(argc, argv);

  /* Doctor gathers local state and a daemon probe; it works while offline. */
  if (argc >= 2 && strcmp(argv[1], "doctor") == 0) {
    if (argc != 2) {
      fprintf(stderr, "Usage: cdm doctor\n");
      return 1;
    }
    return run_doctor();
  }

  /* ---------- usage ---------- */
  if (argc < 2) {
    puts(tr("cli.usage.main"));
    puts(tr("cli.commands"));
    puts(tr("cli.help.add"));
    puts(tr("cli.help.header"));
    puts(tr("cli.help.batch"));
    puts(tr("cli.help.pause"));
    puts(tr("cli.help.resume"));
    puts(tr("cli.help.cancel"));
    puts(tr("cli.help.list"));
    puts(tr("cli.help.export"));
    puts(tr("cli.help.import"));
    puts(tr("cli.help.log"));
    puts("  config <get|set|check|path|export|import>  View or change daemon settings");
    puts("  doctor                              Print paths, daemon status, and recent logs");
    return 1;
  }

  if (argc >= 4 && strcmp(argv[1], "add") == 0 &&
      strcmp(argv[2], "--file") == 0) {
    FILE *probe = fopen(argv[3], "r");
    if (!probe) {
      fprintf(stderr, "%s %s\n", tr("cli.error.url_file"), strerror(errno));
      return 2;
    }
    fclose(probe);
  }

  /* ---------- connect to daemon ---------- */
  uint16_t daemon_version = 1;
  int sock = ipc_client_connect_compatible(-1, &daemon_version);
  if (sock < 0) {
    LOG_ERROR("Cannot connect to daemon");
    fprintf(stderr, "%s\n", tr("cli.error.daemon"));
    return 1;
  }

  const char *cmd = argv[1];
  int ret = 0;

  /* ---------- dispatch ---------- */
  if (strcmp(cmd, "list") == 0) {
    ret = run_list(sock, daemon_version, argc, argv);

  } else if (strcmp(cmd, "config") == 0) {
    ret = run_config(sock, argc, argv);

  } else if (strcmp(cmd, "export") == 0) {
    ret = run_export(sock, daemon_version, argc, argv);

  } else if (strcmp(cmd, "import") == 0) {
    ret = run_import(sock, daemon_version, argc, argv);

  } else if (strcmp(cmd, "add") == 0 && argc >= 3 &&
             strcmp(argv[2], "--file") == 0) {
    if (argc < 4 || argc > 5) {
      fprintf(stderr, "%s\n", tr("cli.usage.batch"));
      ret = 1;
    } else
      ret = run_batch_add(sock, daemon_version, argv[3],
                          argc == 5 ? argv[4] : NULL);

  } else if (strcmp(cmd, "add") == 0 && argc >= 3) {
    const char *url = argv[2];
    int first_opt_index = 3;
    const char *dest_dir = NULL;

    if (argc >= 4 && strncmp(argv[3], "--", 2) != 0) {
      dest_dir = argv[3];
      first_opt_index = 4;
    }
    IpcDownloadOptions opts;
    char headers_buf[4096] = {0};
    bool valid_opts = false;
    bool has_opts =
        parse_add_options(argc, argv, first_opt_index, headers_buf,
                          sizeof(headers_buf), &opts, &valid_opts);
    if (!valid_opts) {
      fprintf(stderr, "%s\n", tr("cli.error.add_options"));
      ipc_client_disconnect(sock);
      return 1;
    }

    ret = submit_add(sock, daemon_version, url, dest_dir,
                     has_opts ? &opts : NULL);

  } else if (strcmp(cmd, "pause") == 0 && argc >= 3) {
    uint32_t id = 0;
    if (!parse_id(argv[2], &id)) {
      fprintf(stderr, "%s %s\n", tr("cli.error.download_id"), argv[2]);
      ipc_client_disconnect(sock);
      return 1;
    }
    if (ipc_send_pause(sock, id) == 0)
      printf("%s %u\n", tr("cli.pause.done"), id);
    else {
      fprintf(stderr, "%s %u\n", tr("cli.pause.failed"), id);
      ret = 1;
    }

  } else if (strcmp(cmd, "resume") == 0 && argc >= 3) {
    uint32_t id = 0;
    if (!parse_id(argv[2], &id)) {
      fprintf(stderr, "%s %s\n", tr("cli.error.download_id"), argv[2]);
      ipc_client_disconnect(sock);
      return 1;
    }
    if (ipc_send_resume(sock, id) == 0)
      printf("%s %u\n", tr("cli.resume.done"), id);
    else {
      fprintf(stderr, "%s %u\n", tr("cli.resume.failed"), id);
      ret = 1;
    }

  } else if (strcmp(cmd, "cancel") == 0 && argc >= 3) {
    uint32_t id = 0;
    if (!parse_id(argv[2], &id)) {
      fprintf(stderr, "%s %s\n", tr("cli.error.download_id"), argv[2]);
      ipc_client_disconnect(sock);
      return 1;
    }
    if (ipc_send_cancel(sock, id) == 0)
      printf("%s %u\n", tr("cli.cancel.done"), id);
    else {
      fprintf(stderr, "%s %u\n", tr("cli.cancel.failed"), id);
      ret = 1;
    }

  } else {
    LOG_WARN("Unknown command: %s", cmd);
    ret = 1;
  }

  ipc_client_disconnect(sock);
  log_context_clear();
  return ret;
}
