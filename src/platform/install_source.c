// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Opu Hossain

#include "install_source.h"

#include "spawn.h"

#include <ctype.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#ifdef _WIN32
#include <io.h>
#define cdm_access _access
#else
#include <unistd.h>
#define cdm_access access
#endif

#ifndef F_OK
#define F_OK 0
#endif

#define CDM_INSTALL_MARKER_DEFAULT "/usr/share/cdm/install-source"
#define CDM_INSTALL_MARKER_MAX 64

static CdmInstallSource parse_marker(const char *value) {
  char buffer[CDM_INSTALL_MARKER_MAX];
  size_t length = 0;
  if (!value)
    return CDM_INSTALL_SOURCE_UNKNOWN;
  while (value[length] && length + 1 < sizeof(buffer)) {
    buffer[length] = value[length];
    length++;
  }
  while (length > 0 && isspace((unsigned char)buffer[length - 1]))
    length--;
  buffer[length] = '\0';

  if (strcmp(buffer, "deb") == 0)
    return CDM_INSTALL_SOURCE_DEB;
  if (strcmp(buffer, "rpm") == 0)
    return CDM_INSTALL_SOURCE_RPM;
  if (strcmp(buffer, "pacman") == 0)
    return CDM_INSTALL_SOURCE_PACMAN;
  if (strcmp(buffer, "flatpak") == 0)
    return CDM_INSTALL_SOURCE_FLATPAK;
  if (strcmp(buffer, "snap") == 0)
    return CDM_INSTALL_SOURCE_SNAP;
  if (strcmp(buffer, "appimage") == 0)
    return CDM_INSTALL_SOURCE_APPIMAGE;
  if (strcmp(buffer, "msi") == 0)
    return CDM_INSTALL_SOURCE_MSI;
  if (strcmp(buffer, "winget") == 0)
    return CDM_INSTALL_SOURCE_WINGET;
  if (strcmp(buffer, "pkg") == 0)
    return CDM_INSTALL_SOURCE_PKG;
  if (strcmp(buffer, "brew") == 0)
    return CDM_INSTALL_SOURCE_BREW;
  if (strcmp(buffer, "app-bundle") == 0 || strcmp(buffer, "appbundle") == 0)
    return CDM_INSTALL_SOURCE_APP_BUNDLE;
  if (strcmp(buffer, "portable") == 0)
    return CDM_INSTALL_SOURCE_PORTABLE;
  if (strcmp(buffer, "source") == 0)
    return CDM_INSTALL_SOURCE_SOURCE;
  return CDM_INSTALL_SOURCE_UNKNOWN;
}

static CdmInstallSource read_marker(const char *path) {
  if (!path || !path[0])
    return CDM_INSTALL_SOURCE_UNKNOWN;
  FILE *file = fopen(path, "rb");
  if (!file)
    return CDM_INSTALL_SOURCE_UNKNOWN;
  char buffer[CDM_INSTALL_MARKER_MAX];
  size_t got = fread(buffer, 1, sizeof(buffer) - 1, file);
  fclose(file);
  buffer[got] = '\0';
  return parse_marker(buffer);
}

/*
 * Marker locations installed by packaging:
 *   Linux   /usr/share/cdm/install-source
 *   macOS   /Library/Application Support/cdm/install-source
 *   Windows %ProgramData%\cdm\install-source (or %LOCALAPPDATA%)
 * A per-user macOS install can also drop the marker under
 * ~/Library/Application Support/cdm/.
 */
static CdmInstallSource read_default_marker(void) {
#ifdef _WIN32
  const char *program_data = getenv("ProgramData");
  if (program_data && program_data[0]) {
    char path[1200];
    if (snprintf(path, sizeof(path), "%s\\cdm\\install-source",
                 program_data) < (int)sizeof(path)) {
      CdmInstallSource source = read_marker(path);
      if (source != CDM_INSTALL_SOURCE_UNKNOWN)
        return source;
    }
  }
  const char *local = getenv("LOCALAPPDATA");
  if (local && local[0]) {
    char path[1200];
    if (snprintf(path, sizeof(path), "%s\\cdm\\install-source", local) <
        (int)sizeof(path))
      return read_marker(path);
  }
#elif defined(__APPLE__)
  CdmInstallSource source =
      read_marker("/Library/Application Support/cdm/install-source");
  if (source != CDM_INSTALL_SOURCE_UNKNOWN)
    return source;
  const char *home = getenv("HOME");
  if (home && home[0]) {
    char path[1200];
    if (snprintf(path, sizeof(path),
                 "%s/Library/Application Support/cdm/install-source",
                 home) < (int)sizeof(path))
      return read_marker(path);
  }
#else
  return read_marker(CDM_INSTALL_MARKER_DEFAULT);
#endif
  return CDM_INSTALL_SOURCE_UNKNOWN;
}

static char *last_separator(char *path) {
  char *slash = strrchr(path, '/');
  char *backslash = strrchr(path, '\\');
  return (backslash && (!slash || backslash > slash)) ? backslash : slash;
}

static char separator_for(const char *path) {
  const char *slash = strrchr(path, '/');
  const char *backslash = strrchr(path, '\\');
  if (backslash && (!slash || backslash > slash))
    return '\\';
  if (slash)
    return '/';
#ifdef _WIN32
  return '\\';
#else
  return '/';
#endif
}

static bool executable_directory(const char *exe_path, char *out,
                                 size_t out_size) {
  char executable[1024];
  if (exe_path && exe_path[0]) {
    snprintf(executable, sizeof(executable), "%s", exe_path);
  } else {
    get_self_exe_path(executable, sizeof(executable));
  }
  if (!executable[0])
    return false;
  char *slash = last_separator(executable);
  if (!slash)
    return false;
  *slash = '\0';
  snprintf(out, out_size, "%s", executable);
  return out[0] != '\0';
}

static CdmInstallSource read_share_marker(const char *directory) {
  char separator = separator_for(directory);
  char marker[1200];
  if (snprintf(marker, sizeof(marker), "%s%cshare%ccdm%cinstall-source",
               directory, separator, separator, separator) <
      (int)sizeof(marker)) {
    CdmInstallSource source = read_marker(marker);
    if (source != CDM_INSTALL_SOURCE_UNKNOWN)
      return source;
  }
  return CDM_INSTALL_SOURCE_UNKNOWN;
}

/**
 * Look for share/cdm/install-source in the directory of the running binary or
 * one of its parents. install.sh installs a versioned tree as
 * <root>/versions/<version>/bin/cdm with the marker at
 * <root>/versions/<version>/share/cdm/install-source. A macOS .app bundle
 * keeps it under Contents/Resources/share/cdm/.
 */
static CdmInstallSource read_bundle_marker(const char *exe_path) {
  char executable[1024];
  if (!executable_directory(exe_path, executable, sizeof(executable)))
    return CDM_INSTALL_SOURCE_UNKNOWN;

  for (int depth = 0; depth < 3; depth++) {
    CdmInstallSource source = read_share_marker(executable);
    if (source != CDM_INSTALL_SOURCE_UNKNOWN)
      return source;

    char separator = separator_for(executable);
    char resources[1200];
    if (snprintf(resources, sizeof(resources), "%s%cResources", executable,
                 separator) < (int)sizeof(resources)) {
      source = read_share_marker(resources);
      if (source != CDM_INSTALL_SOURCE_UNKNOWN)
        return source;
      char direct[1200];
      if (snprintf(direct, sizeof(direct), "%s%cinstall-source", resources,
                   separator) < (int)sizeof(direct)) {
        source = read_marker(direct);
        if (source != CDM_INSTALL_SOURCE_UNKNOWN)
          return source;
      }
    }

    char *parent = last_separator(executable);
    if (!parent)
      break;
    if (parent == executable) {
      executable[1] = '\0';
      break;
    }
    *parent = '\0';
  }
  return CDM_INSTALL_SOURCE_UNKNOWN;
}

static bool portable_marker_exists(const char *exe_path) {
  char executable[1024];
  if (!executable_directory(exe_path, executable, sizeof(executable)))
    return false;
  char separator = separator_for(executable);
  char marker[1200];
  if (snprintf(marker, sizeof(marker), "%s%ccdm.portable", executable,
               separator) >= (int)sizeof(marker))
    return false;
  return cdm_access(marker, F_OK) == 0;
}

#ifdef __APPLE__
static bool executable_is_app_bundle(const char *exe_path) {
  char executable[1024];
  if (exe_path && exe_path[0]) {
    snprintf(executable, sizeof(executable), "%s", exe_path);
  } else {
    get_self_exe_path(executable, sizeof(executable));
  }
  return strstr(executable, ".app/Contents/MacOS/") != NULL ||
         strstr(executable, ".app\\Contents\\MacOS\\") != NULL;
}
#endif

CdmInstallSource cdm_install_source_detect_from(const char *marker_path,
                                                const char *exe_path) {
  const char *marker = marker_path;
  if (!marker) {
    const char *override = getenv("CDM_INSTALL_SOURCE_FILE");
    if (override && override[0])
      marker = override;
  }
  CdmInstallSource source =
      marker ? read_marker(marker) : read_default_marker();
  if (source != CDM_INSTALL_SOURCE_UNKNOWN)
    return source;
  source = read_bundle_marker(exe_path);
  if (source != CDM_INSTALL_SOURCE_UNKNOWN)
    return source;

#ifndef _WIN32
  if (getenv("APPIMAGE") && getenv("APPIMAGE")[0])
    return CDM_INSTALL_SOURCE_APPIMAGE;
  if ((getenv("SNAP") && getenv("SNAP")[0]) ||
      (getenv("SNAP_NAME") && getenv("SNAP_NAME")[0]))
    return CDM_INSTALL_SOURCE_SNAP;
  if ((getenv("FLATPAK_ID") && getenv("FLATPAK_ID")[0]) ||
      cdm_access("/.flatpak-info", F_OK) == 0)
    return CDM_INSTALL_SOURCE_FLATPAK;
#endif

  if (portable_marker_exists(exe_path))
    return CDM_INSTALL_SOURCE_PORTABLE;

#ifdef __APPLE__
  if (executable_is_app_bundle(exe_path))
    return CDM_INSTALL_SOURCE_APP_BUNDLE;
#endif

#ifdef _WIN32
  /* An installer-managed Windows build always drops a marker; without one we
   * cannot tell an MSI from an unpacked zip, so do not guess. */
  return CDM_INSTALL_SOURCE_UNKNOWN;
#else
  return CDM_INSTALL_SOURCE_SOURCE;
#endif
}

CdmInstallSource cdm_install_source_detect(void) {
  return cdm_install_source_detect_from(NULL, NULL);
}

const char *cdm_install_source_name(CdmInstallSource source) {
  switch (source) {
  case CDM_INSTALL_SOURCE_SOURCE:
    return "source";
  case CDM_INSTALL_SOURCE_PORTABLE:
    return "portable";
  case CDM_INSTALL_SOURCE_APPIMAGE:
    return "appimage";
  case CDM_INSTALL_SOURCE_FLATPAK:
    return "flatpak";
  case CDM_INSTALL_SOURCE_SNAP:
    return "snap";
  case CDM_INSTALL_SOURCE_DEB:
    return "deb";
  case CDM_INSTALL_SOURCE_RPM:
    return "rpm";
  case CDM_INSTALL_SOURCE_PACMAN:
    return "pacman";
  case CDM_INSTALL_SOURCE_MSI:
    return "msi";
  case CDM_INSTALL_SOURCE_WINGET:
    return "winget";
  case CDM_INSTALL_SOURCE_PKG:
    return "pkg";
  case CDM_INSTALL_SOURCE_BREW:
    return "brew";
  case CDM_INSTALL_SOURCE_APP_BUNDLE:
    return "app-bundle";
  case CDM_INSTALL_SOURCE_UNKNOWN:
  default:
    return "unknown";
  }
}

bool cdm_install_source_is_managed(CdmInstallSource source) {
  return source == CDM_INSTALL_SOURCE_DEB || source == CDM_INSTALL_SOURCE_RPM ||
         source == CDM_INSTALL_SOURCE_PACMAN ||
         source == CDM_INSTALL_SOURCE_FLATPAK ||
         source == CDM_INSTALL_SOURCE_SNAP || source == CDM_INSTALL_SOURCE_MSI ||
         source == CDM_INSTALL_SOURCE_WINGET ||
         source == CDM_INSTALL_SOURCE_PKG || source == CDM_INSTALL_SOURCE_BREW;
}

const char *cdm_install_source_update_command(CdmInstallSource source) {
  switch (source) {
  case CDM_INSTALL_SOURCE_DEB:
    return "sudo apt update && sudo apt upgrade cdm";
  case CDM_INSTALL_SOURCE_RPM:
    return "sudo dnf upgrade cdm";
  case CDM_INSTALL_SOURCE_PACMAN:
    return "sudo pacman -Syu cdm";
  case CDM_INSTALL_SOURCE_FLATPAK:
    return "flatpak update";
  case CDM_INSTALL_SOURCE_SNAP:
    return "sudo snap refresh cdm";
  case CDM_INSTALL_SOURCE_MSI:
  case CDM_INSTALL_SOURCE_WINGET:
    return "winget upgrade --id OpuHossain.cdm";
  case CDM_INSTALL_SOURCE_PKG:
    return "install the latest signed .pkg from the release page";
  case CDM_INSTALL_SOURCE_BREW:
    return "brew upgrade --cask cdm";
  case CDM_INSTALL_SOURCE_SOURCE:
    return "git pull && cmake --build build";
  case CDM_INSTALL_SOURCE_APPIMAGE:
  case CDM_INSTALL_SOURCE_PORTABLE:
  case CDM_INSTALL_SOURCE_APP_BUNDLE:
  case CDM_INSTALL_SOURCE_UNKNOWN:
  default:
    return "";
  }
}
