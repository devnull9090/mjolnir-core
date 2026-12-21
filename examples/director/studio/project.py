"""Stage a minimal Signal Studio project. Never run the input project's scripts or copy its settings."""

import argparse
import json
import shutil
import stat
from pathlib import Path
from zipfile import ZIP_DEFLATED, ZipFile, ZipInfo

from privacy import audit

PROJECT = "SignalStudio.uproject"
ROOT = Path("Content/MJOLNIR/Director")
SEQUENCES = [
    f"LS_{scene}{suffix}"
    for scene in ("Arrival", "Standby", "Departure")
    for suffix in ("", "_B")
]
ASSETS = {
    *SEQUENCES,
    "Relay",
    "Relay_Skeleton",
    "BP_Relay",
    "A_Relay",
    "A_RelayB",
    "S_Arrival",
    "S_Departure",
    "PAL_Signal",
    *(
        "M_" + swatch
        for swatch in ("Amber", "Graphite", "Optic", "Porcelain", "Saffron", "Titanium")
    ),
}
CUES = ("Relay.fbx", "A_RelayB.fbx", "S_Arrival.wav", "S_Departure.wav")
GAME = [ROOT / "Signal" / (name + ".uasset") for name in sorted(ASSETS)]
FILES = [
    *GAME,
    ROOT / "Preview.umap",
    ROOT / "Preview_Departure.umap",
    *(Path("SourceArt") / clip for clip in CUES),
]
HERE = Path(__file__).resolve().parent
TEMPLATE = {
    PROJECT: (HERE / "project.json").read_bytes(),
    "Config/DefaultEngine.ini": (HERE / "engine.txt").read_bytes(),
    "README.md": (HERE / "STUDIO.md").read_bytes(),
    "LICENSE": (HERE.parents[2] / "LICENSE").read_bytes(),
}


def source_file(root, relative):
    path = root
    for part in relative.parts:
        path = path / part
        if (
            path.is_symlink()
            or getattr(path.lstat(), "st_file_attributes", 0)
            & stat.FILE_ATTRIBUTE_REPARSE_POINT
        ):
            raise ValueError(f"Linked file or directory in {relative}")
    if (
        not path.is_file()
        or not path.stat().st_size
        or not path.resolve().is_relative_to(root)
    ):
        raise ValueError(f"Missing or invalid {relative}")
    return path


def stage(project, target):
    root = project.resolve()
    if root.is_file():
        if root.name != PROJECT:
            raise ValueError("Choose SignalStudio.uproject or its folder")
        root = root.parent
    descriptor = json.loads(
        source_file(root, Path(PROJECT)).read_text(encoding="utf-8-sig")
    )
    if descriptor.get("EngineAssociation") != "5.5":
        raise ValueError("Use the UE 5.5 Signal Studio sample")
    sources = {relative: source_file(root, relative) for relative in FILES}
    # Never silently omit newly added content in the game asset directory.
    content = root / ROOT / "Signal"
    if set(content.iterdir()) != {root / name for name in GAME}:
        raise ValueError(
            "Unexpected files in the Signal folder. Work in a copy with just the 20 template assets."
        )
    target.mkdir(parents=True, exist_ok=False)
    for relative, path in sources.items():
        (target / relative).parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(path, target / relative)
    for relative, data in TEMPLATE.items():
        (target / relative).parent.mkdir(parents=True, exist_ok=True)
        (target / relative).write_bytes(data)
    print(
        "Staged 20 assets, two preview maps and four source files. Using clean project settings."
    )


def export(project, output):
    # UE can add machine-generated settings on startup. Regenerate the four
    # plain files on export, even if the validation commandlet touched them.
    project = project.resolve()
    members = {
        name.as_posix(): source_file(project, name).read_bytes() for name in FILES
    }
    members.update(TEMPLATE)
    for name, data in members.items():
        audit(name, data)
    if output is None:
        print("All 30 editor files passed the export checks")
        return
    with ZipFile(output, "x", compression=ZIP_DEFLATED) as archive:
        for name, data in sorted(members.items()):
            info = ZipInfo("SignalStudio/" + name, (2026, 1, 1, 0, 0, 0))
            info.compress_type = ZIP_DEFLATED
            archive.writestr(info, data)
    with ZipFile(output) as archive:
        if archive.testzip() or len(archive.namelist()) != len(members):
            raise ValueError("Bad archive")
        for name, data in members.items():
            if archive.read("SignalStudio/" + name) != data:
                raise ValueError("Archive verification failed")
    print(
        "Checked 30 editor project members. Review the art and recordings manually before sharing."
    )


def cook(project, kit):
    # Only the content folder with the primary asset label belongs in the
    # game. No preview level, project file or source art reaches the cook.
    project = project.resolve()
    destination = kit / ROOT / "Signal"
    destination.mkdir(parents=True, exist_ok=False)
    for relative in GAME:
        shutil.copyfile(source_file(project, relative), kit / relative)


def scenes(stage, destination):
    """Write the cooked content only. The CLI and launcher supply the empty pak."""
    files = {}
    for ext in ("utoc", "ucas"):
        path = source_file(stage, Path("pakchunk22051-Windows." + ext))
        data = path.read_bytes()
        audit(path.name, data)
        files["pakchunk22051-MJOLNIRSignal_P." + ext] = data
    destination.mkdir(parents=True, exist_ok=False)
    for name, data in files.items():
        path = destination / name
        path.write_bytes(data)
        if path.read_bytes() != data:
            raise ValueError("Cooked file changed during export")
    print("Verified the scene pair. Install the signed director separately.")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "action", choices=("stage", "export", "cook", "audit", "scenes")
    )
    parser.add_argument("project", type=Path)
    parser.add_argument("target", type=Path, nargs="?")
    args = parser.parse_args()
    if (args.action == "audit") != (args.target is None):
        parser.error("Only audit takes no destination")
    {"stage": stage, "export": export, "cook": cook, "audit": export, "scenes": scenes}[
        args.action
    ](args.project, args.target)
