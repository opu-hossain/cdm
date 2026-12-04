// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Opu Hossain

#include "log_sink.h"

#include <string.h>

#ifdef _WIN32

#include <stdlib.h>
#include <windows.h>

static char g_ident[64] = "cdm";
static bool g_opened = false;
static HANDLE g_event_log = NULL;

bool cdm_log_sink_available(void) { return true; }

bool cdm_log_sink_open(const char *ident) {
  size_t length = ident ? strlen(ident) : 0;
  if (length >= sizeof(g_ident))
    length = sizeof(g_ident) - 1;
  if (length)
    memcpy(g_ident, ident, length);
  g_ident[length] = '\0';
  g_opened = true;

  const char *event_log = getenv("CDM_LOG_EVENTLOG");
  if (event_log && strcmp(event_log, "1") == 0)
    g_event_log = RegisterEventSourceA(NULL, g_ident);
  return true;
}

void cdm_log_sink_write(CdmLogSinkLevel level, const char *line) {
  if (!line)
    return;
  if (!g_opened)
    (void)cdm_log_sink_open("cdm");

  OutputDebugStringA(line);

  if (g_event_log) {
    WORD type = EVENTLOG_INFORMATION_TYPE;
    if (level == CDM_LOG_SINK_ERROR)
      type = EVENTLOG_ERROR_TYPE;
    else if (level == CDM_LOG_SINK_WARN)
      type = EVENTLOG_WARNING_TYPE;

    char message[2048];
    size_t length = strlen(line);
    if (length >= sizeof(message))
      length = sizeof(message) - 1;
    memcpy(message, line, length);
    message[length] = '\0';
    LPCSTR strings[1] = {message};
    (void)ReportEventA(g_event_log, type, 0, 0, NULL, 1, 0, strings, NULL);
  }
}

void cdm_log_sink_close(void) {
  if (g_event_log) {
    DeregisterEventSource(g_event_log);
    g_event_log = NULL;
  }
  g_opened = false;
}

#elif defined(__APPLE__)

#include <os/log.h>

static char g_ident[64] = "cdm";
static bool g_opened = false;

bool cdm_log_sink_available(void) { return true; }

bool cdm_log_sink_open(const char *ident) {
  size_t length = ident ? strlen(ident) : 0;
  if (length >= sizeof(g_ident))
    length = sizeof(g_ident) - 1;
  if (length)
    memcpy(g_ident, ident, length);
  g_ident[length] = '\0';
  g_opened = true;
  return true;
}

void cdm_log_sink_write(CdmLogSinkLevel level, const char *line) {
  if (!line)
    return;
  if (!g_opened)
    (void)cdm_log_sink_open("cdm");

  os_log_type_t type = OS_LOG_TYPE_INFO;
  if (level == CDM_LOG_SINK_ERROR)
    type = OS_LOG_TYPE_ERROR;
  else if (level == CDM_LOG_SINK_WARN)
    type = OS_LOG_TYPE_DEFAULT;
  else if (level == CDM_LOG_SINK_DEBUG)
    type = OS_LOG_TYPE_DEBUG;
  os_log_with_type(OS_LOG_DEFAULT, type, "%{public}s", line);
}

void cdm_log_sink_close(void) { g_opened = false; }

#elif defined(__unix__) || defined(__linux__) || defined(__FreeBSD__) ||        \
    defined(__NetBSD__) || defined(__OpenBSD__) || defined(__DragonFly__)

#include <syslog.h>

static char g_ident[64] = "cdm";
static bool g_opened = false;

bool cdm_log_sink_available(void) { return true; }

bool cdm_log_sink_open(const char *ident) {
  size_t length = ident ? strlen(ident) : 0;
  if (length >= sizeof(g_ident))
    length = sizeof(g_ident) - 1;
  if (length)
    memcpy(g_ident, ident, length);
  g_ident[length] = '\0';
  openlog(g_ident, LOG_PID | LOG_NDELAY, LOG_DAEMON);
  g_opened = true;
  return true;
}

void cdm_log_sink_write(CdmLogSinkLevel level, const char *line) {
  if (!line)
    return;
  if (!g_opened)
    (void)cdm_log_sink_open("cdm");

  int priority = LOG_INFO;
  if (level == CDM_LOG_SINK_ERROR)
    priority = LOG_ERR;
  else if (level == CDM_LOG_SINK_WARN)
    priority = LOG_WARNING;
  else if (level == CDM_LOG_SINK_DEBUG)
    priority = LOG_DEBUG;

  size_t length = strcspn(line, "\r\n");
  syslog(priority, "%.*s", (int)length, line);
}

void cdm_log_sink_close(void) {
  if (g_opened)
    closelog();
  g_opened = false;
}

#else

bool cdm_log_sink_available(void) { return false; }
bool cdm_log_sink_open(const char *ident) {
  (void)ident;
  return false;
}
void cdm_log_sink_write(CdmLogSinkLevel level, const char *line) {
  (void)level;
  (void)line;
}
void cdm_log_sink_close(void) {}

#endif
