// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Opu Hossain

#ifndef UTILS_FORMAT_H
#define UTILS_FORMAT_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/** Format a byte count using binary units: "512 B", "1.5 KB", "2.0 MB". */
void format_bytes(uint64_t bytes, char *out, size_t capacity);

/** Format seconds as MM:SS or HH:MM:SS; UINT64_MAX becomes "--:--". */
void format_eta(uint64_t seconds, char *out, size_t capacity);

#ifdef __cplusplus
}
#endif

#endif /* UTILS_FORMAT_H */
