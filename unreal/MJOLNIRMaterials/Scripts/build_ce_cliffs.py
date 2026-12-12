"""Build converted maps' cliffs as Nanite meshes for tessellation.

    set MJ_CLIFF_MESHES=BGL=C:/.../BGL/cliff_mesh.json;DTI=...
    powershell -File tools/ue/editor_cmd.ps1 -Script Scripts/build_ce_cliffs.py

Each tools/level/cliff_mesh.py output becomes /Game/MJOLNIR/CETrial/
SM_<CODE>_CliffTess (chunk 983 with the trial masters): Unreal centimetres
(placed at the origin, unscaled), one slot a terrain cliff slot, named
`slot_<terrain slot>` so MJOLNIRLevelLoader gives each its slot's rock
(Land.cliffs), M_CE_CliffTess until it does. The vertex colour is the
distance from the cliffs' border, which the material fades displacement by;
UV2 and UV3 carry CE's own normals (`shade`), which the material shades by.

An entry named SM_... (`SM_YOY_Plasma=...plasma_mesh.json`) is a slot mesh
(cliff_mesh.py --parent): built under that name, Nanite only if the spec
says so, its slots on the spec's `material` (a translucent master: a mesh
enters the translucency pass by its own slots' materials).
"""
import json
import os

import unreal

ROOT = "/Game/MJOLNIR/CETrial"
OWNED = json.loads(os.environ.get("MJ_MAP_MESH_CHUNKS", "{}"))
eal = unreal.EditorAssetLibrary

def mesh_root(name):
    for code in OWNED:
        if name.startswith(f"SM_{code}_"):
            return f"/Game/MJOLNIR/Maps/{code}/Generated"
    return ROOT



def log(msg):
    unreal.log("MJOLNIR cliffs: " + msg)


def build(code, spec_path):
    spec = json.load(open(spec_path, encoding="utf-8"))
    name = code if code.startswith("SM_") else f"SM_{code}_CliffTess"
    root = mesh_root(name)
    path = f"{root}/{name}"
    if eal.does_asset_exist(path):
        eal.delete_asset(path)
    mesh = unreal.AssetToolsHelpers.get_asset_tools().create_asset(name, root, unreal.StaticMesh, None)
    v = unreal.Vector
    # Default missing UV channels to zero UVs so compact heightfield/water specs
    # build without duplicating large per-corner zero arrays on disk.
    def uv_channel(key):
        if key not in spec:
            return [unreal.Vector2D(0.0, 0.0)] * len(spec["indices"])
        return [unreal.Vector2D(*t) for t in spec[key]]
    ok = unreal.MjolnirUIBuilderLibrary.build_static_mesh(
        mesh,
        [v(*p) for p in spec["positions"]],
        [v(*n) for n in spec["normals"]],
        spec["indices"],
        uv_channel("uv0"),
        uv_channel("uv1"),
        spec["sections"],
        [f"slot_{s}" for s in spec["slots"]],
        # `colors` (structure_chunks.py: CE's incident light, rgba) or the
        # grey weight (the cliffs' displacement fade).
        [unreal.LinearColor(*c) for c in spec["colors"]] if spec.get("colors")
        else [unreal.LinearColor(w, w, w, 1.0) for w in spec["weight"]],
        [v(*n) for n in spec.get("shade", [])],
    )
    if not ok:
        unreal.log_error(f"MJOLNIR cliffs: {code}: mesh not built")
        return
    # `lumen_cards` (structure_chunks.py): the mesh's Lumen card budget, so
    # the surface cache covers a cell's rooms (the default is 12).
    if spec.get("lumen_cards"):
        # (The commandlet has no editor subsystems; the static library works.)
        lib = unreal.EditorStaticMeshLibrary
        settings = lib.get_lod_build_settings(mesh, 0)
        settings.set_editor_property("max_lumen_mesh_cards", int(spec["lumen_cards"]))
        lib.set_lod_build_settings(mesh, 0, settings)
    nanite = mesh.get_editor_property("nanite_settings")
    nanite.set_editor_property("enabled", bool(spec.get("nanite", True)))
    mesh.set_editor_property("nanite_settings", nanite)
    want = spec.get("material", "M_CE_CliffTess")
    material = unreal.load_asset(want if want.startswith("/") else f"{ROOT}/{want}")
    for i in range(len(spec["slots"])):
        mesh.set_material(i, material)
    pad_z = float(spec.get("bounds_pad_z", 0.0))
    if pad_z > 0.0:
        mesh.set_editor_property("positive_bounds_extension", unreal.Vector(0.0, 0.0, pad_z))
        mesh.set_editor_property("negative_bounds_extension", unreal.Vector(0.0, 0.0, pad_z))
    eal.save_loaded_asset(mesh)
    log(f"{code}: {path}, {len(spec['indices']) // 3} triangle(s), slots {spec['slots']}, nanite "
        f"{mesh.get_editor_property('nanite_settings').get_editor_property('enabled')}")


def load_mesh_specs():
    """Read `NAME=PATH` entries from `MJ_CLIFF_MESHES` (semicolon-separated)
    and/or `MJ_CLIFF_MESHES_FILE` (newline-separated, avoids Windows' 32 KB
    environment-variable cap on maps with hundreds of Lumen cells)."""
    items = [s.strip() for s in os.environ.get("MJ_CLIFF_MESHES", "").split(";") if s.strip()]
    spec_file = os.environ.get("MJ_CLIFF_MESHES_FILE", "").strip()
    if spec_file:
        with open(spec_file, encoding="utf-8-sig") as fh:
            for line in fh:
                s = line.strip()
                if s and not s.startswith("#"):
                    items.append(s)
    return items


def prune_stale_lumen_meshes(code, keep_names):
    """Delete orphaned SM_<CODE>_Lumen_* or SM_<CODE>_ShadowShell meshes in
    /Game/MJOLNIR/Maps/<CODE>/Generated when re-gridding a UE5 Lumen cook."""
    gen_dir = f"/Game/MJOLNIR/Maps/{code}/Generated"
    if not eal.does_directory_exist(gen_dir):
        return
    keep = set(keep_names)
    lumen_prefix = f"SM_{code}_Lumen_"
    shell_name = f"SM_{code}_ShadowShell"
    for path in eal.list_assets(gen_dir, recursive=True, include_folder=False):
        asset_path = path.split(".")[0]
        base = asset_path.rsplit("/", 1)[-1]
        if (base.startswith(lumen_prefix) or base == shell_name) and base not in keep:
            eal.delete_asset(asset_path)


mesh_specs = load_mesh_specs()
for item in mesh_specs:
    code, spec_path = item.split("=", 1)
    build(code, spec_path)
# Original community maps must carry their own generated geometry. Assign
# only these meshes at higher priority than the shared CETrial directory;
# dependencies (the shared material masters) stay in the runtime package.
for code, chunk in OWNED.items():
    names = [item.split("=", 1)[0] for item in mesh_specs]
    names = [f"SM_{name}_CliffTess" if name == code else name for name in names
             if name == code or name.startswith(f"SM_{code}_")]
    prune_stale_lumen_meshes(code, names)
    meshes = [unreal.load_asset(f"{mesh_root(name)}/{name}") for name in names]
    if not meshes or any(mesh is None for mesh in meshes):
        raise RuntimeError(f"{code}: missing map-owned meshes")
    label_name = f"PAL_MJOLNIR_{code}_Meshes"
    label = unreal.load_asset(f"{ROOT}/{label_name}")
    if label is None:
        label = unreal.AssetToolsHelpers.get_asset_tools().create_asset(
            label_name, ROOT, unreal.PrimaryAssetLabel, unreal.DataAssetFactory())
    rules = label.get_editor_property("rules")
    rules.set_editor_property("chunk_id", int(chunk))
    rules.set_editor_property("priority", 100)
    rules.set_editor_property("apply_recursively", False)
    rules.set_editor_property("cook_rule", unreal.PrimaryAssetCookRule.ALWAYS_COOK)
    label.set_editor_property("rules", rules)
    label.set_editor_property("label_assets_in_my_directory", False)
    label.set_editor_property("explicit_assets", meshes)
    eal.save_loaded_asset(label)
log("built")
