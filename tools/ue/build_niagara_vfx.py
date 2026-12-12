"""Build the native 343-fork `/Game/MJOLNIR/VFX/NS_CE_*` Niagara VFX container.

Clones verified shipped `NiagaraSystem` donors from `pakchunk0-Windows.utoc`
via `mjolnir ue clone --append` into `pakchunk984-MJOLNIRVFX_P.{utoc,ucas,pak}`
and optionally installs all three container files into `Meteorite/Content/Paks`.
"""

import argparse
import os
import shutil
import subprocess
import sys
from pathlib import Path

CONTAINER_NAME = "pakchunk984-MJOLNIRVFX_P"
DONORS = (
    ("NS_PNW_WaterfallSplash_01", "/Game/MJOLNIR/VFX/NS_CE_Waterfall"),
    ("NS_BigAngleDoor_Steam", "/Game/MJOLNIR/VFX/NS_CE_Steam"),
    ("NS_Elec_PeriodicSparks", "/Game/MJOLNIR/VFX/NS_CE_Sparks"),
    ("NS_B30_ForStructure_CoreBeam", "/Game/MJOLNIR/VFX/NS_CE_TeleporterBeam"),
    ("NS_A30_Lightbridge_Lines", "/Game/MJOLNIR/VFX/NS_CE_EnergyRibbon"),
    ("NS_Flare_Simplified", "/Game/MJOLNIR/VFX/NS_CE_LensFlare"),
    ("NS_Cov_AmbientExplo_Med", "/Game/MJOLNIR/VFX/NS_CE_Explosion"),
)


def repo_root() -> Path:
    return Path(__file__).resolve().parents[2]


def find_mjolnir_exe(root: Path) -> Path:
    for candidate in (
        os.environ.get("MJOLNIR"),
        root / "target" / "release" / "mjolnir.exe",
        root / "target" / "release" / "mjolnir",
        root / "target" / "debug" / "mjolnir.exe",
        root / "target" / "debug" / "mjolnir",
    ):
        if candidate and Path(candidate).is_file():
            return Path(candidate)
    raise FileNotFoundError("mjolnir executable not found; build target/release/mjolnir first")


def resolve_paks(explicit: str | None) -> Path:
    for cand in (
        explicit,
        os.environ.get("HCE_PAKS"),
        r"C:\Program Files (x86)\Steam\steamapps\common\Halo Campaign Evolved\Meteorite\Content\Paks",
    ):
        if cand and Path(cand).is_dir():
            return Path(cand)
    raise FileNotFoundError("Meteorite Content/Paks directory not found; pass --paks or set HCE_PAKS")


def build_vfx_container(paks: Path, out_dir: Path, install: bool) -> None:
    root = repo_root()
    exe = find_mjolnir_exe(root)
    out_dir.mkdir(parents=True, exist_ok=True)
    for ext in ("utoc", "ucas", "pak"):
        stale = out_dir / f"{CONTAINER_NAME}.{ext}"
        if stale.exists():
            stale.unlink()

    for idx, (donor, target_asset) in enumerate(DONORS):
        cmd = [
            str(exe),
            "ue",
            "clone",
            "--paks",
            str(paks),
            "--package",
            donor,
            "--as",
            target_asset,
            "--out-dir",
            str(out_dir),
            "--name",
            CONTAINER_NAME,
        ]
        if idx > 0:
            cmd.append("--append")
        subprocess.run(cmd, check=True)

    if install:
        for ext in ("utoc", "ucas", "pak"):
            src = out_dir / f"{CONTAINER_NAME}.{ext}"
            if not src.is_file():
                raise FileNotFoundError(f"missing built container file: {src}")
            shutil.copy2(src, paks / src.name)
        print(f"installed {CONTAINER_NAME} ({len(DONORS)} NiagaraSystems) -> {paks}")


def main() -> int:
    parser = argparse.ArgumentParser(description="Build and install pakchunk984-MJOLNIRVFX_P")
    parser.add_argument("--paks", default=None, help="Path to Meteorite/Content/Paks (or $HCE_PAKS)")
    parser.add_argument(
        "--out-dir",
        default=None,
        help="Staging Paks directory (defaults to unreal/MJOLNIRMaterials/Saved/StagedBuilds/Windows/Meteorite/Content/Paks)",
    )
    parser.add_argument("--install", action="store_true", help="Copy built container files into HCE_PAKS")
    args = parser.parse_args()

    root = repo_root()
    paks = resolve_paks(args.paks)
    out_dir = (
        Path(args.out_dir)
        if args.out_dir
        else root / "unreal" / "MJOLNIRMaterials" / "Saved" / "StagedBuilds" / "Windows" / "Meteorite" / "Content" / "Paks"
    )
    build_vfx_container(paks, out_dir, args.install)
    return 0


if __name__ == "__main__":
    sys.exit(main())
