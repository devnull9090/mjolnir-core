"""A shared model can draw a different overlay at each staged placement."""
import contextlib
import io
import json
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch

from PIL import Image

import ce_material_spec
from cooked_map_container import cooked_map_container
import gen_ce_level
from h2_physics_props import prop_slots
import merge_ce_scene
from prop_lit import PROP_OVERLAY, prop_looks


def triangle(name, halo):
    return {"pos": [[0, 0, 0], [1, 0, 0], [0, 0, 1]], "nrm": [[0, 1, 0]] * 3,
            "idx": [0, 1, 2], "tan": [[1, 0, 0, 1]] * 3, "uv0": [[0, 0]] * 3,
            "uv1": [[0, 0]] * 3, "inc": [[0, 1, 0]] * 3, "material": name, "extras": {"halo": halo}}


class PropStencilTests(unittest.TestCase):
    def setUp(self):
        work = tempfile.TemporaryDirectory()
        self.addCleanup(work.cleanup)
        self.root = Path(work.name)
        (self.root / "bsp").mkdir()
        textures = self.root / "textures"
        textures.mkdir()
        self.frames = [{"raw": stem + ".png", "overlay": stem + "__overlay.png"}
                       for stem in ("paint", "paint_1", "paint_2")]
        for i, frame in enumerate(self.frames):
            for name in frame.values():
                Image.new("RGB", (4, 4), (i * 50, 0, 0)).save(textures / name)
        base = self.frames[0]["overlay"]
        self.shader = {"shader_class": "schi", "base_map": base, "h2_stencils": self.frames,
                       "tag": {"maps": [{"map": {"file": base}, "map_u_scale": 2.0}]}}
        self.write("manifest.json", {"source": "halo2_mcc"})
        self.write("materials.json", {"label": {"shader": self.shader, "alpha_mode": "BLEND"},
                                      "wall": {"shader": {"shader_class": "senv", "base_map": "paint.png", "detail": {}}}})
        merge_ce_scene.write_gltf([triangle("wall__lm0", {"material": "wall", "lightmap_index": 0,
                                                           "lightmap_texture": "paint.png"})],
                                  str(self.root / "bsp/bsp_0.gltf"))
        merge_ce_scene.write_gltf([triangle("label", {"material": "label"})], str(self.root / "box.gltf"))
        self.entries = [{"kind": "crate", "model": "box.gltf", "asset": "box", "pos": [n + 1, 0, 0],
                         "h2_stencils": {"label": {"image": i, "base": base, "raw": self.frames[i]["raw"]}}}
                        for n, i in enumerate([2, 0, 2, 1])]

    def write(self, file, data):
        path = self.root / file
        path.write_text(json.dumps(data), encoding="utf-8")
        return str(path)

    def convert(self, entries, moving=()):
        self.write("placement.json", {"entries": entries})
        args = []
        if moving:
            model = self.write("prop.gltf", {"materials": [{"name": "label__lmobj"}]})
            plan = {"types": [{"asset": "box", "placements": moving, "gltf": model}], "skip_entries": moving}
            args = ["--prop-plan", self.write("plan.json", plan)]
        scene = str(self.root / "scene.gltf")
        spec = self.root / "materials.spec.json"
        with contextlib.redirect_stdout(io.StringIO()):
            with patch.object(sys, "argv", ["merge", str(self.root), scene, *args]):
                merge_ce_scene.main()
            with patch.object(sys, "argv", ["spec", "--code", "TST", *args, str(self.root), "test", str(spec), scene]):
                ce_material_spec.main()
        doc = json.loads(spec.read_bytes())
        return ({s["name"]: s["material"] for s in doc["slots"] if s["name"].startswith("label")},
                {s["name"] for s in doc["textures"]})

    def test_static_placements_share_one_slot_per_image_in_either_order(self):
        slots, textures = self.convert(self.entries)
        self.assertEqual((slots, textures), self.convert(self.entries[::-1]))
        self.assertEqual(len(slots), 3)
        for i, frame in enumerate(self.frames):
            slot = slots["label" + (f"__stencil{i}" if i else "") + "__lmobj"]
            self.assertEqual(slot["textures"]["Map0"].split(".")[-1], "T_" + Path(frame["overlay"]).stem)
            self.assertEqual(slot["vectors"]["Stage0Xform"][0], 2)
        self.assertNotIn("T_paint_n2", textures)

    def test_moving_placements_use_raw_frames_without_splitting_the_mesh_or_simulation(self):
        slots, textures = self.convert(self.entries, [0, 1, 2])
        self.assertEqual(set(slots), {"label__lmobj", "label__stencil1__lmobj"})
        self.assertIn("T_paint_n2", textures)
        self.assertNotIn("T_paint_n1", textures)
        spec = {"placements": [0, 1, 2], "actor_class": "actor", "mesh": "mesh", "crate": "tag",
                "death_fx": {"systems": ["fx"]}}
        level = {"blam": {"objects": []}}
        decor = [{"mesh": "mesh", "materials": [slots["label__lmobj"]]}]
        gen_ce_level.add_physics_props(level, decor, self.write("props.json", [spec]),
                                       {"entries": self.entries}, lambda v: v, None, (0, 0, 0))
        self.assertEqual([o["tag"] for o in level["blam"]["objects"]], ["tag"] * 3)
        self.assertFalse(decor)
        self.assertEqual(len(level["dress"]), 2)
        for look, positions, name in zip(level["dress"], [[1, 3], [2]], ["T_paint_n2", "T_paint"]):
            self.assertEqual(look["mesh"], "mesh")
            self.assertEqual(look["death_fx"], spec["death_fx"])
            self.assertEqual([p[0] for p in look["spawns"]], positions)
            self.assertEqual(look["materials"][0]["parent"], PROP_OVERLAY)
            self.assertTrue(look["materials"][0]["textures"]["Map0"].endswith(f"/{name}.{name}"))

    def test_opaque_static_stencils_draw_raw_paint_and_preserve_alpha_labels(self):
        self.shader["h2_template"] = "overlay"
        self.shader["tag"]["maps"][0]["map_u_scale"] = 1.0
        self.write("materials.json", {"label": {"shader": self.shader, "alpha_mode": "BLEND"}})
        # Bright paint is absent from the converted darkening overlay.
        Image.new("RGBA", (4, 4), (243, 184, 130, 255)).save(self.root / "textures/paint_2.png")
        Image.new("RGBA", (4, 4), (0, 0, 0, 0)).save(self.root / "textures/paint_2__overlay.png")
        Image.new("RGBA", (4, 4), (255, 255, 255, 128)).save(self.root / "textures/paint_1.png")
        slots, textures = self.convert(self.entries)
        spec = json.loads((self.root / "materials.spec.json").read_bytes())
        self.assertIn("T_paint_n2", textures)
        self.assertIn("T_paint_n2", spec["h2_stencil_textures"])
        self.assertNotIn("T_paint_n1", textures)
        first = slots["label__lmobj"]
        alpha = slots["label__stencil1__lmobj"]
        last = slots["label__stencil2__lmobj"]
        scaled = dict(last, vectors={"Stage0Xform": [2, 1, 0, 0]})
        layers = dict(last, textures={**last["textures"], "Map1": "detail"})
        animated = dict(last, vectors={**last["vectors"], "Stage0UAnim": [1, 2, 0, 0]})
        multi = dict(last, scalars={"StageCount": 2})
        materials = [first, alpha, last, scaled, layers, animated, multi, None]
        gen_ce_level.apply_static_stencils([{"materials": materials}], spec["h2_stencil_paint"])
        self.assertEqual(materials[0]["parent"], PROP_OVERLAY)
        self.assertTrue(materials[0]["textures"]["Map0"].endswith("/T_paint.T_paint"))
        self.assertEqual(materials[2]["parent"], PROP_OVERLAY)
        self.assertTrue(materials[2]["textures"]["Map0"].endswith("/T_paint_n2.T_paint_n2"))
        self.assertIs(materials[1], alpha)
        self.assertEqual(materials[3:], [scaled, layers, animated, multi, None])

    def test_older_prop_upgrade_can_start_from_a_nonzero_static_image(self):
        entries = self.entries[2:]
        slots, _ = self.convert(entries)
        self.assertNotIn("label__lmobj", slots)
        model = {"materials": [{"name": "label"}]}
        aliases = prop_slots(model, entries[0], slots)
        material = slots[model["materials"][0]["name"]]
        looks = list(prop_looks(entries, [[1], [2]], [material], {"h2_stencil_aliases": aliases}))
        self.assertEqual([l["materials"][0]["textures"]["Map0"].split(".")[-1] for l in looks],
                         ["T_paint_n2", "T_paint_n1"])

    def test_stale_stage_does_not_silently_substitute_image_zero(self):
        with self.assertRaisesRegex(ValueError, "Missing stencil image"):
            ce_material_spec.stencil_shader(self.shader, 3)
        (self.root / "textures/paint_2.png").unlink()
        with self.assertRaisesRegex(ValueError, "Missing stencil texture"):
            self.convert(self.entries, [0])

    def test_texture_only_cook_requires_the_raw_and_baked_images(self):
        self.convert(self.entries, [0, 1, 2])
        images = {"T_paint", "T_paint_n2", "T_paint__overlay", "T_paint_1__overlay"}
        files = {f"MJOLNIR/Maps/TST/Textures/{i}" for i in images}
        with patch("machine_instances.listing", return_value=files) as listing:
            result = cooked_map_container(self.root, "TST", staged="paks")
            self.assertEqual(result.name, "pakchunk985-MJOLNIRCOOK-TST_P")
            listing.assert_called_once_with("paks", f"pakchunk{ce_material_spec.cook_chunk('TST')}-")
            work = self.root / "refresh"
            work.mkdir()
            (work / (result.name + ".utoc")).touch()
            for name in ("T_paint_n2", "T_paint_1__overlay"):
                listing.return_value = files - {f"MJOLNIR/Maps/TST/Textures/{name}"}
                with self.assertRaisesRegex(ValueError, name):
                    cooked_map_container(self.root, "TST", staged="paks")
                self.assertEqual(cooked_map_container(self.root, "TST", refresh=work), result)
