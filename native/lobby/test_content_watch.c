/* Run test-content-watch.ps1. The test exe and fixtures live under obj,
   outside any Halo folder, with the same directory layout as the game. */
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <stdlib.h>
#include <stdio.h>
#include <string.h>
#include <wchar.h>
#include "content_watch.h"

#define CHECK(condition) do { if (!(condition)) { fprintf(stderr, "Failed at line %d: %s\n", __LINE__, #condition); exit(1); } } while (0)

static ContentWatch watch;

static void write_file(const wchar_t *path) {
    HANDLE h = CreateFileW(path, GENERIC_WRITE, FILE_SHARE_READ | FILE_SHARE_DELETE,
                          NULL, CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, NULL);
    CHECK(h != INVALID_HANDLE_VALUE);
    DWORD size;
    CHECK(WriteFile(h, "test", 4, &size, NULL) && size == 4);
    CloseHandle(h);
}

static void require_change(const wchar_t *path) {
    unsigned before = watch.generation;
    write_file(path);
    for (int n = 0; n < 200 && before == watch.generation; ++n) {
        Sleep(5);
        CHECK(content_poll(&watch));
    }
    CHECK(watch.generation != before);
}

int main(void) {
    CHECK(content_start(&watch));
    CHECK(content_batch(&watch, 0)); /* notification overflow */
    CHECK(content_batch(&watch, 1)); /* truncated notification */
    CHECK(!content_relevant(L"Saved\\log.txt", FILE_ACTION_ADDED));
    CHECK(!content_relevant(L"Binaries\\Win64", FILE_ACTION_MODIFIED));
    CHECK(content_relevant(L"Binaries\\WinGDK\\ue4ss\\Mods\\Other", FILE_ACTION_RENAMED_NEW_NAME));
    CHECK(content_relevant(L"Binaries\\WinGDK\\ue4ss\\Mods\\Other\\enabled.txt", FILE_ACTION_ADDED));
    CHECK(content_relevant(L"Binaries\\Win64\\ue4ss\\Mods\\mods.txt", FILE_ACTION_MODIFIED));
    for (int n = 0; n < 10; ++n) {
        write_file(L"Binaries\\Win64\\update_check.json");
        write_file(L"Binaries\\Win64\\fireteam.log");
        Sleep(5);
        CHECK(content_poll(&watch) && watch.generation == 0);
    }
    LARGE_INTEGER freq, begin, end;
    QueryPerformanceFrequency(&freq);
    QueryPerformanceCounter(&begin);
    for (int n = 0; n < 100000; ++n) CHECK(content_poll(&watch));
    QueryPerformanceCounter(&end);
    CHECK(watch.generation == 0);
    printf("Idle watcher %.3f microseconds per poll\n",
           (double)(end.QuadPart - begin.QuadPart) * 10.0 / (double)freq.QuadPart);
    require_change(L"Content\\Paks\\example.pak");
    require_change(L"Content\\Paks\\example.ucas");
    require_change(L"Binaries\\Win64\\ue4ss\\MJOLNIRMaps\\level.json");
    require_change(L"Binaries\\Win64\\ue4ss\\Mods\\sample.LUA");
    require_change(L"Binaries\\Win64\\ue4ss\\Mods\\enabled.txt");
    require_change(L"Binaries\\Win64\\ue4ss\\Mods\\sample.dll");
    printf("Content notifications, overflow and log filtering passed.\n");
    return 0;
}
