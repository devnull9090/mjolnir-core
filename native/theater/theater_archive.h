#pragma once
#include <io.h>
#include "theater_core.h"

/* Linked from crates/mjolnir-film. The borrowed file is rewound in Rust
   and must be closed by the caller after decoding. */
extern size_t mjolnir_film_decode(void *handle, uint8_t *dest, size_t capacity, int first_only);
extern int mjolnir_film_prepare_share(uint8_t *dest, size_t length);
/* The match's settings beside a film (crates/mjolnir-film/src/stamp.rs). */
extern int mjolnir_film_write_stamp(const char *film, const char *line);
extern int mjolnir_film_runtime(const char *film, char *out, size_t cap);
extern size_t mjolnir_film_stamp_trailer(const char *film, uint8_t *out, size_t cap);

static size_t read_film_archive(FILE *file, uint8_t *dest, size_t capacity, int first_only) {
    intptr_t handle = _get_osfhandle(_fileno(file));
    if (handle == -1) return 0;
    return mjolnir_film_decode((void *)handle, dest, capacity, first_only);
}

/* Validate the block directory and first block before allocating for a
   complete stream. Only explicit playback and sharing need the full BLF. */
static uint8_t *unpack_film_archive(FILE *file, const char *name, uint64_t *length) {
    uint8_t prefix[4];
    size_t total = read_film_archive(file, prefix, sizeof(prefix), 1);
    if (total < MJOLNIR_CU5_FILM_HEADER_BYTES) return NULL;
    uint8_t *raw = (uint8_t *)malloc(total);
    MjolnirFilmHeaderInfo info;
    if (!raw || read_film_archive(file, raw, total, 0) != total ||
        !mjolnir_theater_parse_film_header(raw, total, name, &info)) {
        free(raw);
        return NULL;
    }
    *length = (uint64_t)total;
    return raw;
}

/* The simulation needs a named raw .film. Always create a new file outside
   the indexed directories. Keep all user-facing paths on the original. */
static int stage_film_archive(const char *source, char staged[MAX_PATH]) {
    char folder[MAX_PATH];
    DWORD len = GetTempPathA(MAX_PATH, folder);
    if (!len || len >= MAX_PATH) return 0;
    FILE *file = fopen(source, "rb");
    if (!file) return 0;
    uint64_t bytes = 0;
    uint8_t *raw = unpack_film_archive(file, source, &bytes);
    fclose(file);
    if (!raw) return 0;

    char path[MAX_PATH];
    static volatile LONG serial = 0;
    int n = snprintf(path, sizeof(path), "%sMJOLNIR-%lu-%llu-%ld.film", folder,
                     GetCurrentProcessId(), GetTickCount64(), InterlockedIncrement(&serial));
    int ok = 0;
    if (n > 0 && n < 256) { /* room for NUL in the engine's path field */
        HANDLE out = CreateFileA(path, GENERIC_WRITE, 0, NULL, CREATE_NEW, FILE_ATTRIBUTE_TEMPORARY, NULL);
        if (out != INVALID_HANDLE_VALUE) {
            DWORD written = 0;
            ok = WriteFile(out, raw, (DWORD)bytes, &written, NULL) && written == bytes;
            if (!CloseHandle(out)) ok = 0;
            if (ok) memcpy(staged, path, (size_t)n + 1);
            else DeleteFileA(path);
        }
    }
    free(raw);
    return ok;
}
