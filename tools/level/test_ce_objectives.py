#!/usr/bin/env python3
import copy
import json
import math
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch
import zipfile

import add_objectives as ao
import ce_objectives as co
import h2_assault
import release_loss


def corner(x, y, z=0.0, team=0):
    return {"type": "hill", "team": team, "pos": [x, y, z], "yaw": 0}


def ball(team, x=0.0):
    return {"type": "oddball", "team": team, "pos": [x, 0.0, 0.0], "yaw": 0}


def track(team, x, y=0.0, z=0.0):
    return {"type": "race_track", "team": team, "pos": [x, y, z], "yaw": 0}


def races(objects):
    return [o for o in objects if o["set"][co.LABEL] == co.RACE_LABEL]


class Halo2Assault(unittest.TestCase):
    def point(self, kind, team, x, y=0, z=0, order=0, mask=3):
        return dict(type=kind, team=team, identifier=order, variant_mask=mask, pos=[x, y, z], facing=0.25)

    def setUp(self):
        self.flags = []
        for team, sign in [(0, 1), (1, -1)]:
            self.flags += [self.point("CtfFlag", team, sign * 10),
                           self.point("AssaultBombSpawn", team, sign * 30),
                           self.point("AssaultBombReturn", team, sign * 25)]

    def build(self):
        return co.h2_assault_points(self.flags, lambda p: [100*p[0], -100*p[1], 100*p[2]],
                                   lambda yaw: -yaw, "0x4")

    def test_authored_points_and_independent_plant_zones(self):
        self.flags.insert(0, self.point("AssaultBombSpawn", 0, 200, mask=1))
        self.flags += [self.point("AssaultBombReturn", 0, 25, 2, -0.25, 1),
                       self.point("AssaultBombReturn", 0, 26, 0, 0.5, 1),
                       self.point("AssaultBombReturn", 0, 35),
                       self.point("AssaultBombReturn", 0, 35, 3, 0, 2),
                       self.point("AssaultBombReturn", 1, 100, 30, 10, 1, mask=4),
                       self.point("AssaultBombSpawn", 8, 300, mask=4)]
        rows, info, used = self.build()
        self.assertEqual(len(used), 8)
        self.assertNotIn(self.flags[0], used)
        self.assertNotIn(self.flags[-1], used)
        data = {int(r["set"]["multiplayer data.spawn order"]): r for r in rows}
        self.assertEqual(sorted(data), [110, 111, 112, 113, 114])
        self.assertEqual(data[110]["pos"], [3000, 0, 0])
        self.assertEqual(data[111]["pos"], [-3000, 0, 0])
        for r in rows:
            self.assertEqual(r["set"][co.LABEL], "ctf_spawn_none")
            self.assertEqual(r["set"]["multiplayer data.owner team"], co.MARKER_TEAM)
            self.assertEqual(r["set"]["multiplayer data.spawn flags"], "0x4")
        self.assertEqual(info["assault_stands"][0], {"team": "blue", "pos": [3000, 0, 0], "yaw": -0.25})
        self.assertEqual(info["assault_red"], [[2500, 0, 0, 609.6], [3500, 0, 0, 914.4]])
        self.assertEqual(info["assault_blue"], [[-2500, 0, 0, 152.4]])
        self.assertEqual(float(data[112]["set"]["multiplayer data.boundary negative height"]), 0.35)
        self.assertEqual(float(data[112]["set"]["multiplayer data.boundary positive height"]), 1.4)
        self.assertEqual(float(data[114]["set"]["multiplayer data.boundary negative height"]), 0.1)

    def test_missing_side_pickup_uses_its_flag_and_missing_post_disables_the_set(self):
        self.flags[1]["variant_mask"] = 1
        rows, _, used = self.build()
        self.assertEqual(len(used), 3)
        self.assertEqual(rows[0]["pos"], [1000, 0, 0])
        self.flags.pop()
        self.assertEqual(self.build(), ([], {}, []))

    def test_old_staging_without_modes_does_not_opt_in(self):
        for f in self.flags:
            del f["variant_mask"]
        self.assertEqual(self.build(), ([], {}, []))


class AssaultRebake(unittest.TestCase):
    def setUp(self):
        work = tempfile.TemporaryDirectory()
        self.addCleanup(work.cleanup)
        self.root = Path(work.name)
        (self.root / "staging").mkdir()
        self.bounds = {"delta": [1, 2, -1]}
        self.flags = [dict(type=kind, team=team, identifier=0, variant_mask=3,
                           pos=[team, y, 1], facing=0)
                      for team in (0, 1) for kind, y in (("CtfFlag", 0), ("AssaultBombSpawn", 1),
                                                         ("AssaultBombReturn", 2))]
        self.manifest = dict(map_name="example", source="halo2_mcc", game="halo2",
                             map_type="Multiplayer", placements=dict(netgame_flags=len(self.flags)))
        self.save()
        self.old = {"game": "halo2", "name": "example", "ctf": {"stands": [
            {"team": "red", "pos": [304.8, -609.6, 0], "yaw": 0},
            {"team": "blue", "pos": [609.6, -609.6, 0], "yaw": 0}]},
            "blam": {"objects": [{"set": {co.LABEL: "ctf_spawn_none", "multiplayer data.spawn order": "101"}}]},
            "modes": ["slayer", "ctf"], "decor": [{"id": "custom"}]}

    def save(self):
        for name, data in [("staging/manifest.json", self.manifest),
                           ("staging/placement.json", {"netgame_flags": self.flags}),
                           ("example.sbsp.transform.json", self.bounds)]:
            (self.root / name).write_text(json.dumps(data))

    def add_neutral(self):
        for f in self.flags:
            if f["type"] == "AssaultBombReturn":
                f["variant_mask"] = 7
        self.flags.extend([
            # The normal returns can differ from the neutral goals.
            dict(type="CtfFlagReturn", team=0, identifier=0, variant_mask=3, pos=[9, 9, 0], facing=0),
            dict(type="CtfFlagReturn", team=0, identifier=0, variant_mask=4, pos=[2, 1, 1], facing=0),
            dict(type="CtfFlagReturn", team=1, identifier=0, variant_mask=7, pos=[3, 2, 1], facing=0),
            dict(type="AssaultBombReturn", team=0, identifier=0, variant_mask=7, pos=[3, 3, 1], facing=0),
            dict(type="AssaultBombReturn", team=0, identifier=2, variant_mask=7, pos=[5, 3, 1], facing=0),
            dict(type="CtfFlag", team=8, identifier=0, variant_mask=4, pos=[0, 3, 1], facing=math.pi / 2),
            dict(type="AssaultBombSpawn", team=8, identifier=0, variant_mask=7, pos=[0, 4, 1], facing=-math.pi),
        ])
        self.manifest["placements"]["netgame_flags"] = len(self.flags)
        self.save()

    def test_one_pass_neutral_upgrade_matches_an_assault_pack_and_preserves_prior_edits(self):
        self.add_neutral()
        original = copy.deepcopy(self.old)
        assault = ao.with_assault_points(self.old, self.root)
        self.assertEqual(assault["modes"], ["slayer", "ctf"])
        self.assertEqual([h2_assault.order(o) for o in assault["blam"]["objects"]], [101, 110, 112, 114, 111, 113])
        new = ao.with_assault_points(self.old, self.root, neutral=True)
        self.assertEqual(self.old, original)
        self.assertEqual(new, ao.with_assault_points(assault, self.root, neutral=True))
        self.assertEqual(new, ao.with_assault_points(new, self.root, neutral=True))
        self.assertEqual(new, ao.with_assault_points(new, self.root))
        self.assertEqual(new["modes"], [*original["modes"], "neutral_flag", "neutral_bomb"])
        self.assertEqual(release_loss.check_h2_assault(self.root, new, neutral=True), 9)
        self.assertEqual(release_loss.check_h2_assault(self.root, new), 5)
        ctf = new["ctf"]
        self.assertEqual(ctf["neutral_flag"], {"pos": [304.8, -1524, 0], "yaw": -90})
        self.assertEqual(ctf["neutral_bomb"], {"pos": [304.8, -1828.8, 0], "yaw": 180})
        self.assertEqual(ctf["neutral_flag_red"], [[914.4, -914.4, 0, 304.8]])
        self.assertEqual(ctf["neutral_flag_blue"], [[1219.2, -1219.2, 0, 304.8]])
        self.assertEqual(ctf["assault_red"][1], [1219.2, -1524, 0, 609.6])
        objects = new["blam"]["objects"]
        extra = objects[-4:]
        self.assertEqual([h2_assault.order(o) for o in extra], [116, 117, 118, 119])
        for o in extra:
            self.assertEqual(o["set"][co.LABEL], "ctf_spawn_none")
            self.assertEqual(o["set"]["multiplayer data.owner team"], "eighth party")
            self.assertEqual(o["set"]["multiplayer data.spawn flags"], "0x4")
        for origin, mode in zip(extra, co.H2_NEUTRAL_MODES):
            self.assertEqual(origin["pos"], ctf[mode]["pos"])
            self.assertEqual(origin["rot"][1], ctf[mode]["yaw"])
        for goal, side in zip(extra[2:], ("red", "blue")):
            self.assertEqual(goal["pos"], ctf["neutral_flag_" + side][0][:3])
            self.assertEqual(goal["set"]["multiplayer data.boundary shape"], "sphere")
            self.assertEqual(goal["set"]["multiplayer data.boundary width or radius"], "1.0")
        del objects[-4:]
        del new["modes"][-2:]
        for k in h2_assault.NEUTRAL_FIELDS:
            del ctf[k]
        self.assertEqual(new, assault)

    def test_neutral_upgrade_keeps_existing_objective_modes_in_order_on_rebake(self):
        self.add_neutral()
        self.old["markers"] = [corner(0, 0), corner(1000, 0), corner(0, 1000), ball(8)]
        co.apply(self.old)
        upgraded = ao.with_assault_points(self.old, self.root, neutral=True)
        self.assertEqual(upgraded["modes"], ["slayer", "ctf", "koth", "oddball", "neutral_flag", "neutral_bomb"])
        self.assertEqual(co.settle(upgraded), (upgraded, False))

    def test_neutral_modes_require_their_own_origin_and_matching_goals(self):
        self.add_neutral()
        for i, field, value, disabled in [
            (-1, "team", 2, "neutral_bomb"), (-2, "team", 7, "neutral_flag"),
            (-2, "identifier", 1, "neutral_flag"), (-1, "variant_mask", 3, "neutral_bomb"),
            (-5, "identifier", 1, "neutral_flag"), (-6, "variant_mask", 3, "neutral_flag"),
            (-4, "variant_mask", 3, "neutral_bomb"), (-3, "variant_mask", 3, "neutral_bomb"),
        ]:
            with self.subTest(i=i, field=field):
                old = self.flags[i][field]
                self.flags[i][field] = value
                self.save()
                _, info, _ = co.h2_ctf_points(self.flags, list, float, "0x4")
                self.assertNotIn(disabled, info)
                self.assertIn("neutral_bomb" if disabled == "neutral_flag" else "neutral_flag", info)
                with self.assertRaisesRegex(ValueError, "neutral"):
                    ao.with_assault_points(self.old, self.root, neutral=True)
                self.flags[i][field] = old
        self.flags.append(self.flags[-1].copy())
        _, info, _ = co.h2_ctf_points(self.flags, list, float, "0x4")
        self.assertNotIn("neutral_bomb", info)

    def test_fresh_h2_conversion_matches_the_upgrade_and_h1_keeps_its_modes(self):
        import gen_ce_level

        self.add_neutral()
        self.bounds.update(canvas="B40", bsp_index=8, bsp_tag="test", world_bounds={"min": [-15]*3, "max": [15]*3})
        stage = self.root / "staging"
        target = self.root / "new.level.json"
        args = ["gen_ce_level.py", str(stage), str(self.root / "example.sbsp.transform.json"), str(target),
                "--name", "example", "--code", "TST"]
        for game in ("halo2", "halo1"):
            self.manifest.update(game=game, source=game + "_mcc")
            self.save()
            start = dict(team=0, pos=[0, 0, 0], facing=0, game_types=["AllGames"])
            placement = dict(netgame_flags=self.flags, entries=[], player_starts=[start])
            (stage / "placement.json").write_text(json.dumps(placement))
            with patch("sys.argv", args), patch("builtins.print"):
                gen_ce_level.main()
            fresh = json.loads(target.read_bytes())
            if game == "halo2":
                self.assertEqual(fresh["modes"], ["slayer", "ctf", "neutral_flag", "neutral_bomb"])
                self.assertEqual(release_loss.check_h2_assault(self.root, fresh, neutral=True), 9)
            else:
                self.assertEqual(fresh["modes"], ["slayer", "ctf"])
                self.assertFalse(any(map(h2_assault.is_neutral, fresh["blam"]["objects"])))

    def test_neutral_upgrade_and_release_check_reject_incomplete_or_modified_layouts(self):
        self.add_neutral()
        fresh = ao.with_assault_points(self.old, self.root, neutral=True)
        for fault in ("post", "duplicate", "bomb goal", "HUD", "mode", "extra mode", "owner"):
            new = copy.deepcopy(fresh)
            objects = new["blam"]["objects"]
            if fault == "post":
                objects.pop()
                self.assertEqual(release_loss.lost([], fresh, [], new), ["neutral objective marker 119"])
            elif fault == "duplicate":
                objects.append(objects[-1])
            elif fault == "bomb goal":
                objects[2]["set"]["multiplayer data.boundary width or radius"] = "8"
            elif fault == "HUD":
                del new["ctf"]["neutral_flag_red"]
                self.assertEqual(release_loss.lost([], fresh, [], new), ["HUD data in `ctf.neutral_flag_red`"])
            elif fault == "mode":
                new["modes"].pop()
            elif fault == "extra mode":
                new["modes"].append("neutral_flag")
            else:
                objects[-2]["set"]["multiplayer data.owner team"] = "neutral"
            with self.subTest(fault=fault):
                with self.assertRaises(ValueError):
                    ao.with_assault_points(new, self.root, neutral=True)
                with self.assertRaises(ValueError):
                    release_loss.check_h2_assault(self.root, new, neutral=True)
        assault = ao.with_assault_points(self.old, self.root)
        assault["blam"]["objects"].pop()
        with self.assertRaises(ValueError):
            ao.with_assault_points(assault, self.root, neutral=True)

    def test_only_adds_verified_markers_and_display_data(self):
        original = copy.deepcopy(self.old)
        new = ao.with_assault_points(self.old, self.root)
        self.assertEqual(self.old, original)
        self.assertEqual(new["ctf"]["assault_red"], [[304.8, -1219.2, 0, 152.4]])
        self.assertEqual(new["blam"]["objects"][1]["pos"], [304.8, -914.4, 0])
        self.assertEqual(release_loss.check_h2_assault(self.root, new), 4)
        self.assertEqual(ao.with_assault_points(new, self.root), new)
        for key in ("assault_red", "assault_blue", "assault_stands"):
            del new["ctf"][key]
        del new["blam"]["objects"][1:]
        self.assertEqual(new, original)

    def test_wrong_map_old_staging_and_wrong_alignment_fail_closed(self):
        for field, value in (("map_name", "other"), ("game", "halo1"), ("source", "halo3_mcc")):
            old = self.manifest[field]
            self.manifest[field] = value
            self.save()
            with self.assertRaises(ValueError):
                ao.with_assault_points(self.old, self.root)
            self.manifest[field] = old
        self.bounds["delta"][1] += 1
        self.save()
        with self.assertRaisesRegex(ValueError, "stand"):
            ao.with_assault_points(self.old, self.root)
        self.bounds["delta"][1] -= 1
        del self.flags[1]["variant_mask"]
        self.save()
        with self.assertRaisesRegex(ValueError, "staging"):
            ao.with_assault_points(self.old, self.root)

    def test_existing_edits_are_never_overwritten(self):
        for fault in ("missing", "extra", "moved", "owner", "radius", "pickup", "HUD"):
            new = ao.with_assault_points(self.old, self.root)
            objects = new["blam"]["objects"]
            if fault == "missing":
                objects.pop()
            elif fault == "extra":
                objects.append(objects[-1])
            elif fault == "moved":
                objects[-1]["pos"][2] += 1
            elif fault == "owner":
                objects[-1]["set"]["multiplayer data.owner team"] = "neutral"
            elif fault == "radius":
                objects[-1]["set"]["multiplayer data.boundary width or radius"] = "10"
            elif fault == "pickup":
                new["ctf"]["assault_stands"][0]["team"] = "red"
            else:
                new["ctf"]["assault_red"][0][-1] += 1
            with self.subTest(fault=fault), self.assertRaises(ValueError):
                ao.with_assault_points(new, self.root)

    def test_missing_sites_and_invalid_geometry_refuse_a_bake(self):
        for key, bad in (("identifier", None), ("pos", [0, 1, math.inf]), ("facing", math.nan),
                         ("pos", [0, 1]), ("variant_mask", 0)):
            with self.subTest(key=key, bad=bad):
                post = self.flags[2]
                old, post[key] = post[key], bad
                self.save()
                with self.assertRaises(ValueError):
                    ao.with_assault_points(self.old, self.root)
                post[key] = old
        self.flags.pop()
        self.save()
        with self.assertRaisesRegex(ValueError, "staging"):
            ao.with_assault_points(self.old, self.root)

    def test_release_loss_detects_a_single_missing_site_even_without_staging(self):
        level = ao.with_assault_points(self.old, self.root)
        retained = copy.deepcopy(level)
        retained["blam"]["objects"].reverse()
        self.assertEqual(ao.with_assault_points(retained, self.root), retained)
        self.assertEqual(release_loss.lost([], level, [], retained), [])
        retained["blam"]["objects"].pop(0)
        self.assertEqual(release_loss.lost([], level, [], retained), ["Assault marker 113"])
        for key in ("assault_stands", "assault_red", "assault_blue"):
            candidate = copy.deepcopy(level)
            candidate["ctf"][key] = []
            self.assertEqual(release_loss.lost([], level, [], candidate), [f"HUD data in `ctf.{key}`"])

    def test_release_check_rejects_a_stale_pack_even_against_itself(self):
        path = self.root / "candidate.mjolnir"
        with zipfile.ZipFile(path, "w") as z:
            z.writestr("map/level.json", json.dumps(self.old))
        args = ["release_loss.py", str(path), str(path), "--h2-assault", str(self.root)]
        with patch("sys.argv", args), self.assertRaises(SystemExit) as error:
            release_loss.main()
        self.assertEqual(error.exception.code, 1)


class Halo2Falls(unittest.TestCase):
    bounds = {"min": [-20, -10, -18], "max": [10, 40, 25]}

    def test_disabled_before_translation(self):
        for z in (None, 0.0, -0.0, math.nan, math.inf):
            self.assertEqual(co.h2_fall_markers(z, self.bounds, 12, "0x4"), [])

    def test_one_hidden_box_per_mode_family_and_no_spawn(self):
        # Positive and negative heights, including a nonzero one that
        # becomes zero after the canvas translation.
        for source, delta in [(2, 0), (-10, 2), (-5, 5)]:
            rows = co.h2_fall_markers(source, self.bounds, delta, "0x4")
            self.assertEqual([r["set"][co.LABEL] for r in rows], ["ctf_spawn_none", "oddball_ball"])
            for r in rows:
                self.assertEqual(r["tag"], co.MARKER_SCENERY)
                data = r["set"]
                self.assertEqual(data["multiplayer data.spawn order"], "101")
                self.assertEqual(data["multiplayer data.owner team"], co.MARKER_TEAM)
                self.assertEqual(data["multiplayer data.spawn flags"], "0x4")
                self.assertEqual(data["multiplayer data.boundary shape"], "box")
                self.assertEqual(r["pos"][:2], [-1524, -4572])
                self.assertGreater(float(data["multiplayer data.boundary width or radius"]), 30)
                self.assertGreater(float(data["multiplayer data.boundary box length"]), 50)
                z = r["pos"][2] / co.CM_PER_WORLD_UNIT
                top = z + float(data["multiplayer data.boundary positive height"])
                self.assertLess(top, source + delta)
                self.assertGreater(top, source + delta - 0.001)
                self.assertLess(z - float(data["multiplayer data.boundary negative height"]), -18)
            level = {"game": "halo2", "blam": {"objects": copy.deepcopy(rows)}, "modes": ["slayer"]}
            self.assertFalse(co.settle(level)[1])


class Halo2Hills(unittest.TestCase):
    @staticmethod
    def markers(angle=0):
        c, s = math.cos(math.radians(angle)), math.sin(math.radians(angle))
        points = [(-9, -3), (-8, -3), (8, -3), (9, -3), (9, 3), (8, 3), (-8, 3), (-9, 3)]
        return [dict(corner(100 + 100*(x*c - y*s), 50 + 100*(x*s + y*c), 100), identifier=0)
                for x, y in points]

    def level(self, markers):
        return co.apply({"game": "halo2", "name": "fixture", "markers": markers, "blam": {"objects": []}})

    def test_long_hill_uses_full_width_along_local_x_and_turned_hud_extents(self):
        level = self.level(self.markers(35))
        hill, = level["blam"]["objects"]
        self.assertEqual(hill["pos"], [100, 50, 100])
        self.assertAlmostEqual(hill["rot"][1], 35, delta=2)
        props = hill["set"]
        self.assertEqual(props["multiplayer data.boundary shape"], "box")
        self.assertEqual(props["multiplayer data.owner team"], co.MARKER_TEAM)
        self.assertEqual(float(props["multiplayer data.boundary negative height"]), 0)
        hx, hy, yaw, top, bottom = level["koth_bounds"][0]
        self.assertEqual(bottom, 0)
        self.assertGreater(hx, 2*hy)
        self.assertAlmostEqual(hx*2, float(props["multiplayer data.boundary width or radius"])*304.8, delta=.11)
        self.assertAlmostEqual(hy*2, float(props["multiplayer data.boundary box length"])*304.8, delta=.11)
        self.assertEqual(yaw, hill["rot"][1])
        self.assertAlmostEqual(top, .8*304.8, delta=.1)
        self.assertAlmostEqual(level["koth_hills"][0][3], math.sqrt(4*hx*hy/math.pi), delta=.2)
        self.assertEqual(co.settle(level), (level, False))

    def test_height_only_flags_and_unused_identifiers_do_not_move_the_outline(self):
        markers = self.markers()
        extra = [dict(corner(8000, 9000, z), identifier=1) for z in range(0, 900, 100)]
        extra.append(dict(corner(-8000, 8000, 2000), identifier=2))
        original, raised = self.level(markers), self.level(markers + extra)
        self.assertEqual(original["koth_bounds"][0][:3], raised["koth_bounds"][0][:3])
        self.assertEqual(raised["koth_hills"][0][:3], [100, 50, 100])
        self.assertAlmostEqual(raised["koth_bounds"][0][3], 600 + .8*304.8, delta=.1)
        self.assertAlmostEqual(raised["koth_bounds"][0][4], 100, delta=.1)

    def test_even_pairs_and_marker_limits(self):
        markers = self.markers()
        extra = dict(corner(-5000, 5000, 5000), identifier=0)
        self.assertNotIn("koth", self.level(markers[:3])["modes"])
        self.assertNotIn("koth", self.level([extra]*4)["modes"])
        self.assertEqual(self.level(markers + [extra])["koth_hills"], self.level(markers)["koth_hills"])
        sixteen = [m for m in markers for _ in range(2)]
        self.assertEqual(self.level(sixteen + [extra]*2)["koth_bounds"], self.level(sixteen)["koth_bounds"])
        self.assertEqual(len(co._outline([m["pos"] for m in markers[:6]])), 32)

    def test_round_hill_keeps_a_cylinder(self):
        ring = [dict(corner(600 * math.cos(i*math.pi/4), 600 * math.sin(i*math.pi/4)), identifier=0)
                for i in range(8)]
        level = self.level(ring)
        self.assertEqual(level["blam"]["objects"][0]["set"]["multiplayer data.boundary shape"], "cylinder")
        self.assertEqual(level["koth_bounds"][0][:2], [0, 0])

    def test_existing_pack_needs_exact_marker_match_to_fill_in_identifiers(self):
        fresh = self.level(self.markers())
        old = self.level([{k: v for k, v in m.items() if k != "identifier"} for m in self.markers()])
        self.assertNotIn("koth_bounds", old)
        updated = ao.with_hill_ids(old, fresh)
        self.assertNotIn("identifier", old["markers"][0])
        self.assertEqual(co.apply(updated), fresh)
        for wrong in (dict(fresh, game="halo3"), dict(fresh, name="other"), old,
                      dict(fresh, markers=fresh["markers"][1:]), dict(fresh, markers=fresh["markers"][::-1])):
            with self.assertRaises(ValueError):
                ao.with_hill_ids(old, wrong)
        conflict = copy.deepcopy(fresh)
        conflict["markers"][0]["identifier"] = 1
        with self.assertRaises(ValueError):
            ao.with_hill_ids(conflict, fresh)


class Objectives(unittest.TestCase):
    def test_square_hill_is_a_cylinder_of_its_area(self):
        pos, radius, top, bottom = co.fit_hill([[0, 0, 100], [1000, 0, 100], [1000, 1000, 400], [0, 1000, 100]])
        self.assertEqual(pos, [500.0, 500.0, 100])
        self.assertAlmostEqual(radius * co.CM_PER_WORLD_UNIT, 1000 / math.sqrt(math.pi), places=1)
        self.assertAlmostEqual(top, 300 / co.CM_PER_WORLD_UNIT + co.HILL_HEADROOM, places=3)
        self.assertEqual(bottom, co.HILL_FOOTROOM)

    def test_corners_out_of_order_fit_the_same(self):
        ring = [[0, 0, 0], [1000, 1000, 0], [1000, 0, 0], [0, 1000, 0], [500, 500, 0]]
        self.assertEqual(co.fit_hill(ring), co.fit_hill(ring[::-1]))
        self.assertEqual(co.fit_hill(ring)[0][:2], [500.0, 500.0])

    def test_hills_rotate_in_team_order(self):
        markers = ([corner(x, y, team=5) for x, y in ((0, 0), (900, 0), (0, 900))]
                   + [corner(x, y, team=2) for x, y in ((5000, 0), (5900, 0), (5000, 900))])
        objects, modes = co.objective_objects(markers)
        self.assertEqual(modes, ["koth"])
        self.assertEqual([o["set"]["multiplayer data.spawn order"] for o in objects], ["0", "1"])
        self.assertGreater(objects[0]["pos"][0], 5000)
        self.assertEqual({o["set"][co.LABEL] for o in objects}, {co.HILL_LABEL})

    def test_a_lone_flag_is_ces_square_beside_real_hills(self):
        ring = [corner(x, y, team=0) for x, y in ((0, 0), (900, 0), (0, 900))]
        objects, _ = co.objective_objects(ring + [corner(9000, 7000, 50, team=6)])
        lone = objects[1]
        self.assertEqual(lone["pos"], [9000.0, 7000.0, 50])
        radius = float(lone["set"]["multiplayer data.boundary width or radius"])
        self.assertAlmostEqual(radius, 2 / math.sqrt(math.pi), places=3)

    def test_two_flags_are_no_hill(self):
        ring = [corner(x, y, team=0) for x, y in ((0, 0), (900, 0), (0, 900))]
        pair = [corner(9000, 0, team=1), corner(9900, 0, team=1)]
        self.assertEqual(len(co.objective_objects(ring + pair)[0]), 1)

    def test_a_map_with_only_a_stray_flag_has_no_hill(self):
        self.assertEqual(co.objective_objects([corner(9000, 9000, team=1)]), ([], []))

    def test_a_hill_uses_its_first_twelve_flags_in_marker_order(self):
        twelve = [corner(x, y) for x, y in ((0, 0), (1000, 0), (1000, 1000), (0, 1000))] * 3
        far = corner(50000, 50000)
        capped, _ = co.objective_objects(twelve + [far])
        self.assertEqual(capped[0]["pos"][:2], [500.0, 500.0])
        whole, _ = co.objective_objects(twelve + [far], None)
        self.assertGreater(whole[0]["pos"][0], 1000)
        self.assertEqual(co.hill_flags_for("halo2"), None)
        self.assertEqual(co.hill_flags_for("halo2a"), None)
        self.assertEqual(co.hill_flags_for("halo3"), None)
        self.assertEqual(co.hill_flags_for("haloreach"), None)
        self.assertEqual(co.hill_flags_for("halo4"), None)
        self.assertEqual(co.hill_flags_for("halo1"), co.HILL_MAX_FLAGS)
        self.assertEqual(co.hill_flags_for(None), co.HILL_MAX_FLAGS)

    def test_race_flags_take_sorted_ranks_across_gaps(self):
        objects, modes = co.objective_objects([track(11, 9000), track(3, 0), track(4, 3000, 3000)])
        self.assertEqual(modes, ["race"])
        ranked = {o["set"]["multiplayer data.spawn order"]: o["pos"][0] for o in races(objects)}
        self.assertEqual(ranked, {"0": 0, "1": 3000, "2": 9000})
        for o in objects:
            self.assertEqual(o["set"]["multiplayer data.owner team"], co.MARKER_TEAM)
            self.assertEqual(o["set"]["multiplayer data.boundary shape"], "cylinder")

    def test_race_radius_stays_six_metres_on_an_open_track(self):
        self.assertAlmostEqual(co.race_radius([[0, 0, 0], [5000, 0, 0], [5000, 5000, 0]]) * co.CM_PER_WORLD_UNIT,
                               600, places=1)

    def test_race_radius_shrinks_for_the_closest_pair_and_counts_the_closing_leg(self):
        close = [[0, 0, 0], [5000, 0, 0], [5000, 5000, 0], [800, 0, 0]]
        self.assertAlmostEqual(co.race_radius(close) * co.CM_PER_WORLD_UNIT, 400, places=1)

    def test_race_radius_stops_at_its_floor(self):
        tight = [[0, 0, 0], [100, 0, 0], [5000, 0, 0]]
        self.assertAlmostEqual(co.race_radius(tight) * co.CM_PER_WORLD_UNIT, 250, places=1)

    def test_a_long_closing_leg_is_left_as_data(self):
        far = [track(0, 0), track(1, 5000), track(2, 700000)]
        self.assertEqual(len(races(co.objective_objects(far)[0])), 3)

    def test_two_race_flags_on_one_index_stop_the_run(self):
        with self.assertRaises(ValueError):
            co.objective_objects([track(1, 0), track(1, 5000)])

    def test_one_race_flag_is_no_track(self):
        self.assertEqual(co.objective_objects([track(0, 0)]), ([], []))

    def test_modes_come_from_the_map(self):
        self.assertEqual(co.objective_objects([])[1], [])
        self.assertEqual(co.objective_objects([corner(0, 0)])[1], [])
        self.assertEqual(co.objective_objects([track(0, 0), track(1, 5000)])[1], ["race"])
        self.assertEqual(co.objective_objects([ball(8), ball(8, 100.0)])[1], ["oddball"])

    def test_halo2_uses_the_first_ball_in_scenario_order_on_rebake(self):
        markers = [ball(8, 100), corner(1, 2), ball(0, 200), ball(8, 300)]
        for game in ("halo2", "halo2_mcc", "halo1", "halo3", "haloreach", "halo2a", "halo4"):
            with self.subTest(game=game):
                level = {"game": game, "markers": copy.deepcopy(markers), "blam": {"objects": []}}
                co.apply(level)
                objects = level["blam"]["objects"]
                expected = [100] if game in ("halo2", "halo2_mcc") else [200, 100, 300]
                self.assertEqual([o["pos"][0] for o in objects], expected)
                self.assertTrue(all(o["set"]["multiplayer data.owner team"] == co.MARKER_TEAM for o in objects))
                home = objects[0]["set"]
                rule = (home["multiplayer data.spawn order"], home["multiplayer data.boundary shape"],
                        home["multiplayer data.boundary width or radius"])
                self.assertEqual(rule, ("40", "sphere", "0.5") if game in ("halo2", "halo2_mcc")
                                 else ("0", "cylinder", "1"))
                self.assertEqual(level["markers"], markers)
                self.assertEqual(co.settle(level), (level, False))

    def test_apply_takes_health_spots_out_of_the_spawn_search(self):
        spot = {"tag": "a", "set": {co.LABEL: co.HEALTH_LABEL, "multiplayer data.owner team": "neutral"}}
        level = {"blam": {"objects": [spot]}}
        co.apply(level)
        self.assertEqual(spot["set"]["multiplayer data.owner team"], co.MARKER_TEAM)

    def test_apply_can_leave_the_track_out(self):
        level = {"modes": ["slayer"], "blam": {"objects": []},
                 "markers": [corner(0, 0), corner(900, 0), corner(0, 900), ball(0),
                             track(0, 5000), track(1, 0, 1000)]}
        co.apply(level, race=False)
        self.assertEqual(level["modes"], ["slayer", "koth", "oddball"])
        self.assertEqual(races(level["blam"]["objects"]), [])
        self.assertNotIn("race_flags", level)
        self.assertIn("koth_hills", level)

    def test_apply_keeps_other_objects_and_is_idempotent(self):
        level = {"modes": ["slayer", "ctf"], "blam": {"objects": [{"tag": "a", "set": {co.LABEL: "ctf_flag_return"}}]},
                 "markers": [corner(0, 0), corner(900, 0), corner(0, 900), ball(0),
                             track(4, 5000), track(1, 0, 1000)]}
        co.apply(level)
        self.assertEqual(level["modes"], ["slayer", "ctf", "koth", "oddball", "race"])
        self.assertEqual(len(level["blam"]["objects"]), 5)
        self.assertEqual(len(level["koth_hills"]), 1)
        self.assertEqual(len(level["koth_hills"][0]), 4)
        self.assertEqual([f[:2] for f in level["race_flags"]], [[0, 1000], [5000, 0.0]])
        self.assertEqual(len(level["race_flags"][0]), 4)
        again = copy.deepcopy(level)
        co.apply(again)
        self.assertEqual(again, level)

    def test_apply_drops_what_the_markers_no_longer_give(self):
        level = {"modes": ["slayer", "race"], "race_flags": [[0, 0, 0, 600]],
                 "blam": {"objects": [{"tag": "a", "set": {co.LABEL: co.RACE_LABEL}}]}, "markers": []}
        co.apply(level)
        self.assertEqual(level["modes"], ["slayer"])
        self.assertNotIn("race_flags", level)
        self.assertEqual(level["blam"]["objects"], [])


class Rebake(unittest.TestCase):
    def level(self):
        spot = {"tag": "s", "set": {co.LABEL: co.HEALTH_LABEL, "multiplayer data.owner team": "neutral"}}
        crate = {"tag": "c", "set": {"multiplayer data.owner team": "neutral"}}
        return {"modes": ["slayer"], "landscape": {"a": 1}, "blam": {"objects": [spot, crate], "single_bsp": 0},
                "markers": [track(0, 0), track(1, 5000)]}

    def test_objectives_change_only_what_they_may(self):
        old = self.level()
        self.assertEqual(ao.level_changes(old, co.apply(copy.deepcopy(old))), [])

    def test_halo2_rebake_refreshes_only_legacy_pad_radii(self):
        for game in ("halo2", "halo2_mcc", "halo1", "halo3", "haloreach"):
            with self.subTest(game=game):
                old = self.level()
                old["game"] = game
                old["blam"]["objects"] = [
                    {"tag": co.TELEPORTERS + "teleporter_" + kind, "group": "scenery",
                     "pos": [1, 2, 3], "set": {co.CHANNEL: "bravo", co.PAD_RADIUS: radius,
                         "multiplayer data.boundary shape": shape, "multiplayer data.owner team": co.MARKER_TEAM}}
                    for kind, radius, shape in (("sender", "0.35", "cylinder"), ("receiver", "0.35", "cylinder"),
                                                ("2way", "0.35", "cylinder"), ("sender", "0.4", "cylinder"),
                                                ("sender", "0.35", "box"))]
                fresh = co.apply(copy.deepcopy(old))
                radius = "0.5" if game in ("halo2", "halo2_mcc") else "0.35"
                self.assertEqual([o["set"][co.PAD_RADIUS] for o in fresh["blam"]["objects"][:5]],
                                 [radius, radius, radius, "0.4", "0.35"])
                self.assertFalse(ao.level_changes(old, fresh))
                self.assertEqual(co.settle(fresh), (fresh, False))
                first = fresh["blam"]["objects"][0]["set"]
                first[co.PAD_RADIUS] = "0.9"
                self.assertTrue(ao.level_changes(old, fresh))
                first[co.PAD_RADIUS] = radius
                first[co.CHANNEL] = "charlie"
                self.assertTrue(ao.level_changes(old, fresh))
                self.assertEqual(old["blam"]["objects"][0]["set"][co.PAD_RADIUS], "0.35")

    def test_a_loader_key_changing_stops_the_pack(self):
        old = self.level()
        new = co.apply(copy.deepcopy(old))
        new["landscape"]["a"] = 2
        self.assertTrue(ao.level_changes(old, new))

    def test_a_scenario_setting_changing_stops_the_pack(self):
        old = self.level()
        new = co.apply(copy.deepcopy(old))
        new["blam"]["single_bsp"] = 1
        self.assertTrue(ao.level_changes(old, new))

    def test_another_objects_team_changing_stops_the_pack(self):
        old = self.level()
        new = co.apply(copy.deepcopy(old))
        new["blam"]["objects"][1]["set"]["multiplayer data.owner team"] = "red"
        self.assertTrue(ao.level_changes(old, new))

    def test_a_lost_object_stops_the_pack(self):
        old = self.level()
        new = co.apply(copy.deepcopy(old))
        del new["blam"]["objects"][1]
        self.assertTrue(ao.level_changes(old, new))

    def test_a_manifest_keeps_all_but_its_release_fields(self):
        old = {"name": "A", "version": "1.0.0", "deps": [], "map": {"code": "AAA", "modes": ["slayer"], "size": "small"}}
        new = copy.deepcopy(old)
        new["version"] = "1.1.0"
        new["map"]["modes"].append("race")
        self.assertEqual(ao.manifest_changes(old, new), [])
        del new["map"]["size"]
        self.assertTrue(ao.manifest_changes(old, new))

    def test_the_runtime_range_is_the_packs_own(self):
        self.assertEqual(ao.runtime_range({"deps": [{"slug": ao.RUNTIME, "range": "^1.16.0"}]}), ("^1.16.0", []))
        other = {"slug": "pack", "range": "*"}
        self.assertEqual(ao.runtime_range({"deps": [other]}), (None, [other]))


if __name__ == "__main__":
    unittest.main()
