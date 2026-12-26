"""Pack the upgraded (remastered) maps as hub map releases, the next version
of each map's existing hub listing.

    python tools/level/pack_remastered.py BGL DTI ... --version 2.0.0 --runtime ^1.8.0 [--sign]

For each map in tools/level/ce_upgrade_maps.json, a staging folder
<out>/<CODE>/ is filled and handed to `mjolnir map pack`:

  - from the installed hub release (the launcher's cache, by hub_state.json):
    the map cook (textures and any map-owned shaders), the scenery
    meshes (986) unless the upgrade built its own, registration.json, and
    for an indoor map (no landscape) its map container (997);
  - from the upgrade's work folder (upgrade_ce_map.py): the map container
    (pakchunk997-MJOLNIRMAP), the map's own tag containers
    (machine_containers.py: machines, their actors, movable props; the tags
    in machines/), its `extra_containers` and `vehicle_sounds` (a CE map's
    scripted devices, a custom vehicle), the landscape world's container renamed
    pakchunk<N>-MJOLNIRLAND-<CODE>_P (`map pack` takes the map's own
    containers by that suffix; the launcher keeps the chunk number of a
    container with a shader library, which this one has), the level file,
    foliage.bin and decals/.

That is exactly what the install stage puts in the game, so the pack plays
as the tested install does. The shared parts (the trial masters, chunk 983,
and the water masters, 982) are not a map's: they go in the runtime pack,
which --runtime makes the maps need. Writes <out>/packs/<slug>-<version>.mjolnir.

A pack that has none of something the release it replaces has is refused and
removed (release_loss.py: a game type, a lane of the bake, machines, a
labelled kind of object, a custom vehicle, a `map/` file, a family of
containers). The release it replaces is the one installed from the hub, or
--against a pack file when the installed one is itself the faulty one.
--allow-loss names what is meant to go.
"""
import argparse
import glob
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
from machine_containers import extra_containers, extra_pack_path, map_tag_containers, pack_path  # noqa: E402
from owned_map_cook import verified_owned_cook  # noqa: E402
from cooked_map_container import cooked_map_container  # noqa: E402
import release_loss  # noqa: E402
import runtime_needs  # noqa: E402
REPO = os.path.abspath(os.path.join(HERE, "..", ".."))
CONFIG = os.path.join(HERE, "ce_upgrade_maps.json")
LAUNCHER = os.path.join(os.environ.get("APPDATA", ""), "com.devnull9090.mjolnir-launcher")
CLI = os.path.join(REPO, "target", "release", "mjolnir.exe")


def installed(slug):
    state = json.load(open(os.path.join(LAUNCHER, "hub_state.json"), encoding="utf-8"))
    inst = next((m for m in state.get("installed", []) if m["slug"] == slug), None)
    if not inst:
        sys.exit(f"{slug} is not installed from the hub: its cooked textures come from the hub release")
    return inst, os.path.join(LAUNCHER, "hub-cache", inst["release_id"])


def copy_pair(src_stem, dst_dir, dst_stem=None):
    for ext in ("utoc", "ucas"):
        src = f"{src_stem}.{ext}"
        if not os.path.exists(src):
            sys.exit(f"missing {src}")
        shutil.copyfile(src, os.path.join(dst_dir, f"{dst_stem or os.path.basename(src_stem)}.{ext}"))


def map_cook_source(code, m, work, cache):
    """Only use a refreshed cook with the conversion's shader-library number."""
    legacy = f"pakchunk985-MJOLNIRCOOK-{code}_P"
    conv = cooked_map_container(m["conversion"], code) if m.get("conversion") else None
    fresh = os.path.join(work, conv.name if conv else legacy)
    if os.path.isfile(fresh + ".utoc"):
        return fresh
    if conv and (m.get("conversion_containers") or conv.name != legacy):
        return str(conv)
    return os.path.join(cache, legacy)


def stage_h2_decals(code, m, level, dst):
    """Keep the loose PNGs alongside a fresh remaster's cooked decal materials."""
    if not m.get("retain_conversion_packages") or level.get("game") != "halo2":
        return
    from ce_material_spec import asset_name
    from h2_remaster import read

    staging = Path(m["conversion"]) / "staging"
    placements = read(staging / "placement.json").get("decals") or []
    # gen_ce_level numbers decals by placement, even when some are skipped.
    # Never interpret the display material's package path as a file path.
    names = {f"h2_decal_{i}": row.get("texture") for i, row in enumerate(placements)}
    roots = (f"/Game/MJOLNIR/Maps/{code}/Textures", f"/Game/MJOLNIR/Landscape/{m['landscape']}/Up")
    wanted = set()
    for item in level.get("decor") or []:
        if not isinstance(item, dict) or item.get("id") not in names:
            continue
        name = names[item["id"]]
        if not isinstance(name, str) or not re.fullmatch(r"[A-Za-z0-9_]+\.png", name):
            raise SystemExit(f"{code}: invalid decal texture {name!r}")
        asset = asset_name("T_", Path(name).stem)
        expected = {f"{root}/{asset}.{asset}" for root in roots}
        if not any(value in expected for mat in item.get("materials") or []
                   for value in (mat.get("textures") or {}).values()):
            raise SystemExit(f"{code}: {item['id']} does not use its staged texture {name}")
        wanted.add(name)
    for name in sorted(wanted):
        source = staging / "textures" / name
        if not source.is_file() or source.resolve() != source:
            raise SystemExit(f"{code}: missing or linked decal texture {source}")
        target = Path(dst) / "decals" / name
        target.parent.mkdir(exist_ok=True)
        shutil.copyfile(source, target)


def stage(code, m, work, out):
    inst, cache = installed(m["hub"])
    dst = os.path.join(out, code)
    # A fresh folder each run: a stale container would be packed too. The
    # path is built from the map code, checked against the config above.
    if os.path.isdir(dst):
        for f in os.listdir(dst):
            p = os.path.join(dst, f)
            shutil.rmtree(p) if os.path.isdir(p) else os.remove(p)
    os.makedirs(dst, exist_ok=True)
    w = os.path.join(work, code)

    # The map's cook as the upgrade refreshed it (upgrade_ce_map.py
    # refresh_map_cook: textures imported after the conversion, a gate's),
    # else the hub copy's.
    # A map with its own cook (`map_mesh_chunk`: Tide's Breath) ships the
    # verified owned cook, as the install stage installs it.
    if m.get("map_mesh_chunk"):
        copy_pair(str(verified_owned_cook(code, m, w)), dst)
    else:
        copy_pair(map_cook_source(code, m, w, cache), dst)
    # The bake's native clones of the rocks' materials (`native_rock_materials`).
    if m.get("native_rock_materials"):
        copy_pair(os.path.join(w, "bake", f"pakchunk970-MJOLNIRROCK-{code}_P"), dst)
    # The meshes the install stage installs: the config's, else with
    # `conversion_containers` or an owned cook the conversion's own (a map
    # converted again since its hub copy names meshes that copy lacks:
    # Containment 2.0.0 shipped the classic copy's container, without its
    # gate parts, 2026-11-18), else the hub copy's.
    if m.get("mesh_container"):
        copy_pair(m["mesh_container"], dst)
    elif m.get("conversion_containers") or m.get("map_mesh_chunk"):
        copy_pair(os.path.join(m["conversion"], f"pakchunk986-MJOLNIRMESH-{code}_P"), dst)
    else:
        copy_pair(os.path.join(cache, f"pakchunk986-MJOLNIRMESH-{code}_P"), dst)
    if m.get("indoor"):
        # An indoor map (upgrade_ce_map.py `indoor`: Rat Race) keeps the hub
        # release's map container and has no landscape; only its level file
        # changes.
        copy_pair(os.path.join(cache, f"pakchunk997-MJOLNIRMAP-{code}_P"), dst)
    else:
        copy_pair(os.path.join(w, "bake", f"pakchunk997-MJOLNIRMAP-{code}_P"), dst)
        copy_pair(os.path.join(w, "bake", f"pakchunk{m['chunk']}-MJOLNIRLAND-Windows"), dst,
                  f"pakchunk{m['chunk']}-MJOLNIRLAND-{code}_P")
    # The map's own tags (its machines, their actors, its movable props), as
    # the install stage installs them (machine_containers.py). `map pack`
    # takes the tag containers from machines/.
    for base, name in map_tag_containers(code, m, m["conversion"]):
        rel = pack_path(name)
        os.makedirs(os.path.join(dst, os.path.dirname(rel)), exist_ok=True)
        copy_pair(base, os.path.join(dst, os.path.dirname(rel)), os.path.basename(rel))
    # `extra_containers`: what neither the conversion nor the bake makes (a
    # CE map's scripted devices, a custom vehicle), under their own names and
    # chunk numbers; and the file a custom vehicle plays and lights by.
    staged = {os.path.basename(f)[len("pakchunk"):].split("-", 1)[-1][:-len("_P.utoc")]
              for f in glob.glob(os.path.join(dst, "**", "pakchunk*.utoc"), recursive=True)}
    for base, _ in extra_containers(m, code, REPO, staged):
        rel = extra_pack_path(base, code)
        os.makedirs(os.path.join(dst, os.path.dirname(rel)), exist_ok=True)
        copy_pair(base, os.path.join(dst, os.path.dirname(rel)), os.path.basename(rel))
    if m.get("vehicle_sounds"):
        if not os.path.isfile(m["vehicle_sounds"]):
            sys.exit(f"{code}: vehicle_sounds: no {m['vehicle_sounds']}")
        shutil.copyfile(m["vehicle_sounds"], os.path.join(dst, "vehicle_sounds.json"))
    shutil.copyfile(os.path.join(cache, "map", "registration.json"), os.path.join(dst, f"{code}.registration.json"))
    # The bots' squads as this bake placed them (`map pack` takes
    # <CODE>.bots.json); a map with no bake of its own (indoor) keeps the hub
    # copy's. Without it the map would ship with no bots.
    bots = os.path.join(w, "bake", f"{code}.bots.json")
    if not os.path.isfile(bots):
        bots = os.path.join(cache, "map", "bots.json")
    if os.path.isfile(bots):
        shutil.copyfile(bots, os.path.join(dst, f"{code}.bots.json"))
    elif m.get("bots", True):
        sys.exit(f"{code}: no bots.json in the bake or the hub copy")

    level = json.load(open(os.path.join(w, "level.json"), encoding="utf-8"))
    flux=level.get("flux") or {}
    for entry in flux.get("domains",[]):
        if entry.get("playback")!="baked" or not entry.get("state"):
            raise ValueError("Release map requires baked states for every terrain-backed Flux domain")
        from flux_heightfield import state_matches, verify_state_files
        if not state_matches(entry["state"],entry):raise ValueError("Stale terrain-backed Flux state")
        verify_state_files(w,entry["state"])
    shutil.copyfile(os.path.join(w, "level.json"), os.path.join(dst, f"{code.lower()}.level.json"))
    foliage = (level.get("foliage") or {}).get("file")
    if foliage:
        shutil.copyfile(os.path.join(w, foliage), os.path.join(dst, foliage))
    decals = os.path.join(w, "decals")
    if os.path.isdir(decals) and os.listdir(decals):
        shutil.copytree(decals, os.path.join(dst, "decals"))
    stage_h2_decals(code, m, level, dst)
    # A river's baked water (level.flux.state), beside the level file.
    # Only the files the level names, and state.json: a work folder keeps
    # other water bakes beside them (Battle Creek's height_wet and
    # velocity_depth_foam), which the hub refuses in a content release.
    state = (level.get("flux") or {}).get("state")
    if state:
        os.makedirs(os.path.join(dst, "flux_state"), exist_ok=True)
        wanted = {v for v in state.values() if isinstance(v, str) and v.startswith("flux_state/")}
        for rel in sorted(wanted | {"flux_state/state.json"}):
            src = os.path.join(w, rel)
            if not os.path.isfile(src):
                sys.exit(f"{code}: the level names {rel}, which the work folder lacks")
            shutil.copyfile(src, os.path.join(dst, rel))
    # A level with several Flux domains (Pelican Warfare) keeps each domain's state folder.
    elif any(x.get("state") for x in (level.get("flux") or {}).get("domains", [])):
        shutil.copytree(os.path.join(w, "flux_state"), os.path.join(dst, "flux_state"))
    return inst, dst


def replaced(cache, against):
    """The release a new pack replaces, as its member names and level file:
    the pack `against`, else the installed hub release in the launcher's
    cache, whose folder holds the containers and `map/` as the pack does."""
    if against:
        return release_loss.pack(against)
    names = []
    for root, _, files in os.walk(cache):
        rel = os.path.relpath(root, cache).replace(os.sep, "/")
        names += [f if rel == "." else f"{rel}/{f}" for f in files]
    with open(os.path.join(cache, "map", "level.json"), encoding="utf-8") as f:
        return names, json.load(f)


def refuse_losses(code, archive, old, allowed):
    """Stop, and remove the archive, when the pack has none of something
    the release it replaces has and --allow-loss does not name it."""
    missing = release_loss.lost(*old, *release_loss.pack(archive))
    meant = [line for line in missing if any(a in line for a in allowed)]
    for line in meant:
        print(f"  allowed to go: {line}")
    missing = [line for line in missing if line not in meant]
    if missing:
        os.remove(archive)
        sys.exit(f"{code}: the pack has none of these, which the release it replaces has:\n  "
                 + "\n  ".join(missing)
                 + "\nNothing was packed. Build them into the map, or name each with --allow-loss.")


def main():
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("maps", nargs="+")
    ap.add_argument("--version", required=True, help="the release version, above the hub's current one")
    ap.add_argument("--runtime", required=True, help="the runtime pack range these need (the one with 982/983)")
    ap.add_argument("--work", default="C:/haloce/ce_conversions/upgrade")
    ap.add_argument("--out", default="C:/haloce/ce_conversions/remastered")
    ap.add_argument("--sign", action="store_true", help="sign with this machine's device key")
    ap.add_argument("--summary", default="", help="the hub card line, for every map")
    ap.add_argument("--against", help="the pack this release replaces (one map), when the installed one is not it")
    ap.add_argument("--allow-loss", action="append", default=[], metavar="TEXT",
                    help="a loss that is meant: a refused line holding this text is let through (repeatable)")
    a = ap.parse_args()
    config = json.load(open(CONFIG, encoding="utf-8"))
    bad = [c for c in a.maps if c not in config]
    if bad:
        sys.exit(f"unknown: {bad}")
    if a.against and len(a.maps) != 1:
        sys.exit("--against takes one map")
    if not os.path.exists(CLI):
        sys.exit(f"build the CLI first: cargo build --release -p blam-cli ({CLI})")
    os.makedirs(os.path.join(a.out, "packs"), exist_ok=True)
    import h2_remaster
    for code in a.maps:
        m = h2_remaster.bind(code, config[code], a.work, packing=True)
        inst, dst = stage(code, m, a.work, a.out)
        # A level whose random item groups name object types a later runtime
        # added is not packed for an older one.
        with open(os.path.join(dst, f"{code.lower()}.level.json"), encoding="utf-8") as f:
            level = json.load(f)
            runtime_needs.check(level, a.runtime, code)
        old = replaced(os.path.join(LAUNCHER, "hub-cache", inst["release_id"]), a.against)
        archive = os.path.join(a.out, "packs", f"{m['hub']}-{a.version}.mjolnir")
        cmd = [CLI, "map", "pack", dst, "--code", code, "--version", a.version, "--slug", m["hub"],
               "--name", inst.get("name") or m["hub"], "--runtime", a.runtime, "--out", archive]
        # Only the original conversion has staging/manifest.json. Without
        # an explicit game the CLI would relist a Halo 2 remaster as Halo 1.
        if level.get("game") in ("halo1", "halo2", "halo3"):
            cmd += ["--game", level["game"]]
        if a.summary:
            cmd += ["--summary", a.summary]
        if a.sign:
            cmd.append("--sign")
        print(f"== {code}: {inst['version']} -> {a.version}", flush=True)
        r = subprocess.run(cmd, capture_output=True, text=True)
        print(r.stdout.strip())
        if r.returncode:
            sys.exit(f"{code}: map pack failed\n{r.stderr}")
        refuse_losses(code, archive, old, a.allow_loss)
        print(f"  {archive}: {os.path.getsize(archive) / 2 ** 20:.1f} MiB")


if __name__ == "__main__":
    main()
