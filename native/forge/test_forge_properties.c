#include <float.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "forge_properties.h"

static int checks;
#define CHECK(x) do { checks++; if (!(x)) { fprintf(stderr, "line %d: %s\n", __LINE__, #x); exit(1); } } while (0)

static void test_flags_and_symmetry(void) {
    uint8_t props[FORGE_PROPS_SIZE];
    memset(props, 0, sizeof props);
    props[FORGE_PROP_FLAGS] = 0x0c;

    CHECK(forge_prop_symmetry(props) == FORGE_SYM_BOTH);
    CHECK(forge_prop_place_at_start(props) == 1);
    CHECK(forge_prop_game_specific(props) == 0);
    CHECK(forge_prop_unique_spawn(props) == 0);
    CHECK(forge_prop_shortcut(props) == 0);

    forge_prop_set_symmetry(props, FORGE_SYM_SYMMETRIC);
    CHECK(forge_prop_symmetry(props) == FORGE_SYM_SYMMETRIC);
    CHECK(!strcmp(forge_symmetry_name(forge_prop_symmetry(props)), "symmetric"));
    CHECK((props[FORGE_PROP_FLAGS] & 0x0c) == 0x04);

    forge_prop_set_symmetry(props, FORGE_SYM_ASYMMETRIC);
    CHECK(forge_prop_symmetry(props) == FORGE_SYM_ASYMMETRIC);
    CHECK((props[FORGE_PROP_FLAGS] & 0x0c) == 0x08);

    forge_prop_set_symmetry(props, FORGE_SYM_BOTH);
    CHECK((props[FORGE_PROP_FLAGS] & 0x0c) == 0x0c);

    // Clear both symmetry bits -> still resolves to Both per 0x32f780
    props[FORGE_PROP_FLAGS] &= (uint8_t)~0x0c;
    CHECK(forge_prop_symmetry(props) == FORGE_SYM_BOTH);

    forge_prop_set_place_at_start(props, 0);
    CHECK(!forge_prop_place_at_start(props));
    CHECK((props[FORGE_PROP_FLAGS] & FORGE_FLAG_NOT_AT_START) != 0);
    forge_prop_set_place_at_start(props, 1);
    CHECK(forge_prop_place_at_start(props));

    forge_prop_set_game_specific(props, 1);
    forge_prop_set_unique_spawn(props, 1);
    forge_prop_set_shortcut(props, 1);
    forge_prop_set_physics(props, 2);
    CHECK(forge_prop_game_specific(props) && forge_prop_unique_spawn(props) && forge_prop_shortcut(props));
    CHECK((props[FORGE_PROP_FLAGS] & 0xc0) == 0xc0);
    // Changing physics preserves lower 6 bits
    forge_prop_set_physics(props, 1);
    CHECK((props[FORGE_PROP_FLAGS] & 0xc0) == 0x40);
    CHECK(forge_prop_game_specific(props) && forge_prop_unique_spawn(props) && forge_prop_shortcut(props));
    forge_prop_set_physics(props, 0);
    CHECK((props[FORGE_PROP_FLAGS] & 0xc0) == 0x00);
    CHECK(forge_prop_game_specific(props) && forge_prop_unique_spawn(props) && forge_prop_shortcut(props));
}

static void test_shapes_teams_colors_and_extras(void) {
    uint8_t props[FORGE_PROPS_SIZE];
    memset(props, 0, sizeof props);

    // Shape bounds clamping + abs(bottom)
    CHECK(forge_prop_set_shape(props, FORGE_SHAPE_BOX, 12.5f, 250.0f, 3.0f, -2.5f));
    CHECK(props[FORGE_PROP_SHAPE_TYPE] == FORGE_SHAPE_BOX);
    CHECK(forge_prop_read_f32(props, FORGE_PROP_SHAPE_WIDTH) == 12.5f);
    CHECK(forge_prop_read_f32(props, FORGE_PROP_SHAPE_LENGTH) == 200.0f);
    CHECK(forge_prop_read_f32(props, FORGE_PROP_SHAPE_TOP) == 3.0f);
    CHECK(forge_prop_read_f32(props, FORGE_PROP_SHAPE_BOTTOM) == 2.5f);

    CHECK(forge_prop_set_shape(props, FORGE_SHAPE_SPHERE, NAN, 9.0f, 9.0f, 9.0f));
    CHECK(forge_prop_read_f32(props, FORGE_PROP_SHAPE_WIDTH) == 0.0f);
    CHECK(forge_prop_read_f32(props, FORGE_PROP_SHAPE_LENGTH) == 0.0f);
    CHECK(!forge_prop_set_shape(props, 4, 1.0f, 1.0f, 1.0f, 1.0f));

    // All teams -1..8
    for (int t = -1; t <= 8; t++) {
        CHECK(forge_prop_set_team(props, t));
        CHECK((int)(int8_t)props[FORGE_PROP_TEAM] == t);
        CHECK(forge_team_name_full(t)[0] != '\0');
    }
    CHECK(!forge_prop_set_team(props, -2));
    CHECK(!forge_prop_set_team(props, 9));

    // Colors -1..7
    for (int c = -1; c <= 7; c++) {
        CHECK(forge_prop_set_color(props, c));
        CHECK(forge_prop_color(props) == c);
    }
    CHECK(!forge_prop_set_color(props, -2));
    CHECK(!forge_prop_set_color(props, 8));

    // Weapon spare clips
    props[FORGE_PROP_TYPE] = 0;
    CHECK(!forge_prop_set_spare_clips(props, 4));
    props[FORGE_PROP_TYPE] = 1;
    CHECK(forge_prop_set_spare_clips(props, 6));
    CHECK(props[FORGE_PROP_EXTRA0] == 6);
    CHECK(!forge_prop_set_spare_clips(props, 256));

    // Teleporter channel + 5 passability bits
    props[FORGE_PROP_TYPE] = 12;
    CHECK(forge_prop_set_teleporter_channel(props, 31));
    CHECK(!forge_prop_set_teleporter_channel(props, 32));
    CHECK(forge_prop_set_teleporter_passability(props, 0));
    CHECK((props[FORGE_PROP_EXTRA1] & FORGE_TP_DISALLOW_PLAYERS) == 0);
    for (int b = 0; b < 5; b++) {
        CHECK(forge_prop_toggle_teleporter_pass_bit(props, b));
        CHECK((props[FORGE_PROP_EXTRA1] & (1u << b)) != 0);
    }
    CHECK(props[FORGE_PROP_EXTRA1] == 0x1f);
    CHECK(!forge_prop_toggle_teleporter_pass_bit(props, 5));

    // Named location area (including unsigned high indices 128..254)
    props[FORGE_PROP_TYPE] = 19;
    CHECK(forge_prop_set_location_name(props, -1));
    CHECK(forge_prop_location_name(props) == -1);
    CHECK(forge_prop_set_location_name(props, 0));
    CHECK(forge_prop_location_name(props) == 0);
    CHECK(forge_prop_set_location_name(props, 42));
    CHECK(forge_prop_location_name(props) == 42);
    CHECK(forge_prop_set_location_name(props, 128));
    CHECK(forge_prop_location_name(props) == 128);
    CHECK(forge_prop_set_location_name(props, 254));
    CHECK(forge_prop_location_name(props) == 254);
    CHECK(!forge_prop_set_location_name(props, 255));

    // All 28 mp types named
    for (int ty = 0; ty < 28; ty++) CHECK(strcmp(forge_mp_type_name(ty), "unknown") != 0);
    CHECK(!strcmp(forge_mp_type_name(28), "unknown"));
}

int main(void) {
    test_flags_and_symmetry();
    test_shapes_teams_colors_and_extras();
    printf("Forge full properties: %d checks passed\n", checks);
    return 0;
}
