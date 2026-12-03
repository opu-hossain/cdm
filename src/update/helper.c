// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Opu Hossain

#include "helper.h"

#include "../platform/spawn.h"

#include <errno.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#ifdef _WIN32

#include <windows.h>

#define CDM_HELPER_WAIT_MILLISECONDS 120000

static bool parse_long(const char *text, long *out) {
  if (!text || !text[0])
    return false;
  char *end = NULL;
  errno = 0;
  long value = strtol(text, &end, 10);
  if (errno != 0 || !end || *end != '\0' || value < 0)
    return false;
  *out = value;
  return true;
}

static void wait_for_process(long pid) {
  if (pid <= 0)
    return;
  HANDLE process = OpenProcess(SYNCHRONIZE, FALSE, (DWORD)pid);
  if (!process) {
    /* The daemon may already have exited. */
    Sleep(250);
    return;
  }
  (void)WaitForSingleObject(process, CDM_HELPER_WAIT_MILLISECONDS);
  CloseHandle(process);
}

static int launch(const char *exe_path, const char *arguments) {
  STARTUPINFOA startup;
  PROCESS_INFORMATION process;
  memset(&startup, 0, sizeof(startup));
  memset(&process, 0, sizeof(process));
  startup.cb = sizeof(startup);

  char command_line[1400];
  if (snprintf(command_line, sizeof(command_line), "\"%s\"%s%s", exe_path,
               arguments && arguments[0] ? " " : "",
               arguments ? arguments : "") >= (int)sizeof(command_line))
    return -1;

  if (!CreateProcessA(exe_path, command_line, NULL, NULL, FALSE,
                      DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP, NULL, NULL,
                      &startup, &process))
    return -1;
  CloseHandle(process.hThread);
  CloseHandle(process.hProcess);
  return 0;
}

int cdm_update_helper_main(int argc, char **argv) {
  long wait_pid = 0;
  const char *exe_path = NULL;
  for (int i = 1; i < argc; i++) {
    if (strcmp(argv[i], "--wait-pid") == 0 && i + 1 < argc) {
      if (!parse_long(argv[++i], &wait_pid))
        return 2;
    } else if (strcmp(argv[i], "--exec") == 0 && i + 1 < argc) {
      exe_path = argv[++i];
    } else {
      fputs("Usage: cdm update-helper --wait-pid PID --exec PATH\n", stderr);
      return 2;
    }
  }
  if (!exe_path || !exe_path[0])
    return 2;

  wait_for_process(wait_pid);
  return launch(exe_path, "daemon") == 0 ? 0 : 1;
}

int cdm_update_spawn_restart(const char *exe_path, long wait_pid) {
  if (!exe_path || !exe_path[0])
    return -1;
  char self[1024];
  get_self_exe_path(self, sizeof(self));
  if (!self[0])
    return -1;

  char arguments[1200];
  if (snprintf(arguments, sizeof(arguments),
               "update-helper --wait-pid %ld --exec \"%s\"", wait_pid,
               exe_path) >= (int)sizeof(arguments))
    return -1;
  return launch(self, arguments);
}

#else

#include <fcntl.h>
#include <signal.h>
#include <sys/types.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>

#define CDM_HELPER_WAIT_SECONDS 120

static bool parse_long(const char *text, long *out) {
  if (!text || !text[0])
    return false;
  char *end = NULL;
  errno = 0;
  long value = strtol(text, &end, 10);
  if (errno != 0 || !end || *end != '\0' || value < 0)
    return false;
  *out = value;
  return true;
}

static void wait_for_process(long pid) {
  if (pid <= 0)
    return;
  struct timespec pause = {.tv_sec = 0, .tv_nsec = 100 * 1000 * 1000};
  for (int i = 0; i < CDM_HELPER_WAIT_SECONDS * 10; i++) {
    if (kill((pid_t)pid, 0) != 0 && errno == ESRCH)
      return;
    nanosleep(&pause, NULL);
  }
}

static void detach_stdio(void) {
  int null = open("/dev/null", O_RDWR | O_CLOEXEC);
  if (null < 0)
    return;
  (void)dup2(null, STDIN_FILENO);
  (void)dup2(null, STDOUT_FILENO);
  (void)dup2(null, STDERR_FILENO);
  if (null > STDERR_FILENO)
    (void)close(null);
}

int cdm_update_helper_main(int argc, char **argv) {
  long wait_pid = 0;
  const char *exe_path = NULL;
  for (int i = 1; i < argc; i++) {
    if (strcmp(argv[i], "--wait-pid") == 0 && i + 1 < argc) {
      if (!parse_long(argv[++i], &wait_pid))
        return 2;
    } else if (strcmp(argv[i], "--exec") == 0 && i + 1 < argc) {
      exe_path = argv[++i];
    } else {
      fprintf(stderr,
              "Usage: cdm update-helper --wait-pid PID --exec PATH\n");
      return 2;
    }
  }
  if (!exe_path || !exe_path[0])
    return 2;

  wait_for_process(wait_pid);
  char *const restart_argv[] = {(char *)exe_path, (char *)"daemon", NULL};
  execv(exe_path, restart_argv);
  return 1;
}

int cdm_update_spawn_restart(const char *exe_path, long wait_pid) {
  if (!exe_path || !exe_path[0])
    return -1;
  char self[1024];
  get_self_exe_path(self, sizeof(self));
  if (!self[0])
    return -1;

  char pid_text[32];
  snprintf(pid_text, sizeof(pid_text), "%ld", wait_pid);

  pid_t child = fork();
  if (child < 0)
    return -1;
  if (child == 0) {
    (void)setsid();
    detach_stdio();
    char *const arguments[] = {
        self,           (char *)"update-helper", (char *)"--wait-pid",
        pid_text,       (char *)"--exec",        (char *)exe_path,
        NULL};
    execv(self, arguments);
    _exit(1);
  }
  /* The helper is intentionally not waited for; it is reaped by init after
   * this process exits. */
  return 0;
}

#endif /* _WIN32 */
