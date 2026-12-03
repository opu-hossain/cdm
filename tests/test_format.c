#include "../src/utils/format.h"

#include <criterion/criterion.h>
#include <stdint.h>

Test(format, bytes_use_binary_units) {
  char out[32];
  format_bytes(0, out, sizeof(out));
  cr_assert_str_eq(out, "0 B");
  format_bytes(1023, out, sizeof(out));
  cr_assert_str_eq(out, "1023 B");
  format_bytes(1024, out, sizeof(out));
  cr_assert_str_eq(out, "1.0 KB");
  format_bytes(1536, out, sizeof(out));
  cr_assert_str_eq(out, "1.5 KB");
  format_bytes(1024ULL * 1024ULL * 3, out, sizeof(out));
  cr_assert_str_eq(out, "3.0 MB");
}

Test(format, eta_handles_unknown_and_hours) {
  char out[32];
  format_eta(UINT64_MAX, out, sizeof(out));
  cr_assert_str_eq(out, "--:--");
  format_eta(0, out, sizeof(out));
  cr_assert_str_eq(out, "00:00");
  format_eta(59, out, sizeof(out));
  cr_assert_str_eq(out, "00:59");
  format_eta(60, out, sizeof(out));
  cr_assert_str_eq(out, "01:00");
  format_eta(3599, out, sizeof(out));
  cr_assert_str_eq(out, "59:59");
  format_eta(3600, out, sizeof(out));
  cr_assert_str_eq(out, "01:00:00");
  format_eta(3661, out, sizeof(out));
  cr_assert_str_eq(out, "01:01:01");
}

Test(format, ignores_null_or_empty_buffers) {
  char out[1] = {'x'};
  format_bytes(1024, NULL, 0);
  format_bytes(1024, out, 0);
  cr_assert_eq(out[0], 'x');
  format_eta(10, NULL, 0);
  format_eta(10, out, 0);
  cr_assert_eq(out[0], 'x');
}
