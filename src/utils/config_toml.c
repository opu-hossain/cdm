// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Opu Hossain

#include "config_toml.h"

#include <ctype.h>
#include <math.h>
#include <stdlib.h>
#include <string.h>

/* tomlc17 -> cJSON ------------------------------------------------------- */

static cJSON *datum_to_json(toml_datum_t datum);

static cJSON *array_to_json(toml_datum_t datum) {
  cJSON *array = cJSON_CreateArray();
  if (!array)
    return NULL;
  for (int32_t i = 0; i < datum.u.arr.size; i++) {
    cJSON *element = datum_to_json(datum.u.arr.elem[i]);
    if (!element) {
      cJSON_Delete(array);
      return NULL;
    }
    cJSON_AddItemToArray(array, element);
  }
  return array;
}

static cJSON *table_to_json(toml_datum_t datum) {
  cJSON *object = cJSON_CreateObject();
  if (!object)
    return NULL;
  for (int32_t i = 0; i < datum.u.tab.size; i++) {
    int length = datum.u.tab.len[i];
    char *key = malloc((size_t)length + 1);
    if (!key) {
      cJSON_Delete(object);
      return NULL;
    }
    memcpy(key, datum.u.tab.key[i], (size_t)length);
    key[length] = '\0';
    cJSON *value = datum_to_json(datum.u.tab.value[i]);
    if (!value) {
      free(key);
      cJSON_Delete(object);
      return NULL;
    }
    cJSON_AddItemToObject(object, key, value);
    free(key);
  }
  return object;
}

static cJSON *timestamp_to_json(toml_datum_t datum) {
  char text[64];
  const int16_t year = datum.u.ts.year;
  const int16_t month = datum.u.ts.month;
  const int16_t day = datum.u.ts.day;
  const int16_t hour = datum.u.ts.hour;
  const int16_t minute = datum.u.ts.minute;
  const int16_t second = datum.u.ts.second;
  switch (datum.type) {
  case TOML_DATE:
    snprintf(text, sizeof(text), "%04d-%02d-%02d", year, month, day);
    break;
  case TOML_TIME:
    if (datum.u.ts.usec)
      snprintf(text, sizeof(text), "%02d:%02d:%02d.%06d", hour, minute, second,
               datum.u.ts.usec);
    else
      snprintf(text, sizeof(text), "%02d:%02d:%02d", hour, minute, second);
    break;
  case TOML_DATETIME:
    snprintf(text, sizeof(text), "%04d-%02d-%02dT%02d:%02d:%02d", year, month,
             day, hour, minute, second);
    break;
  default: {
    int offset = datum.u.ts.tz;
    char sign = '+';
    if (offset < 0) {
      sign = '-';
      offset = -offset;
    }
    snprintf(text, sizeof(text), "%04d-%02d-%02dT%02d:%02d:%02d%c%02d:%02d",
             year, month, day, hour, minute, second, sign, offset / 60,
             offset % 60);
    break;
  }
  }
  return cJSON_CreateString(text);
}

static cJSON *datum_to_json(toml_datum_t datum) {
  switch (datum.type) {
  case TOML_STRING:
    return cJSON_CreateString(datum.u.str.ptr);
  case TOML_INT64:
    return cJSON_CreateNumber((double)datum.u.int64);
  case TOML_FP64:
    return cJSON_CreateNumber(datum.u.fp64);
  case TOML_BOOLEAN:
    return cJSON_CreateBool(datum.u.boolean);
  case TOML_DATE:
  case TOML_TIME:
  case TOML_DATETIME:
  case TOML_DATETIMETZ:
    return timestamp_to_json(datum);
  case TOML_ARRAY:
    return array_to_json(datum);
  case TOML_TABLE:
    return table_to_json(datum);
  default:
    return NULL;
  }
}

cJSON *config_toml_to_json(toml_datum_t table) {
  if (table.type != TOML_TABLE)
    return NULL;
  return table_to_json(table);
}

/* cJSON -> TOML ---------------------------------------------------------- */

static bool write_string(FILE *fp, const char *value) {
  if (fputc('"', fp) == EOF)
    return false;
  for (const unsigned char *p = (const unsigned char *)value; *p; p++) {
    const char *escape = NULL;
    if (*p == '"')
      escape = "\\\"";
    else if (*p == '\\')
      escape = "\\\\";
    else if (*p == '\n')
      escape = "\\n";
    else if (*p == '\r')
      escape = "\\r";
    else if (*p == '\t')
      escape = "\\t";
    if (escape) {
      if (fputs(escape, fp) == EOF)
        return false;
    } else if (*p < 32 || fputc(*p, fp) == EOF) {
      return false;
    }
  }
  return fputc('"', fp) != EOF;
}

static bool bare_key(const char *key) {
  if (!key || !key[0])
    return false;
  for (const unsigned char *p = (const unsigned char *)key; *p; p++)
    if (!(isalnum(*p) || *p == '_' || *p == '-'))
      return false;
  return true;
}

static bool write_key(FILE *fp, const char *key) {
  if (bare_key(key))
    return fputs(key, fp) != EOF;
  return write_string(fp, key);
}

static bool write_inline(FILE *fp, const cJSON *value);

static bool write_inline_object(FILE *fp, const cJSON *object) {
  if (fputc('{', fp) == EOF)
    return false;
  bool first = true;
  const cJSON *item = NULL;
  cJSON_ArrayForEach(item, object) {
    if (cJSON_IsNull(item))
      continue;
    if (!first && fputc(',', fp) == EOF)
      return false;
    if (!first && fputc(' ', fp) == EOF)
      return false;
    first = false;
    if (!write_key(fp, item->string) || fputs(" = ", fp) == EOF ||
        !write_inline(fp, item))
      return false;
  }
  return fputc('}', fp) != EOF;
}

static bool write_inline(FILE *fp, const cJSON *value) {
  if (cJSON_IsString(value))
    return write_string(fp, value->valuestring ? value->valuestring : "");
  if (cJSON_IsBool(value))
    return fputs(cJSON_IsTrue(value) ? "true" : "false", fp) != EOF;
  if (cJSON_IsNumber(value)) {
    double number = value->valuedouble;
    if (isfinite(number) && number == floor(number) &&
        number >= -9007199254740992.0 && number <= 9007199254740992.0)
      return fprintf(fp, "%lld", (long long)number) >= 0;
    return fprintf(fp, "%.17g", number) >= 0;
  }
  if (cJSON_IsObject(value))
    return write_inline_object(fp, value);
  if (cJSON_IsArray(value)) {
    if (fputc('[', fp) == EOF)
      return false;
    bool first = true;
    const cJSON *element = NULL;
    cJSON_ArrayForEach(element, value) {
      if (cJSON_IsNull(element))
        continue;
      if (!first && fputs(", ", fp) == EOF)
        return false;
      first = false;
      if (!write_inline(fp, element))
        return false;
    }
    return fputc(']', fp) != EOF;
  }
  return true;
}

static bool array_of_tables(const cJSON *array) {
  if (!cJSON_IsArray(array) || cJSON_GetArraySize(array) == 0)
    return false;
  const cJSON *element = NULL;
  cJSON_ArrayForEach(element, array) {
    if (!cJSON_IsObject(element))
      return false;
  }
  return true;
}

static bool write_value(FILE *fp, const cJSON *value) {
  return write_inline(fp, value);
}

/** Write `path[0..depth)` followed by `leaf`, quoting each segment. */
static bool write_key_path(FILE *fp, const char *const *path, int depth,
                           const char *leaf) {
  for (int i = 0; i < depth; i++) {
    if (!write_key(fp, path[i]) || fputc('.', fp) == EOF)
      return false;
  }
  return write_key(fp, leaf);
}

static bool write_scalars(FILE *fp, const cJSON *object) {
  const cJSON *item = NULL;
  cJSON_ArrayForEach(item, object) {
    if (cJSON_IsObject(item) || array_of_tables(item) || cJSON_IsNull(item))
      continue;
    if (!write_key(fp, item->string) || fputs(" = ", fp) == EOF ||
        !write_value(fp, item) || fputc('\n', fp) == EOF)
      return false;
  }
  return true;
}

static bool write_table(FILE *fp, const cJSON *object,
                        const char *const *path, int depth) {
  if (!write_scalars(fp, object))
    return false;

  const cJSON *item = NULL;
  cJSON_ArrayForEach(item, object) {
    if (!cJSON_IsObject(item))
      continue;
    if (fputs("\n[", fp) == EOF ||
        !write_key_path(fp, path, depth, item->string) ||
        fputs("]\n", fp) == EOF)
      return false;
    const char *child[16];
    if (depth >= (int)(sizeof(child) / sizeof(child[0])))
      return false;
    memcpy(child, path, sizeof(const char *) * (size_t)depth);
    child[depth] = item->string;
    if (!write_table(fp, item, child, depth + 1))
      return false;
  }

  cJSON_ArrayForEach(item, object) {
    if (!array_of_tables(item))
      continue;
    const char *child[16];
    if (depth >= (int)(sizeof(child) / sizeof(child[0])))
      return false;
    memcpy(child, path, sizeof(const char *) * (size_t)depth);
    child[depth] = item->string;
    const cJSON *element = NULL;
    cJSON_ArrayForEach(element, item) {
      if (fputs("\n[[", fp) == EOF ||
          !write_key_path(fp, path, depth, item->string) ||
          fputs("]]\n", fp) == EOF ||
          !write_table(fp, element, child, depth + 1))
        return false;
    }
  }
  return true;
}

bool config_json_write_toml(FILE *fp, const cJSON *object) {
  if (!fp || !cJSON_IsObject(object))
    return false;
  return write_table(fp, object, NULL, 0);
}
