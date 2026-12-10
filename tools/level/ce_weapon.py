"""Inspect staged Halo CE custom weapons (`weapons.json` + `placement.json`)
and emit a role/metric summary or custom tag-map overlay for `gen_ce_level.py`.

Usage:
    python tools/level/ce_weapon.py <staging_dir> [--out <report.json>] [--tag-map <ce-tag-map.json>]
"""

from __future__ import annotations

import argparse
import json
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.abspath(os.path.join(HERE, "..", ".."))
DEFAULT_TAG_MAP = os.path.join(REPO, "defs", "level", "ce-tag-map.json")
if HERE not in sys.path:
    sys.path.insert(0, HERE)

from gen_ce_level import infer_equipment_role, infer_vehicle_role, infer_weapon_role


def norm_asset(path: str) -> str:
    return str(path or "").replace("\\", "/").strip().lower()


def summarize_custom_objects(staging_dir: str, tag_map_path: str = DEFAULT_TAG_MAP) -> dict:
    """Resolve every staged `weap`, `eqip`, and `vehi` into explicit or inferred CU4 roles."""
    with open(tag_map_path, encoding="utf-8") as fh:
        tag_map = json.load(fh)

    w_path = os.path.join(staging_dir, "weapons.json")
    v_path = os.path.join(staging_dir, "vehicles.json")
    p_path = os.path.join(staging_dir, "placement.json")

    w_doc, v_doc, p_doc = {}, {}, {}
    if os.path.isfile(w_path):
        with open(w_path, encoding="utf-8") as fh:
            w_doc = json.load(fh)
    if os.path.isfile(v_path):
        with open(v_path, encoding="utf-8") as fh:
            v_doc = json.load(fh)
    if os.path.isfile(p_path):
        with open(p_path, encoding="utf-8") as fh:
            p_doc = json.load(fh)

    placed_assets = {
        norm_asset(e.get("asset"))
        for e in (p_doc.get("entries") or [])
        if e.get("kind") in ("netgame_equipment", "weapon", "equipment", "vehicle") and e.get("asset")
    }

    weapons_out = {}
    for raw_k, spec in (w_doc.get("weapons") or {}).items():
        k = norm_asset(raw_k)
        explicit = tag_map.get("weapons", {}).get(k)
        inferred = infer_weapon_role(spec, asset=k) if explicit is None else explicit
        trigs = spec.get("triggers") or []
        t0 = trigs[0] if trigs else {}
        proj = t0.get("projectile") or {}
        det = proj.get("detonation_damage") or {}
        imp = proj.get("impact_damage") or {}
        weapons_out[k] = {
            "tag_path": spec.get("tag_path") or raw_k,
            "placed_in_scenario": k in placed_assets,
            "explicit_map": explicit is not None,
            "roles": list(inferred or []),
            "label": spec.get("label") or "",
            "uses_battery": bool(spec.get("uses_battery")),
            "zoom_levels": int(spec.get("zoom_levels") or 0),
            "projectiles_per_shot": int(t0.get("projectiles_per_shot") or 1),
            "rounds_per_second": float(t0.get("rounds_per_second_upper") or 0.0),
            "max_damage": max(
                float(det.get("damage_upper_max") or 0.0),
                float(imp.get("damage_upper_max") or 0.0),
            ),
            "splash_radius": max(
                float(det.get("radius_upper") or 0.0),
                float(imp.get("radius_upper") or 0.0),
            ),
            "model": spec.get("model"),
        }

    equipment_out = {}
    for raw_k, spec in (w_doc.get("equipment") or {}).items():
        k = norm_asset(raw_k)
        explicit = tag_map.get("equipment", {}).get(k)
        inferred = infer_equipment_role(spec, asset=k) if explicit is None else explicit
        equipment_out[k] = {
            "tag_path": spec.get("tag_path") or raw_k,
            "placed_in_scenario": k in placed_assets,
            "explicit_map": explicit is not None,
            "roles": list(inferred or []),
            "powerup_type": spec.get("powerup_type_name"),
            "powerup_time": spec.get("powerup_time"),
            "model": spec.get("model"),
        }

    vehicles_out = {}
    for raw_k, spec in (v_doc.get("vehicles") or {}).items():
        k = norm_asset(raw_k)
        explicit = tag_map.get("vehicles", {}).get(k)
        inferred = (
            infer_vehicle_role(
                spec,
                asset=k,
                vehicle_type=spec.get("vehicle_type_name"),
                vehicle_types_map=tag_map.get("vehicle_types"),
            )
            if explicit is None
            else explicit
        )
        vehicles_out[k] = {
            "tag_path": spec.get("tag_path") or raw_k,
            "placed_in_scenario": k in placed_assets,
            "explicit_map": explicit is not None,
            "roles": list(inferred or []),
            "vehicle_type": spec.get("vehicle_type_name"),
            "seats": [s.get("label") for s in (spec.get("seats") or [])],
            "model": spec.get("model"),
        }

    return {
        "schema_version": 1,
        "staging": os.path.abspath(staging_dir),
        "weapons": weapons_out,
        "equipment": equipment_out,
        "vehicles": vehicles_out,
    }


def main(argv=None) -> int:
    ap = argparse.ArgumentParser(description="Inspect staged CE weapons/equipment/vehicles.")
    ap.add_argument("staging", help="Staged map folder containing weapons.json / vehicles.json")
    ap.add_argument("--out", help="Optional output JSON report path")
    ap.add_argument("--tag-map", default=DEFAULT_TAG_MAP, help="Path to ce-tag-map.json")
    args = ap.parse_args(argv)

    summary = summarize_custom_objects(args.staging, tag_map_path=args.tag_map)
    if args.out:
        os.makedirs(os.path.dirname(os.path.abspath(args.out)), exist_ok=True)
        with open(args.out, "w", encoding="utf-8", newline="\n") as fh:
            json.dump(summary, fh, indent=2)
    placed_w = [v for v in summary["weapons"].values() if v["placed_in_scenario"]]
    placed_v = [v for v in summary["vehicles"].values() if v["placed_in_scenario"]]
    unmapped_w = [k for k, v in summary["weapons"].items() if v["placed_in_scenario"] and not v["roles"]]
    print(
        f"ce_weapon: {len(summary['weapons'])} weapons ({len(placed_w)} placed, {len(unmapped_w)} empty-role), "
        f"{len(summary['equipment'])} equipment, {len(summary['vehicles'])} vehicles ({len(placed_v)} placed)"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
