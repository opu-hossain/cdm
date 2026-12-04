// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Opu Hossain

#ifndef PLATFORM_LOG_SINK_H
#define PLATFORM_LOG_SINK_H

#include <stdbool.h>
#include <stddef.h>

#ifdef __cplusplus
extern "C" {
#endif

/*
 * Native diagnostic sink.
 *
 * The logger owns text/file formatting and calls this adapter with one
 * NUL-terminated record line. Adapters map onto syslog on POSIX, os_log on
 * macOS, and OutputDebugString on Windows. Event Log output on Windows is
 * opt-in with CDM_LOG_EVENTLOG=1.
 *
 * A native sink is optional and enabled by CDM_LOG_NATIVE=1; it never replaces
 * the file or console sink.
 */

typedef enum {
  CDM_LOG_SINK_ERROR = 0,
  CDM_LOG_SINK_WARN,
  CDM_LOG_SINK_INFO,
  CDM_LOG_SINK_DEBUG
} CdmLogSinkLevel;

/** Whether this platform has a native sink implementation. */
bool cdm_log_sink_available(void);

/** Open the sink. `ident` is copied; `cdm` is the usual identifier. */
bool cdm_log_sink_open(const char *ident);

/** Emit one record. `line` is NUL-terminated and may end with '\n'. */
void cdm_log_sink_write(CdmLogSinkLevel level, const char *line);

/** Close the sink. Safe to call more than once. */
void cdm_log_sink_close(void);

#ifdef __cplusplus
}
#endif

#endif /* PLATFORM_LOG_SINK_H */
