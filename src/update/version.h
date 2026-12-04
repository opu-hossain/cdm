// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Opu Hossain

#ifndef UPDATE_VERSION_H
#define UPDATE_VERSION_H

#include <stdbool.h>
#include <stddef.h>

#ifdef __cplusplus
extern "C" {
#endif

/*
 * SemVer 2.0 parsing and ordering.
 *
 * This module is pure: no allocation, no I/O. Build metadata is accepted and
 * ignored for ordering, as the specification requires. Pre-release ordering
 * follows the specification: `rc.2 < rc.10 < 1.0.0`.
 */

#define CDM_SEMVER_PRERELEASE_MAX 64

typedef struct {
  unsigned long major;
  unsigned long minor;
  unsigned long patch;
  /* Empty for a stable release, otherwise the part after the first '-'. */
  char prerelease[CDM_SEMVER_PRERELEASE_MAX];
} CdmSemVer;

/** Parse a SemVer string. Build metadata is validated but not stored. */
bool cdm_semver_parse(const char *text, CdmSemVer *out);

/** Compare two parsed versions. Returns -1, 0, or 1. */
int cdm_semver_compare(const CdmSemVer *a, const CdmSemVer *b);

/**
 * Parse and compare two strings without allocating.
 *
 * Returns -1, 0, or 1 when both inputs are valid, and -2 when either input is
 * not valid SemVer.
 */
int cdm_semver_compare_strings(const char *a, const char *b);

/** True when `text` is valid SemVer. */
bool cdm_semver_valid(const char *text);

#ifdef __cplusplus
}
#endif

#endif /* UPDATE_VERSION_H */
