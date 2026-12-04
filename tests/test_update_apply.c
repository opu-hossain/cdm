// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Opu Hossain

#include "../src/platform/install_source.h"
#include "../src/platform/sha256.h"
#include "../src/update/apply.h"

#include <criterion/criterion.h>
#include <dirent.h>
#include <fcntl.h>
#include <limits.h>
#include <openssl/evp.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>

static char root[256];
static char prefix[512];
static char archive[512];

static void write_octal(char *field, size_t length, unsigned long long value) {
  snprintf(field, length, "%0*llo", (int)(length - 1), value);
}

static void write_header(FILE *file, const char *name, char type,
                         unsigned long long size) {
  unsigned char header[512] = {0};
  snprintf((char *)header, 100, "%s", name);
  write_octal((char *)header + 100, 8, type == '5' ? 0755 : 0644);
  write_octal((char *)header + 108, 8, 0);
  write_octal((char *)header + 116, 8, 0);
  write_octal((char *)header + 124, 12, size);
  write_octal((char *)header + 136, 12, 0);
  memset(header + 148, ' ', 8);
  header[156] = (unsigned char)type;
  memcpy(header + 257, "ustar", 6);
  memcpy(header + 263, "00", 2);

  unsigned long long checksum = 0;
  for (size_t i = 0; i < sizeof(header); i++)
    checksum += header[i];
  snprintf((char *)header + 148, 8, "%06llo", checksum);
  header[154] = '\0';
  header[155] = ' ';
  cr_assert_eq(fwrite(header, 1, sizeof(header), file), sizeof(header));
}

static void write_file_entry(FILE *file, const char *name, const char *data) {
  size_t size = strlen(data);
  write_header(file, name, '0', size);
  cr_assert_eq(fwrite(data, 1, size, file), size);
  size_t padding = (512 - (size % 512)) % 512;
  for (size_t i = 0; i < padding; i++)
    cr_assert_eq(fputc(0, file), 0);
}

static void write_directory_entry(FILE *file, const char *name) {
  write_header(file, name, '5', 0);
}

static void write_archive_end(FILE *file) {
  unsigned char zero[1024] = {0};
  cr_assert_eq(fwrite(zero, 1, sizeof(zero), file), sizeof(zero));
}

static void make_bundle(void) {
  snprintf(root, sizeof(root), "/tmp/cdm-apply-XXXXXX");
  cr_assert_not_null(mkdtemp(root));
  snprintf(prefix, sizeof(prefix), "%s/prefix", root);
  char path[PATH_MAX];
  snprintf(path, sizeof(path), "%s", prefix);
  cr_assert_eq(mkdir(path, 0755), 0);
  snprintf(path, sizeof(path), "%s/versions", prefix);
  cr_assert_eq(mkdir(path, 0755), 0);
  snprintf(path, sizeof(path), "%s/versions/0.3.1", prefix);
  cr_assert_eq(mkdir(path, 0755), 0);
  snprintf(path, sizeof(path), "%s/versions/0.3.1/bin", prefix);
  cr_assert_eq(mkdir(path, 0755), 0);
  snprintf(path, sizeof(path), "%s/versions/0.3.1/bin/cdm", prefix);
  FILE *file = fopen(path, "w");
  cr_assert_not_null(file);
  fputs("old binary\n", file);
  fclose(file);
  snprintf(path, sizeof(path), "%s/current", prefix);
  cr_assert_eq(symlink("versions/0.3.1", path), 0);

  snprintf(archive, sizeof(archive), "%s/update.tar", root);
  file = fopen(archive, "wb");
  cr_assert_not_null(file);
  write_directory_entry(file, "cdm-0.4.0/");
  write_directory_entry(file, "cdm-0.4.0/bin/");
  write_file_entry(file, "cdm-0.4.0/bin/cdm", "new binary\n");
  write_directory_entry(file, "cdm-0.4.0/share/");
  write_file_entry(file, "cdm-0.4.0/share/readme.txt", "notes\n");
  write_archive_end(file);
  fclose(file);
}

static void remove_tree(const char *path) {
  struct stat info;
  if (lstat(path, &info) != 0)
    return;
  if (!S_ISDIR(info.st_mode)) {
    unlink(path);
    return;
  }
  DIR *directory = opendir(path);
  if (directory) {
    struct dirent *entry;
    while ((entry = readdir(directory)) != NULL) {
      if (strcmp(entry->d_name, ".") == 0 ||
          strcmp(entry->d_name, "..") == 0)
        continue;
      char child[PATH_MAX];
      snprintf(child, sizeof(child), "%s/%s", path, entry->d_name);
      remove_tree(child);
    }
    closedir(directory);
  }
  rmdir(path);
}

static void setup(void) { make_bundle(); }

static void teardown(void) { remove_tree(root); }

TestSuite(update_apply, .init = setup, .fini = teardown);

static void read_link(char *out, size_t out_size) {
  char path[PATH_MAX];
  snprintf(path, sizeof(path), "%s/current", prefix);
  ssize_t length = readlink(path, out, out_size - 1);
  cr_assert_gt(length, 0);
  out[length] = '\0';
}

Test(update_apply, verifies_and_activates_then_rolls_back) {
  char digest[CDM_UPDATE_SHA256_HEX_SIZE];
  unsigned long long size = 0;
  cr_assert(cdm_update_sha256_file(archive, digest, &size, NULL, 0));

  char error[256] = {0};
  CdmUpdateApplyStatus status = cdm_update_apply_archive(
      archive, prefix, "0.4.0", size, digest, "", error, sizeof(error));
  cr_assert_eq(status, CDM_UPDATE_APPLY_OK, "apply failed: %s", error);

  char link[PATH_MAX];
  read_link(link, sizeof(link));
  cr_assert_str_eq(link, "versions/0.4.0");

  char path[PATH_MAX];
  snprintf(path, sizeof(path), "%s/versions/0.4.0/bin/cdm", prefix);
  FILE *file = fopen(path, "r");
  cr_assert_not_null(file);
  char content[64] = {0};
  fgets(content, sizeof(content), file);
  fclose(file);
  cr_assert_str_eq(content, "new binary\n");

  /* The previous version directory is retained for rollback. */
  snprintf(path, sizeof(path), "%s/versions/0.3.1/bin/cdm", prefix);
  cr_assert_eq(access(path, F_OK), 0);

  char restored[CDM_UPDATE_APPLY_VERSION_MAX];
  cr_assert(cdm_update_rollback_archive(prefix, restored, sizeof(restored),
                                        NULL, 0));
  cr_assert_str_eq(restored, "0.3.1");
  read_link(link, sizeof(link));
  cr_assert_str_eq(link, "versions/0.3.1");
}

Test(update_apply, modified_asset_is_rejected_and_current_is_kept) {
  char digest[CDM_UPDATE_SHA256_HEX_SIZE];
  unsigned long long size = 0;
  cr_assert(cdm_update_sha256_file(archive, digest, &size, NULL, 0));

  FILE *file = fopen(archive, "ab");
  cr_assert_not_null(file);
  fputc('x', file);
  fclose(file);

  char error[256] = {0};
  CdmUpdateApplyStatus status = cdm_update_apply_archive(
      archive, prefix, "0.4.0", size, digest, "", error, sizeof(error));
  cr_assert_eq(status, CDM_UPDATE_APPLY_VERIFY_FAILED);
  cr_assert_neq(error[0], '\0');

  char link[PATH_MAX];
  read_link(link, sizeof(link));
  cr_assert_str_eq(link, "versions/0.3.1");
  char target[PATH_MAX];
  snprintf(target, sizeof(target), "%s/versions/0.4.0", prefix);
  cr_assert_neq(access(target, F_OK), 0);
}

Test(update_apply, failed_swap_leaves_the_old_version_runnable) {
  char digest[CDM_UPDATE_SHA256_HEX_SIZE];
  unsigned long long size = 0;
  cr_assert(cdm_update_sha256_file(archive, digest, &size, NULL, 0));

  setenv("CDM_UPDATE_FAILPOINT", "before-swap", 1);
  char error[256] = {0};
  CdmUpdateApplyStatus status = cdm_update_apply_archive(
      archive, prefix, "0.4.0", size, digest, "", error, sizeof(error));
  unsetenv("CDM_UPDATE_FAILPOINT");
  cr_assert_eq(status, CDM_UPDATE_APPLY_ERROR);

  char link[PATH_MAX];
  read_link(link, sizeof(link));
  cr_assert_str_eq(link, "versions/0.3.1");
}

Test(update_apply, path_traversal_and_links_are_rejected) {
  char bad[PATH_MAX];
  snprintf(bad, sizeof(bad), "%s/bad.tar", root);
  FILE *file = fopen(bad, "wb");
  cr_assert_not_null(file);
  write_file_entry(file, "../escape", "x");
  write_archive_end(file);
  fclose(file);

  char destination[PATH_MAX];
  snprintf(destination, sizeof(destination), "%s/staging", root);
  cr_assert_eq(mkdir(destination, 0700), 0);
  char error[256] = {0};
  cr_assert_not(cdm_update_extract_archive(bad, destination, "0.4.0", error,
                                           sizeof(error)));
  cr_assert_neq(error[0], '\0');

  file = fopen(bad, "wb");
  cr_assert_not_null(file);
  write_header(file, "bin/cdm", '2', 0);
  write_archive_end(file);
  fclose(file);
  cr_assert_not(cdm_update_extract_archive(bad, destination, "0.4.0", error,
                                           sizeof(error)));
  char escaped[PATH_MAX];
  snprintf(escaped, sizeof(escaped), "%s/escape", root);
  cr_assert_neq(access(escaped, F_OK), 0);
}

Test(update_apply, policy_refuses_package_managed_installs) {
  char error[256] = {0};
  cr_assert_not(cdm_update_apply_allowed(CDM_INSTALL_SOURCE_DEB, error,
                                         sizeof(error)));
  cr_assert(strstr(error, "apt") != NULL);
  cr_assert_not(cdm_update_apply_allowed(CDM_INSTALL_SOURCE_SOURCE, error,
                                         sizeof(error)));
  cr_assert(cdm_update_apply_allowed(CDM_INSTALL_SOURCE_PORTABLE, error,
                                     sizeof(error)));
  cr_assert(cdm_update_apply_allowed(CDM_INSTALL_SOURCE_APPIMAGE, error,
                                     sizeof(error)));
}

Test(update_apply, finds_the_versioned_install_root) {
  char executable[PATH_MAX];
  snprintf(executable, sizeof(executable), "%s/versions/0.3.1/bin/cdm",
           prefix);
  char found[PATH_MAX];
  cr_assert(cdm_update_find_install_root(executable, found, sizeof(found)));
  cr_assert_str_eq(found, prefix);
}

Test(update_apply, unsigned_assets_pass_and_a_signature_without_a_key_fails) {
  unsigned char digest[32] = {0};
  char error[256] = {0};
  cr_assert(cdm_update_verify_signature(digest, "", error, sizeof(error)));
  cr_assert_not(
      cdm_update_verify_signature(digest, "AAAA", error, sizeof(error)));
  cr_assert_neq(error[0], '\0');
}

#if OPENSSL_VERSION_NUMBER >= 0x10101000L
Test(update_apply, verifies_a_valid_ed25519_signature) {
  unsigned char digest[32];
  for (size_t i = 0; i < sizeof(digest); i++)
    digest[i] = (unsigned char)i;

  EVP_PKEY_CTX *context = EVP_PKEY_CTX_new_id(EVP_PKEY_ED25519, NULL);
  cr_assert_not_null(context);
  cr_assert_eq(EVP_PKEY_keygen_init(context), 1);
  EVP_PKEY *key = NULL;
  cr_assert_eq(EVP_PKEY_keygen(context, &key), 1);
  EVP_PKEY_CTX_free(context);
  cr_assert_not_null(key);

  unsigned char public_key[32];
  size_t public_length = sizeof(public_key);
  cr_assert_eq(EVP_PKEY_get_raw_public_key(key, public_key, &public_length), 1);
  cr_assert_eq(public_length, sizeof(public_key));

  EVP_MD_CTX *signing = EVP_MD_CTX_new();
  cr_assert_not_null(signing);
  cr_assert_eq(EVP_DigestSignInit(signing, NULL, NULL, NULL, key), 1);
  unsigned char signature[64];
  size_t signature_length = sizeof(signature);
  cr_assert_eq(EVP_DigestSign(signing, signature, &signature_length, digest,
                              sizeof(digest)),
               1);
  EVP_MD_CTX_free(signing);
  cr_assert_eq(signature_length, sizeof(signature));

  char key_hex[65];
  for (size_t i = 0; i < sizeof(public_key); i++)
    snprintf(key_hex + i * 2, 3, "%02x", public_key[i]);
  unsigned char encoded[128];
  int encoded_length =
      EVP_EncodeBlock(encoded, signature, (int)signature_length);
  cr_assert_gt(encoded_length, 0);
  encoded[encoded_length] = '\0';

  char error[256] = {0};
  cr_assert(cdm_update_verify_signature_with_key(
      key_hex, digest, (const char *)encoded, error, sizeof(error)));

  encoded[0] = encoded[0] == 'A' ? 'B' : 'A';
  cr_assert_not(cdm_update_verify_signature_with_key(
      key_hex, digest, (const char *)encoded, error, sizeof(error)));

  EVP_PKEY_free(key);
}
#endif
