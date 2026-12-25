"""Make everything that build_podium_stage.py takes into Unreal, from nothing.

    python make.py [step ...] [--cpu]

With no step named it does them all, in order: planet and ring (Blender, about
a minute each), picture, sheen, meshes (Blender bakes their shading; what it
notes in the picture's file is taken out again) and steel.
The first two are kept in out/podium, everything else goes beside this file.
`picture` needs both of those and `sheen` the picture; `meshes` and `steel`
stand alone.

Needs numpy, scipy, Pillow, Node and Blender 5 (or its path in BLENDER).
preview.py then shows the stage as the game will.
"""
import glob
import os
import subprocess
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
WORK = HERE.parents[1] / "out/podium"
MESHES, FLOOR = HERE / "podium_meshes.json.gz", HERE / "T_MJPodiumDeckFloor.png"
SPACE, SHEEN = HERE / "T_MJPodiumSpace.png", HERE / "T_MJPodiumSheen.png"
BAKED, CLEAN = WORK / "floor_map.png", HERE.parents[1] / "scripts/strip-render-metadata.mjs"
STEPS = {
    "planet": [("blender", "render_space.py", WORK, "1.0", "planet")],
    "ring": [("blender", "render_space.py", WORK, "1.0", "ring")],
    "picture": [("python", "compose_space.py", WORK, SPACE)],
    "sheen": [("python", "sheen.py", SPACE, SHEEN)],
    "meshes": [("python", "deck.py", MESHES), ("blender", "bake_deck.py", MESHES, BAKED), ("node", CLEAN, BAKED, FLOOR)],
    "steel": [("python", "deck_textures.py", HERE)],
}


def blender():
    found = os.environ.get("BLENDER") or max(glob.glob("C:/Program Files/Blender Foundation/Blender 5.*/blender.exe"), default=None)
    if not found:
        raise SystemExit("Blender 5 was not found; give its path in BLENDER")
    return found


def main(given):
    wanted = [a for a in given if not a.startswith("--")] or list(STEPS)
    unknown = [a for a in wanted if a not in STEPS]
    if unknown:
        raise SystemExit(f"no such step: {', '.join(unknown)}; there are {', '.join(STEPS)}")
    WORK.mkdir(parents=True, exist_ok=True)
    for step, (tool, script, *rest) in ((name, part) for name in STEPS if name in wanted for part in STEPS[name]):
        rest = [str(r) for r in rest]
        if tool == "blender":
            command = [blender(), "--background", "--factory-startup", "--python-exit-code", "1", "--python", str(HERE / script), "--", *rest]
            command += ["--cpu"] * ("--cpu" in given)
        else:
            command = [sys.executable if tool == "python" else tool, str(HERE / script), *rest]
        print("==", step, script, flush=True)
        subprocess.run(command, check=True)


if __name__ == "__main__":
    main(sys.argv[1:])
