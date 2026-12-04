// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Opu Hossain

#include "service.h"

#include "../platform/thread.h"
#include "../vendor/cJSON.h"
#include "checker.h"
#include "manifest.h"
#include "version.h"

#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <threads.h>
#include <time.h>

static dm_mutex_t g_check_mutex;
static once_flag g_check_once = ONCE_FLAG_INIT;

static void init_check_mutex(void) { dm_mutex_init(&g_check_mutex); }

static void ensure_check_mutex(void) {
  call_once(&g_check_once, init_check_mutex);
}

static void copy_text(char *out, size_t size, const char *text) {
  if (!out || size == 0)
    return;
  if (!text)
    text = "";
  size_t length = strlen(text);
  if (length >= size)
    length = size - 1;
  memcpy(out, text, length);
  out[length] = '\0';
}

const char *cdm_update_platform_name(void) {
#if defined(__linux__)
  return "linux";
#elif defined(__APPLE__)
  return "macos";
#elif defined(_WIN32)
  return "windows";
#elif defined(__FreeBSD__)
  return "freebsd";
#else
  return "unknown";
#endif
}

const char *cdm_update_arch_name(void) {
#if defined(__x86_64__) || defined(_M_X64)
  return "x86_64";
#elif defined(__aarch64__) || defined(_M_ARM64)
  return "aarch64";
#elif defined(__i386__) || defined(_M_IX86)
  return "x86";
#else
  return "unknown";
#endif
}

const char *const *cdm_update_platform_formats(const char *os) {
  static const char *const linux_formats[] = {"appimage", "tarball", "zip",
                                              NULL};
  static const char *const macos_formats[] = {"zip", "dmg", NULL};
  static const char *const windows_formats[] = {"zip", "msi", NULL};
  static const char *const any_format[] = {NULL};
  if (!os)
    return any_format;
  if (strcmp(os, "linux") == 0)
    return linux_formats;
  if (strcmp(os, "macos") == 0)
    return macos_formats;
  if (strcmp(os, "windows") == 0)
    return windows_formats;
  return any_format;
}

const char *cdm_update_decision_key(CdmUpdateDecision decision) {
  switch (decision) {
  case CDM_UPDATE_UPDATE:
    return "update";
  case CDM_UPDATE_UP_TO_DATE:
    return "up_to_date";
  case CDM_UPDATE_DISABLED:
    return "disabled";
  case CDM_UPDATE_INTERVAL_PENDING:
    return "interval_pending";
  case CDM_UPDATE_CHANNEL_MISMATCH:
    return "channel_mismatch";
  case CDM_UPDATE_ROLLOUT_PENDING:
    return "rollout_pending";
  case CDM_UPDATE_PINNED:
    return "pinned";
  case CDM_UPDATE_SKIPPED:
    return "skipped";
  case CDM_UPDATE_UNSUPPORTED:
    return "unsupported";
  case CDM_UPDATE_KILLED:
    return "killed";
  case CDM_UPDATE_INVALID:
  default:
    return "invalid";
  }
}

void cdm_update_result_init(CdmUpdateResult *result) {
  if (!result)
    return;
  memset(result, 0, sizeof(*result));
  result->latest_rollout = 100;
}

static void fill_install_source(CdmUpdateResult *result) {
  result->install_source = cdm_install_source_detect();
  result->managed = cdm_install_source_is_managed(result->install_source);
}

static void fill_from_state(const DownloadManagerConfig *config,
                            const char *current_version,
                            const CdmUpdateState *state,
                            CdmUpdateResult *result) {
  result->last_check = state->last_check;
  result->latest_rollout = state->latest_rollout;
  result->kill_switch = state->latest_kill_switch;
  copy_text(result->latest_version, sizeof(result->latest_version),
            state->latest_version);
  copy_text(result->notes_url, sizeof(result->notes_url),
            state->latest_notes_url);
  copy_text(result->asset_url, sizeof(result->asset_url),
            state->latest_asset_url);
  copy_text(result->current_version, sizeof(result->current_version),
            current_version);

  if (!state->latest_version[0] || !state->channel[0]) {
    result->decision = CDM_UPDATE_UP_TO_DATE;
    result->available = false;
    return;
  }

  CdmUpdatePolicy policy = {
      .mode = config->update_mode,
      .channel = config->update_channel,
      .manifest_channel = state->channel,
      .check_interval_hours = config->update_check_interval_hours,
      .pinned_version = config->update_pinned_version,
      .current_version = current_version,
      .latest_version = state->latest_version,
      .min_supported = state->latest_min_supported,
      .skipped_version = state->skipped_version,
      .rollout = state->latest_rollout,
      .kill_switch = state->latest_kill_switch,
      .install_salt = state->install_salt,
  };
  result->decision = cdm_update_decide(&policy);
  result->available = result->decision == CDM_UPDATE_UPDATE;
}

void cdm_update_status_snapshot(const DownloadManagerConfig *config,
                                const char *current_version,
                                CdmUpdateResult *result) {
  if (!result)
    return;
  cdm_update_result_init(result);
  if (!config)
    return;
  copy_text(result->mode, sizeof(result->mode), config->update_mode);
  copy_text(result->channel, sizeof(result->channel), config->update_channel);
  copy_text(result->current_version, sizeof(result->current_version),
            current_version);
  fill_install_source(result);

  CdmUpdateState state;
  (void)cdm_update_state_load(NULL, &state);
  (void)cdm_update_state_ensure_salt(&state);
  fill_from_state(config, current_version, &state, result);

  if (!cdm_update_mode_online(config->update_mode)) {
    result->decision = CDM_UPDATE_DISABLED;
    result->available = false;
    copy_text(result->message, sizeof(result->message),
              cdm_update_decision_message(result->decision));
  } else if (!state.latest_version[0]) {
    result->decision = CDM_UPDATE_UP_TO_DATE;
    result->available = false;
    copy_text(result->message, sizeof(result->message),
              "no update information yet");
  } else {
    copy_text(result->message, sizeof(result->message),
              cdm_update_decision_message(result->decision));
  }
}

static void fill_decision_message(CdmUpdateResult *result) {
  if (!result->latest_version[0] &&
      result->decision == CDM_UPDATE_UP_TO_DATE) {
    copy_text(result->message, sizeof(result->message),
              "no update information yet");
    return;
  }
  copy_text(result->message, sizeof(result->message),
            cdm_update_decision_message(result->decision));
}

static bool check_run_locked(const DownloadManagerConfig *config,
                             const char *current_version, bool force,
                             CdmUpdateResult *result) {
  if (!result)
    return false;
  cdm_update_result_init(result);
  if (!config) {
    copy_text(result->error, sizeof(result->error), "missing configuration");
    return false;
  }

  copy_text(result->mode, sizeof(result->mode), config->update_mode);
  copy_text(result->channel, sizeof(result->channel), config->update_channel);
  copy_text(result->current_version, sizeof(result->current_version),
            current_version);
  fill_install_source(result);

  CdmUpdateState state;
  (void)cdm_update_state_load(NULL, &state);
  (void)cdm_update_state_ensure_salt(&state);
  result->last_check = state.last_check;

  if (!cdm_update_mode_online(config->update_mode)) {
    result->ok = true;
    result->decision = CDM_UPDATE_DISABLED;
    fill_decision_message(result);
    return true;
  }

  int64_t now = (int64_t)time(NULL);
  if (!force && !cdm_update_should_check(
                    config->update_mode, config->update_check_interval_hours,
                    state.install_salt, now, state.last_check)) {
    fill_from_state(config, current_version, &state, result);
    result->ok = true;
    result->decision = CDM_UPDATE_INTERVAL_PENDING;
    fill_decision_message(result);
    return true;
  }

  char url[CDM_UPDATE_URL_MAX];
  if (config->update_base_url[0])
    copy_text(url, sizeof(url), config->update_base_url);
  else
    cdm_update_default_url(config->update_channel, url, sizeof(url));

  char user_agent[256];
  snprintf(user_agent, sizeof(user_agent), "cdm/%s (%s; %s; %s)",
           current_version ? current_version : "", cdm_update_platform_name(),
           cdm_update_arch_name(), config->update_channel);

  char *body = malloc(CDM_UPDATE_MANIFEST_MAX_BYTES + 1);
  if (!body) {
    copy_text(result->error, sizeof(result->error), "out of memory");
    return false;
  }

  size_t body_size = 0;
  char etag[CDM_UPDATE_ETAG_MAX] = {0};
  char error[256] = {0};
  result->checked = true;
  CdmUpdateFetchResult fetched =
      cdm_update_fetch(url, state.etag, user_agent, config, body,
                       CDM_UPDATE_MANIFEST_MAX_BYTES + 1, &body_size, etag,
                       sizeof(etag), error, sizeof(error));

  state.last_check = now;
  (void)cdm_update_state_ensure_salt(&state);
  if (fetched == CDM_UPDATE_FETCH_OK ||
      fetched == CDM_UPDATE_FETCH_NOT_MODIFIED) {
    copy_text(state.etag, sizeof(state.etag), etag);
    copy_text(state.channel, sizeof(state.channel), config->update_channel);
  }
  (void)cdm_update_state_save(NULL, &state);
  result->last_check = now;

  if (fetched == CDM_UPDATE_FETCH_ERROR ||
      fetched == CDM_UPDATE_FETCH_TOO_LARGE ||
      fetched == CDM_UPDATE_FETCH_INSECURE) {
    copy_text(result->error, sizeof(result->error),
              error[0] ? error : "unknown error");
    free(body);
    return false;
  }

  if (fetched == CDM_UPDATE_FETCH_NOT_MODIFIED) {
    result->not_modified = true;
    fill_from_state(config, current_version, &state, result);
    result->ok = true;
    if (result->decision == CDM_UPDATE_UPDATE && state.latest_version[0] &&
        strcmp(state.notified_version, state.latest_version) != 0) {
      copy_text(state.notified_version, sizeof(state.notified_version),
                state.latest_version);
      result->notify = true;
      (void)cdm_update_state_save(NULL, &state);
    }
    fill_decision_message(result);
    free(body);
    return true;
  }

  CdmUpdateManifest manifest;
  if (!cdm_update_manifest_parse(body, body_size, &manifest, error,
                                 sizeof(error))) {
    copy_text(result->error, sizeof(result->error), error);
    free(body);
    return false;
  }
  free(body);

  copy_text(state.latest_version, sizeof(state.latest_version),
            manifest.version);
  copy_text(state.channel, sizeof(state.channel), manifest.channel);
  copy_text(state.latest_notes_url, sizeof(state.latest_notes_url),
            manifest.notes_url);
  copy_text(state.latest_min_supported, sizeof(state.latest_min_supported),
            manifest.min_supported);
  state.latest_rollout = manifest.rollout;
  state.latest_kill_switch = manifest.kill_switch;
  state.latest_asset_url[0] = '\0';
  state.latest_asset_format[0] = '\0';
  state.latest_asset_sha256[0] = '\0';
  state.latest_asset_signature[0] = '\0';
  state.latest_asset_size = 0;
  const CdmUpdateAsset *asset = cdm_update_manifest_select_asset(
      &manifest, cdm_update_platform_name(), cdm_update_arch_name(),
      cdm_update_platform_formats(cdm_update_platform_name()));
  if (asset) {
    copy_text(state.latest_asset_url, sizeof(state.latest_asset_url),
              asset->url);
    copy_text(state.latest_asset_format, sizeof(state.latest_asset_format),
              asset->format);
    copy_text(state.latest_asset_sha256, sizeof(state.latest_asset_sha256),
              asset->sha256);
    copy_text(state.latest_asset_signature,
              sizeof(state.latest_asset_signature), asset->signature);
    state.latest_asset_size = asset->size;
  }
  /* A download belongs to one release; a newer manifest invalidates it. */
  if (strcmp(state.downloaded_version, manifest.version) != 0) {
    state.downloaded_version[0] = '\0';
    state.downloaded_path[0] = '\0';
  }

  CdmUpdatePolicy policy = {
      .mode = config->update_mode,
      .channel = config->update_channel,
      .manifest_channel = manifest.channel,
      .check_interval_hours = config->update_check_interval_hours,
      .pinned_version = config->update_pinned_version,
      .current_version = current_version,
      .latest_version = manifest.version,
      .min_supported = manifest.min_supported,
      .skipped_version = state.skipped_version,
      .rollout = manifest.rollout,
      .kill_switch = manifest.kill_switch,
      .install_salt = state.install_salt,
  };
  result->decision = cdm_update_decide(&policy);
  result->available = result->decision == CDM_UPDATE_UPDATE;
  result->latest_rollout = manifest.rollout;
  result->kill_switch = manifest.kill_switch;
  copy_text(result->latest_version, sizeof(result->latest_version),
            manifest.version);
  copy_text(result->notes_url, sizeof(result->notes_url), manifest.notes_url);
  copy_text(result->asset_url, sizeof(result->asset_url),
            asset ? asset->url : "");

  if (result->decision == CDM_UPDATE_UPDATE &&
      strcmp(state.notified_version, manifest.version) != 0) {
    copy_text(state.notified_version, sizeof(state.notified_version),
              manifest.version);
    result->notify = true;
  }
  (void)cdm_update_state_save(NULL, &state);

  result->ok = true;
  fill_decision_message(result);
  return true;
}

bool cdm_update_check_run(const DownloadManagerConfig *config,
                          const char *current_version, bool force,
                          CdmUpdateResult *result) {
  ensure_check_mutex();
  dm_mutex_lock(&g_check_mutex);
  bool ok = check_run_locked(config, current_version, force, result);
  dm_mutex_unlock(&g_check_mutex);
  return ok;
}

char *cdm_update_result_json(const CdmUpdateResult *result) {
  if (!result)
    return NULL;
  cJSON *root = cJSON_CreateObject();
  if (!root)
    return NULL;
  bool ok = cJSON_AddBoolToObject(root, "ok", result->ok) &&
            cJSON_AddBoolToObject(root, "checked", result->checked) &&
            cJSON_AddBoolToObject(root, "not_modified",
                                  result->not_modified) &&
            cJSON_AddBoolToObject(root, "available", result->available) &&
            cJSON_AddBoolToObject(root, "notify", result->notify) &&
            cJSON_AddBoolToObject(root, "managed", result->managed) &&
            cJSON_AddBoolToObject(root, "kill_switch",
                                  result->kill_switch) &&
            /* Applying is a CLI action in this phase; the daemon's IPC
             * download/apply messages stay reserved until the GUI routes an
             * Install action through them. */
            cJSON_AddBoolToObject(root, "can_apply", false) &&
            cJSON_AddStringToObject(
                root, "install_source",
                cdm_install_source_name(result->install_source)) &&
            cJSON_AddStringToObject(
                root, "update_command",
                cdm_install_source_update_command(result->install_source)) &&
            cJSON_AddStringToObject(root, "current_version",
                                    result->current_version) &&
            cJSON_AddStringToObject(root, "latest_version",
                                    result->latest_version) &&
            cJSON_AddStringToObject(root, "channel", result->channel) &&
            cJSON_AddStringToObject(root, "mode", result->mode) &&
            cJSON_AddStringToObject(
                root, "decision",
                cdm_update_decision_key(result->decision)) &&
            cJSON_AddStringToObject(root, "message", result->message) &&
            cJSON_AddStringToObject(root, "notes_url", result->notes_url) &&
            cJSON_AddStringToObject(root, "asset_url", result->asset_url) &&
            cJSON_AddStringToObject(root, "error", result->error) &&
            cJSON_AddNumberToObject(root, "last_check",
                                    (double)result->last_check) &&
            cJSON_AddNumberToObject(root, "rollout", result->latest_rollout);
  char *json = ok ? cJSON_PrintUnformatted(root) : NULL;
  cJSON_Delete(root);
  return json;
}

void cdm_update_result_json_free(char *json) {
  if (json)
    cJSON_free(json);
}
