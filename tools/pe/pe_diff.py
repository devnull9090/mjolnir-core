"""Structural & string diff between two Windows PE binaries (.exe or .dll).

Compares:
- PE headers (TimeDateStamp, SizeOfImage, SizeOfCode)
- Section virtual/raw sizes and entropy/size deltas
- Imported DLLs & functions (added/removed)
- Exported functions (added/removed)
- MSVC RTTI class descriptors (`.?AV...@@` / `.?AU...@@`)
- Printable ASCII and UTF-16LE strings in `.rdata`/`.data`, bucketed by domain

Usage:
    python tools/pe/pe_diff.py old.dll new.dll [--json out.json] [--md out.md]
"""

from __future__ import annotations

import argparse
import hashlib
import json
import re
import struct
from pathlib import Path

import pefile

RTTI_RE = re.compile(rb"\.\?A[VU][A-Za-z0-9_@?$<>]+@@")
ASCII_RE = re.compile(rb"[\x20-\x7e]{%d,220}")
UTF16_RE = re.compile(rb"(?:[\x20-\x7e]\x00){%d,220}")

KEYWORD_BUCKETS: list[tuple[str, tuple[str, ...]]] = [
    ("firefight", ("firefight", "survival", "sacristan", "gruntpocalypse", "wave", "skull", "set_", "round_")),
    ("theater", ("theater", "film", "saved_film", "replay", "clip", "screenshot", "camera", "bookmark")),
    ("matchmaking", ("matchmaking", "playlist", "hopper", "lobby", "party", "qos", "dedicated", "session")),
    ("scoring_achievements", ("achievement", "par_score", "par_time", "medal", "challenge", "mastery", "progression", "unlock", "reward", "score")),
    ("forge_megalo", ("forge", "sandbox", "megalo", "incident", "variant", "budget", "palette")),
    ("maps_levels", ("ziggurat", "touchdown", "cesspool", "deliverance", "backwater", "salvation", "high_roads", "convict", "zero_four", "plague", "ff_", "scenario", ".umap")),
    ("console_cvars", ("blam.", "r.", "halo.", "net.", "ai.", "cvar", "cheat_")),
]


def bucket_string(s: str) -> str:
    low = s.lower()
    for bucket, kws in KEYWORD_BUCKETS:
        if any(k in low for k in kws):
            return bucket
    return "other"


def extract_rtti_from_bytes(blob: bytes) -> set[str]:
    out = set()
    for m in RTTI_RE.finditer(blob):
        out.add(m.group(0).decode("ascii", errors="ignore"))
    return out


def extract_strings_from_bytes(blob: bytes, min_len: int = 6) -> set[str]:
    out: set[str] = set()
    rx_a = re.compile(ASCII_RE.pattern % min_len)
    for m in rx_a.finditer(blob):
        s = m.group(0).decode("ascii")
        # Filter noisy instruction/table gibberish lacking two adjacent letters.
        if re.search(r"[A-Za-z_]{2}", s):
            out.add(s)
    rx_u = re.compile(UTF16_RE.pattern % min_len)
    for m in rx_u.finditer(blob):
        s = m.group(0).decode("utf-16le", errors="ignore")
        if re.search(r"[A-Za-z_]{2}", s):
            out.add(s)
    return out


def summarize_pe(path: Path, min_str: int = 6) -> dict:
    raw = path.read_bytes()
    pe = pefile.PE(data=raw, fast_load=True)
    pe.parse_data_directories(
        directories=[
            pefile.DIRECTORY_ENTRY["IMAGE_DIRECTORY_ENTRY_IMPORT"],
            pefile.DIRECTORY_ENTRY["IMAGE_DIRECTORY_ENTRY_EXPORT"],
        ]
    )

    sections = []
    data_blobs = []
    for sec in pe.sections:
        name = sec.Name.rstrip(b"\x00").decode("ascii", errors="replace")
        sections.append(
            {
                "name": name,
                "virtual_address": f"0x{sec.VirtualAddress:x}",
                "virtual_size": int(sec.Misc_VirtualSize),
                "raw_size": int(sec.SizeOfRawData),
            }
        )
        if name in (".rdata", ".data"):
            data_blobs.append(sec.get_data())

    imports: dict[str, set[str]] = {}
    if hasattr(pe, "DIRECTORY_ENTRY_IMPORT"):
        for entry in pe.DIRECTORY_ENTRY_IMPORT:
            dll = entry.dll.decode("ascii", errors="replace").lower()
            syms = imports.setdefault(dll, set())
            for imp in entry.imports:
                if imp.name:
                    syms.add(imp.name.decode("ascii", errors="replace"))
                elif imp.ordinal is not None:
                    syms.add(f"#{imp.ordinal}")

    exports: set[str] = set()
    if hasattr(pe, "DIRECTORY_ENTRY_EXPORT"):
        for exp in pe.DIRECTORY_ENTRY_EXPORT.symbols:
            if exp.name:
                exports.add(exp.name.decode("ascii", errors="replace"))
            else:
                exports.add(f"#{exp.ordinal}")

    combined_data = b"\x00".join(data_blobs)
    rtti = extract_rtti_from_bytes(combined_data)
    strings = extract_strings_from_bytes(combined_data, min_len=min_str)

    return {
        "path": str(path),
        "size": len(raw),
        "sha256": hashlib.sha256(raw).hexdigest().upper(),
        "timestamp": f"0x{pe.FILE_HEADER.TimeDateStamp:08x}",
        "size_of_image": int(pe.OPTIONAL_HEADER.SizeOfImage),
        "size_of_code": int(pe.OPTIONAL_HEADER.SizeOfCode),
        "sections": sections,
        "imports": {k: sorted(v) for k, v in sorted(imports.items())},
        "exports": sorted(exports),
        "rtti": rtti,
        "strings": strings,
    }


def diff_pe(old_path: Path, new_path: Path, min_str: int = 6) -> dict:
    a = summarize_pe(old_path, min_str=min_str)
    b = summarize_pe(new_path, min_str=min_str)

    sec_a = {s["name"]: s for s in a["sections"]}
    sec_b = {s["name"]: s for s in b["sections"]}
    section_deltas = []
    for name in sorted(set(sec_a) | set(sec_b)):
        sa, sb = sec_a.get(name), sec_b.get(name)
        va = sa["virtual_size"] if sa else 0
        vb = sb["virtual_size"] if sb else 0
        ra = sa["raw_size"] if sa else 0
        rb = sb["raw_size"] if sb else 0
        if (sa is None) or (sb is None) or va != vb or ra != rb:
            section_deltas.append(
                {
                    "name": name,
                    "virtual_before": va,
                    "virtual_after": vb,
                    "virtual_delta": vb - va,
                    "raw_before": ra,
                    "raw_after": rb,
                    "raw_delta": rb - ra,
                }
            )

    imp_a = {k: set(v) for k, v in a["imports"].items()}
    imp_b = {k: set(v) for k, v in b["imports"].items()}
    added_import_dlls = sorted(set(imp_b) - set(imp_a))
    removed_import_dlls = sorted(set(imp_a) - set(imp_b))
    import_symbol_deltas = {}
    for dll in sorted(set(imp_a) & set(imp_b)):
        add = sorted(imp_b[dll] - imp_a[dll])
        rem = sorted(imp_a[dll] - imp_b[dll])
        if add or rem:
            import_symbol_deltas[dll] = {"added": add, "removed": rem}

    added_exports = sorted(set(b["exports"]) - set(a["exports"]))
    removed_exports = sorted(set(a["exports"]) - set(b["exports"]))

    added_rtti = sorted(b["rtti"] - a["rtti"])
    removed_rtti = sorted(a["rtti"] - b["rtti"])

    added_strs = sorted(b["strings"] - a["strings"])
    removed_strs = sorted(a["strings"] - b["strings"])
    added_by_bucket: dict[str, list[str]] = {}
    for s in added_strs:
        added_by_bucket.setdefault(bucket_string(s), []).append(s)

    return {
        "old": {k: v for k, v in a.items() if k not in ("rtti", "strings")},
        "new": {k: v for k, v in b.items() if k not in ("rtti", "strings")},
        "size_delta": b["size"] - a["size"],
        "section_deltas": section_deltas,
        "imports": {
            "added_dlls": added_import_dlls,
            "removed_dlls": removed_import_dlls,
            "symbol_deltas": import_symbol_deltas,
        },
        "exports": {"added": added_exports, "removed": removed_exports},
        "rtti": {
            "count_before": len(a["rtti"]),
            "count_after": len(b["rtti"]),
            "added": added_rtti,
            "removed": removed_rtti,
        },
        "strings": {
            "count_before": len(a["strings"]),
            "count_after": len(b["strings"]),
            "added_total": len(added_strs),
            "removed_total": len(removed_strs),
            "added_by_bucket": {k: v[:200] for k, v in sorted(added_by_bucket.items())},
            "added_bucket_counts": {k: len(v) for k, v in sorted(added_by_bucket.items())},
            "removed_sample": removed_strs[:100],
        },
    }


def render_markdown(rep: dict) -> str:
    o, n = rep["old"], rep["new"]
    lines = [
        f"# PE Diff: `{Path(n['path']).name}`",
        "",
        f"- **Old:** `{o['timestamp']}` ({o['size']:,} B, `{o['sha256'][:16]}...`)",
        f"- **New:** `{n['timestamp']}` ({n['size']:,} B, `{n['sha256'][:16]}...`, delta {rep['size_delta']:+,} B)",
        f"- **RTTI classes:** {rep['rtti']['count_before']} -> {rep['rtti']['count_after']} (+{len(rep['rtti']['added'])}, -{len(rep['rtti']['removed'])})",
        f"- **Strings (`.rdata`/`.data`):** {rep['strings']['count_before']} -> {rep['strings']['count_after']} (+{rep['strings']['added_total']}, -{rep['strings']['removed_total']})",
        "",
    ]
    if rep["section_deltas"]:
        lines.append("## Section Deltas")
        for s in rep["section_deltas"]:
            lines.append(f"- `{s['name']}`: virt {s['virtual_before']:,} -> {s['virtual_after']:,} ({s['virtual_delta']:+,}), raw {s['raw_delta']:+,}")
        lines.append("")
    if rep["imports"]["added_dlls"] or rep["imports"]["removed_dlls"] or rep["imports"]["symbol_deltas"]:
        lines.append("## Import Changes")
        if rep["imports"]["added_dlls"]:
            lines.append(f"- Added DLLs: {', '.join(rep['imports']['added_dlls'])}")
        if rep["imports"]["removed_dlls"]:
            lines.append(f"- Removed DLLs: {', '.join(rep['imports']['removed_dlls'])}")
        for dll, d in rep["imports"]["symbol_deltas"].items():
            lines.append(f"- `{dll}`: +{len(d['added'])} / -{len(d['removed'])}")
        lines.append("")
    if rep["exports"]["added"] or rep["exports"]["removed"]:
        lines.append(f"## Export Changes (+{len(rep['exports']['added'])} / -{len(rep['exports']['removed'])})")
        for e in rep["exports"]["added"][:40]:
            lines.append(f"- + `{e}`")
        for e in rep["exports"]["removed"][:40]:
            lines.append(f"- - `{e}`")
        lines.append("")
    if rep["rtti"]["added"]:
        lines.append(f"## Added RTTI Classes ({len(rep['rtti']['added'])})")
        for c in rep["rtti"]["added"][:80]:
            lines.append(f"- `{c}`")
        lines.append("")
    if rep["strings"]["added_bucket_counts"]:
        lines.append("## Added String Highlights by Bucket")
        for bkt, cnt in rep["strings"]["added_bucket_counts"].items():
            lines.append(f"- **{bkt}**: {cnt}")
        for bkt, vals in rep["strings"]["added_by_bucket"].items():
            if bkt == "other":
                continue
            lines.append(f"\n### Bucket: {bkt} ({rep['strings']['added_bucket_counts'][bkt]})")
            for s in vals[:50]:
                lines.append(f"- `{s}`")
    return "\n".join(lines) + "\n"


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("old_pe", type=Path)
    ap.add_argument("new_pe", type=Path)
    ap.add_argument("--min-str", type=int, default=6)
    ap.add_argument("--json", type=Path)
    ap.add_argument("--md", type=Path)
    args = ap.parse_args()

    rep = diff_pe(args.old_pe, args.new_pe, min_str=args.min_str)
    if args.json:
        args.json.parent.mkdir(parents=True, exist_ok=True)
        args.json.write_text(json.dumps(rep, indent=2) + "\n", encoding="utf-8")
    md = render_markdown(rep)
    if args.md:
        args.md.parent.mkdir(parents=True, exist_ok=True)
        args.md.write_text(md, encoding="utf-8")
    print(md)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
