#!/usr/bin/env python3
"""The props a Halo 2 map's tags let players destroy, as physics objects of
the simulation's own, for a fresh conversion (tools/level/convert_ce_map.sh).

    python tools/level/h2_breakable_props.py plan <staging> <props dir> --code <CODE>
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
stays in the static mesh and collision, as before.

`plan` runs before the collision merge. It copies each prop type's model out
of the staging (its materials named as the merged scene's object-lit slots,
`__lmobj`, as h2_physics_props.py does) and writes:

- plan.json: the types (size, mass, vitality, whether the death has a
  blast, Halo 2's death effect and sounds) and every placement's index;
- collision.json: those indices as merge_ce_collision.py's `--extra
  skip_entries`, so the static collision leaves them out.

`tags` writes three crate tags a type (physics_prop_tags.py) into the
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
import shutil
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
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


def plan(staging, out, code):
    placement = json.load(open(os.path.join(staging, "placement.json"), encoding="utf-8"))
    types, skip = {}, []
    for n, e in enumerate(placement["entries"]):
        if not breakable(e):
            continue
        skip.append(n)
        t = types.get(e["asset"])
        if t:
            t["placements"].append(n)
            continue
        leaf = leaf_of(e["asset"])
        os.makedirs(out, exist_ok=True)
        g = json.load(open(os.path.join(staging, e["model"]), encoding="utf-8"))
        for mat in g.get("materials", []):
            if not mat["name"].endswith("__lmobj"):
                mat["name"] += "__lmobj"
        for b in g["buffers"]:
            shutil.copyfile(os.path.join(staging, os.path.dirname(e["model"]), b["uri"]),
                            os.path.join(out, leaf + ".bin"))
            b["uri"] = leaf + ".bin"
        gpath = os.path.join(out, leaf + ".gltf")
        json.dump(g, open(gpath, "w", encoding="utf-8"))
        lo, hi = gltf_bounds(gpath)
        # glTF (x, y up, -z) metres -> Halo world units.
        hx = max(abs(lo[0]), abs(hi[0])) / WU
        hy = max(abs(lo[2]), abs(hi[2])) / WU
        death = death_response(e)
        types[e["asset"]] = {
            "asset": e["asset"], "leaf": leaf, "gltf": gpath.replace("\\", "/"),
            "mesh": f"SM_{code}_{camel(leaf)}",
            # A round prop (a coil) rides the shipped cylinder, a square one the cube.
            "donor": "basicshapes/cylinder" if abs(hx - hy) < 0.05 * max(hx, hy) else "basicshapes/cube",
            "half": [round(max(hx, 0.03), 4), round(max(hy, 0.03), 4)],
            "height": round(max(hi[1] / WU, 0.05), 4), "bottom": round(min(0.0, lo[1] / WU), 4),
            "mass_scale": round(min(3.0, max(0.05, e["h2_physics"]["mass"] / 900.0)), 3),
            "vitality": e["h2_damage"]["vitality"],
            # A damage effect on the death is Halo 2's blast (the fusion
            # coil's explosion): without one the prop just breaks (a pallet).
            "blast": bool(death.get("damage_effect")),
            "death": {k: death.get(k) for k in ("effect", "damage_effect", "decals", "sounds")},
            "placements": [n],
        }
    doc = {"types": sorted(types.values(), key=lambda t: t["leaf"]), "skip_entries": skip}
    os.makedirs(out, exist_ok=True)
    json.dump(doc, open(os.path.join(out, "plan.json"), "w", encoding="utf-8"), indent=1)
    json.dump({"skip_entries": skip, "triangles": [], "materials": []},
              open(os.path.join(out, "collision.json"), "w", encoding="utf-8"))
    for t in doc["types"]:
        print(f"  {t['leaf']}: {len(t['placements'])} placement(s), vitality {t['vitality']:g}, "
              f"{'blast' if t['blast'] else 'breaks'}")
    print(f"{code}: {len(doc['types'])} breakable prop type(s) over {len(skip)} placement(s) -> {out}")
    return doc


def tag_base(code, leaf):
    """The containers' base name: a map's own tag (machine_containers.py
    reads `-MJOLNIRMACH-<CODE>-` as one); a build name holds letters, digits
    and dashes only."""
    return f"pakchunk986-MJOLNIRMACH-{code}-PROP-{leaf.replace('_', '-')}"


def resolve_sound_entry(sounds, sid):
    """Look up a staged sound manifest entry by staged ID or normalized tag path / leaf stem."""
    s = sounds.get(sid)
    if s or not sid:
        return s or {}
    norm_sid = str(sid).replace("/", "\\").lower().strip("\\")
    leaf_sid = norm_sid.rsplit("\\", 1)[-1]
    return next((v for k, v in sounds.items()
                 if k.replace("/", "\\").lower().strip("\\") == norm_sid
                 or k.replace("/", "\\").lower().rsplit("\\", 1)[-1] == leaf_sid), {})


def tags(props, machines, code, paks, cli, staging_sounds=None):
    doc = json.load(open(os.path.join(props, "plan.json"), encoding="utf-8"))
    sounds = {}
    if staging_sounds and os.path.exists(os.path.join(staging_sounds, "sounds.json")):
        sounds = json.load(open(os.path.join(staging_sounds, "sounds.json"), encoding="utf-8")).get("sounds", {})
    os.makedirs(machines, exist_ok=True)
    specs = []
    for t in doc["types"]:
        tag = "\\".join(["objects", "mjolnir", code.lower(), t["leaf"], t["leaf"]])
        base = tag_base(code, t["leaf"])
        # The crate's origin is the prop's foot, its shape standing on it, as
        # a fusion coil's is. What bullets hit is crate_space_a's collision
        # model, which stands 0.72 wu up from the crate's origin: from a power
        # module's middle (Lockout's origin) it covered the module's top half
        # and the air above it, from its foot most of the module.
        # gen_ce_level.py lowers the crate by `foot` and raises the drawn
        # prop by as much.
        args = [sys.executable, os.path.join(HERE, "physics_prop_tags.py"), "--paks", paks, "--out", machines,
                "--tag", tag, "--half", ",".join(f"{v:.4f}" for v in t["half"]),
                "--height", f"{t['height'] - t['bottom']:.4f}", "--bottom", "0",
                "--blueprint", CRATE_ACTOR, "--mass-scale", str(t["mass_scale"]),
                "--name", base, "--cli", cli, "--explode" if t["blast"] else "--die", str(t["vitality"])]
        r = subprocess.run(args, capture_output=True, text=True, env=dict(os.environ, MSYS2_ARG_CONV_EXCL="*"))
        if r.returncode:
            sys.exit(f"physics_prop_tags.py failed for {t['leaf']}:\n{r.stdout[-2000:]}\n{r.stderr[-2000:]}")
        print("  " + r.stdout.strip().splitlines()[-1])
        mesh = f"/Game/MJOLNIR/Maps/{code}/{t['mesh']}"
        spec = {"asset": t["asset"], "crate": tag, "actor_class": f"{CRATE_ACTOR}.{CRATE_ACTOR.rsplit('/', 1)[-1]}_C",
                "mesh": f"{mesh}.{t['mesh']}", "placements": t["placements"], "foot": t["bottom"],
                "tags": [f"{base}-{p}_P" for p in "PHC"]}
        # Halo 2's own death sounds (staged as one-shots, imported with the
        # map's sounds under /Game/MJOLNIR/Maps/<CODE>/Sounds); a blast also
        # plays our explosion, fire and scorch (props.lua), a break the
        # sounds alone.
        fx = json.loads(json.dumps(DEATH_FX)) if t["blast"] else {}
        waves, gain = [], 1.0
        for sid in t["death"].get("sounds") or []:
            s = resolve_sound_entry(sounds, sid)
            gain = s.get("gain", gain)
            for f in s.get("files") or []:
                stem = os.path.splitext(f)[0]
                waves.append(f"/Game/MJOLNIR/Maps/{code}/Sounds/{stem}.{stem}")
        if waves:
            fx["waves"] = {"paths": waves, "gain": round(gain, 3)}
        if fx:
            spec["death_fx"] = fx
        spec["h2_death"] = t["death"]
        specs.append(spec)
    json.dump(specs, open(os.path.join(props, "physics_props.json"), "w", encoding="utf-8"), indent=1)
    print(f"{code}: crate tags for {len(specs)} prop type(s) in {machines}")


def main():
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    sub = ap.add_subparsers(dest="cmd", required=True)
    p = sub.add_parser("plan")
    p.add_argument("staging")
    p.add_argument("props")
    p.add_argument("--code", required=True)
    t = sub.add_parser("tags")
    t.add_argument("props")
    t.add_argument("machines")
    t.add_argument("--code", required=True)
    t.add_argument("--paks", required=True)
    t.add_argument("--sounds", help="the staging's sounds_out (its sounds.json): the props' death sounds")
    t.add_argument("--cli", default=os.path.join(REPO, "target", "release", "mjolnir.exe"))
    a = ap.parse_args()
    if a.cmd == "plan":
        plan(a.staging, a.props, a.code)
    else:
        tags(a.props, a.machines, a.code, a.paks, a.cli, a.sounds)


if __name__ == "__main__":
    main()
