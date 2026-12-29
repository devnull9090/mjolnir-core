"""A paired capsule can drive riders up a shaft and out of its mouth."""

import copy
import math
import unittest

import add_lifts
import gen_ce_level as gen


def crossed():
    def capsule(a, b):
        return {"pill": [a, b], "radius": 0.5,
                "bounds": [[(x + y) / 2 for x, y in zip(a, b)], math.dist(a, b) / 2 + 0.5]}

    def force(shape, origin, forward, axis, direction):
        return {"shape": shape, "origin": origin, "forward": forward, "axis": axis,
                "direction": direction, "negates_gravity": False, "center": [0, 0]}

    return [
        force(capsule([-1, 0, 6], [1, 0, 6]), [0, 0, 0], [0, 0, 1], [2, 6], [8, 4.5]),
        force(capsule([0, 0, 0], [0, 0, 6.5]), [0, 0, 6], [1, 0, 0], [5, 7], [12, 5]),
    ]


class LiftTurnTests(unittest.TestCase):
    def test_exit_and_shaft_meet_without_an_upward_push_above_the_turn(self):
        original = crossed()
        exit_push, rise = gen._h2_lift_phantoms(original)
        self.assertEqual(original, crossed())
        self.assertEqual(exit_push, dict(original[1], shape=original[0]["shape"]))
        self.assertEqual(rise, dict(original[0], shape=rise["shape"]))
        self.assertEqual(rise["shape"], {"pill": [[0, 0, 0], [0, 0, 5]], "radius": 0.5,
                                         "bounds": [[0, 0, 2.5], 3]})
        self.assertEqual(gen._h2_lift_phantoms([exit_push, rise]), [exit_push, rise])

    def test_same_for_reversed_phantoms_and_endpoints(self):
        for swap in (False, True):
            for reverse in (0, 1):
                records = crossed()
                records[reverse]["shape"]["pill"].reverse()
                if swap:
                    records.reverse()
                exit_push, rise = gen._h2_lift_phantoms(records)
                self.assertEqual(exit_push["forward"], [1, 0, 0])
                self.assertEqual(rise["shape"]["pill"], [[0, 0, 0], [0, 0, 5]])

    def test_ambiguous_or_disabled_pair_keeps_original_assignments(self):
        p, q = crossed()
        for pair in (
            [p], [p, q, p],
            [dict(p, shape={"planes": []}), q],
            [dict(p, shape=q["shape"]), dict(q, shape=p["shape"])],
            [p, dict(q, direction=[0, 5])],
            [p, dict(q, direction=[-10, 5])],
            [p, dict(q, direction=[12, 0])],
            [p, dict(q, negates_gravity=True)],
            [dict(p, phantom_flags=0), dict(q, phantom_flags=64)],
            [p, dict(q, shape=dict(q["shape"], radius=0))],
            [dict(p, forward=[0, 0, -1]), q],
            [p, dict(q, forward=[0, 1, 0])],
            [p, dict(q, forward=[0, 0, 0])],
            [p, dict(q, forward=[0, 0, 1])],
            [dict(p, origin=[0, 0, 3]), q],
            [p, dict(q, origin=[0, 0, 4])],
            [p, dict(q, shape=dict(q["shape"], pill=[[0, 0, 0]] * 2))],
            [p, dict(q, shape=dict(q["shape"], pill=[[0, 0, 0], [0, 0, 8]]))],
        ):
            with self.subTest(pair=pair):
                before = copy.deepcopy(pair)
                self.assertEqual(gen._h2_lift_phantoms(pair), before)

    def test_transform_after_pairing_and_other_games_unchanged(self):
        placement = {"lifts": [{"asset": "lift", "phantoms": crossed(), "pos": [2, 3, 4],
                                "rot": [math.pi / 2, 0, 0], "scale": 2}]}
        transform = {"delta": [0, 0, 1]}
        to_ue = add_lifts.to_ue_from(transform)
        shared = gen.h2_lifts(placement, to_ue)
        self.assertEqual(shared[0]["forward"], [0, 0, 1])
        self.assertEqual(shared[1]["pill"][-1], to_ue([2, 3, 17]))
        _, corrected = add_lifts.with_lifts(b'{"game": "halo2"}', placement, transform)
        self.assertEqual(corrected[0]["forward"], [0, -1, 0])
        self.assertEqual(corrected[1]["pill"][-1], to_ue([2, 3, 14]))
        self.assertEqual(corrected[1]["bounds"], to_ue([2, 3, 9]) + [1828.8])


if __name__ == "__main__":
    unittest.main()
