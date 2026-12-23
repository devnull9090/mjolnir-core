//! The grammar-driven codec (`blam_megalo::raw`) against real variants:
//! decode, encode, and compare with the original bits.
//!
//! Bungie's own Halo Reach variants (the ground truth for this engine
//! lineage) are read from an MCC install when `MCC_REACH` names its
//! `haloreach` folder; without it those tests pass without checking.

use std::path::{Path, PathBuf};

use blam_megalo::{blf, raw, Variant};

/// Round trip one `.mglo` stream; the bits after the variant must be zero.
fn check_mglo(bytes: &[u8]) -> Result<raw::RoundTrip, String> {
    let rt = raw::round_trip(bytes, 0, &[]).map_err(|e| e.to_string())?;
    if rt.trailing_ones != 0 {
        return Err(format!(
            "{} set bit(s) in the {} after the variant",
            rt.trailing_ones, rt.trailing_bits
        ));
    }
    Ok(rt)
}

#[test]
fn mjolnir_variants_round_trip() {
    let ctf = blam_megalo::ctf::Ctf {
        flag_type: 18,
        blue_flag_type: Some(20),
        score_to_win: 3,
        reset_ticks: 900,
        assault: None,
        debug: false,
    };
    let health = blam_megalo::powerups::HealthPacks {
        object_type: 19,
        respawn_ticks: 900,
        reach_feet: 8,
    };
    let variants = [
        ("empty", Variant::empty(25)),
        ("slayer", Variant::slayer(25)),
        ("slayer+time", Variant::slayer(25).with_time_limit()),
        ("tick", Variant::tick(25)),
        ("ctf", Variant::ctf(ctf)),
        (
            "ctf+health",
            Variant::ctf(ctf)
                .with_time_limit()
                .with_health_packs(health)
                .unwrap(),
        ),
        (
            "slayer+health",
            Variant::slayer(25).with_health_packs(health).unwrap(),
        ),
        ("team_slayer", Variant::team_slayer(50)),
        ("oddball", Variant::oddball(120, 18, 60, 1800)),
        ("team_oddball", Variant::team_oddball(120, 18, 60, 1800)),
        ("juggernaut", Variant::juggernaut(15)),
        ("stalker", Variant::stalker(10)),
        ("reverse_tag", Variant::reverse_tag(120, 60)),
        ("trait_test", Variant::trait_test(25)),
        ("koth", Variant::koth(120, 60)),
        ("crazy_king", Variant::crazy_king(120, 60, 3600)),
        ("team_koth", Variant::team_koth(120, 60, 3600)),
        ("race", Variant::race(3)),
        ("team_race", Variant::team_race(6)),
        ("rally", Variant::rally(15)),
        ("team_rally", Variant::team_rally(15)),
        (
            "assault",
            Variant::ctf(blam_megalo::ctf::Ctf {
                assault: Some(18000),
                ..ctf
            }),
        ),
    ];
    for (name, v) in variants {
        let bytes = v.write().unwrap();
        let rt = check_mglo(&bytes).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert!(
            rt.trailing_bits < 8,
            "{name}: {} bits left",
            rt.trailing_bits
        );
    }
}

/// Every game type has the variables, filters and room left for health packs
/// and the random item pool together, as `megalo write` adds them.
#[test]
fn every_mode_carries_health_packs_and_the_random_item_pool() {
    use blam_megalo::random_items::{Entry, Group, RandomItems, ITEMS, SLOTS};
    let ctf = blam_megalo::ctf::Ctf {
        flag_type: 18,
        blue_flag_type: Some(20),
        score_to_win: 3,
        reset_ticks: 1800,
        assault: None,
        debug: false,
    };
    let health = blam_megalo::powerups::HealthPacks {
        object_type: 19,
        respawn_ticks: 1800,
        reach_feet: 8,
    };
    // Every slot full, of every type the runtime's list gives the pool.
    let pool = RandomItems {
        object_types: (0..18).chain(21..33).collect(),
        reach_feet: 10,
        held_feet: 10,
        groups: (0..SLOTS)
            .map(|slot| Group {
                slot,
                order: slot as i16 + 1,
                items: (0..ITEMS as u16)
                    .map(|i| Entry {
                        object_type: 21 + i,
                        weight: 1 + i,
                    })
                    .collect(),
                respawn_ticks: Some(3600),
            })
            .collect(),
    };
    let modes = [
        ("slayer", Variant::slayer(25)),
        ("team_slayer", Variant::team_slayer(50)),
        ("ctf", Variant::ctf(ctf)),
        (
            "assault",
            Variant::ctf(blam_megalo::ctf::Ctf {
                assault: Some(18000),
                ..ctf
            }),
        ),
        ("oddball", Variant::oddball(120, 18, 60, 1800)),
        ("team_oddball", Variant::team_oddball(120, 18, 60, 1800)),
        ("juggernaut", Variant::juggernaut(15)),
        ("stalker", Variant::stalker(10)),
        ("reverse_tag", Variant::reverse_tag(120, 60)),
        ("koth", Variant::koth(120, 60)),
        ("crazy_king", Variant::crazy_king(120, 60, 3600)),
        ("team_koth", Variant::team_koth(120, 60, 3600)),
        ("race", Variant::race(3)),
        ("team_race", Variant::team_race(6)),
        ("rally", Variant::rally(15)),
        ("team_rally", Variant::team_rally(15)),
    ];
    let modes = modes.map(|(name, v)| {
        let v = v
            .with_time_limit()
            .with_health_packs(health)
            .unwrap_or_else(|e| panic!("{name}: {e}"));
        (name, v)
    });
    // Warfare is written without the round's time limit and health packs
    // (`mjolnir megalo write --mode warfare`), and takes the pool too.
    let warfare = Variant::warfare(blam_megalo::warfare::Warfare {
        score_to_win: 500,
        tick_rate: 60,
        minimum_players: 2,
        warmup_seconds: 20,
        insertion_seconds: 30,
        capture_seconds: 10,
        covenant_capture_seconds: 20,
        allow_mounted_capture: true,
        match_minutes: 20,
        covenant_hold_seconds: 60,
    })
    .unwrap();
    for (name, v) in modes.into_iter().chain([("warfare", warfare)]) {
        let v = v
            .with_random_items(&pool)
            .unwrap_or_else(|e| panic!("{name}: {e}"));
        let bytes = v.write().unwrap_or_else(|e| panic!("{name}: {e}"));
        Variant::validate(&bytes).unwrap_or_else(|e| panic!("{name}: {e}"));
        let mut read_back = v.clone();
        read_back.object_types.sort_unstable();
        assert_eq!(Variant::read(&bytes).unwrap(), read_back, "{name}");
        // The groups' types and the mode's own, no other of the pool's.
        let pool_only: Vec<u16> = v.object_types.iter().copied().filter(|t| *t > 20).collect();
        assert_eq!(pool_only, vec![21, 22, 23, 24], "{name}");
        check_mglo(&bytes).unwrap_or_else(|e| panic!("{name}: {e}"));
        // One filter for the pool, and room for a map's spawn and vehicle sets.
        assert!(v.filters.len() <= 8, "{name}: {} filters", v.filters.len());
    }
}

/// A variant whose pool is idle declares the object types it declared before
/// the pool existed (the flags' 18 and 20 and the health pack's 19, as the
/// mode and health pack scripts, unchanged since a56c7fc9, declare them), so
/// it loads on a runtime whose object type list ends at entry 20.
#[test]
fn an_idle_pool_declares_no_object_type() {
    use blam_megalo::random_items::RandomItems;
    let ctf = blam_megalo::ctf::Ctf {
        flag_type: 18,
        blue_flag_type: Some(20),
        score_to_win: 3,
        reset_ticks: 1800,
        assault: None,
        debug: false,
    };
    let health = blam_megalo::powerups::HealthPacks {
        object_type: 19,
        respawn_ticks: 1800,
        reach_feet: 8,
    };
    let pool = RandomItems {
        object_types: (0..12).chain(13..17).chain(21..33).collect(),
        reach_feet: 10,
        held_feet: 10,
        groups: Vec::new(),
    };
    let modes: [(&str, Variant, &[u16]); 16] = [
        ("slayer", Variant::slayer(25), &[19]),
        ("team_slayer", Variant::team_slayer(50), &[19]),
        ("ctf", Variant::ctf(ctf), &[18, 19, 20]),
        (
            "assault",
            Variant::ctf(blam_megalo::ctf::Ctf {
                assault: Some(18000),
                ..ctf
            }),
            &[18, 19, 20],
        ),
        ("oddball", Variant::oddball(120, 18, 60, 1800), &[18, 19]),
        (
            "team_oddball",
            Variant::team_oddball(120, 18, 60, 1800),
            &[18, 19],
        ),
        ("juggernaut", Variant::juggernaut(15), &[19]),
        ("stalker", Variant::stalker(10), &[19]),
        ("reverse_tag", Variant::reverse_tag(120, 60), &[19]),
        ("koth", Variant::koth(120, 60), &[19]),
        ("crazy_king", Variant::crazy_king(120, 60, 3600), &[19]),
        ("team_koth", Variant::team_koth(120, 60, 3600), &[19]),
        ("race", Variant::race(3), &[19]),
        ("team_race", Variant::team_race(6), &[19]),
        ("rally", Variant::rally(15), &[19]),
        ("team_rally", Variant::team_rally(15), &[19]),
    ];
    for (name, v, recorded) in modes {
        let before = v.with_time_limit().with_health_packs(health).unwrap();
        let after = before.clone().with_random_items(&pool).unwrap();
        assert_eq!(after.object_types, before.object_types, "{name}");
        let declared = |v: &Variant| Variant::read(&v.write().unwrap()).unwrap().object_types;
        assert_eq!(declared(&before), recorded, "{name}: before the pool");
        assert_eq!(declared(&after), recorded, "{name}: with the idle pool");
    }
}

/// The listing shows each set's values by the grammar's names, and names the
/// set an action applies.
#[test]
fn script_traits_dump_by_name() {
    let dumped = |v: Variant| {
        let tree = raw::decode(&v.write().unwrap()).unwrap();
        blam_megalo::dump::dump(&tree, &[]).unwrap()
    };
    let text = dumped(Variant::stalker(10));
    for line in [
        "name = 0 \"Stalker\"",
        "traits: movement_speed=120%, active_camo=good (others unchanged)",
        "traits: damage_resistance=200% (others unchanged)",
        "Apply Player Traits: player: global.player[0], traits: 0 \"Stalker\"",
        "Apply Player Traits: player: current_player, traits: 1 \"Hunter\"",
    ] {
        assert!(text.contains(line), "no {line} in\n{text}");
    }
    let text = dumped(Variant::juggernaut(15));
    assert!(text.contains(
        "traits: damage_multiplier=150%, melee_damage_multiplier=150% (others unchanged)"
    ));
    let text = dumped(Variant::reverse_tag(120, 60));
    assert!(text.contains("traits: movement_speed=75% (others unchanged)"));
    let text = dumped(Variant::trait_test(25));
    assert!(text.contains(
        "traits: damage_multiplier=150%, melee_damage_multiplier=150%, movement_speed=150%, active_camo=good (others unchanged)"
    ));
}

fn mglo_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            mglo_files(&p, out);
        } else if p.extension().is_some_and(|x| x == "mglo") {
            out.push(p);
        }
    }
}

/// The variants under `tools/tests/fixtures` (written by `megalo write`).
#[test]
fn fixture_variants_round_trip() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools/tests/fixtures");
    let mut files = Vec::new();
    mglo_files(&dir, &mut files);
    files.sort();
    assert!(
        !files.is_empty(),
        "no .mglo fixtures under {}",
        dir.display()
    );
    for f in files {
        let bytes = std::fs::read(&f).unwrap();
        check_mglo(&bytes).unwrap_or_else(|e| panic!("{}: {e}", f.display()));
    }
}

/// Every Megalo variant MCC ships for Reach, bit for bit.
#[test]
fn bungie_reach_variants_round_trip() {
    let Ok(root) = std::env::var("MCC_REACH") else {
        eprintln!("MCC_REACH not set: Bungie's variants not checked");
        return;
    };
    let mut total = 0;
    let mut skipped = Vec::new();
    let mut failures = Vec::new();
    for sub in ["game_variants", "hopper_game_variants"] {
        let dir = Path::new(&root).join(sub);
        let mut files: Vec<PathBuf> = std::fs::read_dir(&dir)
            .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|x| x == "bin"))
            .collect();
        files.sort();
        for f in files {
            let name = format!("{sub}/{}", f.file_name().unwrap().to_string_lossy());
            let bytes = std::fs::read(&f).unwrap();
            let v = match blf::game_variant(&bytes) {
                Ok(v) => v,
                Err(e) => {
                    failures.push(format!("{name}: {e}"));
                    continue;
                }
            };
            if v.engine != blf::ENGINE_MEGALO {
                skipped.push(format!("{name} ({})", blf::engine_name(v.engine)));
                continue;
            }
            total += 1;
            match raw::round_trip(v.payload, 4, &[(u64::from(v.engine), 4)]) {
                Ok(rt) if rt.trailing_ones != 0 => failures.push(format!(
                    "{name}: {} set bit(s) in the {} after the variant",
                    rt.trailing_ones, rt.trailing_bits
                )),
                Ok(rt) if rt.trailing_bits >= 8 => failures.push(format!(
                    "{name}: {} bits left after the variant",
                    rt.trailing_bits
                )),
                Ok(_) => {}
                Err(e) => failures.push(format!("{name}: {e}")),
            }
        }
    }
    eprintln!(
        "{total} Megalo variant(s), {} failed; {} other engine(s) skipped",
        failures.len(),
        skipped.len()
    );
    for s in &skipped {
        eprintln!("  skipped {s}");
    }
    for f in &failures {
        eprintln!("  FAIL {f}");
    }
    assert!(total > 0, "no Megalo variants under {root}");
    assert!(failures.is_empty(), "{} of {total} failed", failures.len());
}

/// Every map variant MCC ships for Reach, bit for bit.
#[test]
fn bungie_reach_map_variants_round_trip() {
    let Ok(root) = std::env::var("MCC_REACH") else {
        eprintln!("MCC_REACH not set: Bungie's map variants not checked");
        return;
    };
    let mut total = 0;
    let mut failures = Vec::new();
    for sub in ["map_variants", "hopper_map_variants"] {
        let dir = Path::new(&root).join(sub);
        let mut files: Vec<PathBuf> = std::fs::read_dir(&dir)
            .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|x| x == "mvar"))
            .collect();
        files.sort();
        for f in files {
            let name = format!("{sub}/{}", f.file_name().unwrap().to_string_lossy());
            let bytes = std::fs::read(&f).unwrap();
            total += 1;
            let mv = match blf::map_variant(&bytes) {
                Ok(v) => v,
                Err(e) => {
                    failures.push(format!("{name}: {e}"));
                    continue;
                }
            };
            match raw::round_trip_map_variant(mv.payload) {
                Ok(rt) if rt.trailing_ones != 0 => failures.push(format!(
                    "{name}: {} set bit(s) in the {} after the map variant",
                    rt.trailing_ones, rt.trailing_bits
                )),
                Ok(rt) if rt.trailing_bits >= 8 => failures.push(format!(
                    "{name}: {} bits left after the map variant",
                    rt.trailing_bits
                )),
                Ok(_) => {}
                Err(e) => failures.push(format!("{name}: {e}")),
            }
        }
    }
    assert!(total > 0, "no .mvar files under {root}");
    assert!(
        failures.is_empty(),
        "{} of {total} map variants failed:\n{}",
        failures.len(),
        failures.join("\n")
    );
    eprintln!("{total} map variants round-trip");
}
