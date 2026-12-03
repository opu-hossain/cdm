// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Opu Hossain

#ifndef UPDATE_MANIFEST_H
#define UPDATE_MANIFEST_H

#include <stdbool.h>
#include <stddef.h>

#ifdef __cplusplus
extern "C" {
#endif

#define CDM_UPDATE_MANIFEST_MAX_BYTES (256 * 1024)
#define CDM_UPDATE_MANIFEST_MAX_ASSETS 64
#define CDM_UPDATE_URL_MAX 2048
#define CDM_UPDATE_VERSION_MAX 64
#define CDM_UPDATE_ETAG_MAX 256
#define CDM_UPDATE_SIGNATURE_MAX 512

typedef struct {
  char os[16];
  char arch[16];
  char format[16];
  char url[CDM_UPDATE_URL_MAX];
  unsigned long long size;
  char sha256[65];
  char signature[CDM_UPDATE_SIGNATURE_MAX + 1];
} CdmUpdateAsset;

typedef struct {
  int schema;
  char channel[8];
  char version[CDM_UPDATE_VERSION_MAX];
  char tag[CDM_UPDATE_VERSION_MAX + 2];
  char released_at[40];
  char min_supported[CDM_UPDATE_VERSION_MAX];
  int rollout;
  /* A release-feed kill switch withdraws the release from every client. */
  bool kill_switch;
  char notes_url[CDM_UPDATE_URL_MAX];
  CdmUpdateAsset assets[CDM_UPDATE_MANIFEST_MAX_ASSETS];
  size_t asset_count;
} CdmUpdateManifest;

/**
 * Parse and validate a manifest.
 *
 * `length` is the number of JSON bytes (not including a NUL). Responses over
 * `CDM_UPDATE_MANIFEST_MAX_BYTES` are rejected. Unknown future schemas,
 * unknown fields, missing required fields, invalid enums/URLs/hashes, and
 * oversized values are rejected with a message in `error`.
 *
 * Returns true on success. On failure `out` is left zeroed.
 */
bool cdm_update_manifest_parse(const char *json, size_t length,
                               CdmUpdateManifest *out, char *error,
                               size_t error_size);

/** Find the first asset for an OS/architecture pair, or NULL. */
const CdmUpdateAsset *cdm_update_manifest_find_asset(
    const CdmUpdateManifest *manifest, const char *os, const char *arch);

/**
 * Select the best asset for a host.
 *
 * `formats` is a NULL-terminated list of preferred asset formats in priority
 * order (for example `{"appimage", "tarball", NULL}`), or NULL to accept any
 * format. Exact OS/architecture matches win; when none exist, a `universal`
 * architecture asset for the same OS is used. Returns NULL when the manifest
 * has no usable asset.
 */
const CdmUpdateAsset *cdm_update_manifest_select_asset(
    const CdmUpdateManifest *manifest, const char *os, const char *arch,
    const char *const *formats);

#ifdef __cplusplus
}
#endif

#endif /* UPDATE_MANIFEST_H */
