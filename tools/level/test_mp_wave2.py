#!/usr/bin/env python3
"""Unit tests for Wave MP-2: HDR light normalization, SpotLights, H3 sky sun precedence, emissive fixtures, and flares."""
import json
import math
import os
import sys
import tempfile
import unittest

import numpy as np

HERE = os.path.dirname(os.path.abspath(__file__))
if HERE not in sys.path:
    sys.path.insert(0, HERE)

import ce_material_spec
import gen_ce_level


def _write_tri_gltf(path, bin_name):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    pos = np.array([[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]], dtype=np.float32)
    nrm = np.array([[0.0, 1.0, 0.0], [0.0, 1.0, 0.0], [0.0, 1.0, 0.0]], dtype=np.float32)
    idx = np.array([0, 1, 2], dtype=np.uint16)
    blob = bytearray()
    views, accessors = [], []

    def add(arr, typ, comp, target=None):
        arr = np.ascontiguousarray(arr)
        while len(blob) % 4:
            blob.append(0)
        off = len(blob)
        blob.extend(arr.tobytes())
        v = {"buffer": 0, "byteOffset": off, "byteLength": arr.nbytes}
        if target:
            v["target"] = target
        views.append(v)
        acc = {"bufferView": len(views) - 1, "componentType": comp, "count": len(arr), "type": typ}
        if typ == "VEC3" and comp == 5126:
            acc["min"] = arr.min(axis=0).tolist()
            acc["max"] = arr.max(axis=0).tolist()
        accessors.append(acc)
        return len(accessors) - 1

    ia = add(pos, "VEC3", 5126, 34962)
    na = add(nrm, "VEC3", 5126, 34962)
    ea = add(idx, "SCALAR", 5123, 34963)
    with open(os.path.join(os.path.dirname(path), bin_name), "wb") as f:
        f.write(blob)
    doc = {
        "asset": {"version": "2.0"},
        "buffers": [{"uri": bin_name, "byteLength": len(blob)}],
        "bufferViews": views,
        "accessors": accessors,
        "materials": [{"name": "emissive_slot"}],
        "meshes": [{"primitives": [{"attributes": {"POSITION": ia, "NORMAL": na}, "indices": ea, "material": 0}]}],
        "nodes": [{"mesh": 0}],
        "scenes": [{"nodes": [0]}],
    }
    with open(path, "w", encoding="utf-8") as f:
        json.dump(doc, f)


class WaveMp2LightsTests(unittest.TestCase):
    def test_hdr_rgb_normalization_and_spotlight_emission_ir_and_fallback(self):
        level = {"env": {"light_scale": 256.0}, "post": {}, "lights": [], "decor": []}
        ir = {
            "lumen_lights": [
                {
                    "source_name": "hdr_point",
                    "kind": "placed_light",
                    "pos_wu": [0.0, 0.0, 1.0],
                    "color": [2.0, 1.0, 0.5],
                    "intensity": 1.0,
                    "radius_wu": 4.0,
                },
                {
                    "source_name": "down_spot",
                    "kind": "spot_light",
                    "pos_wu": [1.0, 2.0, 3.0],
                    "color": [0.5, 0.75, 1.0],
                    "intensity": 2.0,
                    "radius_wu": 5.0,
                    "direction_halo": [0.0, 0.0, -1.0],
                    "outer_cone_deg": 40.0,
                    "inner_cone_deg": 18.0,
                },
            ]
        }
        to_ue = lambda p: [round(p[0] * 304.8, 1), round(-p[1] * 304.8, 1), round(p[2] * 304.8, 1)]
        with tempfile.TemporaryDirectory() as td:
            count = gen_ce_level.apply_ue5_lumen(level, td, {}, to_ue, ir)
        self.assertEqual(count, 2)
        hdr = level["lights"][0]
        self.assertEqual(hdr["colour"], [1.0, 0.5, 0.25])
        self.assertAlmostEqual(hdr["intensity"], 2.0 * gen_ce_level.LUMEN_POINT_LIGHT_UNITS, places=2)
        spot = level["lights"][1]
        self.assertEqual(spot["type"], "spot")
        self.assertEqual(spot["rot"], [-90.0, 0.0, 0.0])
        self.assertEqual(spot["outer_cone"], 40.0)
        self.assertEqual(spot["inner_cone"], 18.0)

        # Fallback path without IR: placement entry with Halo -Y negation on spot direction + HDR color
        level_fb = {"env": {"light_scale": 256.0}, "post": {}, "lights": [], "decor": []}
        placement = {
            "entries": [
                {
                    "kind": "light",
                    "asset": "zanzibar_hinge",
                    "pos": [0.0, 0.0, 0.0],
                    "rot": [0.0, 0.0, 0.0],
                    "lights": [
                        {
                            "offset": [0.0, 0.0, 0.0],
                            "direction": [0.0, 1.0, 0.0],
                            "color_rgb": [3.0, 1.5, 0.0],
                            "intensity": 1.0,
                            "radius": 6.0,
                            "h2": {"type": 2, "fov_rad": math.radians(60.0)},
                        },
                        {
                            "offset": [0.0, 0.0, 0.0],
                            "color_rgb": [1.0, 1.0, 1.0],
                            "intensity": 0.0,
                            "lens_flare": {"reflections": []},
                        },
                    ],
                }
            ]
        }
        with tempfile.TemporaryDirectory() as td:
            fb_count = gen_ce_level.apply_ue5_lumen(level_fb, td, placement, to_ue, None)
        self.assertEqual(fb_count, 1)
        fb_spot = level_fb["lights"][0]
        self.assertEqual(fb_spot["colour"], [1.0, 0.5, 0.0])
        self.assertAlmostEqual(fb_spot["intensity"], 3.0 * gen_ce_level.LUMEN_POINT_LIGHT_UNITS, places=2)
        self.assertEqual(fb_spot["type"], "spot")
        self.assertEqual(fb_spot["rot"], [0.0, -90.0, 0.0])
        self.assertEqual(fb_spot["outer_cone"], 30.0)

    def test_flare_decor_keeps_flare_only_lights_while_ue5_skips_point_light(self):
        to_ue = lambda p: [round(p[0] * 304.8, 1), round(-p[1] * 304.8, 1), round(p[2] * 304.8, 1)]
        placement_entry = {
            "kind": "scenery",
            "asset": "objects\\lamp",
            "pos": [0.0, 0.0, 1.0],
            "rot": [0.0, 0.0, 0.0],
            "lights": [
                {
                    "offset": [0.0, 0.0, 0.5],
                    "color_rgb": [1.0, 1.0, 1.0],
                    "intensity": 0.0,
                    "lens_flare": {
                        "tag_path": "effects\\lens_flares\\lamp",
                        "horizontal_scale": 1.0,
                        "vertical_scale": 1.0,
                        "reflections": [
                            {"bitmap": "flare.png", "position": 0.0, "radius": [0.4, 0.4], "brightness": [1.0, 1.0], "tint_argb": [1.0, 1.0, 0.9, 0.8]}
                        ],
                    },
                }
            ],
        }
        flares = gen_ce_level.flare_decor({"entries": [placement_entry]}, "/Game/MJOLNIR/CE/Test", to_ue)
        self.assertEqual(len(flares), 1)
        level = {"env": {"light_scale": 256.0}, "post": {}, "lights": [], "decor": []}
        with tempfile.TemporaryDirectory() as td:
            self.assertEqual(gen_ce_level.apply_ue5_lumen(level, td, {"entries": [placement_entry]}, to_ue, None), 0)

    def test_halo2_lens_aspect_fade_and_external_light_colour(self):
        main = {"bitmap": "corona.png", "radius": [0.5, 0.5], "tint_argb": [1, 0.5, 1, 0.25],
                "brightness": [1, 1], "corona": True}
        second = dict(main, bitmap="glint.png", corona=False, ignore_light_color=True)
        lens = {"horizontal_scale": 1.25, "vertical_scale": 0.5, "fade_distance": [2, 4],
                "reflections": [main, second]}
        lamp = {"color_rgb": [0.8, 0.0, 0.4], "lens_flare": lens}
        source = {"entries": [{"pos": [1, 2, 3], "lights": [lamp]}]}
        a, b = gen_ce_level.flare_decor(source, "/Game", list, halo2=True)
        self.assertEqual(a["scale"], [3.81]*3)
        self.assertEqual(b["scale"], [3.048]*3)
        self.assertEqual(a["materials"][0]["scalars"], {"Brightness": 1.0, "FlareDisplay": 1.0})
        self.assertTrue(a["materials"][0]["required"])
        self.assertEqual(a["materials"][0]["vectors"],
                         {"Tint": [0.4, 0, 0.1, 1], "FlareShape": [1, 0.4, 609.6, 1219.2]})
        self.assertEqual(b["materials"][0]["vectors"],
                         {"Tint": [0.5, 1, 0.25, 1], "FlareShape": [1, 1, 609.6, 1219.2]})
        ce, other = gen_ce_level.flare_decor(source, "/Game", list)
        self.assertEqual(ce["materials"][0]["vectors"], {"Tint": [0.5, 1, 0.25, 1]})
        self.assertEqual(ce["materials"][0]["scalars"], {"Brightness": 0.6})
        self.assertNotIn("required", ce["materials"][0])
        self.assertEqual(ce["scale"], other["scale"])

    def test_halo2_machine_flares_belong_to_the_part_and_never_float_at_rest(self):
        lens = {"reflections": [{"bitmap": "light.png", "radius": [0.1, 0.1]}]}
        source = {"entries": [{"kind": "sky"}, {"pos": [30, 50, 70], "h2_door": {"frames": 12},
                   "lights": [{"lens_flare": lens, "node": "car", "offset": [0, 10, 0]},
                              {"lens_flare": lens, "node": "car", "offset": [0, 20, 0]}]}]}
        pending = {}
        self.assertEqual(gen_ce_level.flare_decor(source, "/Game", list, halo2=True, machine_flares=pending), [])
        self.assertEqual(gen_ce_level.flare_decor(source, "/Game", list, halo2=True), [])
        first = {"node": "car", "class": "First", "at_cm": [29, 48, 65],
                 "r_ue_mat": [[0, -1, 0], [1, 0, 0], [0, 0, 1]]}
        second = {**first, "class": "Second"}
        door = {"entry": 1, "machines": [first, second]}
        gen_ce_level.bind_machine_attachments(door, [], pending)
        self.assertNotIn("flares", first)
        gen_ce_level.bind_machine_attachments(door, [{"node": "car", "mesh": "Part"}], pending)
        self.assertEqual([o["pos"] for o in first["flares"]], [[12, -1, 5], [22, -1, 5]])
        self.assertEqual(len({o["id"] for o in first["flares"]}), 2)
        self.assertNotIn("flares", second)
        self.assertEqual(pending, {})

    def test_emissive_fixture_lights_gen4_and_h1_legacy(self):
        with tempfile.TemporaryDirectory() as td:
            gltf = os.path.join(td, "scene.gltf")
            _write_tri_gltf(gltf, "scene.bin")

            decor_gen4 = [
                {
                    "id": "z11_terrain",
                    "materials": [
                        {"parent": "fallback"},
                        {
                            "scalars": {"HasGen4Emissive": 1.0, "Gen4EmissiveIntensity": 1.2},
                            "vectors": {"MaterialColor": [0.5, 0.8, 1.0, 1.0]},
                            "textures": {"Gen4Emissive": "/Game/T/emissive.emissive"},
                        },
                    ],
                }
            ]
            lights_g4 = gen_ce_level.emissive_fixture_lights(gltf, decor_gen4)
            self.assertEqual(len(lights_g4), 1)
            self.assertEqual(lights_g4[0]["colour"], [0.5, 0.8, 1.0])

            decor_h1 = [
                {
                    "id": "bg_terrain",
                    "materials": [
                        {"parent": "fallback"},
                        {
                            "scalars": {"HasSelfIllum": 1.0},
                            "vectors": {"SelfOn0": [1.0, 0.9, 0.8, 1.0]},
                            "textures": {"SelfIllumMap": "/Game/T/h1_panel.h1_panel"},
                        },
                    ],
                }
            ]
            lights_h1 = gen_ce_level.emissive_fixture_lights(gltf, decor_h1)
            self.assertEqual(len(lights_h1), 1)
            self.assertEqual(lights_h1[0]["colour"], [1.0, 0.9, 0.8])

    def test_h3_sky_sun_prefers_sky_lights_before_atmo_fallback(self):
        def run_spec(sky_entry):
            with tempfile.TemporaryDirectory() as td:
                with open(os.path.join(td, "materials.json"), "w", encoding="utf-8") as f:
                    json.dump(
                        {
                            "water_mat": {
                                "shader_class": "swat",
                                "shader": {"shader_class": "swat", "h3_water": {"water_murkiness": 0.5}},
                            }
                        },
                        f,
                    )
                with open(os.path.join(td, "placement.json"), "w", encoding="utf-8") as f:
                    json.dump({"entries": [sky_entry]}, f)
                scene = os.path.join(td, "scene.gltf")
                with open(scene, "w", encoding="utf-8") as f:
                    json.dump({"materials": [{"name": "water_mat", "extras": {"halo": {"material": "water_mat"}}}]}, f)
                dest = os.path.join(td, "spec.json")
                argv = sys.argv
                sys.argv = ["ce_material_spec.py", td, "test", dest, scene]
                try:
                    ce_material_spec.main()
                finally:
                    sys.argv = argv
                with open(dest, "r", encoding="utf-8") as f:
                    return json.load(f)

        spec_pref = run_spec(
            {
                "kind": "sky",
                "lights": [{"direction": [0.0, 1.0, 0.0]}],
                "h3_atmospheres": [{"sun_direction": [1.0, 0.0, 0.0]}],
            }
        )
        water_pref = next(m for m in spec_pref["materials"] if m["parent"].endswith("M_CE_H3Water"))
        self.assertEqual(water_pref["vectors"]["SunDir"][:3], [0.0, -1.0, 0.0])

        spec_fb = run_spec(
            {
                "kind": "sky",
                "lights": [],
                "h3_atmospheres": [{"sun_direction": [0.6, 0.8, 0.0]}],
            }
        )
        water_fb = next(m for m in spec_fb["materials"] if m["parent"].endswith("M_CE_H3Water"))
        self.assertEqual(water_fb["vectors"]["SunDir"][:3], [0.6, -0.8, 0.0])


if __name__ == "__main__":
    unittest.main()
