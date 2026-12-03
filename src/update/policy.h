// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Opu Hossain

#ifndef UPDATE_POLICY_H
#define UPDATE_POLICY_H

#include <stdbool.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* Update modes match the `update.mode` config choice. */
typedef enum {
  CDM_UPDATE_POLICY_INVALID = 0,
  CDM_UPDATE_POLICY_OFF,
  CDM_UPDATE_POLICY_NOTIFY,
  CDM_UPDATE_POLICY_DOWNLOAD,
  CDM_UPDATE_POLICY_AUTO,
} CdmUpdateMode;

typedef enum {
  CDM_UPDATE_UPDATE = 0,
  CDM_UPDATE_UP_TO_DATE,
  CDM_UPDATE_DISABLED,
  CDM_UPDATE_INTERVAL_PENDING,
  CDM_UPDATE_CHANNEL_MISMATCH,
  CDM_UPDATE_ROLLOUT_PENDING,
  CDM_UPDATE_PINNED,
  CDM_UPDATE_SKIPPED,
  CDM_UPDATE_UNSUPPORTED,
  CDM_UPDATE_KILLED,
  CDM_UPDATE_INVALID,
} CdmUpdateDecision;

typedef struct {
  const char *mode;          /* notify/download/auto/off */
  const char *channel;       /* configured stable/rc */
  const char *manifest_channel; /* channel advertised by the manifest */
  int check_interval_hours;  /* 1..168 */
  const char *pinned_version;
  const char *current_version;
  const char *latest_version;
  const char *min_supported;
  const char *skipped_version;
  int rollout;               /* 0..100 */
  bool kill_switch;          /* the feed withdrew this release */
  uint32_t install_salt;
} CdmUpdatePolicy;

/** Parse an `update.mode` value. */
CdmUpdateMode cdm_update_mode_parse(const char *text);

/** True when the configured mode should ever make a network request. */
bool cdm_update_mode_online(const char *text);

/** True when the configured channel accepts a manifest channel. */
bool cdm_update_channel_allowed(const char *configured, const char *manifest);

/** Deterministic 0..99 bucket for an install salt and version. */
unsigned cdm_update_rollout_bucket(uint32_t install_salt, const char *version);

/** True when this install is inside the rollout percentage. */
bool cdm_update_rollout_allows(uint32_t install_salt, const char *version,
                               int rollout);

/**
 * Next check time in Unix seconds, or 0 when a check is due immediately.
 *
 * The interval is spread by a deterministic +/-10% jitter derived from the
 * install salt, so many installs do not check at the same moment.
 */
int64_t cdm_update_next_check_time(const char *mode, int check_interval_hours,
                                   uint32_t install_salt, int64_t last_check);

/** True when the mode and interval permit a check at `now`. */
bool cdm_update_should_check(const char *mode, int check_interval_hours,
                             uint32_t install_salt, int64_t now,
                             int64_t last_check);

/** Decide what to do with a fetched manifest. */
CdmUpdateDecision cdm_update_decide(const CdmUpdatePolicy *policy);

/** Human-readable explanation for a decision. Never NULL. */
const char *cdm_update_decision_message(CdmUpdateDecision decision);

#ifdef __cplusplus
}
#endif

#endif /* UPDATE_POLICY_H */
