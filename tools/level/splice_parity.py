"""Splice H1/H2/H3/Reach/H4/H2A runtime parity data non-destructively into converted/remastered level.json files.

Usage:
  Single map:
    python tools/level/splice_parity.py --level path/to/level.json --staging path/to/stage_dir [--out out.json] [--overwrite] [--bake-pulses]

  Batch installed maps against local MCC .map caches:
    python tools/level/splice_parity.py --batch-installed <MJOLNIRMaps_dir> --stage-root <scratch_dir> --mjolnir <mjolnir.exe>
"""
import argparse
import glob
import json
import math
import os
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
if HERE not in sys.path:
    sys.path.insert(0, HERE)

import gen_ce_level  # noqa: E402


# Top-level parity keys produced from staged map data. Never includes visual/remaster
# authoring keys (`landscape`, `foliage`, `flux`, `environment`, `lights`, `decor`, `dress`, etc.).
PARITY_KEYS = (
    "kill_volumes",
    "trigger_volumes",
    "soft_ceilings",
    "flight_limits",
    "cluster_graph",
    "lifts",
    "niagara_fx",
    "zone_sets",
    "cinematics",
    "ai_encounters",
    "scenario_scripts",
    "starting_profiles",
)

# H1 / H2 code overrides when `level.json["name"]` alone would be ambiguous or custom-named.
H1_CODE_MAP = {
    "BCK": "beavercreek.map",
    "BDA": "boardingaction.map",
    "BGL": "bloodgulch.map",
    "CHL": "chillout.map",
    "DCN": "dangercanyon.map",
    "DMN": "damnation.map",
    "DRL": "carousel.map",
    "DTI": "deathisland.map",
    "GPH": "gephyrophobia.map",
    "HEH": "hangemhigh.map",
    "ICE": "icefields.map",
    "INF": "infinity.map",
    "LNG": "longest.map",
    "PRS": "prisoner.map",
    "PTP": "putput.map",
    "RAT": "ratrace.map",
    "SDW": "sidewinder.map",
    "TMB": "timberland.map",
    "WIZ": "wizard.map",
}

H2_CODE_MAP = {
    "ASC": "ascension.map",
    "BUR": "burial_mounds.map",
    "BVR": "beavercreek.map",
    "BWS": "backwash.map",
    "CNT": "containment.map",
    "COA": "coagulation.map",
    "COL": "colossus.map",
    "DSL": "derelict.map",
    "DST": "street_sweeper.map",
    "ELO": "elongation.map",
    "FND": "foundation.map",
    "GEM": "gemini.map",
    "HDL": "headlong.map",
    "IVT": "cyclotron.map",
    "LOK": "lockout.map",
    "MID": "midship.map",
    "RLC": "dune.map",
    "SNC": "deltatap.map",
    "TBS": "highplains.map",
    "TRF": "turf.map",
    "TRM": "triplicate.map",
    "UPL": "needle.map",
    "WLK": "warlock.map",
    "WTR": "waterworks.map",
    "ZAN": "zanzibar.map",
}

H3_CODE_MAP = {
    "ARM": "armory.map",
    "BLK": "lockout.map",
    "CIT": "fortress.map",
    "CST": "construct.map",
    "CYB": "cyberdyne.map",
    "DSC": "descent.map",
    "EDG": "s3d_edge.map",
    "EPI": "salvation.map",
    "FND": "warehouse.map",
    "GRD": "guardian.map",
    "HGD": "deadlock.map",
    "ICE": "s3d_turf.map",
    "ISO": "isolation.map",
    "LRS": "zanzibar.map",
    "NRW": "chill.map",
    "ORB": "spacecamp.map",
    "PIT": "cyberdyne.map",
    "RVW": "riverworld.map",
    "SBX": "sandbox.map",
    "SHR": "shrine.map",
    "SNW": "snowbound.map",
    "STD": "bunkerworld.map",
    "VAL": "riverworld.map",
    "WTF": "s3d_waterfall.map",
}

REACH_CODE_MAP = {
    "ANC": "dlc_slayer.map",
    "BDW": "50_panopticon.map",
    "BNY": "70_boneyard.map",
    "BRK": "cex_headlong.map",
    "CND": "condemned.map",
    "CTD": "45_launch_station.map",
    "FRG": "forge_halo.map",
    "PWR": "30_settlement.map",
    "RFL": "52_ivory_tower.map",
    "SPI": "35_island.map",
    "SWD": "20_sword_slayer.map",
    "TMP": "dlc_medium.map",
    "ZLT": "45_aftship.map",
}

H4_CODE_MAP = {
    "ADR": "ca_port.map",
    "BSN": "ca_basin.map",
    "CMP": "ca_gore_valley.map",
    "EXL": "ca_blood_crash.map",
    "HVN": "ca_tower.map",
    "LGB": "ca_deadlycrossing.map",
    "RAG": "ca_basin.map",
    "SLC": "ca_highrise.map",
    "V4H": "z11_valhalla.map",
    "VTX": "ca_redoubt.map",
}

H2A_CODE_MAP = {
    "BLD": "ca_coagulation.map",
    "L2A": "ca_lockout.map",
    "LCK": "ca_lockout.map",
    "RMN": "ca_relic.map",
    "SHR": "ca_sanctuary.map",
    "STN": "ca_zanzibar.map",
    "WRL": "ca_warlock.map",
    "ZNT": "ca_ascension.map",
}


def _read_json(path):
    if not os.path.isfile(path):
        return None
    with open(path, encoding="utf-8") as fh:
        return json.load(fh)


def _write_json_atomic(path, data, indent=1):
    parent = os.path.dirname(os.path.abspath(path))
    os.makedirs(parent, exist_ok=True)
    tmp = f"{path}.tmp.{os.getpid()}"
    with open(tmp, "w", encoding="utf-8", newline="\n") as fh:
        json.dump(data, fh, indent=indent)
        fh.write("\n")
    os.replace(tmp, path)


def _snap_zero(val, tol=0.05):
    return 0.0 if abs(val) < tol else round(val, 4)


def _wb_delta(level, staging_dir):
    blam = level.get("blam") if isinstance(level.get("blam"), dict) else {}
    inst_wbs = blam.get("world_bounds") or []
    zs = _read_json(os.path.join(staging_dir, "zone_sets.json")) or {}
    stage_bsps = zs.get("bsps") or []
    if inst_wbs and stage_bsps and isinstance(inst_wbs[0], dict):
        iwb = inst_wbs[0]
        swb = (stage_bsps[0].get("world_bounds") if isinstance(stage_bsps[0], dict) else None) or {}
        if all(k in iwb for k in ("min", "max")) and all(k in swb for k in ("min", "max")):
            dx = ((float(iwb["min"][0]) + float(iwb["max"][0])) - (float(swb["min"][0]) + float(swb["max"][0]))) * 0.5
            dy = ((float(iwb["min"][1]) + float(iwb["max"][1])) - (float(swb["min"][1]) + float(swb["max"][1]))) * 0.5
            i_z_span = float(iwb["max"][2]) - float(iwb["min"][2])
            s_z_span = float(swb["max"][2]) - float(swb["min"][2])
            # `gen_ce_level` widens symmetric bounds by WORLD_MARGIN=5.0 on each side (+10.0 span).
            if abs((i_z_span - s_z_span) - 10.0) <= 1.0:
                dz = ((float(iwb["min"][2]) + float(iwb["max"][2])) - (float(swb["min"][2]) + float(swb["max"][2]))) * 0.5
            else:
                dz = 0.0
            return [_snap_zero(dx), _snap_zero(dy), _snap_zero(dz)]
    return None


def infer_delta(level, staging_dir, explicit_delta=None, placement=None):
    """Infer `[dx, dy, dz]` Blam world-unit offset from staged coordinates into `level`."""
    if explicit_delta is not None:
        return [float(explicit_delta[0]), float(explicit_delta[1]), float(explicit_delta[2])]

    origin = (level.get("canvas") or {}).get("origin") or [0.0, 0.0, 0.0]
    canvas_delta = [
        _snap_zero(float(origin[0]) / 304.8),
        _snap_zero(-float(origin[1]) / 304.8),
        _snap_zero(float(origin[2]) / 304.8),
    ]
    if placement is None:
        placement = _read_json(os.path.join(staging_dir, "placement.json"))
    canvas_res = verify_spawn_alignment_wu(level, placement, canvas_delta)
    wb = _wb_delta(level, staging_dir)
    if canvas_res is not None and canvas_res < 0.05:
        if wb is not None and abs(wb[0]) < 0.05 and abs(wb[1]) < 0.05 and abs(wb[2]) >= 0.05:
            return [canvas_delta[0], canvas_delta[1], wb[2]]
        return canvas_delta

    if wb is not None:
        wb_res = verify_spawn_alignment_wu(level, placement, wb)
        if canvas_res is None or wb_res is None or wb_res <= canvas_res:
            return wb
    return canvas_delta


def verify_spawn_alignment_wu(level, placement, delta):
    """Return median nearest horizontal XY residual (in wu) from installed starts into staged starts, or None."""
    ips = (level.get("blam") or {}).get("player_starts") or []
    sps = (placement or {}).get("player_starts") or []
    if not ips or not sps:
        return None
    stage_xy = [(float(s["pos"][0]), float(s["pos"][1]))
                for s in sps if isinstance(s, dict) and isinstance(s.get("pos"), (list, tuple)) and len(s["pos"]) >= 2]
    if not stage_xy:
        return None
    dx, dy = float(delta[0]), float(delta[1])
    dists = []
    for p in ips:
        pos = p.get("pos") if isinstance(p, dict) else None
        if not isinstance(pos, (list, tuple)) or len(pos) < 2:
            continue
        ix, iy = float(pos[0]) / 304.8, -float(pos[1]) / 304.8
        best = min(math.hypot(ix - (sx + dx), iy - (sy + dy)) for sx, sy in stage_xy)
        dists.append(best)
    if not dists:
        return None
    dists.sort()
    return round(dists[len(dists) // 2], 4)


def _build_weapon_resolver(game_or_is_h2):
    if isinstance(game_or_is_h2, bool):
        tag_path = gen_ce_level.H2_TAG_MAP if game_or_is_h2 else gen_ce_level.TAG_MAP
    else:
        g = str(game_or_is_h2 or "").lower()
        tag_path = {
            "halo2": gen_ce_level.H2_TAG_MAP,
            "halo2_mcc": gen_ce_level.H2_TAG_MAP,
            "halo3": gen_ce_level.H3_TAG_MAP,
            "halo3_mcc": gen_ce_level.H3_TAG_MAP,
            "haloreach": gen_ce_level.REACH_TAG_MAP,
            "haloreach_mcc": gen_ce_level.REACH_TAG_MAP,
            "halo4": gen_ce_level.H4_TAG_MAP,
            "halo4_mcc": gen_ce_level.H4_TAG_MAP,
            "halo2a": gen_ce_level.H3_TAG_MAP,
            "halo2a_mcc": gen_ce_level.H3_TAG_MAP,
        }.get(g, gen_ce_level.TAG_MAP)
    tag_map = _read_json(tag_path) or {}
    palette = _read_json(gen_ce_level.PALETTE_MAP) or {}
    pal_weaps = set(palette.get("weapons") or [])

    def resolve(section, asset):
        key = gen_ce_level.norm(str(asset or ""))
        cands = (tag_map.get(section) or {}).get(key)
        if cands is None:
            return None
        if isinstance(cands, dict):
            cands = [cands]
        for c in cands:
            if isinstance(c, dict) and c.get("tag"):
                return c.get("type") if isinstance(c.get("type"), str) and c.get("type") else "custom"
            if c in pal_weaps or section != "weapons":
                return c
        return None

    return resolve, (palette.get("trait_weapons") or [])


def _is_empty_value(val):
    if val is None:
        return True
    if isinstance(val, (list, dict, str)):
        return len(val) == 0
    return False


def _bake_pulses(level):
    import upgrade_ce_map  # lazy import prevents circular load when upgrade_ce_map uses splice_parity
    return upgrade_ce_map.bake_pulses(level)


def splice_parity(
    level,
    staging_dir,
    *,
    delta=None,
    overwrite=False,
    bake_flare_pulses=False,
    include_blam_trigger_volumes=False,
):
    """Non-destructively splice H1/H2 runtime parity data from `staging_dir` into `level`.

    Preserves all remastered visual keys (`landscape`, `foliage`, `flux`, `environment`,
    `lights`, `decor` meshes/materials except optional CPU `pulse` -> GPU `Pulse` vector
    when `bake_flare_pulses=True`, `dress`, `decals`, `lumen_cells`, `shadow_shell`).
    """
    placement = _read_json(os.path.join(staging_dir, "placement.json"))
    if not isinstance(placement, dict):
        raise FileNotFoundError(f"missing staged placement.json in {staging_dir}")

    resolved_delta = infer_delta(level, staging_dir, explicit_delta=delta, placement=placement)
    dx, dy, dz = resolved_delta

    def to_ue(p):
        return [
            round((float(p[0]) + dx) * 304.8, 1),
            round(-(float(p[1]) + dy) * 304.8, 1),
            round((float(p[2]) + dz) * 304.8, 1),
        ]

    def yaw_ue(rot):
        yaw = rot[0] if isinstance(rot, (list, tuple)) else rot
        return round(-math.degrees(float(yaw)), 1)

    manifest = _read_json(os.path.join(staging_dir, "manifest.json")) or {}
    game_key = str(level.get("game") or manifest.get("source") or "").lower()
    is_h2_plus = game_key in (
        "halo2", "halo2_mcc", "halo3", "halo3_mcc", "haloreach", "haloreach_mcc",
        "halo4", "halo4_mcc", "halo2a", "halo2a_mcc",
    ) or bool(placement.get("rotation_convention"))
    resolve_fn, trait_weaps = _build_weapon_resolver(game_key if game_key else is_h2_plus)

    profiles, _ = gen_ce_level.starting_profile_kits(placement, staging_dir, resolve_fn, trait_weaps, is_h2_plus)
    candidates = {
        "kill_volumes": gen_ce_level.staged_kill_volumes(placement, to_ue),
        "trigger_volumes": gen_ce_level.staged_runtime_trigger_volumes(placement, to_ue),
        "soft_ceilings": gen_ce_level.staged_soft_ceilings(placement, to_ue),
        "flight_limits": gen_ce_level.h2_flight_limits(manifest, to_ue) if game_key in ("halo2", "halo2_mcc") else None,
        "cluster_graph": gen_ce_level.staged_cluster_graph(staging_dir, placement, to_ue),
        "lifts": gen_ce_level.h2_lifts(placement, to_ue, halo2=game_key in ("halo2", "halo2_mcc")),
        "niagara_fx": gen_ce_level.staged_niagara_fx(placement, to_ue),
        "zone_sets": gen_ce_level.staged_zone_sets(staging_dir, to_ue, decor=level.get("decor")),
        "cinematics": gen_ce_level.staged_cinematics(staging_dir, delta=resolved_delta, to_ue=to_ue),
        "ai_encounters": gen_ce_level.staged_ai_encounters(staging_dir, to_ue, yaw_ue),
        "scenario_scripts": gen_ce_level.staged_scenario_scripts(staging_dir),
        "starting_profiles": profiles,
    }

    spliced_counts = {}
    for key in PARITY_KEYS:
        val = candidates.get(key)
        if _is_empty_value(val):
            continue
        if not overwrite and not _is_empty_value(level.get(key)):
            continue
        level[key] = val
        if isinstance(val, list):
            spliced_counts[key] = len(val)
        elif key == "cluster_graph":
            spliced_counts[key] = len(val.get("clusters") or [])
        elif key == "zone_sets":
            spliced_counts[key] = len(val.get("zone_sets") or [])
        elif key == "niagara_fx":
            spliced_counts[key] = len(val.get("emitters") or [])
        elif key == "scenario_scripts":
            spliced_counts[key] = len(val.get("scripts") or [])
        elif key == "ai_encounters":
            spliced_counts[key] = len(val.get("squads") or [])
        else:
            spliced_counts[key] = 1

    src_blam = level.get("blam") if isinstance(level.get("blam"), dict) else {}
    probe_blam = {
        k: src_blam[k]
        for k in ("vehicles", "weapons", "equipment", "objects")
        if isinstance(src_blam.get(k), list)
    }
    groups, names = gen_ce_level.staged_device_groups_and_names(placement, {"blam": probe_blam})
    if groups and (overwrite or _is_empty_value(src_blam.get("device_groups"))):
        level.setdefault("blam", {})["device_groups"] = groups
        spliced_counts["blam.device_groups"] = len(groups)
    if names and (overwrite or _is_empty_value(src_blam.get("object_names"))):
        level.setdefault("blam", {})["object_names"] = names
        spliced_counts["blam.object_names"] = len(names)

    if include_blam_trigger_volumes:
        btvs = gen_ce_level.staged_trigger_volumes(placement, to_ue)
        if btvs and (overwrite or _is_empty_value((level.get("blam") or {}).get("trigger_volumes"))):
            level.setdefault("blam", {})["trigger_volumes"] = btvs
            spliced_counts["blam.trigger_volumes"] = len(btvs)

    baked_pulses = _bake_pulses(level) if bake_flare_pulses else 0
    return {
        "delta": resolved_delta,
        "min_spawn_residual_wu": verify_spawn_alignment_wu(level, placement, resolved_delta),
        "spliced": spliced_counts,
        "baked_pulses": baked_pulses,
    }


def resolve_mcc_map_path(code, level, h1_dir, h2_dir, h3_dir=None, reach_dir=None, h4_dir=None, h2a_dir=None):
    """Locate the matching MCC H1/H2/H3/Reach/H4/H2A `.map` cache file for an installed map code, if any."""
    code = code.upper()
    game = str(level.get("game") or "").lower().removesuffix("_mcc").removesuffix("_classic")
    name = str(level.get("name") or "").strip().lower()

    def _probe(directory, code_map):
        if not directory:
            return None
        fname = code_map.get(code) or (f"{name}.map" if name else None)
        if fname:
            cand = os.path.join(directory, fname)
            if os.path.isfile(cand):
                return cand
        return None

    if game == "halo3":
        return _probe(h3_dir, H3_CODE_MAP)
    if game == "haloreach":
        return _probe(reach_dir, REACH_CODE_MAP)
    if game == "halo4":
        return _probe(h4_dir, H4_CODE_MAP)
    if game == "halo2a":
        return _probe(h2a_dir, H2A_CODE_MAP)
    if game == "halo2":
        return _probe(h2_dir, H2_CODE_MAP)
    if game in ("halo1", "haloce"):
        return _probe(h1_dir, H1_CODE_MAP)
    if game in ("", "none"):
        if code in H2_CODE_MAP:
            hit = _probe(h2_dir, H2_CODE_MAP)
            if hit:
                return hit
        if code in H1_CODE_MAP:
            hit = _probe(h1_dir, H1_CODE_MAP)
            if hit:
                return hit
    return None


def _run_batch(args):
    level_files = sorted(glob.glob(os.path.join(args.batch_installed, "*", "level.json")))
    os.makedirs(args.stage_root, exist_ok=True)
    updated_maps = 0
    baked_total = 0
    failures = []

    for lpath in level_files:
        code = os.path.basename(os.path.dirname(lpath)).upper()
        level = _read_json(lpath)
        if not isinstance(level, dict):
            continue
        map_path = resolve_mcc_map_path(
            code,
            level,
            args.h1_maps,
            args.h2_maps,
            h3_dir=getattr(args, "h3_maps", None),
            reach_dir=getattr(args, "reach_maps", None),
            h4_dir=getattr(args, "h4_maps", None),
            h2a_dir=getattr(args, "h2a_maps", None),
        )
        did_change = False

        if map_path:
            stage_dir = os.path.join(args.stage_root, code.lower())
            placement_path = os.path.join(stage_dir, "placement.json")
            if args.restage or not os.path.isfile(placement_path):
                cmd = [args.mjolnir, "cache", "stage", "--replace", "--out", stage_dir, map_path]
                proc = subprocess.run(cmd, capture_output=True, text=True)
                if proc.returncode != 0:
                    failures.append((code, f"stage failed rc={proc.returncode}: {proc.stderr.strip()}"))
                    continue
            res = splice_parity(
                level,
                stage_dir,
                overwrite=args.overwrite,
                bake_flare_pulses=args.bake_pulses,
                include_blam_trigger_volumes=args.include_blam_trigger_volumes,
            )
            resid = res.get("min_spawn_residual_wu")
            if resid is not None and resid > 1.0:
                failures.append((code, f"spawn residual {resid} wu > 1.0 wu (delta={res['delta']})"))
            did_change = bool(res["spliced"] or res["baked_pulses"])
            baked_total += res["baked_pulses"]
            summary = ", ".join(f"{k}={v}" for k, v in sorted(res["spliced"].items())) or "no new fields"
            print(f"  {code}: ({os.path.basename(map_path)}) delta={res['delta']} resid={resid} | {summary}"
                  + (f", baked_pulses={res['baked_pulses']}" if res["baked_pulses"] else ""))
        elif args.bake_pulses:
            n_pulses = _bake_pulses(level)
            if n_pulses:
                did_change = True
                baked_total += n_pulses
                print(f"  {code}: (no MCC map match) baked_pulses={n_pulses}")

        if did_change and not args.dry_run:
            _write_json_atomic(lpath, level, indent=1)
            updated_maps += 1

    print(f"batch complete: updated={updated_maps}/{len(level_files)}, baked_pulses={baked_total}, failures={len(failures)}")
    if failures:
        for code, msg in failures:
            print(f"  FAIL {code}: {msg}", file=sys.stderr)
        return 1
    return 0


def main(argv=None):
    ap = argparse.ArgumentParser(description="Non-destructively splice H1/H2 parity fields into level.json files.")
    ap.add_argument("--level", help="Path to a single level.json to splice.")
    ap.add_argument("--staging", help="Path to a single map's mjolnir cache stage directory.")
    ap.add_argument("--out", help="Output JSON path (defaults to overwriting --level in-place).")
    ap.add_argument("--delta", help="Explicit dx,dy,dz Blam world-unit offset (e.g. 0,0,0).")
    ap.add_argument("--overwrite", action="store_true", help="Overwrite existing non-empty parity fields.")
    ap.add_argument("--bake-pulses", action="store_true", help="Also convert legacy CPU flare `pulse` to GPU `Pulse`.")
    ap.add_argument("--include-blam-trigger-volumes", action="store_true", help="Also splice `blam.trigger_volumes`.")
    ap.add_argument("--dry-run", action="store_true", help="Compute and report without writing files.")

    ap.add_argument("--batch-installed", help="Installed MJOLNIRMaps root directory for batch MCC splicing.")
    ap.add_argument("--stage-root", help="Scratch directory to store staged map outputs in batch mode.")
    ap.add_argument("--mjolnir", default="mjolnir", help="Path to mjolnir executable.")
    ap.add_argument("--h1-maps", help="MCC Halo 1 maps directory.")
    ap.add_argument("--h2-maps", help="MCC Halo 2 maps directory.")
    ap.add_argument("--h3-maps", help="MCC Halo 3 maps directory.")
    ap.add_argument("--reach-maps", help="MCC Halo: Reach maps directory.")
    ap.add_argument("--h4-maps", help="MCC Halo 4 maps directory.")
    ap.add_argument("--h2a-maps", help="MCC Halo 2: Anniversary maps directory.")
    ap.add_argument("--restage", action="store_true", help="Force re-staging even if placement.json exists.")

    args = ap.parse_args(argv)
    if args.batch_installed:
        if not args.stage_root:
            ap.error("--batch-installed requires --stage-root")
        return _run_batch(args)

    if not args.level or not args.staging:
        ap.error("Specify either (--level and --staging) or --batch-installed")

    level = _read_json(args.level)
    if not isinstance(level, dict):
        ap.error(f"unable to read JSON object from {args.level}")

    explicit_delta = None
    if args.delta:
        parts = [float(x.strip()) for x in args.delta.split(",")]
        if len(parts) != 3:
            ap.error("--delta must have 3 comma-separated floats")
        explicit_delta = parts

    res = splice_parity(
        level,
        args.staging,
        delta=explicit_delta,
        overwrite=args.overwrite,
        bake_flare_pulses=args.bake_pulses,
        include_blam_trigger_volumes=args.include_blam_trigger_volumes,
    )
    print(f"spliced delta={res['delta']} resid={res['min_spawn_residual_wu']} "
          f"fields={res['spliced']} baked_pulses={res['baked_pulses']}")
    if not args.dry_run:
        _write_json_atomic(args.out or args.level, level, indent=1)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
