#include "../src/update/policy.h"
#include <criterion/criterion.h>
#include <stdlib.h>

Test(update_policy, mode_parsing) {
  cr_assert_eq(cdm_update_mode_parse("off"), CDM_UPDATE_POLICY_OFF);
  cr_assert_eq(cdm_update_mode_parse("notify"), CDM_UPDATE_POLICY_NOTIFY);
  cr_assert_eq(cdm_update_mode_parse("download"), CDM_UPDATE_POLICY_DOWNLOAD);
  cr_assert_eq(cdm_update_mode_parse("auto"), CDM_UPDATE_POLICY_AUTO);
  cr_assert_eq(cdm_update_mode_parse("nope"), CDM_UPDATE_POLICY_INVALID);
  cr_assert_eq(cdm_update_mode_parse(NULL), CDM_UPDATE_POLICY_INVALID);
  cr_assert_not(cdm_update_mode_online("off"));
  cr_assert(cdm_update_mode_online("notify"));
}

Test(update_policy, channel_rules) {
  cr_assert(cdm_update_channel_allowed("stable", "stable"));
  cr_assert_not(cdm_update_channel_allowed("stable", "rc"));
  cr_assert(cdm_update_channel_allowed("rc", "rc"));
  cr_assert(cdm_update_channel_allowed("rc", "stable"));
  cr_assert_not(cdm_update_channel_allowed("beta", "stable"));
}

Test(update_policy, interval_and_jitter_bounds) {
  int64_t last = 1000000;
  int interval = 24 * 3600;
  int limit = interval / 10;
  for (uint32_t salt = 1; salt < 500; salt++) {
    int64_t next =
        cdm_update_next_check_time("notify", 24, salt, last);
    int64_t delta = next - last;
    cr_assert(delta >= interval - limit, "salt %u: delta %lld", salt,
              (long long)delta);
    cr_assert(delta <= interval + limit, "salt %u: delta %lld", salt,
              (long long)delta);
  }
}

Test(update_policy, should_check_respects_mode_interval_and_never) {
  cr_assert_not(cdm_update_should_check("off", 24, 7, 1000000, 0));
  cr_assert(cdm_update_should_check("notify", 24, 7, 1000000, 0));
  cr_assert_not(cdm_update_should_check("notify", 24, 7, 1000000, 1000000));
  int64_t next = cdm_update_next_check_time("notify", 1, 7, 1000000);
  cr_assert(cdm_update_should_check("notify", 1, 7, next, 1000000));
  cr_assert_not(cdm_update_should_check("notify", 1, 7, next - 1, 1000000));
}

Test(update_policy, rollout_is_deterministic_and_bounded) {
  int seen[100] = {0};
  for (uint32_t salt = 1; salt < 200; salt++) {
    unsigned bucket = cdm_update_rollout_bucket(salt, "0.4.0");
    cr_assert_lt(bucket, 100);
    cr_assert_eq(bucket, cdm_update_rollout_bucket(salt, "0.4.0"));
    seen[bucket] = 1;
  }
  bool multiple = false;
  for (int i = 1; i < 100; i++)
    if (seen[i] && seen[i - 1])
      multiple = true;
  cr_assert(multiple, "rollout buckets should vary across salts");
  cr_assert_not(cdm_update_rollout_allows(42, "0.4.0", 0));
  cr_assert(cdm_update_rollout_allows(42, "0.4.0", 100));
}

Test(update_policy, decide_update_and_up_to_date) {
  CdmUpdatePolicy policy = {
      .mode = "notify",
      .channel = "stable",
      .manifest_channel = "stable",
      .check_interval_hours = 24,
      .current_version = "0.3.1",
      .latest_version = "0.4.0",
      .min_supported = "0.2.0",
      .rollout = 100,
      .install_salt = 1,
  };
  cr_assert_eq(cdm_update_decide(&policy), CDM_UPDATE_UPDATE);
  policy.latest_version = "0.3.1";
  cr_assert_eq(cdm_update_decide(&policy), CDM_UPDATE_UP_TO_DATE);
}

Test(update_policy, decide_disabled_channel_and_min_supported) {
  CdmUpdatePolicy policy = {
      .mode = "off",
      .channel = "stable",
      .manifest_channel = "stable",
      .current_version = "0.3.1",
      .latest_version = "0.4.0",
      .min_supported = "0.2.0",
      .rollout = 100,
  };
  cr_assert_eq(cdm_update_decide(&policy), CDM_UPDATE_DISABLED);

  policy.mode = "notify";
  policy.manifest_channel = "rc";
  cr_assert_eq(cdm_update_decide(&policy), CDM_UPDATE_CHANNEL_MISMATCH);

  policy.channel = "rc";
  policy.manifest_channel = "rc";
  policy.min_supported = "0.5.0";
  cr_assert_eq(cdm_update_decide(&policy), CDM_UPDATE_UNSUPPORTED);
}

Test(update_policy, decide_pinned_skipped_and_rollout) {
  CdmUpdatePolicy policy = {
      .mode = "notify",
      .channel = "stable",
      .manifest_channel = "stable",
      .current_version = "0.3.1",
      .latest_version = "0.4.0",
      .min_supported = "0.2.0",
      .rollout = 100,
      .install_salt = 1,
  };
  policy.pinned_version = "0.3.5";
  cr_assert_eq(cdm_update_decide(&policy), CDM_UPDATE_PINNED);
  policy.pinned_version = "0.4.0";
  cr_assert_eq(cdm_update_decide(&policy), CDM_UPDATE_UPDATE);

  policy.skipped_version = "0.4.0";
  cr_assert_eq(cdm_update_decide(&policy), CDM_UPDATE_SKIPPED);

  policy.skipped_version = NULL;
  policy.pinned_version = NULL;
  policy.rollout = 0;
  cr_assert_eq(cdm_update_decide(&policy), CDM_UPDATE_ROLLOUT_PENDING);
}

Test(update_policy, kill_switch_overrides_version_ordering) {
  CdmUpdatePolicy policy = {
      .mode = "notify",
      .channel = "stable",
      .manifest_channel = "stable",
      .current_version = "0.3.1",
      .latest_version = "0.4.0",
      .min_supported = "0.2.0",
      .rollout = 100,
      .kill_switch = true,
      .install_salt = 1,
  };
  cr_assert_eq(cdm_update_decide(&policy), CDM_UPDATE_KILLED);
  /* A feed-wide pause is not bypassed by pinning or skipping. */
  policy.pinned_version = "0.4.0";
  cr_assert_eq(cdm_update_decide(&policy), CDM_UPDATE_KILLED);
  policy.pinned_version = NULL;
  policy.latest_version = "0.3.1";
  cr_assert_eq(cdm_update_decide(&policy), CDM_UPDATE_KILLED);
}

Test(update_policy, decision_messages_are_never_null) {
  for (int i = 0; i <= CDM_UPDATE_INVALID; i++)
    cr_assert_not_null(cdm_update_decision_message((CdmUpdateDecision)i));
}
