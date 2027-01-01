#!/usr/bin/env python3
"""gen_ce_level.spawn_plan: which game types spawn players at each start
(#360). Run from tools/level: python -m unittest test_spawn_sets."""
import collections
import copy
import io
import unittest
import zipfile
from unittest.mock import patch

import add_netgame as net
import add_objectives
import gen_ce_level as g
import h2_spawns


def start(x, types, team=0, spawn_types=None):
    s = {"pos": [float(x), 0.0, 0.0], "facing": 0.0, "team": team, "game_types": list(types) + ["None"] * (4 - len(types))}
    if spawn_types is not None:
        s["spawn_types"] = spawn_types
    return s


def summary(spawns):
    return collections.Counter((s["label"], s["hidden"]) for s in spawns)


class Halo2Zones(unittest.TestCase):
    @staticmethod
    def zone(x=0, teams=3, games=8, flags=0, weight=10, inner=1, outer=3):
        return {"pos": [x, 0, 0], "lower": 2, "upper": 5, "inner": inner, "outer": outer,
                "weight": weight, "team_mask": teams, "game_mask": games, "flags": flags}

    def test_cylinder_uses_planar_distance_and_inclusive_height_limits(self):
        z = self.zone()
        self.assertEqual(h2_spawns.influence([0, 1, -2], z), 10)
        self.assertEqual(h2_spawns.influence([2, 0, 5], z), 5)
        for point in ([0, 0, -2.01], [0, 0, 5.01], [0, 3, 0]):
            self.assertEqual(h2_spawns.influence(point, z), 0)
        self.assertEqual(h2_spawns.influence([1, 0, 0], self.zone(inner=3)), 10)

    def test_first_spawns_require_positive_scores_and_include_eighth_place_ties(self):
        starts = [start(x, ["Oddball"]) for x in range(12)]
        zones = {"initial": [self.zone(teams=1, inner=0, outer=1),
                             self.zone(6, teams=2, inner=4, outer=5)], "respawn": []}
        self.assertEqual(h2_spawns.ctf_points(starts, zones, 0)[0], {0})
        self.assertEqual(h2_spawns.ctf_points(starts, zones, 1)[0], set(range(2, 11)))
        zones["initial"] = [self.zone(0, inner=0, outer=13)]
        self.assertEqual(h2_spawns.ctf_points(starts, zones, 0)[0], set(range(8)))

    def test_game_and_team_masks_and_flag_at_home(self):
        starts = [start(0, ["None"])]
        zones = [self.zone(teams=0, games=0), self.zone(teams=1, flags=1, weight=2),
                 self.zone(teams=2, flags=2, weight=3), self.zone(games=1, weight=-100)]
        self.assertEqual(h2_spawns.scores(starts, zones, "ctf", 0), [0])
        self.assertEqual(h2_spawns.scores(starts, zones, "ctf", 1), [3])
        self.assertEqual(h2_spawns.scores(starts, zones, "slayer"), [-90])

    def test_dynamic_overrides_do_not_change_baked_spawns(self):
        p = {"player_starts": [start(0, []), start(7, [])],
             "spawn_zones": {"initial": [self.zone(teams=1), self.zone(7, teams=2)],
                             "respawn": [self.zone(games=2, weight=-10)]}}
        sets = {}
        expected = g.h2_spawn_plan(p, sets, "ABC")
        p["spawn_zones"]["dynamic"] = {
            "lower": 3.0, "upper": 1.0,
            "overrides": [{"type": "Opponent", "h2_type": 0, "inner": 4, "outer": 6, "weight": -0.75}],
        }
        actual_sets = {}
        self.assertEqual(g.h2_spawn_plan(p, actual_sets, "ABC"), expected)
        self.assertEqual(actual_sets, sets)

    def test_duplicates_ordinary_sharing_and_team_specific_exclusion(self):
        p = {"player_starts": [start(0, ["Territories"]), start(0, ["Slayer"]), start(7, [])],
             "spawn_zones": {"initial": [self.zone(teams=1), self.zone(7, teams=2)],
                             "respawn": [self.zone(7, teams=2, weight=-10)]}}
        plan = g.h2_spawn_plan(p, {}, "LOK")
        ordinary = h2_spawns.respawn_tag("LOK")
        self.assertEqual(ordinary, r"objects\mjolnir\lok\player_respawn")
        self.assertTrue(net.is_spawn({"group": "scenery", "tag": ordinary}))
        self.assertFalse(net.is_spawn({"group": "scenery", "tag": r"objects\custom\player_respawn"}))
        self.assertEqual([(s["start"]["pos"][0], s["label"], s["hidden"], s.get("tag")) for s in plan], [
            (0, "ctf_spawn_red", True, None), (0, "ctf_spawn_red", False, ordinary),
            (0, "ctf_spawn_blue", True, ordinary), (7, "ctf_spawn_blue", True, None),
            (7, "ctf_spawn_red", False, ordinary)])

    def test_excluded_mode_does_not_hide_the_start_in_other_games(self):
        p = {"player_starts": [start(0, ["Ctf"]), start(7, ["Oddball"])],
             "spawn_zones": {"initial": [], "respawn": [self.zone(games=2, weight=-100),
                                                        self.zone(7, games=4, weight=-9.9)]}}
        sets = {}
        plan = g.h2_spawn_plan(p, sets, "TRM")
        self.assertEqual(len(plan), 6)
        self.assertTrue(all(s["hidden"] for s in plan))
        self.assertEqual([sets[frozenset(g.H2_NONCTF_FAMILIES) - {blocked}] for blocked in ("oddball", "king")],
                         ["spawn_set_0", "spawn_set_1"])
        self.assertEqual(summary(plan)[("ctf_spawn_red", True)], 2)
        self.assertEqual(summary(plan)[("ctf_spawn_blue", True)], 2)


class CeSpawnSets(unittest.TestCase):
    def test_wizard(self):
        # Thirteen general starts say team 3, the others say 0, 1, 2.
        # Only the two groups of CTF-only starts are team-restricted.
        starts = [start(i, ["AllGamesExceptCtf"], min(i, 3)) for i in range(16)]
        starts += [start(16 + i, ["Ctf"], i // 16) for i in range(32)]
        spawns, sets = g.spawn_plan(starts, halo2=False)
        self.assertEqual(sets, [])
        self.assertEqual(summary(spawns), collections.Counter({
            ("ctf_spawn_none", False): 16, ("ctf_spawn_red", True): 16, ("ctf_spawn_blue", True): 16}))

    def test_blood_gulch(self):
        # CTF base starts, Slayer's (All except CTF and Race) and Race's.
        starts = [start(1, ["Ctf"], 0), start(2, ["Ctf"], 1),
                  start(3, ["AllGamesExceptCtfAndRace"]), start(4, ["Race"])]
        spawns, sets = g.spawn_plan(starts, halo2=False)
        self.assertEqual(sets, [{"label": "spawn_set_0", "families": ["king", "oddball", "slayer"]},
                                {"label": "spawn_set_1", "families": ["race"]}])
        self.assertEqual(summary(spawns), collections.Counter({
            ("ctf_spawn_red", True): 1, ("ctf_spawn_blue", True): 1,
            ("spawn_set_0", True): 1, ("spawn_set_1", True): 1}))

    def test_every_game_type_is_shown(self):
        # All games: every game spawns here, CTF with its team.
        spawns, sets = g.spawn_plan([start(1, ["AllGames"], 1), start(2, ["AllGamesExceptCtf"])], halo2=False)
        self.assertEqual(sets, [])
        self.assertEqual(summary(spawns), collections.Counter({
            ("ctf_spawn_blue", False): 1, ("ctf_spawn_none", False): 1}))

    def test_ctf_and_some_others_split(self):
        # Coldsnap's CTF + Oddball starts: one hidden spawn for CTF, one for Oddball.
        spawns, sets = g.spawn_plan([start(1, ["Ctf", "Oddball"], 0), start(2, ["AllGamesExceptCtf"])],
                                    halo2=False)
        self.assertEqual(sets, [{"label": "spawn_set_0", "families": ["oddball"]}])
        self.assertEqual(summary(spawns), collections.Counter({
            ("ctf_spawn_red", True): 1, ("spawn_set_0", True): 1, ("ctf_spawn_none", False): 1}))

    def test_one_position_unites_its_starts(self):
        # Two starts on one spot: one spawn serving both, keeping the CTF team.
        spawns, _ = g.spawn_plan([start(1, ["Ctf"], 1), start(1, ["AllGamesExceptCtf"], 0)], halo2=False)
        self.assertEqual(summary(spawns), collections.Counter({("ctf_spawn_blue", False): 1}))

    def test_ctf_start_without_a_team_is_not_placed(self):
        spawns, _ = g.spawn_plan([start(1, ["Ctf"], 3), start(2, ["AllGamesExceptCtf"])], halo2=False)
        self.assertEqual(summary(spawns), collections.Counter({("ctf_spawn_none", False): 1}))

    def test_a_family_without_starts_spawns_with_slayer(self):
        # No King or Race starts: both take Slayer's.
        spawns, sets = g.spawn_plan([start(1, ["Slayer"]), start(2, ["Oddball"]), start(3, ["Ctf"], 0)],
                                    halo2=False)
        self.assertEqual({tuple(s["families"]) for s in sets},
                         {("king", "race", "slayer"), ("oddball",)})

    def test_only_ctf_starts_are_shown(self):
        spawns, sets = g.spawn_plan([start(1, ["Ctf"], 0), start(2, ["Ctf"], 1)], halo2=False)
        self.assertEqual(sets, [])
        self.assertFalse(any(s["hidden"] for s in spawns))

    def test_no_game_type_named_takes_every_start(self):
        # CE starts that list no game type at all: every game spawns there,
        # as before, with no CTF team.
        spawns, _ = g.spawn_plan([start(1, []), start(2, [])], halo2=False)
        self.assertEqual(summary(spawns), collections.Counter({("ctf_spawn_none", False): 2}))

    def test_ce_has_no_juggernaut_family(self):
        self.assertNotIn("juggernaut", g.start_families(start(1, ["AllGames"]), halo2=False))


class LiveCeSpawnCheck(unittest.TestCase):
    def test_raw_slots_team_and_teleporter(self):
        import struct
        import verify_ce_spawn as live

        # Synthetic scnr with a start near an exit, an entry in slot four,
        # a pair of CTF starts and a teleporter flag in its own block.
        cache = live.Map.__new__(live.Map)
        cache.scenario, cache.magic = 0, 0
        cache.tags = {0: ("scnr", "test", 0)}
        cache.d = bytearray(0x600)
        rows = [(3, (13, 0, 0, 0)), (0, (14, 0, 0, 5)), (0, (1, 0, 0, 0)),
                (1, (1, 0, 0, 0)), (0, (14, 0, 0, 0)), (1, (12, 0, 0, 0))]
        struct.pack_into("<II", cache.d, 0x354, len(rows), 0x400)
        for i, (team, slots) in enumerate(rows):
            struct.pack_into("<4f6h", cache.d, 0x400 + i * 0x34, i, 0, 0, 0, team, -1, *slots)
        struct.pack_into("<II", cache.d, 0x378, 1, 0x550)
        struct.pack_into("<4f2h", cache.d, 0x550, 0, 0.45, 0, 0, 7, 0)

        self.assertEqual(dict(live.starts(cache, "ctf", 0)), {2: (2, 0, 0)})
        self.assertEqual(dict(live.starts(cache, "ctf", 1)), {3: (3, 0, 0), 5: (5, 0, 0)})
        for mode in ("slayer", "oddball", "king", "race"):
            points = list(live.starts(cache, mode, None))
            self.assertEqual([i for i, _ in points], [0, 1, 5] if mode == "race" else [0, 1, 4, 5])
            self.assertEqual(live.at_start((0, 0, 1), points), 0)
            self.assertEqual(live.at_start((0.08, 0, -0.02), points), 0)
            self.assertIsNone(live.at_start((0, 0.45, 0), points))  # exit
            self.assertIsNone(live.at_start((0, 0, 2), points))  # different floor
            self.assertIsNone(live.at_start((2, 0, 0), points))  # CTF only


class H2SpawnSets(unittest.TestCase):
    def test_no_game_type_is_every_game_type(self):
        # Terminal: untyped starts beside All games ones; both are every game's.
        spawns, sets = g.spawn_plan([start(1, []), start(2, ["AllGames"], 1)], halo2=True)
        self.assertEqual(sets, [])
        self.assertEqual(summary(spawns), collections.Counter({
            ("ctf_spawn_red", False): 1, ("ctf_spawn_blue", False): 1}))

    def test_juggernaut_starts(self):
        spawns, sets = g.spawn_plan([start(1, ["Juggernaut"]), start(2, ["Slayer", "Oddball", "King"])],
                                    halo2=True)
        self.assertEqual({tuple(s["families"]) for s in sets},
                         {("juggernaut",), ("king", "oddball", "race", "slayer")})

    def test_territories_and_headhunter_are_not_placed(self):
        spawns, _ = g.spawn_plan([start(1, ["Territories"]), start(2, ["Headhunter"]), start(3, ["AllGames"])],
                                 halo2=True)
        self.assertEqual(len(spawns), 1)


class RebuildStarts(unittest.TestCase):
    @staticmethod
    def level(*placements):
        starts, objects = [], []
        for x, label, hidden in placements:
            pos = [x, 2, 3]
            point = {"pos": pos, "yaw": 90}
            if point not in starts:
                starts.append(point)
            values = {net.LABEL: label, net.OWNER: "neutral"}
            if hidden:
                values[net.FLAGS] = g.HIDE_UNLESS_REQUIRED
            objects.append({"tag": g.SPAWN_SCENERY, "group": "scenery", "pos": pos,
                            "rot": [0, 90, 0], "set": values})
        objects.append({"tag": "teleporter", "group": "scenery", "set": {net.OWNER: "eighth party"}})
        return {"name": "test", "blam": {"player_starts": starts, "objects": objects,
                                         "weapons": [], "equipment": [], "vehicles": []}}

    def test_repeated_upgrade_recognises_map_owned_ordinary_points(self):
        old = self.level((0, "ctf_spawn_red", False))
        fresh = self.level((0, "ctf_spawn_red", True), (0, "ctf_spawn_red", False))
        fresh["blam"]["objects"][1]["tag"] = h2_spawns.respawn_tag("LOK")
        level, why = net.splice(old, fresh)
        self.assertIsNone(why)
        self.assertEqual(level["blam"]["objects"], fresh["blam"]["objects"])
        self.assertEqual(net.splice(level, fresh), (level, None))

    def test_first_upgrade_adds_only_the_ordinary_point_container(self):
        level = self.level((0, "ctf_spawn_red", False))
        files = {f"content/pakchunk986-MJOLNIRMACH-LOK-RESPAWN_P.{ext}" for ext in ("utoc", "ucas")}
        with patch.object(add_objectives, "run") as run:
            self.assertFalse(add_objectives.stage_respawn(level, "LOK", [], "out", "paks"))
            tag = h2_spawns.respawn_tag("LOK")
            level["blam"]["objects"][0]["tag"] = tag
            self.assertEqual(add_objectives.stage_respawn(level, "LOK", [], "out", "paks"), files)
            self.assertIn(tag, run.call_args.args[0])
            self.assertIn("object.multiplayer object[0].flags=none", run.call_args.args[0])
            self.assertFalse(add_objectives.stage_respawn(level, "LOK", list(files), "out", "paks"))
            with self.assertRaisesRegex(SystemExit, "incomplete"):
                add_objectives.stage_respawn(level, "LOK", [next(iter(files))], "out", "paks")
            with self.assertRaisesRegex(SystemExit, "expected ordinary spawns"):
                add_objectives.stage_respawn(level, "BAD", [], "out", "paks")
            run.assert_called_once()

    def test_upgrades_refresh_flags_and_teams_and_preserve_other_scenery(self):
        old = self.level((0, "ctf_spawn_red", False), (1, "ctf_spawn_none", False))
        fresh = self.level((0, "ctf_spawn_red", True), (1, "ctf_spawn_blue", False))
        fresh["blam"]["objects"].pop()
        saved = copy.deepcopy(old)
        level, why = net.splice(old, fresh)
        self.assertIsNone(why)
        self.assertEqual(level["blam"]["objects"], fresh["blam"]["objects"] + old["blam"]["objects"][-1:])
        self.assertEqual(net.rest(level), net.rest(old))
        self.assertEqual(old, saved)
        self.assertEqual(net.splice(level, fresh), (level, None))

    def test_spawns_only_adds_split_and_missing_starts_without_changing_pickups(self):
        old = self.level((0, "ctf_spawn_red", False))
        old["blam"]["weapons"] = [{"type": "pistol", "pos": [1, 2, 3]}]
        fresh = self.level((0, "ctf_spawn_red", True), (0, "spawn_set_0", True),
                           (1, "spawn_set_1", True))
        fresh["spawn_sets"] = [{"label": f"spawn_set_{i}", "families": [family]}
                               for i, family in enumerate(("slayer", "race", "ctf"))]
        level, why = net.splice(old, fresh, spawns_only=True)
        self.assertIsNone(why)
        self.assertEqual(level["spawn_sets"], fresh["spawn_sets"][:2])
        self.assertEqual(len(level["blam"]["player_starts"]), 2)
        self.assertEqual(level["blam"]["objects"], fresh["blam"]["objects"])
        self.assertEqual(net.rest(level, True), net.rest(old, True))
        self.assertEqual(net.splice(level, fresh, spawns_only=True), (level, None))

    def test_zone_filter_keeps_shipped_pickups_in_their_game_modes(self):
        old = self.level((0, "ctf_spawn_red", False))
        old["game"] = "halo2"
        old["spawn_sets"] = [{"label": "spawn_set_0", "families": ["ctf"]}]
        old["blam"]["weapons"] = [{"type": "pistol", "pos": [2, 3, 4], "set": {net.LABEL: "spawn_set_0"}}]
        fresh = copy.deepcopy(old)
        fresh["blam"]["objects"] = self.level((0, "ctf_spawn_red", True),
                                              (0, "spawn_set_0", True))["blam"]["objects"]
        fresh["blam"]["objects"][1]["tag"] = h2_spawns.respawn_tag("ABC")
        fresh["spawn_sets"] = [{"label": "spawn_set_0", "families": ["slayer"]},
                               {"label": "spawn_set_1", "families": ["ctf"]}]
        fresh["blam"]["weapons"][0]["set"][net.LABEL] = "spawn_set_1"
        level, why = net.splice(old, fresh, spawns_only=True)
        self.assertIsNone(why)
        self.assertEqual(level["blam"]["weapons"], old["blam"]["weapons"])
        self.assertEqual(level["blam"]["objects"][1]["set"][net.LABEL], "spawn_set_1")
        self.assertEqual(level["spawn_sets"], old["spawn_sets"] + [{"label": "spawn_set_1", "families": ["slayer"]}])
        self.assertEqual(net.splice(level, fresh, spawns_only=True), (level, None))
        self.assertEqual(net.splice(old, fresh), (fresh, None))
        # A full refresh cannot change a custom label on a retained object.
        old["blam"]["objects"][-1]["set"][net.LABEL] = "spawn_set_0"
        self.assertIn("shipped spawn sets", net.splice(old, fresh)[1])
        old["game"] = fresh["game"] = "halo1"
        self.assertIn("shipped spawn sets", net.splice(old, fresh, spawns_only=True)[1])

    def test_removals_need_the_exact_reviewed_points(self):
        old = self.level((0, "ctf_spawn_none", False), (1, "ctf_spawn_none", False))
        fresh = self.level((0, "ctf_spawn_none", False))
        self.assertIn("removed", net.splice(old, fresh)[1])
        self.assertIn("removed", net.splice(old, fresh, removed=old["blam"]["player_starts"][:1])[1])
        self.assertEqual(net.splice(old, fresh, removed=old["blam"]["player_starts"][1:]), (fresh, None))

    def test_refuses_stale_labels_custom_scenery_and_mismatched_starts(self):
        old = self.level((0, "ctf_spawn_none", False))
        fresh = self.level((0, "spawn_set_0", True))
        self.assertIn("unresolved", net.splice(old, fresh)[1])
        custom = copy.deepcopy(old)
        custom["blam"]["objects"][0]["set"]["custom"] = 1
        self.assertIn("custom", net.splice(custom, old)[1])
        fresh = copy.deepcopy(old)
        fresh["blam"]["player_starts"][0]["yaw"] = 30
        self.assertIn("do not match", net.splice(old, fresh)[1])

    def test_repacking_accepts_only_the_original_normalized_containers(self):
        toc, data, extra = "content/world.utoc", "content/world.ucas", "map/other.json"

        def write_control(cmd):
            with zipfile.ZipFile(cmd[-1], "w") as z:
                z.writestr(toc, b"index")
                z.writestr(data, b"same length")
                z.writestr(extra, b"other")

        with patch.object(add_objectives, "run", side_effect=write_control):
            with zipfile.ZipFile(io.BytesIO(), "w") as archive:
                archive.writestr(toc, b"index")
                archive.writestr(data, b"wrong bytes")
                archive.writestr(extra, b"other")
                same = add_objectives.repacked_containers("content", archive, {toc, data, extra})
                self.assertEqual(same, {toc})


if __name__ == "__main__":
    unittest.main()
