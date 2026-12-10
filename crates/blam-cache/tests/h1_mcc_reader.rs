//! Unit and live-MCC integration tests for the native Halo 1 (MCC v13 &
//! Classic PC/CE) cache reader and stager (`blam_cache::h1`).

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use blam_cache::h1::collision::h1_material_to_game;
use blam_cache::h1::{Cache, CacheFile, Group};
use blam_cache::h2::collision::CE_SIZES;
use blam_cache::h2::stage::GAME_MATERIALS;
use blam_cache::ir::{validate_staging_dir, EngineProfile, MaterialClass, StagingStatus};
use serde_json::Value;

static TMP_SEQ: AtomicU64 = AtomicU64::new(0);

fn temp_dir(label: &str) -> PathBuf {
    let n = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let d = std::env::temp_dir().join(format!("blam_h1_test_{label}_{}_{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// Build a minimal synthetic Halo 1 `.map` with configurable virtual base
/// (`0x40440000` Classic PC/CE or `0x50000000` MCC v13) and 1 `scnr` tag.
fn synthetic_h1_map(version: u32, virtual_base: u32, map_name: &str) -> Vec<u8> {
    let idx_off: usize = 0x800;
    let name_off: usize = idx_off + 0x28 + 0x20;
    let scnr_off: usize = name_off + 0x40;
    let total_len: usize = scnr_off + 0x600;
    let mut buf = vec![0u8; total_len];

    buf[0..4].copy_from_slice(b"daeh");
    buf[4..8].copy_from_slice(&version.to_le_bytes());
    buf[8..12].copy_from_slice(&(total_len as u32).to_le_bytes());
    buf[0x10..0x14].copy_from_slice(&(idx_off as u32).to_le_bytes());
    buf[0x14..0x18].copy_from_slice(&((total_len - idx_off) as u32).to_le_bytes());
    buf[0x20..0x20 + map_name.len()].copy_from_slice(map_name.as_bytes());
    buf[0x40..0x4D].copy_from_slice(b"01.03.43.0000");
    buf[0x60..0x62].copy_from_slice(&1u16.to_le_bytes());
    buf[0x7FC..0x800].copy_from_slice(b"toof");

    let tag_arr_va = virtual_base + 0x28;
    let scnr_datum: u32 = 0xE174_0000;
    buf[idx_off..idx_off + 4].copy_from_slice(&tag_arr_va.to_le_bytes());
    buf[idx_off + 4..idx_off + 8].copy_from_slice(&scnr_datum.to_le_bytes());
    buf[idx_off + 0x0C..idx_off + 0x10].copy_from_slice(&1u32.to_le_bytes());
    buf[idx_off + 0x24..idx_off + 0x28].copy_from_slice(b"sgat");

    let t0 = idx_off + 0x28;
    let name_va = virtual_base + (name_off - idx_off) as u32;
    let scnr_va = virtual_base + (scnr_off - idx_off) as u32;
    buf[t0..t0 + 4].copy_from_slice(b"rncs");
    buf[t0 + 0x0C..t0 + 0x10].copy_from_slice(&scnr_datum.to_le_bytes());
    buf[t0 + 0x10..t0 + 0x14].copy_from_slice(&name_va.to_le_bytes());
    buf[t0 + 0x14..t0 + 0x18].copy_from_slice(&scnr_va.to_le_bytes());

    let path = b"levels\\test\\synth\\synth\0";
    buf[name_off..name_off + path.len()].copy_from_slice(path);
    buf
}

/// Verify a `collision_0.bin` buffer has valid u32-prefixed CE array headers matching `CE_SIZES`.
fn verify_ce_collision_bin_framing(bin: &[u8]) -> [usize; 8] {
    let mut pos = 0usize;
    let mut counts = [0usize; 8];
    for (i, &elem_sz) in CE_SIZES.iter().enumerate() {
        assert!(pos + 4 <= bin.len(), "collision_0.bin truncated before array {i} count");
        let count = u32::from_le_bytes(bin[pos..pos + 4].try_into().unwrap()) as usize;
        pos += 4;
        let bytes = count.checked_mul(elem_sz).expect("array byte size");
        assert!(pos + bytes <= bin.len(), "collision_0.bin array {i} runs past EOF");
        pos += bytes;
        counts[i] = count;
    }
    assert_eq!(pos, bin.len(), "collision_0.bin trailing bytes after 8 arrays");
    counts
}

#[test]
fn h1_reader_resolves_both_classic_and_mcc_virtual_bases() {
    let classic = CacheFile::from_bytes(
        PathBuf::from("classic.map"),
        synthetic_h1_map(609, 0x4044_0000, "bloodgulch"),
    )
    .unwrap();
    assert_eq!(classic.virtual_base, 0x4044_0000);
    assert!(!classic.header.is_mcc);
    assert_eq!(classic.header.name, "bloodgulch");
    let (scnr_e, _) = classic.scenario().unwrap();
    assert_eq!(scnr_e.group, Group::new(b"scnr"));
    assert_eq!(scnr_e.name, "levels\\test\\synth\\synth");

    let mcc = CacheFile::from_bytes(
        PathBuf::from("mcc.map"),
        synthetic_h1_map(13, 0x5000_0000, "beavercreek"),
    )
    .unwrap();
    assert_eq!(mcc.virtual_base, 0x5000_0000);
    assert!(mcc.header.is_mcc);
    assert_eq!(mcc.header.name, "beavercreek");
    assert_eq!(EngineProfile::Halo1Mcc.capabilities().staging_status, StagingStatus::NativeBlamCache);
}

#[test]
fn h1_reader_rejects_truncated_and_overflowing_headers_without_panicking() {
    let mut bad = synthetic_h1_map(13, 0x5000_0000, "corrupt");
    // Overflowing tag count.
    bad[0x800 + 0x0C..0x800 + 0x10].copy_from_slice(&0x7FFF_FFFFu32.to_le_bytes());
    assert!(CacheFile::from_bytes(PathBuf::from("overflow.map"), bad).is_err());

    let mut bad_magic = synthetic_h1_map(13, 0x5000_0000, "nomagic");
    bad_magic[0x800 + 0x24..0x800 + 0x28].copy_from_slice(b"XXXX");
    assert!(CacheFile::from_bytes(PathBuf::from("nomagic.map"), bad_magic).is_err());

    let mut bad_idx = synthetic_h1_map(13, 0x5000_0000, "oobidx");
    bad_idx[0x10..0x14].copy_from_slice(&0xFFFF_FFF0u32.to_le_bytes());
    assert!(CacheFile::from_bytes(PathBuf::from("oobidx.map"), bad_idx).is_err());
}

#[test]
fn all_h1_material_types_match_shipped_game_materials_and_ce_ids() {
    for mtype in 0u16..64 {
        let gm = h1_material_to_game(mtype);
        assert!(
            GAME_MATERIALS.contains(&gm),
            "h1_material_to_game({mtype}) returned unshipped material {gm:?}"
        );
    }
    assert_eq!(h1_material_to_game(5), "hard_metal_thin");
    assert_eq!(h1_material_to_game(28), "liquid_thin_water");
    assert_eq!(h1_material_to_game(29), "soft_organic_plant");
    assert_eq!(h1_material_to_game(31), "hard_terrain_ice");
}

#[test]
fn sotr_v_anim_offset_and_smet_bounded_layout() {
    use blam_cache::h1::shader::ShaderTable;

    let vbase: u32 = 0x5000_0000;
    let idx_off: usize = 0x800;
    let tag_count: usize = 3;
    let names_off = idx_off + 0x28 + tag_count * 0x20;
    let sotr_off = names_off + 0x80;
    let sotr_maps_off = sotr_off + 0x80;
    let smet_off = sotr_maps_off + 0x80;
    let total_len = smet_off + 0x104; // smet ends right at EOF (0x104 bytes exact)
    let mut buf = vec![0u8; total_len];

    buf[0..4].copy_from_slice(b"daeh");
    buf[4..8].copy_from_slice(&13u32.to_le_bytes());
    buf[8..12].copy_from_slice(&(total_len as u32).to_le_bytes());
    buf[0x10..0x14].copy_from_slice(&(idx_off as u32).to_le_bytes());
    buf[0x14..0x18].copy_from_slice(&((total_len - idx_off) as u32).to_le_bytes());
    buf[0x20..0x25].copy_from_slice(b"synth");
    buf[0x40..0x4D].copy_from_slice(b"01.03.43.0000");
    buf[0x7FC..0x800].copy_from_slice(b"toof");

    let to_va = |off: usize| vbase + (off - idx_off) as u32;
    buf[idx_off..idx_off + 4].copy_from_slice(&(vbase + 0x28).to_le_bytes());
    buf[idx_off + 4..idx_off + 8].copy_from_slice(&0xE174_0000u32.to_le_bytes());
    buf[idx_off + 0x0C..idx_off + 0x10].copy_from_slice(&(tag_count as u32).to_le_bytes());
    buf[idx_off + 0x24..idx_off + 0x28].copy_from_slice(b"sgat");

    let n0 = names_off;
    buf[n0..n0 + 5].copy_from_slice(b"scnr\0");
    let n1 = names_off + 0x20;
    buf[n1..n1 + 11].copy_from_slice(b"fx\\test_tr\0");
    let n2 = names_off + 0x40;
    buf[n2..n2 + 11].copy_from_slice(b"ui\\test_mt\0");

    let write_tag = |buf: &mut [u8], i: usize, grp_le: &[u8; 4], datum: u32, name_off: usize, data_off: usize| {
        let t = idx_off + 0x28 + i * 0x20;
        buf[t..t + 4].copy_from_slice(grp_le);
        buf[t + 0x0C..t + 0x10].copy_from_slice(&datum.to_le_bytes());
        buf[t + 0x10..t + 0x14].copy_from_slice(&to_va(name_off).to_le_bytes());
        buf[t + 0x14..t + 0x18].copy_from_slice(&to_va(data_off).to_le_bytes());
    };
    write_tag(&mut buf, 0, b"rncs", 0xE174_0000, n0, sotr_off);
    write_tag(&mut buf, 1, b"rtos", 0xE174_0001, n1, sotr_off);
    write_tag(&mut buf, 2, b"tems", 0xE174_0002, n2, smet_off);

    // Populate `sotr`: 1 map element at `sotr_maps_off`.
    buf[sotr_off + 0x54..sotr_off + 0x58].copy_from_slice(&1u32.to_le_bytes());
    buf[sotr_off + 0x58..sotr_off + 0x5C].copy_from_slice(&to_va(sotr_maps_off).to_le_bytes());
    buf[sotr_maps_off + 0x04..sotr_maps_off + 0x08].copy_from_slice(&1.0f32.to_le_bytes());
    buf[sotr_maps_off + 0x08..sotr_maps_off + 0x0C].copy_from_slice(&1.0f32.to_le_bytes());
    buf[sotr_maps_off + 0x2E..sotr_maps_off + 0x30].copy_from_slice(&6u16.to_le_bytes()); // u_anim_fn = 6
    buf[sotr_maps_off + 0x30..sotr_maps_off + 0x34].copy_from_slice(&2.5f32.to_le_bytes()); // u_anim_period = 2.5
    buf[sotr_maps_off + 0x3E..sotr_maps_off + 0x40].copy_from_slice(&0u16.to_le_bytes()); // v_anim_fn = 0
    buf[sotr_maps_off + 0x40..sotr_maps_off + 0x44].copy_from_slice(&1.0f32.to_le_bytes()); // v_anim_period = 1.0

    // Populate `smet` (exact 0x104 bytes at EOF): flags @ 0x28 = 7 (two-sided + flags),
    // gradient_max @ 0x88 = [0.2, 0.8, 1.0], background_transparency @ 0xBC = 1.0.
    buf[smet_off + 0x28..smet_off + 0x2A].copy_from_slice(&7u16.to_le_bytes());
    buf[smet_off + 0x88..smet_off + 0x8C].copy_from_slice(&0.2f32.to_le_bytes());
    buf[smet_off + 0x8C..smet_off + 0x90].copy_from_slice(&0.8f32.to_le_bytes());
    buf[smet_off + 0x90..smet_off + 0x94].copy_from_slice(&1.0f32.to_le_bytes());
    buf[smet_off + 0xBC..smet_off + 0xC0].copy_from_slice(&1.0f32.to_le_bytes());

    let map = CacheFile::from_bytes(PathBuf::from("shader_test.map"), buf).unwrap();
    let mut cache = Cache {
        map,
        bitmaps: None,
        sounds_map_path: None,
        repair_report: Default::default(),
    };
    let out = temp_dir("sotr_smet");
    let mut stager = ShaderTable::default();
    let mut notes = Vec::new();

    let sotr_i = stager.ensure(&mut cache, 0xE174_0001, &out, &mut notes);
    let sotr = &stager.list[sotr_i];
    let m0 = &sotr.summary["tag"]["maps"][0];
    assert_eq!(m0["u_animation_function"], 6);
    assert_eq!(m0["u_animation_period"], 2.5);
    assert_eq!(m0["v_animation_function"], 0, "v_animation_period float bits must not leak into v_animation_function");
    assert_eq!(m0["v_animation_period"], 1.0);

    let smet_i = stager.ensure(&mut cache, 0xE174_0002, &out, &mut notes);
    let smet = &stager.list[smet_i];
    assert_eq!(smet.class, "smet");
    assert_eq!(smet.alpha_mode, "BLEND");
    assert!(smet.double_sided);
    assert_eq!(smet.summary["shader_class"], "smet");
    assert_eq!(smet.summary["shader_flags"], 7);
    assert_eq!(smet.summary["framebuffer_blend_function"], 3);
    assert_eq!(smet.summary["meter"]["gradient_max"], serde_json::json!([0.2f32, 0.8f32, 1.0f32]));
    assert!(smet.summary.get("model").is_none(), "smet must not emit soso model metadata");
    let _ = std::fs::remove_dir_all(&out);
}

/// Optional live MCC test: stages real retail Halo 1 MCC `bloodgulch.map`,
/// `beavercreek.map`, and `boardingaction.map` and verifies strict validation,
/// `collision_0.bin` framing, `bsp_0.gltf` `extras.halo` schema, vehicles,
/// resolved `netgame_equipment`, `starting_equipment.json`, and `fog.json`.
#[test]
fn optional_live_h1_mcc_maps_stage_and_validate_strictly() {
    let mcc_root = std::env::var_os("MCC_DIR")
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("ProgramFiles(x86)").map(|pf| {
                PathBuf::from(pf)
                    .join("Steam")
                    .join("steamapps")
                    .join("common")
                    .join("Halo The Master Chief Collection")
            })
        });
    let Some(h1_dir) = mcc_root.map(|r| r.join("halo1").join("maps")).filter(|p| p.is_dir()) else {
        return;
    };

    for &(map, expect_water, expect_vehicles) in &[
        ("bloodgulch.map", false, true),
        ("beavercreek.map", true, false),
        ("boardingaction.map", false, false),
    ] {
        let path = h1_dir.join(map);
        if !path.is_file() {
            continue;
        }
        let out = temp_dir(map.trim_end_matches(".map"));
        let mut cache = Cache::open(&path, None).unwrap();
        assert_eq!(cache.map.virtual_base, 0x5000_0000);
        assert!(cache.bitmaps.is_some(), "expected companion bitmaps.map");

        let summary = blam_cache::h1::stage::stage(&mut cache, &out).unwrap();
        assert!(summary.bsp_surfaces > 100, "{map}: expected >100 BSP surfaces");
        assert!(
            summary.notes.is_empty(),
            "{map}: expected all bitmaps (including P8_BUMP) to decode cleanly, got notes: {:?}",
            summary.notes
        );

        let mats_json: Value = serde_json::from_slice(&std::fs::read(out.join("materials.json")).unwrap()).unwrap();
        let any_bump = mats_json
            .as_object()
            .unwrap()
            .values()
            .filter_map(|m| m["shader"]["bump"]["map"].as_str())
            .any(|f| out.join("textures").join(f).is_file());
        assert!(any_bump, "{map}: expected decoded P8_BUMP normal map PNG on disk");

        // 1. Verify u32-prefixed CE collision_0.bin framing matches collision_0.json counts.
        let col_bin = std::fs::read(out.join("bsp/collision_0.bin")).unwrap();
        let bin_counts = verify_ce_collision_bin_framing(&col_bin);
        assert_eq!(bin_counts[5], summary.bsp_surfaces);

        let col_json: Value = serde_json::from_slice(&std::fs::read(out.join("bsp/collision_0.json")).unwrap()).unwrap();
        assert!(col_json["materials"].as_array().unwrap().iter().all(|m| m.get("shader_path").is_some()));

        // 2. Verify bsp_0.gltf uses exact ce_material_spec.py `extras.halo` keys.
        let gltf: Value = serde_json::from_slice(&std::fs::read(out.join("bsp/bsp_0.gltf")).unwrap()).unwrap();
        let gltf_mats = gltf["materials"].as_array().unwrap();
        assert!(!gltf_mats.is_empty(), "{map}: bsp_0.gltf has no materials");
        for gm in gltf_mats {
            let halo = &gm["extras"]["halo"];
            assert!(halo["material"].is_string(), "{map}: missing extras.halo.material");
            assert!(halo["shader_class"].is_string(), "{map}: missing extras.halo.shader_class");
            assert!(halo.get("lightmap_texture").is_some(), "{map}: missing extras.halo.lightmap_texture");
        }

        // 3. Verify placement.json: sky sun affects_exteriors, resolved netgame_equipment, vehicles, no scenery basis.
        let placement: Value = serde_json::from_slice(&std::fs::read(out.join("placement.json")).unwrap()).unwrap();
        let entries = placement["entries"].as_array().unwrap();
        let sky = entries.iter().find(|e| e["kind"] == "sky").expect("sky entry");
        assert!(sky["outdoor_ambient"].is_object());
        if let Some(l0) = sky["lights"].as_array().and_then(|a| a.first()) {
            assert!(l0.get("affects_exteriors").is_some());
        }
        assert!(
            entries.iter().filter(|e| e["kind"] == "scenery").all(|e| e.get("basis").is_none()),
            "{map}: scenery should omit basis and use rot"
        );
        if expect_vehicles {
            assert!(entries.iter().any(|e| e["kind"] == "vehicle"), "{map}: expected staged vehicles");
        }
        let ne_resolved = entries
            .iter()
            .filter(|e| e["kind"] == "netgame_equipment")
            .any(|e| matches!(e["tag_class"].as_str(), Some("weap" | "eqip")));
        assert!(ne_resolved, "{map}: netgame_equipment should resolve itmc -> weap/eqip");

        // 4. Verify starting_equipment.json & fog.json schemas.
        let seq: Value = serde_json::from_slice(&std::fs::read(out.join("starting_equipment.json")).unwrap()).unwrap();
        assert!(seq["starting_equipment"].is_array());
        assert!(seq.get("grenades").is_some());
        let fog: Value = serde_json::from_slice(&std::fs::read(out.join("fog.json")).unwrap()).unwrap();
        assert!(fog["sky_clusters"].is_u64());
        for pl in fog["planes"].as_array().unwrap() {
            assert!(pl["plane"].as_array().is_some_and(|a| a.len() == 4));
        }

        // 5. Strict IR validation.
        let report = validate_staging_dir(&out);
        assert!(
            report.is_ok(true),
            "{map} failed strict validation: {:?}",
            report.diagnostics
        );

        let ir = blam_cache::ir::from_legacy_staging(&out).unwrap();
        assert_eq!(ir.profile, EngineProfile::Halo1Mcc);
        assert!(!ir.materials.is_empty());
        assert!(ir.placements.player_starts > 0);
        if expect_water {
            assert!(
                ir.materials.values().any(|m| m.class == MaterialClass::Water && m.pbr.water_flux.is_some()),
                "{map}: expected water material with WaterFluxSpec"
            );
        }
        let _ = std::fs::remove_dir_all(&out);
    }
}
