#include "mjolnir_mod_settings.h"

#include <assert.h>

static void assert_near(double actual, double expected, double eps) {
    double diff = actual - expected;
    if (diff < 0.0) diff = -diff;
    assert(diff <= eps);
}

int main(void) {
    /* 1. Path resolution for both Steam Win64 and Xbox WinGDK layouts. */
    char out[512];
    assert(mjolnir_settings_path_from_dll_path(
        "C:\\Games\\Halo Campaign Evolved\\Meteorite\\Binaries\\Win64\\ue4ss\\Mods\\MJOLNIRFlyCam\\native\\mjolnir_flycam.dll",
        "MJOLNIRFlyCam", out, sizeof out));
    assert(strcmp(
        out,
        "C:\\Games\\Halo Campaign Evolved\\Meteorite\\Binaries\\Win64\\ue4ss\\mjolnir-settings\\MJOLNIRFlyCam.json") == 0);

    assert(mjolnir_settings_path_from_dll_path(
        "D:/XboxGames/Halo/Content/Meteorite/Binaries/WinGDK/ue4ss/Mods/MJOLNIRLobby/native/mjolnir_lobby.dll",
        "MJOLNIRLobby", out, sizeof out));
    assert(strcmp(
        out,
        "D:/XboxGames/Halo/Content/Meteorite/Binaries/WinGDK/ue4ss\\mjolnir-settings\\MJOLNIRLobby.json") == 0);

    /* Reject path traversal mod ids. */
    assert(!mjolnir_settings_path_from_dll_path(
        "C:\\ue4ss\\Mods\\A\\native\\a.dll", "../escape", out, sizeof out));
    assert(!mjolnir_settings_path_from_dll_path(
        "C:\\not-a-mods-dir\\a.dll", "MJOLNIRHudColor", out, sizeof out));

    /* 2. Parsing standard launcher-written JSON with escapes, bools, numbers, colors. */
    const char *doc =
        "\xEF\xBB\xBF"
        "{\n"
        "  \"schema_version\": 1,\n"
        "  \"values\": {\n"
        "    \"preset\": \"custom\",\n"
        "    \"custom_color\": \"#57ABBB\",\n"
        "    \"short_color\": \"#f80\",\n"
        "    \"recolor_menus\": false,\n"
        "    \"enable_hotkey\": true,\n"
        "    \"speed\": 1850.5,\n"
        "    \"offset\": -12,\n"
        "    \"label\": \"say \\\"hi\\\"\\\\ok\"\n"
        "  }\n"
        "}\n";

    MjolnirModSettings cfg;
    assert(mjolnir_settings_parse(&cfg, doc));
    assert(strcmp(mjolnir_settings_get_string(&cfg, "preset", "amber"), "custom") == 0);
    assert(strcmp(mjolnir_settings_get_string(&cfg, "missing", "fallback"), "fallback") == 0);
    assert(strcmp(mjolnir_settings_get_string(&cfg, "label", ""), "say \"hi\"\\ok") == 0);
    assert(mjolnir_settings_get_bool(&cfg, "recolor_menus", 1) == 0);
    assert(mjolnir_settings_get_bool(&cfg, "enable_hotkey", 0) == 1);
    assert(mjolnir_settings_get_bool(&cfg, "missing_bool", 1) == 1);
    assert_near(mjolnir_settings_get_number(&cfg, "speed", 0.0), 1850.5, 1e-6);
    assert_near(mjolnir_settings_get_number(&cfg, "offset", 0.0), -12.0, 1e-6);
    assert_near(mjolnir_settings_get_number(&cfg, "missing_num", 42.0), 42.0, 1e-6);

    /* Type mismatch falls back safely. */
    assert(mjolnir_settings_get_bool(&cfg, "preset", 1) == 1);
    assert_near(mjolnir_settings_get_number(&cfg, "preset", 7.0), 7.0, 1e-6);

    /* Hex color RGB and sRGB -> UE5 linear RGB (matches shipped MET Blue). */
    uint8_t r = 0, g = 0, b = 0;
    assert(mjolnir_settings_get_color_rgb(&cfg, "custom_color", &r, &g, &b));
    assert(r == 0x57 && g == 0xAB && b == 0xBB);
    assert(mjolnir_settings_get_color_rgb(&cfg, "short_color", &r, &g, &b));
    assert(r == 0xFF && g == 0x88 && b == 0x00);
    assert(!mjolnir_settings_get_color_rgb(&cfg, "preset", &r, &g, &b));

    float lr = 0.0f, lg = 0.0f, lb = 0.0f;
    assert(mjolnir_settings_get_color_linear(&cfg, "custom_color", &lr, &lg, &lb));
    assert_near(lr, 0.0953, 0.003);
    assert_near(lg, 0.4072, 0.003);
    assert_near(lb, 0.4969, 0.003);
    mjolnir_settings_free(&cfg);

    /* 3. Malformed JSON fails cleanly without leaking or crashing. */
    assert(!mjolnir_settings_parse(&cfg, "{ \"values\": { \"broken\": "));
    assert(!mjolnir_settings_parse(&cfg, "not json"));
    assert(!mjolnir_settings_load_file(&cfg, "definitely_does_not_exist_mjolnir.json"));

    printf("test_mod_settings (C): all assertions passed\n");
    return 0;
}
