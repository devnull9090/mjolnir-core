#!/usr/bin/env python3
"""gen_ce_level's netgame equipment: the game types that place a pickup, the
sets they share with the spawn points, respawn times and the starting kits.
Run from tools/level: python -m unittest test_netgame_items."""
import json
import os
import struct
import tempfile
import unittest

import add_netgame
import build_weapon_respawn
import build_weapon_tuning
import ce_starting_equipment
import gen_ce_level as g

WEAPONS = ["assault_rifle", "battle_rifle", "smg", "magnum", "sniper_rifle", "shotgun", "rocket_launcher",
           "plasma_rifle", "plasma_rifle_red", "plasma_pistol", "needler"]


def resolve(section, asset):
    return {"w/ar": "assault_rifle", "w/pistol": "magnum", "w/smg": "smg", "w/br": "battle_rifle",
            "w/pp": "plasma_pistol", "w/shotgun": "shotgun", "w/needler": "needler"}.get(asset)


def entry(types, weapons, flags=0):
    return {"game_types": list(types), "flags": flags, "no_grenades": bool(flags & 1),
            "plasma_grenades": bool(flags & 2),
            "item_collections": [{"item_collection": w, "items": [{"asset": w, "tag_class": "weap", "weight": 100.0}]}
                                 for w in weapons]}


class Families(unittest.TestCase):
    def test_ce_game_types(self):
        self.assertEqual(g.item_families(["AllGames"], False), {"ctf", "slayer", "oddball", "king", "race"})
        self.assertEqual(g.item_families(["AllGamesExceptCtf"], False), {"slayer", "oddball", "king", "race"})
        self.assertEqual(g.item_families(["AllGamesExceptCtfAndRace"], False), {"slayer", "oddball", "king"})
        self.assertEqual(g.item_families(["Ctf", "Race", "None", "None"], False), {"ctf", "race"})
        # CE's Juggernaut is Oddball's engine, and Terminator was never played.
        self.assertEqual(g.item_families(["Juggernaut", "Terminator"], False), set())

    def test_halo2_game_types(self):
        every = {"ctf", "slayer", "oddball", "king", "race", "juggernaut"}
        self.assertEqual(g.item_families(["AllGames"], True), every)
        # Halo 2 reads 14 as 13, and Assault as CTF.
        self.assertEqual(g.item_families(["AllGamesExceptCtfAndRace"], True), every - {"ctf"})
        self.assertEqual(g.item_families(["Assault"], True), {"ctf"})
        self.assertEqual(g.item_families(["Ctf", "Slayer", "Oddball", "Juggernaut"], True),
                         {"ctf", "slayer", "oddball", "juggernaut"})
        # An entry that lists no game type is in none; so is Territories'.
        self.assertEqual(g.item_families(["None", "None", "None", "None"], True), set())
        self.assertEqual(g.item_families(["Territories", "Headhunter"], True), set())

    def test_pickups_share_the_spawn_sets_labels(self):
        sets = {}
        start = {"pos": [1.0, 0.0, 0.0], "facing": 0.0, "team": 0,
                 "game_types": ["AllGamesExceptCtfAndRace", "None", "None", "None"]}
        ctf = {"pos": [2.0, 0.0, 0.0], "facing": 0.0, "team": 0, "game_types": ["Ctf", "None", "None", "None"]}
        # Race has starts of its own, or it would spawn at Slayer's.
        race = {"pos": [3.0, 0.0, 0.0], "facing": 0.0, "team": 0, "game_types": ["Race", "None", "None", "None"]}
        g.spawn_plan([start, ctf, race], False, sets)
        mine = dict(sets)
        # A pickup the same game types place takes the spawn set's label, one
        # only CTF places a set of its own.
        self.assertEqual(g.set_label(sets, g.item_families(["AllGamesExceptCtfAndRace"], False)),
                         mine[frozenset({"slayer", "oddball", "king"})])
        self.assertEqual(g.set_label(sets, {"ctf"}), "spawn_set_%d" % len(mine))
        self.assertEqual(len(sets), len(mine) + 1)


class Respawn(unittest.TestCase):
    def test_only_a_levitating_pickup_stays_at_rest(self):
        # MJOLNIR Lobby holds every at-rest weapon and equipment where it was
        # placed (#535), so the flag must stay on levitating pickups alone.
        self.assertEqual(g.pickup_flags(True), {})
        self.assertEqual(g.pickup_flags(False), {"object data.placement flags": "0x0"})
        g.pickup_flags(False)["object data.placement flags"] = "0x20"
        self.assertEqual(g.NOT_AT_REST, {"object data.placement flags": "0x0"})

    def test_spawn_time(self):
        self.assertEqual(g.spawn_time({"spawn_time": 45, "collection_spawn_time": 0}, 0), "45")
        self.assertEqual(g.spawn_time({"spawn_time": 0, "collection_spawn_time": 60}, 0), "60")
        self.assertEqual(g.spawn_time({"spawn_time": 0, "collection_spawn_time": 0}, 0), str(g.DEFAULT_RESPAWN))
        self.assertEqual(g.spawn_time({"spawn_time": 30}, 3), str(30 + (3 * 7) % g.RESPAWN_SPREAD))
        # Halo 2: a negative time never comes back, which 0 says here.
        self.assertEqual(g.spawn_time({"spawn_time": -8739, "collection_spawn_time": 60}, 5), "0")


class Kits(unittest.TestCase):
    def test_halo2_one_kit_is_the_profile(self):
        kits = g.starting_kits([entry(["AllGames"], ["w/br", "w/smg"])], True, resolve, WEAPONS)
        self.assertEqual(len(kits), 1)
        self.assertEqual(kits[0]["weapons"], ["battle_rifle", "smg"])
        self.assertEqual((kits[0]["frag_grenades"], kits[0]["plasma_grenades"]), (2, 0))
        self.assertTrue(kits[0]["profile"])
        self.assertEqual(kits[0]["traits"], {"primary_weapon": 254, "secondary_weapon": 254, "grenades": 1})

    def test_halo3_profile_through_its_tag_map(self):
        """A Halo 3 starting profile as scenario.rs stages it, its weapons
        named through the Halo 3 tag map: a battle rifle and SMG start
        comes out as one, with the profile's own grenade counts."""
        import json
        import os
        root = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
        tags = json.load(open(os.path.join(root, "defs", "level", "h3-tag-map.json")))["weapons"]
        palette = json.load(open(os.path.join(root, "defs", "level", "palette-map.json")))

        def h3(section, asset):
            return next((c for c in tags.get(asset, []) if c in palette[section]), None)

        profile = {"game_types": ["AllGames", "None", "None", "None"], "flags": 0, "no_grenades": False,
                   "plasma_grenades": False, "h3_grenades": [1, 3, 0, 0],
                   "item_collections": [
                       {"item_collection": None, "items": [{"asset": "objects\\weapons\\rifle\\battle_rifle\\battle_rifle",
                                                            "tag_class": "weap", "weight": 1.0}]},
                       {"item_collection": None, "items": [{"asset": "objects\\weapons\\rifle\\smg\\smg",
                                                            "tag_class": "weap", "weight": 1.0}]}]}
        kits = g.starting_kits([profile], True, h3, palette["trait_weapons"])
        self.assertEqual(len(kits), 1)
        self.assertEqual(kits[0]["weapons"], ["battle_rifle", "smg"])
        self.assertEqual((kits[0]["frag_grenades"], kits[0]["plasma_grenades"]), (1, 3))
        self.assertTrue(kits[0]["profile"])
        self.assertEqual(len(kits[0]["families"]), len(g.all_families(True)))

    def test_flags(self):
        none = g.starting_kits([entry(["AllGames"], ["w/smg"], 1)], True, resolve, WEAPONS)[0]
        self.assertEqual((none["frag_grenades"], none["plasma_grenades"]), (0, 0))
        plasma = g.starting_kits([entry(["AllGames"], ["w/smg"], 2)], True, resolve, WEAPONS)[0]
        self.assertEqual((plasma["frag_grenades"], plasma["plasma_grenades"]), (0, 2))

    def test_second_weapon_is_the_next_different_one(self):
        kit = g.starting_kits([entry(["AllGames"], ["w/smg", "w/smg", "w/pistol", "w/br"])], True, resolve, WEAPONS)[0]
        self.assertEqual(kit["weapons"], ["smg", "magnum"])
        # A weapon the game has nothing for is passed over.
        kit = g.starting_kits([entry(["AllGames"], ["w/c4", "w/pistol"])], True, resolve, WEAPONS)[0]
        self.assertEqual(kit["weapons"], ["magnum"])

    def test_ce_kits_by_game_type(self):
        # Blood Gulch: CTF's kit, and every other game's.
        kits = g.starting_kits([entry(["Ctf"], ["w/ar", "w/pistol"]), entry(["AllGamesExceptCtf"], ["w/pp"], 1)],
                               False, resolve, WEAPONS, (2, 0))
        ctf, rest = kits
        self.assertEqual(ctf["families"], ["ctf"])
        self.assertFalse(ctf["profile"])
        # Named by their place in the game's weapon list; two frags are trait 4.
        self.assertEqual(ctf["traits"], {"primary_weapon": 0, "secondary_weapon": 3, "grenades": 4})
        self.assertEqual(rest["families"], ["king", "oddball", "race", "slayer"])
        self.assertTrue(rest["profile"])
        self.assertEqual((rest["frag_grenades"], rest["plasma_grenades"]), (0, 0))

    def test_the_first_entry_naming_a_game_wins(self):
        kits = g.starting_kits([entry(["Ctf", "Oddball", "King"], ["w/pistol", "w/ar"], 2), entry(["Race"], ["w/pp"], 1),
                                entry(["AllGamesExceptCtfAndRace"], ["w/pistol"], 2)], False, resolve, WEAPONS, (2, 0))
        self.assertEqual([k["families"] for k in kits], [["ctf", "king", "oddball"], ["race"], ["slayer"]])
        self.assertEqual(kits[2]["traits"], {"primary_weapon": 3, "secondary_weapon": 255, "grenades": 8})

    def test_ce_fallback_for_games_no_entry_lists(self):
        fallback = [{"asset": "w/ar", "tag_class": "weap"}, {"asset": "w/pistol", "tag_class": "weap"}]
        kits = g.starting_kits([], False, resolve, WEAPONS, (2, 0), fallback)
        self.assertEqual(len(kits), 1)
        self.assertEqual(kits[0]["weapons"], ["assault_rifle", "magnum"])
        self.assertEqual(kits[0]["families"], ["ctf", "king", "oddball", "race", "slayer"])
        kits = g.starting_kits([entry(["Ctf"], ["w/shotgun"])], False, resolve, WEAPONS, (2, 0), fallback)
        self.assertEqual([k["families"] for k in kits], [["ctf"], ["king", "oddball", "race", "slayer"]])
        # Halo 2 has no such rule.
        self.assertEqual(g.starting_kits([], True, resolve, WEAPONS), [])

    def test_grenade_trait(self):
        self.assertEqual(g.grenade_trait(0, 0), 2)
        self.assertEqual([g.grenade_trait(n, 0) for n in (1, 2, 3, 4)], [3, 4, 5, 6])
        self.assertEqual([g.grenade_trait(0, n) for n in (1, 2, 3, 4)], [7, 8, 9, 10])
        self.assertEqual(g.grenade_trait(2, 2), 12)

    def test_a_kit_weapon_must_be_in_the_weapon_list(self):
        with self.assertRaises(SystemExit):
            g.starting_kits([entry(["Ctf"], ["w/needler"]), entry(["AllGamesExceptCtf"], ["w/pp"])],
                            False, resolve, ["assault_rifle", "plasma_pistol"])


class Generic(unittest.TestCase):
    def test_generic_kit_names_its_weapons_and_grenades(self):
        carried = [{"asset": "w/ar", "tag_class": "weap"}, {"asset": "w/pistol", "tag_class": "weap"}]
        kit = g.generic_kit(carried, resolve, WEAPONS, (2, 0))
        self.assertEqual(kit, {"weapons": ["assault_rifle", "magnum"], "frag_grenades": 2, "plasma_grenades": 0,
                               "traits": {"primary_weapon": 0, "secondary_weapon": 3, "grenades": 4}})

    def test_no_generic_kit_without_weapons(self):
        # Halo 2's staging names none; a weapon the game has nothing for is none either.
        self.assertIsNone(g.generic_kit(None, resolve, WEAPONS, (2, 0)))
        self.assertIsNone(g.generic_kit([{"asset": "w/c4", "tag_class": "weap"}], resolve, WEAPONS, (2, 0)))


def ce_map(tags, scenario=0):
    """The least of a CE cache file the kit reader opens: a header, a tag
    index and `tags`, a list of (class, path or None for a name pointing
    outside the file, body)."""
    tag_off, magic = 0x800, 0x40440000
    index = tag_off + 0x28
    names_at = index + len(tags) * 0x20
    names, bodies, entries = b"", b"", []
    for cls, path, _ in tags:
        entries.append([cls, names_at + len(names) if path is not None else 0x7FFF0000])
        names += (path or "").encode("latin1") + b"\0"
    bodies_at = names_at + len(names)
    table = b""
    for i, (entry, (_, _, body)) in enumerate(zip(entries, tags)):
        cls, name_at = entry
        table += struct.pack("<4s4s4sIII8x", cls[::-1].encode("latin1"), b"\xff" * 4, b"\xff" * 4, 0xE1740000 + i,
                             name_at + magic if name_at < 0x7FFF0000 else name_at, bodies_at + len(bodies) + magic)
        bodies += body
    head = b"daeh" + b"\0" * 12 + struct.pack("<I", tag_off)
    head += b"\0" * (tag_off - len(head))
    head += struct.pack("<IIII", index + magic, 0xE1740000 + scenario, 0, len(tags)) + b"\0" * (0x28 - 16)
    return head + table + names + bodies


class ProtectedMaps(unittest.TestCase):
    def read(self, data):
        with tempfile.TemporaryDirectory() as folder:
            path = os.path.join(folder, "test.map")
            with open(path, "wb") as f:
                f.write(data)
            return ce_starting_equipment.read(path)

    def test_a_plain_map_reads(self):
        out = self.read(ce_map([("scnr", "levels\\test\\test", b"\0" * 0x400)]))
        self.assertEqual(out["starting_equipment"], [])

    def test_a_scrambled_scenario_is_refused_in_words(self):
        # Yoyorast Island: most tags read as class `ztpt`, path `<zteam>`.
        with self.assertRaisesRegex(ValueError, "protected map"):
            self.read(ce_map([("ztpt", "<zteam>", b"\0" * 0x400)]))

    def test_a_tag_name_outside_the_file_does_not_stop_the_read(self):
        with self.assertRaisesRegex(ValueError, "protected map"):
            self.read(ce_map([("ztpt", None, b"\0" * 0x400), ("bitm", "<zteam>", b"")]))
        out = self.read(ce_map([("scnr", "levels\\test\\test", b"\0" * 0x400), ("bitm", None, b"")]))
        self.assertEqual(out["starting_equipment"], [])


class WeaponRespawn(unittest.TestCase):
    AS_WEAPON = {"type": "weapon", "spawn timer type": "starts on disturbance", "default spawn time": "30",
                 "default abandonment time": "60"}
    ORDINARY = {"type": "ordinary", "spawn timer type": "starts on death", "default spawn time": "",
                "default abandonment time": ""}

    def test_a_weapon_not_set_up_as_one_takes_the_reference(self):
        tags = {"t/ar": self.AS_WEAPON, "t/br": self.ORDINARY, "t/smg": self.AS_WEAPON, "t/none": None}
        reference, values, change = build_weapon_respawn.plan(
            {"assault_rifle": "t/ar", "battle_rifle": "t/br", "smg": "t/smg", "beam": "t/none"}, tags.get)
        self.assertEqual(reference, "assault_rifle")
        self.assertEqual(list(change), ["battle_rifle"])
        self.assertEqual(values[reference], self.AS_WEAPON)

    def test_nothing_changes_when_every_weapon_is_one(self):
        _, _, change = build_weapon_respawn.plan({"a": "t/a", "b": "t/b"}, lambda path: self.AS_WEAPON)
        self.assertEqual(change, {})

    def test_enum_text_loses_its_number(self):
        self.assertEqual(build_weapon_respawn.plain("weapon (1)"), "weapon")
        self.assertEqual(build_weapon_respawn.plain("starts on disturbance (1)"), "starts on disturbance")
        self.assertEqual(build_weapon_respawn.plain("30"), "30")


class WeaponTuning(unittest.TestCase):
    ENTRY = {"name": "gun", "group": "damage_effect", "tag": "a/gun", "fields": {
        "flags": {"shipped": "0x2002", "tuned": "0x1002002"}, "damage": {"shipped": "18", "tuned": "6"}}}

    def test_flags_compare_by_their_word(self):
        self.assertTrue(build_weapon_tuning.same("one | two (0x2002)", "0x2002"))
        self.assertFalse(build_weapon_tuning.same("one | two (0x2002)", "0x1002002"))
        self.assertFalse(build_weapon_tuning.same(None, "18"))

    def test_a_changed_game_tag_is_named(self):
        self.assertEqual(build_weapon_tuning.differences(self.ENTRY, {"flags": "x (0x2002)", "damage": "18"}, "shipped"), [])
        wrong = build_weapon_tuning.differences(self.ENTRY, {"flags": "x (0x2002)", "damage": "12"}, "shipped")
        self.assertEqual(len(wrong), 1)
        self.assertIn("damage", wrong[0])

    def test_only_the_named_tag_is_taken(self):
        self.assertTrue(build_weapon_tuning.is_tag("../Content/Tags/a/gun-damage_effect.ubulk", self.ENTRY))
        self.assertFalse(build_weapon_tuning.is_tag("../Content/Tags/a/gun_super-damage_effect.ubulk", self.ENTRY))

    def test_every_field_is_set(self):
        cmd = build_weapon_tuning.pack_command(self.ENTRY, "out")
        self.assertIn("flags=0x1002002", cmd)
        self.assertIn("damage=6", cmd)
        self.assertIn("pakchunk990-MJOLNIRTUNE-gun_P", cmd)

    def test_the_table_changes_every_field_it_names(self):
        with open(build_weapon_tuning.TABLE, encoding="utf-8") as stream:
            table = json.load(stream)["tags"]
        self.assertEqual(len({t["name"] for t in table}), len(table))
        for entry in table:
            for field in entry["fields"].values():
                self.assertNotEqual(field["shipped"], field["tuned"])


class Splice(unittest.TestCase):
    def level(self, **blam):
        return {"name": "x", "decor": [1], "blam": {"objects": [{"tag": "spawn"}], "weapons": [], "equipment": [],
                                                    "vehicles": [], **blam}}

    def test_only_the_netgame_lanes_move(self):
        shipped = self.level(weapons=[{"type": "assault_rifle", "pos": [1, 2, 3]}],
                             vehicles=[{"type": "ghost", "pos": [0, 0, 0],
                                        "set": {add_netgame.SPAWN: "30", "label": "kept"}}])
        shipped["lifts"] = ["kept"]
        fresh = self.level(weapons=[{"type": "battle_rifle", "pos": [1, 2, 3]}],
                           vehicles=[{"type": "ghost", "pos": [0, 0, 0],
                                      "set": {add_netgame.SPAWN: "50", add_netgame.ABANDON: "90", "label": "fresh"}}])
        fresh["decor"] = ["fresh"]
        fresh["starting_equipment"] = [{"families": ["slayer"], "weapons": ["smg"]}]
        fresh["generic_equipment"] = {"weapons": ["assault_rifle", "magnum"]}
        fresh["spawn_sets"] = [{"label": "spawn_set_0", "families": ["ctf"]}]
        level, why = add_netgame.splice(shipped, fresh)
        self.assertIsNone(why)
        self.assertEqual(level["generic_equipment"], fresh["generic_equipment"])
        self.assertEqual(level["blam"]["weapons"], fresh["blam"]["weapons"])
        self.assertEqual(level["blam"]["vehicles"][0]["set"],
                         {add_netgame.SPAWN: "50", add_netgame.ABANDON: "90", "label": "kept"})
        self.assertEqual((level["decor"], level["lifts"]), ([1], ["kept"]))
        self.assertEqual(level["starting_equipment"], fresh["starting_equipment"])
        self.assertEqual(add_netgame.rest(level), add_netgame.rest(shipped))

    def test_a_moved_vehicle_still_takes_its_times_and_other_vehicles_do_not(self):
        shipped = self.level(vehicles=[{"type": "shade", "pos": [9, 9, 9], "set": {add_netgame.SPAWN: "30"}}])
        fresh = self.level(vehicles=[{"type": "shade", "pos": [0, 0, 0], "set": {add_netgame.SPAWN: "250"}}])
        level, _ = add_netgame.splice(shipped, fresh)
        self.assertEqual(level["blam"]["vehicles"], [{"type": "shade", "pos": [9, 9, 9], "set": {add_netgame.SPAWN: "250"}}])
        fresh = self.level(vehicles=[{"type": "ghost", "pos": [9, 9, 9], "set": {add_netgame.SPAWN: "250"}}])
        level, _ = add_netgame.splice(shipped, fresh)
        self.assertEqual(level["blam"]["vehicles"], shipped["blam"]["vehicles"])

    def test_a_level_from_another_conversion_is_refused(self):
        shipped = self.level(weapons=[{"type": "smg", "pos": [100.0, 200.0, 300.0]}])
        fresh = self.level(weapons=[{"type": "smg", "pos": [150.0, 200.0, 300.0]}])
        level, why = add_netgame.splice(shipped, fresh)
        self.assertIsNone(level)
        self.assertIn("not this pack's conversion", why)

    def test_a_pickup_started_higher_is_still_this_conversion(self):
        shipped = self.level(weapons=[{"type": "smg", "pos": [100.0, 200.0, 300.0]}])
        fresh = self.level(weapons=[{"type": "smg", "pos": [100.0, 200.0, 371.9]}])
        level, why = add_netgame.splice(shipped, fresh)
        self.assertIsNone(why)
        self.assertEqual(level["blam"]["weapons"], fresh["blam"]["weapons"])

    def test_shipped_spawn_sets_must_lead(self):
        shipped = self.level()
        shipped["spawn_sets"] = [{"label": "spawn_set_0", "families": ["slayer"]}]
        fresh = self.level()
        fresh["spawn_sets"] = [{"label": "spawn_set_0", "families": ["ctf"]}]
        level, why = add_netgame.splice(shipped, fresh)
        self.assertIsNone(level)
        self.assertIn("spawn sets", why)


def square(z_at, half=5.0):
    """Two up-facing triangles (anticlockwise seen from above, as CE stages
    a floor) over [-half, half]^2, at heights z_at(x, y)."""
    p = lambda x, y: (x, y, z_at(x, y))
    a, b, c, d = p(-half, -half), p(half, -half), p(half, half), p(-half, half)
    return [(a, b, c), (a, c, d)]


class SlopeLift(unittest.TestCase):
    def test_flat_ground_adds_nothing(self):
        self.assertEqual(g.ground_rise(square(lambda x, y: 2.0), [0.0, 0.0, 2.01], 0.3), 0.0)

    def test_a_slope_lifts_by_the_rise_within_reach(self):
        # 45 degrees uphill along +x: the ground 0.3 away stands 0.3 higher.
        rise = g.ground_rise(square(lambda x, y: 2.0 + x), [0.0, 0.0, 2.001], 0.3)
        self.assertAlmostEqual(rise, 0.3, places=6)
        # Uphill between two bearings is still found on the ring.
        tilted = square(lambda x, y: 2.0 + 0.6 * x + 0.3 * y)
        self.assertGreater(g.ground_rise(tilted, [0.0, 0.0, 2.001], 0.3), 0.18)

    def test_a_ceiling_or_a_ledge_overhead_does_not_count(self):
        floor = square(lambda x, y: 0.0)
        ceiling = [(a, c, b) for a, b, c in square(lambda x, y: 0.2)]   # faces down
        ledge = square(lambda x, y: 0.5, half=0.2)                       # faces up, out of reach
        self.assertEqual(g.ground_rise(floor + ceiling + ledge, [0.0, 0.0, 0.001], 0.3), 0.0)

    def test_no_ground_under_the_origin_adds_nothing(self):
        self.assertEqual(g.ground_rise([], [0.0, 0.0, 1.0], 0.3), 0.0)
        self.assertEqual(g.ground_rise(square(lambda x, y: x), [9.0, 9.0, 9.0], 0.3), 0.0)
        self.assertEqual(g.ground_rise(square(lambda x, y: x), [0.0, 0.0, 0.0], 0.0), 0.0)

    def test_reach_is_the_models_farthest_corner_across(self):
        with tempfile.TemporaryDirectory() as d:
            path = os.path.join(d, "gun.gltf")
            with open(path, "w", encoding="utf-8") as f:
                f.write('{"accessors": [{"min": [-0.3, -0.1, -0.4], "max": [0.9, 0.2, 0.4]}],'
                        ' "meshes": [{"primitives": [{"attributes": {"POSITION": 0}}]}]}')
            # glTF is y up in metres: across is x and z, 3.048 m to the unit.
            self.assertAlmostEqual(g.model_reach(path, 3.048), (0.9 ** 2 + 0.4 ** 2) ** 0.5 / 3.048)
            self.assertEqual(g.model_reach(os.path.join(d, "missing.gltf"), 3.048), 0.0)


class Gen4AndReachPlacements(unittest.TestCase):
    def test_gen_ce_level_places_weapon_and_equipment_entries(self):
        import json
        import sys
        with tempfile.TemporaryDirectory() as d:
            staging = os.path.join(d, "staging")
            os.makedirs(staging)
            placement = {
                "source": "haloreach_mcc",
                "world_unit_meters": 3.048,
                "player_starts": [{"pos": [0.0, 0.0, 1.0], "facing": 0.0, "team": 0, "game_types": ["AllGames"]}],
                "netgame_flags": [],
                "entries": [
                    {
                        "kind": "weapon",
                        "asset": "objects\\weapons\\rifle\\dmr\\dmr",
                        "pos": [1.0, 0.0, 1.0],
                        "rot": [0.0, 0.0, 0.0],
                        "mp_filter": {"game_modes": ["AllGames"], "spawn_flags": 0},
                    },
                    {
                        "kind": "weapon",
                        "asset": "objects\\weapons\\melee\\energy_sword\\energy_sword",
                        "pos": [2.0, 0.0, 1.0],
                        "rot": [0.0, 0.0, 0.0],
                        "mp_filter": {"game_modes": ["AllGames"], "spawn_flags": 1},
                    },
                    {
                        "kind": "weapon",
                        "asset": "objects\\weapons\\rifle\\concussion_rifle\\concussion_rifle",
                        "pos": [3.0, 0.0, 1.0],
                        "rot": [0.0, 0.0, 0.0],
                        "mp_filter": {"game_modes": ["AllGames"], "spawn_flags": 0},
                    },
                    {
                        "kind": "weapon",
                        "asset": "objects\\weapons\\h2a_battle_rifle\\h2a_br",
                        "pos": [4.0, 0.0, 1.0],
                        "rot": [0.0, 0.0, 0.0],
                        "mp_filter": {"game_modes": ["AllGames"], "spawn_flags": 4},
                    },
                    {
                        "kind": "equipment",
                        "asset": "objects\\weapons\\h2a_frag_grenade\\h2a_frag_grenade",
                        "pos": [5.0, 0.0, 1.0],
                        "rot": [0.0, 0.0, 0.0],
                        "mp_filter": {"game_modes": ["AllGames"], "spawn_flags": 0},
                    },
                ],
            }
            with open(os.path.join(staging, "manifest.json"), "w", encoding="utf-8") as f:
                json.dump({"source": "haloreach_mcc"}, f)
            with open(os.path.join(staging, "placement.json"), "w", encoding="utf-8") as f:
                json.dump(placement, f)
            transform = {
                "canvas": "B40",
                "delta": [0.0, 0.0, 0.0],
                "bsp_index": 8,
                "scenario_bsp_index": 0,
                "own_bsp": True,
                "world_bounds": {"min": [-10.0, -10.0, -10.0], "max": [10.0, 10.0, 10.0]},
            }
            tpath = os.path.join(d, "test.sbsp.transform.json")
            out = os.path.join(d, "test.level.json")
            with open(tpath, "w", encoding="utf-8") as f:
                json.dump(transform, f)
            old_argv = sys.argv
            try:
                sys.argv = ["gen_ce_level.py", staging, tpath, out]
                g.main()
            finally:
                sys.argv = old_argv
            level = json.load(open(out, encoding="utf-8"))
            self.assertEqual([w["type"] for w in level["blam"]["weapons"]],
                             ["battle_rifle", "energy_sword", "fuel_rod_gun"])
            self.assertEqual([eq["type"] for eq in level["blam"]["equipment"]],
                             ["frag_grenade"])


def generate(source, entries, *, flags=()):
    """gen_ce_level.py on a staging of `source` with these placements: the
    level's `blam` section and what it reported."""
    import contextlib
    import io
    import json
    import sys
    with tempfile.TemporaryDirectory() as d:
        staging, transform, out = (os.path.join(d, n) for n in ("staging", "t.json", "test.level.json"))
        os.makedirs(staging)
        for path, data in (
                (os.path.join(staging, "manifest.json"), {"source": source}),
                (os.path.join(staging, "placement.json"),
                 {"world_unit_meters": 3.048, "netgame_flags": flags, "entries": entries,
                  "player_starts": [{"pos": [0.0, 0.0, 1.0], "facing": 0.0, "team": 0, "game_types": ["AllGames"]}]}),
                (transform, {"canvas": "B40", "delta": [0.0, 0.0, 0.0], "bsp_index": 8, "scenario_bsp_index": 0,
                             "own_bsp": True, "world_bounds": {"min": [-99.0] * 3, "max": [99.0] * 3}})):
            with open(path, "w", encoding="utf-8") as f:
                json.dump(data, f)
        old_argv, report = sys.argv, io.StringIO()
        try:
            sys.argv = ["gen_ce_level.py", staging, transform, out]
            with contextlib.redirect_stdout(report), contextlib.redirect_stderr(report):
                g.main()
        finally:
            sys.argv = old_argv
        with open(out, encoding="utf-8") as f:
            return json.load(f)["blam"], report.getvalue()


class ObjectiveFlags(unittest.TestCase):
    def test_halo2_widens_the_trigger_without_joining_distinct_pads(self):
        import math

        def flag(kind, x, channel, facing=0):
            return {"type": kind, "pos": [x, 0, 0], "facing": facing, "channel": channel, "team": 8}

        # Each landing is 0.4 wu from the opposing source. A pairing test
        # using the wider trigger radius would incorrectly combine them.
        flags = [flag("TeleportFrom", 0, 1), flag("TeleportTo", 5.4, 1, math.pi),
                 flag("TeleportFrom", 5, 2), flag("TeleportTo", 0.4, 2, math.pi),
                 flag("OddballSpawn", 2, 0), flag("OddballSpawn", 4, 0)]
        for source in ("halo2_mcc", "halo_ce", "halo3_mcc", "haloreach_mcc", "halo2a_mcc"):
            with self.subTest(source=source):
                objects = generate(source, [], flags=flags)[0]["objects"]
                pads = [o for o in objects if "multiplayer data.teleporter channel" in o["set"]]
                self.assertEqual(len(pads), 4)
                radius = "0.5" if source == "halo2_mcc" else "0.35"
                self.assertEqual({p["set"]["multiplayer data.boundary width or radius"] for p in pads}, {radius})
                balls = [o for o in objects if o["set"].get("multiplayer data.megalo label") == "oddball_spawn"]
                self.assertEqual(len(balls), 1 if source == "halo2_mcc" else 2)
                self.assertAlmostEqual(balls[0]["pos"][0], 2 * 304.8)


class Tilt(unittest.TestCase):
    """The whole staged rotation of Halo 2's floating pickups, and of the
    vehicles that lean with the ground: `yaw` alone stands them upright."""

    BATTLE_RIFLE = [-2.070239782333374, -0.7393441796302795, -1.5029536485671997]
    BANSHEE = [-2.5528297424316406, -0.4811234176158905, -0.28791406750679016]
    # Relic's Warthog, 0.19 wu over a dune that rises 0.28 along x and 0.18
    # along y.
    DUNE = [77.76619720458984, -203.69500732421875, -3.403510093688965]
    WARTHOG = [-3.1266353130340576, 0.4607006013393402, 0.17859779298305511]
    ROTATION = "object data.rotation"

    def dune(self):
        x, y, z = self.DUNE
        return [tuple((a + x, b + y, c) for a, b, c in t)
                for t in square(lambda a, b: z - 0.185 + 0.282 * a + 0.180 * b)]

    def level(self, source, weapon, vehicle):
        """Containment's floating battle rifle, its brute shot (which falls)
        and a level pickup, Relic's Warthog on its dune and Containment's
        Banshee with no ground near, from a staging of `source`."""
        from unittest import mock

        def pickup(pos, rot, levitate):
            return {"kind": "netgame_equipment", "asset": weapon, "tag_class": "weap", "pos": pos, "rot": rot,
                    "game_types": ["AllGames"], "spawn_time": 60, "levitate": levitate}

        def placed(pos, rot):
            return {"kind": "vehicle", "asset": vehicle, "tag_class": "vehi", "spawn_flags": 3855, "team": 0,
                    "game_types": ["AllGames"], "spawn_time": 50, "respawn_on_empty_time": 75, "pos": pos, "rot": rot}

        with mock.patch.object(g, "collision_triangles", return_value=self.dune()):
            return generate(source, [
                pickup([-2.280519962310791, 53.62220001220703, 0.9308189749717712], self.BATTLE_RIFLE, True),
                pickup([-76.6539535522461, -15.45378303527832, 1.2625036239624023],
                       [-1.6130691766738892, -0.9770165681838989, -2.295806646347046], False),
                pickup([0.0, 0.0, 1.0], [1.5707963705062866, 0.0, 0.0], True),
                placed(self.DUNE, self.WARTHOG),
                placed([2.775602340698242, 61.30679702758789, -0.4374980032444], self.BANSHEE),
            ])[0]

    def same_pose(self, placement, rot):
        text = placement["set"][self.ROTATION]
        got, want = g.ce_rotation(*(float(v) for v in text.strip("()").split(","))), g.ce_rotation(*rot)
        for i in range(3):
            for j in range(3):
                self.assertAlmostEqual(got[i][j], want[i][j], places=5)

    def test_halo_2s_floating_pickups_and_leaning_vehicles_keep_pitch_and_roll(self):
        blam = self.level("halo2_mcc", "objects\\weapons\\rifle\\battle_rifle\\battle_rifle",
                          "objects\\vehicles\\warthog\\warthog")
        rifle, falling, level = blam["weapons"]
        warthog, banshee = blam["vehicles"]
        self.same_pose(rifle, self.BATTLE_RIFLE)
        self.same_pose(warthog, self.WARTHOG)
        # The rifle points up, 64 degrees from level.
        self.assertAlmostEqual(g.ce_rotation(*self.BATTLE_RIFLE)[2][0], 0.898, places=3)
        # What falls turns as it lands, and what is upright needs no override.
        self.assertNotIn(self.ROTATION, falling["set"])
        self.assertNotIn(self.ROTATION, level["set"])
        self.assertNotIn(self.ROTATION, banshee["set"])
        self.assertEqual([p["yaw"] for p in (rifle, falling, level, warthog, banshee)],
                         [118.6, 92.4, -90.0, 179.1, 146.3])

    def test_a_vehicle_leans_only_with_the_ground_under_it(self):
        self.assertTrue(g.leans_with_ground(self.dune(), self.DUNE, self.WARTHOG))
        # Leaning the other way on the same dune, it would dig in.
        self.assertFalse(g.leans_with_ground(self.dune(), self.DUNE, [-a for a in self.WARTHOG]))
        # Burial Mounds' turret, on a hill of the same 10 degrees.
        turret, hill = [0.21218490600585938, 0.16605201363563538, 0.031616464257240295], lambda x, y: 0.177 * x + 0.044 * y
        self.assertTrue(g.leans_with_ground(square(hill), [0.0, 0.0, 0.017], turret))
        # District's Warthog leans 9 degrees over a level street.
        self.assertFalse(g.leans_with_ground(square(lambda x, y: 0.0), [0.0, 0.0, 0.0002],
                                             [-1.9927936792373657, 7.781182365107497e-10, 0.15098772943019867]))
        # The floor of the shaft Containment's Banshees span is too far down
        # to say anything, even one sloped as they lean.
        shaft = square(lambda x, y: -3.08 - 0.54 * x - 0.29 * y)
        self.assertFalse(g.leans_with_ground(shaft, [0.0, 0.0, 0.0], self.BANSHEE))
        self.assertTrue(g.leans_with_ground(shaft, [0.0, 0.0, -3.0], self.BANSHEE))
        self.assertFalse(g.leans_with_ground([], [0.0, 0.0, 0.0], self.BANSHEE))

    def test_other_games_keep_the_yaw_alone(self):
        for source, weapon, vehicle in (
                ("halo1_classic", "weapons\\sniper rifle\\sniper rifle", "vehicles\\warthog\\mp_warthog"),
                ("halo_ce", "weapons\\sniper rifle\\sniper rifle", "vehicles\\warthog\\mp_warthog"),
                ("halo3_mcc", "objects\\weapons\\rifle\\battle_rifle\\battle_rifle", "objects\\vehicles\\warthog\\warthog"),
                ("haloreach_mcc", "objects\\weapons\\rifle\\dmr\\dmr", "objects\\vehicles\\human\\warthog\\warthog"),
                ("halo4_mcc", "objects\\weapons\\rifle\\battle_rifle\\battle_rifle", "objects\\vehicles\\human\\warthog\\warthog")):
            with self.subTest(source):
                blam = self.level(source, weapon, vehicle)
                placed = blam["weapons"] + blam["vehicles"]
                self.assertEqual(len(placed), 5)
                self.assertFalse([p for p in placed if self.ROTATION in p["set"]])


class VehicleVariants(unittest.TestCase):
    """Halo 2's vehicle collections name a model variant of one tag: the
    gauss and the chaingun Warthog are both objects\\vehicles\\warthog."""

    VARIANT = "permutation data.variant name"

    def placed(self):
        """Zanzibar's two Warthogs and one of Containment's Scorpions."""
        def vehicle(name, variant, pos):
            asset = f"objects\\vehicles\\{name}\\{name}"
            return {"kind": "vehicle", "asset": asset, "tag_class": "vehi", "spawn_flags": 3855, "team": 0,
                    "game_types": ["AllGames"], "spawn_time": 60, "respawn_on_empty_time": 75, "pos": pos,
                    "rot": [0.0, 0.0, 0.0], "collection_permutations": [
                        {"asset": asset, "tag_class": "vehi", "weight": 1.0, "variant": variant}]}
        blam, report = generate("halo2_mcc", [vehicle("warthog", "default", [1.0, 0.0, 0.0]),
                                              vehicle("warthog", "gauss", [5.0, 0.0, 0.0]),
                                              vehicle("scorpion", "multiplayer", [9.0, 0.0, 0.0])])
        return [v["set"].get(self.VARIANT) for v in blam["vehicles"]], report

    def test_a_variant_nothing_stands_in_for_is_placed_plain_and_reported(self):
        variants, report = self.placed()
        self.assertEqual(variants, [None, None, None])
        self.assertIn("1 x objects/vehicles/warthog/warthog as the plain warthog: nothing stands in for its gauss "
                      "variant", report)
        self.assertIn("1 x objects/vehicles/scorpion/scorpion as the plain scorpion: nothing stands in for its "
                      "multiplayer variant", report)
        self.assertNotIn("default variant", report)

    def test_one_variant_of_a_tag_can_map_without_the_others(self):
        from unittest import mock
        with mock.patch.dict(g.VEHICLE_VARIANTS, {("objects/vehicles/warthog/warthog", "gauss"): "gauss"}):
            variants, report = self.placed()
        self.assertEqual(variants, [None, "gauss", None])
        self.assertNotIn("gauss variant", report)


if __name__ == "__main__":
    unittest.main()
