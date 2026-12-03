// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Opu Hossain

#include "policy.h"

#include "version.h"

#include <stdint.h>
#include <stdio.h>
#include <string.h>

/* FNV-1a. Pure, stable across runs and platforms; used only for bucketing. */
static uint64_t hash_bytes(uint64_t seed, const char *text) {
  uint64_t value = seed ? seed : 1469598103934665603ULL;
  if (!text)
    return value;
  for (const unsigned char *p = (const unsigned char *)text; *p; p++) {
    value ^= (uint64_t)*p;
    value *= 1099511628211ULL;
  }
  return value;
}

static uint64_t salt_seed(uint32_t salt, const char *purpose) {
  char buffer[64];
  snprintf(buffer, sizeof(buffer), "%u:%s", (unsigned)salt, purpose);
  return hash_bytes(0, buffer);
}

CdmUpdateMode cdm_update_mode_parse(const char *text) {
  if (!text)
    return CDM_UPDATE_POLICY_INVALID;
  if (strcmp(text, "off") == 0)
    return CDM_UPDATE_POLICY_OFF;
  if (strcmp(text, "notify") == 0)
    return CDM_UPDATE_POLICY_NOTIFY;
  if (strcmp(text, "download") == 0)
    return CDM_UPDATE_POLICY_DOWNLOAD;
  if (strcmp(text, "auto") == 0)
    return CDM_UPDATE_POLICY_AUTO;
  return CDM_UPDATE_POLICY_INVALID;
}

bool cdm_update_mode_online(const char *text) {
  CdmUpdateMode mode = cdm_update_mode_parse(text);
  return mode == CDM_UPDATE_POLICY_NOTIFY || mode == CDM_UPDATE_POLICY_DOWNLOAD ||
         mode == CDM_UPDATE_POLICY_AUTO;
}

bool cdm_update_channel_allowed(const char *configured, const char *manifest) {
  if (!configured || !manifest)
    return false;
  if (strcmp(configured, "stable") == 0)
    return strcmp(manifest, "stable") == 0;
  if (strcmp(configured, "rc") == 0)
    return strcmp(manifest, "stable") == 0 || strcmp(manifest, "rc") == 0;
  return false;
}

unsigned cdm_update_rollout_bucket(uint32_t install_salt, const char *version) {
  uint64_t seed = salt_seed(install_salt, "rollout");
  return (unsigned)(hash_bytes(seed, version ? version : "") % 100ULL);
}

bool cdm_update_rollout_allows(uint32_t install_salt, const char *version,
                               int rollout) {
  if (rollout >= 100)
    return true;
  if (rollout <= 0)
    return false;
  return cdm_update_rollout_bucket(install_salt, version) < (unsigned)rollout;
}

static int64_t interval_seconds(int check_interval_hours) {
  if (check_interval_hours < 1)
    check_interval_hours = 1;
  if (check_interval_hours > 168)
    check_interval_hours = 168;
  return (int64_t)check_interval_hours * 3600;
}

static int64_t jitter_seconds(int check_interval_hours, uint32_t install_salt) {
  int64_t base = interval_seconds(check_interval_hours);
  int64_t span = base / 10;
  if (span <= 0)
    return 0;
  uint64_t seed = salt_seed(install_salt, "jitter");
  uint64_t range = (uint64_t)(span * 2 + 1);
  return (int64_t)(seed % range) - span;
}

int64_t cdm_update_next_check_time(const char *mode, int check_interval_hours,
                                   uint32_t install_salt, int64_t last_check) {
  if (!cdm_update_mode_online(mode))
    return 0;
  if (last_check <= 0)
    return 0;
  int64_t next = last_check + interval_seconds(check_interval_hours) +
                 jitter_seconds(check_interval_hours, install_salt);
  return next > last_check ? next : last_check + 1;
}

bool cdm_update_should_check(const char *mode, int check_interval_hours,
                             uint32_t install_salt, int64_t now,
                             int64_t last_check) {
  if (!cdm_update_mode_online(mode))
    return false;
  if (last_check <= 0)
    return true;
  return now >=
         cdm_update_next_check_time(mode, check_interval_hours, install_salt,
                                    last_check);
}

CdmUpdateDecision cdm_update_decide(const CdmUpdatePolicy *policy) {
  if (!policy || !policy->current_version || !policy->latest_version)
    return CDM_UPDATE_INVALID;
  if (!cdm_semver_valid(policy->current_version) ||
      !cdm_semver_valid(policy->latest_version))
    return CDM_UPDATE_INVALID;
  if (!cdm_update_mode_online(policy->mode))
    return CDM_UPDATE_DISABLED;
  if (policy->manifest_channel &&
      !cdm_update_channel_allowed(policy->channel, policy->manifest_channel))
    return CDM_UPDATE_CHANNEL_MISMATCH;

  /* The kill switch is a feed-wide stop for this release; it takes priority
   * over version ordering so a broken release cannot keep being offered. */
  if (policy->kill_switch)
    return CDM_UPDATE_KILLED;

  int comparison =
      cdm_semver_compare_strings(policy->latest_version, policy->current_version);
  if (comparison <= 0)
    return CDM_UPDATE_UP_TO_DATE;

  if (policy->min_supported && policy->min_supported[0] &&
      cdm_semver_compare_strings(policy->current_version,
                                 policy->min_supported) < 0)
    return CDM_UPDATE_UNSUPPORTED;

  if (policy->pinned_version && policy->pinned_version[0] &&
      strcmp(policy->pinned_version, policy->latest_version) != 0)
    return CDM_UPDATE_PINNED;

  if (policy->skipped_version && policy->skipped_version[0] &&
      strcmp(policy->skipped_version, policy->latest_version) == 0)
    return CDM_UPDATE_SKIPPED;

  if (!cdm_update_rollout_allows(policy->install_salt, policy->latest_version,
                                 policy->rollout))
    return CDM_UPDATE_ROLLOUT_PENDING;

  return CDM_UPDATE_UPDATE;
}

const char *cdm_update_decision_message(CdmUpdateDecision decision) {
  switch (decision) {
  case CDM_UPDATE_UPDATE:
    return "a newer release is available";
  case CDM_UPDATE_UP_TO_DATE:
    return "this build is up to date";
  case CDM_UPDATE_DISABLED:
    return "updates are disabled";
  case CDM_UPDATE_INTERVAL_PENDING:
    return "the check interval has not elapsed";
  case CDM_UPDATE_CHANNEL_MISMATCH:
    return "the release is for another channel";
  case CDM_UPDATE_ROLLOUT_PENDING:
    return "the release is not yet offered to this installation";
  case CDM_UPDATE_PINNED:
    return "update.pinned_version holds this installation";
  case CDM_UPDATE_SKIPPED:
    return "this release is skipped";
  case CDM_UPDATE_UNSUPPORTED:
    return "this build is older than the release's minimum supported version";
  case CDM_UPDATE_KILLED:
    return "the release feed has paused updates for this release";
  case CDM_UPDATE_INVALID:
  default:
    return "the update metadata is invalid";
  }
}
