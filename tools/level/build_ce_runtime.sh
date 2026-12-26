#!/usr/bin/env bash
# Build the CE runtime pack's containers: everything converted maps share
# (docs/map_distribution.md, "The CE runtime pack").
#
#   HCE_PAKS=".../Meteorite/Content/Paks" \
#     tools/level/build_ce_runtime.sh <folder of CE .maps> <out dir>
#
# The folder needs bloodgulch.map (for the CTF flag's model and textures) and
# sounds.map (for the announcer and event sounds). Writes into <out dir>:
#
#   pakchunk988-MJOLNIRMAT-Windows   the CE material masters and their shader
#                                    library, the cooked CTF flag textures, the
#                                    event sounds (one cook of
#                                    unreal/MJOLNIRMaterials, chunk 988)
#   pakchunk981-MJOLNIRH2-Windows    the Halo 2 masters (M_H2_PlasmaAlpha:
#                                    Scripts/build_h2_materials.py, same cook,
#                                    chunk 981) and the CTF flag's cloth
#                                    textures (ce_flag_cloth.py, from MCC's
#                                    Halo CE maps: MJ_MCC_HALO1_MAPS)
#   pakchunk984-MJOLNIRUI-Windows    the multiplayer screens and HUD widgets
#                                    (Scripts/build_mjolnir_ui.py, same cook,
#                                    chunk 984; docs/custom_ui.md) and the
#                                    victory podium's set
#                                    (Scripts/build_podium_stage.py). MJOLNIRHud
#                                    shows the final standings without it
#   pakchunk966-MJOLNIRKOTH-Windows  King's hill: its field and beacon materials
#                                    and their shader library
#                                    (Scripts/build_koth_materials.py, same
#                                    cook, chunk 966; docs/koth_visuals.md).
#                                    MJOLNIRHud draws the plasma hill without it.
#                                    Also the CTF flag's cloth master, waved on
#                                    the GPU (Scripts/build_flag_cloth.py,
#                                    /Game/MJOLNIR/Cloth): MJOLNIRLevelLoader
#                                    moves the cloth's strips from Lua without it
#   pakchunk990-MJOLNIRCTFMESH_P     the CE flag mesh (/Game/MJOLNIR/CTF)
#   pakchunk990-MJOLNIRFLAG_P, -FLAGB_P, -STAND_P, -MOTL_P
#                                    the red and blue CTF flags, their stand,
#                                    and the object type list that adds them
#                                    (entries 18 and 20; build_ctf_flag.sh),
#                                    and the pickups a random item spot draws
#                                    (entries 21-32). Release this pack
#                                    before, or with, the mods release whose
#                                    ctf.mglo creates type 20, and before
#                                    the maps with random item groups (the
#                                    loader declares a group's types in the
#                                    variant; the shared variants declare
#                                    none of 21-32): the simulation wipes a
#                                    variant naming a type the installed
#                                    list lacks
#   pakchunk994-MJOLNIRSPAWN_P, 993-MJOLNIRTELES_P, 992-MJOLNIRTELER_P,
#   991-MJOLNIRTELE2_P               spawn point and teleporter scenery
#                                    (build_spawn_point.sh)
#   pakchunk990-MJOLNIRSPARTAN_P     the Spartan model with its body material on
#                                    the body damage section (it ships on the
#                                    head section, so every bullet hit was a
#                                    headshot: docs/playtest_2026-10-03.md, 6)
#   pakchunk980-MJOLNIRFORGEUI-Windows  the Forge HUD, WBP_MJOLNIRForge and its
#                                    glyphs (build_mjolnir_ui.py, same cook,
#                                    chunk 980); MJOLNIRForge shows its text
#                                    panel without it
#   pakchunk990-MJOLNIRFORGEMON_P    Forge's monitor: the editor model on one
#                                    skeleton, so the simulation can create
#                                    it (docs/re/forge_engine.md). MJOLNIRLobby
#                                    offers FORGE only with this installed
#   pakchunk990-MJOLNIRFLUX_P        Fluid Flux's infinite sea with fixed bounds
#                                    tall enough for a sea far from Z 0 (rebuild
#                                    after every game update: byte offsets)
#   pakchunk985-MJOLNIRMENU_P        the main menu with its own MULTIPLAYER
#                                    button, which opens the lobby in chunk 984
#                                    (`mjolnir ue menu-button`; rebuild after
#                                    every game update: it replaces the menu)
#
# Every map converted into the same Unreal project also cooks into chunk 988
# when it predates per-map chunks (/Game/MJOLNIR/Levels); a map with a code of
# its own (/Game/MJOLNIR/Maps/<CODE>) cooks into its own chunk and stays out
# of this pack.
set -euo pipefail
maps="$1"
out="$2"
here="$(cd "$(dirname "$0")" && pwd)"
repo="$(cd "$here/../.." && pwd)"
mjolnir="${MJOLNIR:-$repo/target/release/mjolnir}"
examples="${MJOLNIR_EXAMPLES:-$repo/target/release/examples}"
exporter="${HALO2UE_EXPORT:-$HOME/prj/HalcyonRing/tools/halo2ue/exporter/target/release/halo2ue-export}"
ue="$repo/tools/ue"
: "${HCE_PAKS:?set HCE_PAKS to Meteorite/Content/Paks in the game install}"
mkdir -p "$out"

echo "== 1/5 the CTF flag model and textures"
staging="$out/flag_staging"
[ -d "$staging/models" ] || "$exporter" --map "$maps/bloodgulch.map" --out "$staging" --no-collision > "$out/flag_staging.log"
python "$here/ce_flag_textures.py" "$staging" "$out/ctf_textures"
# The flag's cloth (MJOLNIRLevelLoader teams.lua CLOTH), from MCC's Halo CE
# maps (the flag tag's bitmaps are not the model's, so halo2ue does not stage
# them); cooked under /Game/MJOLNIR/H2, so into chunk 981.
mcc_h1="${MJ_MCC_HALO1_MAPS:-C:/Program Files (x86)/Steam/steamapps/common/Halo The Master Chief Collection/halo1/maps}"
python "$here/ce_flag_cloth.py" "$mcc_h1" "$out/cloth_textures"

echo "== 2/5 the event sounds"
python "$here/ce_sounds.py" --events "$maps/sounds.map" "$out/events"

echo "== 3/5 masters, flag textures and event sounds (chunk 988), the UI and the podium (chunk 984)"
run() { powershell -NoProfile -ExecutionPolicy Bypass -File "$(cygpath -w "$ue/editor_cmd.ps1")" -Script "$1" | grep -E "editor exit|MJOLNIR"; }
# M_CE_Plasma's noise: MCC's plasma shield noise volume as an atlas.
python "$here/mcc_tags.py" --plasma-noise "$out/T_CE_PlasmaNoise.png"
MJ_PLASMA_NOISE="$(cygpath -w "$out/T_CE_PlasmaNoise.png")" run Scripts/build_ce_materials.py
MSYS2_ENV_CONV_EXCL="MJ_CE_TEXTURE_ROOT" MJ_CE_TEXTURES="$(cygpath -w "$out/ctf_textures")" \
  MJ_CE_TEXTURE_ROOT="/Game/MJOLNIR/CE/CTF" run Scripts/build_ce_textures.py
MSYS2_ENV_CONV_EXCL="MJ_CE_TEXTURE_ROOT" MJ_CE_TEXTURES="$(cygpath -w "$out/cloth_textures")" \
  MJ_CE_TEXTURE_ROOT="/Game/MJOLNIR/H2" run Scripts/build_ce_textures.py
MSYS2_ENV_CONV_EXCL="MJ_CE_SOUND_ROOT" MJ_CE_SOUNDS="$(cygpath -w "$out/events")" \
  MJ_CE_SOUND_ROOT="/Game/MJOLNIR/Sounds/Events" run Scripts/build_ce_sounds.py
# The podium first: the UI's label takes in what it finds under its folder.
run Scripts/build_podium_stage.py
run Scripts/build_mjolnir_ui.py
run Scripts/build_h2_materials.py
run Scripts/build_koth_materials.py
run Scripts/build_flag_cloth.py
powershell -NoProfile -ExecutionPolicy Bypass -File "$(cygpath -w "$ue/cook.ps1")"
staged="$repo/unreal/MJOLNIRMaterials/Saved/StagedBuilds/Windows/Meteorite/Content/Paks"
for e in utoc ucas; do
  cp -f "$staged/pakchunk988-Windows.$e" "$out/pakchunk988-MJOLNIRMAT-Windows.$e"
  cp -f "$staged/pakchunk984-Windows.$e" "$out/pakchunk984-MJOLNIRUI-Windows.$e"
  cp -f "$staged/pakchunk981-Windows.$e" "$out/pakchunk981-MJOLNIRH2-Windows.$e"
  cp -f "$staged/pakchunk980-Windows.$e" "$out/pakchunk980-MJOLNIRFORGEUI-Windows.$e"
  cp -f "$staged/pakchunk966-Windows.$e" "$out/pakchunk966-MJOLNIRKOTH-Windows.$e"
done

echo "== 4/5 the flag mesh"
# CE's flag model, rewritten into a package of our own (docs/ue_mesh_write.md).
# The loader attaches it to each flag actor at the transform mesh_rewrite
# prints (gen_ce_level.py FLAG_MESH).
material=/Game/MJOLNIR/CE/M_CE_EnvironmentMaskedTwoSided
mkdir -p "$out/mesh"
python "$here/ce_flag_pole.py" "$staging/models/weapons_flag_flag__weap.gltf" "$out/mesh/flag.gltf"
(cd "$repo" && MSYS2_ARG_CONV_EXCL="/Game;s_" "$examples/mesh_rewrite" "$HCE_PAKS" basicshapes/cylinder \
  "$out/mesh/flag.gltf" "$out/mesh/SM_CE_Flag.uasset" --offset 0,0,0 \
  --rename /Game/MJOLNIR/CTF/SM_CE_Flag \
  --material "s_blade=$material=flag_blade|*" --material "s_metal=$material=flag_brightmetal" \
  --material "s_handle=$material=flag_handle") | grep -E "SPAWN|MATCHES"
MSYS2_ARG_CONV_EXCL="/Game" "$examples/package_add" "$HCE_PAKS" "$(cygpath -m "$out")" \
  --name pakchunk990-MJOLNIRCTFMESH_P \
  --package "/Game/MJOLNIR/CTF/SM_CE_Flag=$(cygpath -m "$out/mesh/SM_CE_Flag.uasset")" | tail -1
# CE's health pack, which the loader puts on the pack's actor the same way
# (gen_ce_level.py HEALTH_PACK_MESH).
(cd "$repo" && MSYS2_ARG_CONV_EXCL="/Game;s_" "$examples/mesh_rewrite" "$HCE_PAKS" basicshapes/cylinder \
  "$staging/models/powerups_health_pack__eqip.gltf" "$out/mesh/SM_CE_HealthPack.uasset" --offset 0,0,0 \
  --rename /Game/MJOLNIR/CE/Powerups/SM_CE_HealthPack \
  --material "s_pack=$material=healthpack|*") | grep -E "SPAWN|MATCHES"
MSYS2_ARG_CONV_EXCL="/Game" "$examples/package_add" "$HCE_PAKS" "$(cygpath -m "$out")" \
  --name pakchunk990-MJOLNIRHPMESH_P \
  --package "/Game/MJOLNIR/CE/Powerups/SM_CE_HealthPack=$(cygpath -m "$out/mesh/SM_CE_HealthPack.uasset")" | tail -1

echo "== 5/5 the multiplayer scenery, the CTF tags, the Spartan's damage sections and the main menu's MULTIPLAYER button"
MJOLNIR="$mjolnir" "$here/build_spawn_point.sh" "$out" > "$out/spawn_point.log"
MJOLNIR="$mjolnir" "$here/build_ctf_flag.sh" "$out" > "$out/ctf_flag.log"
# A weapon of the game's multiplayer list whose own tag does not respawn it
# on pickup (the battle rifle ships as an "ordinary" object) takes the
# settings every other weapon has: pakchunk990-MJOLNIRWRESPAWN-<type>_P.
MJOLNIR="$mjolnir" python "$here/build_weapon_respawn.py" "$out" > "$out/weapon_respawn.log"
# Weapon tuning (defs/tuning/weapons.json): pakchunk990-MJOLNIRTUNE-<name>_P,
# overrides of the game's own tags. Stops when a game update changed one.
MJOLNIR="$mjolnir" python "$here/build_weapon_tuning.py" "$out" > "$out/weapon_tuning.log"
# The shipped Spartan model puts both its materials, body and head, on damage
# section 1 ("head", headshot-able), so a bullet anywhere on a Spartan was a
# headshot: a sniper round to the leg killed a shielded Spartan. The Elite's
# body material is on section 0 ("body"); the Spartan's goes there too.
"$mjolnir" pack --group model --tag Spartans/spartans-model \
  --set 'model materials[0].damage section=#0' \
  --out-dir "$(cygpath -m "$out")" --name pakchunk990-MJOLNIRSPARTAN_P > "$out/spartan_model.log"
# Forge's monitor (multiplayer_globals' editor biped) ships with a model that
# pairs its own 4-node skeleton with the campaign monitor's 5-node animation,
# collision and physics. Those three references never resolve, so the
# simulation cannot create the biped and no player can enter Forge. On the
# campaign monitor's skeleton all four agree (verified in game 2026-10-24).
"$mjolnir" pack --group model --tag monitor/monitor_editor-model \
  --set 'skeleton model=skel:objects\characters\monitor\monitor' \
  --out-dir "$(cygpath -m "$out")" --name pakchunk990-MJOLNIRFORGEMON_P > "$out/forge_monitor.log"
# CU5 redesigned WBP_MainMenu (adding Firefight, Theater, Profile, and the
# shader-preloading progress bar while removing RemixButton), so CU4's
# pakchunk985-MJOLNIRMENU_P breaks the CU5 main menu. On CU5+, MJOLNIRLobby
# injects MULTIPLAYER and MJOLNIR THEATER dynamically with shader-lock parity.
if [ ! -f "$HCE_PAKS/pakchunk600-Windows.ucas" ]; then
  "$mjolnir" ue menu-button --out-dir "$(cygpath -m "$out")" | tail -1
else
  echo "skipping pakchunk985-MJOLNIRMENU_P on CU5+ (MJOLNIRLobby injects menu buttons dynamically)"
fi
# Fluid Flux's infinite sea (NS_InfiniteSurfaceMesh) has fixed bounds only
# 50 m tall round Z 0 (the system's; its far emitter's are 100 m), made for a
# sea at Z 0 like B30's. Yoyorast's is at -256 m: with the top of the view
# level the whole box was above the frustum, the sea primitive was culled and
# the sea vanished (looking down ~27 degrees at FOV 85, 2026-10-16). 10 km
# tall. Byte offsets in the CU4 package; `ue patch` checks the old bytes, so a
# game update that moves them fails here.
# Each FBox: min xyz, max xyz (f64), IsValid.
MSYS2_ARG_CONV_EXCL="/Game" "$mjolnir" ue patch \
  --package /Game/FluidFlux/Surface/Meshes/Niagara/NS_InfiniteSurfaceMesh \
  --edit "58425:0000000080842ec10000000080842ec1000000000088b3c00000000080842e410000000080842e41000000000088b34001:0000000080842ec10000000080842ec10000000080842ec10000000080842e410000000080842e410000000080842e4101" \
  --edit "20966:00000000e0c840c100000000e0c840c1000000000088c3c000000000e0c8404100000000e0c84041000000000088c34001:00000000e0c840c100000000e0c840c10000000080842ec100000000e0c8404100000000e0c840410000000080842e4101" \
  --out-dir "$(cygpath -m "$out")" --name pakchunk990-MJOLNIRFLUX_P | tail -1
rm -f "${out:?}"/*.pak
ls "$out"/*.utoc
echo "done: $out"
echo "package it: mjolnir map runtime $out --version <x.y.z> --sign"
