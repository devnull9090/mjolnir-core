"""Megalo's vehicle label pool and the loader's wider range of custom vehicle types."""
import json
from pathlib import Path
import unittest

import gen_ce_level as gen


class VehicleLabels(unittest.TestCase):
    def labels(self, *rows):
        sets = [dict(type=kind, team=team, default=default, allowed=allowed)
                for kind, team, default, allowed in rows]
        vehicles = [{"set": {}} for _ in rows]
        gen.assign_vehicle_labels(sets, vehicles)
        self.assertEqual([(s["type"], s["team"], s["default"], s["allowed"]) for s in sets], list(rows))
        labels = [s["label"] for s in sets]
        self.assertEqual(labels, [v["set"]["multiplayer data.megalo label"] for v in vehicles])
        return labels

    def test_native_ranks_match_the_variant_fixture(self):
        path = Path(__file__).resolve().parents[1] / "tests/fixtures/vehicle_sets/ctf.layout.json"
        pool = json.loads(path.read_bytes())["labels"]
        for kind in gen.VEHICLE_LABEL_TYPES:
            rows = [(kind, "red", 15, 15)] * 11
            labels = self.labels(*rows)
            self.assertEqual(labels, [f"ce_{kind}_{min(rank, 10)}" for rank in range(1, 12)])
            self.assertTrue(set(labels) <= pool.keys())
        self.assertEqual(len(pool), 10 * len(gen.VEHICLE_LABEL_TYPES))

    def test_wraith_keeps_its_menu_type_and_shares_a_valid_label_across_teams(self):
        kind = gen.vehicle_set_type("objects/vehicles/wraith/wraith", None)
        self.assertEqual(kind, "wraith")
        self.assertEqual(self.labels((kind, "blue", 15, 15), (kind, "red", 15, 15)),
                         ["ce_other_1", "ce_other_1"])

    def test_extended_types_and_other_share_one_rank_sequence_per_team(self):
        labels = self.labels(("wraith", "red", 2, 15), ("other", "red", 15, 15),
                             ("hornet", "red", 3, 15), ("future", "red", 2, 2),
                             ("ghost", "red", 2, 15), ("wraith", "blue", 2, 15))
        self.assertEqual(labels, ["ce_other_3", "ce_other_1", "ce_other_2", "ce_other_4",
                                  "ce_ghost_1", "ce_other_1"])

    def test_default_bit_count_then_mask_then_allowed_then_source_order(self):
        labels = self.labels(("warthog", "red", 8, 8), ("warthog", "red", 3, 3),
                             ("warthog", "red", 4, 15), ("warthog", "red", 8, 15),
                             ("warthog", "red", 8, 15))
        self.assertEqual(labels, [f"ce_warthog_{rank}" for rank in (4, 1, 5, 2, 3)])
