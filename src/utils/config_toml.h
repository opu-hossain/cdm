// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Opu Hossain

#ifndef UTILS_CONFIG_TOML_H
#define UTILS_CONFIG_TOML_H

#include <stdbool.h>
#include <stdio.h>

#include "../vendor/cJSON.h"
#include "../vendor/tomlc17.h"

#ifdef __cplusplus
extern "C" {
#endif

/**
 * Convert a parsed TOML tree into a JSON-compatible cJSON object.
 *
 * Used to preserve settings and unknown sections that the C config loader does
 * not understand. Dates and times become ISO-8601 strings. Returns NULL only
 * when the datum is not a table or memory is exhausted.
 */
cJSON *config_toml_to_json(toml_datum_t table);

/**
 * Write a cJSON object as TOML: scalar keys first, then `[table]` sections
 * and `[[array-of-tables]]`. Comments are not preserved.
 */
bool config_json_write_toml(FILE *fp, const cJSON *object);

#ifdef __cplusplus
}
#endif

#endif /* UTILS_CONFIG_TOML_H */
