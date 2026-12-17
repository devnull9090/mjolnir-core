"""Day-0 one-shot orchestrator for Halo Campaign Evolved game updates.

Runs every verification and diff step against a newly updated install and the
previous snapshot in `D:/hce-snapshots`, continuing through individual tool
errors so one broken binary signature never hides the rest of the findings, and
emits a consolidated `<out>/update_digest.md` report for post-drafting and
mod porting.

Usage:
    python tools/diff/update_gather.py --out <scratch>/day0
    python tools/diff/update_gather.py --install "<steam dir>" --old-version <old> --out <scratch>/day0
"""

from __future__ import annotations

import argparse
import hashlib
import json
import re
import subprocess
import sys
import time
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[2]
DEFAULT_INSTALL = Path(r"C:\Program Files (x86)\Steam\steamapps\common\Halo Campaign Evolved")
DEFAULT_STORE = Path(r"D:\hce-snapshots")
DEFAULT_STAGE = Path(r"D:\hce-prev")
SHIPPED_PAK_NAME_RE = re.compile(
    r"^(?:global\.(?:utoc|ucas)|pakchunk\d+(?:optional)?-(?:windows|wingdk)\.(?:pak|utoc|ucas|sig))$",
    re.IGNORECASE,
)


def run_step(
    records: list[dict],
    name: str,
    cmd: list[str],
    log_path: Path,
    allowed_rcs: tuple[int, ...] = (0,),
) -> int:
    t0 = time.monotonic()
    log_path.parent.mkdir(parents=True, exist_ok=True)
    proc = subprocess.run(cmd, cwd=REPO_ROOT, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, errors="replace")
    dt = time.monotonic() - t0
    log_path.write_text(proc.stdout, encoding="utf-8")
    ok = proc.returncode in allowed_rcs
    records.append(
        {
            "name": name,
            "ok": ok,
            "returncode": proc.returncode,
            "seconds": round(dt, 2),
            "cmd": " ".join(cmd),
            "log": str(log_path),
        }
    )
    print(f"[{'OK' if ok else 'WARN'}] {name} (rc={proc.returncode}, {dt:.1f}s)")
    return proc.returncode


def check_pak_names(paks_dir: Path) -> list[str]:
    """Flag container filenames under Paks that `unsupported.rs` wouldn't recognize."""
    warnings: list[str] = []
    if not paks_dir.is_dir():
        return [f"Missing Paks directory: {paks_dir}"]
    for p in sorted(paks_dir.iterdir()):
        if not p.is_file():
            continue
        if p.suffix.lower() not in (".pak", ".utoc", ".ucas", ".sig"):
            continue
        low = p.name.lower()
        if "mjolnir" in low or low.endswith(("_p.pak", "_p.utoc", "_p.ucas", "_p.sig")):
            continue
        if not SHIPPED_PAK_NAME_RE.match(p.name):
            warnings.append(p.name)
    return warnings


def manifest_source(store: Path, previous: Path, digest: str) -> Path | None:
    """Resolve the measured source binary for the manifest, even after a hotfix."""
    if not re.fullmatch(r"[0-9a-fA-F]{64}", digest):
        return None
    digest = digest.upper()
    for source in (previous, store / "objects" / digest[:2] / digest):
        if source.is_file():
            hasher = hashlib.sha256()
            with source.open("rb") as stream:
                for block in iter(lambda: stream.read(1024 * 1024), b""):
                    hasher.update(block)
            if hasher.hexdigest().upper() == digest:
                return source
    return None


def field_coverage_warning(changed: list[dict]) -> str | None:
    limited = sum(bool(row.get("truncated")) for row in changed)
    if limited:
        return (f"- Field comparisons reached their limit for {limited} of {len(changed)} changed tags. "
                "Verify individual fields before inferring gameplay changes.")
    return None


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--install", type=Path, default=DEFAULT_INSTALL)
    ap.add_argument("--old-version", default="")
    ap.add_argument("--new-version", default="")
    ap.add_argument("--store", type=Path, default=DEFAULT_STORE)
    ap.add_argument("--stage", type=Path, default=DEFAULT_STAGE)
    ap.add_argument("--out", type=Path, required=True)
    ap.add_argument("--mjolnir", type=Path, default=REPO_ROOT / "target/release/mjolnir.exe")
    ap.add_argument("--manifest", type=Path, default=REPO_ROOT / "config/cu4_rva_manifest.json")
    ap.add_argument("--skip-snapshot", action="store_true")
    ap.add_argument("--skip-tagdiff", action="store_true")
    ap.add_argument("--skip-validate", action="store_true")
    args = ap.parse_args()

    out = args.out
    logs = out / "logs"
    out.mkdir(parents=True, exist_ok=True)
    steps: list[dict] = []

    lock_path = REPO_ROOT / "config/hce-build.lock.json"
    old_version = args.old_version
    if not old_version and lock_path.exists():
        old_version = json.loads(lock_path.read_text(encoding="utf-8")).get("version", "")

    py = sys.executable
    paks_new = args.install / "Meteorite/Content/Paks"
    exe_new = args.install / "Meteorite/Binaries/Win64/HaloCampaignEvolved.exe"
    sim_new = args.install / "Meteorite/Binaries/Win64/HaloSimulation_tag_release.dll"

    # 1. Quick binaries-only fingerprint
    bin_lock_path = out / "binaries_lock.json"
    rc = run_step(
        steps,
        "build_lock_binaries",
        [py, "tools/build_lock.py", str(args.install), "--binaries-only", "--out", str(bin_lock_path)],
        logs / "01_build_lock_binaries.log",
    )
    new_version = args.new_version
    if not new_version and rc == 0 and bin_lock_path.exists():
        new_version = json.loads(bin_lock_path.read_text(encoding="utf-8")).get("version", "")

    unrecognized_paks = check_pak_names(paks_new)

    # 2. Snapshot & file diff + materialize previous build
    if not args.skip_snapshot and new_version:
        snap_cmd = [
            py,
            "tools/game_snapshot.py",
            "--store",
            str(args.store),
            "snapshot",
            str(args.install),
            "--version",
            new_version,
            "--lock-out",
            str(out / "new-build.lock.json"),
        ]
        if old_version:
            snap_cmd.extend(["--diff-against", old_version, "--diff-json", str(out / "file_diff.json")])
        run_step(steps, "snapshot_and_diff", snap_cmd, logs / "02_snapshot.log")
        run_step(
            steps,
            "snapshot_verify",
            [py, "tools/game_snapshot.py", "--store", str(args.store), "verify", new_version],
            logs / "02b_snapshot_verify.log",
        )

    if old_version:
        # materialize accepts one --only. A repeated option silently discarded
        # Paks, skipping both asset reports or comparing an earlier checkout.
        for label, folder in (("paks", "Meteorite/Content/Paks"), ("binaries", "Meteorite/Binaries/Win64")):
            run_step(
                steps,
                f"materialize_prev_{label}",
                [py, "tools/game_snapshot.py", "--store", str(args.store), "materialize",
                 old_version, str(args.stage), "--only", folder, "--clean"],
                logs / f"03_materialize_prev_{label}.log",
            )

    paks_old = args.stage / "Meteorite/Content/Paks"
    exe_old = args.stage / "Meteorite/Binaries/Win64/HaloCampaignEvolved.exe"
    sim_old = args.stage / "Meteorite/Binaries/Win64/HaloSimulation_tag_release.dll"

    # 3. Tag diff & UE diff
    if not args.skip_tagdiff and paks_old.is_dir():
        run_step(
            steps,
            "mjolnir_tagdiff",
            [
                str(args.mjolnir),
                "tagdiff",
                "--paks-a",
                str(paks_old),
                "--paks-b",
                str(paks_new),
                "--label-a",
                old_version,
                "--label-b",
                new_version,
                "--json",
                str(out / "tagdiff.json"),
            ],
            logs / "04_tagdiff.log",
        )

    if paks_old.is_dir():
        run_step(
            steps,
            "mjolnir_uediff",
            [
                str(args.mjolnir),
                "uediff",
                "--paks-a",
                str(paks_old),
                "--paks-b",
                str(paks_new),
                "--label-a",
                old_version,
                "--label-b",
                new_version,
                "--json",
                str(out / "uediff.json"),
            ],
            logs / "05_uediff.log",
        )

    # 4. Defs + Console extraction & diffs
    new_defs = out / "tag-definitions.json"
    run_step(
        steps,
        "mjolnir_defs",
        [str(args.mjolnir), "defs", "--paks", str(paks_new), "--build", new_version, "--out", str(new_defs)],
        logs / "06_defs.log",
    )
    if new_defs.exists() and (REPO_ROOT / "defs/hce/tag-definitions.json").exists():
        run_step(
            steps,
            "defs_diff",
            [
                py,
                "tools/diff/defs_diff.py",
                "defs/hce/tag-definitions.json",
                str(new_defs),
                "--json",
                str(out / "defs_diff.json"),
                "--md",
                str(out / "defs_diff.md"),
            ],
            logs / "06b_defs_diff.log",
        )

    new_console = out / "console.json"
    run_step(
        steps,
        "mjolnir_console",
        [str(args.mjolnir), "console", "--dll", str(sim_new), "--build", new_version, "--out", str(new_console)],
        logs / "07_console.log",
    )
    if new_console.exists() and (REPO_ROOT / "defs/hce/console.json").exists():
        run_step(
            steps,
            "console_diff",
            [
                py,
                "tools/diff/console_diff.py",
                "defs/hce/console.json",
                str(new_console),
                "--json",
                str(out / "console_diff.json"),
                "--md",
                str(out / "console_diff.md"),
            ],
            logs / "07b_console_diff.log",
            allowed_rcs=(0, 1),
        )

    # 5. Validate & Roundtrip
    if not args.skip_validate:
        run_step(
            steps,
            "mjolnir_validate",
            [str(args.mjolnir), "validate", "--all", "--verbose", "--paks", str(paks_new)],
            logs / "08_validate.log",
            allowed_rcs=(0, 1),
        )
        run_step(
            steps,
            "mjolnir_roundtrip",
            [str(args.mjolnir), "roundtrip", "--verbose", "--paks", str(paks_new)],
            logs / "09_roundtrip.log",
            allowed_rcs=(0, 1),
        )

    # 6. PE diffs & port_all
    if sim_old.is_file() and sim_new.is_file():
        run_step(
            steps,
            "pe_diff_sim",
            [
                py,
                "tools/pe/pe_diff.py",
                str(sim_old),
                str(sim_new),
                "--json",
                str(out / "pe_diff_sim.json"),
                "--md",
                str(out / "pe_diff_sim.md"),
            ],
            logs / "10_pe_diff_sim.log",
        )
    if exe_old.is_file() and exe_new.is_file():
        run_step(
            steps,
            "pe_diff_exe",
            [
                py,
                "tools/pe/pe_diff.py",
                str(exe_old),
                str(exe_new),
                "--json",
                str(out / "pe_diff_exe.json"),
                "--md",
                str(out / "pe_diff_exe.md"),
            ],
            logs / "11_pe_diff_exe.log",
        )
    if exe_old.is_file() and sim_old.is_file() and exe_new.is_file() and sim_new.is_file():
        pins = json.loads(args.manifest.read_text(encoding="utf-8"))["pins"]
        src_exe = manifest_source(args.store, exe_old, pins["exe"]["sha256"])
        src_sim = manifest_source(args.store, sim_old, pins["sim"]["sha256"])
        if src_exe and src_sim:
            base_args = ["--manifest", str(args.manifest), "--old-exe", str(src_exe), "--old-sim", str(src_sim)]
        else:
            print("[WARN] Missing the manifest's exact source build. Running pattern checks only.")
            base_args = ["--patterns-only"]
        run_step(
            steps,
            "port_all",
            [
                py,
                "tools/pe/port_all.py",
                *base_args,
                "--new-exe",
                str(exe_new),
                "--new-sim",
                str(sim_new),
                "--json",
                str(out / "port_all.json"),
                "--md",
                str(out / "port_all.md"),
            ],
            logs / "12_port_all.log",
            allowed_rcs=(0, 1),
        )

    # Build consolidated digest markdown
    digest_lines = [
        "# MJOLNIR Game Update Digest",
        "",
        f"- **Previous build:** `{old_version or 'unknown'}`",
        f"- **New build:** `{new_version or 'unknown'}`",
        f"- **Install:** `{args.install}`",
        "",
        "## Alerts & Compatibility Checks",
        "",
    ]
    if unrecognized_paks:
        digest_lines.append(
            f"- **WARNING (`unsupported.rs`):** Unrecognized shipped pak filenames found in Paks: {', '.join(unrecognized_paks)}"
        )
    else:
        digest_lines.append("- Shipped pak filenames match `unsupported.rs` allowlist.")

    def load_json_opt(p: Path) -> dict | None:
        return json.loads(p.read_text(encoding="utf-8")) if p.exists() else None

    if cdiff := load_json_opt(out / "console_diff.json"):
        crits = cdiff.get("runtime_critical_failures", [])
        if crits:
            digest_lines.append(f"- **CRITICAL (`console_diff`):** {len(crits)} runtime HS functions missing/stubbed -> inspect `mjolnir-sim-cabi` rescue!")
        else:
            digest_lines.append(f"- Runtime-critical HS functions: {cdiff['runtime_critical_checked']}/{cdiff['runtime_critical_checked']} live.")

    if pall := load_json_opt(out / "port_all.json"):
        ps = pall["pattern_summary"]
        if not pall.get("old_exe") or not pall.get("old_sim"):
            digest_lines.append("- **WARNING:** Pattern checks only. The manifest's source binaries were unavailable.")
        digest_lines.append(
            f"- Patterns: {ps['ok']}/{ps['active_total']} unique (+{ps['expected_patched_only']} patched-only), {ps['boundary_failures']} stolen-byte issues."
        )

    if ddiff := load_json_opt(out / "defs_diff.json"):
        digest_lines.append(
            f"- Tag schema: +{len(ddiff['added_groups'])}/-{len(ddiff['removed_groups'])} groups, {len(ddiff['version_changes'])} version bumps, {len(ddiff['schema_changes'])} struct edits."
        )

    if tdiff := load_json_opt(out / "tagdiff.json"):
        digest_lines.append(
            f"- Tags: +{len(tdiff['added'])} added, -{len(tdiff['removed'])} removed, {len(tdiff['changed'])} changed ({tdiff.get('substantive_changed', 0)} substantive, {tdiff.get('cook_noise_changed', 0)} cook noise)."
        )

        if warning := field_coverage_warning(tdiff["changed"]):
            digest_lines.append(warning)

    if udiff := load_json_opt(out / "uediff.json"):
        io = udiff["iostore"]
        so = udiff["script_objects"]
        digest_lines.append(
            f"- Non-tag UE assets: +{len(io['added'])} / -{len(io['removed'])} / {len(io['size_changed'])} resized; ScriptObjects: +{len(so['added'])} / -{len(so['removed'])}; `.locres` tables changed: {len(udiff['locres'])}."
        )

    digest_lines.extend(["", "## Pipeline Execution Summary", ""])
    for s in steps:
        digest_lines.append(f"- `{s['name']}`: {'OK' if s['ok'] else 'WARN'} (rc={s['returncode']}, {s['seconds']}s)")

    digest_path = out / "update_digest.md"
    digest_path.write_text("\n".join(digest_lines) + "\n", encoding="utf-8")
    (out / "steps.json").write_text(json.dumps(steps, indent=2) + "\n", encoding="utf-8")
    print(f"wrote {digest_path}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
