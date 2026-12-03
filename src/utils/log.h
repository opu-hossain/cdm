// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Opu Hossain

#ifndef UTILS_LOG_H
#define UTILS_LOG_H

#include <stdbool.h>
#include <stddef.h>

#ifdef __cplusplus
extern "C" {
#endif

/*
 * A file may override the category derived from its path by defining
 * LOG_CATEGORY before including this header:
 *
 *   #define LOG_CATEGORY "ipc"
 *   #include "../utils/log.h"
 *
 * Defining it after the include has no effect: CDM_LOG_CATEGORY_OVERRIDE is
 * expanded into the LOG_* macros below at that point.
 */

typedef enum {
  LOG_ERROR = 0,
  LOG_WARN,
  LOG_INFO,
  LOG_DEBUG,
  LOG_LEVEL_COUNT
} LogLevel;

/* A filter value, not a fifth severity. LOG_LEVEL_INVALID is never emitted. */
#define LOG_LEVEL_OFF LOG_LEVEL_COUNT
#define LOG_LEVEL_INVALID (-1)

typedef struct {
  const char *level;      /* "error|warn|info|debug|off"; NULL = role default */
  const char *categories; /* "engine=debug,ipc=warn"; NULL = none */
  const char *file;       /* NULL = role default; "" = disable file sink */
  const char *format;     /* "text|json"; NULL = "text" */
  unsigned long long max_bytes;
  unsigned max_files;
  bool stderr_copy; /* also write records to stderr */
} LogConfig;

typedef struct {
  const char *role;        /* "daemon", "gui", "host", "popup", "cli", ... */
  const LogConfig *config; /* NULL = role defaults + environment overrides */
} LogInitOptions;

/**
 * Initialise the logging subsystem.
 *
 * The console sink is active whenever no file sink is requested. On a file
 * open failure this returns false and keeps the console sink active; the
 * process is never left without somewhere to log.
 */
bool log_init(const LogInitOptions *options);

/**
 * Apply a new configuration to an initialised logger.
 *
 * Levels, limits, and the destination are updated in place. The file handle is
 * kept when the resolved path is unchanged. `format` is restart-only once a
 * record has been written. Returns false when the requested sink could not be
 * activated; the previous sink remains active.
 */
bool log_reconfigure(const LogConfig *config);

/** Flush and close the file sink. Safe to call more than once. */
void log_close(void);

/** Resolve the category for a source file, or the explicit override. */
const char *log_category(const char *file, const char *category_override);

/** Resolve whether a record at `level` would be emitted. */
bool log_enabled(LogLevel level, const char *file,
                 const char *category_override);

/** Write one record. Prefer the LOG_* macros, which filter before formatting. */
void log_write(LogLevel level, const char *file, const char *category_override,
               const char *function, int line, const char *fmt, ...)
#if defined(__GNUC__) || defined(__clang__)
    __attribute__((format(printf, 6, 7)))
#endif
    ;

/** Set a key=value field for the calling thread, e.g. download=42. */
void log_context_set(const char *key, const char *value);

/** Clear all context fields for the calling thread. */
void log_context_clear(void);

/** Write the default (state-directory) log path for a role. */
const char *log_default_path(const char *role, char *out, size_t out_size);

/** Parse a level name. Returns LOG_LEVEL_INVALID on failure. */
LogLevel log_level_from_string(const char *s);

/** Upper-case name for a level, LOG_LEVEL_OFF, or LOG_LEVEL_INVALID. */
const char *log_level_name(LogLevel level);

/** Whether a category filter string is syntactically valid. */
bool log_filter_valid(const char *categories);

/**
 * Render one record into `out` using the same text/JSON formatter as the live
 * log. The caller supplies every field, including the timestamp and ids, so C
 * and Rust can render one shared golden record and assert byte equality.
 * This is a conformance helper for tests, not a runtime logging entry point.
 * Returns false when the record did not fit in `out`.
 */
bool log_render_record(char *out, size_t out_size, const char *timestamp,
                       LogLevel level, const char *category,
                       unsigned long long pid, unsigned long long tid,
                       const char *context, const char *file, int line,
                       const char *message, bool json);

#ifndef LOG_CATEGORY
#define CDM_LOG_CATEGORY_OVERRIDE NULL
#else
#define CDM_LOG_CATEGORY_OVERRIDE LOG_CATEGORY
#endif

#define CDM_LOG_IMPL(level, ...)                                              \
  do {                                                                        \
    if (log_enabled((level), __FILE__, CDM_LOG_CATEGORY_OVERRIDE))            \
      log_write((level), __FILE__, CDM_LOG_CATEGORY_OVERRIDE, __func__,       \
                __LINE__, __VA_ARGS__);                                       \
  } while (0)

#define LOG_DEBUG(...) CDM_LOG_IMPL(LOG_DEBUG, __VA_ARGS__)
#define LOG_INFO(...) CDM_LOG_IMPL(LOG_INFO, __VA_ARGS__)
#define LOG_WARN(...) CDM_LOG_IMPL(LOG_WARN, __VA_ARGS__)
#define LOG_ERROR(...) CDM_LOG_IMPL(LOG_ERROR, __VA_ARGS__)

#ifdef __cplusplus
}
#endif

#endif /* UTILS_LOG_H */
