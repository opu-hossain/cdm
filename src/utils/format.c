// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Opu Hossain

#include "format.h"

#include <stdio.h>

void format_bytes(uint64_t bytes, char *out, size_t capacity) {
  if (!out || capacity == 0)
    return;
  static const char *units[] = {"B", "KB", "MB", "GB", "TB", "PB", "EB"};
  double value = (double)bytes;
  size_t unit = 0;
  while (value >= 1024.0 && unit + 1 < sizeof(units) / sizeof(units[0])) {
    value /= 1024.0;
    unit++;
  }
  if (unit == 0)
    snprintf(out, capacity, "%llu B", (unsigned long long)bytes);
  else
    snprintf(out, capacity, "%.1f %s", value, units[unit]);
}

void format_eta(uint64_t seconds, char *out, size_t capacity) {
  if (!out || capacity == 0)
    return;
  if (seconds == UINT64_MAX)
    snprintf(out, capacity, "--:--");
  else if (seconds < 3600)
    snprintf(out, capacity, "%02llu:%02llu",
             (unsigned long long)(seconds / 60),
             (unsigned long long)(seconds % 60));
  else
    snprintf(out, capacity, "%02llu:%02llu:%02llu",
             (unsigned long long)(seconds / 3600),
             (unsigned long long)((seconds / 60) % 60),
             (unsigned long long)(seconds % 60));
}
