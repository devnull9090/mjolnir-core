/*
 * MJOLNIR Mod Settings — header-only C reader for native code-mod DLLs.
 *
 * Companion to apps/launcher/src-tauri/src/mod_settings.rs and
 * mods/MJOLNIRCore/Scripts/ModSettings.lua.
 *
 * The MJOLNIR Launcher stores each mod's user configuration outside the signed
 * mod folder at:
 *
 *     <game_binaries>\ue4ss\mjolnir-settings\<ModId>.json
 *
 * with a flat JSON schema:
 *
 *     {
 *       "schema_version": 1,
 *       "values": {
 *         "preset": "custom",
 *         "custom_color": "#F5A623",
 *         "recolor_menus": true,
 *         "speed_scale": 1.5
 *       }
 *     }
 *
 * Usage in any native DLL (zero external dependencies, MSVC /W4 /WX clean):
 *
 *     #include "../include/mjolnir_mod_settings.h"
 *
 *     char path[MAX_PATH];
 *     if (mjolnir_settings_path_from_address((const void *)&my_init, "MJOLNIRFlyCam", path, sizeof path)) {
 *         MjolnirModSettings cfg;
 *         if (mjolnir_settings_load_file(&cfg, path)) {
 *             double speed = mjolnir_settings_get_number(&cfg, "base_speed", 1800.0);
 *             int lock = mjolnir_settings_get_bool(&cfg, "lock_input", 1);
 *             mjolnir_settings_free(&cfg);
 *         }
 *     }
 */

#ifndef MJOLNIR_MOD_SETTINGS_H
#define MJOLNIR_MOD_SETTINGS_H

#include <ctype.h>
#include <math.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#ifdef _WIN32
#ifndef WIN32_LEAN_AND_MEAN
#define WIN32_LEAN_AND_MEAN
#endif
#include <windows.h>
#endif

typedef enum MjolnirSettingKind {
    MJOLNIR_SETTING_STRING = 1,
    MJOLNIR_SETTING_BOOL   = 2,
    MJOLNIR_SETTING_NUMBER = 3
} MjolnirSettingKind;

typedef struct MjolnirSettingEntry {
    char *key;
    MjolnirSettingKind kind;
    char *str_val;
    int bool_val;
    double num_val;
} MjolnirSettingEntry;

typedef struct MjolnirModSettings {
    MjolnirSettingEntry *entries;
    size_t count;
    size_t capacity;
} MjolnirModSettings;

static inline void mjolnir_settings_init(MjolnirModSettings *cfg) {
    if (!cfg) return;
    cfg->entries = NULL;
    cfg->count = 0;
    cfg->capacity = 0;
}

static inline void mjolnir_settings_free(MjolnirModSettings *cfg) {
    if (!cfg) return;
    for (size_t i = 0; i < cfg->count; ++i) {
        free(cfg->entries[i].key);
        free(cfg->entries[i].str_val);
    }
    free(cfg->entries);
    cfg->entries = NULL;
    cfg->count = 0;
    cfg->capacity = 0;
}

static inline int mjolnir_settings_valid_mod_id(const char *mod_id) {
    if (!mod_id || !mod_id[0]) return 0;
    size_t n = 0;
    for (const char *p = mod_id; *p; ++p, ++n) {
        unsigned char c = (unsigned char)*p;
        if (!(isalnum(c) || c == '_' || c == '-')) return 0;
    }
    return n > 0 && n <= 64;
}

static inline char *mjolnir_settings_strdup_n(const char *src, size_t n) {
    char *dst = (char *)malloc(n + 1);
    if (!dst) return NULL;
    if (n > 0) memcpy(dst, src, n);
    dst[n] = '\0';
    return dst;
}

static inline int mjolnir_settings_push(
    MjolnirModSettings *cfg,
    const char *key,
    MjolnirSettingKind kind,
    const char *str_val,
    int bool_val,
    double num_val
) {
    if (!cfg || !key) return 0;
    for (size_t i = 0; i < cfg->count; ++i) {
        if (strcmp(cfg->entries[i].key, key) == 0) {
            free(cfg->entries[i].str_val);
            cfg->entries[i].kind = kind;
            cfg->entries[i].str_val = str_val ? mjolnir_settings_strdup_n(str_val, strlen(str_val)) : NULL;
            cfg->entries[i].bool_val = bool_val;
            cfg->entries[i].num_val = num_val;
            return (str_val == NULL || cfg->entries[i].str_val != NULL) ? 1 : 0;
        }
    }
    if (cfg->count == cfg->capacity) {
        size_t next_cap = cfg->capacity ? cfg->capacity * 2 : 16;
        MjolnirSettingEntry *grown = (MjolnirSettingEntry *)realloc(
            cfg->entries, next_cap * sizeof(MjolnirSettingEntry));
        if (!grown) return 0;
        cfg->entries = grown;
        cfg->capacity = next_cap;
    }
    char *kcopy = mjolnir_settings_strdup_n(key, strlen(key));
    char *vcopy = str_val ? mjolnir_settings_strdup_n(str_val, strlen(str_val)) : NULL;
    if (!kcopy || (str_val && !vcopy)) {
        free(kcopy);
        free(vcopy);
        return 0;
    }
    MjolnirSettingEntry *slot = &cfg->entries[cfg->count++];
    slot->key = kcopy;
    slot->kind = kind;
    slot->str_val = vcopy;
    slot->bool_val = bool_val;
    slot->num_val = num_val;
    return 1;
}

/* ── Minimal flat JSON parser (reads top-level or "values" object) ── */

static inline const char *mjolnir_json_ws(const char *p) {
    while (*p == ' ' || *p == '\t' || *p == '\r' || *p == '\n') ++p;
    return p;
}

static inline const char *mjolnir_json_parse_string(const char *p, char **out) {
    if (*p != '"') return NULL;
    ++p;
    size_t cap = 32, len = 0;
    char *buf = (char *)malloc(cap);
    if (!buf) return NULL;

    while (*p) {
        char ch = *p++;
        if (ch == '"') {
            buf[len] = '\0';
            *out = buf;
            return p;
        }
        if (ch == '\\') {
            char esc = *p++;
            if (!esc) { free(buf); return NULL; }
            switch (esc) {
                case '"':  ch = '"';  break;
                case '\\': ch = '\\'; break;
                case '/':  ch = '/';  break;
                case 'b':  ch = '\b'; break;
                case 'f':  ch = '\f'; break;
                case 'n':  ch = '\n'; break;
                case 'r':  ch = '\r'; break;
                case 't':  ch = '\t'; break;
                case 'u': {
                    unsigned int cp = 0;
                    for (int k = 0; k < 4; ++k) {
                        unsigned char h = (unsigned char)p[k];
                        if (!isxdigit(h)) { free(buf); return NULL; }
                        cp <<= 4;
                        if (h >= '0' && h <= '9') cp |= (unsigned int)(h - '0');
                        else if (h >= 'a' && h <= 'f') cp |= (unsigned int)(h - 'a' + 10);
                        else cp |= (unsigned int)(h - 'A' + 10);
                    }
                    p += 4;
                    ch = (cp < 0x80) ? (char)cp : '?';
                    break;
                }
                default:
                    free(buf);
                    return NULL;
            }
        }
        if (len + 2 > cap) {
            cap *= 2;
            char *nb = (char *)realloc(buf, cap);
            if (!nb) { free(buf); return NULL; }
            buf = nb;
        }
        buf[len++] = ch;
    }
    free(buf);
    return NULL;
}

static inline const char *mjolnir_json_skip_value(const char *p);

static inline const char *mjolnir_json_skip_container(const char *p, char open_ch, char close_ch) {
    if (*p != open_ch) return NULL;
    ++p;
    p = mjolnir_json_ws(p);
    if (*p == close_ch) return p + 1;
    for (;;) {
        if (open_ch == '{') {
            char *k = NULL;
            p = mjolnir_json_parse_string(p, &k);
            free(k);
            if (!p) return NULL;
            p = mjolnir_json_ws(p);
            if (*p != ':') return NULL;
            p = mjolnir_json_ws(p + 1);
        }
        p = mjolnir_json_skip_value(p);
        if (!p) return NULL;
        p = mjolnir_json_ws(p);
        if (*p == close_ch) return p + 1;
        if (*p != ',') return NULL;
        p = mjolnir_json_ws(p + 1);
    }
}

static inline const char *mjolnir_json_skip_value(const char *p) {
    p = mjolnir_json_ws(p);
    if (*p == '"') {
        char *tmp = NULL;
        p = mjolnir_json_parse_string(p, &tmp);
        free(tmp);
        return p;
    }
    if (*p == '{') return mjolnir_json_skip_container(p, '{', '}');
    if (*p == '[') return mjolnir_json_skip_container(p, '[', ']');
    if (strncmp(p, "true", 4) == 0) return p + 4;
    if (strncmp(p, "false", 5) == 0) return p + 5;
    if (strncmp(p, "null", 4) == 0) return p + 4;
    if (*p == '-' || isdigit((unsigned char)*p)) {
        char *end = NULL;
        (void)strtod(p, &end);
        return (end && end != p) ? end : NULL;
    }
    return NULL;
}

static inline const char *mjolnir_json_parse_flat_object(MjolnirModSettings *cfg, const char *p) {
    p = mjolnir_json_ws(p);
    if (*p != '{') return NULL;
    p = mjolnir_json_ws(p + 1);
    if (*p == '}') return p + 1;

    for (;;) {
        char *key = NULL;
        p = mjolnir_json_parse_string(p, &key);
        if (!p) return NULL;
        p = mjolnir_json_ws(p);
        if (*p != ':') { free(key); return NULL; }
        p = mjolnir_json_ws(p + 1);

        if (*p == '"') {
            char *val = NULL;
            p = mjolnir_json_parse_string(p, &val);
            if (!p) { free(key); return NULL; }
            mjolnir_settings_push(cfg, key, MJOLNIR_SETTING_STRING, val, 0, 0.0);
            free(val);
        } else if (strncmp(p, "true", 4) == 0) {
            mjolnir_settings_push(cfg, key, MJOLNIR_SETTING_BOOL, NULL, 1, 0.0);
            p += 4;
        } else if (strncmp(p, "false", 5) == 0) {
            mjolnir_settings_push(cfg, key, MJOLNIR_SETTING_BOOL, NULL, 0, 0.0);
            p += 5;
        } else if (*p == '-' || isdigit((unsigned char)*p)) {
            char *end = NULL;
            double num = strtod(p, &end);
            if (!end || end == p) { free(key); return NULL; }
            mjolnir_settings_push(cfg, key, MJOLNIR_SETTING_NUMBER, NULL, 0, num);
            p = end;
        } else {
            p = mjolnir_json_skip_value(p);
            if (!p) { free(key); return NULL; }
        }
        free(key);

        p = mjolnir_json_ws(p);
        if (*p == '}') return p + 1;
        if (*p != ',') return NULL;
        p = mjolnir_json_ws(p + 1);
    }
}

/*
 * Parse a settings JSON document into `cfg`.
 * Prefers the `"values"` child object when present; otherwise accepts flat
 * top-level key/value pairs. Returns 1 on valid JSON, 0 on error.
 */
static inline int mjolnir_settings_parse(MjolnirModSettings *cfg, const char *json) {
    mjolnir_settings_init(cfg);
    if (!cfg || !json) return 0;

    /* Skip optional UTF-8 BOM. */
    const unsigned char *u = (const unsigned char *)json;
    if (u[0] == 0xEF && u[1] == 0xBB && u[2] == 0xBF) json += 3;

    const char *p = mjolnir_json_ws(json);
    if (*p != '{') return 0;
    p = mjolnir_json_ws(p + 1);
    if (*p == '}') return 1;

    int found_values_block = 0;
    MjolnirModSettings fallback;
    mjolnir_settings_init(&fallback);

    for (;;) {
        char *key = NULL;
        p = mjolnir_json_parse_string(p, &key);
        if (!p) { mjolnir_settings_free(&fallback); mjolnir_settings_free(cfg); return 0; }
        p = mjolnir_json_ws(p);
        if (*p != ':') { free(key); mjolnir_settings_free(&fallback); mjolnir_settings_free(cfg); return 0; }
        p = mjolnir_json_ws(p + 1);

        if (strcmp(key, "values") == 0 && *p == '{') {
            p = mjolnir_json_parse_flat_object(cfg, p);
            found_values_block = 1;
        } else if (*p == '"') {
            char *val = NULL;
            p = mjolnir_json_parse_string(p, &val);
            if (p) mjolnir_settings_push(&fallback, key, MJOLNIR_SETTING_STRING, val, 0, 0.0);
            free(val);
        } else if (strncmp(p, "true", 4) == 0) {
            mjolnir_settings_push(&fallback, key, MJOLNIR_SETTING_BOOL, NULL, 1, 0.0);
            p += 4;
        } else if (strncmp(p, "false", 5) == 0) {
            mjolnir_settings_push(&fallback, key, MJOLNIR_SETTING_BOOL, NULL, 0, 0.0);
            p += 5;
        } else if (*p == '-' || isdigit((unsigned char)*p)) {
            char *end = NULL;
            double num = strtod(p, &end);
            if (!end || end == p) { p = NULL; }
            else {
                mjolnir_settings_push(&fallback, key, MJOLNIR_SETTING_NUMBER, NULL, 0, num);
                p = end;
            }
        } else {
            p = mjolnir_json_skip_value(p);
        }
        free(key);
        if (!p) { mjolnir_settings_free(&fallback); mjolnir_settings_free(cfg); return 0; }

        p = mjolnir_json_ws(p);
        if (*p == '}') {
            p = mjolnir_json_ws(p + 1);
            if (*p != '\0') { mjolnir_settings_free(&fallback); mjolnir_settings_free(cfg); return 0; }
            break;
        }
        if (*p != ',') { mjolnir_settings_free(&fallback); mjolnir_settings_free(cfg); return 0; }
        p = mjolnir_json_ws(p + 1);
    }

    if (!found_values_block) {
        *cfg = fallback;
    } else {
        mjolnir_settings_free(&fallback);
    }
    return 1;
}

static inline int mjolnir_settings_load_file(MjolnirModSettings *cfg, const char *path) {
    mjolnir_settings_init(cfg);
    if (!cfg || !path || !path[0]) return 0;
    FILE *f = fopen(path, "rb");
    if (!f) return 0;
    if (fseek(f, 0, SEEK_END) != 0) { fclose(f); return 0; }
    long size = ftell(f);
    if (size < 0 || size > 1024 * 1024) { fclose(f); return 0; }
    rewind(f);
    char *buf = (char *)malloc((size_t)size + 1);
    if (!buf) { fclose(f); return 0; }
    size_t got = fread(buf, 1, (size_t)size, f);
    fclose(f);
    buf[got] = '\0';
    int ok = mjolnir_settings_parse(cfg, buf);
    free(buf);
    return ok;
}

/* ── Typed getters ── */

static inline const MjolnirSettingEntry *mjolnir_settings_find(
    const MjolnirModSettings *cfg,
    const char *key
) {
    if (!cfg || !key) return NULL;
    for (size_t i = 0; i < cfg->count; ++i) {
        if (strcmp(cfg->entries[i].key, key) == 0) return &cfg->entries[i];
    }
    return NULL;
}

static inline const char *mjolnir_settings_get_string(
    const MjolnirModSettings *cfg,
    const char *key,
    const char *fallback
) {
    const MjolnirSettingEntry *e = mjolnir_settings_find(cfg, key);
    if (e && e->kind == MJOLNIR_SETTING_STRING && e->str_val) return e->str_val;
    return fallback;
}

static inline int mjolnir_settings_get_bool(
    const MjolnirModSettings *cfg,
    const char *key,
    int fallback
) {
    const MjolnirSettingEntry *e = mjolnir_settings_find(cfg, key);
    if (e && e->kind == MJOLNIR_SETTING_BOOL) return e->bool_val;
    return fallback;
}

static inline double mjolnir_settings_get_number(
    const MjolnirModSettings *cfg,
    const char *key,
    double fallback
) {
    const MjolnirSettingEntry *e = mjolnir_settings_find(cfg, key);
    if (e && e->kind == MJOLNIR_SETTING_NUMBER) return e->num_val;
    return fallback;
}

static inline int mjolnir_settings_hex_nibble(char c) {
    if (c >= '0' && c <= '9') return c - '0';
    if (c >= 'a' && c <= 'f') return c - 'a' + 10;
    if (c >= 'A' && c <= 'F') return c - 'A' + 10;
    return -1;
}

static inline int mjolnir_settings_get_color_rgb(
    const MjolnirModSettings *cfg,
    const char *key,
    uint8_t *r,
    uint8_t *g,
    uint8_t *b
) {
    const char *s = mjolnir_settings_get_string(cfg, key, NULL);
    if (!s) return 0;
    if (*s == '#') ++s;
    size_t n = strlen(s);
    int v[6];
    if (n == 6) {
        for (int i = 0; i < 6; ++i) {
            v[i] = mjolnir_settings_hex_nibble(s[i]);
            if (v[i] < 0) return 0;
        }
        if (r) *r = (uint8_t)((v[0] << 4) | v[1]);
        if (g) *g = (uint8_t)((v[2] << 4) | v[3]);
        if (b) *b = (uint8_t)((v[4] << 4) | v[5]);
        return 1;
    }
    if (n == 3) {
        for (int i = 0; i < 3; ++i) {
            v[i] = mjolnir_settings_hex_nibble(s[i]);
            if (v[i] < 0) return 0;
        }
        if (r) *r = (uint8_t)((v[0] << 4) | v[0]);
        if (g) *g = (uint8_t)((v[1] << 4) | v[1]);
        if (b) *b = (uint8_t)((v[2] << 4) | v[2]);
        return 1;
    }
    return 0;
}

static inline float mjolnir_settings_srgb_to_linear(uint8_t channel) {
    double c = (double)channel / 255.0;
    if (c <= 0.04045) return (float)(c / 12.92);
    return (float)pow((c + 0.055) / 1.055, 2.4);
}

static inline int mjolnir_settings_get_color_linear(
    const MjolnirModSettings *cfg,
    const char *key,
    float *r,
    float *g,
    float *b
) {
    uint8_t sr = 0, sg = 0, sb = 0;
    if (!mjolnir_settings_get_color_rgb(cfg, key, &sr, &sg, &sb)) return 0;
    if (r) *r = mjolnir_settings_srgb_to_linear(sr);
    if (g) *g = mjolnir_settings_srgb_to_linear(sg);
    if (b) *b = mjolnir_settings_srgb_to_linear(sb);
    return 1;
}

/* ── Path helpers for Windows native DLLs ── */

/*
 * Derive `<ue4ss>\mjolnir-settings\<mod_id>.json` from any path located inside
 * `<ue4ss>\Mods\<AnyMod>\...`. Works on both Steam (Win64) and Xbox (WinGDK).
 */
static inline int mjolnir_settings_path_from_dll_path(
    const char *dll_path,
    const char *mod_id,
    char *out,
    size_t out_cap
) {
    if (!dll_path || !out || out_cap == 0 || !mjolnir_settings_valid_mod_id(mod_id)) {
        return 0;
    }
    /* Case-insensitive search for "\mods\" or "/mods/". */
    const char *hit = NULL;
    for (const char *p = dll_path; *p; ++p) {
        if ((p[0] == '\\' || p[0] == '/')
            && tolower((unsigned char)p[1]) == 'm'
            && tolower((unsigned char)p[2]) == 'o'
            && tolower((unsigned char)p[3]) == 'd'
            && tolower((unsigned char)p[4]) == 's'
            && (p[5] == '\\' || p[5] == '/')) {
            hit = p;
            break;
        }
    }
    if (!hit || hit == dll_path) return 0;
    size_t root_len = (size_t)(hit - dll_path);
    int written = snprintf(out, out_cap, "%.*s\\mjolnir-settings\\%s.json",
                           (int)root_len, dll_path, mod_id);
    return written > 0 && (size_t)written < out_cap;
}

#ifdef _WIN32
/*
 * Resolve `<ue4ss>\mjolnir-settings\<mod_id>.json` from a native mod's own
 * DLL module handle (or an address inside the DLL via GetModuleHandleExA).
 */
static inline int mjolnir_settings_path_from_address(
    const void *symbol_in_dll,
    const char *mod_id,
    char *out,
    size_t out_cap
) {
    HMODULE self = NULL;
    if (!GetModuleHandleExA(
            GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
            (LPCSTR)symbol_in_dll,
            &self) || !self) {
        return 0;
    }
    char dll_path[MAX_PATH];
    DWORD n = GetModuleFileNameA(self, dll_path, (DWORD)sizeof dll_path);
    if (n == 0 || n >= sizeof dll_path) return 0;
    return mjolnir_settings_path_from_dll_path(dll_path, mod_id, out, out_cap);
}

/*
 * Resolve `<game_exe_dir>\ue4ss\mjolnir-settings\<mod_id>.json` from the host
 * game executable's location.
 */
static inline int mjolnir_settings_path_from_exe(
    const char *mod_id,
    char *out,
    size_t out_cap
) {
    if (!out || out_cap == 0 || !mjolnir_settings_valid_mod_id(mod_id)) return 0;
    char exe_path[MAX_PATH];
    DWORD n = GetModuleFileNameA(NULL, exe_path, (DWORD)sizeof exe_path);
    if (n == 0 || n >= sizeof exe_path) return 0;
    char *slash = strrchr(exe_path, '\\');
    if (!slash) slash = strrchr(exe_path, '/');
    if (!slash) return 0;
    *slash = '\0';
    int written = snprintf(out, out_cap, "%s\\ue4ss\\mjolnir-settings\\%s.json", exe_path, mod_id);
    return written > 0 && (size_t)written < out_cap;
}
#endif

#endif /* MJOLNIR_MOD_SETTINGS_H */
