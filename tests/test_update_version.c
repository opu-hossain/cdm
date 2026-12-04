#include "../src/update/version.h"
#include <criterion/criterion.h>

typedef struct {
  const char *a;
  const char *b;
  int expected;
} VersionCase;

static const VersionCase k_cases[] = {
    {"1.0.0", "1.0.0", 0},
    {"1.0.0", "1.0.1", -1},
    {"1.10.0", "1.9.9", 1},
    {"2.0.0", "10.0.0", -1},
    {"1.0.0-rc.2", "1.0.0-rc.10", -1},
    {"1.0.0-rc.1", "1.0.0", -1},
    {"1.0.0", "1.0.0-rc.1", 1},
    {"1.0.0-alpha", "1.0.0-alpha.1", -1},
    {"1.0.0-alpha.1", "1.0.0-alpha.beta", -1},
    {"1.0.0-beta", "1.0.0-beta.2", -1},
    {"1.0.0-beta.2", "1.0.0-beta.11", -1},
    {"1.0.0-rc.1", "1.0.0-rc.1+build.7", 0},
    {"1.0.0+abc", "1.0.0+def", 0},
    {"0.3.1-rc1", "0.3.1-rc2", -1},
};

Test(update_version, table_ordering) {
  for (size_t i = 0; i < sizeof(k_cases) / sizeof(k_cases[0]); i++) {
    int actual = cdm_semver_compare_strings(k_cases[i].a, k_cases[i].b);
    cr_assert_eq(actual, k_cases[i].expected, "%s vs %s", k_cases[i].a,
                 k_cases[i].b);
    int reverse = cdm_semver_compare_strings(k_cases[i].b, k_cases[i].a);
    cr_assert_eq(reverse, -k_cases[i].expected, "%s vs %s reversed",
                 k_cases[i].b, k_cases[i].a);
  }
}

Test(update_version, valid_inputs) {
  static const char *const valid[] = {
      "0.0.1", "1.2.3", "1.2.3-rc1", "1.2.3-rc.1",
      "1.2.3-alpha.1", "1.2.3+build", "1.2.3-rc.1+build.5",
      "10.20.30", "1.0.0-0A", "1.0.0-x-y-z.--",
  };
  for (size_t i = 0; i < sizeof(valid) / sizeof(valid[0]); i++)
    cr_assert(cdm_semver_valid(valid[i]), "expected valid: %s", valid[i]);
}

Test(update_version, invalid_inputs) {
  static const char *const invalid[] = {
      "",          "1",           "1.2",        "1.2.3.4",
      "01.2.3",    "1.02.3",      "1.2.03",     "1.2.3-",
      "1.2.3-rc_1", "1.2.3-01",   "1.2.3+",     "1.2.3+meta_1",
      "v1.2.3",    " 1.2.3",      "1.2.3 ",     "1.2.-3",
      "1..3",      "1.2.3-rc..1",
  };
  for (size_t i = 0; i < sizeof(invalid) / sizeof(invalid[0]); i++)
    cr_assert_not(cdm_semver_valid(invalid[i]), "expected invalid: %s",
                  invalid[i]);
}

Test(update_version, parse_captures_components) {
  CdmSemVer version;
  cr_assert(cdm_semver_parse("12.34.56-rc.7+build.9", &version));
  cr_assert_eq(version.major, 12);
  cr_assert_eq(version.minor, 34);
  cr_assert_eq(version.patch, 56);
  cr_assert_str_eq(version.prerelease, "rc.7");
}

Test(update_version, invalid_compare_reports_minus_two) {
  cr_assert_eq(cdm_semver_compare_strings("1.0.0", "nope"), -2);
  cr_assert_eq(cdm_semver_compare_strings("nope", "1.0.0"), -2);
}
