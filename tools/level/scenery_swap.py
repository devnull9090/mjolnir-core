"""CE scenery in B30's own assets: boulders, trees, shrubs and plants.

A converted map's scenery (staging/placement.json, kind scenery) is baked
into its terrain mesh as CE drew it: a boulder of 84 triangles, a tree of
crossed cards. This writes, for the natural ones, B30's meshes in their
place (decor entries, sized to the CE model's reach so the Blam collision,
which stays CE's, still matches what is seen) and the CE slots to hide.

    python tools/level/scenery_swap.py recipes <placements.csv> <bounds.json> <out.json> [--prefix P --leaves MESH --meshes DIR]
    python tools/level/scenery_swap.py swap <scene dir> <spec.json> <recipes.json> <bounds.json> <out.json> [--rocks beach|desert|snow] [--biome b30|snow] [--tree-variant Lrg_A[,Lrg_D,...]]

`recipes`: B30's Maned Kuenovo trees from its World Partition cells
(ue-asset's placements_csv example with the matrix columns, filtered to
"kuenovo") and their parts' bounds (`mjolnir mesh list --filter Kuenovo`):
for each variant the most isolated tree, as its parts' offsets from the
trunk and its height, so a tree can be rebuilt at any spot, yaw and size.

With --biome snow (Ice Fields) the stand-ins are B40's instead: its
glacial boulders and the snow-packed dead Douglas firs, in B40's own snow
materials, with snow gusts and snow falling from the trees for effects.
`recipes --prefix Tree_DouglasFir_SnowDead_ --leaves <branch mesh>` builds
the firs' recipes from B40's cells.

`swap` writes { "decor": [...], "hide": [slot materials...], "count": n,
"effects": {...} } for upgrade_ce_map.py's assemble stage, which appends the
decor, points the hidden slots at M_CE_Hidden and sets the level's effects
(MJOLNIRLevelLoader Effects): with --foliage, the game's ambient life
placed from the map's own scatter (butterflies over the grass, gulls and
surf along the shore, wind along the cliff lips) and leaves falling from
the swapped trees.

With --tree-variant, every matched tree uses that exact recipe name from
the recipes file, or with a comma-separated list, the trees take the names
in turn in placement order (a test map comparing several); otherwise
variants keep their normal per-placement selection.
"""
import argparse
import collections
import csv
import hashlib
import json
import math
import os
import sys

HIDDEN = "/Game/MJOLNIR/CETrial/M_CE_Hidden.M_CE_Hidden"
ULU = "/Game/Env/Bio/Rock/Uluwatu/"
DESERT = "/Game/Env/Bio/Rock/Desert/"
GLACIAL = "/Game/Env/Bio/Rock/Glacial/"
PLANTS = "/Game/Megascans/3D_Plants/"

# Rock meshes by kind of map (their bounds from tools/level/data/
# b30_scenery_bounds.json, `mjolnir mesh list`): B30's beach rocks (the
# cliffs' cladding), or the desert set for a canyon (Blood Gulch).
ROCKS = {
    "beach": [(ULU + "Rock_Uluwatu_Med_A/SM_Rock_Uluwatu_Med_A", None),
              (ULU + "Rock_Uluwatu_Med_B/SM_Rock_Uluwatu_Med_B", None),
              (ULU + "Rock_Uluwatu_Med_C/SM_Rock_Uluwatu_Med_C", None)],
    "desert": [(DESERT + "Rock_Desert_Boulder_A/SM_Rock_Desert_Boulder_A", None),
               (DESERT + "Rock_Desert_Boulder_B/SM_Rock_Desert_Boulder_B", None),
               (DESERT + "Rock_Desert_Boulder_C/SM_Rock_Desert_Boulder_C", None)],
    # B40's glacial boulders, in their own snow-topped materials (the
    # meshes' defaults; B40 sets _NoSnow on a few by hand).
    "snow": [(GLACIAL + "Rock_Glacial_Med_A/SM_Rock_Glacial_Med_A", None),
             (GLACIAL + "Rock_Glacial_Med_B/SM_Rock_Glacial_Med_B", None),
             (GLACIAL + "Rock_Glacial_Med_C/SM_Rock_Glacial_Med_C", None)],
}
# A snow map's boulders wider than this (cm) take B40's large glacial rocks.
SNOW_BIG = 700.0
SNOW_BIG_ROCKS = [GLACIAL + f"Rock_Glacial_Lrg_{v}/SM_Rock_Glacial_Lrg_{v}" for v in "ABC"]
# The biggest CE boulders (granite gigantic, 10 m and more) as B30's cliff
# rock.
BIG_ROCK = ULU + "Rock_Uluwatu_Cliff_B/SM_Rock_Uluwatu_Cliff_B"
SHRUBS = [PLANTS + "Downy_Willow_wknlfiuqx/Custom_Combinations/SM_Downy_Willow_Combined_A",
          PLANTS + "Downy_Willow_wknlfiuqx/Custom_Combinations/SM_Downy_Willow_Combined_B"]
FERNS = [PLANTS + f"Fern/SM_Fern_0{i}" for i in (1, 2, 3, 4, 5, 6)]
BROADLEAF = [PLANTS + f"Taro/SM_Taro_{i:02d}" for i in (2, 3, 6, 7, 8, 10)]
PALMS = [PLANTS + "AlexandraPalm/SM_AlexandraPalm_01", PLANTS + "AlexandraPalm/SM_AlexandraPalm_02",
         PLANTS + "Cat_Palm_tjejafeia/S_Cat_Palm_tjejafeia_0_Var1_lod0"]

# CE scenery (substring of the tag path) -> what stands in for it. Tree
# variants by the CE tree's character; the rest by kind.
RULES = [
    ("tree_leafydense_doublewide", ("tree", ["Double_A", "Cluster_A"])),
    ("tree_leafy_doublewide", ("tree", ["Double_A", "YoungDual_A"])),
    ("tree_leafydense", ("tree", ["Lrg_A", "Lrg_B", "Lrg_D"])),
    ("tree_leafy", ("tree", ["Lrg_A", "Lrg_B", "Lrg_C", "Lrg_D"])),
    ("tree_desert_whitebark", ("tree", ["TwistedThick_A", "TwistedThick_B"])),
    ("tree_desert_dead", ("tree", ["TwistedLean_A"])),
    # CE's green pines (Timberland) as A30's pines, from A30's cells
    # (`recipes --prefix /Pine/`): B30's Kuenovo are broadleaf.
    ("tree_pine", ("tree", ["Tree_Pine"])),
    ("boulder_granite_gigantic", ("bigrock", None)),
    ("boulder", ("rock", None)),
    ("rock", ("rock", None)),
    ("shrub", ("mesh", SHRUBS)),
    ("plant fern", ("mesh", FERNS)),
    ("plant_broadleaf", ("mesh", BROADLEAF)),
    # Halo 2's beach bushes (Zanzibar) as the game's young palms.
    ("bush_beach", ("mesh", PALMS)),
]

# A snow map (B40): CE's snowy pines as its dead Douglas firs (every
# variant the recipes hold), its boulders as B40's glacial rocks. The firs'
# parts and branch clusters carry B40's snow-packed materials, as its PCG
# assemblies set them (their meshes' own are bare).
SNOW_ASSEMBLY = "/Game/Levels/Halo1/Solo/B40/PCG/Assemblies/DouglasFir_SnowDead/"
SNOW = {
    "rules": [("tree_pine", ("tree", None)), ("boulder", ("rock", None)), ("rock", ("rock", None))],
    "part_material": SNOW_ASSEMBLY + "MI_DouglasFirTrunk_Snow",
    "leaves": "/Game/Env/Bio/Tree/DouglasFir/Tree_DouglasFir_SnowDead_A/InstanceMeshDefinitions/"
              "SM_Tree_DouglasFir_SnowDead_A_Tree_Windswept_BranchDead_A",
    "leaves_material": SNOW_ASSEMBLY + "MI_DouglasFirBranch_Snow",
}


def object_path(package):
    return package + "." + package.rsplit("/", 1)[-1]


def pick(options, key):
    h = int(hashlib.md5(key.encode()).hexdigest()[:8], 16)
    return options[h % len(options)]


def rotator(m):
    """UE rotator (pitch, yaw, roll, degrees) of a row-vector 3 x 3 with
    scale: FMatrix::Rotator."""
    rows = [[v / max(math.sqrt(sum(c * c for c in r)), 1e-9) for v in r] for r in m]
    x, y, z = rows
    pitch = math.atan2(x[2], math.sqrt(x[0] ** 2 + x[1] ** 2))
    yaw = math.atan2(x[1], x[0])
    sy = (-math.sin(yaw), math.cos(yaw), 0.0)
    roll = math.atan2(sum(a * b for a, b in zip(z, sy)), sum(a * b for a, b in zip(y, sy)))
    return math.degrees(pitch), math.degrees(yaw), math.degrees(roll)


LEAVES = "/Game/Env/Bio/Tree/ManedKuenovo/SharedAssets/SM_Tree_Maned_Kuenovo_branch_01"


def mat3(r):
    return [[float(r[f"m{i}{j}"]) for j in range(3)] for i in range(3)]


def mmul(a, b):
    return [[sum(a[i][k] * b[k][j] for k in range(3)) for j in range(3)] for i in range(3)]


def vmul(v, m):
    return [sum(v[k] * m[k][j] for k in range(3)) for j in range(3)]


def rotation_rows(pitch, yaw, roll):
    """Unreal's FRotationMatrix (row vectors: X, Y, Z axes), degrees: the
    inverse of `rotator`."""
    p, y, r = (math.radians(v) for v in (pitch, yaw, roll))
    sp, cp, sy, cy, sr, cr = math.sin(p), math.cos(p), math.sin(y), math.cos(y), math.sin(r), math.cos(r)
    return [[cp * cy, cp * sy, sp],
            [sr * sp * cy - cr * sy, sr * sp * sy + cr * cy, -sr * cp],
            [-(cr * sp * cy + sr * sy), cy * sr - cr * sp * sy, cr * cp]]


def minv(m):
    (a, b, c), (d, e, f), (g, h, i) = m
    det = a * (e * i - f * h) - b * (d * i - f * g) + c * (d * h - e * g)
    return [[(e * i - f * h) / det, (c * h - b * i) / det, (b * f - c * e) / det],
            [(f * g - d * i) / det, (a * i - c * g) / det, (c * d - a * f) / det],
            [(d * h - e * g) / det, (b * g - a * h) / det, (a * e - b * d) / det]]


def foliage_pose(m):
    """A row-vector 3 x 3 (rotation and scale) as MJF3's yaw (degrees), scale
    and ground normal (x, y): MJOLNIRLevelLoader's Foliage.rotation turns
    local up to the normal after the yaw. A cluster facing down is mirrored
    up (the normal keeps z positive)."""
    rows = [[v / max(math.sqrt(sum(c * c for c in r)), 1e-9) for v in r] for r in m]
    scale = sum(math.sqrt(sum(c * c for c in r)) for r in m) / 3.0
    n = rows[2] if rows[2][2] >= 0 else [-v for v in rows[2]]
    s2 = n[0] ** 2 + n[1] ** 2
    x = rows[0]
    if s2 > 1e-8:
        # Undo the tilt (about (-ny, nx, 0) by acos(nz)) on the local x axis.
        ang = -math.acos(min(1.0, n[2]))
        k = [-n[1] / math.sqrt(s2), n[0] / math.sqrt(s2), 0.0]
        c, sn = math.cos(ang), math.sin(ang)
        kx = [k[1] * x[2] - k[2] * x[1], k[2] * x[0] - k[0] * x[2], k[0] * x[1] - k[1] * x[0]]
        kd = sum(p * q for p, q in zip(k, x))
        x = [x[i] * c + kx[i] * sn + k[i] * kd * (1 - c) for i in range(3)]
    return math.degrees(math.atan2(x[1], x[0])), scale, n[0], n[1]


# A leaf cluster belongs to a tree only where it touches one of the tree's
# own parts. The recipes took every cluster within 16 m of the trunk, and
# B30's neighbouring trees left clusters hanging in the air, up to 72 m
# from any branch of the tree they were given to (2026-10-12). At 150 cm
# the tree's own clusters past its limb ends fell out too (152 to 300 cm
# from the limb meshes' boxes) and those limbs ended bare (Infinity,
# 2026-10-19); a neighbour's lie 7 m and more off. Those bare limbs were a
# template with no twigs of its own, which the recipes no longer pick, and
# a recipe whose twigs its tree's actor owns skips this test: every one of
# them lies within 150 cm. Where twigs went to the nearest trunk (World
# Partition merged them), 150 cm drops a neighbour's twig standing 1.6 m
# off the top of Lrg_D (the TST test map, 2026-10-19).
LEAF_REACH = float(os.environ.get("MJ_LEAF_REACH", 150.0))  # cm, in the tree's own frame
# How far from the trunk a cluster is looked for at all (cm, across).
LEAF_SEARCH = 1600.0


def attached_leaves(recipe, bounds):
    boxes = []
    for part in recipe["parts"]:
        b = bounds.get(part["mesh"].split(".")[0])
        if b:
            boxes.append(([part["off"][i] + b["min"][i] for i in range(3)],
                          [part["off"][i] + b["max"][i] for i in range(3)]))
    kept, seen = [], set()
    own = recipe.get("own_leaves")
    for lf in recipe.get("leaves", []):
        o = lf["off"]
        # B30's export lists a cluster once a cell it overlaps: one is enough.
        if tuple(o) in seen:
            continue
        seen.add(tuple(o))
        gap = min((math.sqrt(sum(max(lo[i] - o[i], 0.0, o[i] - hi[i]) ** 2 for i in range(3))) for lo, hi in boxes),
                  default=0.0)
        if own or gap <= LEAF_REACH:
            kept.append(lf)
    return kept


def recipes(a):
    bounds = {m["path"].split(".")[0]: m for m in json.load(open(a.bounds, encoding="utf-8"))}
    every = list(csv.DictReader(open(a.csv, encoding="utf-8")))
    # Hierarchical-LOD actors repeat the trees' instances for distance.
    every = [r for r in every if not (r.get("actor") or "").startswith("HLOD")]
    rows = [r for r in every if a.prefix in r["mesh"] and "/Meshes/" in r["mesh"]]
    leaf_rows = [r for r in every if r["mesh"] == a.leaves]
    by_variant = collections.defaultdict(lambda: collections.defaultdict(set))
    for r in rows:
        variant = r["mesh"].split(a.prefix)[1].split("/")[0]
        key = tuple(round(float(r[k]), 3) for k in ("m00", "m01", "m02", "m10", "m11", "m12", "m20", "m21", "m22"))
        by_variant[variant][r["mesh"]].add((float(r["x"]), float(r["y"]), float(r["z"]), key, r.get("actor") or ""))
    # A tree's own leaf clusters, by the actor its twig components belong
    # to (placements_csv's `actor` column): B30 assembles every tree with
    # its own pieces and twigs, and some trees carry no visible twigs at
    # all. The recipes took clusters by distance from the most isolated
    # trunk, which for Lrg_D, Lrg_C and SaplingTwist had none of its own:
    # their canopies were other trees' twigs, standing off limbs they were
    # never made for (2026-10-19).
    # A tree actor keeps its twigs (exact); World Partition merges the
    # rest into shared actors, where a twig is the nearest trunk's.
    leaves_of = collections.defaultdict(list)
    all_trunks = {(float(r["x"]), float(r["y"]), float(r["z"])) for r in rows if r["mesh"].endswith("_Trunk")}
    grid = collections.defaultdict(list)
    for t in all_trunks:
        grid[(int(t[0] // 2000), int(t[1] // 2000))].append(t)

    def nearest_trunk(x, y):
        gx, gy = int(x // 2000), int(y // 2000)
        near = [t for i in (-1, 0, 1) for j in (-1, 0, 1) for t in grid[(gx + i, gy + j)]]
        return min(near, key=lambda t: math.hypot(t[0] - x, t[1] - y), default=None)

    for r in leaf_rows:
        owner = r.get("actor") or ""
        if owner.startswith("BP_Tree_"):
            leaves_of[owner].append(r)
        elif "actor" in r:
            t = nearest_trunk(float(r["x"]), float(r["y"]))
            if t:
                leaves_of[t].append(r)
    out = {}
    for variant, parts in sorted(by_variant.items()):
        trunks = [m for m in parts if m.endswith("_Trunk")] or [m for m in parts if "_Trunk" in m]
        if not trunks:
            continue
        trunk_mesh = trunks[0]
        trunk_list = sorted(parts[trunk_mesh])
        # The most isolated trunk: no other tree's parts mixed into its own.
        def isolation(t):
            return min((math.hypot(t[0] - o[0], t[1] - o[1]) for o in trunk_list if o[:2] != t[:2]), default=1e9)
        # With actors: the tree with the most twigs of its own (then the
        # most isolated); its parts and clusters are exactly its own.
        def own_leaves(t):
            if t[4].startswith("BP_Tree_") and leaves_of.get(t[4]):
                return leaves_of[t[4]]
            return leaves_of.get(t[:3]) or []

        def count(t):
            return len({(r["x"], r["y"], r["z"]) for r in own_leaves(t)})

        exact = [t for t in trunk_list if t[4].startswith("BP_Tree_") and leaves_of.get(t[4])]
        if exact:
            t = max(exact, key=lambda t: (count(t), isolation(t)))
        elif any(count(t) for t in trunk_list):
            # Twigs by nearest trunk are only a tree's own where no other
            # tree stands close: the tree furthest from any other trunk (of
            # any variant) that has twigs. Picking the most twigs chose a
            # crowded Lrg_D holding its neighbours' (one stood off its top,
            # the TST test map, 2026-10-19).
            def apart(t):
                return min((math.hypot(t[0] - o[0], t[1] - o[1]) for o in all_trunks
                            if (o[0], o[1]) != (t[0], t[1])), default=1e9)
            t = max((t for t in trunk_list if count(t)), key=apart)
        else:
            t = max(trunk_list, key=isolation)
        tx, ty, tz, key, actor = t
        m = [list(key[0:3]), list(key[3:6]), list(key[6:9])]
        scale = math.sqrt(sum(v * v for v in m[0]))
        pitch, yaw, roll = rotator(m)
        recipe = []
        top = 0.0
        for mesh, inst in parts.items():
            same = [p for p in inst if p[3] == key]
            if not same:
                continue
            p = min(same, key=lambda q: math.hypot(q[0] - tx, q[1] - ty))
            if math.hypot(p[0] - tx, p[1] - ty) > 3000:
                continue
            # The offset in the tree's own frame (yaw removed, scale removed).
            dx, dy, dz = p[0] - tx, p[1] - ty, p[2] - tz
            c, s = math.cos(math.radians(-yaw)), math.sin(math.radians(-yaw))
            off = [(dx * c - dy * s) / scale, (dx * s + dy * c) / scale, dz / scale]
            recipe.append({"mesh": mesh, "off": [round(v, 1) for v in off]})
            b = bounds.get(mesh)
            if b:
                top = max(top, off[2] + b["max"][2])
        # Its leaf clusters (SharedAssets, placed beside the tree's own
        # parts, not in them): within the canopy's reach, as offsets and
        # 3 x 3s relative to the trunk's frame.
        inv = minv(m)
        leaves = []
        mine = own_leaves(t) if "actor" in leaf_rows[0] else None
        for r in mine if mine else leaf_rows:
            lx, ly, lz = float(r["x"]), float(r["y"]), float(r["z"])
            if not mine and (math.hypot(lx - tx, ly - ty) > LEAF_SEARCH or lz < tz):
                continue
            leaves.append({"off": [round(v, 1) for v in vmul([lx - tx, ly - ty, lz - tz], inv)],
                           "m": [[round(v, 5) for v in row] for row in mmul(mat3(r), inv)]})
        out[variant] = {"parts": recipe, "pitch": round(pitch, 2), "roll": round(roll, 2),
                        "height": round(top, 1), "isolation": round(isolation(t)), "leaves": leaves}
        if mine and actor.startswith("BP_Tree_") and leaves_of.get(actor):
            # The tree actor's own clusters: no reach test (attached_leaves).
            out[variant]["own_leaves"] = True
        print(f"{variant}: {len(recipe)} parts, {len(leaves)} leaf clusters, {top / 100:.1f} m tall "
              f"(scale 1), {isolation(t) / 100:.0f} m from the next")
    if a.meshes:
        prune_leaves(out, a)
    # The out file can hold other trees' recipes too (Timberland's Tree_Pine,
    # from A30's cells with another --prefix): keep what this run did not
    # make. Regenerating the Kuenovo ones dropped it (2026-10-19).
    if os.path.exists(a.out):
        for variant, r in json.load(open(a.out, encoding="utf-8")).items():
            out.setdefault(variant, r)
    json.dump(out, open(a.out, "w", encoding="utf-8"), indent=1)


def prune_leaves(out, a):
    """Drop the clusters whose base lies more than --prune-cm from every
    vertex of the tree's own trunk and parts (their meshes exported once
    into --meshes). A box test cannot: the trunk's box holds the whole
    canopy. B30's own placements lie within 1.43 m of a vertex (the coarse
    LOD's); Lrg_D's nearest-trunk twigs included seven 2.4 to 5.9 m off,
    which hung in the air above the canopy (the TST map, 2026-10-19)."""
    import subprocess
    import numpy as np
    from b30_collision import glb_positions
    os.makedirs(a.meshes, exist_ok=True)
    for variant, r in out.items():
        pts = []
        for part in r["parts"]:
            mesh = part["mesh"].split(".")[0]
            glb = os.path.join(a.meshes, mesh.rsplit("/", 1)[1] + ".glb")
            if not os.path.exists(glb):
                subprocess.run([a.mjolnir, "mesh", "export", "--paks", a.paks, "--asset",
                                mesh.lstrip("/").replace("Game/", "", 1), "--out", glb], check=True,
                               capture_output=True, env=dict(os.environ, MSYS_NO_PATHCONV="1"))
            pts.append(np.asarray(glb_positions(glb)) + np.asarray(part["off"]))
        if not pts:
            continue
        verts = np.concatenate(pts)
        kept = [lf for lf in r["leaves"]
                if np.sqrt(((verts - np.asarray(lf["off"])) ** 2).sum(1)).min() <= a.prune_cm]
        if len(kept) < len(r["leaves"]):
            print(f"{variant}: {len(r['leaves']) - len(kept)} leaf cluster(s) off the tree dropped")
        r["leaves"] = kept


def model_shaders(path):
    """A CE model's material (shader) names, lower case."""
    try:
        return [m.get("name", "").lower() for m in json.load(open(path, encoding="utf-8")).get("materials", [])]
    except (OSError, ValueError):
        return []


def swap_rule(entry, staging, snow=False):
    """The (kind, options) rule a placement entry is swapped by, or None:
    by its tag path, else by its shaders' names (a protected map's scenery
    is "protected\\scen\\175", its shader still the stock boulder's)."""
    if entry.get("kind") != "scenery" or not entry.get("model"):
        return None
    # A Halo 2 decorator (`model_rock:rock_small`, by the thousand) is not
    # scenery to stand a boulder in for.
    if entry.get("decorator"):
        return None
    rules = SNOW["rules"] if snow else RULES
    asset = entry["asset"].lower()
    rule = next((r for k, r in rules if k in asset), None)
    if rule:
        return rule
    shaders = model_shaders(os.path.join(staging, entry["model"]))
    return next((r for k, r in rules if any(k.replace(" ", "_") in sh for sh in shaders)), None)


# Extra cover for the downhill side of a replacement tree's root flare (cm).
INSTANCE_SINK = 20.0


def instance_tree_z(surface, x, y, z, base, recipe, bounds, scale):
    """(height, grounded): seat the replacement trunk on the landscape under
    a Halo 2 instance. Not grounded: no landscape there to seat it on."""
    if surface is not None:
        # Coagulation's cedars have their origin partway up the trunk.
        # Only accept ground between the model bottom and that origin,
        # with a small margin for sampling, to avoid snapping to other floors.
        ground = surface.surface_z_at(
            x, y, z + base / 2, max_delta=abs(base) / 2 + INSTANCE_SINK)
        if ground is not None:
            return ground - INSTANCE_SINK, True

    # Over a hole or without a landscape, keep matching the model bottoms.
    # This can put the trunk metres too high on pines with long roots (#634),
    # so the caller reports it.
    lows = []
    for part in recipe["parts"]:
        mesh = part["mesh"].split(".")[0]
        if mesh in bounds:
            lows.append(part["off"][2] + bounds[mesh]["min"][2])
    return z + base - min(lows, default=0.0) * scale - INSTANCE_SINK, False


def model_box(path, cache={}):
    """A CE model's bounds (glTF metres, y up) as UE cm: (x, y, z extents),
    (x, y, z centre)."""
    if path not in cache:
        doc = json.load(open(path, encoding="utf-8"))
        lo, hi = [1e9] * 3, [-1e9] * 3
        for mesh in doc["meshes"]:
            for prim in mesh["primitives"]:
                acc = doc["accessors"][prim["attributes"]["POSITION"]]
                lo = [min(a, b) for a, b in zip(lo, acc["min"])]
                hi = [max(a, b) for a, b in zip(hi, acc["max"])]
        # glTF (x, y up, z) -> UE (x, -z, y) in cm.
        ext = [(hi[0] - lo[0]) * 100, (hi[2] - lo[2]) * 100, (hi[1] - lo[1]) * 100]
        cen = [(hi[0] + lo[0]) * 50, -(hi[2] + lo[2]) * 50, (hi[1] + lo[1]) * 50]
        base = lo[1] * 100
        cache[path] = (ext, cen, base)
    return cache[path]


# The Kuenovo trees' sway (MIP_ManedKuenovo, on MM_Foliage_MET) for pieces
# placed one by one: the material phases its motion by each instance's
# position (PerInstanceWindVariation 1000), so a tree of 20 to 60 pieces and
# its leaf clusters swung every piece its own way, by metres at our sizes
# (2026-10-12). One phase for all, no wind-driven sway (its 180 degree
# range in our flowmap wind was most of the motion), and after the user
# still found them moving far too much, barely any idle sway and a little
# leaf flutter: a breath of motion, not a tree in a gale.
TREE_CALM = {"PerInstanceWindVariation": 0.0, "Wind Sway Max Angle": 0.0, "Wind Bend Max Angle": 0.0,
             "Bend Max Angle": 0.3, "Branch Lift Max Angle": 0.5, "Branch Spin Max Angle": 0.4,
             "Branch Sway Max Angle": 0.4, "Flutter Intensity": 1.0}

FX = "/Game/FX/Library/Environment/PNW/"
EFFECTS = {
    "butterflies": FX + "Creatures/Insects/Butterfly/NS_Creature_ButterflySwarm_01",
    "gulls": FX + "Creatures/Birds/Gull/NS_GullFlyCircle",
    "surf": FX + "Liquids/Splashes/SmallWaveSplash/NS_PNW_SmallWaveSplash_01",
    "wind": FX + "Atmospherics/SandBlowing/NS_PNW_WindAlongCliffs",
    "leaves": FX + "Plants/Trees/FallingLeaves/NS_FallingLeaves_Banyan_Lp_01",
    "dust": FX + "Atmospherics/DustMotes/NS_DustMotes_CameraAttached",
}
SNOW_EFFECTS = {
    "gusts": FX + "Atmospherics/Snow/NS_PNW_SnowGusts_01",
    "tree_snow": FX + "Atmospherics/Snow/NS_PNW_FallingTreeSnow_01",
}


def foliage_points(json_path, bin_path):
    """{rule: [(x, y, z), ...]} from scatter_foliage's files (MJF3)."""
    import struct
    groups = json.load(open(json_path, encoding="utf-8"))["groups"]
    raw = open(bin_path, "rb").read()
    if raw[:4] != b"MJF3":
        return {}
    _, n = struct.unpack_from("<II", raw, 4)
    pos, out = 12, collections.defaultdict(list)
    for g in range(n):
        (count,) = struct.unpack_from("<I", raw, pos)
        pos += 4
        rule = groups[g].get("rule", "?")
        for _ in range(count):
            x, y, z = struct.unpack_from("<fff", raw, pos)
            out[rule].append((x, y, z))
            pos += 19
    return out


def spaced(points, gap, most, seed):
    """Up to `most` of `points` at least `gap` cm apart, picked in a fixed
    shuffled order."""
    import random
    pts = list(points)
    random.Random(seed).shuffle(pts)
    out = []
    for p in pts:
        if all((p[0] - q[0]) ** 2 + (p[1] - q[1]) ** 2 >= gap * gap for q in out):
            out.append(p)
            if len(out) >= most:
                break
    return out


def make_snow_effects(rocks, trees):
    """A snow map's effects: snow gusting over the open ground (by the
    swapped boulders) and snow falling from the swapped trees."""
    placed = []
    for x, y, z in spaced(rocks, 6000, 8, 3):
        placed.append({"system": object_path(SNOW_EFFECTS["gusts"]), "pos": [round(x), round(y), round(z + 100)]})
    for x, y, z, h in spaced(trees, 2500, 10, 5):
        placed.append({"system": object_path(SNOW_EFFECTS["tree_snow"]), "pos": [round(x), round(y), round(z + h * 0.6)]})
    return {"placed": placed, "camera": []}


def make_effects(fol, sea, trees):
    placed = []
    for x, y, z in spaced(fol.get("grass", []) + fol.get("short grass", []), 4500, 8, 3):
        placed.append({"system": object_path(EFFECTS["butterflies"]), "pos": [round(x), round(y), round(z + 80)]})
    shore = fol.get("shells", []) + fol.get("pebbles", [])
    if sea is not None and shore:
        for x, y, z in spaced(shore, 9000, 3, 7):
            placed.append({"system": object_path(EFFECTS["gulls"]), "pos": [round(x), round(y), round(z + 2500)]})
    else:
        grass = fol.get("grass", [])
        for x, y, z in spaced(grass, 12000, 2, 7):
            placed.append({"system": object_path(EFFECTS["gulls"]), "pos": [round(x), round(y), round(z + 3500)]})
    for x, y, z in spaced(fol.get("lip grass", []), 6000, 5, 11):
        placed.append({"system": object_path(EFFECTS["wind"]), "pos": [round(x), round(y), round(z + 100)]})
    for x, y, z, h in trees:
        placed.append({"system": object_path(EFFECTS["leaves"]), "pos": [round(x), round(y), round(z + h * 0.6)]})
    return {"placed": placed, "camera": [object_path(EFFECTS["dust"])]}


def swap(a):
    staging = a.staging or os.path.join(a.scene, "staging")
    surface = None
    if getattr(a, "landscape", None):
        from scatter_foliage import LandscapeSurface
        surface = LandscapeSurface.load(a.landscape)
        if surface is None:
            raise SystemExit(f"--landscape: {a.landscape} has no heights to stand the trees on: run the land stage")
    placement = json.load(open(os.path.join(staging, "placement.json"), encoding="utf-8"))
    unit = placement.get("world_unit_meters", 3.048) * 100.0
    recipes = json.load(open(a.recipes, encoding="utf-8"))
    tree_variant = getattr(a, "tree_variant", None)
    pinned = [v.strip() for v in tree_variant.split(",") if v.strip()] if tree_variant else []
    for v in pinned:
        if v not in recipes:
            raise SystemExit(f"Unknown tree variant {v!r}; available recipes: {', '.join(sorted(recipes))}")
    bounds = {m["path"].split(".")[0]: m for m in json.load(open(a.bounds, encoding="utf-8"))}
    spec = json.load(open(a.spec, encoding="utf-8"))
    rocks = ROCKS[a.rocks]
    snow = a.biome == "snow"
    decor, replaced, trees, leaves, rock_spots = [], collections.Counter(), [], [], []
    ungrounded = 0
    leaf_meshes = set()
    hide_shaders = set()
    hide_tokens = set()
    removed, removed_shaders, kept_shaders = [], set(), set()
    gone = {r.lower() for r in getattr(a, "remove", None) or []}
    for n, e in enumerate(placement["entries"]):
        if e.get("kind") != "scenery" or not e.get("model"):
            continue
        asset = e["asset"].lower()
        shaders = model_shaders(os.path.join(staging, e["model"]))
        if asset in gone:
            removed.append(n)
            removed_shaders.update(shaders)
            continue
        kept_shaders.update(shaders)
        rule = swap_rule(e, staging, snow)
        if not rule:
            continue
        kind, options = rule
        ext, cen, base = model_box(os.path.join(staging, e["model"]))
        x, y, z = e["pos"][0] * unit, -e["pos"][1] * unit, e["pos"][2] * unit
        yaw = -math.degrees(e["rot"][0])
        key = f"{asset}|{n}"
        width = max(ext[0], ext[1])
        if kind == "tree":
            variant = pinned[len(trees) % len(pinned)] if pinned else pick(
                [v for v in options or [] if v in recipes] or list(recipes), key)
            r = recipes[variant]
            leaf_meshes.add(r.get("leaf_mesh", LEAVES))
            s = ext[2] / max(r["height"], 1.0)
            # Ordinary placed trees already have their origin at ground level.
            if e.get("instance") is not None:
                z, grounded = instance_tree_z(surface, x, y, z, base, r, bounds, s)
                if not grounded:
                    ungrounded += 1
                    print(f"  tree {n} at ({x / 100:.1f}, {y / 100:.1f}) m: no landscape under it, "
                          "stood by its model bounds; its trunk may hang in the air")
            trees.append((x, y, z, ext[2]))
            if pinned:
                print(f"  tree {len(trees)} at ({x / 100:.1f}, {y / 100:.1f}) m: {variant}")
            c, sn = math.cos(math.radians(yaw)), math.sin(math.radians(yaw))
            # The tree's frame here (its lean, yaw and size; row vectors),
            # its leaf clusters into it. The recipe keeps each cluster in
            # the trunk's whole frame, lean included; in yaw and size alone
            # a leaning tree's twigs stood off its branches (Infinity,
            # 2026-10-19), as far as the lean times their reach.
            frame = [[s * v for v in row] for row in rotation_rows(r["pitch"], yaw, r["roll"])]
            for lf in attached_leaves(r, bounds):
                o = vmul(lf["off"], frame)
                world = mmul(lf["m"], frame)
                fy, fs, fnx, fny = foliage_pose(world)
                # The foliage record (yaw, scale, normal) for the loader's
                # runtime spawn, then the exact 3 x 3 for the editor's bake:
                # B30 places every leaf cluster mirrored, which the record
                # cannot hold, and its 1.4 degree yaw moved a 10 m twig's tip
                # by up to 36 cm (foliage_bake.py `exact`).
                # Then the tree's pivot and size, B30's per-instance custom
                # data on every part of a tree (the Kuenovo materials bend
                # each part about it).
                leaves.append([round(x + o[0], 1), round(y + o[1], 1), round(z + o[2], 1),
                               round(fy, 1), round(fs, 3), round(fnx, 3), round(fny, 3)]
                              + [round(v, 5) for row in world for v in row]
                              + [round(x, 1), round(y, 1), round(z, 1), round(ext[2], 1)])
            # A part a decor id by its place in the recipe: by its mesh's
            # number suffix, Big_2, Mid_2 and Trunk_2 shared one, the loader
            # kept one of them, and Infinity's double trees stood on one
            # trunk with the other's branches hanging in the air (2026-10-16).
            for k, part in enumerate(r["parts"]):
                ox, oy, oz = (v * s for v in part["off"])
                item = {"id": f"swap_{n}_{k}", "mesh": object_path(part["mesh"]),
                        "pos": [round(x + ox * c - oy * sn, 1), round(y + ox * sn + oy * c, 1), round(z + oz, 1)],
                        "rot": [r["pitch"], round(yaw, 1), r["roll"]], "scale": [round(s, 3)] * 3,
                        "scalars": TREE_CALM}
                if r.get("static"):
                    # A30's pines: still, and in their own materials as
                    # they are (TREE_CALM's Kuenovo parameters drew their
                    # bark and branch tips white, 2026-10-14).
                    item.pop("scalars", None)
                if snow or r.get("static"):
                    # Dead firs and A30's pines: static (no wind; MJOLNIRLevelLoader decor
                    # `static`): swaying, they cost a ray tracing rebuild a
                    # frame and their shadows jumped. The firs in B40's snow.
                    if snow:
                        item["materials"] = [object_path(SNOW["part_material"])]
                    item["static"] = True
                decor.append(item)
        else:
            if kind == "bigrock":
                mesh = BIG_ROCK
            elif kind == "rock" and snow and width > SNOW_BIG:
                mesh = pick(SNOW_BIG_ROCKS, key)
            elif kind == "rock":
                mesh = pick([m for m, _ in rocks], key)
            else:
                mesh = pick(options, key)
            b = bounds.get(mesh)
            if not b:
                print(f"  no bounds for {mesh}; {asset} kept as CE drew it")
                continue
            bx = b["max"][0] - b["min"][0]
            by = b["max"][1] - b["min"][1]
            bz = b["max"][2] - b["min"][2]
            if kind in ("rock", "bigrock"):
                # Its height CE's (the top where CE's was: a CE boulder is
                # mostly buried, and its visible part is what reads), its
                # width fitted within 40% of that so it is not squashed.
                sz = ext[2] / max(bz, 1.0)
                sx, sy = (min(max(t / max(m, 1.0), sz * 0.6), sz * 1.4) for t, m in ((ext[0], bx), (ext[1], by)))
                # Seated: its base a tenth of its height into the ground.
                zc = z + base - b["min"][2] * sz - bz * sz * 0.1
            else:
                # A plant at the CE plant's size, but no plant over 2.5 times
                # its own (CE's broadleaf is 4 m across, a taro 1).
                sx = sy = sz = min(max(width / max(max(bx, by), 1.0), ext[2] / max(bz, 1.0)), 2.5)
                zc = z + base - b["min"][2] * sz
            decor.append({"id": f"swap_{n}", "mesh": object_path(mesh),
                          "pos": [round(x + cen[0], 1), round(y + cen[1], 1), round(zc, 1)],
                          "rot": [0.0, round(yaw, 1), 0.0], "scale": [round(sx, 3), round(sy, 3), round(sz, 3)]})
            if kind in ("rock", "bigrock"):
                rock_spots.append((x + cen[0], y + cen[1], z))
        replaced[asset.split("\\")[-1]] += 1
        hide_tokens.add(asset.rsplit("\\", 1)[0].replace("\\", "_").replace(" ", "_"))
        hide_shaders.update(shaders)
    # The CE slots of the replaced scenery: the spec's slots named for it.
    hide = []
    for slot in spec["slots"]:
        if any(slot["name"].startswith(t + "_shaders_") for t in hide_tokens)                 or any(slot["name"].startswith(sh + "__") for sh in hide_shaders):
            hide.append(slot["material"])
    # `--remove`: placed scenery taken out with nothing in its place. CE
    # merged it into the scene mesh, so it goes as its object-lit slots
    # (<shader>__lmobj), the BSP's own slots of the same shader kept. A slot
    # is shared by every placement whose model has that shader, so one kept
    # placement keeps it, and the build stops rather than hide half of it.
    missing = gone - {placement["entries"][n]["asset"].lower() for n in removed}
    if missing:
        raise SystemExit(f"--remove: no placed scenery {sorted(missing)}")
    shared = removed_shaders & kept_shaders
    if shared:
        raise SystemExit(f"--remove: shaders {sorted(shared)} are drawn by kept scenery too")
    removed_slots = [slot["material"] for slot in spec["slots"]
                     if any(slot["name"] == sh + "__lmobj" for sh in removed_shaders)]
    hide += removed_slots
    effects = None
    if snow:
        effects = make_snow_effects(rock_spots, trees)
        print(f"{len(effects['placed'])} effect(s) placed")
    elif a.foliage:
        fol = foliage_points(a.foliage, os.path.join(os.path.dirname(a.foliage), "foliage.bin"))
        effects = make_effects(fol, a.sea, trees)
        print(f"{len(effects['placed'])} effect(s) placed")
    # One leaf mesh a map: the trees' own (a recipe's `leaf_mesh`, A30's
    # pine branches), B30's Kuenovo branch by default.
    if len(leaf_meshes) > 1:
        print(f"  trees with different leaf meshes {sorted(leaf_meshes)}: the first draws all their leaves")
    leaf_mesh = SNOW["leaves"] if snow else (sorted(leaf_meshes)[0] if leaf_meshes else LEAVES)
    leaf_group = {"mesh": object_path(leaf_mesh), "records": leaves, "scalars": TREE_CALM}
    if leaf_mesh != LEAVES and not snow:
        leaf_group["static"] = True
        leaf_group.pop("scalars", None)
    if snow:
        leaf_group["material"] = object_path(SNOW["leaves_material"])
        leaf_group["static"] = True
    if getattr(a,'authored_decor',None):
        from authored_decor import (load_authored_decor_document,expand_background_trees,
                                    scale_leaf_clusters)
        authored=load_authored_decor_document(a.authored_decor,existing_ids={d['id'] for d in decor})
        background_parts,background_leaves=expand_background_trees(
            authored,recipes,bounds,existing_ids={d['id'] for d in decor},leaf_mesh=leaf_mesh)
        decor.extend(authored['decor'])
        decor.extend(background_parts)
        leaf_group['records'].extend(background_leaves)
        scale_leaf_clusters(leaf_group['records'],authored.get('leaf_cluster_scale',1.0))
    json.dump({"decor": decor, "hide": hide, "count": sum(replaced.values()), "effects": effects,
               "leaves": leaf_group, "removed": removed},
              open(a.out, "w", encoding="utf-8"), indent=1)
    print(f"{len(leaves)} leaf cluster(s) on the trees")
    if removed:
        print(f"{len(removed)} placed scenery object(s) removed ({len(removed_slots)} object slot(s) hidden)")
    # On the last line, the one upgrade_ce_map.py shows.
    warning = f"; {ungrounded} TREE(S) NOT ON THE LANDSCAPE" if ungrounded else ""
    print(f"{sum(replaced.values())} scenery object(s) in B30's assets ({len(decor)} decor entries, "
          f"{len(hide)} CE slot(s) hidden{warning}): {dict(replaced)}")


def main():
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    sub = ap.add_subparsers(dest="cmd", required=True)
    r = sub.add_parser("recipes")
    r.add_argument("csv"); r.add_argument("bounds"); r.add_argument("out")
    r.add_argument("--prefix", default="Tree_Maned_Kuenovo_", help="the trees' asset folder prefix")
    r.add_argument("--leaves", default=LEAVES, help="the leaf (branch) cluster mesh placed beside the trees")
    r.add_argument("--meshes", help="cache folder for the parts' exported meshes: drop clusters off the tree")
    r.add_argument("--prune-cm", type=float, default=200.0, help="how far a cluster's base may lie from the tree's meshes")
    r.add_argument("--mjolnir", default=os.environ.get("MJOLNIR", "mjolnir"))
    r.add_argument("--paks", default=os.environ.get("HCE_PAKS",
                   "C:/Program Files (x86)/Steam/steamapps/common/Halo Campaign Evolved/Meteorite/Content/Paks"))
    s = sub.add_parser("swap")
    s.add_argument("scene"); s.add_argument("spec"); s.add_argument("recipes"); s.add_argument("bounds")
    s.add_argument("out")
    s.add_argument("--rocks", default="beach", choices=sorted(ROCKS))
    s.add_argument("--biome", default="b30", choices=["b30", "snow", "desert", "coast"],
                   help="whose scenery stands in: B30's (beach, desert) or B40's (snow)")
    s.add_argument("--tree-variant", help="use this exact recipe name for every matched tree, or comma-separated names in turn")
    s.add_argument("--remove", action="append", default=[], metavar="TAG",
                   help="a placed scenery tag path to take out of the map, nothing in its place; repeatable")
    s.add_argument("--authored-decor",help="Source JSON of explicitly placed native meshes in Unreal cm")
    s.add_argument("--foliage", help="the map's foliage.json (its foliage.bin beside it): place the effects")
    s.add_argument("--landscape", help="landscape.json from build_landscape.py for grounding instance trees")
    s.add_argument("--sea", type=float, help="the sea's height (cm)")
    s.add_argument("--staging", help="the conversion's staging folder (placement.json, models/) when it is not "
                                     "<scene dir>/staging")
    a = ap.parse_args()
    recipes(a) if a.cmd == "recipes" else swap(a)


if __name__ == "__main__":
    main()
