#!/usr/bin/env python3
"""Random items (#469): an item collection of several items placed as a spot
the game variant draws at, its group in the level file, the whole-number
weights, the one object type table, and what stays a fixed pickup.
Run from tools/level: python -m unittest test_random_items."""
import contextlib
import io
import json
import math
import os
import re
import sys
import tempfile
import unittest

import add_netgame
import gen_ce_level as g
import release_loss
import runtime_needs

HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.abspath(os.path.join(HERE, "..", ".."))

SHIELD, CAMO = 21, 22
KNOWN = {"powerups/over shield": ("overshield", "equipment", SHIELD),
         "powerups/active camouflage": ("active_camouflage", "equipment", CAMO),
         "weapons/sniper rifle/sniper rifle": ("sniper_rifle", "weapons", 4),
         "weapons/shotgun/shotgun": ("shotgun", "weapons", 5),
         "weapons/pistol/pistol": ("magnum", "weapons", 3),
         "weapons/needler/needler": ("needler", "weapons", 10),
         "weapons/rocket launcher/rocket launcher": ("rocket_launcher", "weapons", 6)}


def lookup(asset, tag_class):
    found = KNOWN.get(asset.replace("\\", "/"))
    if not found:
        return None, "nothing in this game stands in for it"
    return {"type": found[0], "section": found[1], "object_type": found[2]}, None


def entry(*perms, key="collection_permutations"):
    return {"kind": "netgame_equipment", "item_collection": "item collections/test",
            key: [{"asset": a, "tag_class": "eqip", "weight": w} for a, w in perms]}


class ObjectTypes(unittest.TestCase):
    """defs/level/object-types.json is the list by index: the runtime pack's
    build, the variant writer and the level generator must agree on it."""

    def setUp(self):
        with open(g.OBJECT_TYPES, encoding="utf-8") as f:
            self.rows = json.load(f)["object_types"]

    def test_the_runtime_build_sets_every_entry_it_adds(self):
        with open(os.path.join(HERE, "build_ctf_flag.sh"), encoding="utf-8") as f:
            script = f.read()
        built = {}
        for index, field, value in re.findall(r"--set 'object types\[(\d+)\]\.(name|object)=([^']*)'", script):
            self.assertNotIn((int(index), field), built, "an entry set twice")
            built[(int(index), field)] = value
        added = [r for r in self.rows if r["source"] == "mjolnir"]
        self.assertEqual({i for i, _ in built}, {r["index"] for r in added})
        for row in added:
            self.assertEqual(built[(row["index"], "name")], row["name"])
            self.assertEqual(built[(row["index"], "object")], row["object"])
        # One entry appended per duplicate, onto the game's eighteen.
        self.assertEqual(18 + len(re.findall(r"--duplicate 'object types\[\d+\]'", script)), len(self.rows))

    def test_the_list_is_in_order_and_the_games_entries_come_first(self):
        self.assertEqual([r["index"] for r in self.rows], list(range(len(self.rows))))
        self.assertEqual([r["source"] for r in self.rows[:18]], ["game"] * 18)
        self.assertTrue(all(r["source"] == "mjolnir" for r in self.rows[18:]))
        # Released entries keep their places.
        self.assertEqual([(r["index"], r["name"]) for r in self.rows[18:23]],
                         [(18, "flag"), (19, "health_pack"), (20, "flag_blue"), (21, "overshield"),
                          (22, "active_camouflage")])
        self.assertEqual(len({r["name"] for r in self.rows}), len(self.rows))

    def test_what_a_spot_can_draw(self):
        types = g.random_item_types()
        self.assertEqual(types[("eqip", r"objects\equipment\overshield\overshield")], SHIELD)
        self.assertEqual(types[("eqip", r"objects\equipment\active_camouflage\active_camouflage")], CAMO)
        self.assertEqual(types[("weap", r"objects\weapons\rifle\sniper_rifle\sniper_rifle")], 4)
        # The flags and the health pack are the scripts' own.
        self.assertFalse({18, 19, 20} & set(types.values()))
        # Every pickup the tag maps can resolve to is in the list.
        with open(g.PALETTE_MAP, encoding="utf-8") as f:
            palette = json.load(f)
        for kind, tag in palette["equipment"].items():
            self.assertIn(("eqip", tag.lower()), types, kind)

    def test_the_writers_pool_is_the_generators(self):
        with open(os.path.join(REPO, "crates", "blam-megalo", "src", "random_items.rs"), encoding="utf-8") as f:
            source = f.read()
        constant = lambda name: re.search(rf"pub const {name}: [^=]+= ([^;]+);", source).group(1)
        self.assertEqual(int(constant("SLOTS")), g.RANDOM_ITEM_SLOTS)
        self.assertEqual(int(constant("MAX_ORDER")), g.RANDOM_ITEM_MAX_ORDER)
        self.assertEqual(release_loss.RANDOM_ITEM_LABEL, g.RANDOM_ITEM_LABEL)
        self.assertEqual(release_loss.ORDER, g.RANDOM_ITEM_ORDER)
        self.assertEqual(int(constant("ITEMS")), g.RANDOM_ITEM_MAX)
        self.assertEqual(json.loads(constant("SPOT_LABEL")), g.RANDOM_ITEM_LABEL)
        self.assertEqual(add_netgame.RANDOM_ITEM_LABEL, g.RANDOM_ITEM_LABEL)


class Weights(unittest.TestCase):
    def test_whole_ratios_are_kept_exactly(self):
        self.assertEqual(g.whole_weights([50.0, 50.0]), [1, 1])
        self.assertEqual(g.whole_weights([90.0, 70.0]), [9, 7])
        self.assertEqual(g.whole_weights([0.5, 0.25]), [2, 1])
        self.assertEqual(g.whole_weights([1.0, 2.0, 3.0, 4.0]), [1, 2, 3, 4])
        self.assertEqual(g.whole_weights([0.1, 0.3]), [1, 3])

    def test_other_weights_are_rounded_to_ten_thousandths(self):
        # Whole to a millionth is whole: pi is 355 to 113.
        self.assertEqual(g.whole_weights([1.0, math.pi]), [113, 355])
        self.assertEqual(g.whole_weights([math.e, math.pi * 100]), [86, 9914])
        self.assertEqual(g.whole_weights([7919.0, 7907.0]), [5004, 4996])
        # A sliver of a share is still drawn.
        self.assertEqual(g.whole_weights([1e-9, math.e])[0], 1)
        self.assertTrue(all(sum(g.whole_weights(w)) <= 32767 for w in ([1e6 + 0.5, 3.3], [9999.0, 1.0], [7919.0, 7907.0])))


class Items(unittest.TestCase):
    def test_a_collection_of_several_items(self):
        items, why = g.random_items(entry(("powerups\\active camouflage", 50.0), ("powerups\\over shield", 50.0)), lookup)
        self.assertIsNone(why)
        self.assertEqual(items, [
            {"type": "active_camouflage", "section": "equipment", "object_type": CAMO, "tag_weight": 50.0, "weight": 1},
            {"type": "overshield", "section": "equipment", "object_type": SHIELD, "tag_weight": 50.0, "weight": 1}])
        items, _ = g.random_items(entry(("powerups/over shield", 90.0), ("powerups/active camouflage", 70.0)), lookup)
        self.assertEqual([(i["object_type"], i["weight"]) for i in items], [(SHIELD, 9), (CAMO, 7)])

    def test_stagings_from_before_the_key_was_renamed(self):
        old = entry(("powerups/over shield", 1.0), ("powerups/active camouflage", 3.0), key="permutations")
        items, _ = g.random_items(old, lookup)
        self.assertEqual([(i["object_type"], i["weight"]) for i in items], [(SHIELD, 1), (CAMO, 3)])

    def test_one_item_is_a_fixed_pickup(self):
        self.assertEqual(g.random_items(entry(("powerups/over shield", 100.0)), lookup), (None, None))
        self.assertEqual(g.random_items({"kind": "netgame_equipment"}, lookup), (None, None))
        # A weight of 0 is never drawn, and the same item twice is one item.
        self.assertEqual(g.random_items(entry(("powerups/over shield", 100.0), ("powerups/active camouflage", 0.0)),
                                        lookup), (None, None))
        self.assertEqual(g.random_items(entry(("powerups/over shield", 1.0), ("powerups/over shield", 2.0)), lookup),
                         (None, None))

    def test_the_same_item_twice_adds_its_weights(self):
        items, _ = g.random_items(entry(("powerups/over shield", 10.0), ("powerups/active camouflage", 30.0),
                                        ("powerups/over shield", 20.0)), lookup)
        self.assertEqual([(i["object_type"], i["weight"]) for i in items], [(SHIELD, 1), (CAMO, 1)])

    def test_an_item_that_cannot_be_drawn_keeps_the_fixed_pickup(self):
        items, why = g.random_items(entry(("powerups/over shield", 50.0), ("powerups/double speed", 50.0)), lookup)
        self.assertIsNone(items)
        self.assertEqual(why, "powerups/double speed: nothing in this game stands in for it")
        many = entry(*[(a, 1.0) for a in list(KNOWN)[:5]])
        items, why = g.random_items(many, lookup)
        self.assertIsNone(items)
        self.assertIn("at most 4", why)


class Slots(unittest.TestCase):
    def items(self, *pairs):
        return [{"type": str(t), "section": "equipment", "object_type": t, "weight": w, "tag_weight": float(w)}
                for t, w in pairs]

    def add(self, groups, items, seconds, families, collection=None, **more):
        group, why = g.random_item_group(groups, items, seconds, families, collection, **more)
        self.assertIsNone(why)
        return group["slot"], group["order"]

    def test_spots_of_a_group_share_its_number(self):
        groups = []
        both = {"ctf", "slayer"}
        self.assertEqual(self.add(groups, self.items((CAMO, 1), (SHIELD, 1)), 60, both, "a"), (0, 1))
        self.assertEqual(self.add(groups, self.items((CAMO, 1), (SHIELD, 1)), 60, both, "a"), (0, 1))
        # Another respawn time, other weights, another order of items: groups
        # of their own, each in a slot of its own, since they share a family.
        self.assertEqual(self.add(groups, self.items((CAMO, 1), (SHIELD, 1)), 180, both), (1, 2))
        self.assertEqual(self.add(groups, self.items((CAMO, 9), (SHIELD, 7)), 60, both), (2, 3))
        self.assertEqual(self.add(groups, self.items((SHIELD, 1), (CAMO, 1)), 60, both), (3, 4))
        self.assertEqual(self.add(groups, self.items((CAMO, 1), (SHIELD, 1)), 0, both), (4, 5))
        self.assertEqual(groups[0], {"slot": 0, "order": 1, "label": "random_item", "families": ["ctf", "slayer"],
                                     "respawn_seconds": 60, "collection": "a",
                                     "items": self.items((CAMO, 1), (SHIELD, 1))})
        self.assertNotIn("collection", groups[1])
        self.assertNotIn("limited", groups[1])

    def test_groups_no_family_shares_take_the_same_slot(self):
        groups = []
        items = self.items((CAMO, 1), (SHIELD, 1))
        self.assertEqual(self.add(groups, items, 60, {"ctf", "slayer"}), (0, 1))
        # Slayer's own and CTF's own: no game type plays with both.
        self.assertEqual(self.add(groups, items, 60, {"slayer"}, limited=True), (1, 2))
        self.assertEqual(self.add(groups, items, 60, {"ctf"}, limited=True), (1, 3))
        # King shares no family with any of them; King and Slayer's shares Slayer's.
        self.assertEqual(self.add(groups, items, 60, {"king"}, limited=True), (0, 4))
        self.assertEqual(self.add(groups, items, 60, {"king", "slayer"}, limited=True), (2, 5))
        self.assertTrue(groups[1]["limited"])
        # No two groups of one family in one slot, and a number each.
        for family in ("ctf", "slayer", "king"):
            slots = [grp["slot"] for grp in groups if family in grp["families"]]
            self.assertEqual(len(slots), len(set(slots)), family)
        self.assertEqual([grp["order"] for grp in groups], [1, 2, 3, 4, 5])

    def test_a_family_with_every_slot_taken_keeps_the_fixed_pickup(self):
        groups = []
        items = self.items((CAMO, 1), (SHIELD, 1))
        for k in range(g.RANDOM_ITEM_SLOTS):
            self.assertEqual(self.add(groups, items, 30 + k, {"slayer"}), (k, k + 1))
        group, why = g.random_item_group(groups, items, 999, {"ctf", "slayer"})
        self.assertIsNone(group)
        self.assertEqual(why, "slayer already plays with 8 random item groups, as many as the variants have slots")
        self.assertEqual(len(groups), g.RANDOM_ITEM_SLOTS)
        # A group Slayer is not in still fits, and one of the eight is found again.
        self.assertEqual(self.add(groups, items, 999, {"ctf"}), (0, 9))
        self.assertEqual(self.add(groups, items, 33, {"slayer"}), (3, 4))

    def test_families_whose_groups_take_every_slot_between_them(self):
        groups = []
        items = self.items((CAMO, 1), (SHIELD, 1))
        for k in range(4):
            self.assertEqual(self.add(groups, items, 30 + k, {"ctf", "king"}), (k, k + 1))
        for k in range(4):
            self.assertEqual(self.add(groups, items, 30 + k, {"king", "slayer"}), (4 + k, 5 + k))
        # CTF and Slayer each play with four, but no slot is free of both.
        group, why = g.random_item_group(groups, items, 30, {"ctf", "slayer"})
        self.assertIsNone(group)
        self.assertEqual(why, "the groups ctf, slayer already play with have every one of the variants' 8 slots "
                              "between them")
        # Either alone still has room.
        self.assertEqual(self.add(groups, items, 30, {"ctf"}), (4, 9))
        self.assertEqual(self.add(groups, items, 30, {"slayer"}), (0, 10))

    def test_a_map_has_as_many_groups_as_a_spawn_order_numbers(self):
        groups = [{"slot": 0, "order": k + 1, "families": [f"f{k}"], "respawn_seconds": 30, "items": []}
                  for k in range(g.RANDOM_ITEM_MAX_ORDER)]
        group, why = g.random_item_group(groups, self.items((CAMO, 1), (SHIELD, 1)), 30, {"slayer"})
        self.assertIsNone(group)
        self.assertIn("100 random item groups", why)


def spot(x, order):
    return {"tag": g.HEALTH_SPOT_SCENERY, "group": "scenery", "pos": [x, 0.0, 0.0],
            "set": {add_netgame.LABEL: g.RANDOM_ITEM_LABEL, g.RANDOM_ITEM_ORDER: str(order)}}


GROUPS = [{"slot": 0, "order": 1, "label": "random_item", "families": ["slayer"], "respawn_seconds": 60,
           "limited": True,
           "items": [{"type": "overshield", "section": "equipment", "object_type": SHIELD, "weight": 1},
                     {"type": "active_camouflage", "section": "equipment", "object_type": CAMO, "weight": 1}]}]


class Splice(unittest.TestCase):
    """add_netgame: a published pack takes the fresh level's spots with its
    pickups."""

    def level(self, objects=(), **blam):
        return {"name": "x", "blam": {"objects": [{"tag": "spawn"}, *objects], "weapons": [], "equipment": [],
                                      "vehicles": [], **blam}}

    def test_a_fixed_pickup_becomes_the_fresh_levels_spot(self):
        shipped = self.level(equipment=[{"type": "active_camouflage", "pos": [100.0, 0.0, 0.0]}])
        fresh = self.level(objects=[spot(100.0, 1)])
        fresh["random_items"] = GROUPS
        level, why = add_netgame.splice(shipped, fresh)
        self.assertIsNone(why)
        self.assertEqual(level["blam"]["equipment"], [])
        self.assertEqual(level["blam"]["objects"], [{"tag": "spawn"}, spot(100.0, 1)])
        self.assertEqual(level["random_items"], GROUPS)
        self.assertEqual(add_netgame.rest(level), add_netgame.rest(shipped))
        # Again: nothing more to do.
        again, _ = add_netgame.splice(level, fresh)
        self.assertEqual(again, level)

    def test_spots_the_fresh_level_no_longer_has_go(self):
        shipped = self.level(objects=[spot(100.0, 1), spot(200.0, 1)])
        shipped["random_items"] = GROUPS
        fresh = self.level(equipment=[{"type": "overshield", "pos": [100.0, 0.0, 0.0]},
                                      {"type": "overshield", "pos": [200.0, 0.0, 0.0]}])
        level, why = add_netgame.splice(shipped, fresh)
        self.assertIsNone(why)
        self.assertEqual(level["blam"]["objects"], [{"tag": "spawn"}])
        self.assertNotIn("random_items", level)

    def test_spawns_only_leaves_random_pickups_alone(self):
        shipped = self.level(objects=[spot(100.0, 1)])
        shipped["random_items"] = GROUPS
        fresh = self.level(equipment=[{"type": "overshield", "pos": [100.0, 0.0, 0.0]}])
        self.assertEqual(add_netgame.splice(shipped, fresh, spawns_only=True), (shipped, None))
        self.assertEqual(add_netgame.splice(fresh, shipped, spawns_only=True), (fresh, None))

    def test_moved_random_pickup_stops_the_update(self):
        shipped = self.level(objects=[spot(100.0, 1)])
        shipped["random_items"] = GROUPS
        fresh = self.level(objects=[spot(150.0, 1)])
        fresh["random_items"] = GROUPS
        level, reason = add_netgame.splice(shipped, fresh)
        self.assertIsNone(level)
        self.assertIn("not this pack's conversion", reason)


class Loss(unittest.TestCase):
    def test_a_pickup_now_drawn_at_random_is_not_lost(self):
        old = {"blam": {"equipment": [{"type": "active_camouflage"}], "objects": []}}
        new = {"blam": {"equipment": [], "objects": [spot(0.0, 1)]}, "random_items": GROUPS}
        self.assertEqual(release_loss.lost([], old, [], new), [])
        # Without the groups it is.
        del new["random_items"]
        self.assertEqual(release_loss.lost([], old, [], new), ["the pickup active_camouflage"])

    def test_a_group_no_spot_draws_from_places_nothing(self):
        old = {"blam": {"equipment": [{"type": "active_camouflage"}], "objects": []}}
        # The group is listed, but the level's only spot is another group's.
        new = {"blam": {"equipment": [], "objects": [spot(0.0, 2)]}, "random_items": GROUPS}
        self.assertEqual(release_loss.lost([], old, [], new), ["the pickup active_camouflage"])
        new["blam"]["objects"] = []
        self.assertEqual(release_loss.lost([], old, [], new), ["the pickup active_camouflage"])
        # A health pack spot with the same spawn order is not a random item spot.
        other = spot(0.0, 1)
        other["set"][add_netgame.LABEL] = g.HEALTH_SPOT_LABEL
        new["blam"]["objects"] = [other]
        self.assertEqual(release_loss.lost([], old, [], new), ["the pickup active_camouflage"])

    def test_a_limited_pickup_that_became_a_limited_group_keeps_its_limit(self):
        limited = {"type": "overshield", "set": {add_netgame.LABEL: "spawn_set_0"}}
        old = {"blam": {"equipment": [limited], "objects": []}, "random_items": []}
        new = {"blam": {"equipment": [], "objects": [spot(0.0, 1)]}, "random_items": GROUPS}
        self.assertEqual(release_loss.lost([], old, [], new), [])
        # A group every game type plays with has lost the limit.
        everywhere = [{k: v for k, v in GROUPS[0].items() if k != "limited"}]
        new["random_items"] = everywhere
        self.assertEqual(release_loss.lost([], old, [], new), ["equipment placed in some game types only"])
        # And a limited group of weapons says nothing for equipment.
        weapons = [dict(GROUPS[0], items=[dict(i, section="weapons") for i in GROUPS[0]["items"]])]
        new["random_items"] = weapons
        self.assertEqual(release_loss.lost([], old, [], new),
                         ["equipment placed in some game types only", "the pickup overshield"])

    def test_spots_and_groups_a_rebuild_drops_are_named(self):
        old = {"blam": {"equipment": [], "objects": [spot(0.0, 1)]}, "random_items": GROUPS}
        new = {"blam": {"equipment": [{"type": "overshield"}], "objects": []}}
        with contextlib.redirect_stdout(io.StringIO()):
            lost = release_loss.lost([], old, [], new)
        self.assertEqual(lost, ["`random_items` in the level file", "equipment placed in some game types only",
                                "objects labelled random_item", "scenery in `blam.objects`",
                                "the pickup active_camouflage"])


class Runtime(unittest.TestCase):
    """A level whose groups name object types a runtime release added is not
    packed for a range that admits an older runtime."""

    def setUp(self):
        self.rows = runtime_needs.table()
        # The boundary is the table's: the first entry that names a runtime.
        self.new = min(i for i, row in self.rows.items() if row.get("runtime"))
        self.needs = self.rows[self.new]["runtime"]
        major, minor, _ = runtime_needs.version(self.needs)
        self.older = f"^{major}.{minor - 1}.0"

    def level(self, *types):
        return {"random_items": [
            {"slot": 0, "order": 1, "collection": "item collections/old",
             "items": [{"object_type": 4, "weight": 1}, {"object_type": 6, "weight": 1}]},
            {"slot": 1, "order": 2, "collection": "item collections/new",
             "items": [{"object_type": t, "weight": 1} for t in types]}]}

    def test_the_entries_every_runtime_has_name_none(self):
        self.assertTrue(all("runtime" not in self.rows[i] for i in range(self.new)))
        self.assertTrue(all(self.rows[i].get("runtime") for i in range(self.new, len(self.rows))))
        self.assertEqual(self.rows[self.new - 1]["name"], "flag_blue")

    def test_the_lowest_version_a_range_admits(self):
        floor = runtime_needs.floor
        self.assertEqual(floor("^1.8.0"), (1, 8, 0))
        self.assertEqual(floor("1.33.0"), (1, 33, 0))
        self.assertEqual(floor(">=1.33.0, <2.0.0"), (1, 33, 0))
        self.assertEqual(floor("~1.32"), (1, 32, 0))
        self.assertEqual(floor(">1.32.4"), (1, 32, 4))
        self.assertEqual(floor("1.*"), (1, 0, 0))
        # No lower bound, or nothing this reads: any runtime.
        for loose in ("<2.0.0", "*", "the latest", ""):
            self.assertEqual(floor(loose), (0, 0, 0), loose)

    def test_weapons_of_the_games_own_list_need_no_runtime(self):
        self.assertEqual(runtime_needs.problems(self.level(3, 5), "^1.0.0"), [])

    def test_coagulation_needs_a_list_with_both_powerups(self):
        level = self.level(21, 22)
        self.assertEqual(len(runtime_needs.problems(level, "^1.36.1")), 2)
        self.assertEqual(runtime_needs.problems(level, "^1.37.0"), [])
        self.assertEqual(runtime_needs.problems({}, "^1.0.0"), [])

    def test_an_added_type_is_refused_for_an_older_runtime(self):
        row = self.rows[self.new]
        problems = runtime_needs.problems(self.level(self.new, 4), self.older)
        self.assertEqual(problems, [
            f"random_items group 2 (item collections/new): {row['name']} (object type {self.new}) needs CE runtime "
            f"{self.needs} or later; the pack's runtime range {self.older} admits {self.older[1:]}"])
        self.assertEqual(len(runtime_needs.problems(self.level(self.new, len(self.rows) - 1), "*")), 2)
        with self.assertRaises(SystemExit) as stop:
            runtime_needs.check(self.level(self.new, 4), self.older, "XYZ")
        self.assertIn("XYZ", str(stop.exception))
        self.assertIn(problems[0], str(stop.exception))

    def test_and_packed_for_a_range_that_starts_at_it(self):
        for runtime in (f"^{self.needs}", f">={self.needs}", self.needs):
            self.assertEqual(runtime_needs.problems(self.level(self.new, len(self.rows) - 1), runtime), [])
            runtime_needs.check(self.level(self.new), runtime)

    def test_a_type_the_list_lacks(self):
        problems = runtime_needs.problems(self.level(len(self.rows)), f"^{self.needs}")
        self.assertIn("is not in the multiplayer object type list", problems[0])

    def test_the_pack_tools_ask_before_they_bake(self):
        import add_objectives

        class Stop(Exception):
            pass

        class P:
            code, slug, version, w, unpacked, names = "XYZ", "ce-xyz", "1.0.0", "", "", []
            z = manifest = water = foliage = None

            def __init__(self, runtime):
                self.runtime = runtime
                self.manifest = {"map": {}}

        level = self.level(self.new)
        for tool in (add_objectives.repack, add_objectives.release):
            with self.assertRaises(SystemExit) as stop:
                tool(P(self.older), level, None, None) if tool is add_objectives.repack else \
                    tool(P(self.older), level, None, None, None)
            self.assertIn(f"needs CE runtime {self.needs}", str(stop.exception))
        with open(os.path.join(HERE, "pack_remastered.py"), encoding="utf-8") as f:
            source = f.read()
        self.assertLess(source.index("runtime_needs.check("), source.index('"map", "pack"'))
        with open(os.path.join(HERE, "add_netgame.py"), encoding="utf-8") as f:
            source = f.read()
        self.assertLess(source.index("runtime_needs.check("), source.index("add_objectives.repack(p"))


class EndToEnd(unittest.TestCase):
    """gen_ce_level.py on a staging: family-limited spots, groups sharing a
    slot, the fixed pickup kept where a family's slots are taken, and a
    collection whose own item does not resolve."""

    CAMO_SHIELD = [{"asset": "powerups\\active camouflage", "tag_class": "eqip", "weight": 50.0},
                   {"asset": "powerups\\over shield", "tag_class": "eqip", "weight": 50.0}]
    GUNS = [{"asset": "weapons\\sniper rifle\\sniper rifle", "tag_class": "weap", "weight": 3.0},
            {"asset": "weapons\\rocket launcher\\rocket launcher", "tag_class": "weap", "weight": 1.0}]

    def entry(self, x, game_types, perms, asset="powerups\\over shield", collection="item collections\\mixed",
              spawn_time=60):
        return {"kind": "netgame_equipment", "asset": asset, "tag_class": "eqip", "pos": [x, 0.0, 1.0],
                "rot": [0.0, 0.0, 0.0], "game_types": game_types, "spawn_time": spawn_time, "levitate": True,
                "item_collection": collection, "collection_permutations": perms}

    def generate(self, entries):
        with tempfile.TemporaryDirectory() as d:
            staging = os.path.join(d, "staging")
            os.makedirs(staging)
            placement = {"world_unit_meters": 3.048, "netgame_flags": [], "entries": entries,
                         "player_starts": [{"pos": [0.0, 0.0, 1.0], "facing": 0.0, "team": 0,
                                            "game_types": ["AllGames"]}]}
            with open(os.path.join(staging, "manifest.json"), "w", encoding="utf-8") as f:
                json.dump({}, f)
            with open(os.path.join(staging, "placement.json"), "w", encoding="utf-8") as f:
                json.dump(placement, f)
            transform = {"canvas": "B40", "delta": [0.0, 0.0, 0.0], "bsp_index": 8, "scenario_bsp_index": 0,
                         "own_bsp": True, "world_bounds": {"min": [-10.0, -10.0, -10.0], "max": [10.0, 10.0, 10.0]}}
            tpath, out = os.path.join(d, "test.sbsp.transform.json"), os.path.join(d, "test.level.json")
            with open(tpath, "w", encoding="utf-8") as f:
                json.dump(transform, f)
            old_argv, errors = sys.argv, io.StringIO()
            try:
                sys.argv = ["gen_ce_level.py", staging, tpath, out]
                with contextlib.redirect_stdout(io.StringIO()), contextlib.redirect_stderr(errors):
                    g.main()
            finally:
                sys.argv = old_argv
            with open(out, encoding="utf-8") as f:
                return json.load(f), errors.getvalue()

    def spots(self, level):
        return [(round(o["pos"][0] / 304.8), int(o["set"][g.RANDOM_ITEM_ORDER]))
                for o in level["blam"]["objects"] if o.get("set", {}).get(add_netgame.LABEL) == g.RANDOM_ITEM_LABEL]

    def test_limited_spots_shared_slots_and_the_fallback(self):
        entries = [
            self.entry(1, ["AllGames"], self.CAMO_SHIELD),
            self.entry(2, ["AllGames"], self.CAMO_SHIELD),
            self.entry(3, ["Ctf"], self.GUNS, asset="weapons\\sniper rifle\\sniper rifle"),
            self.entry(4, ["Slayer"], self.CAMO_SHIELD),
            # One item: a fixed pickup as ever.
            self.entry(5, ["AllGames"], self.CAMO_SHIELD[:1]),
        ]
        # Slayer's slots fill up: with the two above, six more make eight.
        entries += [self.entry(10 + k, ["Slayer"], self.CAMO_SHIELD, spawn_time=100 + k) for k in range(6)]
        # A ninth group for Slayer keeps its fixed pickup; CTF's own still fits.
        entries += [self.entry(20, ["Slayer", "King"], self.CAMO_SHIELD, spawn_time=200),
                    self.entry(21, ["Slayer", "King"], self.CAMO_SHIELD, spawn_time=200),
                    self.entry(22, ["Ctf"], self.CAMO_SHIELD, spawn_time=300)]
        level, errors = self.generate(entries)
        groups = level["random_items"]
        self.assertEqual([(grp["order"], grp["slot"], grp["families"], grp["respawn_seconds"]) for grp in groups], [
            (1, 0, ["ctf", "king", "oddball", "race", "slayer"], 60),
            (2, 1, ["ctf"], 60),
            (3, 1, ["slayer"], 60),      # shares CTF's slot: no game type plays with both
            *[(4 + k, 2 + k, ["slayer"], 100 + k) for k in range(6)],
            (10, 2, ["ctf"], 300),
        ])
        self.assertEqual([grp.get("limited", False) for grp in groups], [False] + [True] * 9)
        self.assertEqual([(i["type"], i["section"], i["weight"]) for i in groups[1]["items"]],
                         [("sniper_rifle", "weapons", 3), ("rocket_launcher", "weapons", 1)])
        # Each spot carries its group's number.
        self.assertEqual(self.spots(level), [(1, 1), (2, 1), (3, 2), (4, 3), *[(10 + k, 4 + k) for k in range(6)],
                                             (22, 10)])
        # No family plays with two groups in one slot, or with more than the pool holds.
        for family in ("ctf", "king", "oddball", "race", "slayer"):
            slots = [grp["slot"] for grp in groups if family in grp["families"]]
            self.assertEqual(len(slots), len(set(slots)), family)
            self.assertLessEqual(len(slots), g.RANDOM_ITEM_SLOTS)
        # The group that did not fit is two fixed pickups of the likeliest
        # item, hidden outside Slayer and King as any limited pickup is; no
        # spot stands where they do.
        kept = [e for e in level["blam"]["equipment"] if round(e["pos"][0] / 304.8) in (20, 21)]
        self.assertEqual([e["type"] for e in kept], ["overshield", "overshield"])
        label = kept[0]["set"][add_netgame.LABEL]
        self.assertIn({"label": label, "families": ["king", "slayer"]}, level["spawn_sets"])
        self.assertIn("random pickup item collections\\mixed: slayer already plays with 8 random item groups, as many "
                      "as the variants have slots; 2 spot(s) place the collection's likeliest item only", errors)
        # The one-item collection is the only other fixed pickup.
        self.assertEqual(sorted(round(e["pos"][0] / 304.8) for e in level["blam"]["equipment"]), [5, 20, 21])
        self.assertEqual(level["blam"]["weapons"], [])
        # The level asks for the runtime whose list has the powerups.
        self.assertEqual(runtime_needs.problems(level, "^" + runtime_needs.table()[SHIELD]["runtime"]), [])
        self.assertTrue(runtime_needs.problems(level, "^1.0.0"))

    def test_a_collection_whose_own_item_does_not_resolve_still_draws(self):
        # The placement's own item stands for nothing in this game (the tag
        # map gives the flamethrower's ammunition no type); its collection's
        # items do.
        nothing = "powerups\\flamethrower ammo\\flamethrower ammo"
        level, errors = self.generate([self.entry(1, ["AllGames"], self.CAMO_SHIELD, asset=nothing)])
        self.assertEqual(self.spots(level), [(1, 1)])
        self.assertEqual([i["type"] for i in level["random_items"][0]["items"]], ["active_camouflage", "overshield"])
        self.assertEqual(level["blam"]["equipment"], [])
        self.assertNotIn("random pickup", errors)
        # With an item that cannot be drawn either, nothing is placed, and it says so.
        perms = self.CAMO_SHIELD[:1] + [{"asset": nothing, "tag_class": "eqip", "weight": 50.0}]
        level, errors = self.generate([self.entry(1, ["AllGames"], perms, asset=nothing)])
        self.assertNotIn("random_items", level)
        self.assertEqual(level["blam"]["equipment"], [])
        self.assertIn("1 spot(s) place nothing", errors)


if __name__ == "__main__":
    unittest.main()
