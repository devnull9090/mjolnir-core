"""Check repository objects and final release files. Never print matched strings.

Use Python 3.14+ for Blender's Zstandard format. Inspect packages in memory,
without extracting files to paths controlled by an archive.
"""
import argparse
from contextlib import contextmanager
import gzip
import hashlib
import io
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tarfile
import tempfile
import zipfile

ROOT = Path(__file__).resolve().parents[1]
WINDOW = 1 << 20
LIMIT = 512 << 20
MAX_EXPANDED = 4 << 30
MAX_MEMBERS = 12000
PROFILE = re.compile(
    rb"""(?ix)(?:[a-z]:[\\/]+(?:users|documents[ ]and[ ]settings)[\\/]+|
    (?:^|[\x00-\x20"'=<>|(:\[{]|\.\.[\\/])[\\/]*(?:(?-i:/Users/)|/home/|/root/|
    /private/var/folders/|/var/folders/|/mnt/[a-z]/users/))
    ([^\\/\x00-\x1f<>"'\x60|:;?*{}()\[\]]{1,100})"""
)
UNC = re.compile(
    rb"""(?i)(?:^|[\x00-\x20"'=])(?:\\{2}[a-z0-9][\w.-]{1,62}\\[a-z0-9_$.-]{2,64}\\|"""
    rb"""\\{4}[a-z0-9][\w.-]{1,62}\\{2}[a-z0-9_$.-]{2,64}\\{2})"""
)
STAMPS = re.compile(
    rb"""(?ix)(?:@(?:x64|x86|arm64)@[^@\x00\r\n]{1,128}@|
    \b(?:desktop|laptop)-[a-z0-9]{7}\b|\bS-1-5-21-[0-9]{5,}-[0-9]+-[0-9]+|
    \b[a-z0-9._%+-]+@(?:gmail|icloud|yahoo|hotmail|protonmail|outlook)\.[a-z]{2,12}\b|
    cdn\.discordapp\.com/avatars/[1-9][0-9]{16,19}/|
    ["']?(?:discord_id|super_admin_discord_id|hub_admin_account)["']?\s*[:=]\s*["'][1-9][0-9]{16,19}["'])"""
)
LOCAL = re.compile(rb"""(?i)(?:[a-z]:[\\/]+(?:[\w. -]+[\\/]+){0,5}\.(?:codex|claude|gemini|vscode)[\\/]|file:[\\/]{2,}(?:[a-z]:[\\/]|Users/|home/)|[\\/]+AppData[\\/]+(?:Local|Roaming)[\\/]+(?:Temp|Packages)[\\/]+[\w.-]+)""")
BUILD = re.compile(
    rb"(?i)(?:[a-z]:[\\/]+(?:a|agent|work|builds|workspace)[\\/]+[\w.-]+[\\/]|"
    rb"[a-z]:[\\/](?:[\w. -]+[\\/]){1,12}[\w.-]+\.(?:pdb|rs|cpp|obj)\b|"
    rb"/(?:opt/hostedtoolcache|private/tmp|tmp|var/tmp|workspace|builds)/[\w.-]+/)"
)
ABSOLUTE = re.compile(
    rb"""(?i)[a-z]:[\\/]+[\w. ~-]{1,96}[\\/]+[\w.-]{2}"""
)
MOUNT = re.compile(rb"(?i)/(?:Volumes|private/tmp|var/tmp|tmp|mnt|workspace|builds)/[\w.-]+/")
EDITOR = re.compile(rb"""(?ix)(?:MovieSceneMetaData_(?:Author|Notes|Created)|
    RelativeFilename["']?\s*[:=]\s*["'](?!(?:\.\.[\\/])+SourceArt[\\/][\w./ -]+["'])[^"'\x00]|
    (?:LastSavedBy|SourceFilePath|OriginalApplicationLastSavedBy|OriginalFileName|MachineId|
    ComputerName|UserName|LoginId|EpicAccountId)["']?\s*[:=]\s*["'][^"'\x00])""")
# Synthetic inputs that explicitly test log scrubbing. Never exempt a whole file.
FIXTURES = {
    "apps/launcher/src-tauri/src/crash.rs": {"jane", "Jane Doe", "____", "Someone", "________", "demo", "demo.doe"},
    "apps/launcher/src-tauri/src/devlogs.rs": {"jane", "Jane Doe", "____", "Someone", "________", "demo", "demo.doe"},
    "apps/launcher/src-tauri/src/minidump.rs": {"jane", "Jane Doe", "____", "Someone", "________", "demo", "demo.doe"},
    "tools/tests/test_launcher_replay.lua": {"Test Player"},
    "examples/director/test/test_studio.py": {"example"},
}
ART = {".blend", ".terrain", ".umap", ".uasset", ".png", ".jpg", ".jpeg", ".webp", ".exr", ".ucas", ".utoc", ".film", ".glb"}
EXT = re.compile(rb"(?i)\\u00([a-f0-9]{2})|%([a-f0-9]{2})|\\(/)")
TERMS = [t.strip().lower().encode() for t in os.environ.get("MJOLNIR_PRIVATE_TERMS", "").split("|") if t.strip()]

# Independently reviewed members of the UE4SS archive in runtime/ue4ss.lock.json.
# Updating the vendor archive or its manifest must not grant a new exception.
UE4SS_PINS = {
    "dwmapi.dll": "cfbd121b9e464b3ff35baba0f065d860aaffa7eb90f703748cd8e5b7730fa97e",
    "ue4ss/UE4SS.dll": "d0107f63e567313cb6a15c505b5db2bdba38130964a04e019bda7611c6178022",
}


def runtime_markers(name, data, depth, archive_name):
    """Limit the exception to the staged files and direct members of runtime.zip."""
    if depth == 0 and name.startswith("stage/"):
        key = name.removeprefix("stage/")
    elif depth == 1 and archive_name == "runtime.zip":
        key = name
    else:
        return ()
    expected = UE4SS_PINS.get(key)
    if not expected or hashlib.sha256(data).hexdigest() != expected:
        return ()
    checkout = b"D:" rb"\a\RE-UE4SS\RE-UE4SS" b"\\"
    if key == "dwmapi.dll":
        return (checkout,)
    return (
        checkout,
        b"C:" rb"\Users\runneradmin\.cargo\registry\src\index.crates.io-1949cf8c6b5b557f" b"\\",
        # An icon in the embedded font and the AsmJit namespace in C++ symbols.
        b"\x0elaptop-" b"medical\x05pager",
        b"@x86" b"@v1_17@asmjit@@",
    )


def decode(m):
    return m[3] or bytes([int(m[1] or m[2], 16)])


def inspect_text(data, name="", artifact=False, art=False, *, check_build=True, reviewed=()):
    """Operate on bounded windows. Anchor private paths without confusing game asset namespaces."""
    low = data.lower()
    if any(t in low for t in TERMS):
        return "private term"
    # Always apply the publisher's explicit terms to the original text first.
    for marker in reviewed:
        data = data.replace(marker, b" " * len(marker))
    if any(v in low for v in (b"users", b"home/", b"settings", b"root/", b"var/folders")):
        for match in PROFILE.finditer(data):
            profile = match[1].decode("utf8", errors="replace").strip()
            # Turbopack's virtual root for the bundled Next.js runtime. Keep
            # matching real home directories elsewhere in the same chunk.
            if (artifact and "/_next/static/chunks/" in "/" + name and name.endswith(".js")
                    and match[0].endswith(b"/ROOT" + b"/node_modules")
                    and data.startswith(b"/.pnpm/next@", match.end())):
                continue
            if profile and (artifact or profile not in FIXTURES.get(name, set())):
                return "profile path"
    if b"\\\\" in data and UNC.search(data):
        return "network path"
    if any(p in low for p in (b"file:", b"appdata", b".codex", b".claude", b".gemini", b".vscode")) and LOCAL.search(data):
        return "local path"
    if any(p in low for p in (b"@x64", b"@x86", b"@arm", b"@gmail", b"@icloud", b"@yahoo", b"@hotmail", b"discordapp",
                              b"@proton", b"@outlook", b"desktop-", b"laptop-", b"s-1-5-21-", b"discord_id",
                              b"hub_admin_account")) and STAMPS.search(data):
        return "account metadata"
    if artifact and check_build and BUILD.search(data):
        return "build path"
    if art:
        for sep in (b":\\", b":/"):
            pos = data.find(sep, 1)
            while pos >= 1:
                if (pos == 1 or data[pos - 2] <= 32 or data[pos - 2] in b"'\"=") and ABSOLUTE.match(data, pos - 1):
                    return "asset path"
                pos = data.find(sep, pos + 2)
        if any(t in low for t in (b"/volumes/", b"/tmp/", b"/mnt/", b"/workspace/", b"/builds/")) and MOUNT.search(data):
            return "asset path"
    if art and any(k in low for k in (b"moviescene", b"savedby", b"filename", b"filepath", b"machineid", b"loginid", b"accountid",
                                      b"computername", b"username")) and EDITOR.search(data):
        return "editor metadata"
    return None


def inspect_bytes(data, name, artifact=False, art=False, *, reviewed=()):
    for start in range(0, len(data), WINDOW):
        part = data[max(0, start - 2048):start + WINDOW]
        buffers = (part, part.replace(b"\x00", b"")) if b"\x00" in part else (part,)
        for flattened, buf in enumerate(buffers):
            for depth in range(3):
                reason = inspect_text(buf, name, artifact, art, reviewed=reviewed)
                if flattened and reason == "build path":
                    # NUL-delimited constants are independent strings. A selector
                    # ending in a colon next to a Rust source location can look
                    # like a drive letter after collapsing NULs. Verify paths in
                    # the original UTF-16/32 code units, including unaligned ones.
                    for width in (2, 4):
                        for offset in range(width):
                            units = part[offset::width]
                            for _ in range(depth):
                                units = EXT.sub(decode, units)
                            if BUILD.search(units):
                                return reason
                    reason = inspect_text(buf, name, artifact, art, check_build=False, reviewed=reviewed)
                if reason:
                    return reason
                if depth == 2 or not any(mark in buf for mark in (b"\\u00", b"\\/\\/", b"%2f", b"%2F", b"%5c", b"%5C", b"%3A", b"%3a", b"%25")):
                    break
                other = EXT.sub(decode, buf)
                if other == buf:
                    break
                buf = other
    return None


def image_metadata(data, ext):
    if ext == ".png":
        if not data.startswith(b"\x89PNG\r\n\x1a\n"):
            return "invalid PNG"
        pos = 8
        while pos + 12 <= len(data):
            size = int.from_bytes(data[pos:pos + 4], "big")
            kind = data[pos + 4:pos + 8]
            pos += size + 12
            if kind in (b"iTXt", b"zTXt", b"tEXt", b"eXIf"):
                return "PNG metadata"
            if kind == b"IEND":
                return None if pos == len(data) else "trailing PNG data"
        return "incomplete PNG"
    if ext in {".jpg", ".jpeg"}:
        if not data.startswith(b"\xff\xd8\xff") or not data.endswith(b"\xff\xd9") or b"\xff\xd9" in data[:-2]:
            return "invalid JPEG or trailing bytes"
        # FFmpeg emits a fixed codec version in its JPEG comment.
        comments = (m.start() + 2 for m in re.finditer(b"\xff\xfe", data))
        if b"\xff\xed" in data or any(
                not re.fullmatch(rb"Lavc\d{1,3}\.\d{1,3}\.\d{1,3}\x00",
                                 data[pos + 2:pos + int.from_bytes(data[pos:pos + 2], "big")])
                for pos in comments):
            return "JPEG metadata"
    if ext == ".webp":
        if (not data.startswith(b"RIFF") or data[8:12] != b"WEBP"
                or int.from_bytes(data[4:8], "little") != len(data) - 8):
            return "invalid WebP or trailing bytes"
    if ext in {".jpg", ".jpeg", ".webp"}:
        if any(token in data for token in (b"Exif\0\0", b"EXIF", b"XMP ", b"http://ns.adobe.com/xap/", b"Photoshop 3.0")):
            return "image metadata"
    if ext == ".exr" and re.search(rb"(?i)(?:file|owner|author|comments|host|computer)\x00string\x00.{4}[^ \x00]", data[:65536], re.S):
        return "EXR metadata"
    return None


def read_limited(f):
    # A single read(LIMIT) may allocate that amount even for a tiny file.
    raw = io.BytesIO()
    while chunk := f.read(min(WINDOW, LIMIT - raw.tell() + 1)):
        if raw.tell() + len(chunk) > LIMIT:
            raise ValueError("oversized file")
        raw.write(chunk)
    return raw.getvalue()


def scene(data):
    if data.startswith(b"\x28\xb5\x2f\xfd"):
        from compression import zstd
        with zstd.open(io.BytesIO(data), "rb") as f:
            data = read_limited(f)
    elif data.startswith(b"\x1f\x8b"):
        data = read_limited(gzip.GzipFile(fileobj=io.BytesIO(data)))
    if not data.startswith(b"BLENDER"):
        raise ValueError("unrecognized scene")
    return data


def payload(command):
    """Inspect the installer payload without installing or running its contents."""
    with subprocess.Popen(command, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL) as proc:
        try:
            raw = read_limited(proc.stdout)
        finally:
            proc.stdout.close()
        if proc.wait() or not raw:
            raise ValueError("cannot unpack installer")
    return raw


def package_parts(ext, data):
    with tempfile.TemporaryDirectory() as tmp:
        path = Path(tmp) / ("bundle" + ext)
        path.write_bytes(data)
        if ext == ".deb":
            for part in ("ctrl", "fsys"):
                yield part + ".tar", payload(["dpkg-deb", "--" + part + "-tarfile", path])
        elif ext == ".rpm":
            # The cpio stream contains file names, metadata and unpacked bytes.
            yield "files.cpio", payload(["rpm2cpio", path])
        else:
            seven = shutil.which("7z") or str(Path(os.environ["ProgramFiles"]) / "7-Zip" / "7z.exe")
            yield "installed", payload([seven, "x", "-so", "-bd", "-bsp0", path])


def mask_pinned_msi_stream(data, size, digest):
    # MSI is a compound file. A FAT sector can sit between two pieces of
    # the same DLL. Follow bounded, regular sectors and verify the entire
    # stream before masking any bytes. Leave padding and other streams alone.
    if len(data) < 512 or not data.startswith(bytes.fromhex("d0cf11e0a1b11ae1")):
        return data
    shift = int.from_bytes(data[30:32], "little")
    if shift not in (9, 12):
        return data
    width = 1 << shift
    count = len(data) // width - 1

    def u32(pos):
        return int.from_bytes(data[pos:pos + 4], "little")

    for marker in re.finditer(rb"MZ\x90\x00\x03\x00\x00\x00\x04\x00\x00\x00\xff\xff", data):
        if marker.start() % width:
            continue
        sector = marker.start() // width - 1
        remaining = size
        candidate = hashlib.sha256()
        spans = {}
        while 0 <= sector < count and remaining and sector not in spans:
            index, offset = divmod(sector, width // 4)
            if index >= min(109, u32(44)):
                break
            table = u32(76 + 4 * index)
            if table >= count:
                break
            start = (sector + 1) * width
            n = min(remaining, width)
            candidate.update(data[start:start + n])
            spans[sector] = (start, n)
            remaining -= n
            sector = u32((table + 1) * width + 4 * offset)
        if not remaining and sector == 0xfffffffe and candidate.hexdigest() == digest:
            masked = bytearray(data)
            for start, n in spans.values():
                masked[start:start + n] = b" " * n
            return bytes(masked)
    return data


def msi_for_review(data):
    # Signed WixUIWixca from WiX 3.14 includes generic build agent paths.
    # Only this exact, reviewed library qualifies for the exception.
    return mask_pinned_msi_stream(
        data, 135440, "7f47d98ab25cfea9b3a2e898c3376cc9ba1cd893b4948b0c27caa530fd0e34cc")


class Audit:
    def __init__(self):
        self.total = self.count = self.failures = 0

    def fail(self, name, reason):
        self.failures += 1
        # Archive names and even the first match may contain a user's identity.
        key = hashlib.sha256(name.encode()).hexdigest()[:12]
        print(f"Privacy review required for item {key} ({reason}).", file=sys.stderr)

    def check(self, name, data, artifact=False, depth=0, *, archive_name=""):
        self.count += 1
        self.total += len(data)
        if depth > 5 or len(data) > LIMIT or self.total > MAX_EXPANDED or self.count > MAX_MEMBERS:
            raise ValueError("inspection limits")
        ext = Path(name).suffix.lower()
        source = name if depth == 0 else ""
        if ext == ".blend":
            data = scene(data)
            self.total += len(data)
            if self.total > MAX_EXPANDED:
                raise ValueError("scene limit")
        reason = inspect_bytes(name.encode(), "", artifact)
        if not reason:
            reason = image_metadata(data, ext)
        if not reason:
            review = msi_for_review(data) if ext == ".msi" and artifact else data
            markers = runtime_markers(name, data, depth, archive_name) if artifact and ext == ".dll" else ()
            reason = inspect_bytes(review, source, artifact, ext in ART, reviewed=markers)
        if reason:
            self.fail(name, reason)
            return
        if ext in {".msi", ".deb", ".rpm"} or name.lower().endswith("-setup.exe"):
            if not artifact or depth:
                raise ValueError("unexpected installer")
            for label, raw in package_parts(ext, data):
                self.check(label, raw, True, depth + 1)
        elif ext in {".zip", ".npz", ".mjolnir", ".nupkg"} or data.startswith(b"PK\x03\x04"):
            with zipfile.ZipFile(io.BytesIO(data)) as archive:
                if inspect_bytes(archive.comment, "", artifact):
                    self.fail(name, "ZIP metadata")
                for item in archive.infolist():
                    if item.flag_bits & 1 or item.file_size > LIMIT:
                        raise ValueError("uninspectable ZIP member")
                    if inspect_bytes(item.comment + item.extra, "", artifact):
                        self.fail(name, "ZIP metadata")
                    if not item.is_dir():
                        with archive.open(item) as f:
                            self.check(item.filename, read_limited(f), artifact, depth + 1,
                                       archive_name=Path(name).name)
        elif ext in {".tar", ".tgz", ".gz", ".xz", ".bz2"}:
            if ext == ".gz" and not name.endswith(".tar.gz"):
                raw = read_limited(gzip.GzipFile(fileobj=io.BytesIO(data)))
                self.check(name[:-3], raw, artifact, depth + 1)
                return
            with tarfile.open(fileobj=io.BytesIO(data), mode="r:*") as archive:
                for item in archive:
                    if item.size > LIMIT:
                        raise ValueError("uninspectable tar member")
                    if (item.uname not in {"", "root"} or item.gname not in {"", "root"}
                            or inspect_bytes((item.name + "\0" + item.linkname + "\0" + str(item.pax_headers)).encode(), "", artifact)):
                        self.fail(name, "tar metadata")
                    if item.isfile():
                        with archive.extractfile(item) as f:
                            self.check(item.name, read_limited(f), artifact, depth + 1)
        elif (ext in {".rar", ".7z", ".pak", ".pdb", ".dmp", ".blend1", ".bak", ".ucas", ".utoc"}
              or artifact and ext in {".log", ".map"}):
            self.fail(name, "unsupported distribution format")


@contextmanager
def objects():
    """Read the index and prior revisions through one bounded git process."""
    with subprocess.Popen(["git", "cat-file", "--batch"], cwd=ROOT,
                          stdin=subprocess.PIPE, stdout=subprocess.PIPE) as proc:
        def read(oid, kind=b"blob"):
            proc.stdin.write(oid + b"\n")
            proc.stdin.flush()
            actual, objtype, size = proc.stdout.readline().split()
            if actual != oid or objtype != kind or int(size) > LIMIT:
                raise ValueError("unknown or oversized git object")
            data = proc.stdout.read(int(size))
            if len(data) != int(size) or proc.stdout.read(1) != b"\n":
                raise ValueError("short git object")
            return data
        try:
            yield read
        finally:
            proc.stdin.close()
        if proc.wait():
            raise ValueError("cannot read git objects")


def changes(audit, base, read, tip):
    """Check all incoming commits, including files removed again before merge."""
    for oid in (base, tip):
        if not re.fullmatch(r"[a-f0-9]{40}", oid) or not oid.strip("0"):
            raise ValueError("expected a complete revision")
    args = ["git", "log", "--no-renames", "--raw", "--no-abbrev", "-z",
            "--diff-merges=first-parent", "--format=%H", tip, "^" + base]
    parts = iter(subprocess.check_output(args, cwd=ROOT).split(b"\0"))
    seen = set()
    for entry in parts:
        entry = entry.lstrip(b"\n")
        if not entry:
            continue
        if not entry.startswith(b":"):
            audit.check("commit", read(entry, b"commit"))
            continue
        _, mode, _, oid, status = entry.split()
        name = next(parts).decode()
        if status == b"D" or (name, oid) in seen:
            continue
        if mode not in {b"100644", b"100755"}:
            raise ValueError("unsupported history entry")
        seen.add((name, oid))
        audit.check(name, read(oid))


def tracked(audit, staged, read=None):
    files = subprocess.check_output(["git", "ls-files", "-s", "-z"], cwd=ROOT).split(b"\0")
    for entry in files:
        if not entry:
            continue
        info, path = entry.split(b"\t", 1)
        mode, oid, stage = info.split()
        if stage != b"0" or mode in {b"120000", b"160000"}:
            raise ValueError("unresolved file or link")
        name = path.decode()
        if staged:
            data = read(oid)
        else:
            file = ROOT / name
            if file.is_symlink() or not file.resolve().is_relative_to(ROOT):
                raise ValueError("unsafe path")
            with file.open("rb") as stream:
                data = read_limited(stream)
        audit.check(name, data)


def proposed(audit, read, rows):
    """Inspect the actual pushed commits, including tag messages and new refs."""
    def git(*args):
        return subprocess.check_output(["git", *args], cwd=ROOT, stderr=subprocess.DEVNULL).strip()

    for row in rows:
        _, oid, remote, previous = row.split()
        if not oid.strip("0"):
            continue
        if not all(re.fullmatch(r"[a-f0-9]{40}", rev) for rev in (oid, previous)):
            raise ValueError("unknown revision")
        audit.check("ref", remote.encode())
        while git("cat-file", "-t", oid) == b"tag":
            tag = read(oid.encode(), b"tag")
            audit.check("tag", tag)
            oid = tag.splitlines()[0].split()[1].decode("ascii")
        if git("cat-file", "-t", oid) != b"commit":
            raise ValueError("expected a commit")
        baseline = previous if previous.strip("0") else "refs/remotes/origin/main"
        base = git("merge-base", oid, baseline).decode("ascii")
        if base != oid:
            changes(audit, base, read, oid)


def run(args):
    global ROOT
    ROOT = args.root.resolve(strict=True)
    audit = Audit()
    if args.tracked or args.staged or args.base or args.pre_push:
        with objects() as read:
            if args.pre_push:
                proposed(audit, read, sys.stdin)
            if args.tracked or args.staged:
                tracked(audit, args.staged, read)
            if args.base:
                tip = args.tip or subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=ROOT).decode().strip()
                changes(audit, args.base, read, tip)
    for path in args.artifact:
        if path.is_symlink() or not path.exists():
            raise ValueError("missing artifact or symlink")
        for file in sorted(path.rglob("*")) if path.is_dir() else [path]:
            if file.is_symlink():
                raise ValueError("unsafe artifact link")
            if file.is_file():
                name = file.relative_to(path.parent).as_posix()
                with file.open("rb") as stream:
                    audit.check(name, read_limited(stream), True)
    if not audit.count and not args.pre_push:
        raise ValueError("nothing inspected")
    print(f"Inspected {audit.count} items, {audit.failures} requiring privacy review.")
    return int(audit.failures != 0)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", type=Path, default=ROOT, help="working tree to check")
    parser.add_argument("--base", help="also inspect each commit after this full git revision")
    parser.add_argument("--tip", help="commit to inspect with --base, defaults to HEAD")
    parser.add_argument("--pre-push", action="store_true", help="read ref updates from a git pre-push hook")
    parser.add_argument("--tracked", action="store_true", help="check the working copies of tracked files")
    parser.add_argument("--staged", action="store_true", help="check the index before committing")
    parser.add_argument("--artifact", type=Path, nargs="+", default=[], help="check packaged content")
    try:
        sys.exit(run(parser.parse_args()))
    except Exception as error:
        print(f"Cannot verify all release content ({type(error).__name__}).", file=sys.stderr)
        sys.exit(1)
