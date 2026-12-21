"""Inspect the actual staged CU5 demo. No game install or asset extraction required."""

import argparse
import struct
import sys
from collections import Counter
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "tools" / "iostore"))
import zen_class as zen

ROOT = "MJOLNIR/Director/Signal/"
STEM = "pakchunk22051-Windows"
SCENES = {
    "LS_" + shot + suffix: int(shot != "Standby")
    for shot in ("Arrival", "Standby", "Departure")
    for suffix in ("", "_B")
}
MATERIALS = {
    "M_" + name
    for name in ("Amber", "Saffron", "Graphite", "Optic", "Porcelain", "Titanium")
}


def check(stage, oodle):
    index = zen.load_container(stage / (STEM + ".utoc"))
    scripts = zen.load_script_objects(stage, oodle)
    if index.mount_point != "../../../Meteorite/Content/":
        raise ValueError("Unexpected mount point")
    expected = (
        set(SCENES)
        | MATERIALS
        | {
            "Relay",
            "Relay_Skeleton",
            "BP_Relay",
            "A_Relay",
            "A_RelayB",
            "S_Arrival",
            "S_Departure",
        }
    )
    shader = "ShaderArchive-Meteorite_Chunk22051-PCD3D_SM6-PCD3D_SM6.ushaderbytecode"
    sound_data = {ROOT + cue + ".ubulk" for cue in ("S_Arrival", "S_Departure")}
    paths = {ROOT + leaf + ".uasset" for leaf in expected} | sound_data | {shader}
    if set(index.files) != paths:
        raise ValueError(
            f"Unexpected or missing paths in the container: {paths ^ set(index.files)}"
        )
    for path in sound_data:
        if not zen.read_chunk(index, index.chunks[index.files[path]], None, [oodle]):
            raise ValueError(f"Missing audio data for {path}")
    if (stage / (STEM + ".pak")).stat().st_size != 339:
        raise ValueError("Expected the empty UAT stub for this chunk")
    for leaf in sorted(expected):
        entry = index.files[ROOT + leaf + ".uasset"]
        data = zen.read_chunk(index, index.chunks[entry], None, [oodle])
        h = struct.unpack_from("<IIIIIIiiiiiii", data)
        symbols = Counter(
            scripts.get(struct.unpack_from("<Q", data, pos + 32)[0], "").split("/")[-1]
            for pos in range(h[8], h[9], zen.EXPORT_MAP_ENTRY_SIZE)
        )
        packages = zen.load_name_batch(data, h[12])[0] if 0 < h[12] < h[1] else []
        imports = {
            a.rsplit("/", 1)[-1] for a in packages if a.startswith("/Game/" + ROOT)
        }
        if leaf in SCENES:
            film = SCENES[leaf]
            cuts = film + int(leaf.startswith("LS_Arrival"))
            # The root possessable names in these cooked scenes are FStrings.
            for role, count in (("Player", film), ("Relay", 1)):
                marker = struct.pack("<I", len(role) + 1) + role.encode() + b"\0"
                if data.count(marker) != count:
                    raise ValueError(f"Unexpected {role} role count in {leaf}")
            if any(
                p.startswith("/Game/") and not p.startswith("/Game/" + ROOT)
                for p in packages
            ):
                raise ValueError(f"External game asset in {leaf}")
            required = {
                "LevelSequence": 1,
                "MovieSceneSkeletalAnimationTrack": 1,
                "MovieSceneAudioTrack": film,
                "MovieSceneCameraCutTrack": film,
                "MovieSceneCameraCutSection": cuts,
                "MovieSceneSpawnTrack": cuts + 1,
                "MovieScene3DTransformTrack": cuts + 1,
                "MovieSceneMediaTrack": 0,
            }
            refs = {"A_RelayB" if leaf.endswith("_B") else "A_Relay", "Relay"}
            if cuts:
                refs.add("S_" + leaf.split("_")[1])
            if any(symbols[k] != v for k, v in required.items()) or imports != refs:
                raise ValueError(
                    f"Wrong tracks or references in {leaf}: {symbols}, {imports}"
                )
            print(
                f"{leaf} | cameras {cuts} | Player roles {film} | audio tracks {film} | skeletal animation, no movie"
            )
        if leaf == "Relay" and imports != MATERIALS | {"Relay_Skeleton"}:
            raise ValueError(f"Incomplete skeletal mesh references: {imports}")
        if leaf.startswith("A_") and (
            symbols["AnimSequence"] != 1 or "Relay_Skeleton" not in imports
        ):
            raise ValueError("Missing animation or skeleton")
        if leaf.startswith("S_") and symbols["SoundWave"] != 1:
            raise ValueError(f"Missing sound wave in {leaf}")
        if leaf == "BP_Relay" and not symbols["BlueprintGeneratedClass"]:
            raise ValueError("No cooked Blueprint class")
    print(f"Verified {len(expected)} assets and the Signal shader library")


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("stage", type=Path)
    parser.add_argument("oodle", type=Path)
    opts = parser.parse_args()
    check(opts.stage, opts.oodle)
