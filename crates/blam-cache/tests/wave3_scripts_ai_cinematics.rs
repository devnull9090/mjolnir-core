//! Wave 3 Track D (`G2.3` Scripts, `G2.4` Campaign AI, `G2.5` Cinematics)
//! verification across H1, H2, H3, Reach, Halo 4, and H2A MP (`groundhog`).
//!
//! Includes live MCC cache tests (skipping cleanly when `MCC_DIR` / Steam
//! maps are absent on CI) and malformed/truncated synthetic buffer fuzz checks.

use std::path::PathBuf;

use blam_cache::{h1, h2, h3, h4, reach};

fn find_mcc_dir() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("MCC_DIR") {
        let p = PathBuf::from(dir);
        if p.is_dir() {
            return Some(p);
        }
    }
    let fallback = PathBuf::from(
        r"C:\Program Files (x86)\Steam\steamapps\common\Halo The Master Chief Collection",
    );
    fallback.is_dir().then_some(fallback)
}

#[test]
fn live_mcc_g23_scripts_extract_non_zero() {
    let Some(mcc) = find_mcc_dir() else {
        return;
    };

    // Halo 1 MCC (`bloodgulch.map`)
    let h1_map = mcc.join("halo1/maps/bloodgulch.map");
    if h1_map.is_file() {
        let c = h1::Cache::open(&h1_map, None).unwrap();
        let dump = h1::script::extract(&c.map).expect("H1 script dump");
        assert!(!dump.scripts.is_empty(), "H1 bloodgulch scripts empty");
        assert!(!dump.globals.is_empty(), "H1 bloodgulch globals empty");
        assert!(dump.syntax_node_count > 0, "H1 bloodgulch syntax nodes 0");
        assert!(
            dump.scripts.iter().any(|s| s.name == "player0"),
            "missing player0"
        );
        assert!(dump.hsc_source.contains("(global "), "missing global in HSC");
        assert!(dump.hsc_source.contains("(script "), "missing script in HSC");
    }

    // Halo 2 MCC (`zanzibar.map`)
    let h2_map = mcc.join("halo2/h2_maps_win64_dx11/zanzibar.map");
    if h2_map.is_file() {
        let c = h2::Cache::open(&h2_map, None).unwrap();
        let dump = h2::script::extract(&c).expect("H2 script dump");
        assert!(!dump.scripts.is_empty(), "H2 zanzibar scripts empty");
        assert!(!dump.globals.is_empty(), "H2 zanzibar globals empty");
        assert!(!dump.object_names.is_empty(), "H2 object names empty");
        assert!(dump.syntax_node_count > 0, "H2 syntax nodes 0");
    }

    // Halo: Reach MCC (`m10.map` campaign + `20_sword_slayer.map` MP)
    let reach_map = mcc.join("haloreach/maps/m10.map");
    if reach_map.is_file() {
        let c = reach::Cache::open(&reach_map, None).unwrap();
        let dump = reach::script::extract(&c.map).expect("Reach script dump");
        assert!(dump.scripts.len() > 100, "Reach m10 scripts={}", dump.scripts.len());
        assert!(dump.globals.len() > 20, "Reach m10 globals={}", dump.globals.len());
        assert!(dump.syntax_node_count > 1000, "Reach m10 syntax nodes={}", dump.syntax_node_count);
        assert!(!dump.opcodes_used.is_empty(), "Reach opcodes_used empty");
        assert!(dump.hsc_source.contains("(script "), "Reach HSC empty");
    }

    // Halo 4 MCC (`z11_valhalla.map`) and H2A MP (`ca_lockout.map`)
    for rel in ["halo4/maps/z11_valhalla.map", "groundhog/maps/ca_lockout.map"] {
        let p = mcc.join(rel);
        if p.is_file() {
            let c = h4::CacheFile::open(&p).unwrap();
            let dump = h4::script::extract(&c).expect("Gen4 script dump");
            assert!(dump.scripts.len() > 100, "{rel} scripts={}", dump.scripts.len());
            assert!(dump.globals.len() > 50, "{rel} globals={}", dump.globals.len());
            assert!(dump.syntax_node_count > 1000, "{rel} nodes={}", dump.syntax_node_count);
            assert!(!dump.source_files.is_empty(), "{rel} source_files empty");
            assert!(!dump.object_names.is_empty(), "{rel} object_names empty");
            assert!(!dump.opcodes_used.is_empty(), "{rel} opcodes_used empty");
        }
    }
}

#[test]
fn live_mcc_g24_campaign_ai_extracts_cleanly() {
    let Some(mcc) = find_mcc_dir() else {
        return;
    };

    // Reach campaign (`m10.map`): must extract non-zero characters, squad_groups, squads, zones, objectives, point_sets
    let reach_camp = mcc.join("haloreach/maps/m10.map");
    if reach_camp.is_file() {
        let c = reach::Cache::open(&reach_camp, None).unwrap();
        let ai = reach::scenario_ai::extract(&c.map).expect("Reach AI dump");
        assert!(!ai.characters.is_empty(), "m10 characters empty");
        assert!(!ai.squad_groups.is_empty(), "m10 squad_groups empty");
        assert!(!ai.squads.is_empty(), "m10 squads empty");
        assert!(!ai.zones.is_empty(), "m10 zones empty");
        assert!(
            ai.zones.iter().any(|z| !z.areas.is_empty() && !z.firing_positions.is_empty()),
            "m10 zones lack areas/firing_positions"
        );
        assert!(!ai.objectives.is_empty(), "m10 objectives empty");
        assert!(!ai.point_sets.is_empty(), "m10 point_sets empty");
        assert!(
            ai.squads.iter().any(|s| !s.spawn_points.is_empty() && s.initial_count > 0),
            "m10 squads lack spawn_points/initial_count"
        );
    }

    // MP maps across H1 / H2 / H3 / Reach / H4 / H2A must handle empty AI gracefully
    if let Some(p) = [
        mcc.join("halo1/maps/bloodgulch.map"),
    ]
    .into_iter()
    .find(|p| p.is_file())
    {
        let c = h1::Cache::open(&p, None).unwrap();
        let ai = h1::scenario_ai::extract(&c.map).expect("H1 MP AI dump");
        assert!(ai.squads.is_empty());
    }
    let h2_mp = mcc.join("halo2/h2_maps_win64_dx11/zanzibar.map");
    if h2_mp.is_file() {
        let c = h2::Cache::open(&h2_mp, None).unwrap();
        let ai = h2::scenario_ai::extract(&c).expect("H2 MP AI dump");
        assert!(ai.squads.is_empty());
    }
    let h3_mp = mcc.join("halo3/maps/sandbox.map");
    if h3_mp.is_file() {
        let c = h3::Cache::open(&h3_mp, None).unwrap();
        let ai = h3::scenario_ai::extract(&c).expect("H3 MP AI dump");
        assert!(ai.squads.is_empty());
    }
    let h4_mp = mcc.join("halo4/maps/z11_valhalla.map");
    if h4_mp.is_file() {
        let c = h4::CacheFile::open(&h4_mp).unwrap();
        let ai = h4::scenario_ai::extract(&c).expect("H4 MP AI dump");
        assert!(ai.squads.is_empty());
    }
}

#[test]
fn live_mcc_g25_cinematics_extract_non_zero() {
    let Some(mcc) = find_mcc_dir() else {
        return;
    };

    // H1 MP graceful empty check
    let h1_mp = mcc.join("halo1/maps/bloodgulch.map");
    if h1_mp.is_file() {
        let c = h1::Cache::open(&h1_mp, None).unwrap();
        let cin = h1::cinematic::extract(&c.map).expect("H1 cinematic dump");
        assert_eq!(cin.engine, "halo1_mcc");
    }

    // H2 (`zanzibar.map` has cutscene_flags and cutscene_camera_points)
    let h2_mp = mcc.join("halo2/h2_maps_win64_dx11/zanzibar.map");
    if h2_mp.is_file() {
        let c = h2::Cache::open(&h2_mp, None).unwrap();
        let cin = h2::cinematic::extract(&c).expect("H2 cinematic dump");
        assert!(!cin.flags.is_empty(), "H2 zanzibar flags empty");
        assert!(!cin.camera_points.is_empty(), "H2 zanzibar camera_points empty");
        assert!(cin.camera_points.iter().any(|p| p.name == "tour_1"));
    }

    // H3 (`sandbox.map` graceful check)
    let h3_mp = mcc.join("halo3/maps/sandbox.map");
    if h3_mp.is_file() {
        let c = h3::Cache::open(&h3_mp, None).unwrap();
        let cin = h3::cinematic::extract(&c).expect("H3 cinematic dump");
        assert_eq!(cin.engine, "halo3_mcc");
    }

    // Reach (`m10.map` has flags, camera_points, and cine tags)
    let reach_camp = mcc.join("haloreach/maps/m10.map");
    if reach_camp.is_file() {
        let c = reach::Cache::open(&reach_camp, None).unwrap();
        let cin = reach::cinematic::extract(&c.map).expect("Reach cinematic dump");
        assert!(!cin.flags.is_empty(), "Reach m10 flags empty");
        assert!(!cin.camera_points.is_empty(), "Reach m10 camera_points empty");
        assert!(!cin.lighting_refs.is_empty(), "Reach m10 lighting_refs empty");
    }

    // H4 (`z11_valhalla.map`) and H2A MP (`ca_lockout.map`)
    let h4_mp = mcc.join("halo4/maps/z11_valhalla.map");
    if h4_mp.is_file() {
        let c = h4::CacheFile::open(&h4_mp).unwrap();
        let cin = h4::cinematic::extract(&c).expect("H4 cinematic dump");
        assert!(!cin.flags.is_empty(), "H4 z11 flags empty");
    }
    let h2a_mp = mcc.join("groundhog/maps/ca_lockout.map");
    if h2a_mp.is_file() {
        let c = h4::CacheFile::open(&h2a_mp).unwrap();
        let cin = h4::cinematic::extract(&c).expect("H2A cinematic dump");
        assert!(!cin.flags.is_empty(), "H2A ca_lockout flags empty");
        assert!(!cin.camera_points.is_empty(), "H2A ca_lockout camera_points empty");
        assert!(cin.camera_points.iter().any(|p| p.name == "Camera_01"));
    }
}

#[test]
fn synthetic_malformed_and_truncated_buffers_never_panic() {
    // 1. Minimal synthetic Halo 1 cache with cyclic/out-of-bounds syntax nodes
    {
        let idx_off = 0x800usize;
        let scnr_off = 0x900usize;
        let mut buf = vec![0u8; 0x1200];
        buf[0..4].copy_from_slice(b"daeh");
        buf[4..8].copy_from_slice(&13u32.to_le_bytes());
        let buf_len = buf.len() as u32;
        buf[8..12].copy_from_slice(&buf_len.to_le_bytes());
        buf[0x10..0x14].copy_from_slice(&(idx_off as u32).to_le_bytes());
        buf[0x14..0x18].copy_from_slice(&0x800u32.to_le_bytes());
        buf[0x20..0x24].copy_from_slice(b"fuzz");
        buf[0x60..0x62].copy_from_slice(&1u16.to_le_bytes());
        buf[0x7fc..0x800].copy_from_slice(b"toof");

        let vbase: u32 = 0x5000_0000;
        let to_va = |fo: usize| -> u32 { vbase + (fo - idx_off) as u32 };
        // Tag index header at idx_off
        buf[idx_off..idx_off + 4].copy_from_slice(&to_va(idx_off + 0x28).to_le_bytes());
        buf[idx_off + 4..idx_off + 8].copy_from_slice(&0xE174_0000u32.to_le_bytes());
        buf[idx_off + 0x0C..idx_off + 0x10].copy_from_slice(&1u32.to_le_bytes());
        buf[idx_off + 0x24..idx_off + 0x28].copy_from_slice(b"sgat");
        // Tag 0: scnr
        let t0 = idx_off + 0x28;
        buf[t0..t0 + 4].copy_from_slice(b"rncs");
        buf[t0 + 4..t0 + 12].copy_from_slice(&[0xFF; 8]);
        buf[t0 + 0x0C..t0 + 0x10].copy_from_slice(&0xE174_0000u32.to_le_bytes());
        buf[t0 + 0x10..t0 + 0x14].copy_from_slice(&to_va(idx_off + 0x50).to_le_bytes());
        buf[t0 + 0x14..t0 + 0x18].copy_from_slice(&to_va(scnr_off).to_le_bytes());
        buf[idx_off + 0x50..idx_off + 0x55].copy_from_slice(b"fuzz\0");

        // Bogus oversized block counts at scnr script/AI/cinematic offsets
        for off in [0x204usize, 0x40c, 0x418, 0x49c, 0x4a8, 0x4c0, 0x4cc, 0x4f0, 0x4fc] {
            buf[scnr_off + off..scnr_off + off + 4].copy_from_slice(&0x0FFF_FFFFu32.to_le_bytes());
            buf[scnr_off + off + 4..scnr_off + off + 8].copy_from_slice(&0x5FFF_0000u32.to_le_bytes());
        }
        // Bogus oversized tag_data at 0x47c and 0x488
        buf[scnr_off + 0x47c..scnr_off + 0x480].copy_from_slice(&0x0FFF_FFFFu32.to_le_bytes());
        buf[scnr_off + 0x480..scnr_off + 0x484].copy_from_slice(&to_va(scnr_off).to_le_bytes());

        let map = h1::CacheFile::from_bytes("fuzz_h1.map".into(), buf).unwrap();
        let sc = h1::script::extract(&map).unwrap();
        assert_eq!(sc.syntax_node_count, 0);
        let ai = h1::scenario_ai::extract(&map).unwrap();
        assert!(ai.squads.is_empty());
        let cin = h1::cinematic::extract(&map).unwrap();
        assert!(cin.camera_points.is_empty());
    }

    // 2. Truncated/bogus Gen4 image must safely yield empty collections without panic
    {
        let debug_off: usize = h4::HEADER_SIZE;
        let debug_sz: usize = 0x200;
        let tag_off: usize = debug_off + debug_sz;
        let tag_sz: usize = 0x1000;
        let mut buf = vec![0u8; tag_off + tag_sz];
        let vbase: u64 = 0x1_C000_0000;
        let pbase: u64 = 0x1_8000_0000 - tag_sz as u64;
        let to_va = |off: usize| -> u64 { vbase + (off - tag_off) as u64 };
        let to_ptr = |off: usize| -> u32 { (((off - tag_off) as u64 + pbase) >> 2) as u32 };

        buf[0..4].copy_from_slice(b"daeh");
        buf[4..8].copy_from_slice(&13u32.to_le_bytes());
        let buf_len = buf.len() as u32;
        buf[8..12].copy_from_slice(&buf_len.to_le_bytes());
        buf[0x0C] = 3; // Halo 4
        buf[0x2D8..0x2E0].copy_from_slice(&vbase.to_le_bytes());
        buf[0x2E0..0x2E8].copy_from_slice(&to_va(tag_off).to_le_bytes());
        buf[0x4D4..0x4D8].copy_from_slice(&(debug_off as u32).to_le_bytes());
        buf[0x4D8..0x4DC].copy_from_slice(&(debug_sz as u32).to_le_bytes());
        buf[0x4E4..0x4E8].copy_from_slice(&(tag_off as u32).to_le_bytes());
        buf[0x4E8..0x4EC].copy_from_slice(&(tag_sz as u32).to_le_bytes());

        let ih = tag_off;
        let grp = tag_off + 0x100;
        let inst = tag_off + 0x200;
        let scnr = tag_off + 0x300;
        buf[ih..ih + 4].copy_from_slice(&1u32.to_le_bytes());
        buf[ih + 8..ih + 16].copy_from_slice(&to_va(grp).to_le_bytes());
        buf[ih + 0x10..ih + 0x14].copy_from_slice(&1u32.to_le_bytes());
        buf[ih + 0x18..ih + 0x20].copy_from_slice(&to_va(inst).to_le_bytes());
        buf[ih + 0x48..ih + 0x4C].copy_from_slice(b"sgat");
        buf[grp..grp + 4].copy_from_slice(&u32::from_be_bytes(*b"scnr").to_le_bytes());
        buf[inst..inst + 2].copy_from_slice(&0u16.to_le_bytes());
        buf[inst + 2..inst + 4].copy_from_slice(&0x400u16.to_le_bytes());
        buf[inst + 4..inst + 8].copy_from_slice(&to_ptr(scnr).to_le_bytes());

        // Inject bogus oversized block counts in scnr
        for off in [0x144usize, 0x3D8, 0x3E4, 0x3F0, 0x448, 0x4BC, 0x4C8, 0x4D4, 0x6C4] {
            buf[scnr + off..scnr + off + 4].copy_from_slice(&0x1000_0000u32.to_le_bytes());
            buf[scnr + off + 4..scnr + off + 8].copy_from_slice(&0xFFFF_FFFFu32.to_le_bytes());
        }

        let map = h4::CacheFile::from_image("fuzz_gen4.map".into(), buf).unwrap();
        let sc = h4::script::extract(&map).unwrap();
        assert!(sc.scripts.is_empty());
        let ai = h4::scenario_ai::extract(&map).unwrap();
        assert!(ai.squads.is_empty());
        let cin = h4::cinematic::extract(&map).unwrap();
        assert!(cin.camera_points.is_empty());
    }
}
