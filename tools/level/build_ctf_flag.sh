#!/usr/bin/env bash
# Build what Capture the Flag needs that the game does not ship
# (docs/ce_map_conversion.md, "Capture the Flag"):
#
# - the flags, objects\weapons\multiplayer\flag\flag (red) and flag_blue:
#   weapons cloned from the assault bomb, which ships whole (model, physics,
#   carry animations) and is carried the same way, but drawn by the
#   oddball's actor with CE's flag mesh put on it at runtime. The two differ
#   only in their default model variant, `default` and `blue` (the bomb's
#   model has both): the simulation hands Unreal an object's model variant
#   and not its team, so MJOLNIRLevelLoader colours each flag by the variant
#   name its actor reads (docs/game_modes.md, 2.2);
# - entries for them in the multiplayer object type list
#   (multiplayer\globals): a Megalo script can only create an object of a
#   listed type, and the list ships with 18 weapons and no flag. The red
#   flag is entry 18 and the blue one entry 20, the `--flag-type` and
#   `--blue-flag-type` `mjolnir megalo write --mode ctf` defaults to;
# - the flag stand, objects\multi\ctf\flag_stand: invisible scenery with
#   multiplayer properties, as the spawn point is built
#   (build_spawn_point.sh). A level places one per team, labelled
#   `ctf_flag_return`, and its boundary is the capture zone.
#
# - Halo CE's health pack, objects\multi\powerups\health_pack: equipment
#   cloned from the battle rifle ammo pickup (no CE map places one, so its
#   actor is the pack's alone; MJOLNIRLevelLoader puts CE's health pack mesh
#   on it), object type list entry 19, which the Megalo variants create
#   (blam_megalo::powerups) on
# - the health pack spot, objects\multi\powerups\health_pack_spot: invisible
#   scenery as the flag stand is, placed where CE put a health pack and
#   labelled `ce_health_pack`.
#
# - object type list entries 21 on: the game's own powerups, grenades and
#   ammunition (the list ships with weapons only), which a random item spot
#   draws from (blam_megalo::random_items). defs/level/object-types.json is
#   the list by index, which `mjolnir megalo write` and gen_ce_level.py read;
#   tools/level/test_random_items.py holds this script to it. Append only.
#
# No variant declares these entries as `megalo write` makes it: the loader
# declares the ones a map's random item groups name when a match starts, so
# the list ships before, or with, the maps that have such groups (their
# packs' runtime range starts at this list's pack: the pack tools check it
# against each entry's `runtime` in object-types.json, which is set to the
# runtime release that first ships the entry when that release is tagged).
#
# Ship the list and the blue flag before, or with, a CTF variant that names
# entry 20: a variant naming an object type the installed list lacks is
# wiped by the simulation, and CTF then has no rules at all. `megalo write
# --single-flag` writes the old one-type script for a list without it.
#
#   HCE_PAKS=".../Meteorite/Content/Paks" tools/level/build_ctf_flag.sh [out dir]
#
# Writes pakchunk990-MJOLNIRFLAG_P, -FLAGB_P, -STAND_P, -HPACK_P, -HPSPOT_P
# and pakchunk990-MJOLNIRMOTL_P. The object type list names the flags and the
# pack by path, so their containers are installed (a stub .pak beside each)
# before the list is packed; with no out dir, everything goes straight into
# the Paks folder.
set -euo pipefail
out="${1:-$HCE_PAKS}"
mjolnir="${MJOLNIR:-target/release/mjolnir}"
# The anchor's 30 wu bounding sphere put every marker in every nearby
# explosion's 64-object damage search; see build_spawn_point.sh (#526).
MARKER_RADIUS=0.25
stub_for() {
  local stub
  # None installed is fine (the stub only matters when $out is Paks); under
  # pipefail a bare failing ls here ended the whole build.
  stub=$(ls "$HCE_PAKS"/pakchunk997-MJOLNIRMAP-*_P.pak 2>/dev/null | head -1 || true)
  [ -n "$stub" ] && [ "$out" = "$HCE_PAKS" ] && cp -f "$stub" "$HCE_PAKS/$1_P.pak"
  return 0
}

# The bomb binds no Unreal asset (nothing ships for it), so the flag borrows
# the oddball's actor: that gives every flag an actor which follows it, and
# MJOLNIRLevelLoader puts CE's flag mesh on it (build_ce_flag_mesh.sh).
# The red flag's variant is set although an empty one also resolves to
# `default`, so its actor reads a name whichever of the two it is given.
# (Git Bash would rewrite the /Game path into a Windows one.)
MSYS2_ARG_CONV_EXCL="/Game" "$mjolnir" new-tag --group weapon --from 'multiplayer/assault_bomb/assault_bomb-weapon' \
  --to 'objects\weapons\multiplayer\flag\flag' \
  --asset-reference /Game/Weapons/Melee/Skull/Blueprints/BP_SkullActor \
  --set 'item.pickup message=' \
  --set 'item.object.default model variant=default' \
  --out-dir "$out" --name pakchunk990-MJOLNIRFLAG
stub_for pakchunk990-MJOLNIRFLAG

MSYS2_ARG_CONV_EXCL="/Game" "$mjolnir" new-tag --group weapon --from 'multiplayer/assault_bomb/assault_bomb-weapon' \
  --to 'objects\weapons\multiplayer\flag\flag_blue' \
  --asset-reference /Game/Weapons/Melee/Skull/Blueprints/BP_SkullActor \
  --set 'item.pickup message=' \
  --set 'item.object.default model variant=blue' \
  --out-dir "$out" --name pakchunk990-MJOLNIRFLAGB
stub_for pakchunk990-MJOLNIRFLAGB

"$mjolnir" new-tag --group scenery --from cinematic_anchor \
  --to 'objects\multi\ctf\flag_stand' \
  --graft "object.multiplayer object=weapon:assault_rifle-weapon:item.object.multiplayer object" \
  --set 'object.model=hlmt:objects\props\unsc\unsc_data_pad\unsc_data_pad' \
  --set "object.bounding radius=$MARKER_RADIUS" \
  --set "object.multiplayer object[0].type=ordinary" \
  --set "object.multiplayer object[0].flags=none" \
  --out-dir "$out" --name pakchunk990-MJOLNIRSTAND
stub_for pakchunk990-MJOLNIRSTAND

"$mjolnir" new-tag --group equipment --from 'battle_rifle_ammo/battle_rifle_ammo-equipment' \
  --to 'objects\multi\powerups\health_pack' \
  --out-dir "$out" --name pakchunk990-MJOLNIRHPACK
stub_for pakchunk990-MJOLNIRHPACK

"$mjolnir" new-tag --group scenery --from cinematic_anchor \
  --to 'objects\multi\powerups\health_pack_spot' \
  --graft "object.multiplayer object=weapon:assault_rifle-weapon:item.object.multiplayer object" \
  --set 'object.model=hlmt:objects\props\unsc\unsc_data_pad\unsc_data_pad' \
  --set "object.bounding radius=$MARKER_RADIUS" \
  --set "object.multiplayer object[0].type=ordinary" \
  --set "object.multiplayer object[0].flags=none" \
  --out-dir "$out" --name pakchunk990-MJOLNIRHPSPOT
stub_for pakchunk990-MJOLNIRHPSPOT

"$mjolnir" pack --group multiplayer_object_type_list \
  --duplicate 'object types[17]' \
  --duplicate 'object types[18]' \
  --set 'object types[18].name=flag' \
  --set 'object types[18].object=weap:objects\weapons\multiplayer\flag\flag' \
  --set 'object types[19].name=health_pack' \
  --set 'object types[19].object=eqip:objects\multi\powerups\health_pack' \
  --duplicate 'object types[19]' \
  --set 'object types[20].name=flag_blue' \
  --set 'object types[20].object=weap:objects\weapons\multiplayer\flag\flag_blue' \
  --duplicate 'object types[20]' \
  --set 'object types[21].name=overshield' \
  --set 'object types[21].object=eqip:objects\equipment\overshield\overshield' \
  --duplicate 'object types[21]' \
  --set 'object types[22].name=active_camouflage' \
  --set 'object types[22].object=eqip:objects\equipment\active_camouflage\active_camouflage' \
  --duplicate 'object types[22]' \
  --set 'object types[23].name=frag_grenade' \
  --set 'object types[23].object=eqip:objects\weapons\grenade\frag_grenade\frag_grenade' \
  --duplicate 'object types[23]' \
  --set 'object types[24].name=plasma_grenade' \
  --set 'object types[24].object=eqip:objects\weapons\grenade\plasma_grenade\plasma_grenade' \
  --duplicate 'object types[24]' \
  --set 'object types[25].name=assault_rifle_ammo' \
  --set 'object types[25].object=eqip:objects\gear\human\military\assault_rifle_ammo\assault_rifle_ammo' \
  --duplicate 'object types[25]' \
  --set 'object types[26].name=pistol_ammo' \
  --set 'object types[26].object=eqip:objects\gear\human\military\pistol_ammo\pistol_ammo' \
  --duplicate 'object types[26]' \
  --set 'object types[27].name=sniper_rifle_ammo' \
  --set 'object types[27].object=eqip:objects\gear\human\military\sniper_rifle_ammo\sniper_rifle_ammo' \
  --duplicate 'object types[27]' \
  --set 'object types[28].name=rocket_launcher_ammo' \
  --set 'object types[28].object=eqip:objects\gear\human\military\rocket_launcher_ammo\rocket_launcher_ammo' \
  --duplicate 'object types[28]' \
  --set 'object types[29].name=battle_rifle_ammo' \
  --set 'object types[29].object=eqip:objects\gear\human\military\battle_rifle_ammo\battle_rifle_ammo' \
  --duplicate 'object types[29]' \
  --set 'object types[30].name=shotgun_ammo' \
  --set 'object types[30].object=eqip:objects\gear\human\military\shotgun_ammo\shotgun_ammo' \
  --duplicate 'object types[30]' \
  --set 'object types[31].name=needler_ammo' \
  --set 'object types[31].object=eqip:objects\gear\human\military\needler_ammo\needler_ammo' \
  --duplicate 'object types[31]' \
  --set 'object types[32].name=ammo_box' \
  --set 'object types[32].object=eqip:objects\gear\human\military\ammo_box\ammo_box' \
  --out-dir "$out" --name pakchunk990-MJOLNIRMOTL_P
stub_for pakchunk990-MJOLNIRMOTL
