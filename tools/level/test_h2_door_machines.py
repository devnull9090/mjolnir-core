"""A Halo 2 machine placement's flags reach the simulation's placement; a
part moves from the pose its mesh is drawn in."""
import unittest

import numpy as np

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


class PlacementFlagTests(unittest.TestCase):
    def test_a_switch_only_door_keeps_its_flag(self):
        # Containment's base gates: doors that do not operate automatically.
        entry = {"h2_device": {"position_group": 0, "device_flags": 0, "machine_flags": 1}}
        self.assertEqual(placement_flags(entry), {"device data.flags": "0x0", "machine data.flags": "0x1"})

    def test_a_staging_without_flags_sets_none(self):
        self.assertEqual(placement_flags({"h2_device": {"position_group": 0}}), {})
        self.assertEqual(placement_flags({}), {})


if __name__ == "__main__":
    unittest.main()
