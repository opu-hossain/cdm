// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Opu Hossain

#include "version.h"

#include <ctype.h>
#include <errno.h>
#include <limits.h>
#include <stdlib.h>
#include <string.h>

#define CDM_SEMVER_STRING_MAX 128

static bool valid_identifier_char(char c) {
  return isalnum((unsigned char)c) || c == '-';
}

/** A build/prerelease identifier must be non-empty and use [0-9A-Za-z-]. */
static bool valid_identifiers(const char *text, bool numeric_leading_zero_check) {
  if (!text || !*text)
    return false;
  const char *start = text;
  for (const char *p = text;; p++) {
    if (*p == '.' || *p == '\0') {
      size_t length = (size_t)(p - start);
      if (length == 0)
        return false;
      if (numeric_leading_zero_check && length > 1 && start[0] == '0') {
        bool all_digits = true;
        for (const char *q = start; q < p; q++) {
          if (!isdigit((unsigned char)*q)) {
            all_digits = false;
            break;
          }
        }
        if (all_digits)
          return false;
      }
      if (*p == '\0')
        break;
      start = p + 1;
      continue;
    }
    if (!valid_identifier_char(*p))
      return false;
  }
  return true;
}

static bool parse_component(const char *text, size_t length,
                            unsigned long *out) {
  if (length == 0 || length > 20)
    return false;
  if (length > 1 && text[0] == '0')
    return false;
  unsigned long value = 0;
  for (size_t i = 0; i < length; i++) {
    if (!isdigit((unsigned char)text[i]))
      return false;
    unsigned long digit = (unsigned long)(text[i] - '0');
    if (value > (ULONG_MAX - digit) / 10)
      return false;
    value = value * 10 + digit;
  }
  *out = value;
  return true;
}

bool cdm_semver_parse(const char *text, CdmSemVer *out) {
  if (!text || !out || text[0] == '\0' || strlen(text) >= CDM_SEMVER_STRING_MAX)
    return false;

  /* Split build metadata first; it is ignored for ordering. */
  const char *plus = strchr(text, '+');
  size_t version_length = plus ? (size_t)(plus - text) : strlen(text);
  if (plus && !valid_identifiers(plus + 1, false))
    return false;

  const char *dash = memchr(text, '-', version_length);
  size_t core_length = dash ? (size_t)(dash - text) : version_length;
  if (core_length == 0)
    return false;

  size_t dot1 = (size_t)-1;
  size_t dot2 = (size_t)-1;
  for (size_t i = 0; i < core_length; i++) {
    if (text[i] == '.') {
      if (dot1 == (size_t)-1)
        dot1 = i;
      else if (dot2 == (size_t)-1)
        dot2 = i;
      else
        return false;
    } else if (!isdigit((unsigned char)text[i])) {
      return false;
    }
  }
  if (dot1 == (size_t)-1 || dot2 == (size_t)-1)
    return false;

  CdmSemVer parsed = {0};
  if (!parse_component(text, dot1, &parsed.major) ||
      !parse_component(text + dot1 + 1, dot2 - dot1 - 1, &parsed.minor) ||
      !parse_component(text + dot2 + 1, core_length - dot2 - 1,
                       &parsed.patch))
    return false;

  if (dash) {
    size_t prerelease_length = version_length - core_length - 1;
    if (prerelease_length == 0 ||
        prerelease_length >= sizeof(parsed.prerelease))
      return false;
    memcpy(parsed.prerelease, dash + 1, prerelease_length);
    parsed.prerelease[prerelease_length] = '\0';
    if (!valid_identifiers(parsed.prerelease, true))
      return false;
  }

  *out = parsed;
  return true;
}

bool cdm_semver_valid(const char *text) {
  CdmSemVer parsed;
  return cdm_semver_parse(text, &parsed);
}

static int compare_numeric_identifiers(const char *a, size_t a_length,
                                       const char *b, size_t b_length) {
  /* Both are numeric identifiers without leading zeros. */
  if (a_length != b_length)
    return a_length < b_length ? -1 : 1;
  int result = memcmp(a, b, a_length);
  return result < 0 ? -1 : result > 0 ? 1 : 0;
}

static bool identifier_is_numeric(const char *text, size_t length) {
  for (size_t i = 0; i < length; i++)
    if (!isdigit((unsigned char)text[i]))
      return false;
  return length > 0;
}

static int compare_prerelease(const char *a, const char *b) {
  if (!*a && !*b)
    return 0;
  if (!*a)
    return 1; /* A stable release sorts after its pre-releases. */
  if (!*b)
    return -1;

  const char *pa = a;
  const char *pb = b;
  for (;;) {
    const char *ea = strchr(pa, '.');
    const char *eb = strchr(pb, '.');
    size_t la = ea ? (size_t)(ea - pa) : strlen(pa);
    size_t lb = eb ? (size_t)(eb - pb) : strlen(pb);

    bool na = identifier_is_numeric(pa, la);
    bool nb = identifier_is_numeric(pb, lb);
    int result;
    if (na && nb)
      result = compare_numeric_identifiers(pa, la, pb, lb);
    else if (na)
      result = -1; /* Numeric identifiers have lower precedence. */
    else if (nb)
      result = 1;
    else {
      size_t common = la < lb ? la : lb;
      int raw = memcmp(pa, pb, common);
      result = raw < 0 ? -1 : raw > 0 ? 1 : la < lb ? -1 : la > lb ? 1 : 0;
    }
    if (result != 0)
      return result;

    if (!ea && !eb)
      return 0;
    if (!ea)
      return -1; /* Fewer identifiers sorts first. */
    if (!eb)
      return 1;
    pa = ea + 1;
    pb = eb + 1;
  }
}

int cdm_semver_compare(const CdmSemVer *a, const CdmSemVer *b) {
  if (!a || !b)
    return 0;
  if (a->major != b->major)
    return a->major < b->major ? -1 : 1;
  if (a->minor != b->minor)
    return a->minor < b->minor ? -1 : 1;
  if (a->patch != b->patch)
    return a->patch < b->patch ? -1 : 1;
  return compare_prerelease(a->prerelease, b->prerelease);
}

int cdm_semver_compare_strings(const char *a, const char *b) {
  CdmSemVer parsed_a;
  CdmSemVer parsed_b;
  if (!cdm_semver_parse(a, &parsed_a) || !cdm_semver_parse(b, &parsed_b))
    return -2;
  return cdm_semver_compare(&parsed_a, &parsed_b);
}
