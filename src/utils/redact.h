// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Opu Hossain

#ifndef UTILS_REDACT_H
#define UTILS_REDACT_H

#include <stddef.h>

#ifdef __cplusplus
extern "C" {
#endif

/**
 * Redact a URL for logging.
 *
 * Preserves the scheme, host, port, and path; removes userinfo, the query
 * string, and the fragment. Signed query strings and embedded credentials
 * therefore never reach a log record.
 */
void log_redact_url(const char *url, char *out, size_t out_size);

/**
 * Render a secret for logging: "[REDACTED]" when non-empty, otherwise "".
 * Call sites that must mention a field should use this instead of the value.
 */
void log_redact_secret(const char *value, char *out, size_t out_size);

#ifdef __cplusplus
}
#endif

#endif /* UTILS_REDACT_H */
