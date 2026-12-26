"""Resolve map cooks without breaking UE shader-library mount names."""
import json
from pathlib import Path


def cooked_map_container(conversion, code, *, staged=None):
    conversion = Path(conversion)
    spec_path = conversion / "materials.spec.json"
    chunk = 985
    if spec_path.is_file():
        spec = json.loads(spec_path.read_text(encoding="utf-8"))
        if spec.get("authored_surfaces") or spec.get("h2_sun_flare"):
            chunk = int(spec["chunk"])
            if chunk <= 0:
                raise ValueError("Authored materials need a positive cook chunk")
            if spec.get("h2_sun_flare") and staged is not None:
                # A missing graph or a texture-only stale cook would leave
                # the reflection quads without their required material.
                from machine_instances import listing
                files = listing(staged, f"pakchunk{chunk}-")
                root = f"MJOLNIR/Maps/{code.upper()}"
                required = {f"{root}/Materials/M_H2_SunFlare",
                            f"{root}/Textures/{spec['h2_sun_flare']}",
                            f"ShaderArchive-Meteorite_Chunk{chunk}-PCD3D_SM6-PCD3D_SM6"}
                missing = sorted(required - files)
                if missing:
                    raise ValueError(f"Missing sun flare cook assets in pakchunk{chunk}: {missing}")
    return conversion / f"pakchunk{chunk}-MJOLNIRCOOK-{code}_P"
