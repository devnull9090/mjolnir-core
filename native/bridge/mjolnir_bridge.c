/* MJOLNIR Bridge's named pipe (mods/MJOLNIRBridge/Scripts/main.lua).
 *
 * The bridge used to be files only: a tool wrote request.txt, the mod polled
 * it every 100 ms and wrote response.txt, which the tool polled in turn. That
 * is two disk round trips and a poll on each side per call, one caller at a
 * time, and on a PC with Windows Defender's real-time scan every read of a
 * file just rewritten waits for the scan.
 *
 * This DLL serves \\.\pipe\mjolnir-bridge-<pid> on a thread of its own. A
 * client connects, writes one message in the bridge's wire format and reads
 * one back. The thread keeps the request until Lua takes it
 * (mjolnir_bridge_take, from the bridge's async loop), and writes back what
 * Lua hands it (mjolnir_bridge_reply, from the game thread). Lua never waits
 * on the pipe and the pipe never waits on Lua's thread.
 *
 * The pipe is local only (PIPE_REJECT_REMOTE_CLIENTS) and keeps the default
 * security: the user running the game may write to it, other users may not.
 * One client is served at a time; one connecting meanwhile waits its turn on
 * the next instance, and any after that get ERROR_PIPE_BUSY, which clients
 * wait out.
 *
 * The module pins itself: the server thread runs its code for the life of the
 * process, and a UE4SS mod reload closes the Lua state that loaded it.
 */
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "../lobby/lua_channel.h"

#pragma comment(lib, "user32.lib")
#pragma comment(lib, "gdi32.lib")

#define REQUEST_CAP (8u << 20)      /* a request bigger than this is refused */
#define READ_WAIT_MS 5000           /* a client that connects and sends nothing */
#define WRITE_WAIT_MS 5000
#define REPLY_WAIT_MS (10 * 60 * 1000)
#define INSTANCES 4                 /* the one being served and the next */

static SRWLOCK lock = SRWLOCK_INIT;
static char *request;               /* the request waiting for Lua, or NULL */
static size_t request_length;
static LONG request_serial;         /* the client being served now */
static char *reply;                 /* Lua's answer to request_serial */
static size_t reply_length;
static HANDLE reply_event;
static char pipe_name[64];
static INIT_ONCE started = INIT_ONCE_STATIC_INIT;
static int listening;

/* Whether `n` bytes of `buf` hold a whole message: the header lines, "--",
   then "bytes" bytes of body. Sets *total to the message's length. */
static int message_complete(const char *buf, size_t n, size_t *total) {
    const char *end = buf + n;
    const char *sep = NULL;
    for (const char *p = buf; p + 4 <= end; p++)
        if (p[0] == '\n' && p[1] == '-' && p[2] == '-' && p[3] == '\n') {
            sep = p;
            break;
        }
    if (!sep) return 0;
    size_t want = 0;
    for (const char *p = buf; p < sep; p++) {
        if (p == buf || p[-1] == '\n') {
            if ((size_t)(sep - p) > 6 && memcmp(p, "bytes ", 6) == 0) want = (size_t)_strtoui64(p + 6, NULL, 10);
        }
    }
    size_t head = (size_t)(sep - buf) + 4;
    if (want > REQUEST_CAP) return -1;
    *total = head + want;
    return n >= head + want;
}

/* One overlapped read or write that gives up after `wait_ms`. */
static int pipe_io(HANDLE pipe, int writing, void *data, DWORD size, DWORD *done, DWORD wait_ms) {
    OVERLAPPED ov;
    memset(&ov, 0, sizeof ov);
    ov.hEvent = CreateEventW(NULL, TRUE, FALSE, NULL);
    if (!ov.hEvent) return 0;
    BOOL ok = writing ? WriteFile(pipe, data, size, done, &ov) : ReadFile(pipe, data, size, done, &ov);
    if (!ok && GetLastError() == ERROR_IO_PENDING) {
        if (WaitForSingleObject(ov.hEvent, wait_ms) != WAIT_OBJECT_0) {
            CancelIoEx(pipe, &ov);
            GetOverlappedResult(pipe, &ov, done, TRUE);
            CloseHandle(ov.hEvent);
            return 0;
        }
        ok = GetOverlappedResult(pipe, &ov, done, FALSE);
    }
    CloseHandle(ov.hEvent);
    return ok != FALSE;
}

/* Whether the client is still there (it closes the pipe when it gives up). */
static int client_alive(HANDLE pipe) {
    DWORD available = 0;
    return PeekNamedPipe(pipe, NULL, 0, NULL, &available, NULL) != FALSE;
}

static void serve_client(HANDLE pipe) {
    size_t cap = 65536, n = 0, total = 0;
    char *buf = (char *)malloc(cap);
    if (!buf) return;
    int complete = 0;
    while (!complete) {
        if (n == cap) {
            if (cap >= REQUEST_CAP + 4096) break;
            char *bigger = (char *)realloc(buf, cap * 2);
            if (!bigger) break;
            buf = bigger;
            cap *= 2;
        }
        DWORD got = 0;
        if (!pipe_io(pipe, 0, buf + n, (DWORD)(cap - n), &got, READ_WAIT_MS) || !got) break;
        n += got;
        complete = message_complete(buf, n, &total);
        if (complete < 0) break;
    }
    if (complete != 1) {
        free(buf);
        return;
    }

    /* Hand it to Lua: a new serial, so a late reply to an earlier client is
       never sent to this one. */
    AcquireSRWLockExclusive(&lock);
    LONG serial = ++request_serial;
    free(request);
    request = buf;
    request_length = total;
    free(reply);
    reply = NULL;
    ReleaseSRWLockExclusive(&lock);

    char *answer = NULL;
    size_t answer_length = 0;
    ULONGLONG deadline = GetTickCount64() + REPLY_WAIT_MS;
    while (!answer && GetTickCount64() < deadline) {
        WaitForSingleObject(reply_event, 250);
        AcquireSRWLockExclusive(&lock);
        if (reply && request_serial == serial) {
            answer = reply;
            answer_length = reply_length;
            reply = NULL;
        }
        ReleaseSRWLockExclusive(&lock);
        if (!answer && !client_alive(pipe)) break;
    }
    /* Nobody took it (the client left, or Lua never answered): drop it. */
    AcquireSRWLockExclusive(&lock);
    if (request_serial == serial) {
        free(request);
        request = NULL;
        request_serial++;
    }
    ReleaseSRWLockExclusive(&lock);
    if (!answer) return;

    size_t sent = 0;
    while (sent < answer_length) {
        DWORD wrote = 0;
        DWORD chunk = answer_length - sent > 65536 ? 65536 : (DWORD)(answer_length - sent);
        if (!pipe_io(pipe, 1, answer + sent, chunk, &wrote, WRITE_WAIT_MS) || !wrote) break;
        sent += wrote;
    }
    free(answer);
}

/* A pipe instance to wait on. The first is made with
   FILE_FLAG_FIRST_PIPE_INSTANCE, so nothing else can have taken the name. */
static HANDLE make_instance(void) {
    static int made;
    DWORD open = PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED | (made ? 0 : FILE_FLAG_FIRST_PIPE_INSTANCE);
    HANDLE pipe = CreateNamedPipeA(pipe_name, open,
                                   PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
                                   INSTANCES, 65536, 65536, 0, NULL);
    if (pipe != INVALID_HANDLE_VALUE) made = 1;
    return pipe;
}

/* Waits for a client on `pipe`; 1 once one is connected. */
static int await_client(HANDLE pipe) {
    OVERLAPPED ov;
    memset(&ov, 0, sizeof ov);
    ov.hEvent = CreateEventW(NULL, TRUE, FALSE, NULL);
    if (!ov.hEvent) return 0;
    int connected = 0;
    if (ConnectNamedPipe(pipe, &ov)) {
        connected = 1;
    } else {
        DWORD e = GetLastError();
        if (e == ERROR_PIPE_CONNECTED) {
            connected = 1;
        } else if (e == ERROR_IO_PENDING) {
            DWORD unused = 0;
            WaitForSingleObject(ov.hEvent, INFINITE);
            connected = GetOverlappedResult(pipe, &ov, &unused, FALSE) != FALSE;
        }
    }
    CloseHandle(ov.hEvent);
    return connected;
}

/* Clients one at a time, but never a moment with no instance to connect to:
   the next one is made as soon as a client takes the current one, so a
   caller arriving meanwhile connects and waits its turn instead of finding
   no pipe (and falling back to the files, 2026-11-25). */
static DWORD WINAPI server(LPVOID arg) {
    (void)arg;
    HANDLE pipe = make_instance();
    for (;;) {
        if (pipe == INVALID_HANDLE_VALUE) {
            Sleep(1000);
            pipe = make_instance();
            continue;
        }
        if (!await_client(pipe)) {
            CloseHandle(pipe);
            pipe = make_instance();
            continue;
        }
        HANDLE next = make_instance();
        serve_client(pipe);
        FlushFileBuffers(pipe);
        DisconnectNamedPipe(pipe);
        CloseHandle(pipe);
        pipe = next;
    }
}

static BOOL CALLBACK start(PINIT_ONCE once, PVOID parameter, PVOID *context) {
    (void)once; (void)parameter; (void)context;
    snprintf(pipe_name, sizeof pipe_name, "\\\\.\\pipe\\mjolnir-bridge-%lu", GetCurrentProcessId());
    reply_event = CreateEventW(NULL, FALSE, FALSE, NULL);
    if (!reply_event) return TRUE;
    HANDLE thread = CreateThread(NULL, 0, server, NULL, 0, NULL);
    if (!thread) return TRUE;
    CloseHandle(thread);
    listening = 1;
    return TRUE;
}

/* Lua: mjolnir_bridge_listen() -> the pipe's name ("\\.\pipe\mjolnir-bridge-
   <pid>"), or nil if it could not start. Starts the server once; a reloaded
   mod gets the same pipe. */
__declspec(dllexport) int mjolnir_bridge_listen(void *L) {
    lc_frame f;
    if (!lc_begin(&f, L)) return 0;
    InitOnceExecuteOnce(&started, start, NULL, NULL);
    if (listening) lc_push_text(&f, pipe_name); else lc_push_nil(&f);
    lc_end(&f);
    return 1;
}

/* Lua: mjolnir_bridge_take() -> the waiting request and its serial, or nil.
   The pointer is taken under the lock and pushed after it is released: a Lua
   error inside a push never returns here. */
__declspec(dllexport) int mjolnir_bridge_take(void *L) {
    lc_frame f;
    if (!lc_begin(&f, L)) return 0;
    AcquireSRWLockExclusive(&lock);
    char *text = request;
    size_t length = request_length;
    LONG serial = request_serial;
    request = NULL;
    ReleaseSRWLockExclusive(&lock);
    if (text) {
        lc_push_string(&f, text, length);
        lc_push_integer(&f, serial);
    } else {
        lc_push_nil(&f);
        lc_push_nil(&f);
    }
    free(text);
    lc_end(&f);
    return 2;
}

/* Lua: mjolnir_bridge_reply(serial, message) -> true if that client is still
   waiting for it; false and true when the message did not fit the buffer,
   which has grown to fit it: send it again. */
#define REPLY_CAP (64u << 20)
__declspec(dllexport) int mjolnir_bridge_reply(void *L) {
    static char *buffer;
    static size_t buffer_cap;
    lc_frame f;
    if (!lc_begin(&f, L)) return 0;
    LONG serial = (LONG)lc_take_integer(&f, 1, 0);
    size_t length = 0;
    if (!buffer) {
        buffer_cap = 1u << 20;
        buffer = (char *)malloc(buffer_cap);
    }
    /* lc_take_string removes the value as it copies it, so a message longer
       than the buffer cannot be read again in this call. */
    int ok = buffer && lc_take_string(&f, 1, buffer, buffer_cap, &length);
    if (ok && length >= buffer_cap) {
        int grown = 0;
        if (length < REPLY_CAP) {
            char *bigger = (char *)realloc(buffer, length + 1);
            if (bigger) {
                buffer = bigger;
                buffer_cap = length + 1;
                grown = 1;
            }
        }
        lc_push_bool(&f, 0);
        lc_push_bool(&f, grown);
        lc_end(&f);
        return 2;
    }
    int kept = 0;
    if (ok) {
        char *copy = (char *)malloc(length ? length : 1);
        if (copy) {
            memcpy(copy, buffer, length);
            AcquireSRWLockExclusive(&lock);
            if (request_serial == serial) {
                free(reply);
                reply = copy;
                reply_length = length;
                kept = 1;
                copy = NULL;
            }
            ReleaseSRWLockExclusive(&lock);
            free(copy);
            if (kept) SetEvent(reply_event);
        }
    }
    lc_push_bool(&f, kept);
    lc_end(&f);
    return 1;
}

/* -------------------------------------------------------------------------
 * In-process window positioning and no-focus frame capture
 *
 * Running inside HaloCampaignEvolved.exe puts these Win32 calls on the game's
 * own interactive desktop (WinSta0\Default), so headless shells, SSH sessions,
 * and MCP clients can move the window to Screen 2 and capture screenshots
 * without stealing focus or touching the user's mouse/keyboard.
 * ------------------------------------------------------------------------- */

typedef struct {
    DWORD pid;
    int require_unreal_class;
    HWND found;
} find_win_ctx;

static BOOL CALLBACK enum_game_win(HWND hwnd, LPARAM lp) {
    find_win_ctx *ctx = (find_win_ctx *)lp;
    DWORD owner = 0;
    GetWindowThreadProcessId(hwnd, &owner);
    if (owner != ctx->pid) return TRUE;
    if (!IsWindowVisible(hwnd)) return TRUE;
    if (ctx->require_unreal_class) {
        WCHAR cls[128];
        if (GetClassNameW(hwnd, cls, 128) <= 0 || wcscmp(cls, L"UnrealWindow") != 0)
            return TRUE;
    }
    RECT rc;
    if (!GetClientRect(hwnd, &rc) || (rc.right - rc.left) <= 0 || (rc.bottom - rc.top) <= 0)
        return TRUE;
    ctx->found = hwnd;
    return FALSE;
}

static HWND find_own_game_window(void) {
    find_win_ctx ctx;
    ctx.pid = GetCurrentProcessId();
    ctx.require_unreal_class = 1;
    ctx.found = NULL;
    EnumWindows(enum_game_win, (LPARAM)&ctx);
    if (ctx.found) return ctx.found;
    ctx.require_unreal_class = 0;
    EnumWindows(enum_game_win, (LPARAM)&ctx);
    return ctx.found;
}

typedef struct {
    int want_primary;
    int found;
    int best_width;
    MONITORINFOEXW best;
} find_mon_ctx;

static BOOL CALLBACK enum_mon_cb(HMONITOR hmon, HDC hdc, LPRECT rc, LPARAM lp) {
    (void)hdc; (void)rc;
    find_mon_ctx *ctx = (find_mon_ctx *)lp;
    MONITORINFOEXW mi;
    memset(&mi, 0, sizeof mi);
    mi.cbSize = sizeof mi;
    if (!GetMonitorInfoW(hmon, (LPMONITORINFO)&mi)) return TRUE;
    int is_primary = (mi.dwFlags & MONITORINFOF_PRIMARY) != 0;
    if (ctx->want_primary) {
        if (is_primary) {
            ctx->best = mi;
            ctx->found = 1;
            return FALSE;
        }
        return TRUE;
    }
    if (is_primary) return TRUE;
    int width = mi.rcWork.right - mi.rcWork.left;
    if (!ctx->found || width > ctx->best_width) {
        ctx->best = mi;
        ctx->best_width = width;
        ctx->found = 1;
    }
    return TRUE;
}

static void json_escape_wstr(const WCHAR *ws, char *out, size_t cap) {
    char utf8[128];
    int n = WideCharToMultiByte(CP_UTF8, 0, ws, -1, utf8, (int)sizeof utf8, NULL, NULL);
    if (n <= 0) {
        if (cap > 0) out[0] = '\0';
        return;
    }
    size_t j = 0;
    for (int i = 0; utf8[i] && j + 2 < cap; i++) {
        if (utf8[i] == '\\' || utf8[i] == '"') {
            if (j + 3 >= cap) break;
            out[j++] = '\\';
        }
        out[j++] = utf8[i];
    }
    out[j] = '\0';
}

/* Lua: mjolnir_bridge_window_pos(screen, slot, client_w, client_h, top) -> json */
__declspec(dllexport) int mjolnir_bridge_window_pos(void *L) {
    lc_frame f;
    if (!lc_begin(&f, L)) return 0;

    char screen[32] = "secondary";
    char slot[32] = "right";
    lc_take_string(&f, 1, screen, sizeof screen, NULL);
    lc_take_string(&f, 1, slot, sizeof slot, NULL);
    int cw = (int)lc_take_integer(&f, 1, 1906);
    int ch = (int)lc_take_integer(&f, 1, 1072);
    int top = (int)lc_take_integer(&f, 1, 300);
    if (cw < 320) cw = 320;
    if (ch < 240) ch = 240;
    if (top < 0) top = 0;

    char json[512];
    HWND hwnd = find_own_game_window();
    if (!hwnd) {
        snprintf(json, sizeof json, "{\"ok\":false,\"error\":\"no visible UnrealWindow found in process\"}");
        lc_push_text(&f, json);
        lc_end(&f);
        return 1;
    }

    find_mon_ctx mctx;
    memset(&mctx, 0, sizeof mctx);
    mctx.want_primary = (strcmp(screen, "primary") == 0);
    EnumDisplayMonitors(NULL, NULL, enum_mon_cb, (LPARAM)&mctx);
    if (!mctx.found) {
        snprintf(json, sizeof json, "{\"ok\":false,\"error\":\"no %s monitor found\"}", screen);
        lc_push_text(&f, json);
        lc_end(&f);
        return 1;
    }

    int wkL = mctx.best.rcWork.left;
    int wkT = mctx.best.rcWork.top;
    int wkW = mctx.best.rcWork.right - mctx.best.rcWork.left;
    int wkH = mctx.best.rcWork.bottom - mctx.best.rcWork.top;
    int half = wkW / 2;

    if (IsIconic(hwnd)) ShowWindow(hwnd, SW_SHOWNOACTIVATE);

    RECT wr, cr;
    GetWindowRect(hwnd, &wr);
    GetClientRect(hwnd, &cr);
    int bw = (wr.right - wr.left) - (cr.right - cr.left);
    int bh = (wr.bottom - wr.top) - (cr.bottom - cr.top);

    int targetW = (strcmp(slot, "full") == 0) ? wkW : (cw < wkW ? cw : wkW);
    int targetH = (strcmp(slot, "full") == 0) ? wkH : (ch < wkH ? ch : wkH);
    int x = wkL + half;
    int y = wkT + top;
    if (strcmp(slot, "left") == 0) {
        x = wkL;
    } else if (strcmp(slot, "center") == 0) {
        x = wkL + (wkW > targetW ? (wkW - targetW) / 2 : 0);
        y = wkT + (wkH > targetH ? (wkH - targetH) / 2 : 0);
    } else if (strcmp(slot, "full") == 0) {
        x = wkL;
        y = wkT;
    }
    if (y + targetH + bh > wkT + wkH) {
        y = wkT + (wkH > targetH + bh ? wkH - (targetH + bh) : 0);
    }

    SetWindowPos(hwnd, NULL, x, y, targetW + bw, targetH + bh, SWP_NOZORDER | SWP_NOACTIVATE);
    GetWindowRect(hwnd, &wr);
    GetClientRect(hwnd, &cr);
    int bw2 = (wr.right - wr.left) - (cr.right - cr.left);
    int bh2 = (wr.bottom - wr.top) - (cr.bottom - cr.top);
    if ((cr.right - cr.left) != targetW || (cr.bottom - cr.top) != targetH) {
        SetWindowPos(hwnd, NULL, x, y, targetW + bw2, targetH + bh2, SWP_NOZORDER | SWP_NOACTIVATE);
        GetClientRect(hwnd, &cr);
    }

    char monName[160];
    json_escape_wstr(mctx.best.szDevice, monName, sizeof monName);
    snprintf(
        json, sizeof json,
        "{\"ok\":true,\"pid\":%lu,\"monitor\":\"%s\",\"x\":%d,\"y\":%d,\"clientWidth\":%ld,\"clientHeight\":%ld}",
        (unsigned long)GetCurrentProcessId(),
        monName,
        x,
        y,
        (long)(cr.right - cr.left),
        (long)(cr.bottom - cr.top)
    );
    lc_push_text(&f, json);
    lc_end(&f);
    return 1;
}

static int bgra_is_blank(const unsigned char *bits, int width, int height) {
    int stepX = width / 16;
    int stepY = height / 16;
    if (stepX < 1) stepX = 1;
    if (stepY < 1) stepY = 1;
    int lit = 0;
    for (int y = 4; y < height; y += stepY) {
        const unsigned char *row = bits + (size_t)y * (size_t)width * 4u;
        for (int x = 4; x < width; x += stepX) {
            const unsigned char *px = row + (size_t)x * 4u;
            if ((int)px[0] + (int)px[1] + (int)px[2] > 24) lit++;
        }
    }
    return lit < 3;
}

static int write_bmp24(const char *path, const unsigned char *bgra, int width, int height) {
    size_t rowBytes = ((size_t)width * 3u + 3u) & ~(size_t)3u;
    size_t imgBytes = rowBytes * (size_t)height;
    if (imgBytes > (256u << 20)) return 0;

    char tmp[MAX_PATH + 16];
    snprintf(tmp, sizeof tmp, "%s.tmp", path);
    HANDLE hf = CreateFileA(tmp, GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, NULL);
    if (hf == INVALID_HANDLE_VALUE) return 0;

    BITMAPFILEHEADER fh;
    BITMAPINFOHEADER ih;
    memset(&fh, 0, sizeof fh);
    memset(&ih, 0, sizeof ih);
    fh.bfType = 0x4D42;
    fh.bfOffBits = (DWORD)(sizeof fh + sizeof ih);
    fh.bfSize = fh.bfOffBits + (DWORD)imgBytes;
    ih.biSize = sizeof ih;
    ih.biWidth = width;
    ih.biHeight = -height; /* top-down */
    ih.biPlanes = 1;
    ih.biBitCount = 24;
    ih.biCompression = BI_RGB;
    ih.biSizeImage = (DWORD)imgBytes;

    DWORD wrote = 0;
    int ok = WriteFile(hf, &fh, sizeof fh, &wrote, NULL) && wrote == sizeof fh &&
             WriteFile(hf, &ih, sizeof ih, &wrote, NULL) && wrote == sizeof ih;
    unsigned char *rowBuf = ok ? (unsigned char *)calloc(1, rowBytes) : NULL;
    if (!rowBuf) ok = 0;
    for (int y = 0; ok && y < height; y++) {
        const unsigned char *src = bgra + (size_t)y * (size_t)width * 4u;
        for (int x = 0; x < width; x++) {
            rowBuf[x * 3 + 0] = src[x * 4 + 0];
            rowBuf[x * 3 + 1] = src[x * 4 + 1];
            rowBuf[x * 3 + 2] = src[x * 4 + 2];
        }
        if (!WriteFile(hf, rowBuf, (DWORD)rowBytes, &wrote, NULL) || wrote != (DWORD)rowBytes) ok = 0;
    }
    free(rowBuf);
    CloseHandle(hf);
    if (!ok) {
        DeleteFileA(tmp);
        return 0;
    }
    if (!MoveFileExA(tmp, path, MOVEFILE_REPLACE_EXISTING)) {
        DeleteFileA(tmp);
        return 0;
    }
    return 1;
}

/* Lua: mjolnir_bridge_capture(out_bmp_path, printwindow_only) -> json */
__declspec(dllexport) int mjolnir_bridge_capture(void *L) {
    lc_frame f;
    if (!lc_begin(&f, L)) return 0;

    char outPath[MAX_PATH] = "";
    lc_take_string(&f, 1, outPath, sizeof outPath, NULL);
    int printOnly = (int)lc_take_integer(&f, 1, 0);

    char json[768];
    if (outPath[0] == '\0') {
        snprintf(json, sizeof json, "{\"ok\":false,\"error\":\"missing output path\"}");
        lc_push_text(&f, json);
        lc_end(&f);
        return 1;
    }

    HWND hwnd = find_own_game_window();
    if (!hwnd || IsIconic(hwnd)) {
        snprintf(json, sizeof json, "{\"ok\":false,\"error\":\"no non-minimized UnrealWindow found\"}");
        lc_push_text(&f, json);
        lc_end(&f);
        return 1;
    }

    RECT cr, wr;
    if (!GetClientRect(hwnd, &cr) || !GetWindowRect(hwnd, &wr)) {
        snprintf(json, sizeof json, "{\"ok\":false,\"error\":\"GetClientRect/GetWindowRect failed\"}");
        lc_push_text(&f, json);
        lc_end(&f);
        return 1;
    }
    int cw = cr.right - cr.left;
    int ch = cr.bottom - cr.top;
    int ww = wr.right - wr.left;
    int wh = wr.bottom - wr.top;
    if (cw <= 0 || ch <= 0 || ww <= 0 || wh <= 0 || cw > 8192 || ch > 8192 || ww > 8192 || wh > 8192) {
        snprintf(json, sizeof json, "{\"ok\":false,\"error\":\"invalid window dimensions\"}");
        lc_push_text(&f, json);
        lc_end(&f);
        return 1;
    }

    POINT origin = { cr.left, cr.top };
    ClientToScreen(hwnd, &origin);
    int insetX = origin.x - wr.left;
    int insetY = origin.y - wr.top;
    if (insetX < 0) insetX = 0;
    if (insetY < 0) insetY = 0;

    HDC screenDc = GetDC(NULL);
    if (!screenDc) {
        snprintf(json, sizeof json, "{\"ok\":false,\"error\":\"GetDC failed\"}");
        lc_push_text(&f, json);
        lc_end(&f);
        return 1;
    }

    BITMAPINFO cbi;
    memset(&cbi, 0, sizeof cbi);
    cbi.bmiHeader.biSize = sizeof cbi.bmiHeader;
    cbi.bmiHeader.biWidth = cw;
    cbi.bmiHeader.biHeight = -ch;
    cbi.bmiHeader.biPlanes = 1;
    cbi.bmiHeader.biBitCount = 32;
    cbi.bmiHeader.biCompression = BI_RGB;

    void *clientBits = NULL;
    HDC clientDc = CreateCompatibleDC(screenDc);
    HBITMAP clientBmp = clientDc ? CreateDIBSection(screenDc, &cbi, DIB_RGB_COLORS, &clientBits, NULL, 0) : NULL;
    if (!clientDc || !clientBmp || !clientBits) {
        if (clientBmp) DeleteObject(clientBmp);
        if (clientDc) DeleteDC(clientDc);
        ReleaseDC(NULL, screenDc);
        snprintf(json, sizeof json, "{\"ok\":false,\"error\":\"CreateDIBSection failed\"}");
        lc_push_text(&f, json);
        lc_end(&f);
        return 1;
    }
    HGDIOBJ oldClient = SelectObject(clientDc, clientBmp);

    /* Attempt 1: PrintWindow(PW_RENDERFULLCONTENT) — zero focus steal, works even when occluded. */
    const char *method = "PrintWindow";
    int okFrame = 0;
    HDC winDc = CreateCompatibleDC(screenDc);
    HBITMAP winBmp = winDc ? CreateCompatibleBitmap(screenDc, ww, wh) : NULL;
    if (winDc && winBmp) {
        HGDIOBJ oldWin = SelectObject(winDc, winBmp);
        if (PrintWindow(hwnd, winDc, 2)) {
            BitBlt(clientDc, 0, 0, cw, ch, winDc, insetX, insetY, SRCCOPY);
            if (!bgra_is_blank((const unsigned char *)clientBits, cw, ch)) {
                okFrame = 1;
            }
        }
        SelectObject(winDc, oldWin);
    }
    if (winBmp) DeleteObject(winBmp);
    if (winDc) DeleteDC(winDc);

    /* Attempt 2: BitBlt from desktop at window client origin WITHOUT SetForegroundWindow. */
    if (!okFrame && !printOnly) {
        method = "BitBltNoFocus";
        BitBlt(clientDc, 0, 0, cw, ch, screenDc, origin.x, origin.y, SRCCOPY);
        okFrame = 1;
    }

    int blank = bgra_is_blank((const unsigned char *)clientBits, cw, ch);
    int saved = okFrame ? write_bmp24(outPath, (const unsigned char *)clientBits, cw, ch) : 0;

    SelectObject(clientDc, oldClient);
    DeleteObject(clientBmp);
    DeleteDC(clientDc);
    ReleaseDC(NULL, screenDc);

    if (!okFrame) {
        snprintf(json, sizeof json, "{\"ok\":false,\"error\":\"PrintWindow returned blank (printwindow_only=1)\"}");
    } else if (!saved) {
        snprintf(json, sizeof json, "{\"ok\":false,\"error\":\"failed writing capture BMP\"}");
    } else {
        snprintf(
            json, sizeof json,
            "{\"ok\":true,\"method\":\"%s\",\"width\":%d,\"height\":%d,\"blank\":%s,\"pid\":%lu}",
            method, cw, ch, blank ? "true" : "false", (unsigned long)GetCurrentProcessId()
        );
    }
    lc_push_text(&f, json);
    lc_end(&f);
    return 1;
}

BOOL WINAPI DllMain(HINSTANCE h, DWORD reason, LPVOID reserved) {
    (void)reserved;
    if (reason == DLL_PROCESS_ATTACH) {
        HMODULE pinned;
        GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_PIN, (LPCWSTR)h, &pinned);
    }
    return TRUE;
}
