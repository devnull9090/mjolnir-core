"""A Halo 2 machine placement's flags and device groups reach the
simulation's placement; a part moves from the pose its mesh is drawn in."""
import unittest
from unittest import mock

import numpy as np

import gen_ce_level
import h2_door_machines
from h2_door_machines import moving_parts, node_matrices, placement_flags, rest_matrices, root_frames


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
