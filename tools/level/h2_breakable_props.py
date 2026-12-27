#!/usr/bin/env python3
"""The props a Halo 2 map's tags let players destroy, as physics objects of
the simulation's own, for a fresh conversion (tools/level/convert_ce_map.sh).

    python tools/level/h2_breakable_props.py plan <staging> <props dir> --code <CODE> [--jointed]
    python tools/level/h2_breakable_props.py tags <props dir> <machines dir> --code <CODE> --paks <Paks>
        [--cli mjolnir.exe]

A prop is one when its tags say Halo 2 moves it and kills it:

- a crate (`bloc`) whose physics model has one rigid body and no
  constraints (the staging's `h2_physics`, written only for a body that is
  neither keyframed nor fixed: crate::h2::props);
- whose model's damage info has vitality and an instant response that kills
  or destroys it with an effect (`h2_damage`, flags & 0x81).

Lockout's power modules, the fusion coils of Ivory Tower, Foundation,
Headlong, Tombstone and Waterworks, Colossus's full gas containers,
Containment's expelled cores, Midship's batteries, and the pallets, benches
and barrels that break without a blast. A crate Halo 2 moves but never kills
stays in the static mesh and collision unless --retain-props names the
previous remaster level where it could already move.

A private cooked conversion can also opt in to --jointed (H2_JOINTS=1).
Only a staged hinge with a damage response qualifies. Each assembly becomes
a crate with its own collision model, skeleton and synchronized actor.
A bridge and its supports move on their original nodes after the joint
releases. Their static copies leave the level by placement index.

`plan` runs before the collision merge. It copies each prop type's model out
of the staging (its materials named as the merged scene's object-lit slots,
`__lmobj`, as h2_physics_props.py does) and writes:

- plan.json: the types (size, mass, vitality, whether the death has a
  blast, Halo 2's death effect and sounds) and every placement's index;
- collision.json: those indices as merge_ce_collision.py's `--extra
  skip_entries`, so the static collision leaves them out.

`tags` writes the three crate tags and any local damage effect into the
conversion's `machines` folder as `pakchunk986-MJOLNIRMACH-<CODE>-PROP-...`,
the name the install, machine_containers.py and `mjolnir map pack` already
carry, and physics_props.json for gen_ce_level.py --physics-props: the crate
tag, the crate actor class, the prop's mesh and its death look.

convert_ce_map.sh takes the props out of the merged meshes
(remove_placed_props.py) once the material spec has their slots, and builds
each type's mesh into the map's mesh container.
"""
import argparse
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
from h2_retained_props import crate_tag, previous_crates, retained, verify_positions  # noqa: E402
from h2_sound_events import prop_waves, resolve_sound_entry  # noqa: E402,F401
from physics_prop_tags import blast_args, prop_parts  # noqa: E402
from h2_physics_props import CRATE_ACTOR, DEATH_FX, WU, camel, gltf_bounds  # noqa: E402

REPO = os.path.abspath(os.path.join(HERE, "..", ".."))


def death_response(entry):
    """Halo 2's response that kills or destroys the prop, or None: the
    model's damage info needs vitality, and an instant response with flags
    & 0x81 and an effect."""
    dmg = entry.get("h2_damage") or {}
    if not dmg.get("vitality"):
        return None
    return next((r for r in dmg.get("responses") or [] if r.get("flags", 0) & 0x81 and r.get("effect")), None)


def breakable(entry):
    """Whether the placement is a prop Halo moves and players can destroy."""
    ph = entry.get("h2_physics")
    if entry.get("tag_class") not in ("bloc", "scen") or not ph or not entry.get("model"):
        return False
    if ph.get("bodies", 1) != 1 or ph.get("constraints", 0):
        return False
    return death_response(entry) is not None


def leaf_of(asset):
    return asset.replace("/", "\\").split("\\")[-1]


def plan(staging, out, code, *, retain_props=None, removed_props=None, delta=(0, 0, 0), jointed=False):
    placement = json.loads((Path(staging) / "placement.json").read_bytes())
    if removed_props and not retain_props:
        sys.exit("--removed-props needs --retain-props")
    previous = previous_crates(staging, retain_props, code) if retain_props else []
    keep = retained(placement["entries"], code, previous, delta) if previous else set()
    types, skip = {}, []
    for n, e in enumerate(placement["entries"]):
        rig = e.get("h2_jointed") if jointed else None
        if not rig and not breakable(e) and n not in keep:
            continue
        skip.append(n)
        t = types.get(e["asset"])
        if t:
            if t.get("jointed") != rig or (rig and t["model"] != e["model"]):
                sys.exit(f"inconsistent jointed prop model for {e['asset']}")
            if previous and placement["entries"][t["placements"][0]]["model"] != e["model"]:
                sys.exit(f"multiple meshes for retained crate {e['asset']}")
            t["placements"].append(n)
            continue
        leaf = leaf_of(e["asset"])
        if rig:
            from h2_jointed import plan_type
            types[e["asset"]] = plan_type(staging, out, code, e, n, leaf)
            continue
        os.makedirs(out, exist_ok=True)
        g = json.loads((Path(staging) / e["model"]).read_bytes())
        for mat in g.get("materials", []):
            if not mat["name"].endswith("__lmobj"):
                mat["name"] += "__lmobj"
        for b in g["buffers"]:
            shutil.copyfile(os.path.join(staging, os.path.dirname(e["model"]), b["uri"]),
                            os.path.join(out, leaf + ".bin"))
            b["uri"] = leaf + ".bin"
        gpath = os.path.join(out, leaf + ".gltf")
        Path(gpath).write_text(json.dumps(g), encoding="utf-8")
        lo, hi = gltf_bounds(gpath)
        # glTF (x, y up, -z) metres -> Halo world units.
        hx = max(abs(lo[0]), abs(hi[0])) / WU
        hy = max(abs(lo[2]), abs(hi[2])) / WU
        death = death_response(e) or {}
        types[e["asset"]] = {
            "asset": e["asset"], "leaf": leaf, "gltf": gpath.replace("\\", "/"),
            "mesh": f"SM_{code}_{camel(leaf)}",
            # A round prop (a coil) rides the shipped cylinder, a square one the cube.
            "donor": "basicshapes/cylinder" if abs(hx - hy) < 0.05 * max(hx, hy) else "basicshapes/cube",
            "half": [round(max(hx, 0.03), 4), round(max(hy, 0.03), 4)],
            "height": round(max(hi[1] / WU, 0.05), 4), "bottom": round(min(0.0, lo[1] / WU), 4),
            "mass_scale": round(min(3.0, max(0.05, e["h2_physics"]["mass"] / 900.0)), 3),
            "vitality": e["h2_damage"]["vitality"] if death else None,
            # A damage effect on the death is Halo 2's blast (the fusion
            # coil's explosion): without one the prop just breaks (a pallet).
            "blast": bool(death.get("damage_effect")),
            "death": {k: death.get(k) for k in ("effect", "damage_effect", "decals", "sounds")},
            "placements": [n],
        }
        if death.get("blast") is not None:
            types[e["asset"]]["death"]["blast"] = death["blast"]
    if jointed and not any(t.get("jointed") for t in types.values()):
        sys.exit("No staged damage-released joints. Check that the cache was freshly staged with joint support.")
    if jointed:
        from h2_hinge_clearance import contact_bevel
        for t in types.values():
            if t.get("jointed"):
                entries = [placement["entries"][n] for n in t["placements"]]
                cut = contact_bevel(staging, t["jointed"], entries)
                if cut:
                    t["hinge_clearance"] = cut
    if previous:
        verify_positions(previous, types.values(), placement["entries"], code, removed_props, delta)
    doc = {"types": sorted(types.values(), key=lambda t: t["leaf"]), "skip_entries": skip}
    os.makedirs(out, exist_ok=True)
    (Path(out) / "plan.json").write_text(json.dumps(doc, indent=1), encoding="utf-8")
    collision = {"skip_entries": skip, "triangles": [], "materials": []}
    (Path(out) / "collision.json").write_text(json.dumps(collision), encoding="utf-8")
    for t in doc["types"]:
        if t.get("jointed"):
            print(f"  {t['leaf']}: {len(t['placements'])} jointed placement(s), {len(t['meshes'])} meshes")
            continue
        if t["vitality"] is None:
            print(f"  {t['leaf']}: {len(t['placements'])} retained movable placement(s)")
            continue
        print(f"  {t['leaf']}: {len(t['placements'])} placement(s), vitality {t['vitality']:g}, "
              f"{'blast' if t['blast'] else 'breaks'}")
    print(f"{code}: {len(doc['types'])} breakable prop type(s) over {len(skip)} placement(s) -> {out}")
    return doc


def tag_base(code, leaf):
    """The containers' base name: a map's own tag (machine_containers.py
    reads `-MJOLNIRMACH-<CODE>-` as one); a build name holds letters, digits
    and dashes only."""
    return f"pakchunk986-MJOLNIRMACH-{code}-PROP-{leaf.replace('_', '-')}"


def tags(props, machines, code, paks, cli, staging_sounds=None):
    doc = json.loads((Path(props) / "plan.json").read_bytes())
    manifest = {}
    if staging_sounds and os.path.exists(os.path.join(staging_sounds, "sounds.json")):
        with open(os.path.join(staging_sounds, "sounds.json"), encoding="utf-8") as src:
            manifest = json.load(src)
    os.makedirs(machines, exist_ok=True)
    specs = []
    for t in doc["types"]:
        tag = crate_tag(code, t["leaf"])
        base = tag_base(code, t["leaf"])
        if t.get("jointed"):
            from h2_jointed import build_tags
            specs.append(build_tags(t, tag, base, code, machines, paks, cli))
            continue
        # The crate's origin is the prop's foot, its shape standing on it, as
        # a fusion coil's is. What bullets hit is crate_space_a's collision
        # model, which stands 0.72 wu up from the crate's origin: from a power
        # module's middle (Lockout's origin) it covered the module's top half
        # and the air above it, from its foot most of the module.
        # gen_ce_level.py lowers the crate by `foot` and raises the drawn
        # prop by as much.
        # A retained remaster crate has no death response. Keep its original
        # model origin and shape, including the part below the origin.
        foot = t["bottom"] if t["vitality"] else 0.0
        bottom = "0" if t["vitality"] else f"{t['bottom']:.4f}"
        args = [sys.executable, os.path.join(HERE, "physics_prop_tags.py"), "--paks", paks, "--out", machines,
                "--tag", tag, "--half", ",".join(f"{v:.4f}" for v in t["half"]),
                "--height", f"{t['height'] - foot:.4f}", "--bottom", bottom,
                "--blueprint", CRATE_ACTOR, "--mass-scale", str(t["mass_scale"]),
                "--name", base, "--cli", cli]
        if t["vitality"]:
            args.extend(["--explode" if t["blast"] else "--die", str(t["vitality"])])
            args += blast_args(t["death"])
        r = subprocess.run(args, capture_output=True, text=True, env=dict(os.environ, MSYS2_ARG_CONV_EXCL="*"))
        if r.returncode:
            sys.exit(f"physics_prop_tags.py failed for {t['leaf']}:\n{r.stdout[-2000:]}\n{r.stderr[-2000:]}")
        print("  " + r.stdout.strip().splitlines()[-1])
        mesh = f"/Game/MJOLNIR/Maps/{code}/{t['mesh']}"
        spec = {"asset": t["asset"], "crate": tag, "actor_class": f"{CRATE_ACTOR}.{CRATE_ACTOR.rsplit('/', 1)[-1]}_C",
                "mesh": f"{mesh}.{t['mesh']}", "placements": t["placements"], "foot": foot,
                "tags": [f"{base}-{p}_P" for p in prop_parts(t["death"])]}
        if t["vitality"] is None:
            specs.append(spec)
            continue
        # Halo 2's own death sounds (staged as one-shots, imported with the
        # map's sounds under /Game/MJOLNIR/Maps/<CODE>/Sounds); a blast also
        # plays our explosion, fire and scorch (props.lua), a break the
        # sounds alone.
        fx = json.loads(json.dumps(DEATH_FX)) if t["blast"] else {}
        waves = prop_waves(manifest, t["death"].get("sounds") or [], code)
        if waves:
            fx["waves"] = waves
        if fx:
            spec["death_fx"] = fx
        spec["h2_death"] = t["death"]
        specs.append(spec)
    (Path(props) / "physics_props.json").write_text(json.dumps(specs, indent=1), encoding="utf-8")
    print(f"{code}: crate tags for {len(specs)} prop type(s) in {machines}")


def main():
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    sub = ap.add_subparsers(dest="cmd", required=True)
    p = sub.add_parser("plan")
    p.add_argument("staging")
    p.add_argument("props")
    p.add_argument("--code", required=True)
    p.add_argument("--jointed", action="store_true", help="build damage-released hinges for a private play test")
    p.add_argument("--retain-props", help="previous remaster level.json with movable crates to keep")
    p.add_argument("--removed-props", help="exact previous crate records approved for removal, in order")
    p.add_argument("--delta", type=float, nargs=3, default=(0, 0, 0))
    sub.add_parser("meshes", help="list prop mesh build jobs").add_argument("plan")
    t = sub.add_parser("tags")
    t.add_argument("props")
    t.add_argument("machines")
    t.add_argument("--code", required=True)
    t.add_argument("--paks", required=True)
    t.add_argument("--sounds", help="the staging's sounds_out (its sounds.json): the props' death sounds")
    t.add_argument("--cli", default=os.path.join(REPO, "target", "release", "mjolnir.exe"))
    a = ap.parse_args()
    if a.cmd == "meshes":
        with open(a.plan, encoding="utf-8") as fh:
            for t in json.load(fh)["types"]:
                prefix = "joint:" if t.get("jointed") else ""
                for p in t.get("meshes", [t]):
                    print(f"{prefix}{p['gltf']}={p['donor']}={p['mesh']}")
    elif a.cmd == "plan":
        plan(a.staging, a.props, a.code, retain_props=a.retain_props, removed_props=a.removed_props,
             delta=a.delta, jointed=a.jointed)
    else:
        tags(a.props, a.machines, a.code, a.paks, a.cli, a.sounds)


if __name__ == "__main__":
    main()
