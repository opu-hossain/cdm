// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Opu Hossain

#include "platform/ipc_socket.h"
#include "platform/spawn.h"
#include "platform/daemon_autostart.h"
#include "platform/thread.h"
#include "cdm_version.h"
#include "gui/browser_popup.h"
#include "native_host/browser_install.h"
#include "update/helper.h"
#include "utils/config.h"
#include "utils/log.h"

#include <stdio.h>
#include <errno.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

/* Forward declarations for the three entry points */
int run_daemon(void);
int run_cli(int argc, char **argv);

static void print_version(void) {
  const char *commit = CDM_BUILD_COMMIT[0] ? CDM_BUILD_COMMIT : "unknown";
  const char *date = CDM_BUILD_DATE[0] ? CDM_BUILD_DATE : "unknown";
  printf("cdm %s (%s, %s, %s)\n", CDM_VERSION, commit, date, CDM_CHANNEL);
}

/**
 * Replace this process with the Rust/GPUI frontend.
 *
 * Candidates are tried in order: $CDM_GUI_BINARY, a sibling of the current
 * executable, then `cdm-gui` on $PATH. Each candidate must answer the same
 * IPC protocol version as this binary, so a stale client from another install
 * cannot run against the current daemon. An explicit $CDM_GUI_BINARY is
 * authoritative: when it is set, no other location is tried.
 *
 * Returns only when no usable cdm-gui could be executed.
 */
static void exec_rust_gui(void) {
  char *const gui_argv[] = {(char *)"cdm-gui", NULL};
  char candidate[1024] = {0};

  const char *override = getenv("CDM_GUI_BINARY");
  if (override && override[0] != '\0') {
    if (spawn_query_ipc_protocol(override, 1500) == IPC_PROTOCOL_VERSION)
      execv(override, gui_argv);
    return;
  }

  char exe_path[1024] = {0};
  get_self_exe_path(exe_path, sizeof(exe_path));
  if (exe_path[0] != '\0') {
    char *slash = strrchr(exe_path, '/');
    if (slash) {
      size_t dir_len = (size_t)(slash - exe_path) + 1;
      if (dir_len + strlen("cdm-gui") < sizeof(candidate)) {
        memcpy(candidate, exe_path, dir_len);
        strcpy(candidate + dir_len, "cdm-gui");
        if (spawn_query_ipc_protocol(candidate, 1500) == IPC_PROTOCOL_VERSION)
          execv(candidate, gui_argv);
      }
    }
  }

  if (spawn_find_in_path("cdm-gui", candidate, sizeof(candidate)) &&
      spawn_query_ipc_protocol(candidate, 1500) == IPC_PROTOCOL_VERSION)
    execv(candidate, gui_argv);
}

/** Report that a matching desktop client could not be found. */
static int gui_unavailable(void) {
  const char *override = getenv("CDM_GUI_BINARY");
  if (override && override[0] != '\0') {
    fprintf(stderr,
            "cdm: $CDM_GUI_BINARY=%s does not speak IPC protocol v%d.\n",
            override, IPC_PROTOCOL_VERSION);
    return 1;
  }
  fprintf(stderr,
          "cdm: cdm-gui was not found or does not speak IPC protocol v%d.\n"
          "     Looked next to cdm and on PATH. Build it with "
          "`cmake -DDOWNLOADMGR_BUILD_RUST_GUI=ON`,\n"
          "     install a matching cdm-gui next to cdm, or set "
          "CDM_GUI_BINARY.\n",
          IPC_PROTOCOL_VERSION);
  return 1;
}

/**
 * Make sure the daemon is running.
 *
 * If it isn't, locate the current executable and spawn it as a detached
 * daemon.  Returns 0 if the daemon is (or becomes) ready, -1 on failure.
 */
static int ensure_daemon_running(void) {
  if (ipc_server_is_running())
    return 0;

  char exe_path[1024] = {0};
  get_self_exe_path(exe_path, sizeof(exe_path));
  if (exe_path[0] == '\0') {
    LOG_ERROR("Could not resolve executable path; cannot auto-start daemon");
    return -1;
  }

  LOG_INFO("Daemon not running, starting it...");
  if (spawn_daemon_detached(exe_path) != 0) {
    LOG_ERROR("Failed to start daemon");
    return -1;
  }

  /* Wait up to 5 seconds for the daemon socket to appear. */
  for (int i = 0; i < 50; i++) {
    if (ipc_server_is_running()) {
      LOG_INFO("Daemon is ready");
      return 0;
    }
    dm_thread_sleep_ms(100);
  }

  LOG_ERROR("Daemon did not become ready in time");
  return -1;
}

int main(int argc, char **argv) {
  /* Internal restart helper: wait for the old daemon, then exec the new one. */
  if (argc >= 2 && strcmp(argv[1], "update-helper") == 0)
    return cdm_update_helper_main(argc - 1, argv + 1);

  /* Version reporting is local and never needs config or a running daemon. */
  if (argc == 2 && (strcmp(argv[1], "--version") == 0 ||
                    strcmp(argv[1], "-V") == 0 ||
                    strcmp(argv[1], "version") == 0)) {
    print_version();
    return 0;
  }
  if (argc == 3 && strcmp(argv[1], "cli") == 0 &&
      (strcmp(argv[2], "--version") == 0 || strcmp(argv[2], "version") == 0)) {
    print_version();
    return 0;
  }

  /* CLI diagnostics go to stderr; the daemon replaces this with a file. */
  LogConfig log_config = {.file = "", .stderr_copy = true};
  LogInitOptions log_options = {.role = "cli", .config = &log_config};
  (void)log_init(&log_options);

  /* Lifecycle commands do not need configuration; run_daemon loads it. */
  if (argc >= 2 &&
      (strcmp(argv[1], "daemon") == 0 || strcmp(argv[1], "--daemon") == 0)) {
    if (argc == 2)
      return run_daemon();
    if (argc == 3 && (strcmp(argv[2], "enable") == 0 ||
                      strcmp(argv[2], "disable") == 0 ||
                      strcmp(argv[2], "status") == 0))
      return daemon_autostart_command(argv[2]);
    fprintf(stderr, "Usage: cdm daemon [enable|disable|status]\n");
    return 2;
  }

  if (argc >= 2 && strcmp(argv[1], "log") == 0)
    return run_cli(argc, argv);

  if (argc >= 2 && strcmp(argv[1], "doctor") == 0)
    return run_cli(argc, argv);

  config_init(NULL);

  /* No arguments → ensure daemon is running, then launch GUI. */
  if (argc < 2) {
    if (ensure_daemon_running() != 0)
      return 1;
    exec_rust_gui();
    return gui_unavailable();
  }

  const char *mode = argv[1];

  if (strcmp(mode, "update") == 0)
    return run_cli(argc, argv);

  if (strcmp(mode, "gui") == 0 || strcmp(mode, "ui") == 0) {
    if (ensure_daemon_running() != 0)
      return 1;
    exec_rust_gui();
    return gui_unavailable();
  }

  if (strcmp(mode, "cli") == 0) {
    if (argc >= 3 && (strcmp(argv[2], "log") == 0 ||
                      strcmp(argv[2], "doctor") == 0))
      return run_cli(argc - 1, argv + 1);
    if (ensure_daemon_running() != 0)
      return 1;
    return run_cli(argc - 1, argv + 1);
  }

  if (strcmp(mode, "config") == 0) {
    /* `config path` is local; everything else needs the daemon. */
    if (argc >= 3 && strcmp(argv[2], "path") == 0)
      return run_cli(argc, argv);
    if (ensure_daemon_running() != 0)
      return 1;
    return run_cli(argc, argv);
  }

  if (strcmp(mode, "browser-popup") == 0 && argc == 4 &&
      strcmp(argv[2], "--offer") == 0) {
    errno = 0;
    char *end = NULL;
    unsigned long id = strtoul(argv[3], &end, 10);
    if (errno || !end || *end || id == 0 || id > UINT32_MAX)
      return 1;
    return run_browser_popup((uint32_t)id);
  }

  if (strcmp(mode, "browser") == 0)
    return browser_install_main(argc - 1, argv + 1);

  /* User-friendly usage (not a log message). */
  fprintf(stderr, "Usage: %s [daemon [enable|disable|status]|gui|cli|config|log|doctor|update|version]\n", argv[0]);
  fprintf(stderr, "  daemon  — Run in background or manage login autostart\n");
  fprintf(stderr, "  gui     — Open the Rust graphical client (default)\n");
  fprintf(stderr, "  cli     — Command-line interface\n");
  fprintf(stderr, "  config  — View or change daemon settings\n");
  fprintf(stderr, "  log     — Show log paths or tail the daemon log\n");
  fprintf(stderr, "  doctor  — Print diagnostics for support\n");
  fprintf(stderr, "  update  — Check status or a newer release\n");
  fprintf(stderr, "  version — Print the product version (also --version)\n");
  return 1;
}
