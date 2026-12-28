"""Resolve map cooks without breaking UE shader-library mount names."""
import json
from pathlib import Path


def _missing_materials(spec, code, directory, stem):
    from machine_instances import listing
    files = listing(directory, stem)
    chunk = spec["chunk"]
    root = f"MJOLNIR/Maps/{code.upper()}"
    required = {f"{root}/Textures/{image}" for image in spec.get("h2_stencil_textures", [])}
    if spec.get("h2_sun_flare") or spec.get("h2_prop_glow"):
        required.add(f"ShaderArchive-Meteorite_Chunk{chunk}-PCD3D_SM6-PCD3D_SM6")
    if spec.get("h2_sun_flare"):
        required.update({f"{root}/Materials/M_H2_SunFlare", f"{root}/Textures/{spec['h2_sun_flare']}"})
    if spec.get("h2_prop_glow"):
        owned = f"{root}/Materials/M_CE_PropLit"
        required.add(owned)
        required.update(f"{root}/Materials/T_H2_Prop{k}" for k in ("White", "Grey", "Flat"))
        required.update(f"{root}/Textures/{image}" for image in spec["h2_prop_glow"])
        if any(path.rsplit("/", 1)[-1] == "M_CE_PropLit" and path != owned for path in files):
            raise ValueError(f"pakchunk{chunk} imported the runtime M_CE_PropLit")
    return sorted(required - files)


def cooked_map_container(conversion, code, *, staged=None, refresh=None):
    conversion = Path(conversion)
    spec_path = conversion / "materials.spec.json"
    spec = json.loads(spec_path.read_text(encoding="utf-8")) if spec_path.is_file() else {}
    sun = spec.get("h2_sun_flare")
    glow = spec.get("h2_prop_glow")
    stencils = spec.get("h2_stencil_textures")
    if glow:
        from ce_material_spec import cook_chunk
        if spec.get("root") != f"/Game/MJOLNIR/Maps/{code.upper()}" or spec.get("chunk") != cook_chunk(code):
            raise ValueError(f"Prop glow belongs to another map or cook chunk: {code}")
    chunk = int(spec["chunk"]) if spec.get("authored_surfaces") or sun or glow else 985
    if chunk <= 0:
        raise ValueError("Authored materials need a positive cook chunk")
    if (sun or glow or stencils) and staged is not None:
        # Texture-only conversions keep the legacy mount name. Their
        # staged files are still in the map's own numbered chunk.
        staged_chunk = spec["chunk"]
        missing = _missing_materials(spec, code, staged, f"pakchunk{staged_chunk}-")
        if missing:
            kind = "sun flare" if sun and not (glow or stencils) else "Halo 2 material"
            raise ValueError(f"Missing {kind} cook assets in pakchunk{staged_chunk}: {missing}")

    stem = f"pakchunk{chunk}-MJOLNIRCOOK-{code}_P"
    if refresh is not None and (Path(refresh) / f"{stem}.utoc").is_file():
        # A previous refresh can have the same number but lack a new
        # prop master or stencil. Keep the verified conversion in that case.
        if not (glow or stencils) or not _missing_materials(spec, code, refresh, stem):
            return Path(refresh) / stem
    return conversion / stem
