#!/usr/bin/env bash
# Convert a classic Halo CE map (or an MCC Halo 2 one) into a standalone map for Halo:
# Campaign Evolved, in one command.
#
#   HCE_PAKS=".../Meteorite/Content/Paks" \
#     tools/level/convert_ce_map.sh <map.map | halo2ue staging dir> <CODE> <out dir> [--install]
#
#   CODE   three characters, the new scenario's codename (e.g. BGL)
#   CE_NATIVE_DETAIL=<facility-detail.gltf> opts TST into a complementary
#   authored render-only mesh; CE_SURFACE_LIBRARY must name its palette.
#   FROZEN_HEIGHTFIELD=<runtime-master.json> opts water shore/depth UVs into
#   verified runtime terrain and local river elevations (pre-offset metres).
#
# Steps, each a tool of its own:
#
#   1. halo2ue-export (HalcyonRing/tools/halo2ue) stages a Halo 1 .map, `mjolnir cache stage` a Halo 2 one: collision,
#      placements, netgame flags. Skipped when given a staging directory.
#   2. mjolnir level collision --own-bsp builds the structure BSP from the CE
#      collision alone (docs/ce_terrain_collision.md): the tree in the world
#      shell and in one instance, and the static Havok body over its surfaces.
#   3. The terrain mesh (docs/ue_mesh_write.md): the staged render geometry
#      written into /Engine/BasicShapes/Cylinder in the game's own
#      serialisation, as an override container (pakchunk989-MJOLNIRMESH),
#      with its lightmap UVs, bump tangents and incident radiosity directions.
#      Its materials are real ones (docs/ce_map_conversion.md, "Materials"):
#      tools/level/ce_material_spec.py lists every (shader, lightmap page),
#      the Unreal project unreal/MJOLNIRMaterials imports the CE bitmaps and lightmaps,
#      the cook ships them with its CE shader_environment masters as
#      pakchunk988-MJOLNIRMAT, and the level loader makes a dynamic instance
#      of a master per mesh slot with that entry's textures and parameters. Without the Unreal editor (CE_COOK=0) it falls
#      back to tools/level/ce_textures.py, one composited texture per shader
#      on a runtime material, overriding the shipped cylinder (one such map
#      at a time).
#   4. tools/level/gen_ce_level.py writes the level file: player spawn points,
#      vehicles, weapons and pickups through defs/level/ce-tag-map.json, the
#      map variant palette, the zone set trimmed to the map's own BSP, the
#      terrain decor, and "multiplayer": true.
#   5. mjolnir level bake --standalone CODE --bsp 8=... bakes the scenario and
#      its registration record (with --install, the registration container too).
#   6. tools/level/build_spawn_point.sh builds the spawn-point and
#      teleporter scenery the level places (shared by every converted map).
#
# Maps install side by side: each has its own scenario, world and mesh
# containers, and the registration container (pakchunk996-MJOLNIRREG_P) is
# rebuilt from every installed map's record (MJOLNIRLevelLoader/registry).
#
# The map gets an empty Unreal world of its own (level bake --world), renamed
# to its codename: defs/level/empty_world.umap, the MapKit's bare world
# (unreal/MJOLNIRMapKit; any /X/X world package renames). WORLD=<.umap> picks
# another; WORLD=none keeps the canvas mission's world. It needs
# MJOLNIRLevelLoader's native half to resolve the world by name.
#
# With --install the containers go straight into the game's Paks folder and
# the level file into MJOLNIRLevelLoader's levels folder; the loader's native
# half then starts the map under the Megalo engine
# (docs/re/megalo_engine.md).
set -euo pipefail

if [ $# -lt 3 ]; then
  sed -n '2,43p' "$0"
  exit 2
fi
src="$1"
code="$2"
out="$3"
shift 3
install=""
remaster="${REMASTER:-0}"
for arg in "$@"; do
  case "$arg" in
    --install) install="--install" ;;
    --remaster) remaster="1" ;;
    *) echo "unknown option: $arg" >&2; exit 2 ;;
  esac
done
raw_render_mode="${RENDER_MODE:-classic}"
if [ "$raw_render_mode" = "remaster" ]; then
  remaster="1"
  render_mode="classic"
else
  render_mode="$raw_render_mode"
fi
stage1_install="$install"
[ "$remaster" = "1" ] && stage1_install=""
here="$(cd "$(dirname "$0")" && pwd)"
repo="$(cd "$here/../.." && pwd)"
mjolnir="${MJOLNIR:-$repo/target/release/mjolnir}"

# Every game type a level can offer, with the release's defaults; SCORE is
# Slayer's. --vehicle-label-pool also writes each variant's layout.json, the
# one MJOLNIRLevelLoader needs to add the map's vehicle filters.
# Every variant also carries the random item pool, its slots idle: the
# variants are every map's, so a map's own item collections stay in its level
# file (`random_items`) and the loader writes them in when a match starts.
write_variants() {
  "$mjolnir" megalo write --mode slayer --score "${SCORE:-25}" --vehicle-label-pool --out "$1/slayer.mglo"
  local mode
  for mode in team-slayer ctf koth crazy-king team-koth oddball team-oddball juggernaut \
              stalker reverse-tag race team-race rally team-rally; do
    "$mjolnir" megalo write --mode "$mode" --vehicle-label-pool --out "$1/${mode//-/_}.mglo"
  done
}
examples="${MJOLNIR_EXAMPLES:-$repo/target/release/examples}"
# For sections no CE shader texture covers: shipped, world-projected (the
# terrain is normalised into the donor and scaled back up ~440x at spawn, so a
# UV-mapped material with its own textures stretches into a mirror sheet).
terrain_material="${TERRAIN_MATERIAL:-/Game/Env/Bio/Rock/Canyon/Materials/MI_Rock_Canyon_Generic}"
# The parent of every runtime material: a shipped instance that samples one
# colour texture ("Diffuse") and one normal map ("Normal") on UV0 and nothing
# else, from the synchronisation-test prototypes nothing in the game places.
texture_parent="${TEXTURE_PARENT:-/Game/_Prototypes/SynchronizationTestContent/Assets/weapons/dmr/M_dmr_Inst.M_dmr_Inst}"
exporter="${HALO2UE_EXPORT:-$HOME/prj/HalcyonRing-devnull9090/tools/halo2ue/exporter/target/release/halo2ue-export}"
: "${HCE_PAKS:?set HCE_PAKS to Meteorite/Content/Paks in the game install}"

if [ "${#code}" -ne 3 ]; then
  echo "CODE must be exactly three characters (the scenario rename is same-length surgery)" >&2
  exit 2
fi
native_verify=()
if [ -n "${CE_NATIVE_DETAIL:-}" ]; then
  [ "$code" = "TST" ] || { echo "CE_NATIVE_DETAIL is currently supported for TST only" >&2; exit 2; }
  [ -z "$install" ] || { echo "CE_NATIVE_DETAIL does not support direct --install; use a separately verified local test install" >&2; exit 2; }
  [ -f "$src" ] || { echo "CE_NATIVE_DETAIL requires the matching built CE .map, not a staging directory" >&2; exit 2; }
  [ -n "${CE_SURFACE_LIBRARY:-}" ] && [ -n "${CE_NATIVE_SOURCE_JMS:-}" ] && [ -n "${CE_NATIVE_BUILD_RECEIPT:-}" ] || {
    echo "CE_NATIVE_DETAIL requires CE_SURFACE_LIBRARY, CE_NATIVE_SOURCE_JMS and CE_NATIVE_BUILD_RECEIPT" >&2; exit 2;
  }
  native_verify=(python "$here/verify_tst_facility_receipt.py" --partition-dir "$(dirname "$CE_NATIVE_DETAIL")"
    --detail "$CE_NATIVE_DETAIL" --receipt "$CE_NATIVE_BUILD_RECEIPT" --source-jms "$CE_NATIVE_SOURCE_JMS"
    --surfaces "$CE_SURFACE_LIBRARY" --map "$src")
  "${native_verify[@]}" > /dev/null
fi
mkdir -p "$out"

if [ -d "$src" ]; then
  staging="$src"
else
  staging="$out/staging"
  # The game the map is from decides what stages it (mjolnir cache info,
  # docs/h2_map_conversion.md): halo2ue for Halo 1's PC and Custom Edition
  # builds, mjolnir cache stage for MCC's Halo 2. Other games are named and
  # refused. A mjolnir that cannot tell keeps the old route.
  stager="$("$mjolnir" cache info --field stager "$src" 2>/dev/null | tr -d '\r' || true)"
  [ "${HALO2UE_STAGER:-0}" = "1" ] && [ "$stager" = "blam-cache" ] && stager="halo2ue"
  case "$stager" in
    blam-cache)
      echo "== 1/6 staging $src (mjolnir cache stage)"
      stage_args=(--out "$staging" --replace)
      [ -n "${HALO2UE_RESOURCES:-}" ] && stage_args+=(--resources "$HALO2UE_RESOURCES")
      [ -n "${HALO2UE_REFERENCE_MAPS:-}" ] && stage_args+=(--reference-maps "$HALO2UE_REFERENCE_MAPS")
      "$mjolnir" cache stage "$src" "${stage_args[@]}"
      ;;
    none)
      "$mjolnir" cache info "$src" >&2
      echo "no stager reads this map yet" >&2
      exit 2
      ;;
    *)
      echo "== 1/6 staging $src"
      # A map kept away from the resource maps (tools/halomaps archives each in
      # its own folder): HALO2UE_RESOURCES names the folder with bitmaps.map,
      # HALO2UE_REFERENCE_MAPS the unprotected maps a protected map's tag names
      # come back from. Both default to the map's own folder.
      exporter_args=()
      [ -n "${HALO2UE_RESOURCES:-}" ] && exporter_args+=(--resources "$HALO2UE_RESOURCES")
      [ -n "${HALO2UE_REFERENCE_MAPS:-}" ] && exporter_args+=(--reference-maps "$HALO2UE_REFERENCE_MAPS")
      "$exporter" --map "$src" --out "$staging" "${exporter_args[@]}"
      # halo2ue does not stage the scenario's starting equipment: read it from
      # the map (what players spawn holding in each game type; a protected map
      # this cannot read converts without one, and spawns the variant's kit).
      python "$here/ce_starting_equipment.py" "$src" "$staging" ||
        echo "  no starting equipment read from $src: players spawn with the variant's own kit" >&2
      ;;
  esac
fi
# The staging's game (halo2ue writes "halo_ce", mjolnir cache stage
# "halo2_mcc"): the CE-only steps below (fog and sounds read the CE .map
# itself, the lightmap solver is CE's radiosity, the foliage follows CE's
# detail maps) run for Halo 1 only.
source_game="$(python -c "import json,sys; print(json.load(open(sys.argv[1])).get('source', 'halo_ce'))" "$staging/manifest.json" | tr -d '\r')"
# Halo 2, Halo 3, Halo: Reach, Halo 4 and Halo 2 Anniversary stagings
# (`mjolnir cache stage`) share the pipeline's defaults; the steps built on
# Halo 2's own tags stay Halo 2's.
cache_staged=0
case "$source_game" in halo2_mcc|halo3_mcc|haloreach_mcc|halo4_mcc|halo2a_mcc) cache_staged=1 ;; esac
name="$(basename "$(cd "$staging" && pwd)")"
[ "$name" = "staging" ] && name="$(basename "$src" .map)"
# Custom maps carry spaces and capitals ("Yoyorast Island V2.map"); the name
# becomes file and asset names, so it is kept to [a-z0-9_].
name="$(printf '%s' "$name" | tr 'A-Z ' 'a-z_' | tr -cd 'a-z0-9_')"

collision="$staging/bsp/collision_0.json"
if [ -e "$staging/bsp/collision_1.json" ]; then
  echo "note: $name has multiple BSPs; merging active initial-zone-set BSPs per zone_sets.json" >&2
fi

ue_editor="C:/Program Files/Epic Games/UE_5.5/Engine/Binaries/Win64/UnrealEditor-Cmd.exe"
cook="${CE_COOK:-$([ -x "$ue_editor" ] && echo 1 || echo 0)}"

echo "== 2/6 collision"
# For Halo 1 caches (classic CE, PC, and MCC), translate scripts (`CE_AUTO_SCRIPTS=1`)
# and build scripted/door machines (`CE_AUTO_DEVICES=1`) automatically so custom-map
# triggers, gates, and switches carry through into collision & level generation.
machine_args=()
auto_script_arg=()
prop_args=()
if [ "${H2_JOINTS:-0}" = 1 ]; then
  if [ "$source_game" != halo2_mcc ] || [ "$cook" != 1 ]; then
    echo "H2_JOINTS needs a fresh cooked Halo 2 conversion" >&2
    exit 2
  fi
  prop_args+=(--jointed)
fi
if [ -n "${H2_RETAIN_PROPS:-}${H2_REMOVED_PROPS:-}" ]; then
  if [ "$source_game" != halo2_mcc ] || [ "$cook" != 1 ] || [ ! -f "${H2_RETAIN_PROPS:-}" ]; then
    echo "Retaining props needs a fresh cooked Halo 2 conversion and H2_RETAIN_PROPS pointing to its previous level.json" >&2
    exit 2
  fi
  prop_args+=(--retain-props "$H2_RETAIN_PROPS")
  [ -z "${H2_REMOVED_PROPS:-}" ] || prop_args+=(--removed-props "$H2_REMOVED_PROPS")
  [ -z "${DELTA:-}" ] || prop_args+=(--delta $DELTA)
fi
if { [ "$source_game" = halo1_classic ] || [ "$source_game" = halo_ce ] || [ "$source_game" = halo1_mcc ]; }; then
  if [ "${CE_AUTO_SCRIPTS:-1}" != "0" ] && [ -f "$staging/scripts.json" ]; then
    has_scripts="$(python -c "import json,sys; d=json.load(open(sys.argv[1], encoding='utf-8')); print(1 if d.get('scripts') else 0)" "$staging/scripts.json" 2>/dev/null | tr -d '\r' || echo 0)"
    if [ "$has_scripts" = "1" ]; then
      if [ -f "$src" ] && [ "$source_game" != halo1_mcc ]; then
        tag_arg=()
        [ -f "$staging/tags.json" ] && tag_arg=(--tags "$staging/tags.json")
        if python "$here/../ce_scripts/ce_translate.py" "$src" "$out/translated.hsc" "${tag_arg[@]}" --staging "$staging" --report "$out/scripts_report.json"; then
          if grep -Eq '\((script|global)\b' "$out/translated.hsc"; then
            auto_script_arg=(--scenario-script "$out/translated.hsc")
          fi
        else
          echo "  note: ce_translate.py skipped for $src (non-fatal)" >&2
        fi
      elif [ -s "$staging/translated.hsc" ]; then
        auto_script_arg=(--scenario-script "$staging/translated.hsc")
      fi
    fi
  fi
  if [ "${CE_AUTO_DEVICES:-1}" != "0" ] && [ "$cook" = "1" ] && [ -f "$src" ] && [ "$source_game" != halo1_mcc ] && [ ! -f "$out/machines/machines.json" ]; then
    has_dev="$(python -c "import json,sys; es=json.load(open(sys.argv[1], encoding='utf-8')).get('entries',[]); print(1 if any(e.get('kind') in ('machine','control') for e in es) else 0)" "$staging/placement.json" 2>/dev/null | tr -d '\r' || echo 0)"
    if [ "$has_dev" = "1" ]; then
      mach_rep=()
      [ -f "$out/scripts_report.json" ] && mach_rep=(--report "$out/scripts_report.json")
      if python "$here/ce_machines.py" "$src" "$staging" "$code" "$out/machines" --auto --mjolnir "$mjolnir" "${mach_rep[@]}"; then
        [ -f "$out/machines/machines.json" ] && machine_args=(--sim-machines "$out/machines/machines.json")
      else
        echo "  note: ce_machines.py --auto skipped for $src (non-fatal)" >&2
      fi
    fi
  fi
fi
# Halo 2's and Halo 3's turning parts (antennas, wheels, fans: staging's
# `h2_motion`) as machines of the simulation's own, whose collision turns
# with them (tools/level/h2_machines.py, containers
# pakchunk986-MJOLNIRMACH-<CODE>-*): their collision stays out of the BSP.
breakable=0
case "$source_game" in
  halo2_mcc|halo3_mcc|haloreach_mcc|halo4_mcc|halo2a_mcc)
    MJOLNIR="$mjolnir" python "$here/h2_machines.py" "$staging" "$code" "$out/machines" --mjolnir "$mjolnir"
    machine_args=(--sim-machines "$out/machines/machines.json") ;;
esac
case "$source_game" in
  halo2_mcc|halo3_mcc|haloreach_mcc|halo4_mcc|halo2a_mcc)
    # The props Halo tags let players destroy (Lockout's power modules,
    # the fusion coils, pallets: tools/level/h2_breakable_props.py), each a
    # crate of the simulation's own, its crate tags beside the machines'
    # (pakchunk986-MJOLNIRMACH-<CODE>-PROP-*). Their collision stays out of the
    # BSP and their copies out of the merged meshes (step 3); their own meshes
    # need the cook, so without it they stay static as before.
    if [ -n "$out" ]; then
      rm -f -- "$out"/props/*.gltf "$out"/props/*.bin "$out"/props/*.json "$out"/machines/pakchunk986-MJOLNIRMACH-"$code"-PROP-*
    fi
    if [ "$cook" = "1" ]; then
      python "$here/h2_breakable_props.py" plan "$staging" "$out/props" --code "$code" "${prop_args[@]}"
      if python -c "import json,sys; sys.exit(0 if json.load(open(sys.argv[1]))['types'] else 1)" "$out/props/plan.json"; then
        breakable=1
        machine_args+=(--extra "$out/props/collision.json")
        python "$here/h2_breakable_props.py" tags "$out/props" "$out/machines" --code "$code" \
          --paks "$HCE_PAKS" --cli "$mjolnir" --sounds "$staging/sounds_out"
      fi
    fi ;;
esac
# The scenery's collision models (rocks, trees), as surfaces the Havok MOPP
# covers, and the surface materials: grass split from sand and dirt, a
# material for each piece of scenery (tools/level/merge_ce_collision.py).
python "$here/merge_ce_collision.py" "$staging" "$out/collision_scene.json" "${machine_args[@]}"
collision="$out/collision_scene.json"
# DELTA="dx dy dz" moves the whole map (CE world units), for a map whose own
# coordinates fall outside the canvas's space.
delta_args=()
[ -n "${DELTA:-}" ] && delta_args=(--delta $DELTA)
# The map's BSP is its scenario's only one (BSP 0); the bake trims the
# canvas's others away (blam.single_bsp). CANVAS_BSPS=1 keeps them all.
bsp_args=(--bsp-index 0)
[ "${CANVAS_BSPS:-0}" = "1" ] && bsp_args=()
rm -f -- "$out/$name.sbsp.breakables.json"
"$mjolnir" level collision "$collision" --out "$out/$name.sbsp" --own-bsp "${bsp_args[@]}" "${delta_args[@]}"
# Halo 2's and Halo 3's machines that move in parts (doors, platforms,
# gears of several parts: staging's `h2_door`) as machines of the
# simulation's own, one a part, their collision with them
# (tools/level/h2_door_machines.py; their containers beside the turning
# parts', installed with them). The positions follow the map's move (the
# transform `level collision` just wrote).
door_scene_args=()
case "$source_game" in
  halo2_mcc|halo3_mcc|haloreach_mcc|halo4_mcc|halo2a_mcc)
    MJOLNIR="$mjolnir" python "$here/h2_door_machines.py" "$staging" "$code" "$out/machines"     --transform "$out/$name.sbsp.transform.json" --mjolnir "$mjolnir"
    door_scene_args=(--doors) ;;
esac

echo "== 3/6 terrain mesh and materials"
delta="$(python -c "import json,sys; d=json.load(open(sys.argv[1]))['delta']; print(f'{d[0]*304.8},{-d[1]*304.8},{d[2]*304.8}')" "$out/$name.sbsp.transform.json")"
if [ -n "${CE_NATIVE_DETAIL:-}" ]; then
  [ "$code" = "TST" ] || { echo "CE_NATIVE_DETAIL is currently supported for TST only" >&2; exit 2; }
  [ "$cook" = "1" ] || { echo "CE_NATIVE_DETAIL requires CE_COOK=1" >&2; exit 2; }
  [ -n "${CE_SURFACE_LIBRARY:-}" ] || { echo "CE_NATIVE_DETAIL requires CE_SURFACE_LIBRARY" >&2; exit 2; }
  [ -f "$CE_NATIVE_DETAIL" ] || { echo "Native detail glTF not found: $CE_NATIVE_DETAIL" >&2; exit 2; }
fi
if [ "$cook" = "1" ]; then
  # The scenery the scenario places and the sky join the BSP's sections
  # (tools/level/merge_ce_scene.py, which also writes the placed lights the
  # solver puts into the pages); the transparent ones (sky, lights,
  # teleporter fields) are a mesh of their own, because a rewritten mesh
  # enters Unreal's translucency pass only through its single donor slot.
  # The sky is a mesh of its own: kilometres across, it cost the map's
  # transparent pieces their precision when they shared one.
  # A Halo 2 gear that turns (Ascension's antennas) is a mesh of its own,
  # scene_machine_<k>.gltf, which the level loader turns.
  [ -n "$out" ] && rm -f -- "$out"/scene_machine_*.gltf "$out"/scene_machine_*.bin "$out"/scene_machine_*.motion.json "$out"/scene_machine_*.door.json
  if [ "${#prop_args[@]}" -gt 0 ] && [ "$breakable" = "1" ]; then
    door_scene_args+=(--prop-plan "$out/props/plan.json")
  fi
  python "$here/merge_ce_scene.py" "$staging" "$out/scene.gltf" --translucent "$out/scene_translucent.gltf" \
    --sky "$out/scene_sky.gltf" --occluders "$out/scene_occluders.gltf" --lights "$out/scene_lights.json" \
    --machines "$out/scene_machine" "${door_scene_args[@]}"
  # Breakable glass and opaque breakable grates/panels: each sheet `level collision`
  # made breakable gets mesh slots of its own, which the level loader hides when broken.
  if [ -f "$out/$name.sbsp.breakables.json" ]; then
    python "$here/split_breakable_glass.py" "$out/scene_translucent.gltf" "$out/$name.sbsp.breakables.json"
    python "$here/split_breakable_glass.py" "$out/scene.gltf" "$out/$name.sbsp.breakables.json"
  fi
  # Halo 2's planar fog belongs to the clusters its BSP puts in it, not to
  # everything under the plane (Headlong's harbour water, not the dry rooms
  # below its height): the other clusters' surfaces, and the breakable props
  # standing in them, take copies of their materials without it.
  if [ "$source_game" = halo2_mcc ]; then
    fog_props_args=()
    [ "$breakable" = "1" ] && fog_props_args=(--props "$out/props/plan.json")
    python "$here/split_planar_fog.py" "$staging" "$out/scene.gltf" "$out/scene_translucent.gltf" "${fog_props_args[@]}"
  fi
  machine_gltfs=()
  machine_jobs=()
  for g in "$out"/scene_machine_*.gltf; do
    [ -f "$g" ] || continue
    k="${g##*_}"; k="${k%.gltf}"
    machine_gltfs+=("$g")
    machine_jobs+=("$g=basicshapes/cube=MACHINE$k")
  done
  # The lightmaps re-solved (crates/blam-radiosity: tool.exe's radiosity on
  # every core, the sun and fill per texel) at LIGHTMAP_SCALE times the
  # shipped pages' size (auto: the power of two that brings the texel
  # density to 4/m, pages capped at 2048); the shipped pages are 1x and
  # blur every shadow edge. LIGHTMAP_SCALE=0 keeps the shipped pages;
  # LIGHTMAP_ARGS adds solver flags (e.g. "--cpu" to keep the rays off the
  # GPU, which the solver uses by default).
  lightmaps_args=()
  # Both halo2ue and native Halo 1 (`blam-cache::h1`) stagings write the radiosity
  # inputs (`bsp/clusters_0.json` + 40-byte `shdr` headers) that `mjolnir level lightmaps`
  # re-solves; Halo 2/3/Reach/4/H2A stagings (`cache_staged=1`) keep shipped lightmap pages.
  lightmap_default=auto
  if [ "$cache_staged" = 1 ] || [ ! -f "$staging/bsp/clusters_0.json" ]; then
    lightmap_default=0
  fi
  lightmap_scale="${LIGHTMAP_SCALE:-$lightmap_default}"
  read -r -a lightmap_extra <<< "${LIGHTMAP_ARGS:-}"
  if [ "$lightmap_scale" != "0" ]; then
    "$mjolnir" level lightmaps "$staging" "$out/scene.gltf" "$out/lightmaps" --scale "$lightmap_scale" "${lightmap_extra[@]}" \
      && lightmaps_args=(--lightmaps "$out/lightmaps")
  fi
  # What the lightmaps leave out, one texture per lightmap page
  # (crates/ue-texture lightmap_bake): the corners' ambient occlusion and
  # where CE's sun reaches, traced against the merged scene. The masters
  # darken the corners with the one and keep object shadows to the sunlit
  # ground with the other; gen_ce_level.py measures the lightmap's shadow and
  # sun levels against it.
  pages="$(python - "$staging/manifest.json" "$staging/zone_sets.json" <<'PY_LM_PAGES'
import json, os, sys
man = json.load(open(sys.argv[1], encoding="utf-8"))
bsps = man.get("bsps") or []
active = None
if os.path.exists(sys.argv[2]):
    zs = json.load(open(sys.argv[2], encoding="utf-8"))
    sets = zs.get("zone_sets") or []
    init_idx = zs.get("initial_zone_set", 0)
    chosen = next((z for z in sets if isinstance(z, dict) and z.get("index") == init_idx), None) or (sets[0] if sets else None)
    if isinstance(chosen, dict) and chosen.get("bsp_indices"):
        active = set(int(i) for i in chosen["bsp_indices"])
seen, out = set(), []
for b in bsps:
    if active is not None and b.get("index") not in active:
        continue
    for p in b.get("lightmap_pages") or []:
        if p and p not in seen:
            seen.add(p)
            out.append(p)
print(",".join(out))
PY_LM_PAGES
)"
  pages="${pages%%[[:space:]]}"
  page0="${pages%%,*}"
  if [ -n "$page0" ] && [ -x "$examples/lightmap_bake" -o -x "$examples/lightmap_bake.exe" ]; then
    # The sun from the sky tag (gen_ce_level.py sky_sun), when it has one:
    # the lightmap's incident average sits far too steep (2026-10-07).
    sun_args=()
    sky_sun="$(python "$here/gen_ce_level.py" --sky-sun "$staging" "$out/$name.sbsp.transform.json" /dev/null 2>/dev/null | tr -d '
')"
    [ -n "$sky_sun" ] && sun_args=(--sun "$sky_sun")
    # The bake's pages match the lightmaps' size.
    size_page="$staging/textures/$page0"
    [ -f "$out/lightmaps/$page0" ] && size_page="$out/lightmaps/$page0"
    # BAKE_ARGS adds bake flags. "--max-size 1024" shrinks a map with many
    # lightmap pages: Coldsnap's 76 pages at 2,048 made a 58.6 MB pack, over
    # the tag editor's 50 MiB upload (the hub takes 90 MiB in one request,
    # 400 MiB in parts).
    # Halo 2 lights a map with dozens of small pages (Lockout: 65 of 128
    # texels), which the bake's default 16x would each take to 2,048: at most
    # 4x keeps them within 512.
    bake_default=""
    [ "$cache_staged" = 1 ] && bake_default="--max-scale 4"
    read -r -a bake_extra <<< "${BAKE_ARGS:-$bake_default}"
    page_args=()
    [ -n "$pages" ] && page_args=(--pages "$pages")
    bake_args=(--ao-rays 64 "${sun_args[@]}" "${page_args[@]}" "${bake_extra[@]}")
    # The bake reads only the opaque scene, the page sizes, its flags and
    # its own code, and takes minutes: a rebuild that changed none of them
    # (materials, transparent sections, decals) takes the last result from
    # BAKE_CACHE (default: .bake_cache beside the output; BAKE_CACHE=off
    # always traces).
    bake_bin="$examples/lightmap_bake"
    [ -f "$bake_bin.exe" ] && bake_bin="$bake_bin.exe"
    bake_cache="${BAKE_CACHE:-$(dirname "$out")/.bake_cache}"
    bake_key=""
    if [ "$bake_cache" != off ]; then
      bake_key="$({ cat "$out/scene.gltf" "$out/scene.bin" "$size_page" "$bake_bin"; printf '%s
' "${bake_args[@]}"; }         | sha1sum | cut -c1-20)"
    fi
    if [ -n "$bake_key" ] && [ -f "$bake_cache/$bake_key/done" ]; then
      mkdir -p "$out/bake"
      cp -r "$bake_cache/$bake_key/bake/." "$out/bake/"
      echo "bake: unchanged inputs, reused $bake_cache/$bake_key"
    else
      "$examples/lightmap_bake" "$out/scene.gltf" "$size_page" "$out/bake" "${bake_args[@]}" | sed 's/ -> .*//'
      if [ -n "$bake_key" ]; then
        mkdir -p "$bake_cache/$bake_key/bake"
        cp -r "$out/bake/." "$bake_cache/$bake_key/bake/"
        touch "$bake_cache/$bake_key/done"
      fi
    fi
  fi
  # The map's planar fog (Damnation's shaft, the water), which halo2ue does
  # not stage (native halo1_mcc staging already writes fog.json): fog.json
  # beside the staging, for the material spec.
  [ -f "$src" ] && [ "$source_game" = halo_ce ] && [ ! -f "$staging/fog.json" ] && python "$here/ce_fog.py" "$src" "$staging"
  # One material per glTF material, i.e. per (shader, lightmap page).
  # Opt-in dual-path UE5 controls (default: classic, zero regression).
  mat_ue5_args=()
  if [ "$source_game" = "halo2_mcc" ] && [ "$breakable" = "1" ]; then
    mat_ue5_args+=(--prop-plan "$out/props/plan.json")
  fi
  [ "$render_mode" != "classic" ] && mat_ue5_args+=(--render-mode "$render_mode")
  [ "${UE5_PBR:-0}" = "1" ] && mat_ue5_args+=(--pbr)
  surface_args=()
  [ -z "${CE_SURFACE_LIBRARY:-}" ] || surface_args+=(--surface-library "$CE_SURFACE_LIBRARY")
  [ -z "${CE_NATIVE_DETAIL:-}" ] || surface_args+=(--authored-extra-gltf "$CE_NATIVE_DETAIL")
  python "$here/ce_material_spec.py" "${mat_ue5_args[@]}" "${surface_args[@]}" --code "$code" --bake "$out/bake" "${lightmaps_args[@]}" "$staging" "$name" "$out/materials.spec.json" \
    "$out/scene_sky.gltf" "$out/scene_translucent.gltf" "$out/scene.gltf" "${machine_gltfs[@]}"
  if [ ${#native_verify[@]} -gt 0 ]; then
    "${native_verify[@]}" --spec "$out/materials.spec.json" --out "$out/tst-native-detail-receipt.json" > /dev/null
  fi
  # The meshes, packages of the map's own beside its materials
  # (<root>/SM_<map>_Terrain, _Translucent and _Sky, and _Water when the
  # translucent sections hold CE water), built from the shipped cylinder,
  # cone, sphere and cube, in one container per map.
  root="$(python -c "import json,sys; print(json.load(open(sys.argv[1]))['root'])" "$out/materials.spec.json")"
  root="${root%%[[:space:]]}"   # Windows Python ends its lines with CRLF
  leaf="${root##*/}"
  # The breakable props (step 2) leave the merged meshes, now the spec has
  # their slots: their triangles collapse to a point (remove_placed_props.py),
  # so the mesh keeps its slots. Each type's own mesh, in the prop's own space,
  # goes into the map's mesh container beside the terrain.
  prop_jobs=()
  joint_parts=()
  if [ "$breakable" = "1" ]; then
    # Retained props already left the static meshes by placement index.
    if [ "${#prop_args[@]}" -eq 0 ]; then
      asset_args=()
      while IFS= read -r line; do
        line="${line%%[[:space:]]}"
        [ -n "$line" ] && asset_args+=(--asset "$line")
      done < <(python -c "import json,sys; [print(t['asset']) for t in json.load(open(sys.argv[1]))['types']]" "$out/props/plan.json")
      for f in scene scene_translucent; do
        python "$here/remove_placed_props.py" "$staging" "$out/$f.gltf" "$out/$f.gltf" "${asset_args[@]}" | tail -1
      done
    fi
    # (The package root is added here: passed to Python as an argument,
    # Git Bash rewrote /Game/... into a Windows path.)
    while IFS= read -r line; do
      line="${line%%[[:space:]]}"
      [ -n "$line" ] || continue
      if [[ "$line" == joint:* ]]; then
        line="${line#joint:}"
        joint_parts+=(--machine-part "$root/${line##*=}")
      fi
      prop_jobs+=("${line%=*}=$root/${line##*=}")
    done < <(python "$here/h2_breakable_props.py" meshes "$out/props/plan.json")
  fi
  native_detail_args=()
  [ -z "${CE_NATIVE_DETAIL:-}" ] || native_detail_args+=(--native-detail "$CE_NATIVE_DETAIL=basicshapes/cylinder=$root/SM_${leaf}_FacilityDetail")
  heightfield_args=()
  [ -z "${FROZEN_HEIGHTFIELD:-}" ] || heightfield_args+=(--heightfield "$FROZEN_HEIGHTFIELD")
  # A Halo 3 map's sea (its water flat at the lowest level) is Fluid Flux's
  # coast: a mesh of its own, which gen_ce_level.py puts the coast over.
  [ "$source_game" != halo3_mcc ] || heightfield_args+=(--sea)
  # The parts of moving machines wear material instances cooked with the
  # map (tools/level/machine_instances.py), when there is a cook to make them.
  rm -f "$out/machines/instances.json"
  if [ "$cook" = "1" ] && (( ${#machine_jobs[@]} + ${#joint_parts[@]} > 0 )); then
    mkdir -p "$out/machines"
    native_detail_args+=(--machine-instances "$out/machines/instances.json")
  fi
  MSYS2_ARG_CONV_EXCL="/Game" python "$here/build_terrain_meshes.py" --paks "$HCE_PAKS" \
    --spec "$out/materials.spec.json" --out "$out" --name "$name" --offset "$delta" \
    --fallback "$terrain_material" --examples "$examples" \
    --container "pakchunk986-MJOLNIRMESH-${code}_P" --placement "$staging/placement.json" "${native_detail_args[@]}" "${heightfield_args[@]}" "${joint_parts[@]}" \
    "$out/scene.gltf=basicshapes/cylinder=$root/SM_${leaf}_Terrain" \
    "$out/scene_translucent.gltf=basicshapes/cone=$root/SM_${leaf}_Translucent" \
    "$out/scene_sky.gltf=basicshapes/sphere=$root/SM_${leaf}_Sky" \
    "${machine_jobs[@]//MACHINE/$root/SM_${leaf}_Machine}" "${prop_jobs[@]}"
  if [ "${#joint_parts[@]}" -gt 0 ]; then
    python "$here/h2_jointed.py" "$out/props/plan.json" "$out/terrain.json" "$out/$name.sbsp.transform.json" \
      "$code" "$out/machines" --paks "$HCE_PAKS" --examples "$examples"
  fi
  # Each moving Halo 2 machine's actor wears its part meshes, now they are
  # placed (h2_door_machines.py actors: B40's elevator Blueprint cloned per
  # machine, pakchunk987-MJOLNIRACT-<CODE>_P beside the machine tags).
  # Each turning part's machine actor wears its mesh the same way
  # (h2_machines.py actors: pakchunk987-MJOLNIRGEAR-<CODE>_P).
  if [ -f "$out/machines/machines.json" ]; then
    python "$here/h2_machines.py" actors "$staging" "$out/machines/machines.json" "$out/terrain.json" "$code" \
      "$out/machines" --transform "$out/$name.sbsp.transform.json" --paks "$HCE_PAKS" --examples "$examples"
  fi
  if [ -f "$out/machines/doors.json" ]; then
    python "$here/h2_door_machines.py" actors "$out/machines/doors.json" "$out/terrain.json" "$code" "$out/machines" \
      --paks "$HCE_PAKS" --examples "$examples"
  fi
  # The game's grass, tufts and shore stones on the map's ground
  # (scatter_foliage.py), beside the level file as <name>.foliage.bin; the
  # sea's height is the water mesh's, when the map has one. FOLIAGE=0 leaves
  # it out: it reads ground by CE's sand and grass detail, and covered
  # Coldsnap's snow in 14 million blades of grass (2026-10-13). Off by
  # default for Halo 2, whose shaders have no CE detail maps to read.
  foliage_default=1
  [ "$cache_staged" = 1 ] && foliage_default=0
  if [ "${FOLIAGE:-$foliage_default}" != "0" ]; then
  sea="$(python -c "import json,sys; w=[e for e in json.load(open(sys.argv[1])) if e['mesh'].split('.')[0].endswith('_Water')]; print(w[0]['pos'][2] if w else '')" "$out/terrain.json")"
  sea="${sea%%[[:space:]]}"
  sea_args=()
  [ -n "$sea" ] && sea_args=(--sea "$sea")
  python "$here/scatter_foliage.py" "$out/scene.gltf" "$out/materials.spec.json" "$out/foliage.json" \
    --bin "$out/$name.foliage.bin" --offset "$delta" --no-cladding "${sea_args[@]}"
  fi
else
  python "$here/ce_textures.py" "$staging" "$out/textures/$name" --prefix "textures/$name" | tail -1
  # One slot per composited shader, keyed on the glTF material names
  # (`<shader>__lm<N>`, so `cap_ramp__` never claims `cap_ramp_blue__lm0`);
  # anything left over keeps slot 0 and the fallback material.
  slots=()
  while IFS= read -r shader; do
    shader="${shader%%[[:space:]]*}"   # Windows Python ends its lines with CRLF
    slots+=(--material "slot:$shader=$texture_parent=${shader}__")
  done < <(python -c "import json,sys; [print(e['shader']) for e in json.load(open(sys.argv[1]))]" "$out/textures/$name/materials.json")
  # mesh_rewrite reads defs/ue/*.usmap relative to the repository root.
  (cd "$repo" && MSYS2_ARG_CONV_EXCL="slot:;Terrain=" "$examples/mesh_rewrite" "$HCE_PAKS" basicshapes/cylinder "$staging/bsp/bsp_0.gltf" "$out/terrain.uasset"   --offset "$delta" --material "Terrain=$terrain_material=*" "${slots[@]}") | tee "$out/terrain.log" | grep -E "SPAWN|MATCHES|world box|slot 0"
  "$examples/package_override" "$HCE_PAKS" basicshapes/cylinder "$out/terrain.uasset" "$out" | grep -E "verify|wrote"
  # Object paths go through the environment, excluded from Git Bash's habit
  # of rewriting anything that starts with "/" into a Windows path.
  MSYS2_ENV_CONV_EXCL="FALLBACK;PARENT" FALLBACK="$terrain_material" PARENT="$texture_parent" python - "$out/terrain.log" "$out/terrain.json" "$name" "$out" <<'PY'
# The spawn transform as mesh_rewrite printed it, and one material per slot:
# slot 0 the fallback, then a runtime material per composited shader.
import json, os, re, sys
log, out, name, work = sys.argv[1:]
fallback, parent = os.environ["FALLBACK"], os.environ["PARENT"]
text = open(log).read()
m = re.search(r"SPAWN: location \(([-\d.]+), ([-\d.]+), ([-\d.]+)\) cm, uniform scale ([\d.]+)", text)
x, y, z, s = map(float, m.groups())
leaf = fallback.rsplit("/", 1)[-1]
materials = [f"{fallback}.{leaf}"]
for e in json.load(open(os.path.join(work, "textures", name, "materials.json"))):
    materials.append({
        "parent": parent,
        "textures": {"Diffuse": e["diffuse"], "Normal": "/Engine/EngineMaterials/FlatNormal.FlatNormal"},
        "shader": e["shader"],
    })
json.dump({"id": f"{name}_terrain", "mesh": "/Engine/BasicShapes/Cylinder.Cylinder",
           "pos": [x, y, z], "scale": [s, s, s], "materials": materials},
          open(out, "w"), indent=2)
PY
fi
if [ "$cook" = "1" ]; then
  # The materials: masters (once per project, cheap to redo), this level's
  # bitmaps and instances, then the cook. Every converted level built so far
  # stays in the project, so one container carries them all.
  ue="$repo/tools/ue"
  powershell -NoProfile -ExecutionPolicy Bypass -File "$(cygpath -w "$ue/editor_cmd.ps1")" -Script Scripts/build_ce_materials.py | head -1
  MJ_CE_SPEC="$(cygpath -w "$out/materials.spec.json")" powershell -NoProfile -ExecutionPolicy Bypass -File "$(cygpath -w "$ue/editor_cmd.ps1")" -Script Scripts/build_ce_level.py | grep -E "editor exit|MJOLNIR CE level"
  # editor_cmd reports its log without propagating Python failures. Refuse
  # stale materials, especially when importing an authored surface library.
  python - "$repo/unreal/MJOLNIRMaterials/Saved_build_ce_level.log" <<'PY_SURFACE_CHECK'
import sys
from pathlib import Path
log = Path(sys.argv[1]).read_text(encoding="utf-8", errors="replace")
if "MJOLNIR CE level:" not in log or "Traceback" in log or "LogPython: Error" in log:
    raise SystemExit("CE level material import failed; inspect " + sys.argv[1])
PY_SURFACE_CHECK
  # Prefer already-staged sounds_out/ (written by blam-cache for classic CE,
  # Halo 1 MCC, Halo 2, Halo 3), falling back to ce_sounds.py for halo2ue stagings.
  sounds_map="${SOUNDS_MAP:-$(dirname "$src")/sounds.map}"
  if [ -f "$staging/sounds_out/sounds.json" ]; then
    mkdir -p "$out/sounds_out"
    cp -rf "$staging/sounds_out/." "$out/sounds_out/"
    MSYS2_ENV_CONV_EXCL="MJ_CE_SOUND_ROOT" MJ_CE_SOUNDS="$(cygpath -w "$out/sounds_out")" MJ_CE_SOUND_ROOT="/Game/MJOLNIR/Maps/$code/Sounds" \
      powershell -NoProfile -ExecutionPolicy Bypass -File "$(cygpath -w "$ue/editor_cmd.ps1")" -Script Scripts/build_ce_sounds.py | grep -E "editor exit|MJOLNIR CE sounds"
  elif [ -f "$src" ] && [ "$source_game" = halo_ce ] && [ -f "$sounds_map" ]; then
    python "$here/ce_sounds.py" "$src" "$sounds_map" "$staging" "$out/sounds_out"
    MSYS2_ENV_CONV_EXCL="MJ_CE_SOUND_ROOT" MJ_CE_SOUNDS="$(cygpath -w "$out/sounds_out")" MJ_CE_SOUND_ROOT="/Game/MJOLNIR/Maps/$code/Sounds" \
      powershell -NoProfile -ExecutionPolicy Bypass -File "$(cygpath -w "$ue/editor_cmd.ps1")" -Script Scripts/build_ce_sounds.py | grep -E "editor exit|MJOLNIR CE sounds"
  fi
  if [ -f "$out/machines/instances.json" ]; then
    MJ_CE_INSTANCES="$(cygpath -w "$out/machines/instances.json")" powershell -NoProfile -ExecutionPolicy Bypass \
      -File "$(cygpath -w "$ue/editor_cmd.ps1")" -Script ..\\..\\tools\\level\\ce_vehicle_instances_editor.py | grep -E "editor exit|MJOLNIR vehicle instances"
  fi
  cook_classes="Material,MaterialInstanceConstant"
  if [ "$render_mode" = "ue5" ] && [ "$remaster" != "1" ] && [ -f "$out/scene.gltf" ] && [ -f "$out/terrain.json" ]; then
    echo "  ue5 lumen: building adaptive Lumen cells and watertight shadow shell"
    code_upper="$(printf '%s' "$code" | tr '[:lower:]' '[:upper:]')"
    rm -rf -- "$out/lumen_cells" "$out/shadow_shell.json" "$out/lumen_cells.specs.txt" "$out/lumen_meshes.win.txt"
    lumen_pass1_sound=()
    [ -f "$out/sounds_out/sounds.json" ] && lumen_pass1_sound=(--sounds "$out/sounds_out")
    python "$here/gen_ce_level.py" "$staging" "$out/$name.sbsp.transform.json" "$out/$name.level.json" \
      --name "$name" --code "$code" --terrain "$out/terrain.json" --render-mode ue5 --no-sun-mask \
      "${lumen_pass1_sound[@]}"
    lumen_offset="$(python -c "import json,sys; d=json.load(open(sys.argv[1]))['delta']; print(f'{d[0]*304.8:.3f},{-d[1]*304.8:.3f},{d[2]*304.8:.3f}')" "$out/$name.sbsp.transform.json" | tr -d '\r')"
    python "$here/structure_chunks.py" "$out/$name.level.json" "$out/scene.gltf" "$out/lumen_cells" \
      --cell "${UE5_LUMEN_CELL:-3000}" --outer-cell "${UE5_LUMEN_OUTER_CELL:-25000}" \
      --focus-margin "${UE5_LUMEN_MARGIN:-4500}" --offset "$lumen_offset" --code "$code_upper" --cards 32 \
      > "$out/lumen_cells.specs.txt"
    python "$here/shadow_shell.py" "$out/$name.level.json" "$out/scene.gltf" "$out/shadow_shell.json" \
      --offset "$lumen_offset"
    python - "$out/lumen_cells.specs.txt" "$out/shadow_shell.json" "$code_upper" "$out/lumen_meshes.win.txt" <<'PY_WIN_SPECS'
import sys
from pathlib import Path
specs_in, shell_in, code_upper, specs_out = sys.argv[1:5]
lines = []
with open(specs_in, encoding="utf-8") as fh:
    for line in fh:
        line = line.strip()
        if "=" in line:
            k, p = line.split("=", 1)
            lines.append(f"{k}={Path(p).resolve()}")
if Path(shell_in).is_file():
    lines.append(f"SM_{code_upper}_ShadowShell={Path(shell_in).resolve()}")
if not lines:
    raise SystemExit("UE5 Lumen cell builder emitted zero mesh specs")
Path(specs_out).write_text("\n".join(lines) + "\n", encoding="utf-8")
PY_WIN_SPECS
    lumen_chunk="$(python -c "import json,sys; print(json.load(open(sys.argv[1]))['chunk'])" "$out/materials.spec.json" | tr -d '\r')"
    MJ_CLIFF_MESHES="" \
    MJ_MAP_MESH_CHUNKS="{\"$code_upper\": $lumen_chunk}" \
    MJ_CLIFF_MESHES_FILE="$(cygpath -w "$out/lumen_meshes.win.txt")" \
      powershell -NoProfile -ExecutionPolicy Bypass -File "$(cygpath -w "$ue/editor_cmd.ps1")" \
      -Script Scripts/build_ce_cliffs.py | grep -E "editor exit|MJOLNIR cliffs:|LogPython: Error"
    python - "$repo/unreal/MJOLNIRMaterials/Saved_build_ce_cliffs.log" <<'PY_CLIFFS_CHECK'
import sys
from pathlib import Path
log = Path(sys.argv[1]).read_text(encoding="utf-8", errors="replace")
if "MJOLNIR cliffs: built" not in log or "Traceback" in log or "LogPython: Error" in log:
    raise SystemExit("UE5 Lumen mesh import failed; inspect " + sys.argv[1])
PY_CLIFFS_CHECK
    cook_classes="Material,MaterialInstanceConstant,StaticMesh"
  fi
  cook_out="$(powershell -NoProfile -ExecutionPolicy Bypass -File "$(cygpath -w "$ue/cook.ps1")" -Classes "$cook_classes")"
  printf '%s\n' "$cook_out"
  # A failed cook leaves the last good one's chunk staged, and copying it
  # shipped the wrong textures without a word (Coldsnap's 2048 bake pages
  # under a 1024 build, 2026-10-10). The cook covers the whole project, so
  # another map's broken asset fails this one too: stop.
  if ! printf '%s\n' "$cook_out" | tr -d '\r' | grep -qx "cook exit 0"; then
    echo "the cook failed (unreal/MJOLNIRMaterials/Saved_cook.log); no chunk copied" >&2
    exit 1
  fi
  # The map's own packages (/Game/MJOLNIR/Maps/<CODE>: its textures and
  # ambient sounds) cook into a chunk of their own (ce_material_spec.py
  # cook_chunk), which its map pack ships as MJOLNIRCOOK-<CODE>
  # (docs/map_distribution.md).
  if [ -f "$out/machines/instances.json" ]; then
    python "$here/machine_instances.py" check "$out/machines/instances.json" --mjolnir "$mjolnir" \
      --chunk "$(python -c "import json,sys; print(json.load(open(sys.argv[1]))['chunk'])" "$out/materials.spec.json" | tr -d '\r')"
  fi
  chunk="$(python -c "import json,sys; print(json.load(open(sys.argv[1]))['chunk'])" "$out/materials.spec.json")"
  chunk="${chunk%%[[:space:]]}"
  staged="$repo/unreal/MJOLNIRMaterials/Saved/StagedBuilds/Windows/Meteorite/Content/Paks"
  # Map-owned masters carry shaders: UE opens their library by the chunk
  # number in the mounted filename. Texture-only legacy cooks may use 985.
  cook_stem="$(python - "$here" "$out" "$code" "$staged" <<'PY_COOK_STEM'
import sys
sys.path.insert(0, sys.argv[1])
from cooked_map_container import cooked_map_container
print(cooked_map_container(sys.argv[2], sys.argv[3], staged=sys.argv[4]).name)
PY_COOK_STEM
)"
  cook_stem="${cook_stem%%[[:space:]]}"
  for e in utoc ucas; do
    cp -f "$staged/pakchunk${chunk}-Windows.$e" "$out/$cook_stem.$e"
  done
  # map pack takes every -CODE_P pair. On an in-place Halo 2 rebuild
  # retire the other generated cook name only after both copies succeed.
  if [ "$source_game" = halo2_mcc ]; then
    for prior in "pakchunk985-MJOLNIRCOOK-${code}_P" "pakchunk${chunk}-MJOLNIRCOOK-${code}_P"; do
      if [ "$prior" != "$cook_stem" ]; then
        rm -f -- "$out/$prior.utoc" "$out/$prior.ucas"
      fi
    done
  fi
  echo "  cooked   pakchunk${chunk} -> $cook_stem"
fi

echo "== 4/6 level file"
sound_args=()
[ -f "$out/sounds_out/sounds.json" ] && sound_args=(--sounds "$out/sounds_out")
[ -f "$out/machines/machines.json" ] && sound_args+=(--machines "$out/machines/machines.json")
[ -f "$out/machines/doors.json" ] && sound_args+=(--doors "$out/machines/doors.json")
[ "$breakable" = "1" ] && sound_args+=(--physics-props "$out/props/physics_props.json")
# TITLE="Yoyorast Island" names a custom map in the menus (stock maps have
# theirs in gen_ce_level.py).
title_args=()
[ -n "${TITLE:-}" ] && title_args=(--title "$TITLE")
# DESCRIPTION="..." is a custom map's own description for the menus.
[ -n "${DESCRIPTION:-}" ] && title_args+=(--description "$DESCRIPTION")
# With the solver's lightmaps the terrain copy's shadows are the sun's
# shadows; the sun mask would soften every one (gen_ce_level.py).
mask_args=()
[ -n "${lightmaps_args+x}" ] && [ "${#lightmaps_args[@]}" -gt 0 ] && mask_args=(--no-sun-mask)
foliage_args=()
[ -f "$out/foliage.json" ] && foliage_args=(--foliage "$out/foliage.json")
# CE_START_LIFT overrides the generator's 1.0-wu lift (3.048 m). Low-ceiling
# maps need lower starts; this applies to starts and their spawn scenery.
start_args=()
[ -n "${CE_START_LIFT:-}" ] && start_args=(--start-lift "$CE_START_LIFT")
ue5_level_args=()
[ "$render_mode" != "classic" ] && ue5_level_args+=(--render-mode "$render_mode")
[ "$render_mode" = "ue5" ] && mask_args=(--no-sun-mask)
[ "${UE5_LUMEN:-0}" = "1" ] && ue5_level_args+=(--lumen)
if [ "$render_mode" = "ue5" ] && [ "$remaster" != "1" ] && [ "$cook" = "1" ]; then
  [ -d "$out/lumen_cells" ] && ue5_level_args+=(--lumen-cells "$out/lumen_cells")
  [ -f "$out/shadow_shell.json" ] && ue5_level_args+=(--shadow-shell "$out/shadow_shell.json")
fi
[ "${UE5_FLUX_WATER:-0}" = "1" ] && ue5_level_args+=(--flux-water)
[ "${UE5_PCG:-0}" = "1" ] && ue5_level_args+=(--pcg-out "$out/pcg")
[ -n "${CE_SCENARIO_SCRIPT:-}" ] && auto_script_arg=(--scenario-script "$CE_SCENARIO_SCRIPT")
if [ "${#auto_script_arg[@]}" -gt 0 ]; then
  ue5_level_args+=("${auto_script_arg[@]}")
fi
if [ "${CE_CUSTOM_WEAPONS:-1}" != "0" ] && { [ -f "$staging/weapons.json" ] || [ -f "$staging/vehicles.json" ]; }; then
  python "$here/ce_weapon.py" "$staging" --out "$out/custom_objects.json"
fi
python "$here/gen_ce_level.py" "$staging" "$out/$name.sbsp.transform.json" "$out/$name.level.json"   --name "$name" --code "$code" --terrain "$out/terrain.json" "${sound_args[@]}" "${title_args[@]}" "${mask_args[@]}" "${foliage_args[@]}" "${start_args[@]}" "${ue5_level_args[@]}"

if [ "$source_game" = halo2_mcc ]; then
  MJOLNIR="$mjolnir" "$here/build_spawn_point.sh" "$out/machines" --respawn "$code"
fi

echo "== 5/6 bake"
bake=("$mjolnir" level bake "$out/$name.level.json" --standalone "$code" --bsp "8=$out/$name.sbsp" --out-dir "$out")
world="${WORLD:-$repo/defs/level/empty_world.umap}"
[ "$world" != "none" ] && bake+=(--world "$world")
# Without an install the output is for a map pack, whose map the launcher
# registers itself, so the registration container is left out. It also cannot
# be built from a CU5 game: CU5 changed the scenario table, and our class
# layouts are older (the bake stops at "ScenarioList is None").
if [ "$stage1_install" = "--install" ]; then bake+=(--install-test); else bake+=(--pack-only); fi
"${bake[@]}"

echo "== 6/6 spawn points and teleporters"
if [ "$stage1_install" = "--install" ]; then
  MJOLNIR="$mjolnir" "$here/build_spawn_point.sh" "$HCE_PAKS"
  # A stub .pak sibling is what makes the game mount a .utoc/.ucas pair.
  stub="$HCE_PAKS/pakchunk997-MJOLNIRMAP-${code}_P.pak"
  for c in pakchunk994-MJOLNIRSPAWN pakchunk993-MJOLNIRTELES pakchunk992-MJOLNIRTELER pakchunk991-MJOLNIRTELE2; do
    cp -f "$stub" "$HCE_PAKS/${c}_P.pak"
  done
  # The terrain meshes: with the cooked materials, the map's own packages
  # (986, one container per map, so maps install side by side); without,
  # an override of the shipped cylinder (989).
  for c in "pakchunk986-MJOLNIRMESH-${code}_P" "${cook_stem:-pakchunk985-MJOLNIRCOOK-${code}_P}" pakchunk989-MJOLNIRMESH-Windows_P; do
    [ -e "$out/$c.utoc" ] || continue
    cp -f "$out/$c.utoc" "$out/$c.ucas" "$HCE_PAKS"/
    cp -f "$stub" "$HCE_PAKS/$c.pak"
  done
  # Halo 2's machines (h2_machines.py), each tag a container of its own.
  for f in "$out"/machines/pakchunk986-MJOLNIRMACH-"${code}"-*_P.utoc "$out"/machines/pakchunk987-MJOLNIRACT-"${code}"_P.utoc "$out"/machines/pakchunk987-MJOLNIRGEAR-"${code}"_P.utoc; do
    [ -e "$f" ] || continue
    c="$(basename "$f" .utoc)"
    cp -f "$out/machines/$c.utoc" "$out/machines/$c.ucas" "$HCE_PAKS"/
    cp -f "$stub" "$HCE_PAKS/$c.pak"
  done
  if [ "$cook" = "1" ]; then
    # Shipped-shape overrides from older conversions would replace the
    # cylinder and cone everywhere.
    rm -f "$HCE_PAKS"/pakchunk989-MJOLNIRMESH-Windows_P.* "$HCE_PAKS"/pakchunk987-MJOLNIRMESHT-Windows_P.*
  fi
  loader="$HCE_PAKS/../../Binaries/Win64/ue4ss/Mods/MJOLNIRLevelLoader"
  # The level's foliage file sits beside the installed level file.
  [ -f "$out/$name.foliage.bin" ] && cp -f "$out/$name.foliage.bin" "$loader/levels/"
  if [ "$cook" = "1" ]; then
    # The cooked materials and textures (pakchunk988-MJOLNIRMAT).
    "$repo/tools/ue/install_cook.sh"
  else
    # The composited shader textures the level's runtime materials read.
    [ -n "$name" ] && rm -rf -- "${loader:?}/textures/$name"
    mkdir -p "$loader/textures"
    cp -r "$out/textures/$name" "$loader/textures/$name"
  fi
  # The game modes a level can name; MJOLNIRLevelLoader hands one to the
  # simulation's variant loader when the map starts.
  variants="$HCE_PAKS/../../Binaries/Win64/ue4ss/Mods/MJOLNIRLevelLoader/variants"
  mkdir -p "$variants"
  write_variants "$variants"
else
  MJOLNIR="$mjolnir" "$here/build_spawn_point.sh" "$out"
  write_variants "$out"
fi
if [ "$remaster" = "1" ]; then
  if [ "$cook" != "1" ]; then
    echo "remaster requires Unreal Editor cook (CE_COOK=1)" >&2
    exit 2
  fi
  echo "== 7/7 remaster (UE5 Landscape, tessellated cliffs, scenery swap, baked foliage/PCG)"
  remaster_work="${REMASTER_WORK:-$out/remaster}"
  remaster_args=(python "$here/upgrade_ce_map.py" "$code" --auto --conversion "$out" --work "$remaster_work")
  # Respect each curated recipe's tested `lumen_chunks` setting unless the
  # caller explicitly overrides it via REMASTER_LUMEN_CHUNKS (0 disables).
  if [ -n "${REMASTER_LUMEN_CHUNKS:-}" ]; then
    remaster_args+=(--lumen-chunks "$REMASTER_LUMEN_CHUNKS")
  fi
  [ -n "${REMASTER_LANDSCAPE:-}" ] && remaster_args+=(--landscape "$REMASTER_LANDSCAPE")
  [ -n "${REMASTER_CHUNK:-}" ] && remaster_args+=(--chunk "$REMASTER_CHUNK")
  [ -n "${REMASTER_BIOME:-}" ] && remaster_args+=(--biome "$REMASTER_BIOME")
  [ -n "${REMASTER_PCG_FOLIAGE:-}" ] && remaster_args+=(--pcg-foliage "$REMASTER_PCG_FOLIAGE")
  [ -n "${REMASTER_PCG_TREES:-}" ] && remaster_args+=(--pcg-trees "$REMASTER_PCG_TREES")
  remaster_env=()
  mjolnir_cli="$mjolnir"
  [ ! -f "$mjolnir_cli" ] && [ -f "$mjolnir_cli.exe" ] && mjolnir_cli="$mjolnir_cli.exe"
  if command -v cygpath >/dev/null 2>&1; then
    mjolnir_cli="$(cygpath -w "$mjolnir_cli")"
  fi
  remaster_env+=(MJOLNIR="$mjolnir_cli")
  if [ -z "${HCE_GAME:-}" ] && [ -n "${HCE_PAKS:-}" ]; then
    hce_root="$(cd "$HCE_PAKS/../../.." && pwd)"
    command -v cygpath >/dev/null 2>&1 && hce_root="$(cygpath -w "$hce_root")"
    remaster_env+=(HCE_GAME="$hce_root")
  fi
  if [ "$install" = "--install" ]; then
    variants="$HCE_PAKS/../../Binaries/Win64/ue4ss/Mods/MJOLNIRLevelLoader/variants"
    mkdir -p "$variants"
    write_variants "$variants"
    remaster_args+=(--local-install)
  fi
  env "${remaster_env[@]}" "${remaster_args[@]}"
fi
echo "done: $out"
