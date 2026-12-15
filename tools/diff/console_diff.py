"""Diff two `mjolnir console` vocabularies (`console.json`) and flag stripped HS functions.

Detects:
- Added / removed HaloScript functions & globals
- Functions newly stubbed (`stub: False -> True`) or newly un-stubbed (`stub: True -> False`)
- Globals that gained or lost backing storage (`dead: True <-> False`)
- Shifted opcode indices for restored cheats (`cheat_all_weapons`, `cheat_all_vehicles`, `drop_safe`)
- Any runtime-critical HS function (used by Warfare, Bots, Kill Floors, Lifts, Custom Maps)
  that was removed or stubbed in the new simulation DLL.

Usage:
    python tools/diff/console_diff.py old_console.json new_console.json [--json out.json] [--md out.md]
"""

from __future__ import annotations

import argparse
import json
import sys
from pathlib import Path

RESTORED_CHEATS = ("cheat_all_weapons", "cheat_all_vehicles", "drop_safe")

RUNTIME_CRITICAL_HS = (
    "ai_living_count",
    "ai_erase",
    "ai_place",
    "ai_braindead",
    "ai_cannot_die",
    "ai_disregard",
    "ai_set_blind",
    "ai_set_deaf",
    "ai_force_active",
    "ai_set_task",
    "cs_run_command_script",
    "unit_enter_vehicle_immediate",
    "unit_open",
    "unit_close",
    "unit_exit_vehicle",
    "unit_falling_damage_disable",
    "unit_kill",
    "unit_lower_weapon",
    "unit_raise_weapon",
    "unit_add_equipment",
    "vehicle_unload",
    "vehicle_load_magic",
    "object_cannot_take_damage",
    "object_can_take_damage",
    "object_set_velocity",
    "object_destroy",
    "object_hide",
    "object_get_health",
    "object_create_anew",
    "objects_detach",
    "object_wake_physics",
    "object_teleport",
    "player_get",
    "fade_in",
)


def diff_console(old: dict, new: dict) -> dict:
    old_fns = {f["name"]: f for f in old.get("functions", [])}
    new_fns = {f["name"]: f for f in new.get("functions", [])}
    old_globs = {g["name"]: g for g in old.get("globals", [])}
    new_globs = {g["name"]: g for g in new.get("globals", [])}

    added_fns = sorted(set(new_fns) - set(old_fns))
    removed_fns = sorted(set(old_fns) - set(new_fns))
    newly_stubbed = []
    newly_live = []
    index_shifted = []
    signature_changed = []

    for name in sorted(set(old_fns) & set(new_fns)):
        a, b = old_fns[name], new_fns[name]
        if not a.get("stub") and b.get("stub"):
            newly_stubbed.append(name)
        elif a.get("stub") and not b.get("stub"):
            newly_live.append(name)
        if a.get("index") != b.get("index"):
            index_shifted.append({"name": name, "old_index": a.get("index"), "new_index": b.get("index")})
        if (a.get("returns"), a.get("parameters")) != (b.get("returns"), b.get("parameters")):
            signature_changed.append(
                {
                    "name": name,
                    "old": {"returns": a.get("returns"), "parameters": a.get("parameters")},
                    "new": {"returns": b.get("returns"), "parameters": b.get("parameters")},
                }
            )

    added_globs = sorted(set(new_globs) - set(old_globs))
    removed_globs = sorted(set(old_globs) - set(new_globs))
    globals_newly_dead = []
    globals_newly_live = []
    globals_index_shifted = []

    for name in sorted(set(old_globs) & set(new_globs)):
        a, b = old_globs[name], new_globs[name]
        if not a.get("dead") and b.get("dead"):
            globals_newly_dead.append(name)
        elif a.get("dead") and not b.get("dead"):
            globals_newly_live.append(name)
        if a.get("index") != b.get("index"):
            globals_index_shifted.append({"name": name, "old_index": a.get("index"), "new_index": b.get("index")})

    critical_failures = []
    for name in RUNTIME_CRITICAL_HS:
        fn = new_fns.get(name)
        if fn is None:
            critical_failures.append({"name": name, "reason": "removed"})
        elif fn.get("stub"):
            critical_failures.append({"name": name, "reason": "stubbed"})

    cheats = {}
    for name in RESTORED_CHEATS:
        fn = new_fns.get(name)
        old_fn = old_fns.get(name)
        cheats[name] = {
            "old_index": old_fn.get("index") if old_fn else None,
            "new_index": fn.get("index") if fn else None,
            "stub": fn.get("stub") if fn else None,
        }

    return {
        "old_build": old.get("build"),
        "new_build": new.get("build"),
        "old_counts": {
            "functions": len(old_fns),
            "live_functions": sum(1 for f in old_fns.values() if not f.get("stub")),
            "globals": len(old_globs),
            "live_globals": sum(1 for g in old_globs.values() if not g.get("dead")),
        },
        "new_counts": {
            "functions": len(new_fns),
            "live_functions": sum(1 for f in new_fns.values() if not f.get("stub")),
            "globals": len(new_globs),
            "live_globals": sum(1 for g in new_globs.values() if not g.get("dead")),
        },
        "added_functions": [
            {"name": n, "index": new_fns[n].get("index"), "stub": new_fns[n].get("stub"), "returns": new_fns[n].get("returns"), "parameters": new_fns[n].get("parameters")}
            for n in added_fns
        ],
        "removed_functions": removed_fns,
        "newly_stubbed_functions": newly_stubbed,
        "newly_live_functions": newly_live,
        "signature_changed_functions": signature_changed,
        "index_shifted_count": len(index_shifted),
        "index_shifted_sample": index_shifted[:30],
        "added_globals": [
            {"name": n, "index": new_globs[n].get("index"), "dead": new_globs[n].get("dead"), "type": new_globs[n].get("type")}
            for n in added_globs
        ],
        "removed_globals": removed_globs,
        "globals_newly_dead": globals_newly_dead,
        "globals_newly_live": globals_newly_live,
        "globals_index_shifted_count": len(globals_index_shifted),
        "restored_cheats": cheats,
        "runtime_critical_checked": len(RUNTIME_CRITICAL_HS),
        "runtime_critical_failures": critical_failures,
    }


def render_markdown(rep: dict) -> str:
    oc, nc = rep["old_counts"], rep["new_counts"]
    lines = [
        "# HaloScript / Console Vocabulary Diff",
        "",
        f"- **Old:** `{rep['old_build']}` — {oc['functions']} functions ({oc['live_functions']} live), {oc['globals']} globals ({oc['live_globals']} live)",
        f"- **New:** `{rep['new_build']}` — {nc['functions']} functions ({nc['live_functions']} live), {nc['globals']} globals ({nc['live_globals']} live)",
        f"- **Functions:** +{len(rep['added_functions'])} added, -{len(rep['removed_functions'])} removed, {len(rep['newly_live_functions'])} un-stubbed, {len(rep['newly_stubbed_functions'])} newly stubbed, {rep['index_shifted_count']} index-shifted",
        f"- **Globals:** +{len(rep['added_globals'])} added, -{len(rep['removed_globals'])} removed, {len(rep['globals_newly_live'])} newly live, {len(rep['globals_newly_dead'])} newly dead",
        f"- **Runtime-critical HS check:** {rep['runtime_critical_checked'] - len(rep['runtime_critical_failures'])}/{rep['runtime_critical_checked']} live",
        "",
    ]
    if rep["runtime_critical_failures"]:
        lines.append("## CRITICAL: Stripped/Removed Runtime HS Functions")
        for item in rep["runtime_critical_failures"]:
            lines.append(f"- `{item['name']}`: **{item['reason']}**")
        lines.append("")
    if rep["newly_live_functions"]:
        lines.append(f"## Newly Un-Stubbed (Live) Functions ({len(rep['newly_live_functions'])})")
        for n in rep["newly_live_functions"]:
            lines.append(f"- `{n}`")
        lines.append("")
    if rep["newly_stubbed_functions"]:
        lines.append(f"## Newly Stubbed Functions ({len(rep['newly_stubbed_functions'])})")
        for n in rep["newly_stubbed_functions"]:
            lines.append(f"- `{n}`")
        lines.append("")
    if rep["added_functions"]:
        lines.append(f"## Added Functions ({len(rep['added_functions'])})")
        for f in rep["added_functions"][:80]:
            state = "stub" if f["stub"] else "live"
            lines.append(f"- `[{f['index']}]` `{f['name']}` ({state}) -> `{f['returns']}` {f['parameters']}")
        lines.append("")
    if rep["added_globals"]:
        lines.append(f"## Added Globals ({len(rep['added_globals'])})")
        for g in rep["added_globals"][:80]:
            state = "dead" if g["dead"] else "live"
            lines.append(f"- `[{g['index']}]` `{g['name']}` ({state}, `{g['type']}`)")
        lines.append("")
    lines.append("## Restored Cheat Indices (`mjolnir_blam_console.c`)")
    for name, info in rep["restored_cheats"].items():
        lines.append(f"- `{name}`: {info['old_index']} -> {info['new_index']} (stub={info['stub']})")
    return "\n".join(lines) + "\n"


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("old_json", type=Path)
    ap.add_argument("new_json", type=Path)
    ap.add_argument("--json", type=Path)
    ap.add_argument("--md", type=Path)
    args = ap.parse_args()

    old = json.loads(args.old_json.read_text(encoding="utf-8"))
    new = json.loads(args.new_json.read_text(encoding="utf-8"))
    rep = diff_console(old, new)
    if args.json:
        args.json.parent.mkdir(parents=True, exist_ok=True)
        args.json.write_text(json.dumps(rep, indent=2) + "\n", encoding="utf-8")
    md = render_markdown(rep)
    if args.md:
        args.md.parent.mkdir(parents=True, exist_ok=True)
        args.md.write_text(md, encoding="utf-8")
    print(md)
    return 1 if rep["runtime_critical_failures"] else 0


if __name__ == "__main__":
    raise SystemExit(main())
