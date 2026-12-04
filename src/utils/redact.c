// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Opu Hossain

#include "redact.h"

#include <stdio.h>
#include <string.h>

static void append_range(char *out, size_t out_size, size_t *used,
                         const char *start, const char *end) {
  if (!start || !end || end <= start || *used >= out_size - 1)
    return;
  size_t length = (size_t)(end - start);
  size_t available = out_size - 1 - *used;
  if (length > available)
    length = available;
  memcpy(out + *used, start, length);
  *used += length;
  out[*used] = '\0';
}

void log_redact_url(const char *url, char *out, size_t out_size) {
  if (!out || out_size == 0)
    return;
  out[0] = '\0';
  if (!url)
    return;

  size_t used = 0;
  const char *authority = url;
  const char *scheme_end = strstr(url, "://");
  if (scheme_end) {
    const char *prefix_end = scheme_end + 3;
    append_range(out, out_size, &used, url, prefix_end);
    authority = prefix_end;
  }

  const char *authority_end = authority + strcspn(authority, "/?#");
  const char *host = authority;
  for (const char *p = authority; p < authority_end; p++) {
    if (*p == '@')
      host = p + 1;
  }
  append_range(out, out_size, &used, host, authority_end);

  const char *path_end = authority_end + strcspn(authority_end, "?#");
  append_range(out, out_size, &used, authority_end, path_end);
}

void log_redact_secret(const char *value, char *out, size_t out_size) {
  if (!out || out_size == 0)
    return;
  if (value && value[0])
    snprintf(out, out_size, "%s", "[REDACTED]");
  else
    out[0] = '\0';
}
