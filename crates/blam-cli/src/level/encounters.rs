//! Opt-in, offline AI checks for level validate. Read the same deserialized
//! level and use the same objective names as the bake. Only the bake has the
//! canvas, vehicle tags, firing positions and navigable surface.
use super::{
    abs_pos, area_task_members, bot_grid_side, bot_objectives, BotObjective, BotWaves, Bots,
    LevelFile, PlayerStart, BOT_AREA_TASKS, BOT_MAX_AREAS, BOT_POSITIONS_PER_AREA, WU_CM,
};
use anyhow::{ensure, Context, Result};
use serde::Deserialize;
use std::{collections::BTreeSet, path::Path};

// CU5 scenario.squads_block.
const MAX_SQUADS: usize = 512;

pub(super) fn inspect(level: &LevelFile, baked: Option<&Path>) -> Result<Vec<String>> {
    let b = &level.blam;
    let bots = b
        .bots
        .as_ref()
        .context("encounters need blam.bots in the bake input")?;
    let bsp = b
        .single_bsp
        .or_else(|| b.active_bsps.first().copied())
        .context("encounters need blam.single_bsp or blam.active_bsps")?;
    ensure!(
        !bots.squad.trim().is_empty(),
        "blam.bots.squad must name a donor squad"
    );
    ensure!(
        bots.spacing as f32 > 0.0 && (bots.spacing as f32).is_finite(),
        "blam.bots.spacing must be positive and finite"
    );
    if let Some(script) = &b.script {
        ensure!(
            !script.as_os_str().is_empty() && b.clear.scripts,
            "blam.script needs a script path and blam.clear.scripts"
        );
    }
    let starts = if bots.spawns.is_empty() {
        &b.player_starts
    } else {
        &bots.spawns
    };
    ensure!(
        !starts.is_empty(),
        "supply blam.bots.spawns or blam.player_starts"
    );
    let count = bots.count.unwrap_or(starts.len());
    ensure!(count > 0, "blam.bots.count must be positive");
    let origin = level.canvas.origin;
    // The baker converts absolute cm to 32-bit world units for navigation.
    let fits = |pos| {
        abs_pos(origin, pos)
            .iter()
            .all(|x| ((x / WU_CM) as f32).is_finite())
    };
    for (i, start) in starts.iter().enumerate() {
        ensure!(
            fits(start.pos),
            "spawn candidate {i} is outside the coordinate range"
        );
    }
    let mut types = BTreeSet::new();
    for kind in &bots.types {
        ensure!(
            !kind.name.trim().is_empty() && types.insert(kind.name.to_ascii_lowercase()),
            "empty or duplicate blam.bots.types name {:?}",
            kind.name
        );
        if let Some(name) = &kind.character {
            ensure!(
                !name.trim().is_empty() && !name.chars().any(char::is_control),
                "empty character or control character in blam.bots.types {:?}",
                kind.name
            );
        }
    }
    let regular = bots.kinds().len();
    ensure!(
        regular > 0 || bots.waves.is_some(),
        "all types are wave_only but blam.bots.waves is absent"
    );
    let base = regular
        .checked_mul(count)
        .context("bot squad count overflow")?;
    ensure!(
        base <= MAX_SQUADS,
        "{base} regular squads exceed the {MAX_SQUADS} scenario limit"
    );

    let sites = bot_objectives(&b.objects, &bots.objectives)?;
    for label in &bots.objectives {
        ensure!(
            !label.trim().is_empty() && sites.iter().any(|s| s.label == *label),
            "no sphere or cylinder in blam.objects matches bots.objectives label {label:?}"
        );
    }
    let mut notes = vec![format!(
        "BSP {bsp}, {} spawn candidates, {count} slots x {regular} regular kinds = {base} squads",
        starts.len()
    )];
    // The bake drops empty grid cells. A full grid is only an upper bound.
    let side = bot_grid_side(bots.areas);
    ensure!(
        sites.len() < BOT_MAX_AREAS,
        "{} holds leave no room for a roaming grid in {BOT_MAX_AREAS} areas",
        sites.len()
    );
    if side * side + sites.len() > BOT_MAX_AREAS {
        notes.push(format!("up to {} grid cells plus {} holds could exceed {BOT_MAX_AREAS} areas. Check the baked grid or reduce bots.areas", side * side, sites.len()));
    }
    for site in &sites {
        ensure!(
            fits(site.pos),
            "hold {} is outside the coordinate range",
            site.name
        );
        ensure!(
            !(0..BOT_AREA_TASKS).any(|i| site.name.eq_ignore_ascii_case(&format!("area_{i}"))),
            "hold {} conflicts with a roaming task",
            site.name
        );
        ensure!(
            site.radius.is_finite()
                && site.radius > 0.0
                && site.up >= 0.0
                && site.down >= 0.0
                && (site.up + site.down).is_finite()
                && site.up + site.down > 0.0,
            "hold {} needs a positive radius and vertical extent with finite, nonnegative heights",
            site.name
        );
        notes.push(format!(
            "hold {} at {:?} cm, radius {:.1} cm",
            site.name,
            abs_pos(level.canvas.origin, site.pos),
            site.radius as f64 * WU_CM
        ));
    }
    if let Some(w) = &bots.waves {
        check_waves(level, bots, w, sites.len(), base, &mut notes)?;
    }
    if let Some(path) = baked {
        let data = std::fs::read(path).with_context(|| format!("reading {}", path.display()))?;
        let record: Baked =
            serde_json::from_slice(&data).with_context(|| format!("parsing {}", path.display()))?;
        check_record(&record, starts, count, &sites, origin, side)?;
        notes.push(format!(
            "baked record matches {} starts, {} grid areas, {} roaming tasks and {} holds",
            record.starts.len(),
            record.areas.len(),
            record.tasks.len(),
            record.holds.len()
        ));
    } else {
        notes.push(format!("bake with --bsp {bsp}=<payload> to verify navigation. Each hold needs at least {BOT_POSITIONS_PER_AREA} firing positions on the main ground"));
    }
    Ok(notes)
}

fn check_waves(
    level: &LevelFile,
    bots: &Bots,
    w: &BotWaves,
    sites: usize,
    base: usize,
    notes: &mut Vec<String>,
) -> Result<()> {
    ensure!(
        sites > 0,
        "bots.waves needs at least one labelled hold in blam.bots.objectives"
    );
    ensure!(
        w.distance.is_finite() && w.distance >= 0.0,
        "bots.waves.distance must be finite and nonnegative"
    );
    let pools = if w.tiers.is_empty() {
        check_kinds(bots, &w.kinds, w.vitality.as_deref(), "bots.waves", level)?;
        sites
    } else {
        ensure!(w.forks > 0, "bots.waves.forks must be positive with tiers");
        // Even though tiers override vitality, the baker checks for a
        // script when the old top-level field is present.
        ensure!(
            w.vitality.is_none() || level.blam.script.is_some(),
            "remove the overridden bots.waves.vitality or supply blam.script"
        );
        for (i, tier) in w.tiers.iter().enumerate() {
            let path = format!("bots.waves.tiers[{i}]");
            check_kinds(bots, &tier.kinds, tier.vitality.as_deref(), &path, level)?;
            if tier.vitality.is_some() {
                ensure!(
                    tier.scale.is_finite() && tier.scale > 0.0,
                    "{path}.scale must be positive and finite"
                );
            } else if tier.scale != 1.0 {
                notes.push(format!("{path}.scale has no effect without vitality"));
            }
        }
        if w.vitality.is_some() || !w.kinds.is_empty() {
            notes.push("tiers override bots.waves.kinds and bots.waves.vitality".into());
        }
        w.tiers
            .len()
            .checked_mul(w.forks)
            .context("wave pool count overflow")?
    };
    let limit = (MAX_SQUADS - base) / pools;
    if let Some(t) = &w.transport {
        ensure!(
            !t.vehicle.trim().is_empty() && !t.seats.trim().is_empty(),
            "bots.waves.transport needs a vehicle and passenger seat prefix"
        );
        ensure!(
            limit > 0,
            "no room for a passenger per pool under the {MAX_SQUADS} squad limit"
        );
        notes.push(format!("{pools} wave pools x passenger seats matching {}*. Check the vehicle tag at bake time. At most {limit} seats per pool before retained squads", t.seats));
    } else {
        ensure!(w.squads > 0 && w.squads <= limit,
                "bots.waves.squads must be positive and at most {limit} for {pools} pools and {base} regular squads");
        let waves = w.total(sites);
        notes.push(format!("{pools} pools x {} = {waves} wave squads, {} of {MAX_SQUADS} squads before retained squads", w.squads, base + waves));
    }
    Ok(())
}

fn check_kinds(
    bots: &Bots,
    kinds: &[String],
    vitality: Option<&str>,
    path: &str,
    level: &LevelFile,
) -> Result<()> {
    ensure!(
        !kinds.is_empty(),
        "{path}.kinds must name at least one bot type"
    );
    if let Some(value) = vitality {
        ensure!(
            value == "legendary",
            "{path}.vitality only supports legendary"
        );
        ensure!(
            level.blam.script.is_some() && level.blam.clear.scripts,
            "{path}.vitality needs blam.script and blam.clear.scripts"
        );
    }
    for name in kinds {
        let found = bots.types.iter().find(|t| &t.name == name);
        ensure!(
            found.is_some() || (bots.types.is_empty() && name == "bot"),
            "{path}.kinds names unknown bot type {name:?}"
        );
        if vitality.is_some() {
            ensure!(
                found
                    .and_then(|t| t.character.as_deref())
                    .is_some_and(|s| !s.trim().is_empty()),
                "{path}.vitality needs a character for bot type {name:?}"
            );
        }
    }
    Ok(())
}

// Read only what the current HUD consumes and the sites written by write_bots.
#[derive(Deserialize)]
struct Baked {
    schema_version: u32,
    starts: Vec<[f64; 3]>,
    areas: Vec<[f64; 4]>,
    tasks: Vec<Vec<usize>>,
    #[serde(default)]
    holds: Vec<Hold>,
}

#[derive(Deserialize)]
struct Hold {
    name: String,
    area: usize,
    pos: [f64; 3],
    radius: f64,
}

// The sidecar rounds absolute Unreal cm to tenths.
const ROUNDING_CM: f64 = 0.050001;
fn same_pos(actual: [f64; 3], expected: [f64; 3]) -> bool {
    actual
        .into_iter()
        .zip(expected)
        .all(|(a, b)| (a - b).abs() <= ROUNDING_CM)
}

fn check_record(
    record: &Baked,
    starts: &[PlayerStart],
    count: usize,
    sites: &[BotObjective],
    origin: [f64; 3],
    side: usize,
) -> Result<()> {
    ensure!(
        record.schema_version == 1,
        "unsupported bots.json schema {}",
        record.schema_version
    );
    ensure!(
        record.starts.len() == count,
        "expected {count} bot starts, found {}",
        record.starts.len()
    );
    // The baker reorders starts, drops disconnected surfaces and can cycle a short list.
    for (i, &pos) in record.starts.iter().enumerate() {
        ensure!(
            starts.iter().any(|p| same_pos(pos, abs_pos(origin, p.pos))),
            "bots.json starts[{i}] does not match an authored spawn"
        );
    }
    let grid = record.areas.len();
    ensure!(
        grid <= side * side,
        "{grid} baked grid cells cannot fit the requested {side} x {side} grid"
    );
    ensure!(
        grid > 0 && grid + record.holds.len() <= BOT_MAX_AREAS,
        "invalid grid and hold count in bots.json"
    );
    for (i, &[x0, y0, x1, y1]) in record.areas.iter().enumerate() {
        ensure!(
            x0 <= x1 && y0 <= y1,
            "bots.json areas[{i}] has reversed bounds"
        );
    }
    ensure!(
        record.tasks.len() == BOT_AREA_TASKS,
        "expected {BOT_AREA_TASKS} roaming tasks in bots.json"
    );
    for (i, members) in record.tasks.iter().enumerate() {
        ensure!(
            *members == area_task_members(i, grid),
            "bots.json task area_{i} covers the wrong grid cells"
        );
    }
    for (i, site) in sites.iter().enumerate() {
        let hold = record.holds.iter().find(|h| h.name == site.name).with_context(|| format!(
            "hold {} missing from bots.json. Check its boundary and the {BOT_POSITIONS_PER_AREA} firing position minimum", site.name))?;
        ensure!(
            hold.area == grid + i,
            "wrong area for hold {} in bots.json",
            site.name
        );
        ensure!(
            same_pos(hold.pos, abs_pos(origin, site.pos))
                && (hold.radius - site.radius as f64 * WU_CM).abs() <= ROUNDING_CM,
            "hold {} has moved or changed radius since the bake",
            site.name
        );
    }
    ensure!(
        record.holds.len() == sites.len(),
        "unexpected extra holds in bots.json"
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::level::{bots_record, validate_level};
    use serde_json::{json, Value};

    fn example() -> Value {
        serde_json::from_str(include_str!(
            "../../../../examples/levels/encounter_check.level.json"
        ))
        .unwrap()
    }

    fn run(input: Value) -> Result<String> {
        let level: LevelFile = serde_json::from_value(input)?;
        validate_level(&level)?;
        Ok(inspect(&level, None)?.join("\n"))
    }

    #[test]
    fn ground_pool_counts_each_site_and_skips_wave_only_slots() {
        let notes = run(example()).unwrap();
        assert!(notes.contains("4 slots x 2 regular kinds = 8"));
        assert!(notes.contains("6 wave squads, 14 of 512"));
        assert!(notes.contains("koth_hill_0 at [-2300.0, 200.0, 10.0]"));
        let mut map = example();
        map["blam"]["objects"][1]["set"]["multiplayer data.spawn order"] = json!("0");
        map["blam"]["bots"]["areas"] = json!(31);
        let notes = run(map).unwrap();
        assert!(notes.contains("koth_hill_0_1"));
        assert!(notes.contains("could exceed"));
    }

    #[test]
    fn tiers_replace_per_site_counts_and_transport_defers_to_tag() {
        let mut map = example();
        map["blam"]["bots"]["waves"] = json!({
            "forks":3, "squads":4, "tiers":[{"kinds":["grunt"]},{"kinds":["elite","jackal"]}]
        });
        assert!(run(map.clone())
            .unwrap()
            .contains("6 pools x 4 = 24 wave squads, 32 of 512"));
        map["blam"]["bots"]["waves"]["transport"] =
            json!({"vehicle":"test_ship","seats":"passenger"});
        let notes = run(map).unwrap();
        assert!(notes.contains("6 wave pools x passenger seats"));
        assert!(notes.contains("84 seats per pool"));
        assert!(!notes.contains("24 wave squads"));
    }

    #[test]
    fn invalid_authoring_fails_only_in_the_optional_check() {
        for (pointer, bad, expected) in [
            ("/blam/bots/squad", json!(""), "donor"),
            ("/blam/single_bsp", Value::Null, "active_bsps"),
            ("/blam/player_starts", json!([]), "spawns"),
            (
                "/blam/player_starts/1/pos/0",
                json!(1e64),
                "spawn candidate 1",
            ),
            ("/blam/bots/count", json!(0), "positive"),
            (
                "/blam/bots/types/0/character",
                json!("elite\nsoldier"),
                "control character",
            ),
            ("/blam/objects/0/pos/2", json!(1e64), "hold koth_hill_0"),
            ("/blam/bots/objectives", json!(["missing"]), "missing"),
            ("/blam/bots/objectives", json!([]), "labelled hold"),
            (
                "/blam/objects/0/set/multiplayer data.boundary width or radius",
                json!("NaN"),
                "positive radius",
            ),
            ("/blam/bots/types/1/name", json!("ELITE"), "duplicate"),
            (
                "/blam/bots/waves/kinds",
                json!(["missing"]),
                "unknown bot type",
            ),
            ("/blam/bots/waves/squads", json!(253), "at most 252"),
            ("/blam/bots/count", json!(usize::MAX), "overflow"),
            (
                "/blam/bots/waves",
                json!({"vitality":"legendary","tiers":[{"kinds":["elite"]}]}),
                "overridden",
            ),
            (
                "/blam/bots/waves",
                json!({"tiers":[{"kinds":[]}]}),
                "tiers[0].kinds",
            ),
            (
                "/blam/bots/waves",
                json!({"tiers":[{"kinds":["elite"],"vitality":"legendary"}]}),
                "blam.script",
            ),
            (
                "/blam/bots/waves",
                json!({"forks":0,"tiers":[{"kinds":["elite"]}]}),
                "forks",
            ),
        ] {
            let mut map = example();
            *map.pointer_mut(pointer).unwrap() = bad;
            let level = serde_json::from_value(map).unwrap();
            validate_level(&level).unwrap();
            let err = inspect(&level, None).unwrap_err().to_string();
            assert!(err.contains(expected), "{pointer} produced {err}");
        }
    }

    #[test]
    fn unused_pool_and_roaming_name_conflicts_are_reported() {
        let mut map = example();
        map["blam"]["bots"]["waves"] = Value::Null;
        for t in map["blam"]["bots"]["types"].as_array_mut().unwrap() {
            t["wave_only"] = json!(true);
        }
        assert!(run(map).unwrap_err().to_string().contains("wave_only"));
        let mut map = example();
        map["blam"]["bots"]["objectives"] = json!(["area"]);
        map["blam"]["objects"][0]["set"]["multiplayer data.megalo label"] = json!("area");
        assert!(run(map).unwrap_err().to_string().contains("roaming task"));
    }

    #[test]
    fn sidecar_checks_actual_grid_and_every_named_hold() {
        let level: LevelFile = serde_json::from_value(example()).unwrap();
        let sites = bot_objectives(
            &level.blam.objects,
            &level.blam.bots.as_ref().unwrap().objectives,
        )
        .unwrap();
        let mut data = bots_record(
            &[[2500.0, 1400.0, 10.0], [-2300.0, -1000.0, 10.0]].repeat(2),
            &[[-1000.0, -1000.0, 1000.0, 1000.0]],
        );
        data["holds"] = json!([
            {"name":"koth_hill_0", "area":1, "pos":[-2300.0,200.0,10.0], "radius":1219.2},
            {"name":"koth_hill_1", "area":2, "pos":[2500.0,200.0,10.0], "radius":1219.2}
        ]);
        let check = |v| {
            check_record(
                &serde_json::from_value(v).unwrap(),
                &level.blam.player_starts,
                4,
                &sites,
                level.canvas.origin,
                bot_grid_side(level.blam.bots.as_ref().unwrap().areas),
            )
        };
        check(data.clone()).unwrap();
        for (pointer, bad, expected) in [
            ("/schema_version", json!(2), "schema"),
            ("/starts/0/0", json!(0.0), "spawn"),
            ("/areas/0/1", json!(1001.0), "reversed"),
            ("/areas", json!(vec![[0.0, 0.0, 1.0, 1.0]; 17]), "4 x 4"),
            ("/tasks/2", json!([1]), "area_2"),
            ("/holds/1/pos/1", json!(0.0), "moved"),
            ("/holds/0/area", json!(0), "wrong area"),
            ("/holds", json!([]), "missing"),
        ] {
            let mut stale = data.clone();
            *stale.pointer_mut(pointer).unwrap() = bad;
            let err = check(stale).unwrap_err().to_string();
            assert!(err.contains(expected), "{pointer} produced {err}");
        }
    }
}
