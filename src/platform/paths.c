// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Opu Hossain

#include "paths.h"

#include "spawn.h"

#include <errno.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>

/* Linux follows the XDG base directory specification. macOS and Windows use
 * their native user directories; only Linux is exercised by the test suite. */

static const char *home_dir(void) {
#ifdef _WIN32
  const char *home = getenv("USERPROFILE");
  return home && home[0] ? home : ".";
#else
  const char *home = getenv("HOME");
  return home && home[0] ? home : ".";
#endif
}

/** Return an absolute environment override, or NULL. */
static const char *env_dir(const char *name) {
  const char *value = getenv(name);
  if (!value)
    return NULL;
#ifdef _WIN32
  bool absolute = value[0] == '/' || value[0] == '\\' ||
                  (((value[0] >= 'A' && value[0] <= 'Z') ||
                    (value[0] >= 'a' && value[0] <= 'z')) &&
                   value[1] == ':');
#else
  bool absolute = value[0] == '/';
#endif
  return absolute ? value : NULL;
}

/**
 * A `cdm.portable` marker next to the executable keeps config/data beside it.
 * Environment overrides still win so a portable install can be redirected.
 */
static bool portable_root(char *out, size_t out_size) {
  char executable[1024];
  get_self_exe_path(executable, sizeof(executable));
#ifdef _WIN32
  char *slash = strrchr(executable, '\\');
  if (!slash)
    slash = strrchr(executable, '/');
  if (!slash)
    return false;
  *slash = '\0';
  char marker[1200];
  snprintf(marker, sizeof(marker), "%s\\cdm.portable", executable);
  FILE *file = fopen(marker, "rb");
  if (!file)
    return false;
  fclose(file);
  snprintf(out, out_size, "%s\\cdm-portable", executable);
#else
  char *slash = strrchr(executable, '/');
  if (!slash)
    return false;
  *slash = '\0';
  char marker[1200];
  snprintf(marker, sizeof(marker), "%s/cdm.portable", executable);
  if (access(marker, F_OK) != 0)
    return false;
  snprintf(out, out_size, "%s/cdm-portable", executable);
#endif
  return true;
}

void cdm_path_dir(CdmPathKind kind, char *out, size_t out_size) {
  if (!out || out_size == 0)
    return;
  out[0] = '\0';

  const char *override = env_dir(kind == CDM_PATH_CONFIG   ? "CDM_CONFIG_HOME"
                                 : kind == CDM_PATH_DATA   ? "CDM_DATA_HOME"
                                 : kind == CDM_PATH_CACHE  ? "CDM_CACHE_HOME"
                                                          : "CDM_STATE_HOME");
  if (override) {
    snprintf(out, out_size, "%s", override);
    return;
  }

  static const char *const names[] = {"config", "data", "cache", "state"};
  char root[1024];
#ifdef _WIN32
  if (portable_root(root, sizeof(root))) {
    snprintf(out, out_size, "%s\\%s", root, names[kind]);
    return;
  }
  const char *base = NULL;
  if (kind == CDM_PATH_DATA || kind == CDM_PATH_CACHE)
    base = getenv("LOCALAPPDATA");
  if (!base || !base[0])
    base = getenv("APPDATA");
  snprintf(out, out_size, "%s\\cdm", base && base[0] ? base : home_dir());
  return;
#else
  if (portable_root(root, sizeof(root))) {
    snprintf(out, out_size, "%s/%s", root, names[kind]);
    return;
  }
#ifdef __APPLE__
  if (kind == CDM_PATH_CACHE)
    snprintf(out, out_size, "%s/Library/Caches/cdm", home_dir());
  else if (kind == CDM_PATH_STATE)
    snprintf(out, out_size, "%s/Library/Logs/cdm", home_dir());
  else
    snprintf(out, out_size, "%s/Library/Application Support/cdm", home_dir());
  return;
#else
  const char *xdg = env_dir(kind == CDM_PATH_CONFIG   ? "XDG_CONFIG_HOME"
                            : kind == CDM_PATH_DATA   ? "XDG_DATA_HOME"
                            : kind == CDM_PATH_CACHE  ? "XDG_CACHE_HOME"
                                                      : "XDG_STATE_HOME");
  if (xdg) {
    snprintf(out, out_size, "%s/cdm", xdg);
    return;
  }

  static const char *const fallbacks[] = {
      ".config", ".local/share", ".cache", ".local/state"};
  snprintf(out, out_size, "%s/%s/cdm", home_dir(), fallbacks[kind]);
#endif
#endif
}

void cdm_path_config_file(char *out, size_t out_size) {
  char directory[1024];
  cdm_path_dir(CDM_PATH_CONFIG, directory, sizeof(directory));
  snprintf(out, out_size, "%s/config.toml", directory);
}

void cdm_path_legacy_config_file(char *out, size_t out_size) {
#ifndef _WIN32
  snprintf(out, out_size, "%s/.local/share/cdm/config.toml", home_dir());
#else
  snprintf(out, out_size, "%s\\AppData\\Roaming\\cdm\\config.toml",
           home_dir());
#endif
}

void cdm_path_data_file(const char *name, char *out, size_t out_size) {
  char directory[1024];
  cdm_path_dir(CDM_PATH_DATA, directory, sizeof(directory));
  snprintf(out, out_size, "%s/%s", directory, name ? name : "");
}

void cdm_path_state_file(const char *name, char *out, size_t out_size) {
  char directory[1024];
  cdm_path_dir(CDM_PATH_STATE, directory, sizeof(directory));
  snprintf(out, out_size, "%s/%s", directory, name ? name : "");
}

void cdm_path_runtime_dir(char *out, size_t out_size) {
  const char *runtime = env_dir("CDM_RUNTIME_DIR");
  if (!runtime)
    runtime = env_dir("XDG_RUNTIME_DIR");
  if (runtime) {
    snprintf(out, out_size, "%s", runtime);
    return;
  }
  cdm_path_dir(CDM_PATH_DATA, out, out_size);
}

/** Create `path` and missing parents with mode 0700. */
static int ensure_owner_only(const char *path) {
  if (!path || path[0] == '\0')
    return -1;
  char buffer[1024];
  snprintf(buffer, sizeof(buffer), "%s", path);
  size_t length = strlen(buffer);
  for (size_t i = 1; i < length; i++) {
    if (buffer[i] != '/')
      continue;
    buffer[i] = '\0';
    if (mkdir(buffer, 0700) != 0 && errno != EEXIST)
      return -1;
    buffer[i] = '/';
  }
  if (mkdir(buffer, 0700) != 0 && errno != EEXIST)
    return -1;
  return 0;
}

int cdm_path_ensure(CdmPathKind kind) {
  char directory[1024];
  cdm_path_dir(kind, directory, sizeof(directory));
  return ensure_owner_only(directory);
}

int cdm_path_create(const char *directory) {
  return ensure_owner_only(directory);
}
