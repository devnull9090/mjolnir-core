"""A Halo 2 machine placement's flags and device groups reach the
simulation's placement; a part moves from the pose its mesh is drawn in."""
import copy
import json
from pathlib import Path
import struct
from tempfile import TemporaryDirectory
import unittest
from unittest import mock

import numpy as np

import gen_ce_level
import h2_door_machines
import machine_containers
from h2_door_machines import moving_parts, node_matrices, placement_flags, rest_matrices, root_frames
from h2_lift_cycle import LiftCycle


class RestPoseTests(unittest.TestCase):
    # A sliding half door modelled open at y = -1.5 (its rest pose), which
    # an offset of +1 closes at frame 0 and +0.25 opens again by the last.
    door = {
        "anchor": "rest",
        "nodes": [{"name": "root", "parent": -1, "t": [0, 0, 0], "r": [0, 0, 0, 1]},
                  {"name": "half", "parent": 0, "t": [0, -1.5, 0], "r": [0, 0, 0, 1]}],
        "poses": [[[[0, 0, 0], [0, 0, 0, 1]], [[0, 1.0, 0], [0, 0, 0, 1]]],
                  [[[0, 0, 0], [0, 0, 0, 1]], [[0, 0.25, 0], [0, 0, 0, 1]]]],
    }

    def test_a_part_moves_from_its_rest_pose(self):
        frames = [node_matrices(self.door, f) for f in range(2)]
        rests = rest_matrices(self.door)
        self.assertEqual(moving_parts(self.door, frames, rests), [(1, None)])
        root = root_frames(frames, 1, np.zeros(3), rests[1])
        # At frame 0 the mesh drawn at rest is carried +1 along y (closed).
        self.assertTrue(np.allclose(root[0][1], [0, 1.0, 0]))
        self.assertTrue(np.allclose(root[1][1], [0, 0.25, 0]))

    def test_a_part_starting_at_rest_does_not_move_at_frame_0(self):
        # Halo 2's doors: frame 0 is the rest pose.
        door = {**self.door, "poses": [[[[0, 0, 0], [0, 0, 0, 1]], [[0, 0, 0], [0, 0, 0, 1]]],
                                       self.door["poses"][1]]}
        frames = [node_matrices(door, f) for f in range(2)]
        root = root_frames(frames, 1, np.zeros(3), rest_matrices(door)[1])
        self.assertTrue(np.allclose(root[0][1], [0, 0, 0]))


class MovingSolidTests(unittest.TestCase):
    def setUp(self):
        from test_h2_joint_tags import cube
        self.solid = {"shape": cube(), "node": 1, "name": "half", "game_material": "hard_metal_thick"}

    def test_vertices_and_planes_move_together_in_the_root_frame(self):
        original = copy.deepcopy(self.solid)
        rest = np.eye(4)
        rest[:3, :3] = [[0, -1, 0], [1, 0, 0], [0, 0, 1]]
        offset = [0.25, -0.75, 0.5]
        vertices, args, sets = h2_door_machines.machine_convex(self.solid, rest, offset)
        self.assertEqual(self.solid, original)
        self.assertTrue(np.allclose(vertices[0], [1.25, -1.75, -0.5]))
        self.assertIn("polyhedron plane equations[0].plane equations=(0, 1, 0)", sets)
        self.assertIn("polyhedron plane equations[0].havok w plane equations=-0.25", sets)
        self.assertIn("polyhedra[0].aabb center=(0.25, -0.75, 0.5)", sets)
        self.assertIn("polyhedron four vectors=2", args)
        self.assertIn("polyhedron plane equations=6", args)
        self.assertIn("materials[0].global material name=hard_metal_thick", sets)
        for i in range(2):
            self.assertIn(f"rigid bodies[{i}].shape reference.shape type=polyhedron", sets)
            self.assertIn(f"rigid bodies[{i}].shape reference.shape=#0", sets)

    def test_reject_broken_vertex_spans_planes_and_nonfinite_shapes(self):
        for change in ({"vertices": 9}, {"planes": []}, {"radius": float("nan")}, {"radius": -0.1}):
            body = dict(self.solid, shape=dict(self.solid["shape"], **change))
            with self.assertRaisesRegex(ValueError, "invalid machine convex"):
                h2_door_machines.machine_convex(body, np.eye(4), [0, 0, 0])
        self.solid["shape"]["planes"][0][3] = 1
        with self.assertRaisesRegex(ValueError, "outside convex shape"):
            h2_door_machines.machine_convex(self.solid, np.eye(4), [0, 0, 0])

    def build(self, **fields):
        door = dict(RestPoseTests.door, seconds=1.5, **fields)
        entry = {"asset": "objects\\machine", "h2_door": door}
        with TemporaryDirectory() as work:
            Path(work, "sample.model_animation_graph").write_bytes(b"sample")
            with mock.patch.object(h2_door_machines.tempfile, "mkdtemp", return_value=work), \
                    mock.patch.object(h2_door_machines.subprocess, "run") as run, \
                    mock.patch.object(h2_door_machines, "pose_resource", return_value=b"pose"):
                tags = h2_door_machines.build_tags(work, entry, "AAA", work, "cli", "")
            return tags, [c.args[0] for c in run.call_args_list]

    def test_hull_has_closed_outward_faces_and_references_each_face(self):
        hull = h2_door_machines.convex_collision(self.solid["shape"])
        arrays = hull["arrays"]
        self.assertEqual([n for n, _ in arrays], [6, 6, 6, 6, 0, 6, 12, 8])
        triangles = np.asarray(h2_door_machines.ce_scenario.triangles(hull))
        self.assertEqual(triangles.shape, (12, 3, 3))
        a, b, c = triangles.transpose(1, 0, 2)
        self.assertTrue(np.allclose(np.sum(np.cross(b - a, c - a) * a, axis=1), 4))
        for plane, back, front in struct.iter_unpack("<iii", arrays[0][1]):
            self.assertEqual(back, plane + 1 if plane < 5 else -1)
            leaf = front + (1 << 31)
            self.assertLess(leaf, 6)
            _, count, ref = struct.unpack_from("<Hhi", arrays[2][1], 8 * leaf)
            self.assertEqual(count, 1)
            ref_plane, surface = struct.unpack_from("<ii", arrays[3][1], 8 * ref)
            self.assertEqual((ref_plane, surface + (1 << 31)), (plane, plane))

    def test_open_duplicate_and_interior_planes_do_not_make_a_solid(self):
        shape = self.solid["shape"]
        planes = shape["planes"]
        for change in (planes[:-1], planes + [planes[0]], planes[:-1] + [[0, 0, 1, 0]]):
            with self.subTest(planes=len(change)), self.assertRaises(ValueError):
                h2_door_machines.convex_collision(dict(shape, planes=change))

    def test_physics_and_collision_both_use_the_existing_machine(self):
        plain, old = self.build()
        solid, new = self.build(physics_shape=self.solid)
        self.assertEqual(len(plain), len(solid))
        self.assertEqual(plain[0]["tag"], solid[0]["tag"])
        self.assertEqual([n[-1] for n in plain[0]["containers"]], ["J", "H"])
        self.assertEqual([n[-1] for n in solid[0]["containers"]], ["J", "C", "P", "H"])
        self.assertIn("physics_model=none", old[-1])
        self.assertIn("physics_model=phmo:" + plain[0]["tag"], new[-1])
        self.assertIn("collision model=coll:" + plain[0]["tag"], new[-1])
        self.assertEqual(sum("physics_model" in args for args in new), 1)
        self.assertEqual(sum("collision_model" in args for args in new), 1)
        self.assertEqual(sum("machine-collision" in args for args in new), 1)

    def test_two_placements_keep_one_set_of_tags_in_both_pack_paths(self):
        solid, _ = self.build(physics_shape=self.solid)
        stems = solid[0]["containers"]
        with TemporaryDirectory() as work:
            root = Path(work)
            machines = root / "machines"
            machines.mkdir()
            for stem in stems:
                for ext in ("utoc", "ucas"):
                    (machines / f"{stem}_P.{ext}").touch()
            doors = root / "doors.json"
            doors.write_text(json.dumps([{"machines": solid}] * 2), encoding="utf-8")
            for config, parent in (({}, machines), ({"doors": str(doors)}, root)):
                packed = machine_containers.map_tag_containers("AAA", config, work)
                self.assertCountEqual([Path(path) for path, _ in packed], [parent / f"{s}_P" for s in stems])
                self.assertCountEqual([Path(machine_containers.pack_path(name)) for _, name in packed],
                                      [Path("machines", f"{s}_P") for s in stems])

    def test_unmatched_or_static_node_cannot_claim_a_moving_body(self):
        for wrong in ({"node": 0}, {"node": 99}, {"name": "other"}):
            with self.assertRaisesRegex(ValueError, "machine physics"):
                self.build(physics_shape=dict(self.solid, **wrong))

    def test_existing_bsp_always_takes_precedence(self):
        # Reach and Halo 3 use the same machine builder. An existing BSP
        # must reach the ordinary collision pipeline even with stale metadata.
        door = dict(RestPoseTests.door, collision=[{"node": 1, "bsp": "existing.bsp.json"}],
                    physics_shape={"node": 99})
        parts = moving_parts(door, [node_matrices(door, i) for i in range(2)], rest_matrices(door))
        self.assertEqual(parts, [(1, "existing.bsp.json")])
        self.assertIsNone(h2_door_machines.physics_for_parts(door, parts))


class DoorTimingTests(unittest.TestCase):
    def test_compiled_rates_and_opening_delay_reach_the_machine(self):
        args = h2_door_machines.machine_sets({
            "type": 0, "door_open_time": 2.5, "automatic_radius": 3.25,
            "position_acceleration": 4.0, "depowered_speed": 0.0,
            "depowered_acceleration": 900.0, "delay_seconds": 0.5,
        }, 0.25)
        self.assertEqual(args[::2], ["--set"] * 8)
        fields = dict(s.split("=") for s in args[1::2])
        self.assertEqual({k: float(v) for k, v in fields.items()}, {
            "type": 0, "door open time": 2.5, "device.automatic activation radius": 3.25,
            "device.position transition time": 4.0, "device.position acceleration time": 4.0,
            "device.depowered position transition time": 0.0,
            "device.depowered position acceleration time": 900.0, "device.delay time": 0.5,
        })

    def test_older_staging_and_non_door_motion_keep_their_defaults(self):
        for kind in ({"type": 0}, {"type": 0, "delay_seconds": -1, "position_acceleration": np.nan},
                     {"type": 1, "position_acceleration": 1}, {"type": 2, "delay_seconds": 1}):
            args = h2_door_machines.machine_sets(kind, 5.0)
            self.assertIn("device.position transition time=0.200000", args)
            self.assertFalse(any("acceleration" in arg or "delay" in arg for arg in args))


class PlacementFlagTests(unittest.TestCase):
    def test_a_switch_only_door_keeps_its_flag(self):
        # Containment's base gates: doors that do not operate automatically.
        entry = {"h2_device": {"position_group": 0, "device_flags": 0, "machine_flags": 1}}
        self.assertEqual(placement_flags(entry), {"device data.flags": "0x0", "machine data.flags": "0x1"})

    def test_a_staging_without_flags_sets_none(self):
        self.assertEqual(placement_flags({"h2_device": {"position_group": 0}}), {})
        self.assertEqual(placement_flags({}), {})


def build(entries, controls=(), code="ZAN"):
    """`h2_door_machines.build` over a map's placed machines, one stand-in
    machine tag each, with the CLI's calls recorded instead of run. Returns
    (every placement's build, [the arguments of each new-tag call])."""
    calls = []
    part = {"tag": "objects\\mjolnir\\part", "node": "part", "origin": [0, 0, 0], "root": [([0, 0, 0, 1], [0, 0, 0])],
            "containers": [], "m_sets": [], "m_name": "M", "reach": 1.0}
    cache = {"tags": {e["asset"]: [dict(part)] for e in entries}}
    with mock.patch.object(h2_door_machines.subprocess, "run", lambda args, **kw: calls.append(args)):
        built = [h2_door_machines.build("", e, list(controls), code, "", "mjolnir", cache) for e in entries]
    return built, calls


class AnimationCueTests(unittest.TestCase):
    def test_markers_move_with_the_placement(self):
        cue = {"sound": "click", "node": "part", "phase": 0.25, "offset": [1, 0, 2]}
        entry = {"asset": "wheel", "pos": [4, 3, 0], "rot": [np.pi / 2, 0, 0],
                 "h2_door": {"machine": {"type": h2_door_machines.GEAR}, "cues": [cue]}}
        (gear, plain), _ = build([entry, {"asset": "plain", "pos": [0, 0, 0]}])
        self.assertTrue(gear["cyclic"])
        self.assertEqual(gear["cues"], [{"sound": "click", "node": "part", "phase": 0.25,
                                          "pos": [1219.2, -1219.2, 609.6]}])
        self.assertNotIn("cues", plain)

    def test_repeated_lift_cues_keep_their_landing_if_the_carrier_is_missing(self):
        nodes = ["a", "b", "c", "d"]
        centers = np.array([[0., 0., z] for z in (0., 1., 2., 3.)])
        cycle = LiftCycle(nodes, centers, centers[:, None])
        tags = [dict(tag=n, node=n, origin=[0., i * .05, 0.], root=cycle.root(n), cycle=cycle,
                     containers=[], m_sets=[], m_name=n, reach=1.2341) for i, n in enumerate(nodes)]
        cue = dict(sound="click", node="a", phase=.5, offset=[0., 1., .25])
        door = dict(machine={"type": h2_door_machines.GEAR}, seconds=2.4, cues=[cue])
        entry = dict(asset="lift", pos=[1., 0., 0.], h2_door=door)
        with mock.patch.object(h2_door_machines.subprocess, "run") as run:
            result = h2_door_machines.build("", entry, [], "TST", "", "cli", {"tags": {"lift": tags}})
        self.assertEqual(len(run.call_args_list), 4)
        for call in run.call_args_list:
            self.assertIn("device.object.bounding radius=1.235", call.args[0])
        self.assertEqual(result["seconds"], 9.6)
        self.assertEqual([c["phase"] for c in result["cues"]], [.125, .375, .625, .875])
        self.assertEqual([c["node"] for c in result["cues"]], ["a", "d", "c", "b"])
        result.update(asset="lift", entry=1, at_cm=[304.8, 0., 0.])
        with TemporaryDirectory() as tmp, mock.patch.object(gen_ce_level, "event_group", return_value=["click"]):
            path = Path(tmp, "doors.json")
            path.write_text(json.dumps([result]), encoding="utf-8")
            level = {"blam": {"objects": []}}
            decor = [dict(id=n, mesh=n, door_part=dict(entry=1, node=n)) for n in nodes if n != "b"]
            gen_ce_level.add_doors(level, decor, path, None, "")
        cues = level["doors"][0]["cues"]
        for c in cues:
            self.assertEqual(c["pos"], [304.8, -304.8, 76.2])
            self.assertNotIn("attach_pos", c)
        for c, i in zip(cues, [0, 3, 2]):
            self.assertEqual(c["machine"]["class"], result["machines"][i]["class"])
            np.testing.assert_allclose(c["machine"]["offset"], [0, -304.8 + i * 15.24, 76.2 + i * 304.8])
        self.assertNotIn("machine", cues[-1])


class DeviceGroupTests(unittest.TestCase):
    # Zanzibar's house gate and its keypad, as staged.
    GATE = {"name": "gate", "initial": 0.0, "initial_value": 0.0, "flags": 1}
    device = {"power_group": -1, "position_group": 0, "position_group_name": "gate"}
    gate = {"asset": "house_gate", "pos": [0, 0, 0], "h2_device": device, "device_groups": {"position": GATE}}
    keypad = {"asset": "house_gate_control", "pos": [1, 0, 0], "h2_device": device,
              "device_groups": {"position": GATE}}

    def test_the_gate_and_its_keypad_use_the_once_only_group(self):
        (door,), _ = build([self.gate], [self.keypad])
        self.assertEqual([o["position_group"] for o in door["blam"]["objects"]], ["gate", "gate"])
        self.assertEqual(door["blam"]["device_groups"], [{"name": "gate", "initial_value": 0.0, "flags": 1}])

    def test_the_level_has_no_second_group_of_the_same_name(self):
        (door,), _ = build([self.gate], [self.keypad])
        level = {"blam": {"objects": door["blam"]["objects"], "device_groups": door["blam"]["device_groups"]}}
        placement = {"device_groups": [{"name": "gate", "initial_value": 0.0, "flags": 1}]}
        groups, _ = gen_ce_level.staged_device_groups_and_names(placement, level)
        self.assertEqual(groups, [{"name": "gate", "initial_value": 0.0, "flags": 1}])

    # Gemini's high lift: one group is its power and its position, and starts at 1.
    LIFT = {"name": "lift_power", "initial": 1.0, "initial_value": 1.0, "flags": 0}

    def test_the_high_lift_is_powered_by_its_group(self):
        lift = {"asset": "high_lift_effect", "pos": [0, 0, 0],
                "h2_device": {"power_group": 0, "power_group_name": "lift_power",
                              "position_group": 0, "position_group_name": "lift_power"},
                "device_groups": {"power": self.LIFT, "position": self.LIFT}}
        (door,), _ = build([lift], code="GEM")
        (machine,) = door["blam"]["objects"]
        self.assertEqual((machine["power_group"], machine["position_group"]), ("lift_power", "lift_power"))
        self.assertEqual(door["blam"]["device_groups"], [{"name": "lift_power", "initial_value": 1.0, "flags": 0}])

    def test_a_power_group_of_its_own_reaches_the_level(self):
        # Midship's scenario has a `big_door` and a `platform_power` with no
        # device in them; a gear in the second would have power and no position group.
        power = {"name": "platform_power", "initial": 0.0, "initial_value": 0.0, "flags": 0}
        gear = {"asset": "platform", "pos": [0, 0, 0],
                "h2_device": {"power_group": 1, "power_group_name": "platform_power", "position_group": -1},
                "device_groups": {"power": power}}
        (door,), _ = build([gear], code="MID")
        self.assertEqual(door["blam"]["objects"][0]["power_group"], "platform_power")
        self.assertNotIn("position_group", door["blam"]["objects"][0])
        self.assertEqual(door["blam"]["device_groups"], [{"name": "platform_power", "initial_value": 0.0, "flags": 0}])

    def test_two_groups_of_one_name_stay_two(self):
        # Containment's two gates have a group each; no map repeats a name,
        # but a scenario may.
        def gate(n):
            return {"asset": f"base_gate{n}", "pos": [n, 0, 0],
                    "h2_device": {"position_group": n, "position_group_name": "device_groups_2"},
                    "device_groups": {"position": {"name": "device_groups_2", "initial": 0.0, "flags": 0}}}
        doors, _ = build([gate(0), gate(1)], code="CNT")
        self.assertEqual([d["blam"]["objects"][0]["position_group"] for d in doors], ["device_groups_2", "cnt_group1"])
        self.assertEqual([g["name"] for d in doors for g in d["blam"]["device_groups"]],
                         ["device_groups_2", "cnt_group1"])

    def test_a_staging_without_the_starting_value_stops_the_build(self):
        # One made before the reader wrote it: Gemini's high lift would start
        # at 0, without power.
        old = {"asset": "high_lift_effect", "pos": [0, 0, 0],
               "h2_device": {"power_group": 0, "power_group_name": "lift_power", "position_group": -1}}
        with self.assertRaisesRegex(SystemExit, "cache stage"):
            build([old], code="GEM")

    def test_halo_3_keeps_its_numbered_group(self):
        # Bunkerworld's base group: Halo 3's staging names it apart.
        entry = {"asset": "shutter", "pos": [0, 0, 0], "h2_device": {"power_group": 0, "position_group": 1},
                 "h3_device_groups": {"power": {"name": "a", "initial": 1.0, "flags": 0},
                                      "position": {"name": "b", "initial": 0.0, "flags": 1}}}
        (door,), _ = build([entry], code="BNK")
        self.assertEqual(door["blam"]["objects"][0]["position_group"], "bnk_group1")
        self.assertNotIn("power_group", door["blam"]["objects"][0])
        self.assertEqual(door["blam"]["device_groups"], [{"name": "bnk_group1", "initial_value": 0.0, "flags": 1}])


def switch(group, x, kind=None):
    """A machine and its control of position group `group`, the control of
    `kind` ({type, trigger, call_value}, as staged)."""
    device = {"power_group": -1, "position_group": group}
    control = {"asset": "switch", "pos": [x, 0, 0], "h2_device": dict(device, **({"control": kind} if kind else {}))}
    return {"asset": f"gate{group}", "pos": [x, 1, 0], "h2_device": device}, control


class ControlTypeTests(unittest.TestCase):
    TOGGLE = {"type": 0, "trigger": 0, "call_value": 0.0}   # Zanzibar's keypad
    ON = {"type": 1, "trigger": 0, "call_value": 0.0}       # Containment's two gate switches, Relic's one

    def built(self, kinds):
        gates, controls = zip(*(switch(n, n, k) for n, k in enumerate(kinds)))
        doors, calls = build(gates, controls, code="CNT")
        made = [c for c in calls if "device_control" in c]
        placed = [o["tag"] for d in doors for o in d["blam"]["objects"] if o["group"] == "controls"]
        return doors, made, placed

    def test_a_switch_that_only_turns_on_is_no_toggle(self):
        doors, made, placed = self.built([self.ON, self.ON])
        self.assertEqual(len(made), 1)
        for field in ("type=1", "triggers when=0", "call value=0"):
            self.assertIn(field, made[0])
        # One kind on the map: the tag and container every build has had.
        self.assertEqual(placed, ["objects\\mjolnir\\cnt\\control"] * 2)
        self.assertEqual([d["control"]["containers"] for d in doors], [["pakchunk986-MJOLNIRMACH-CNT-GK"]] * 2)

    def test_each_kind_on_a_map_is_a_tag_of_its_own(self):
        # No Halo 2 map places two kinds.
        doors, made, placed = self.built([self.TOGGLE, self.ON, self.TOGGLE])
        self.assertEqual([c[c.index("--to") + 1] for c in made],
                         ["objects\\mjolnir\\cnt\\control", "objects\\mjolnir\\cnt\\control1"])
        self.assertIn("type=0", made[0])
        self.assertIn("type=1", made[1])
        self.assertEqual([p.rsplit("\\", 1)[1] for p in placed], ["control", "control1", "control"])
        self.assertEqual([d["control"]["containers"] for d in doors],
                         [["pakchunk986-MJOLNIRMACH-CNT-GK"], ["pakchunk986-MJOLNIRMACH-CNT-GK1"],
                          ["pakchunk986-MJOLNIRMACH-CNT-GK"]])

    def test_a_door_with_two_kinds_names_both_containers(self):
        gate, on = switch(0, 0, self.ON)
        _, off = switch(0, 2, {"type": 2, "trigger": 0, "call_value": 0.0})
        (door,), _ = build([gate], [on, off], code="CNT")
        self.assertEqual(door["control"]["containers"],
                         ["pakchunk986-MJOLNIRMACH-CNT-GK", "pakchunk986-MJOLNIRMACH-CNT-GK1"])

    def test_a_staging_without_a_type_builds_the_donors_switch(self):
        # Halo 3's: the same call as ever.
        _, made, _ = self.built([None])
        self.assertEqual(made, [["mjolnir", "new-tag", "--group", "device_control", "--from",
                                 h2_door_machines.CONTROL_DONOR, "--to", "objects\\mjolnir\\cnt\\control",
                                 "--set", "action string=activate_device", "--out-dir", "", "--name",
                                 "pakchunk986-MJOLNIRMACH-CNT-GK"]])


if __name__ == "__main__":
    unittest.main()
