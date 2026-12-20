"""Unified offline AOB pattern verifier, stolen-byte prologue checker, and batch RVA porter.

Verifies every AOB signature across UE4SS (`signatures/*.lua`), `blam-live`
(`tagtable.rs`, `objects.rs`, `names.rs`), `native/frame_times`, `native/flycam`,
`native/test_input`, and `native/lobby` (all `scans[]` + on-demand patterns +
Capstone stolen-byte boundary checks). When `--old-exe`/`--old-sim` and
`--new-exe`/`--new-sim` are given, ports every RVA in `config/cu4_rva_manifest.json`
using fast cached `.pdata`/`.text` matching and RIP-relative disassembly.

Usage:
    python tools/pe/port_all.py --new-exe "<exe>" --new-sim "<dll>"
    python tools/pe/port_all.py --old-exe "<cu4 exe>" --new-exe "<new exe>" \
        --old-sim "<cu4 dll>" --new-sim "<new dll>" --json out.json --md out.md
"""

from __future__ import annotations

import argparse
import hashlib
import json
import re
import struct
import sys
from pathlib import Path

import numpy as np
from capstone import CS_ARCH_X86, CS_MODE_64, Cs
from capstone import x86_const as X

REPO_ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(REPO_ROOT / "native" / "signatures"))
import port_rvas  # noqa: E402

MD = Cs(CS_ARCH_X86, CS_MODE_64)
MD.detail = True


def pe_meta(path: Path) -> dict:
    data = path.read_bytes()
    e = struct.unpack_from("<I", data, 0x3C)[0]
    ts = struct.unpack_from("<I", data, e + 8)[0]
    opt_off = e + 24
    image_base = struct.unpack_from("<Q", data, opt_off + 24)[0]
    sha = hashlib.sha256(data).hexdigest().upper()
    return {
        "path": str(path),
        "size": len(data),
        "sha256": sha,
        "timestamp": f"0x{ts:08x}",
        "image_base": f"0x{image_base:x}",
        "image_base_int": image_base,
    }


def pattern_bytes_to_regex(pattern: list[int | None]) -> re.Pattern[bytes]:
    parts = [b"." if v is None else re.escape(bytes([v])) for v in pattern]
    return re.compile(b"".join(parts), re.DOTALL)


def parse_aob_string(s: str) -> list[int | None]:
    out: list[int | None] = []
    for tok in s.split():
        if set(tok) <= {"?"}:
            out.append(None)
        else:
            out.append(int(tok, 16))
    return out


def parse_c_short_patterns(path: Path) -> list[dict]:
    txt = path.read_text(encoding="utf-8")
    variants: list[dict] = []
    for m in re.finditer(r"static\s+const\s+short\s+(\w+)\[\]\s*=\s*\{([^}]+)\}", txt):
        var_name = m.group(1)
        body = re.sub(r"/\*.*?\*/", "", m.group(2), flags=re.S)
        body = re.sub(r"//[^\n]*", "", body)
        out: list[int | None] = []
        for tok in re.findall(r"-1|0x[0-9A-Fa-f]+|\d+", body):
            val = int(tok, 16) if tok.lower().startswith("0x") else int(tok)
            out.append(None if val < 0 else val & 0xFF)
        variants.append({"variant": var_name, "pattern": out})
    if not variants:
        raise ValueError(f"no short pattern[] in {path}")
    return variants


def parse_c_short_pattern(path: Path) -> list[int | None]:
    return parse_c_short_patterns(path)[0]["pattern"]


def parse_c_byte_array(text: str, var_name: str) -> list[int]:
    m = re.search(
        rf"static\s+const\s+unsigned\s+char\s+{re.escape(var_name)}\[\]\s*=\s*\{{([^}}]+)\}}",
        text,
    )
    if not m:
        raise ValueError(f"missing C array {var_name}")
    body = re.sub(r"/\*.*?\*/", "", m.group(1), flags=re.S)
    body = re.sub(r"//[^\n]*", "", body)
    vals: list[int] = []
    for tok in re.findall(r"0x[0-9A-Fa-f]+|\d+", body):
        vals.append(int(tok, 16) if tok.lower().startswith("0x") else int(tok))
    return vals


def scan_masked_literal(hay: bytes, base: int, code: bytes, mask: bytes | bytearray, n: int | None = None) -> list[int]:
    """Fast masked byte search in `hay` using the longest fixed byte run as anchor."""
    length = len(code) if n is None else min(n, len(code))
    if length == 0:
        return []
    # Find longest contiguous run where mask[i] == 1.
    best_start = 0
    best_len = 0
    cur_start = 0
    cur_len = 0
    for i in range(length):
        if mask[i]:
            if cur_len == 0:
                cur_start = i
            cur_len += 1
            if cur_len > best_len:
                best_len = cur_len
                best_start = cur_start
        else:
            cur_len = 0

    if best_len < 3:
        parts = [re.escape(code[i : i + 1]) if mask[i] else b"." for i in range(length)]
        rx = re.compile(b"".join(parts), re.S)
        return [m.start() + base for m in rx.finditer(hay)]

    anchor = code[best_start : best_start + best_len]
    checks = [(i, code[i]) for i in range(length) if mask[i] and not (best_start <= i < best_start + best_len)]
    hits: list[int] = []
    pos = 0
    limit = len(hay) - length
    while True:
        idx = hay.find(anchor, pos)
        if idx < 0:
            break
        start = idx - best_start
        if 0 <= start <= limit:
            if all(hay[start + off] == val for off, val in checks):
                hits.append(base + start)
        pos = idx + 1
    return hits


def scan_text_pattern(ctx: "ImageContext", pattern: list[int | None]) -> list[int]:
    code = bytes(0 if b is None else b for b in pattern)
    mask = bytes(0 if b is None else 1 for b in pattern)
    return scan_masked_literal(ctx.text_hay, ctx.text_base, code, mask)


class RipIndex:
    """Precomputed 4-alignment (pos + disp32) index over `.text` for O(1) xref lookup."""

    def __init__(self, text_base: int, text_hay: bytes) -> None:
        self.base = text_base
        self.hay = text_hay
        self.slices: list[tuple[int, np.ndarray]] = []
        for k in range(4):
            usable = ((len(text_hay) - k) // 4) * 4
            if usable <= 0:
                continue
            d = np.frombuffer(text_hay, dtype="<i4", count=usable // 4, offset=k).astype(np.int64)
            p = np.arange(0, usable, 4, dtype=np.int64) + (text_base + k)
            self.slices.append((k, p + d))

    def refs_to(self, target: int, tails: tuple[int, ...] = (0, 1, 4)) -> list[int]:
        out: set[int] = set()
        t_vals = [target - 4 - t for t in tails]
        for k, s in self.slices:
            cond = s == t_vals[0]
            for tv in t_vals[1:]:
                cond |= s == tv
            idxs = np.nonzero(cond)[0]
            for idx in idxs:
                out.add(self.base + k + int(idx) * 4)
        return sorted(out)

    def calls_to(self, target_func_rva: int) -> list[int]:
        """Return `.text` RVAs of `E8 <rel32>` instructions targeting `target_func_rva`."""
        need = target_func_rva - 5
        out: list[int] = []
        for k, s in self.slices:
            idxs = np.nonzero(s == need)[0]
            for idx in idxs:
                disp_rva = self.base + k + int(idx) * 4
                off_in_hay = disp_rva - self.base - 1
                if 0 <= off_in_hay and self.hay[off_in_hay] == 0xE8:
                    out.append(disp_rva - 1)
        return sorted(out)


class ImageContext:
    """Cached wrapper around a loaded PE image + `.pdata` + `.text` + optional `RipIndex`."""

    def __init__(self, path: Path, dumped: bool = False, build_rip: bool = False) -> None:
        self.meta = pe_meta(path)
        self.image_base = int(self.meta["image_base_int"])
        self.image = port_rvas.load(str(path), dumped)
        self.img, self.secs, self.fns = self.image
        self.text_base, self.text_hay = port_rvas.text(self.image)
        self.starts: set[int] = set(int(x) for x in self.fns[:, 0])
        self._bounds_cache: dict[int, tuple[int, int]] = {}
        self._masked_cache: dict[tuple[int, int], tuple[bytes, bytearray, list]] = {}
        self._find_cache: dict[tuple[int, int], list[int]] = {}
        self.rip: RipIndex | None = RipIndex(self.text_base, self.text_hay) if build_rip else None

    def ensure_rip(self) -> RipIndex:
        if self.rip is None:
            self.rip = RipIndex(self.text_base, self.text_hay)
        return self.rip

    def func_bounds(self, rva: int) -> tuple[int, int]:
        if rva not in self._bounds_cache:
            self._bounds_cache[rva] = port_rvas.func_bounds(self.fns, rva)
        return self._bounds_cache[rva]

    def masked(self, start: int, end: int) -> tuple[bytes, bytearray, list]:
        key = (start, end)
        if key not in self._masked_cache:
            self._masked_cache[key] = port_rvas.masked(self.img, start, end)
        return self._masked_cache[key]

    def rdata_bytes(self) -> tuple[int, bytes] | None:
        for name, va, vsz, _rsz, _rptr in self.secs:
            if name == ".rdata":
                return va, bytes(self.img[va : va + vsz])
        return None


def find_cached(old_ctx: ImageContext, new_ctx: ImageContext, rva: int) -> list[int]:
    key = (id(new_ctx), rva)
    if key in old_ctx._find_cache:
        return old_ctx._find_cache[key]
    start, end = old_ctx.func_bounds(rva)
    code, mask, _ = old_ctx.masked(start, end)
    hits: list[int] = []
    for n in (32, 64, 128, 256, len(code)):
        n = min(n, len(code))
        raw_hits = scan_masked_literal(new_ctx.text_hay, new_ctx.text_base, code, mask, n=n)
        hits = [h for h in raw_hits if h in new_ctx.starts] or raw_hits
        if len(hits) <= 1 or n == len(code):
            break
    res = [h + rva - start for h in hits]
    old_ctx._find_cache[key] = res
    return res


def same_code_cached(old_ctx: ImageContext, new_ctx: ImageContext, rva: int, port: int) -> bool:
    fs, fe = old_ctx.func_bounds(rva)
    gs, ge = new_ctx.func_bounds(port)
    a = old_ctx.masked(fs, fe)[2]
    b = new_ctx.masked(gs, ge)[2]
    return len(a) == len(b) and all(x.mnemonic == y.mnemonic for x, y in zip(a, b))


def check_stolen_boundary(ctx: ImageContext, rva: int, stolen: int) -> dict:
    code = bytes(ctx.img[rva : rva + stolen + 16])
    pos = 0
    rip_insns: list[str] = []
    exact = False
    for ins in MD.disasm(code, rva):
        off = ins.address - rva
        if off >= stolen:
            break
        if any(op.type == X.X86_OP_MEM and op.mem.base == X.X86_REG_RIP for op in ins.operands) or (
            (ins.group(X.X86_GRP_JUMP) or ins.group(X.X86_GRP_CALL)) and ins.imm_size == 4
        ):
            rip_insns.append(f"+{off:#x}: {ins.mnemonic} {ins.op_str}")
        pos = off + ins.size
        if pos == stolen:
            exact = True
            break
        if pos > stolen:
            break
    return {
        "stolen": stolen,
        "exact_boundary": exact,
        "end_offset": pos,
        "rip_rel_in_prologue": rip_insns,
    }


def _combine_c_byte_pattern(text: str, pat_var: str, mask_var: str | None) -> list[int | None]:
    pat = parse_c_byte_array(text, pat_var)
    mask = None if (mask_var is None or mask_var == "NULL") else parse_c_byte_array(text, mask_var)
    return [b if (mask is None or mask[i]) else None for i, b in enumerate(pat)]


def collect_patterns(store_mode: str = "steam") -> list[dict]:
    items: list[dict] = []

    for lua in sorted((REPO_ROOT / "signatures").glob("*.lua")):
        txt = lua.read_text(encoding="utf-8")
        m = re.search(r'return\s+"([0-9A-Fa-f?\s]+)"', txt)
        if m:
            pat = parse_aob_string(m.group(1))
            items.append(
                {
                    "group": "ue4ss",
                    "name": lua.stem,
                    "target": "exe",
                    "pattern": pat,
                    "variants": [{"variant": lua.stem, "pattern": pat}],
                    "source": str(lua.relative_to(REPO_ROOT)),
                }
            )

    obj_txt = (REPO_ROOT / "crates/blam-live/src/objects.rs").read_text(encoding="utf-8")
    nam_txt = (REPO_ROOT / "crates/blam-live/src/names.rs").read_text(encoding="utf-8")
    m_obj = re.search(r'GUOBJECTARRAY_SIG[^=]+=\s*"([^"]+)"', obj_txt)
    m_nam = re.search(r'FNAME_CONSTRUCTOR_SIG[^=]+=\s*"([^"]+)"', nam_txt)
    if m_obj:
        pat = parse_aob_string(m_obj.group(1))
        items.append(
            {
                "group": "blam_live_exe",
                "name": "GUOBJECTARRAY_SIG",
                "target": "exe",
                "pattern": pat,
                "variants": [{"variant": "GUOBJECTARRAY_SIG", "pattern": pat}],
                "source": "crates/blam-live/src/objects.rs",
            }
        )
    if m_nam:
        pat = parse_aob_string(m_nam.group(1))
        items.append(
            {
                "group": "blam_live_exe",
                "name": "FNAME_CONSTRUCTOR_SIG",
                "target": "exe",
                "pattern": pat,
                "variants": [{"variant": "FNAME_CONSTRUCTOR_SIG", "pattern": pat}],
                "source": "crates/blam-live/src/names.rs",
            }
        )

    for name, rel in [
        ("frame_times.DrawStat", "native/frame_times/mjolnir_frame_times.c"),
        ("flycam.ReadInput", "native/flycam/mjolnir_flycam.c"),
        ("test_input.ReadInput", "native/test_input/mjolnir_test_input.c"),
        ("forge.ReadInput", "native/forge/mjolnir_forge.c"),
    ]:
        p = REPO_ROOT / rel
        variants = parse_c_short_patterns(p)
        items.append(
            {
                "group": "native_exe",
                "name": name,
                "target": "exe",
                "pattern": variants[0]["pattern"],
                "variants": variants,
                "source": rel,
            }
        )

    lobby_c = (REPO_ROOT / "native/lobby/mjolnir_lobby.c").read_text(encoding="utf-8")
    lifts_h = (REPO_ROOT / "native/lobby/lifts_runtime.h").read_text(encoding="utf-8")
    lev_h = (REPO_ROOT / "native/lobby/levitate_runtime.h").read_text(encoding="utf-8")
    lg_h = (REPO_ROOT / "native/lobby/listener_guard.h").read_text(encoding="utf-8")
    lobby_all = "\n".join([lobby_c, lifts_h, lev_h, lg_h])

    stolen_map: dict[str, int] = {}
    for m in re.finditer(r"#define\s+(\w+)_STOLEN(_CU5)?\s+(\d+)", lobby_all):
        stolen_map[f"{m.group(1)}{m.group(2) or ''}"] = int(m.group(3))

    seen_vars: set[str] = set()
    scan_re = re.compile(
        r'SCAN_(EXE|SIM|STORE|EXE2|SIM2)\(\s*(SCAN_\w+)\s*,\s*(?:(STORE_\w+)\s*,\s*)?"([^"]+)"\s*,\s*'
        r'(\w+)\s*,\s*(\w+)(?:\s*,\s*(\w+)\s*,\s*(\w+))?\s*\)'
    )
    for kind, sid, store, label, pat1, mask1, pat2, mask2 in scan_re.findall(lobby_c):
        if store == "STORE_XBOX" and store_mode == "steam":
            continue
        if store == "STORE_STEAM" and store_mode == "xbox":
            continue
        target = "sim" if kind in ("SIM", "SIM2") else "exe"
        variants = [
            {
                "variant": pat1,
                "pattern": _combine_c_byte_pattern(lobby_all, pat1, mask1),
                "stolen": stolen_map.get(pat1),
            }
        ]
        seen_vars.add(pat1)
        if pat2:
            variants.append(
                {
                    "variant": pat2,
                    "pattern": _combine_c_byte_pattern(lobby_all, pat2, mask2 or None),
                    "stolen": stolen_map.get(pat2, stolen_map.get(pat1)),
                }
            )
            seen_vars.add(pat2)
        items.append(
            {
                "group": f"lobby_{target}",
                "name": f"{sid} ({label})",
                "target": target,
                "pattern": variants[0]["pattern"],
                "variants": variants,
                "stolen": variants[0]["stolen"],
                "patched_only": sid == "SCAN_MAIN_TICK_PATCHED",
                "source": "native/lobby/mjolnir_lobby.c",
            }
        )

    extra_lobby = [
        ("LOCAL_IDENTITY", "LOCAL_IDENTITY_MASK", "sim"),
        ("REGISTER_PEER", None, "exe"),
        ("REQUEST_PROPERTIES", "REQUEST_PROPERTIES_MASK", "sim"),
        ("GAME_GLOBALS", "GAME_GLOBALS_MASK", "sim"),
        ("LOAD_MAP", None, "sim"),
        ("GAME_CHANGE", None, "sim"),
        ("CLEAR_MASK", None, "sim"),
        ("CLEAR_ALL", None, "sim"),
        ("BUILD_GAME", None, "sim"),
        ("VARIANT_SET", "VARIANT_SET_MASK", "sim"),
        ("TEAM_SET", None, "sim"),
        ("ROUND_END", None, "sim"),
        ("SND_OBJECT", None, "sim"),
        ("SND_START", None, "sim"),
        ("SIM_EVENT", None, "sim"),
        ("ENTITY_OBJECT", None, "sim"),
        ("EXE_RESOLVE", None, "exe"),
        ("AUDIO_BIND", None, "exe"),
    ]
    for pat_var, mask_var, target in extra_lobby:
        if pat_var in seen_vars:
            continue
        variants = [
            {
                "variant": pat_var,
                "pattern": _combine_c_byte_pattern(lobby_all, pat_var, mask_var),
                "stolen": stolen_map.get(pat_var),
            }
        ]
        cu5_var = f"{pat_var}_CU5"
        if re.search(rf"static\s+const\s+unsigned\s+char\s+{re.escape(cu5_var)}\[\]", lobby_all):
            cu5_mask = None
            if mask_var is not None:
                cand_mask = f"{mask_var}_CU5"
                if re.search(rf"static\s+const\s+unsigned\s+char\s+{re.escape(cand_mask)}\[\]", lobby_all):
                    cu5_mask = cand_mask
                else:
                    cu5_mask = mask_var
            variants.append(
                {
                    "variant": cu5_var,
                    "pattern": _combine_c_byte_pattern(lobby_all, cu5_var, cu5_mask),
                    "stolen": stolen_map.get(cu5_var, stolen_map.get(pat_var)),
                }
            )
        items.append(
            {
                "group": f"lobby_extra_{target}",
                "name": pat_var,
                "target": target,
                "pattern": variants[0]["pattern"],
                "variants": variants,
                "stolen": variants[0]["stolen"],
                "patched_only": False,
                "source": "native/lobby/mjolnir_lobby.c",
            }
        )

    tt_txt = (REPO_ROOT / "crates/blam-live/src/tagtable.rs").read_text(encoding="utf-8")
    for m in re.finditer(
        r'Anchor\s*\{\s*name:\s*"([^"]+)",\s*pattern:\s*"([^"]+)",\s*disp_at:\s*(\d+),?\s*\}',
        tt_txt,
        re.S,
    ):
        pat = parse_aob_string(m.group(2))
        items.append(
            {
                "group": "blam_live_sim",
                "name": m.group(1),
                "target": "sim",
                "pattern": pat,
                "variants": [{"variant": m.group(1), "pattern": pat}],
                "disp_at": int(m.group(3)),
                "source": "crates/blam-live/src/tagtable.rs",
            }
        )

    return items


def port_global_fast(
    old_ctx: ImageContext, new_ctx: ImageContext, target: int, max_agree: int = 6
) -> dict[int, list[int]]:
    """Fast RIP-relative global finder verifying exact decoded RIP targets and early-stopping."""
    rip = old_ctx.ensure_rip()
    candidates = rip.refs_to(target)
    results: dict[int, list[int]] = {}
    tested_funcs: set[int] = set()

    # Prefer medium-sized functions (24..2048 B) first to avoid disassembling giant
    # monoliths or ambiguous 6-byte thunks when porting widely-referenced globals like GMalloc.
    sized: list[tuple[int, int, int, int, int]] = []
    seen_fs: set[int] = set()
    pri0_count = 0
    step = max(1, len(candidates) // 512)
    for dpos in candidates[::step]:
        fs, fe = old_ctx.func_bounds(dpos)
        if fs in seen_fs:
            continue
        seen_fs.add(fs)
        fsize = fe - fs
        pri = 0 if (32 <= fsize <= 1536) else (1 if fsize <= 8192 else 2)
        if pri == 0:
            pri0_count += 1
        sized.append((pri, abs(fsize - 200), dpos, fs, fe))
        if pri0_count >= 64:
            break
    sized.sort(key=lambda t: (t[0], t[1]))

    for _pri, _score, dpos, fs, fe in sized[:64]:
        tested_funcs.add(fs)
        insns = old_ctx.masked(fs, fe)[2]
        match_idx = None
        for i, ins in enumerate(insns):
            if ins.address <= dpos < ins.address + ins.size:
                for op in ins.operands:
                    if op.type == X.X86_OP_MEM and op.mem.base == X.X86_REG_RIP:
                        if ins.address + ins.size + op.mem.disp == target:
                            match_idx = i
                            break
                break
        if match_idx is None:
            continue

        hits = find_cached(old_ctx, new_ctx, fs)
        if len(hits) != 1:
            continue
        gs, ge = new_ctx.func_bounds(hits[0])
        oins = new_ctx.masked(gs, ge)[2]
        if match_idx >= len(oins) or insns[match_idx].mnemonic != oins[match_idx].mnemonic:
            continue
        mem = [op for op in oins[match_idx].operands if op.type == X.X86_OP_MEM and op.mem.base == X.X86_REG_RIP]
        if mem:
            value = oins[match_idx].address + oins[match_idx].size + mem[0].mem.disp
            bucket = results.setdefault(value, [])
            bucket.append(fs)
            if len(bucket) >= max_agree:
                break
    return results


def disambiguate_func_by_caller(
    old_ctx: ImageContext, new_ctx: ImageContext, old_rva: int, candidate_hits: list[int], max_callers: int = 4
) -> int | None:
    """Resolve tiny/identical-body functions by porting unique `E8` call sites."""
    call_sites = old_ctx.ensure_rip().calls_to(old_rva)
    candidate_set = set(candidate_hits)
    votes: dict[int, int] = {}
    seen_funcs: set[int] = set()

    for call_rva in call_sites[:64]:
        fs, fe = old_ctx.func_bounds(call_rva)
        if fs in seen_funcs or (fe - fs) > 8192:
            continue
        seen_funcs.add(fs)
        fhits = find_cached(old_ctx, new_ctx, fs)
        if len(fhits) != 1:
            continue
        insns = old_ctx.masked(fs, fe)[2]
        idx = next((i for i, ins in enumerate(insns) if ins.address == call_rva), None)
        if idx is None:
            continue
        gs, ge = new_ctx.func_bounds(fhits[0])
        oins = new_ctx.masked(gs, ge)[2]
        if idx >= len(oins) or oins[idx].mnemonic != "call":
            continue
        new_call_rva = oins[idx].address
        if new_ctx.img[new_call_rva] != 0xE8:
            continue
        disp = struct.unpack_from("<i", bytes(new_ctx.img[new_call_rva + 1 : new_call_rva + 5]))[0]
        target_new = new_call_rva + 5 + disp
        if target_new in candidate_set:
            votes[target_new] = votes.get(target_new, 0) + 1
            if len(seen_funcs) >= max_callers and len(votes) == 1:
                break
        if len(seen_funcs) >= 16:
            break
    if len(votes) == 1:
        return next(iter(votes))
    return None


def port_vtable_by_slots(old_ctx: ImageContext, new_ctx: ImageContext, old_vtable_rva: int) -> list[int]:
    """Port a vtable in `.rdata` by matching pairs of virtual method slots."""
    rdata = new_ctx.rdata_bytes()
    if rdata is None:
        return []
    rva_base, hay = rdata

    # Scan the first 12 qword slots and find adjacent pairs whose target functions
    # live cleanly inside `.pdata` and resolve uniquely.
    resolved_slots: list[tuple[int, int] | None] = []
    for i in range(12):
        ptr = struct.unpack_from("<Q", bytes(old_ctx.img[old_vtable_rva + i * 8 : old_vtable_rva + (i + 1) * 8]))[0]
        if ptr < old_ctx.image_base or ptr >= old_ctx.image_base + len(old_ctx.img):
            resolved_slots.append(None)
            continue
        fn_rva = ptr - old_ctx.image_base
        fs, fe = old_ctx.func_bounds(fn_rva)
        if not (fs <= fn_rva < fe):
            resolved_slots.append(None)
            continue
        hits = find_cached(old_ctx, new_ctx, fn_rva)
        resolved_slots.append((i, new_ctx.image_base + hits[0]) if len(hits) == 1 else None)

    for i in range(len(resolved_slots) - 1):
        a, b = resolved_slots[i], resolved_slots[i + 1]
        if a is None or b is None:
            continue
        needle = struct.pack("<QQ", a[1], b[1])
        out: list[int] = []
        pos = 0
        while True:
            idx = hay.find(needle, pos)
            if idx < 0:
                break
            cand = rva_base + idx - i * 8
            if cand >= 0:
                out.append(cand)
            pos = idx + 8
        if len(out) == 1:
            return out
    return []


def port_patch_site(old_ctx: ImageContext, new_ctx: ImageContext, entry: dict) -> dict:
    old_rva = int(entry["rva"], 16)
    old_fs, old_fe = old_ctx.func_bounds(old_rva)

    # Some tiny leaf functions (e.g. MEGALO[3] at 0x45b160) sit in a gap between `.pdata`
    # ranges (`old_rva >= old_fe`). Handle them with a wider `.text` context scan.
    if old_rva >= old_fe:
        if entry["kind"] != "patch":
            return {"status": "OUTSIDE_PDATA", "old_bounds": [f"0x{old_fs:x}", f"0x{old_fe:x}"]}
        raw = bytes.fromhex(entry["bytes"])
        actual = bytes(old_ctx.img[old_rva : old_rva + len(raw)])
        if actual != raw:
            return {"status": "OLD_BYTES_MISMATCH", "expected": raw.hex(), "actual": actual.hex()}
        span_start = max(old_ctx.text_base, old_rva - 24)
        span_end = min(old_ctx.text_base + len(old_ctx.text_hay), old_rva + len(raw) + 24)
        code, mask, _ = port_rvas.masked(old_ctx.img, span_start, span_end)
        hits = scan_masked_literal(new_ctx.text_hay, new_ctx.text_base, code, mask)
        delta = old_rva - span_start
        matches = [h + delta for h in hits]
        return {
            "status": "MATCHED" if len(matches) == 1 else ("AMBIGUOUS" if matches else "NOT_FOUND"),
            "new_rva": f"0x{matches[0]:x}" if len(matches) == 1 else None,
            "leaf_gap": True,
            "matches": [f"0x{m:x}" for m in matches[:8]],
        }

    hits = find_cached(old_ctx, new_ctx, old_fs)
    if len(hits) != 1:
        return {
            "status": "AMBIGUOUS" if hits else "MISSING_FUNC",
            "new_func_rvas": [f"0x{h:x}" for h in hits[:8]],
        }
    new_func = hits[0]
    gs, ge = new_ctx.func_bounds(new_func)
    hay = bytes(new_ctx.img[gs:ge])

    if entry["kind"] == "call_site":
        target_old = int(entry["target_rva"], 16)
        thits = find_cached(old_ctx, new_ctx, target_old)
        if len(thits) != 1:
            return {"status": "MISSING_TARGET", "new_func": f"0x{new_func:x}"}
        target_new = thits[0]
        matches = []
        for off in range(len(hay) - 5):
            if hay[off] == 0xE8:
                disp = struct.unpack_from("<i", hay, off + 1)[0]
                if gs + off + 5 + disp == target_new:
                    matches.append(gs + off)
        return {
            "status": "MATCHED" if len(matches) == 1 else ("AMBIGUOUS" if matches else "NOT_FOUND"),
            "new_rva": f"0x{matches[0]:x}" if len(matches) == 1 else None,
            "new_func": f"0x{new_func:x}",
            "matches": [f"0x{m:x}" for m in matches],
        }

    raw = bytes.fromhex(entry["bytes"])
    actual = bytes(old_ctx.img[old_rva : old_rva + len(raw)])
    if actual != raw:
        return {
            "status": "OLD_BYTES_MISMATCH",
            "expected": raw.hex(),
            "actual": actual.hex(),
        }

    # Build a masked surrounding window from the `.pdata` function so short instructions
    # like `je +0x31` match uniquely within the ported function body.
    code, mask, _ = old_ctx.masked(old_fs, old_fe)
    ctx_start = max(old_fs, old_rva - 10)
    ctx_end = min(old_fe, old_rva + max(len(raw), 10) + 10)
    sub_code = code[ctx_start - old_fs : ctx_end - old_fs]
    sub_mask = mask[ctx_start - old_fs : ctx_end - old_fs]
    # Also enforce exact match of any explicit mask inside `raw` if `mask_rel32_at` was set.
    delta_in_ctx = old_rva - ctx_start
    ctx_matches = scan_masked_literal(hay, gs, sub_code, sub_mask)
    matches = [m + delta_in_ctx for m in ctx_matches]
    if not matches and len(raw) >= 6:
        pat = list(raw)
        if entry.get("mask_rel32_at") is not None:
            for k in range(4):
                pat[entry["mask_rel32_at"] + k] = None
        fallback_code = bytes(0 if b is None else b for b in pat)
        fallback_mask = bytes(0 if b is None else 1 for b in pat)
        matches = scan_masked_literal(hay, gs, fallback_code, fallback_mask)
    return {
        "status": "MATCHED" if len(matches) == 1 else ("AMBIGUOUS" if matches else "NOT_FOUND"),
        "new_rva": f"0x{matches[0]:x}" if len(matches) == 1 else None,
        "new_func": f"0x{new_func:x}",
        "whole_func_matches": same_code_cached(old_ctx, new_ctx, old_fs, new_func),
        "matches": [f"0x{m:x}" for m in matches],
    }


def port_entry(
    old_ctx: ImageContext,
    new_ctx: ImageContext,
    entry: dict,
    ported_by_name: dict[str, int],
) -> dict:
    kind = entry["kind"]
    old_rva = int(entry["rva"], 16)
    if kind in ("patch", "call_site"):
        res = port_patch_site(old_ctx, new_ctx, entry)
        return {**entry, **res}

    if kind == "func":
        hits = find_cached(old_ctx, new_ctx, old_rva)
        if len(hits) == 1:
            ported_by_name[entry["name"]] = hits[0]
            exact = same_code_cached(old_ctx, new_ctx, old_rva, hits[0])
            return {
                **entry,
                "status": "EXACT" if exact else "BODY_DIFFERS",
                "new_rva": f"0x{hits[0]:x}",
            }
        if len(hits) > 1:
            disamb = disambiguate_func_by_caller(old_ctx, new_ctx, old_rva, hits)
            if disamb is not None:
                ported_by_name[entry["name"]] = disamb
                exact = same_code_cached(old_ctx, new_ctx, old_rva, disamb)
                return {
                    **entry,
                    "status": "EXACT" if exact else "BODY_DIFFERS",
                    "new_rva": f"0x{disamb:x}",
                    "via_caller": True,
                }
        return {
            **entry,
            "status": "AMBIGUOUS" if hits else "MISSING",
            "hits": [f"0x{h:x}" for h in hits[:8]],
        }

    if kind in ("global", "vtable"):
        found = port_global_fast(old_ctx, new_ctx, old_rva)
        if len(found) == 1:
            new_rva, callers = next(iter(found.items()))
            ported_by_name[entry["name"]] = new_rva
            return {
                **entry,
                "status": "MATCHED",
                "new_rva": f"0x{new_rva:x}",
                "agreeing_funcs": len(callers),
            }
        if found:
            best_rva, best_callers = max(found.items(), key=lambda kv: len(kv[1]))
            # If the top candidate has at least 2 agreeing callers and strictly beats second place,
            # report top candidate clearly while noting runner-up only if tied or close.
            sorted_cands = sorted(found.items(), key=lambda kv: len(kv[1]), reverse=True)
            if len(best_callers) >= 2 and (len(sorted_cands) == 1 or len(best_callers) >= len(sorted_cands[1][1]) * 2):
                ported_by_name[entry["name"]] = best_rva
                return {
                    **entry,
                    "status": "MATCHED",
                    "new_rva": f"0x{best_rva:x}",
                    "agreeing_funcs": len(best_callers),
                    "minor_candidates": len(sorted_cands) - 1,
                }
            return {
                **entry,
                "status": "AMBIGUOUS",
                "new_rva": f"0x{best_rva:x}",
                "candidates": {f"0x{k:x}": len(v) for k, v in sorted_cands[:6]},
            }
        if kind == "vtable":
            vhits = port_vtable_by_slots(old_ctx, new_ctx, old_rva)
            if len(vhits) == 1:
                ported_by_name[entry["name"]] = vhits[0]
                return {
                    **entry,
                    "status": "MATCHED",
                    "new_rva": f"0x{vhits[0]:x}",
                    "via_vtable_slots": True,
                }
            if vhits:
                return {
                    **entry,
                    "status": "AMBIGUOUS",
                    "hits": [f"0x{h:x}" for h in vhits[:8]],
                }
        return {**entry, "status": "CHECK_VTABLE" if kind == "vtable" else "MISSING"}

    if kind == "table_ptr":
        table_name = entry["table"]
        off = int(entry["offset"])
        if table_name not in ported_by_name:
            return {**entry, "status": "MISSING_TABLE_BASE", "table": table_name}
        new_table_rva = ported_by_name[table_name]
        ptr = struct.unpack_from("<Q", bytes(new_ctx.img[new_table_rva + off : new_table_rva + off + 8]))[0]
        if ptr < new_ctx.image_base or ptr >= new_ctx.image_base + len(new_ctx.img):
            return {**entry, "status": "INVALID_TABLE_PTR", "raw_ptr": f"0x{ptr:x}"}
        new_rva = ptr - new_ctx.image_base
        ported_by_name[entry["name"]] = new_rva
        return {
            **entry,
            "status": "MATCHED",
            "new_rva": f"0x{new_rva:x}",
            "via_table": f"{table_name}+{off:#x}",
        }

    if kind == "string":
        needle = entry["ascii"].encode("ascii") + b"\0"
        raw = bytes(new_ctx.img)
        hits = []
        pos = 0
        while True:
            idx = raw.find(needle, pos)
            if idx < 0:
                break
            hits.append(idx)
            pos = idx + 1
        if len(hits) == 1:
            ported_by_name[entry["name"]] = hits[0]
        return {
            **entry,
            "status": "MATCHED" if len(hits) == 1 else ("AMBIGUOUS" if hits else "MISSING"),
            "new_rva": f"0x{hits[0]:x}" if len(hits) == 1 else None,
            "hits": [f"0x{h:x}" for h in hits[:8]],
        }

    return {**entry, "status": "UNSUPPORTED_KIND"}


def evaluate_pattern_item(ctx: ImageContext, item: dict) -> tuple[dict, bool, bool, bool]:
    """Scan all pattern variants in `item` against `ctx`.

    Returns `(record, is_failure, is_boundary_failure, is_expected_patched_only)`.
    An entry is `OK` when at least one variant resolves uniquely (`hits == 1`) and
    all uniquely-resolving variants agree on the same address.
    """
    variants = item.get("variants") or [
        {"variant": item["name"], "pattern": item["pattern"], "stolen": item.get("stolen")}
    ]
    variant_results = []
    unique_matches = []
    ambiguous_matches = []
    for v in variants:
        vhits = scan_text_pattern(ctx, v["pattern"])
        variant_results.append((v, vhits))
        if len(vhits) == 1:
            unique_matches.append((v, vhits))
        elif len(vhits) > 1:
            ambiguous_matches.append((v, vhits))

    is_failure = False
    is_boundary_failure = False
    is_patched_only = False

    unique_addrs = {vhits[0] for _v, vhits in unique_matches}
    if len(unique_addrs) == 1:
        matched_v, hits = unique_matches[0]
        status = "OK"
    elif len(unique_addrs) > 1:
        matched_v, hits = unique_matches[0]
        hits = sorted(unique_addrs)
        status = "AMBIGUOUS"
        is_failure = True
    elif ambiguous_matches:
        matched_v, hits = ambiguous_matches[0]
        status = "AMBIGUOUS"
        is_failure = True
    elif item.get("patched_only"):
        matched_v, hits = variants[0], []
        status = "EXPECTED_PATCHED_ONLY"
        is_patched_only = True
    else:
        matched_v, hits = variants[0], []
        status = "NO_MATCH"
        is_failure = True

    rec = {
        "group": item["group"],
        "name": item["name"],
        "target": item["target"],
        "status": status,
        "hits": [f"0x{h:x}" for h in hits[:8]],
        "hit_count": len(hits),
        "source": item["source"],
    }
    if len(variants) > 1:
        rec["variants"] = [
            {"variant": v["variant"], "hit_count": len(vhits), "hits": [f"0x{h:x}" for h in vhits[:4]]}
            for v, vhits in variant_results
        ]
        if status == "OK":
            rec["matched_variant"] = matched_v["variant"]

    stolen = matched_v.get("stolen", item.get("stolen"))
    if status == "OK" and item.get("disp_at") is not None:
        disp_at = item["disp_at"]
        disp = struct.unpack_from("<i", bytes(ctx.img[hits[0] + disp_at : hits[0] + disp_at + 4]))[0]
        rec["resolved_rva"] = f"0x{hits[0] + disp_at + 4 + disp:x}"
    if status == "OK" and stolen is not None:
        b = check_stolen_boundary(ctx, hits[0], stolen)
        rec["stolen_check"] = b
        if not b["exact_boundary"]:
            is_boundary_failure = True
    return rec, is_failure, is_boundary_failure, is_patched_only


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--new-exe", type=Path, required=True)
    ap.add_argument("--new-sim", type=Path, required=True)
    ap.add_argument("--old-exe", type=Path)
    ap.add_argument("--old-sim", type=Path)
    ap.add_argument("--dump", action="store_true", help="--new-exe is a memory dump")
    ap.add_argument("--store-mode", choices=["steam", "xbox"], default="steam")
    ap.add_argument("--manifest", type=Path, default=REPO_ROOT / "config/cu4_rva_manifest.json")
    ap.add_argument("--patterns-only", action="store_true")
    ap.add_argument("--json", type=Path)
    ap.add_argument("--md", type=Path)
    args = ap.parse_args()

    new_exe_ctx = ImageContext(args.new_exe, dumped=args.dump, build_rip=False)
    new_sim_ctx = ImageContext(args.new_sim, dumped=False, build_rip=False)

    patterns = collect_patterns(args.store_mode)
    pattern_results = []
    pattern_failures = 0
    boundary_failures = 0
    expected_patched_only = 0

    for item in patterns:
        ctx = new_exe_ctx if item["target"] == "exe" else new_sim_ctx
        rec, is_fail, is_bfail, is_patched = evaluate_pattern_item(ctx, item)
        if is_fail:
            pattern_failures += 1
        if is_bfail:
            boundary_failures += 1
        if is_patched:
            expected_patched_only += 1
        pattern_results.append(rec)

    port_results = {"exe": [], "sim": []}
    if not args.patterns_only and args.old_exe and args.old_sim:
        manifest = json.loads(args.manifest.read_text(encoding="utf-8"))
        old_exe_ctx = ImageContext(args.old_exe, dumped=False, build_rip=True)
        old_sim_ctx = ImageContext(args.old_sim, dumped=False, build_rip=True)
        ported_exe_names: dict[str, int] = {}
        ported_sim_names: dict[str, int] = {}
        for entry in manifest["exe"]:
            port_results["exe"].append(port_entry(old_exe_ctx, new_exe_ctx, entry, ported_exe_names))
        for entry in manifest["sim"]:
            port_results["sim"].append(port_entry(old_sim_ctx, new_sim_ctx, entry, ported_sim_names))

    active_total = len(pattern_results) - expected_patched_only
    ok_total = sum(1 for r in pattern_results if r["status"] == "OK")
    report = {
        "new_exe": new_exe_ctx.meta,
        "new_sim": new_sim_ctx.meta,
        "old_exe": pe_meta(args.old_exe) if args.old_exe else None,
        "old_sim": pe_meta(args.old_sim) if args.old_sim else None,
        "pattern_summary": {
            "total": len(pattern_results),
            "active_total": active_total,
            "ok": ok_total,
            "expected_patched_only": expected_patched_only,
            "failures": pattern_failures,
            "boundary_failures": boundary_failures,
        },
        "patterns": pattern_results,
        "ported": port_results,
    }

    if args.json:
        args.json.parent.mkdir(parents=True, exist_ok=True)
        args.json.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")

    lines = [
        "# MJOLNIR Binary Port & Pattern Report",
        "",
        f"- **New Exe:** `{report['new_exe']['timestamp']}` ({report['new_exe']['size']:,} B, `{report['new_exe']['sha256'][:16]}...`)",
        f"- **New Sim DLL:** `{report['new_sim']['timestamp']}` ({report['new_sim']['size']:,} B, `{report['new_sim']['sha256'][:16]}...`)",
        f"- **Patterns:** {ok_total}/{active_total} active unique (+{expected_patched_only} patched-only skipped on unpatched disk), {boundary_failures} stolen-byte boundary errors",
        "",
        "## Pattern Failures & Boundary Issues",
        "",
    ]
    bad_pats = [
        r
        for r in pattern_results
        if r["status"] not in ("OK", "EXPECTED_PATCHED_ONLY")
        or (r.get("stolen_check") and not r["stolen_check"]["exact_boundary"])
    ]
    if not bad_pats:
        lines.append("All active AOB patterns resolved uniquely and all inline hook stolen-byte boundaries aligned cleanly.")
    else:
        for r in bad_pats:
            lines.append(f"- `{r['group']}` `{r['name']}` ({r['target']}): **{r['status']}** hits={r['hits']} stolen={r.get('stolen_check')}")

    for side in ("exe", "sim"):
        rows = port_results[side]
        if not rows:
            continue
        lines.extend(["", f"## Ported {side.upper()} RVAs ({len(rows)} entries)", ""])
        bad_port = [r for r in rows if r["status"] not in ("EXACT", "MATCHED")]
        lines.append(f"- Clean (`EXACT`/`MATCHED`): {len(rows) - len(bad_port)}/{len(rows)}")
        if bad_port:
            lines.append("- Needs attention:")
            for r in bad_port:
                lines.append(
                    f"  - `{r['group']}` `{r['name']}` ({r['rva']}): **{r['status']}** -> {r.get('new_rva') or r.get('hits') or r.get('candidates') or ''}"
                )

    md_text = "\n".join(lines) + "\n"
    if args.md:
        args.md.parent.mkdir(parents=True, exist_ok=True)
        args.md.write_text(md_text, encoding="utf-8")
    print(md_text)
    return 1 if (pattern_failures or boundary_failures) else 0


if __name__ == "__main__":
    raise SystemExit(main())
