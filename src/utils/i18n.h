// SPDX-License-Identifier: MIT
#ifndef CDM_UTILS_I18N_H
#define CDM_UTILS_I18N_H

#ifdef __cplusplus
extern "C" {
#endif

/* cdm ships a single English UI. Missing keys return the caller's key and are
 * logged once at DEBUG. */
const char *tr(const char *key);

#ifdef __cplusplus
}
#endif

#endif
