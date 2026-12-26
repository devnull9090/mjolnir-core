#!/usr/bin/env bash
# Build the multiplayer scenery a converted map places: the spawn point at its
# player starts (objects\multi\spawning\player_spawn) and the teleporters at
# its teleporter flags (objects\multi\teleporters\teleporter_sender,
# teleporter_receiver and teleporter_2way).
#
#   HCE_PAKS=".../Meteorite/Content/Paks" tools/level/build_spawn_point.sh [out dir]
#   tools/level/build_spawn_point.sh <machines dir> --respawn <CODE>
#
# Under the multiplayer (Megalo) engine players spawn only at scenery whose
# multiplayer object type is "player spawn location" (15), and a first spawn
# prefers the "valid initial player spawn" flag. A respawn looks for a point
# without it. Both kinds use the same invisible model:
#
# - from objects\cinematics\cinematic_anchor, which binds no Unreal asset
#   (no AssetReference) and so draws nothing;
# - with the assault rifle's multiplayer object block grafted in and retyped;
# - with its Blam model pointed at the data pad's, because the map variant
#   skips an object whose model does not resolve, and that model has no
#   collision;
# - with a bounding radius of 0.25 wu in place of the anchor's 30
#   (MARKER_RADIUS). An explosion's damage search (HaloSimulation 0x679560)
#   keeps 64 objects whose bounding spheres reach the blast, and each
#   marker reached 30 wu: where 64 or more of them stood around a blast
#   they could fill the list, none of them can be damaged, and the players
#   and props beside it were left out (#526). The markers draw nothing and
#   collide with nothing, so the sphere only put them in such searches;
#   teleporters and capture zones test a placement's boundary shape, not
#   this sphere.
#
# The teleporters are built the same way, typed "teleporter sender" (13),
# "teleporter receiver" (14) and "teleporter 2way" (12): the simulation keeps
# Reach's multiplayer teleporters, which move what enters a sender's (or a
# 2-way's) boundary to a receiver (or another 2-way) on the same teleporter
# channel. A 2-way stands at a CE pad that both sends and receives, and keeps
# a map under the simulation's 32 teleporters. The channel and boundary are
# set per placement (tools/level/gen_ce_level.py, from the CE teleporter
# flags).
#
# The results are mod containers to install beside the map's:
# pakchunk994-MJOLNIRSPAWN_P, pakchunk993-MJOLNIRTELES_P (sender),
# pakchunk992-MJOLNIRTELER_P (receiver) and pakchunk991-MJOLNIRTELE2_P (2-way).
set -euo pipefail
out="${1:-.}"
mjolnir="${MJOLNIR:-target/release/mjolnir}"
# build_ctf_flag.sh gives its flag stand and health pack spot the same radius.
MARKER_RADIUS=0.25
build_player_point() {
  "$mjolnir" new-tag --spec-json "$(dirname "$0")/data/player_spawn.json" \
    --to "$1" \
    --set "object.multiplayer object[0].flags=$2" \
    --out-dir "$out" --name "$3"
}

# A Halo 2 map carries this one in its own tag folder. Older runtime packs
# have just the shared initial point. Do not replace it for other maps.
if [[ "${2:-}" == --respawn ]]; then
  code="${3^^}"
  [[ "$code" =~ ^[A-Z0-9]{3}$ ]] || { echo "expected a three-character map code" >&2; exit 2; }
  build_player_point "objects\\mjolnir\\${code,,}\\player_respawn" none "pakchunk986-MJOLNIRMACH-$code-RESPAWN"
  exit 0
fi

build_player_point 'objects\multi\spawning\player_spawn' 'valid initial player spawn' pakchunk994-MJOLNIRSPAWN

for end in sender:TELES:993 receiver:TELER:992 2way:TELE2:991; do
  IFS=: read -r kind tag chunk <<<"$end"
  "$mjolnir" new-tag --group scenery --from cinematic_anchor \
    --to "objects\\multi\\teleporters\\teleporter_$kind" \
    --graft "object.multiplayer object=weapon:assault_rifle-weapon:item.object.multiplayer object" \
    --set 'object.model=hlmt:objects\props\unsc\unsc_data_pad\unsc_data_pad' \
    --set "object.bounding radius=$MARKER_RADIUS" \
    --set "object.multiplayer object[0].type=teleporter $kind" \
    --set "object.multiplayer object[0].flags=none" \
    --out-dir "$out" --name "pakchunk$chunk-MJOLNIR$tag"
done
