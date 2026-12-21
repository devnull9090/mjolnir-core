"""Package the public CLI without local account or group information."""
from pathlib import Path
import sys
import tarfile


def neutral(entry):
    if not entry.isfile() and not entry.isdir():
        raise ValueError("unexpected archive entry")
    entry.uname = entry.gname = ""
    entry.uid = entry.gid = 0
    entry.mtime = int(entry.mtime)
    entry.pax_headers = {}
    return entry


def write(stage):
    if not stage.is_dir() or stage.is_symlink():
        raise ValueError("expected a staging directory")
    with tarfile.open(str(stage) + ".tar.gz", "w:gz") as package:
        package.add(stage, arcname=stage.name, filter=neutral)


if __name__ == "__main__":
    write(Path(sys.argv[1]))
