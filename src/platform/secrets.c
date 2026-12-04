// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Opu Hossain

#include "secrets.h"

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#ifdef _WIN32
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <wincred.h>
#include <wchar.h>
#elif defined(__APPLE__)
#include <CoreFoundation/CoreFoundation.h>
#include <Security/Security.h>
#elif defined(CDM_HAVE_LIBSECRET)
#include <libsecret/secret.h>
#endif

#define CDM_SECRET_SERVICE "cdm"
#define CDM_KEYRING_ENV_DISABLE "CDM_DISABLE_KEYRING"
#define CDM_KEYRING_ENV_PROXY "CDM_PROXY_PASSWORD"
#define CDM_KEYRING_ENV_SCANNER "CDM_SCANNER_ARGS"

const char *cdm_secret_env_fallback(const char *account) {
  if (!account)
    return NULL;
  if (strcmp(account, CDM_SECRET_PROXY_PASSWORD) == 0)
    return getenv(CDM_KEYRING_ENV_PROXY);
  if (strcmp(account, CDM_SECRET_SCANNER_ARGS) == 0)
    return getenv(CDM_KEYRING_ENV_SCANNER);
  return NULL;
}

#if defined(_WIN32)

static bool keyring_disabled(void) {
  const char *value = getenv(CDM_KEYRING_ENV_DISABLE);
  return value && value[0] != '\0' && strcmp(value, "0") != 0;
}

bool cdm_secret_available(void) { return !keyring_disabled(); }

static wchar_t *wide_target(const char *account) {
  if (!account || !account[0])
    return NULL;
  char name[256];
  snprintf(name, sizeof(name), "%s:%s", CDM_SECRET_SERVICE, account);
  int length = MultiByteToWideChar(CP_UTF8, 0, name, -1, NULL, 0);
  if (length <= 0)
    return NULL;
  wchar_t *wide = calloc((size_t)length, sizeof(wchar_t));
  if (!wide)
    return NULL;
  if (MultiByteToWideChar(CP_UTF8, 0, name, -1, wide, length) <= 0) {
    free(wide);
    return NULL;
  }
  return wide;
}

int cdm_secret_store(const char *account, const char *value) {
  if (!cdm_secret_available() || !account || !account[0])
    return -1;
  if (!value || !value[0])
    return cdm_secret_erase(account);
  wchar_t *target = wide_target(account);
  if (!target)
    return -1;
  CREDENTIALW credential = {0};
  credential.Type = CRED_TYPE_GENERIC;
  credential.TargetName = target;
  credential.UserName = L"cdm";
  credential.Persist = CRED_PERSIST_LOCAL_MACHINE;
  credential.CredentialBlobSize = (DWORD)strlen(value);
  credential.CredentialBlob = (LPBYTE)value;
  BOOL ok = CredWriteW(&credential, 0);
  free(target);
  return ok ? 0 : -1;
}

int cdm_secret_load(const char *account, char *out, size_t out_size) {
  if (!out || out_size == 0)
    return -1;
  out[0] = '\0';
  if (!cdm_secret_available() || !account || !account[0])
    return -1;
  wchar_t *target = wide_target(account);
  if (!target)
    return -1;
  PCREDENTIALW credential = NULL;
  BOOL ok = CredReadW(target, CRED_TYPE_GENERIC, 0, &credential);
  free(target);
  if (!ok)
    return GetLastError() == ERROR_NOT_FOUND ? 1 : -1;
  /* CredWrite stored the UTF-8 bytes verbatim. */
  size_t bytes = credential->CredentialBlobSize;
  bool fits = bytes < out_size;
  if (fits && bytes)
    memcpy(out, credential->CredentialBlob, bytes);
  out[fits ? bytes : 0] = '\0';
  CredFree(credential);
  return fits ? 0 : -1;
}

int cdm_secret_erase(const char *account) {
  if (!cdm_secret_available() || !account || !account[0])
    return -1;
  wchar_t *target = wide_target(account);
  if (!target)
    return -1;
  BOOL ok = CredDeleteW(target, CRED_TYPE_GENERIC, 0);
  DWORD error = GetLastError();
  free(target);
  return ok || error == ERROR_NOT_FOUND ? 0 : -1;
}

#elif defined(__APPLE__)

static bool keyring_disabled(void) {
  const char *value = getenv(CDM_KEYRING_ENV_DISABLE);
  return value && value[0] != '\0' && strcmp(value, "0") != 0;
}

bool cdm_secret_available(void) { return !keyring_disabled(); }

static CFStringRef make_string(const char *value) {
  if (!value)
    return NULL;
  return CFStringCreateWithCString(kCFAllocatorDefault, value,
                                   kCFStringEncodingUTF8);
}

static CFMutableDictionaryRef query_for(const char *account) {
  if (!account || !account[0])
    return NULL;
  CFStringRef service = make_string(CDM_SECRET_SERVICE);
  CFStringRef name = make_string(account);
  if (!service || !name) {
    if (service)
      CFRelease(service);
    if (name)
      CFRelease(name);
    return NULL;
  }
  CFMutableDictionaryRef query = CFDictionaryCreateMutable(
      kCFAllocatorDefault, 0, &kCFTypeDictionaryKeyCallBacks,
      &kCFTypeDictionaryValueCallBacks);
  if (query) {
    CFDictionarySetValue(query, kSecClass, kSecClassGenericPassword);
    CFDictionarySetValue(query, kSecAttrService, service);
    CFDictionarySetValue(query, kSecAttrAccount, name);
  }
  CFRelease(service);
  CFRelease(name);
  return query;
}

int cdm_secret_store(const char *account, const char *value) {
  if (!cdm_secret_available() || !account || !account[0])
    return -1;
  if (!value || !value[0])
    return cdm_secret_erase(account);
  CFMutableDictionaryRef query = query_for(account);
  CFDataRef data = CFDataCreate(kCFAllocatorDefault,
                                (const UInt8 *)value, (CFIndex)strlen(value));
  if (!query || !data) {
    if (query)
      CFRelease(query);
    if (data)
      CFRelease(data);
    return -1;
  }
  CFDictionarySetValue(query, kSecValueData, data);
  OSStatus status = SecItemAdd(query, NULL);
  if (status == errSecDuplicateItem) {
    CFMutableDictionaryRef attributes = CFDictionaryCreateMutable(
        kCFAllocatorDefault, 0, &kCFTypeDictionaryKeyCallBacks,
        &kCFTypeDictionaryValueCallBacks);
    if (attributes) {
      CFDictionarySetValue(attributes, kSecValueData, data);
      status = SecItemUpdate(query, attributes);
      CFRelease(attributes);
    }
  }
  CFRelease(data);
  CFRelease(query);
  return status == errSecSuccess ? 0 : -1;
}

int cdm_secret_load(const char *account, char *out, size_t out_size) {
  if (!out || out_size == 0)
    return -1;
  out[0] = '\0';
  if (!cdm_secret_available() || !account || !account[0])
    return -1;
  CFMutableDictionaryRef query = query_for(account);
  if (!query)
    return -1;
  CFDictionarySetValue(query, kSecReturnData, kCFBooleanTrue);
  CFDictionarySetValue(query, kSecMatchLimit, kSecMatchLimitOne);
  CFTypeRef result = NULL;
  OSStatus status = SecItemCopyMatching(query, &result);
  CFRelease(query);
  if (status == errSecItemNotFound)
    return 1;
  if (status != errSecSuccess || !result)
    return -1;
  CFDataRef data = (CFDataRef)result;
  CFIndex length = CFDataGetLength(data);
  bool fits = length >= 0 && (size_t)length < out_size;
  if (fits) {
    memcpy(out, CFDataGetBytePtr(data), (size_t)length);
    out[length] = '\0';
  }
  CFRelease(result);
  return fits ? 0 : -1;
}

int cdm_secret_erase(const char *account) {
  if (!cdm_secret_available() || !account || !account[0])
    return -1;
  CFMutableDictionaryRef query = query_for(account);
  if (!query)
    return -1;
  OSStatus status = SecItemDelete(query);
  CFRelease(query);
  return status == errSecSuccess || status == errSecItemNotFound ? 0 : -1;
}

#elif defined(CDM_HAVE_LIBSECRET)

static const SecretSchema k_cdm_secret_schema = {
    .name = "org.cdm.Settings",
    .flags = SECRET_SCHEMA_NONE,
    .attributes = {{"account", SECRET_SCHEMA_ATTRIBUTE_STRING}, {NULL, 0}},
};

static bool keyring_disabled(void) {
  const char *value = getenv(CDM_KEYRING_ENV_DISABLE);
  return value && value[0] != '\0' && strcmp(value, "0") != 0;
}

bool cdm_secret_available(void) {
  if (keyring_disabled())
    return false;
  const char *bus = getenv("DBUS_SESSION_BUS_ADDRESS");
  return bus && bus[0] != '\0';
}

int cdm_secret_store(const char *account, const char *value) {
  if (!cdm_secret_available() || !account || !account[0])
    return -1;
  if (!value || !value[0])
    return cdm_secret_erase(account);
  GError *error = NULL;
  gboolean ok = secret_password_store_sync(
      &k_cdm_secret_schema, SECRET_COLLECTION_DEFAULT, "cdm settings", value,
      NULL, &error, "account", account, NULL);
  if (error)
    g_error_free(error);
  return ok ? 0 : -1;
}

int cdm_secret_load(const char *account, char *out, size_t out_size) {
  if (!out || out_size == 0)
    return -1;
  out[0] = '\0';
  if (!cdm_secret_available() || !account || !account[0])
    return -1;
  GError *error = NULL;
  gchar *stored = secret_password_lookup_sync(
      &k_cdm_secret_schema, NULL, &error, "account", account, NULL);
  if (error) {
    g_error_free(error);
    return -1;
  }
  if (!stored)
    return 1;
  size_t length = strlen(stored);
  bool fits = length < out_size;
  if (fits && length)
    memcpy(out, stored, length);
  out[fits ? length : 0] = '\0';
  secret_password_free(stored);
  return fits ? 0 : -1;
}

int cdm_secret_erase(const char *account) {
  if (!cdm_secret_available() || !account || !account[0])
    return -1;
  GError *error = NULL;
  gboolean ok = secret_password_clear_sync(&k_cdm_secret_schema, NULL, &error,
                                           "account", account, NULL);
  if (error)
    g_error_free(error);
  return ok ? 0 : -1;
}

#else

bool cdm_secret_available(void) { return false; }
int cdm_secret_store(const char *account, const char *value) {
  (void)account;
  (void)value;
  return -1;
}
int cdm_secret_load(const char *account, char *out, size_t out_size) {
  (void)account;
  if (out && out_size)
    out[0] = '\0';
  return -1;
}
int cdm_secret_erase(const char *account) {
  (void)account;
  return -1;
}

#endif
