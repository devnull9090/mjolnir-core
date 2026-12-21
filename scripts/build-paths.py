"""Use stable source locations in Rust diagnostics, panic strings and debug records.

Run locally with python scripts/build-paths.py -- cargo build --release, or
pass --ci before the first build step of a GitHub Actions job.
"""
import os
from pathlib import Path
import subprocess
import sys


def build_environment(env):
    home = Path.home()
    root = Path(__file__).resolve().parents[1]
    roots = {
        home: "home",
        Path(env.get("CARGO_HOME") or home / ".cargo"): "cargo",
        Path(env.get("RUSTUP_HOME") or home / ".rustup"): "rustup",
        Path(env.get("GITHUB_WORKSPACE") or root): "workspace",
        Path(env.get("RUNNER_TEMP") or env.get("TEMP") or "/tmp"): "temporary",
        root: "workspace",
    }
    if env.get("CARGO_TARGET_DIR"):
        roots[Path(env["CARGO_TARGET_DIR"])] = "target"
    # Cargo accepts unit-separated flags so paths can contain spaces. Rust
    # applies the last matching --remap-path-prefix, hence shortest first.
    sep = "\x1f"
    result = (env["CARGO_ENCODED_RUSTFLAGS"].split(sep) if env.get("CARGO_ENCODED_RUSTFLAGS")
              else env.get("RUSTFLAGS", "").split())
    native = {}
    for folder, label in sorted(roots.items(), key=lambda r: len(str(r[0]))):
        resolved = folder.resolve()
        if resolved.parent == resolved:
            continue
        native[str(resolved)] = label
        paths = {str(resolved), resolved.as_posix(), str(folder.absolute())}
        if os.name == "nt":
            paths.add("\\\\?\\" + str(resolved))
        for path in sorted(paths):
            if any(c in path for c in "\r\n" + sep):
                raise ValueError("unsupported build path")
            result.append(f"--remap-path-prefix={path}={label}")
    if os.name == "nt":
        result.append("-Clink-arg=/PDBALTPATH:%_PDB%")
    updates = {"CARGO_ENCODED_RUSTFLAGS": sep.join(result)}
    if os.name == "nt":
        # C dependency headers can embed __FILE__ as a wide string even in a
        # Rust release. CL handles spaces in paths without shell splitting.
        cl = [env.get("CL", ""), "/experimental:deterministic"]
        cl.extend(f'"/pathmap:{folder}={label}"' for folder, label in reversed(native.items()))
        updates["CL"] = " ".join(cl).strip()
    return updates


def main(args):
    env = dict(os.environ)
    updates = build_environment(env)
    env.update(updates)
    if args == ["--ci"]:
        with open(env["GITHUB_ENV"], "a", encoding="utf-8") as out:
            for key, value in updates.items():
                if "\n" in value or "\r" in value:
                    raise ValueError("unsupported build flags")
                print(f"{key}={value}", file=out)
        return 0
    if len(args) > 1 and args[0] == "--":
        return subprocess.call(args[1:], env=env)
    raise SystemExit("Use --ci or -- followed by a build command")


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
