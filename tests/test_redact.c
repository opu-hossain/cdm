#include "../src/utils/redact.h"

#include <criterion/criterion.h>
#include <string.h>

Test(redact, url_keeps_scheme_host_port_and_path) {
  char out[512];
  log_redact_url(
      "https://user:password@example.com:8443/path/to/file.iso"
      "?X-Amz-Signature=synthetic-signature&token=synthetic-token#fragment",
      out, sizeof(out));
  cr_assert_str_eq(out, "https://example.com:8443/path/to/file.iso");
  cr_assert_null(strstr(out, "user"));
  cr_assert_null(strstr(out, "password"));
  cr_assert_null(strstr(out, "Signature"));
  cr_assert_null(strstr(out, "token"));
  cr_assert_null(strstr(out, "fragment"));
}

Test(redact, url_without_path_drops_query_and_fragment) {
  char out[256];
  log_redact_url("http://example.com?secret=1#frag", out, sizeof(out));
  cr_assert_str_eq(out, "http://example.com");

  log_redact_url("http://example.com/", out, sizeof(out));
  cr_assert_str_eq(out, "http://example.com/");

  log_redact_url("https://[::1]:8443/a/b?q=1", out, sizeof(out));
  cr_assert_str_eq(out, "https://[::1]:8443/a/b");

  log_redact_url("relative/path?q=1#f", out, sizeof(out));
  cr_assert_str_eq(out, "relative/path");
}

Test(redact, empty_and_truncated_inputs_are_safe) {
  char out[8];
  log_redact_url(NULL, out, sizeof(out));
  cr_assert_str_empty(out);

  log_redact_url("", out, sizeof(out));
  cr_assert_str_empty(out);

  log_redact_url("http://example.com/very/long/path?q=1", out, sizeof(out));
  cr_assert_eq(strlen(out), sizeof(out) - 1);
  cr_assert_eq(out[sizeof(out) - 1], '\0');
  cr_assert_null(strstr(out, "q=1"));
}

Test(redact, secret_values_become_a_marker) {
  char out[32];
  log_redact_secret("synthetic-secret", out, sizeof(out));
  cr_assert_str_eq(out, "[REDACTED]");
  log_redact_secret("", out, sizeof(out));
  cr_assert_str_empty(out);
  log_redact_secret(NULL, out, sizeof(out));
  cr_assert_str_empty(out);
}
