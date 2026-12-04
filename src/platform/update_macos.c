// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Opu Hossain

/*
 * macOS app-bundle replacement.
 *
 * macOS normally ships cdm as a signed, notarized `.app` bundle instead of a
 * versioned directory tree. Replacing a running bundle is safe on APFS/HFS+
 * (the running executable stays mapped), but the swap must keep the previous
 * bundle so a failed launch can be rolled back. Both paths must be on the same
 * filesystem for rename() to be atomic.
 */

#ifdef __APPLE__

#include "update.h"

#include <fcntl.h>
#include <stdio.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>

static void set_error(char *error, size_t error_size, const char *message) {
  if (error && error_size)
    snprintf(error, error_size, "%s", message);
}

static bool directory_exists(const char *path) {
  struct stat info;
  return lstat(path, &info) == 0 && S_ISDIR(info.st_mode);
}

static bool path_exists(const char *path) {
  struct stat info;
  return lstat(path, &info) == 0;
}

static void fsync_parent(const char *path) {
  char directory[1200];
  snprintf(directory, sizeof(directory), "%s", path);
  char *slash = strrchr(directory, '/');
  if (!slash)
    return;
  if (slash == directory)
    slash[1] = '\0';
  else
    *slash = '\0';
  int fd = open(directory, O_RDONLY | O_DIRECTORY | O_CLOEXEC);
  if (fd < 0)
    return;
  (void)fsync(fd);
  close(fd);
}

bool cdm_platform_update_bundle_replace(const char *bundle,
                                        const char *staged_bundle,
                                        const char *backup, char *error,
                                        size_t error_size) {
  if (error && error_size)
    error[0] = '\0';
  if (!bundle || !bundle[0] || !staged_bundle || !staged_bundle[0] ||
      !backup || !backup[0]) {
    set_error(error, error_size, "invalid bundle update paths");
    return false;
  }
  if (!directory_exists(staged_bundle)) {
    set_error(error, error_size, "the staged app bundle is missing");
    return false;
  }
  if (path_exists(backup)) {
    set_error(error, error_size, "the bundle backup path already exists");
    return false;
  }

  bool had_bundle = directory_exists(bundle);
  if (path_exists(bundle) && !had_bundle) {
    set_error(error, error_size, "the install path is not an app bundle");
    return false;
  }
  if (had_bundle && rename(bundle, backup) != 0) {
    set_error(error, error_size, "could not preserve the current app bundle");
    return false;
  }

  if (rename(staged_bundle, bundle) != 0) {
    if (had_bundle)
      (void)rename(backup, bundle);
    set_error(error, error_size, "could not install the new app bundle");
    return false;
  }

  fsync_parent(bundle);
  return true;
}

bool cdm_platform_update_bundle_restore(const char *bundle, const char *backup,
                                        char *error, size_t error_size) {
  if (error && error_size)
    error[0] = '\0';
  if (!bundle || !bundle[0] || !backup || !backup[0]) {
    set_error(error, error_size, "invalid bundle rollback paths");
    return false;
  }
  if (!directory_exists(backup)) {
    set_error(error, error_size, "no previous app bundle is available");
    return false;
  }

  char replaced[1400];
  if (snprintf(replaced, sizeof(replaced), "%s.replaced", bundle) >=
      (int)sizeof(replaced)) {
    set_error(error, error_size, "bundle path is too long");
    return false;
  }
  if (path_exists(replaced)) {
    set_error(error, error_size,
              "the previous rollback bundle is still present; remove it first");
    return false;
  }

  bool had_bundle = directory_exists(bundle);
  if (had_bundle && rename(bundle, replaced) != 0) {
    set_error(error, error_size, "could not set the current app bundle aside");
    return false;
  }
  if (rename(backup, bundle) != 0) {
    if (had_bundle)
      (void)rename(replaced, bundle);
    set_error(error, error_size, "could not restore the previous app bundle");
    return false;
  }

  fsync_parent(bundle);
  return true;
}

#endif /* __APPLE__ */
