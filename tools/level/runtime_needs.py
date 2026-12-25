"""The CE runtime pack a level needs, and whether a pack's runtime range
admits an older one.

A game variant declares the object types its script creates, and the
simulation drops the whole script of a variant that declares an entry the
installed multiplayer object type list lacks. MJOLNIRLevelLoader declares the
types a level's `random_items` groups name when a match starts, so a level
whose groups name an entry a runtime release added (`runtime` in
defs/level/object-types.json) loses its game types' rules on an older
runtime. Such a level is packed only with a runtime range that starts at or
after that release.

The tools that pack a level ask here before they bake anything
(add_objectives.py, add_netgame.py, pack_remastered.py); `mjolnir map pack`
makes the same check itself (crates/blam-cli/src/megalo.rs).
"""
import json
import os
import re

OBJECT_TYPES = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..", "defs", "level",
                            "object-types.json")

_COMPARATOR = re.compile(r"^(=|>=|>|<=|<|~|\^)?\s*v?(\d+|[xX*])(?:\.(\d+|[xX*]))?(?:\.(\d+|[xX*]))?(?:[-+][0-9A-Za-z.+-]*)?$")
_VERSION = re.compile(r"^(\d+)\.(\d+)\.(\d+)")


def version(text):
    """`1.33.0` as (1, 33, 0)."""
    m = _VERSION.match(str(text).strip())
    if not m:
        raise ValueError(f"{text!r} is not a version")
    return tuple(int(n) for n in m.groups())


def floor(runtime_range):
    """The lowest version a dependency range admits, as the launcher reads
    ranges (comparators joined by commas: `^1.8.0`, `>=1.30.0, <2.0.0`,
    `~1.32`, `1.33.0`). (0, 0, 0) for a range with no lower bound, and for
    one this cannot read. `>1.32.0` counts from 1.32.0: nothing between it
    and the next release is told apart."""
    best = (0, 0, 0)
    for part in str(runtime_range).split(","):
        m = _COMPARATOR.match(part.strip())
        if not m:
            return (0, 0, 0)
        op, parts = m.group(1), m.groups()[1:]
        if op in ("<", "<=") or parts[0] in ("x", "X", "*"):
            continue
        low = tuple(int(n) if n and n.isdigit() else 0 for n in parts)
        best = max(best, low)
    return best


def table(path=OBJECT_TYPES):
    """The multiplayer object type list's rows by index."""
    with open(path, encoding="utf-8") as f:
        return {row["index"]: row for row in json.load(f)["object_types"]}


def problems(level, runtime_range, rows=None):
    """Why `level` cannot go into a pack that asks for `runtime_range`: one
    line for each random item group and object type that needs a later
    runtime than the range's lowest. Empty when it can."""
    rows = table() if rows is None else rows
    low = floor(runtime_range)
    out = []
    for group in level.get("random_items") or []:
        name = f"random_items group {group.get('order')}"
        if group.get("collection"):
            name += f" ({group['collection']})"
        for item in group.get("items") or []:
            row = rows.get(item.get("object_type"))
            if row is None:
                out.append(f"{name}: object type {item.get('object_type')} is not in the multiplayer object type "
                           "list (defs/level/object-types.json)")
            elif row.get("runtime") and version(row["runtime"]) > low:
                out.append(f"{name}: {row['name']} (object type {row['index']}) needs CE runtime {row['runtime']} or "
                           f"later; the pack's runtime range {runtime_range} admits "
                           f"{'.'.join(str(n) for n in low)}")
    return out


def check(level, runtime_range, what="the level"):
    """Stop with every problem named, before anything is baked or packed."""
    found = problems(level, runtime_range)
    if found:
        raise SystemExit(f"{what}: on an older runtime these would cost every game type its script:\n  "
                         + "\n  ".join(found)
                         + "\nNothing was packed. Pass a --runtime range that starts at that runtime.")
