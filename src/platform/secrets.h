// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Opu Hossain

#ifndef PLATFORM_SECRETS_H
#define PLATFORM_SECRETS_H

#include <stdbool.h>
#include <stddef.h>

#ifdef __cplusplus
extern "C" {
#endif

/** Account names used with the OS keyring. Keep these stable across releases. */
#define CDM_SECRET_PROXY_PASSWORD "proxy-password"
#define CDM_SECRET_SCANNER_ARGS "scanner-args"

/**
 * Whether a usable OS secret backend is compiled in and reachable.
 *
 * `CDM_DISABLE_KEYRING=1` forces the answer to false so tests and headless
 * recovery sessions can avoid touching the keyring.
 */
bool cdm_secret_available(void);

/**
 * Store (or replace) a secret.
 *
 * An empty value erases the stored secret. Returns 0 on success and -1 when
 * the backend is unavailable or the operation fails.
 */
int cdm_secret_store(const char *account, const char *value);

/**
 * Load a secret.
 *
 * @return 0 when a value was copied to `out`, 1 when no value is stored, and
 *         -1 on backend failure or when the value does not fit.
 */
int cdm_secret_load(const char *account, char *out, size_t out_size);

/** Remove a stored secret. Missing entries are treated as success. */
int cdm_secret_erase(const char *account);

/**
 * Environment fallback for login-time/headless use.
 *
 * `proxy-password` reads `CDM_PROXY_PASSWORD`; `scanner-args` reads
 * `CDM_SCANNER_ARGS`. Returns NULL when no fallback is defined.
 */
const char *cdm_secret_env_fallback(const char *account);

#ifdef __cplusplus
}
#endif

#endif /* PLATFORM_SECRETS_H */
