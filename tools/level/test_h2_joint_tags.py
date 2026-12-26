"""Exercise PHMO and damage assembly without the game or any tag assets."""
import os
import sys
import unittest

import numpy as np

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from h2_joint_tags import _shape_inertia, crate_fields, model, physics, radius  # noqa: E402
from h2_jointed import NODE_NAMES, REGION_NAMES  # noqa: E402


def cube():
    # All eight corners, packed four at a time in the source layout.
    return {"material": 0, "mass": 2, "volume": 8, "friction": 0.8, "restitution": 0.2,
            "radius": 0, "center": [0, 0, 0], "half": [1, 1, 1], "vertices": 8,
            "vectors": [[[x] * 4, [-1, 1, -1, 1], [-1, -1, 1, 1]] for x in (-1, 1)],
            "planes": [[1, 0, 0, -1], [-1, 0, 0, -1], [0, 1, 0, -1], [0, -1, 0, -1],
                       [0, 0, 1, -1], [0, 0, -1, -1]]}


def assembly():
    f = {"scale": 1, "forward": [1, 0, 0], "left": [0, 0, 1], "up": [0, -1, 0], "position": [0, 0, 0]}
    h = {"frame_a": f, "frame_b": f, "friction": 0, "min": 0, "max": 120}
    b = {"shape": [4, 0], "offset": [0, 0, 0], "radius": 2, "center": [0, 0, 0], "motion": 2,
         "inertia": np.eye(3).tolist(), "inertia_scale": 1, "linear_damping": 0, "angular_damping": 0.05,
         "size": 6, "mass": 2}
    return {
        "nodes": [{"parent": parent, "position": [0, 0, 0], "rotation": [0, 0, 0, 1]} for parent in (-1, 0, 0)],
        "bodies": [dict(b, node=1), dict(b, node=2, motion=5, offset=[0, 0, 4], shape=[4, 1]),
                   dict(b, node=0, motion=5, shape=[4, 2])],
        "joints": [dict(h, a=1, b=0, edge=0)],
        "edges": [{"a": 1, "b": 0, "joint": 0, "rigid": True, "quiet": False, "friction": 0}, {"a": 2, "b": 0}],
        "collision": [{"node": i, "material": 0, "region": "deck"} for i in range(3)],
        "materials": [{"game_material": "hard_metal_thin", "section": -1}],
        "release": {"section": 0, "section_count": 1, "indirect": 0, "threshold": 0, "vitality": 20, "fraction": 1,
                    "region": "", "state": 0, "joint": 0},
        "polyhedra": [cube(), cube(), cube()], "boxes": [], "children": [], "deactivation": [1, 1], "mass": 6,
    }


class JointTags(unittest.TestCase):
    def test_nested_dynamic_bodies_use_the_animated_leader_names(self):
        rig = assembly()
        rig["nodes"][2]["parent"] = 1
        rig["bodies"][1]["motion"] = 2
        _, sets = physics(rig)
        self.assertIn("nodes[1].name=root", sets)
        self.assertIn("nodes[2].name=platform", sets)
        self.assertIn("nodes[2].parent=#1", sets)

    def test_whole_assembly_uses_the_deck_node_and_two_fixed_anchors(self):
        rig = assembly()
        args, sets = physics(rig)
        self.assertIn("node edges[1].constraints=", args)
        self.assertIn("node edges[0].constraints[0].limited hinge motors=", args)
        self.assertIn("node edges[0].constraints[0].flags=is rigid", sets)
        self.assertIn("limited hinge constraints[0].limit min angle=-120", sets)
        self.assertIn("limited hinge constraints[0].limit max angle=0", sets)
        self.assertIn("rigid bodies[0].node=#1", sets)
        self.assertIn("rigid bodies[0].motion type=box", sets)
        self.assertIn("rigid bodies[1].motion type=fixed", sets)
        self.assertIn("rigid bodies[2].motion type=fixed", sets)
        self.assertIn("regions[1].permutations[0].rigid bodies[0].rigid body=#0", sets)
        self.assertIn("polyhedron four vectors=6", args)
        self.assertIn("polyhedron plane equations=18", args)
        self.assertEqual(radius(rig), 6)

    def test_crate_uses_the_authored_impulse_scale_including_zero(self):
        rig = assembly()
        original = crate_fields(rig)
        self.assertEqual(original, ["--set", "object.bounding radius=6.0", "--set", "object.bounding offset=(0,0,0)"])
        for scale in (0, 0.1, 1):
            rig["acceleration_scale"] = scale
            physics(rig)
            self.assertEqual(crate_fields(rig), original + [
                "--set", f"object.horizontal acceleration scale={scale}",
                "--set", f"object.vertical acceleration scale={scale}",
                "--set", f"object.angular acceleration scale={scale}",
            ])
        for invalid in (-1, None, float("nan"), float("inf"), True):
            rig["acceleration_scale"] = invalid
            with self.assertRaisesRegex(ValueError, "acceleration scale"):
                physics(rig)

    def test_damage_loosens_the_named_joint_without_destroying_the_crate(self):
        rig = assembly()
        rig["materials"][0]["section"] = 0
        _, sets = model(rig, "crate")
        self.assertIn("animation=jmad:crate", sets)
        self.assertIn("damage info.maximum vitality=20", sets)
        self.assertIn("damage info.indirect damage section=#0", sets)
        self.assertIn("model materials[0].damage section=#0", sets)
        self.assertIn("damage info.damage constraints[0].physics model constraint name=" + NODE_NAMES[1], sets)
        response = "damage info.damage sections[0].instant responses[0]"
        self.assertIn(response + ".constraint damage type=loosen entire group", sets)
        self.assertIn(response + ".constraint/group name=" + NODE_NAMES[1], sets)
        self.assertIn(response + ".flags=none", sets)
        self.assertIn(response + ".damage effect.transition damage effect=none", sets)

    def test_indirect_only_steel_latch_can_still_release_after_rifle_hits(self):
        rig = assembly()
        args, values = model(rig, "crate")
        fields = dict(f.split("=", 1) for f in values)
        responses = "damage info.damage sections[0].instant responses"
        self.assertIn(responses + "=" + ",".join(["2"] * 16), args)
        self.assertEqual(float(fields["damage info.maximum vitality"]), 16 * 20)
        self.assertEqual(fields["damage info.indirect material name"], "hard_metal_thin")
        for prefix in ("model materials[0]", "materials old[0]"):
            self.assertEqual(fields[prefix + ".material name"], "hard_metal_thin")
            self.assertEqual(fields[prefix + ".global material name"], "energy_shield_solid")
            self.assertEqual(fields[prefix + ".damage section"], "#0")
        for i in range(16):
            r = f"{responses}[{i}]"
            self.assertEqual(fields[r + ".flags"], "can refire")
            self.assertEqual(fields[r + ".custom response behavior"], "plays if labels differ")
            self.assertEqual(fields[r + ".custom response label"], "bullet")
            self.assertEqual(float(fields[r + ".damage threshold"]), 1 - (i + 1) / 16)
            self.assertEqual(float(fields[r + ".total damage threshold"]), 1 / 16)
            self.assertEqual(fields[r + ".constraint damage type"], "loosen entire group")
            for block in ("region_transitions", "response damage transfers", "seat eject"):
                self.assertIn(f"{r}.{block}=", args)
        self.assertEqual(rig, assembly())

    def test_other_materials_and_release_thresholds_are_unmodified(self):
        for field, value in (("game_material", "wood"), ("threshold", 0.25), ("section", 0)):
            rig = assembly()
            if field == "threshold":
                rig["release"][field] = value
            else:
                rig["materials"][0][field] = value
            _, values = model(rig, "crate")
            self.assertFalse(any("custom response" in k or "energy_shield" in k for k in values))
            self.assertIn("damage info.maximum vitality=20", values)
            self.assertIn("model materials[0].damage section=" + ("#0" if field == "section" else "none"), values)

    def test_world_anchor_and_a_second_quiet_joint_do_not_share_a_weld(self):
        rig = assembly()
        rig["joints"][0].update(b=-1, max=75)
        rig["edges"][0].update(b=-1)
        rig["joints"].append(dict(rig["joints"][0], a=2, b=1, edge=1, min=-37.5, max=0))
        rig["edges"][1].update(b=1, joint=1, rigid=False, quiet=True, friction=0)
        rig["collision"][2]["region"] = "pin"
        rig["release"].update(region="pin", state=4, section=1, section_count=2, indirect=1, threshold=0.2)
        rig["materials"].append({"game_material": "hard_metal_thick", "section": 1})
        rig["collision"][2]["material"] = 1
        _, ph = physics(rig)
        self.assertIn("node edges[0].node b=none", ph)
        self.assertIn("node edges[1].constraints[0].flags=disable effects", ph)
        self.assertIn("limited hinge constraints[0].limit min angle=-75", ph)
        self.assertIn("limited hinge constraints[0].limit max angle=0", ph)
        self.assertIn("limited hinge constraints[1].limit min angle=0", ph)
        self.assertIn("limited hinge constraints[1].limit max angle=37.5", ph)
        _, hlmt = model(rig, "crate")
        self.assertIn("model materials[1].damage section=#0", hlmt)
        response = "damage info.damage sections[0].instant responses[0]"
        self.assertIn(response + ".damage threshold=0.2", hlmt)
        self.assertIn(response + ".region_transitions[0].region=" + REGION_NAMES[2], hlmt)
        state = "variants[0].regions[2].permutations[0].states[0]"
        self.assertIn(state + ".state=destroyed", hlmt)
        self.assertIn(state + ".permutation name=", hlmt)
        self.assertIn(state + ".runtime permutation index=-1", hlmt)

    def test_only_the_vital_support_uses_the_primary_damage_section(self):
        rig = assembly()
        rig["materials"][0]["section"] = 0
        rig["materials"].extend([{"game_material": "hard_metal_thick", "section": -1},
                                 {"game_material": "hard_metal_thick", "section": 1}])
        rig["collision"][1]["material"] = 1
        rig["collision"][2].update(region="support", material=2)
        rig["release"].update(region="support", state=4, section=1, section_count=2, indirect=1, threshold=0.75)
        args, values = model(rig, "crate")
        self.assertIn("damage info.damage sections=0", args)
        self.assertIn("damage info.indirect damage section=#0", values)
        for block in ("model materials", "materials old"):
            for i, expected in enumerate(("none", "none", "#0")):
                self.assertIn(f"{block}[{i}].damage section={expected}", values)
        self.assertIn("damage info.damage sections[0].instant responses[0].damage threshold=0.75", values)
        self.assertEqual(rig["release"]["section"], 1)
        self.assertEqual([m["section"] for m in rig["materials"]], [0, -1, 1])

        for change in ({"indirect": -1}, {"fraction": 0.5}, {"region": ""}):
            other = dict(rig, release={**rig["release"], **change})
            args, values = model(other, "crate")
            self.assertIn("damage info.damage sections=0,0", args)
            self.assertIn("model materials[2].damage section=#1", values)
        rig["collision"][0]["material"] = 2
        self.assertIn("damage info.damage sections=0,0", model(rig, "crate")[0])

    def test_asymmetric_and_symmetric_travel_keep_the_same_rest_frame(self):
        rig = assembly()
        for start, end in [(-80, 80), (-14, 47)]:
            rig["joints"][0].update(min=start, max=end)
            _, values = physics(rig)
            hinge = "limited hinge constraints[0]"
            self.assertIn(f"{hinge}.limit min angle={-end}", values)
            self.assertIn(f"{hinge}.limit max angle={-start}", values)
            self.assertIn(f"{hinge}.constraint bodies.a up=(0, -1, 0)", values)
            self.assertIn(f"{hinge}.constraint bodies.b up=(0, -1, 0)", values)

    def test_world_anchor_uses_the_pose_chain_but_a_body_keeps_its_own_frame(self):
        rig = assembly()
        rig["nodes"][0].update(position=[4, 5, 6], rotation=[0, 0, 1, 0])
        rig["nodes"][1]["position"] = [1, 2, 3]
        joint = rig["joints"][0]
        joint["frame_a"] = {**joint["frame_a"], "position": [2, 4, 1]}
        joint["frame_b"] = {**joint["frame_b"], "position": [7, 8, 9]}
        prefix = "limited hinge constraints[0].constraint bodies."
        _, body = physics(rig)
        self.assertIn(prefix + "b position=(7, 8, 9)", body)
        self.assertIn(prefix + "b up=(0, -1, 0)", body)
        joint["b"] = rig["edges"][0]["b"] = -1
        _, world = physics(rig)
        self.assertIn(prefix + "a position=(2, 4, 1)", world)
        self.assertIn(prefix + "b position=(1, -1, 10)", world)
        self.assertIn(prefix + "b forward=(-1, 0, 0)", world)
        self.assertIn(prefix + "b left=(0, 0, 1)", world)
        self.assertIn(prefix + "b up=(0, 1, 0)", world)
        self.assertEqual(joint["frame_b"]["position"], [7, 8, 9])

    def test_invalid_graph_and_ambiguous_region_fail_before_baking(self):
        for key, value in (("joint", 1), ("section", -1), ("region", "deck")):
            rig = assembly()
            rig["release"].update({key: value}, state=4)
            with self.assertRaises(ValueError):
                physics(rig)
        rig = assembly()
        rig["edges"][0]["rigid"] = False
        with self.assertRaises(ValueError):
            model(rig, "crate")

    def test_mass_distribution_is_rebuilt_from_geometry(self):
        s = cube()
        center, tensor = _shape_inertia(s)
        np.testing.assert_allclose(center, [0, 0, 0], atol=1e-9)
        np.testing.assert_allclose(tensor, np.eye(3) * 2 / 3, atol=1e-9)
        s["planes"].pop()
        with self.assertRaises(ValueError):
            _shape_inertia(s)


if __name__ == "__main__":
    unittest.main()
