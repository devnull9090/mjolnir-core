/* The Lobby DLL stays loaded for the life of the game. Arm one overlapped
   directory read before asking the launcher to verify content. Nothing here
   enumerates files or hashes on the game thread. A lost batch invalidates
   approval, and a failed watcher cannot report a clean game. */
#ifndef MJOLNIR_CONTENT_WATCH_H
#define MJOLNIR_CONTENT_WATCH_H

#include <stddef.h>

typedef struct {
    HANDLE directory;
    OVERLAPPED read;
    DWORD buffer[8192];
    unsigned generation;
    int failed;
} ContentWatch;

static int content_relevant(const wchar_t *relative, DWORD action) {
    const wchar_t *file = wcsrchr(relative, L'\\');
    file = file ? file + 1 : relative;
    /* A whole folder can be moved in a single operation. */
    const wchar_t *ext = wcsrchr(file, L'.');
    if (_wcsnicmp(relative, L"Content\\Paks\\", 13) == 0 || !_wcsicmp(relative, L"Content\\Paks"))
        return 1;
    if (_wcsnicmp(relative, L"Binaries\\", 9) != 0) return 0;
    /* Writes also generate a last-write event for the parent directory.
       A directory arriving or leaving matters, a log touching its parent does not. */
    if (!ext) return action != FILE_ACTION_MODIFIED;
    if (!_wcsicmp(file, L"enabled.txt") || !_wcsicmp(file, L"mods.txt") ||
        !_wcsicmp(file, L"mod.json")) return 1;
    if (!_wcsicmp(ext, L".dll") || !_wcsicmp(ext, L".exe") || !_wcsicmp(ext, L".lua") ||
        !_wcsicmp(ext, L".luac") || !_wcsicmp(ext, L".mglo")) return 1;
    /* Map data files live outside Paks. Ignore logs, update_check.json,
       lobby messages, player settings and other constantly written data. */
    for (const wchar_t *p = relative; (p = wcschr(p, L'\\')) != NULL; ++p)
        if (!_wcsnicmp(p, L"\\MJOLNIRMaps\\", 13)) return 1;
    return 0;
}

static int content_batch(ContentWatch *watch, DWORD bytes) {
    if (!bytes || bytes > sizeof watch->buffer) return 1;
    const BYTE *data = (const BYTE *)watch->buffer;
    const size_t prefix = offsetof(FILE_NOTIFY_INFORMATION, FileName);
    while (bytes >= prefix) {
        const FILE_NOTIFY_INFORMATION *row = (const FILE_NOTIFY_INFORMATION *)data;
        wchar_t path[1024];
        DWORD len = row->FileNameLength;
        if (len % sizeof(wchar_t) || len >= sizeof path || len > bytes - prefix) return 1;
        memcpy(path, row->FileName, len);
        path[len / sizeof(wchar_t)] = 0;
        if (content_relevant(path, row->Action)) return 1;
        DWORD next = row->NextEntryOffset;
        if (!next) return 0;
        if (next < prefix + len || next >= bytes || next % sizeof(DWORD)) return 1;
        bytes -= next;
        data += next;
    }
    return 1;
}

static int content_arm(ContentWatch *watch) {
    memset(&watch->read, 0, sizeof watch->read);
    return ReadDirectoryChangesW(watch->directory, watch->buffer, (DWORD)sizeof watch->buffer, TRUE,
        FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_DIR_NAME |
        FILE_NOTIFY_CHANGE_SIZE | FILE_NOTIFY_CHANGE_LAST_WRITE,
        NULL, &watch->read, NULL) != 0;
}

static int content_open(ContentWatch *watch, const wchar_t *root) {
    watch->directory = CreateFileW(root, FILE_LIST_DIRECTORY,
        FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, NULL, OPEN_EXISTING,
        FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OVERLAPPED, NULL);
    if (watch->directory == INVALID_HANDLE_VALUE) return 0;
    if (content_arm(watch)) return 1;
    CloseHandle(watch->directory);
    watch->directory = NULL;
    return 0;
}

static int content_poll(ContentWatch *watch) {
    if (watch->failed) return 0;
    DWORD bytes = 0;
    if (!GetOverlappedResult(watch->directory, &watch->read, &bytes, FALSE)) {
        DWORD problem = GetLastError();
        if (problem == ERROR_IO_INCOMPLETE) return 1;
        if (problem != ERROR_NOTIFY_ENUM_DIR) {
            watch->failed = 1;
            return 0;
        }
        bytes = 0;
    }
    if (content_batch(watch, bytes)) ++watch->generation;
    if (!content_arm(watch)) watch->failed = 1;
    return !watch->failed;
}

static int content_start(ContentWatch *watch) {
    wchar_t root[1024];
    DWORD capacity = (DWORD)(sizeof root / sizeof *root);
    DWORD count = GetModuleFileNameW(NULL, root, capacity);
    if (!count || count >= capacity) return 0;
    /* Meteorite\Binaries\Win64 (or WinGDK)\HaloCampaignEvolved.exe */
    for (int i = 0; i < 3; ++i) {
        wchar_t *end = wcsrchr(root, L'\\');
        if (!end) return 0;
        *end = 0;
    }
    return content_open(watch, root);
}

#endif
