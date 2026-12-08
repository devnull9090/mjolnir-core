//! Cross-game regression harness for `blam_cache::ir`:
//!
//! 1. Verifies all 9 `EngineProfile` header specs & subsystem capability matrices.
//! 2. Verifies `inspect_header` across synthetic headers for every MCC title + CE.
//! 3. Verifies lossless dual-path IR projection & strict validation across
//!    realistic Halo 1 (`halo2ue`), Halo 2 (`h2::stage`), and Halo 3 (`h3::stage`)
//!    staging fixtures (guaranteeing zero cross-game drift).
//! 4. Verifies negative regression checks (unmapped collision materials, missing
//!    assets/textures, bad coordinate contracts, non-finite bounds, profile drift).
//! 5. Runs an optional live-MCC header verification when MCC is installed locally
//!    (gracefully skipped on CI).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use blam_cache::detect::HEADER_PROBE;
use blam_cache::ir::{
    derive_pbr_hints, from_legacy_staging, inspect_header, roughness_from_phong_power, validate_ir,
    validate_staging_dir, write_stage_ir, AddressingModel, AlphaMode, AudioFamily, EngineProfile,
    FogKind, LightmapEncoding, LightmapFamily, LumenSurfacePolicy, MaterialClass, RenderTargetMode,
    ScriptFamily, Severity, ShaderFamily, StagedLevelIr, Ue5BlendMode, IR_FILENAME,
    IR_SCHEMA_VERSION,
};
use serde_json::{json, Value};

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

struct TempDir(PathBuf);

impl TempDir {
    fn new(label: &str) -> Self {
        let id = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "blam_cache_ir_test_{label}_{}_{id}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create temp test dir");
        Self(dir)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn write_file(path: &Path, bytes: &[u8]) {
    if let Some(p) = path.parent() {
        std::fs::create_dir_all(p).unwrap();
    }
    std::fs::write(path, bytes).unwrap();
}

fn write_json(path: &Path, val: &Value) {
    let text = serde_json::to_string_pretty(val).unwrap();
    write_file(path, text.as_bytes());
}

fn synthetic_mcc_header(
    version: u32,
    mcc_index: u8,
    header_size: usize,
    name_off: usize,
    name: &str,
    scenario: Option<(usize, &str)>,
    build: Option<(usize, &str)>,
) -> Vec<u8> {
    let mut buf = vec![0u8; header_size.max(0x800)];
    buf[0..4].copy_from_slice(b"daeh");
    buf[4..8].copy_from_slice(&version.to_le_bytes());
    buf[8..12].copy_from_slice(&(header_size as u32 + 0x10000).to_le_bytes());
    buf[0x0C] = mcc_index;
    if version == 13 && mcc_index != 0 {
        buf[0x0D] = 2;
    }
    buf[name_off..name_off + name.len()].copy_from_slice(name.as_bytes());
    if let Some((off, s)) = scenario {
        buf[off..off + s.len()].copy_from_slice(s.as_bytes());
    }
    if let Some((off, s)) = build {
        buf[off..off + s.len()].copy_from_slice(s.as_bytes());
    }
    buf[header_size - 4..header_size].copy_from_slice(b"toof");
    buf
}

#[test]
fn all_engine_profiles_have_consistent_specs_and_slugs() {
    for &profile in EngineProfile::ALL {
        let slug = profile.source_slug();
        assert_eq!(
            EngineProfile::from_source_slug(Some(slug), None),
            profile,
            "source_slug round-trip failed for {profile:?}"
        );
        let layout = profile.header_layout();
        assert!(layout.header_size >= 0x380);
        assert!(layout.index_magic_offset < layout.index_header_size);
        let cap = profile.capabilities();
        assert!(cap.max_terrain_layers >= 2 && cap.max_terrain_layers <= 4);

        let serialized = serde_json::to_string(&profile).unwrap();
        let back: EngineProfile = serde_json::from_str(&serialized).unwrap();
        assert_eq!(back, profile);
    }

    // Verify critical cross-generation deltas verified on live MCC maps.
    assert_eq!(
        EngineProfile::Halo1Classic.header_layout().addressing,
        AddressingModel::FixedBase32 { default_virtual_base: 0x4044_0000 }
    );
    assert_eq!(
        EngineProfile::Halo1Mcc.header_layout().addressing,
        AddressingModel::FixedBase32 { default_virtual_base: 0x5000_0000 }
    );
    assert!(EngineProfile::Halo2Mcc.header_layout().body_compressed);
    assert_eq!(EngineProfile::Halo3Mcc.header_layout().index_header_size, 0x48);
    assert_eq!(EngineProfile::HaloReachMcc.header_layout().index_header_size, 0x4C);
    assert_eq!(EngineProfile::HaloReachMcc.header_layout().header_size, 0xA000);
    assert_eq!(EngineProfile::Halo4Mcc.header_layout().header_size, 0x1E000);
    assert_eq!(
        EngineProfile::Halo4Mcc.header_layout().addressing,
        EngineProfile::Halo2AnniversaryMcc.header_layout().addressing
    );
    assert_eq!(EngineProfile::Halo4Mcc.capabilities().shader_family, ShaderFamily::UnifiedMaterial);
    assert_eq!(EngineProfile::Halo4Mcc.capabilities().audio_family, AudioFamily::WwisePck);
    assert_eq!(EngineProfile::Halo4Mcc.capabilities().script_family, ScriptFamily::SplitScriptTags);
    assert_eq!(EngineProfile::Halo2AnniversaryMcc.capabilities(), EngineProfile::Halo4Mcc.capabilities());
}

#[test]
fn inspect_header_decodes_sections_and_offsets_for_gen1_through_gen4() {
    // Halo 1 MCC: 0x50000000 base, index offset at 0x10.
    let mut h1 = synthetic_mcc_header(13, 0, 0x800, 0x20, "bloodgulch", None, Some((0x40, "01.03.43.0000")));
    h1[0x10..0x14].copy_from_slice(&0x0088_FC8Cu32.to_le_bytes());
    let p1 = inspect_header(&h1, h1.len() as u64 + 0x10000).unwrap();
    assert_eq!(p1.profile, EngineProfile::Halo1Mcc);
    assert_eq!(p1.virtual_base, Some(0x5000_0000));
    assert_eq!(p1.index_header_file_offset, Some(0x0088_FC8C));
    assert_eq!(p1.build_string.as_deref(), Some("01.03.43.0000"));

    // Halo: Reach MCC: 0xA000 header, shared H3 offsets (0x2E0/0x2E8/0x4CC/0x4DC), 0x4C index header.
    let mut reach = synthetic_mcc_header(
        13,
        6,
        0xA000,
        0xC0,
        "forge_halo",
        Some((0xE0, "levels\\multi\\forge_halo\\forge_halo")),
        Some((0xA0, "Dec 21 2023")),
    );
    reach[0x2E0..0x2E8].copy_from_slice(&0x1_C98C_0000u64.to_le_bytes());
    reach[0x2E8..0x2F0].copy_from_slice(&0x1_C9B9_F1E4u64.to_le_bytes());
    // Section 2 (tag): mask=0x0D25_B000, voff=0, size=0x0674_0000.
    reach[0x4CC + 8..0x4CC + 12].copy_from_slice(&0x0D25_B000u32.to_le_bytes());
    reach[0x4DC + 16..0x4DC + 20].copy_from_slice(&0u32.to_le_bytes());
    reach[0x4DC + 20..0x4DC + 24].copy_from_slice(&0x0674_0000u32.to_le_bytes());
    let pr = inspect_header(&reach, reach.len() as u64 + 0x10000).unwrap();
    assert_eq!(pr.profile, EngineProfile::HaloReachMcc);
    assert_eq!(pr.index_header_file_offset, Some(0x0D53_A1E4));
    assert_eq!(pr.layout.index_magic_offset, 0x48);
    assert_eq!(pr.sections.len(), 4);

    // Halo 4 / H2A MP MCC: 0x1E000 header, shifted -0x08 (0x2D8/0x2E0/0x4C4/0x4D4).
    let mut h2a = synthetic_mcc_header(
        13,
        4,
        0x1E000,
        0xB8,
        "ca_ascension",
        Some((0xD8, "levels\\sway\\ca_ascension\\ca_ascension")),
        Some((0x98, "Nov 10 2023")),
    );
    h2a[0x2D8..0x2E0].copy_from_slice(&0x1_F486_0000u64.to_le_bytes());
    h2a[0x2E0..0x2E8].copy_from_slice(&0x1_F4A0_1948u64.to_le_bytes());
    h2a[0x4C4 + 8..0x4C4 + 12].copy_from_slice(&0x1641_6000u32.to_le_bytes());
    h2a[0x4D4 + 16..0x4D4 + 20].copy_from_slice(&0u32.to_le_bytes());
    h2a[0x4D4 + 20..0x4D4 + 24].copy_from_slice(&0x063A_0000u32.to_le_bytes());
    let p4 = inspect_header(&h2a, h2a.len() as u64 + 0x10000).unwrap();
    assert_eq!(p4.profile, EngineProfile::Halo2AnniversaryMcc);
    assert_eq!(p4.index_header_file_offset, Some(0x165B_7948));
    assert_eq!(p4.capabilities.lightmap_family, LightmapFamily::DirectionalLightmap);

    // Resource-only shared.map (vb=0, ih_va=0, tag_sec.size=0) must NOT emit a bogus offset.
    let shared = synthetic_mcc_header(13, 2, 0x4000, 0xC0, "shared", Some((0xE0, "maps\\shared.map")), None);
    let ps = inspect_header(&shared, shared.len() as u64 + 0x10000).unwrap();
    assert_eq!(ps.index_header_file_offset, None);

    // Malformed overflowing index_header_va must return None without panicking.
    let mut bad = synthetic_mcc_header(13, 2, 0x4000, 0xC0, "corrupt", None, None);
    bad[0x2E0..0x2E8].copy_from_slice(&1u64.to_le_bytes());
    bad[0x2E8..0x2F0].copy_from_slice(&u64::MAX.to_le_bytes());
    bad[0x4CC + 8..0x4CC + 12].copy_from_slice(&0x1000u32.to_le_bytes());
    bad[0x4DC + 20..0x4DC + 24].copy_from_slice(&0x1000u32.to_le_bytes());
    let pb = inspect_header(&bad, bad.len() as u64 + 0x10000).unwrap();
    assert_eq!(pb.index_header_file_offset, None);
}

#[test]
fn halo1_classic_legacy_staging_roundtrips_and_validates() {
    let tmp = TempDir::new("h1_classic");
    let d = tmp.path();

    write_file(&d.join("bsp/bsp_0.gltf"), b"{}");
    write_file(&d.join("bsp/collision_0.bin"), &[0u8; 32]);
    write_file(&d.join("textures/ground.png"), &[0u8; 8]);
    write_file(&d.join("textures/ground_detail.png"), &[0u8; 8]);
    write_file(&d.join("textures/ground_detail.dds"), &[0u8; 8]);
    write_file(&d.join("textures/decal.png"), &[0u8; 8]);

    write_json(
        &d.join("bsp/collision_0.json"),
        &json!({
            "layout": "ce_pc_v7",
            "counts": { "surfaces": 120 },
            "materials": [{ "game_material": "tough_terrain_grass" }],
        }),
    );
    write_json(
        &d.join("manifest.json"),
        &json!({
            "map_name": "bloodgulch",
            "map_type": "Multiplayer",
            "units": "meters",
            "world_unit_meters": 3.048,
            "gltf_up_axis": "Y",
            "coordinate_contract": {
                "halo_wu_to_gltf_m": "(x, z, -y) * 3.048",
                "halo_wu_to_ue_cm": "(x, -y, z) * 304.8",
                "yaw_ue_deg": "-degrees(yaw_halo)",
                "halo_wu_to_blam_wu": "identity",
            },
            "world_bounds": { "min": [-50.0, -50.0, -10.0], "max": [50.0, 50.0, 20.0] },
            "bsps": [{
                "tag_path": "levels\\test\\bloodgulch\\bloodgulch",
                "gltf": "bsp/bsp_0.gltf",
                "collision": "bsp/collision_0.json",
                "collision_bin": "bsp/collision_0.bin",
            }],
            "models": [],
        }),
    );
    write_json(
        &d.join("materials.json"),
        &json!({
            "bg_ground": {
                "tag_path": "levels\\test\\bloodgulch\\shaders\\ground",
                "shader_class": "senv",
                "alpha_mode": "OPAQUE",
                "double_sided": false,
                "base_map": "ground.png",
                "shader": {
                    "shader_class": "senv",
                    "shader_flags": 0,
                    "base_map": "ground.png",
                    "detail": { "function": 0, "primary": "ground_detail.png", "primary_scale": 12.0 },
                }
            },
            "bg_decal": {
                "tag_path": "levels\\test\\bloodgulch\\shaders\\scorch",
                "shader_class": "schi",
                "alpha_mode": "BLEND",
                "double_sided": true,
                "base_map": "decal.png",
                "shader": {
                    "shader_class": "schi",
                    "shader_flags": 2,
                    "framebuffer_blend_function": 0,
                    "base_map": "decal.png",
                }
            }
        }),
    );
    write_json(
        &d.join("placement.json"),
        &json!({
            "entries": [{ "kind": "sky", "lights": [{ "pitch": 0.7, "yaw": 1.2, "color": [1.0, 0.95, 0.85], "power": 2.5 }] }],
            "player_starts": [{ "pos": [0, 0, 0] }],
            "netgame_flags": [],
        }),
    );
    write_json(
        &d.join("fog.json"),
        &json!({
            "sky_clusters": 0,
            "indoor_fog": { "max_density": 0.4, "start_distance": 5.0, "opaque_distance": 40.0, "color": [0.5, 0.6, 0.7] },
            "planes": [{ "clusters": 3 }],
        }),
    );
    // Real `tools/level/ce_starting_equipment.py` writes an object with `"starting_equipment"`.
    write_json(
        &d.join("starting_equipment.json"),
        &json!({ "source": "halo_ce", "starting_equipment": [{ "name": "slayer" }] }),
    );
    write_json(&d.join("sounds_out/sounds.json"), &json!({ "sounds": { "sound\\wind": { "compression": 1 } } }));

    // Before writing stage_ir.json: 0 errors, 1 warning (IR_MISSING_SIDECAR).
    let pre = validate_staging_dir(d);
    assert_eq!(pre.error_count, 0, "{:?}", pre.diagnostics);
    assert_eq!(pre.warning_count, 1);
    assert_eq!(pre.diagnostics[0].code, "IR_MISSING_SIDECAR");

    // Emit stage_ir.json and verify strict pass + parsed semantics.
    let ir = write_stage_ir(d).unwrap();
    assert_eq!(ir.profile, EngineProfile::Halo1Classic);
    assert_eq!(ir.schema_version, IR_SCHEMA_VERSION);
    assert_eq!(ir.render_target, RenderTargetMode::ClassicFaithful);
    assert_eq!(ir.placements.starting_equipment_count, 1);
    assert_eq!(ir.audio.compression_formats, vec!["codec_1".to_string()]);
    assert!((ir.lighting.sky.as_ref().unwrap().suns[0].intensity - 2.5).abs() < 1e-5);
    assert_eq!(ir.lighting.fog.as_ref().unwrap().kind, FogKind::Halo1PlanarAndSky);
    assert_eq!(ir.materials["bg_decal"].class, MaterialClass::Decal);
    assert!(ir.materials["bg_ground"].classic.detail.as_ref().unwrap().primary.as_ref().unwrap().has_faded_mips);
    assert!(d.join(IR_FILENAME).exists());

    let strict_rep = validate_staging_dir(d);
    assert!(strict_rep.is_ok(true), "{:?}", strict_rep.diagnostics);
}

#[test]
fn halo2_mcc_staging_extracts_pcg_decorators_water_flux_and_clustered_fog() {
    let tmp = TempDir::new("h2_mcc");
    let d = tmp.path();

    write_file(&d.join("bsp/bsp_0.gltf"), b"{}");
    write_file(&d.join("bsp/collision_0.bin"), &[0u8; 32]);
    write_file(&d.join("models/grass.gltf"), b"{}");
    write_file(&d.join("textures/ripple.png"), &[0u8; 8]);
    for i in 0..6 {
        write_file(&d.join(format!("textures/cube_{i}.png")), &[0u8; 8]);
    }

    write_json(
        &d.join("bsp/collision_0.json"),
        &json!({
            "layout": "ce_pc_v7",
            "counts": { "surfaces": 500 },
            "scenery_surfaces": { "surfaces": 80 },
            "materials": [{ "game_material": "hard_metal_thick_for" }, { "game_material": "liquid_thin_water" }],
        }),
    );
    write_json(
        &d.join("manifest.json"),
        &json!({
            "source": "halo2_mcc",
            "game": "halo2",
            "map_name": "lockout",
            "scenario": "scenarios\\multi\\lockout\\lockout",
            "map_type": "Multiplayer",
            "units": "meters",
            "world_unit_meters": 3.048,
            "gltf_up_axis": "Y",
            "coordinate_contract": {
                "halo_wu_to_gltf_m": "(x, z, -y) * 3.048",
                "halo_wu_to_ue_cm": "(x, -y, z) * 304.8",
                "yaw_ue_deg": "-degrees(yaw_halo)",
                "halo_wu_to_blam_wu": "identity",
            },
            "world_bounds": { "min": [-20.0, -20.0, -10.0], "max": [20.0, 20.0, 25.0] },
            "bsps": [{
                "tag_path": "scenarios\\multi\\lockout\\lockout",
                "gltf": "bsp/bsp_0.gltf",
                "collision": "bsp/collision_0.json",
                "collision_bin": "bsp/collision_0.bin",
            }],
            "models": [],
        }),
    );
    write_json(
        &d.join("materials.json"),
        &json!({
            "creek_water": {
                "tag_path": "scenarios\\shaders\\water",
                "shader_class": "swat",
                "alpha_mode": "BLEND",
                "double_sided": true,
                "base_map": null,
                "shader": {
                    "shader_class": "swat",
                    "tag": {
                        "reflection_map": { "faces": ["cube_0.png", "cube_1.png", "cube_2.png", "cube_3.png", "cube_4.png", "cube_5.png"] },
                        "ripple_map_files": { "0": { "file": "ripple.png" } },
                        "view_perpendicular_brightness": 0.1,
                        "view_parallel_brightness": 0.8,
                    }
                }
            }
        }),
    );
    write_json(
        &d.join("placement.json"),
        &json!({
            "entries": [
                { "kind": "scenery", "asset": "grass_clump", "tag_class": "DECR", "model": "models/grass.gltf", "decorator": true },
                { "kind": "scenery", "asset": "grass_clump", "tag_class": "DECR", "model": "models/grass.gltf", "decorator": true },
                { "kind": "scenery", "asset": "gate", "tag_class": "mach", "h2_door": { "axis": [0, 0, 1] } },
            ],
            "lifts": [{ "name": "grav_lift" }],
            "player_starts": [{}, {}],
            "netgame_flags": [{}],
            "decals": [{ "pos": [0, 0, 0], "yaw": 0.5 }],
        }),
    );
    write_json(
        &d.join("sounds_out/sounds.json"),
        &json!({ "sounds": { "sound\\ambience\\lockout_wind": { "compression": 3 } } }),
    );
    // Real `h2::stage::planar_fog` nests `cluster_bounds` & fog scalars inside `planes[*]`.
    write_json(
        &d.join("fog.json"),
        &json!({
            "planes": [{
                "color": [0.3, 0.4, 0.5],
                "max_density": 0.65,
                "opaque_distance": 120.0,
                "clusters": [0, 1, 2],
                "cluster_bounds": [{ "min": [0, 0, 0], "max": [1, 1, 1] }],
                "leaf_clusters": [0, 1],
            }],
        }),
    );

    let ir = write_stage_ir(d).unwrap();
    assert_eq!(ir.profile, EngineProfile::Halo2Mcc);
    assert_eq!(ir.bsps[0].bsp_surfaces, 420);
    assert_eq!(ir.bsps[0].instance_surfaces, 80);
    assert_eq!(ir.lighting.encoding, LightmapEncoding::H2Doubled { gain: 2.0 });
    let h2_fog = ir.lighting.fog.as_ref().unwrap();
    assert_eq!(h2_fog.kind, FogKind::Halo2ClusteredPlanar);
    assert!((h2_fog.max_density - 0.65).abs() < 1e-5);
    assert!((h2_fog.opaque_distance_wu - 120.0).abs() < 1e-5);
    assert!(ir.lighting.lumen.supports_lumen_cells);
    assert_eq!(ir.pcg_decorators.len(), 1);
    assert_eq!(ir.pcg_decorators[0].instance_count, 2);
    assert_eq!(ir.decals.billboard_quad_count, 1);
    assert_eq!(ir.animations.door_count, 1);
    assert_eq!(ir.placements.lifts_count, 1);
    assert_eq!(ir.audio.sound_count, 1);
    assert_eq!(ir.audio.compression_formats, vec!["codec_3".to_string()]);
    assert!(ir.materials["creek_water"].pbr.water_flux.as_ref().unwrap().enabled);

    let rep = validate_staging_dir(d);
    assert!(rep.is_ok(true), "{:?}", rep.diagnostics);
}

#[test]
fn halo3_mcc_staging_normalizes_terrain_phong_probes_decals_and_counts() {
    let tmp = TempDir::new("h3_mcc");
    let d = tmp.path();

    write_file(&d.join("bsp/bsp_0.gltf"), b"{}");
    write_file(&d.join("bsp/collision_0.bin"), &[0u8; 32]);
    // Real `h3::stage` writes `h3_lightmap_0.probes` in the staging root.
    write_file(&d.join("h3_lightmap_0.probes"), &[0u8; 16]);
    for tex in [
        "blend.png",
        "grass_base.png",
        "grass_detail.png",
        "grass_bump.png",
        "dirt_base.png",
        "dirt_bump.png",
        "wall_base.png",
        "wall_bump.png",
        "water_ripple.png",
        "scroll_fx.png",
        "h3_dominant_0.png",
        "h3_intensity_0.png",
    ] {
        write_file(&d.join("textures").join(tex), &[0u8; 8]);
    }

    write_json(
        &d.join("bsp/collision_0.json"),
        &json!({
            "layout": "ce_pc_v7",
            "counts": { "surfaces": 1000 },
            "scenery_surfaces": { "surfaces": 250 },
            "materials": [{ "game_material": "tough_terrain_grass" }, { "game_material": "hard_terrain_stone" }],
        }),
    );
    write_json(
        &d.join("manifest.json"),
        &json!({
            "source": "halo3_mcc",
            "game": "halo3",
            "map_name": "riverworld",
            "scenario": "levels\\multi\\riverworld\\riverworld",
            "map_type": "Multiplayer",
            "units": "meters",
            "world_unit_meters": 3.048,
            "gltf_up_axis": "Y",
            "coordinate_contract": {
                "halo_wu_to_gltf_m": "(x, z, -y) * 3.048",
                "halo_wu_to_ue_cm": "(x, -y, z) * 304.8",
                "yaw_ue_deg": "-degrees(yaw_halo)",
                "halo_wu_to_blam_wu": "identity",
            },
            "world_bounds": { "min": [-100.0, -80.0, -20.0], "max": [100.0, 80.0, 60.0] },
            "bsps": [{
                "tag_path": "levels\\multi\\riverworld\\riverworld",
                "gltf": "bsp/bsp_0.gltf",
                "collision": "bsp/collision_0.json",
                "collision_bin": "bsp/collision_0.bin",
            }],
            "models": [],
            // Intentional legacy H3 quirk: manifest.placements.counts has top-level keys,
            // while IR must normalize counts_by_kind from placement.entries.
            "placements": { "counts": { "entries": 2, "player_starts": 4 } },
        }),
    );
    write_json(
        &d.join("materials.json"),
        &json!({
            "valhalla_terrain": {
                "tag_path": "levels\\multi\\riverworld\\shaders\\terrain",
                "shader_class": "shad",
                "alpha_mode": "OPAQUE",
                "double_sided": false,
                "base_map": "blend.png",
                "shader": {
                    "shader_class": "shad",
                    "base_map": "blend.png",
                    "bump": { "map": "grass_bump.png", "scale": 8.0 },
                    "h3_terrain": {
                        "weightiest": 0,
                        "tint": [1.0, 1.0, 1.0],
                        "mean_colour": [0.3, 0.4, 0.2],
                        "layers": [
                            { "on": true, "base": "grass_base.png", "base_scale": 8.0, "base_aspect": 1.0, "detail": "grass_detail.png", "detail_scale": 24.0, "detail_aspect": 1.0, "specular": false },
                            { "on": true, "base": "dirt_base.png", "base_scale": 6.0, "base_aspect": 1.0, "bump": "dirt_bump.png", "bump_scale": 6.0, "bump_aspect": 1.0, "specular": true },
                            { "on": false },
                            { "on": false }
                        ]
                    }
                }
            },
            "forerunner_wall": {
                "tag_path": "levels\\multi\\riverworld\\shaders\\wall",
                "shader_class": "shad",
                "alpha_mode": "OPAQUE",
                "double_sided": false,
                "base_map": "wall_base.png",
                "shader": {
                    "shader_class": "shad",
                    "base_map": "wall_base.png",
                    "bump": { "map": "wall_bump.png", "scale": 1.0 },
                    "specular": { "flags": 2, "brightness": 0.6 },
                    "h3_lighting": {
                        "normal_power": 30.0,
                        "glancing_power": 12.0,
                        "normal_tint": [0.9, 0.95, 1.0],
                        "glancing_tint": [1.0, 1.0, 1.0],
                        "fresnel_steepness": 5.0,
                        "tint_blend": 0.75,
                        "anti_shadow": 0.1,
                        "analytical": 0.6,
                        "area": 0.2,
                        "coefficient": 0.8,
                        "no_mask": false
                    }
                }
            },
            "waterfall_scroll": {
                "tag_path": "levels\\multi\\riverworld\\shaders\\waterfall_sheet",
                "shader_class": "schi",
                "alpha_mode": "BLEND",
                "double_sided": true,
                "base_map": "scroll_fx.png",
                "shader": {
                    "shader_class": "schi",
                    "h3_group": "rmcs",
                    "framebuffer_blend_function": 0,
                    "base_map": "scroll_fx.png",
                    "tag": {
                        "flags": 4,
                        "framebuffer_blend_function": 0,
                        "maps": [{ "map": { "file": "scroll_fx.png" }, "v_animation_function": 6 }]
                    }
                }
            },
            "river_water": {
                "tag_path": "levels\\multi\\riverworld\\shaders\\water",
                "shader_class": "swat",
                "alpha_mode": "BLEND",
                "double_sided": true,
                "base_map": null,
                "shader": {
                    "shader_class": "swat",
                    "h3_wave_height": 0.25,
                    "tag": {
                        "ripple_map_files": { "0": { "file": "water_ripple.png" } },
                        "view_perpendicular_brightness": 0.0,
                        "view_parallel_brightness": 0.72
                    }
                }
            }
        }),
    );
    write_json(
        &d.join("placement.json"),
        &json!({
            "entries": [
                {
                    "kind": "sky",
                    "world_scale": 1.0,
                    "lights": [{ "pitch": 0.8, "yaw": 2.1, "color": [1.0, 0.9, 0.8], "power": 2.0 }],
                    "outdoor_fog": { "max_density": 0.5, "start_distance": 10.0, "opaque_distance": 200.0, "color": [0.4, 0.5, 0.6], "fogs_sky": true },
                    "h3_atmosphere": { "name": "valhalla" },
                    "h3_camera": { "exposure_min": -1.0, "exposure_max": 2.0, "target_log2": 0.6 }
                },
                {
                    "kind": "scenery",
                    "asset": "forerunner_tower",
                    "tag_class": "mach",
                    "h2_motion": { "speed": 1.0 },
                    "h3_device_groups": { "power": { "name": "gate_power" }, "position": { "name": "gate_pos" } }
                }
            ],
            "h3_respawn_zones": [{ "id": 0 }, { "id": 1 }],
            "lifts": [{ "name": "man_cannon_1" }, { "name": "man_cannon_2" }],
            "player_starts": [{}, {}, {}, {}],
            "netgame_flags": [],
            "decals": [{ "pos": [1, 2, 3], "left": [1, 0, 0], "up": [0, 0, 1] }],
        }),
    );
    write_json(
        &d.join("sounds_out/sounds.json"),
        &json!({ "sounds": { "sound\\river_loop": { "compression": "fsb5_vorbis" } } }),
    );

    let ir = write_stage_ir(d).unwrap();
    assert_eq!(ir.profile, EngineProfile::Halo3Mcc);

    // Normalized entry-kind counts (fixes H3 legacy manifest quirk in IR).
    assert_eq!(ir.placements.counts_by_kind.get("sky"), Some(&1));
    assert_eq!(ir.placements.counts_by_kind.get("scenery"), Some(&1));
    assert_eq!(ir.placements.player_starts, 4);

    // Terrain 4-layer IR + per-layer bump preservation (layer 0 inherits weightiest bump, layer 1 explicit).
    let terr = &ir.materials["valhalla_terrain"];
    assert_eq!(terr.class, MaterialClass::Terrain);
    assert!(terr.pbr.supports_per_layer_terrain_normal);
    assert_eq!(terr.classic.terrain.as_ref().unwrap().layers[0].bump.as_ref().unwrap().file, "grass_bump.png");
    assert_eq!(terr.classic.terrain.as_ref().unwrap().layers[1].bump.as_ref().unwrap().file, "dirt_bump.png");

    // Two-lobe Phong -> GGX roughness equivalence: sqrt(2 / (30 + 2)) = 0.25 + extra_shiny flag bit 1.
    let wall = &ir.materials["forerunner_wall"];
    assert!((wall.pbr.roughness_estimate - 0.25).abs() < 1e-5);
    assert!((wall.pbr.metallic_estimate - 0.75).abs() < 1e-5);
    assert!(wall.classic.extra_shiny);
    assert_eq!(wall.pbr.lumen_policy, LumenSurfacePolicy::DefaultLit);

    // Waterfall (`rmcs`) + chicago `v_animation_function` scroll detection.
    let wf = &ir.materials["waterfall_scroll"];
    assert_eq!(wf.class, MaterialClass::Waterfall);
    assert!(wf.classic.has_scroll_animation);

    // Water Flux wave height conversion (0.25 wu * 3.048 = 0.762 m).
    let water = &ir.materials["river_water"];
    let flux = water.pbr.water_flux.as_ref().unwrap();
    assert!((flux.wave_height_m - 0.762).abs() < 1e-5);
    assert_eq!(water.pbr.blend_mode, Ue5BlendMode::Translucent);

    // Probes, projected decals, H3 atmosphere, audio format string.
    match &ir.lighting.encoding {
        LightmapEncoding::H3SphericalHarmonic { probes_file, dominant_page, intensity_page, .. } => {
            assert_eq!(probes_file.as_deref(), Some("h3_lightmap_0.probes"));
            assert_eq!(dominant_page.as_deref(), Some("h3_dominant_0.png"));
            assert_eq!(intensity_page.as_deref(), Some("h3_intensity_0.png"));
        }
        other => panic!("expected H3SphericalHarmonic, got {other:?}"),
    }
    assert_eq!(ir.lighting.fog.as_ref().unwrap().kind, FogKind::Halo3Atmosphere);
    assert!((ir.lighting.sky.as_ref().unwrap().suns[0].intensity - 2.0).abs() < 1e-5);
    assert_eq!(ir.lighting.lumen.exposure_ev_offset, Some(0.6));
    assert_eq!(ir.decals.projected_surface_count, 1);
    assert_eq!(ir.animations.moving_device_count, 1);
    assert_eq!(ir.animations.device_group_count, 2);
    assert_eq!(ir.placements.respawn_zone_count, 2);
    assert_eq!(ir.placements.lifts_count, 2);
    assert_eq!(ir.audio.sound_count, 1);
    assert_eq!(ir.audio.compression_formats, vec!["fsb5_vorbis".to_string()]);

    let rep = validate_staging_dir(d);
    assert!(rep.is_ok(true), "{:?}", rep.diagnostics);
}

#[test]
fn validator_catches_cross_game_regressions() {
    let tmp = TempDir::new("regressions");
    let d = tmp.path();

    // Missing texture + missing BSP glTF + unmapped collision material + wrong coord contract.
    write_json(
        &d.join("bsp/collision_0.json"),
        &json!({
            "layout": "wrong_layout",
            "counts": { "surfaces": 10 },
            "materials": [{ "game_material": "unmapped_covenant_goo" }],
        }),
    );
    write_json(
        &d.join("manifest.json"),
        &json!({
            "source": "halo3_mcc",
            "game": "halo3",
            "map_name": "broken_map",
            "scenario": "levels\\multi\\broken\\broken",
            "units": "meters",
            "world_unit_meters": 1.0,
            "gltf_up_axis": "Z",
            "world_bounds": { "min": [10.0, 0.0, 0.0], "max": [-10.0, 5.0, 5.0] },
            "bsps": [{
                "tag_path": "broken",
                "gltf": "bsp/bsp_0.gltf",
                "collision": "bsp/collision_0.json",
                "collision_bin": "bsp/collision_0.bin",
            }],
        }),
    );
    write_json(
        &d.join("materials.json"),
        &json!({
            "bad_cube": {
                "tag_path": "shaders\\bad",
                "shader_class": "shad",
                "alpha_mode": "OPAQUE",
                "double_sided": false,
                "base_map": "missing_tex.png",
                "shader": {
                    "shader_class": "shad",
                    "base_map": "missing_tex.png",
                    "reflection": { "cube_map": ["f0.png", "f1.png", "f2.png"] }
                }
            }
        }),
    );
    write_json(&d.join("placement.json"), &json!({ "entries": [] }));

    let mut ir = from_legacy_staging(d).unwrap();
    // Inject a profile mismatch into stage_ir.json.
    ir.profile = EngineProfile::Halo2Mcc;
    write_file(&d.join(IR_FILENAME), serde_json::to_string_pretty(&ir).unwrap().as_bytes());

    let rep = validate_staging_dir(d);
    assert!(!rep.is_ok(false));
    let codes: Vec<&str> = rep.diagnostics.iter().map(|d| d.code.as_str()).collect();
    for expected in [
        "IR_PROFILE_MISMATCH",
        "COORD_WORLD_UNIT",
        "COORD_UP_AXIS",
        "BOUNDS_INVERTED",
        "COLLISION_LAYOUT_UNSUPPORTED",
        "COLLISION_MATERIAL_UNKNOWN",
        "CUBEMAP_FACE_COUNT",
        "ASSET_MISSING",
        "TEXTURE_MISSING",
    ] {
        assert!(codes.contains(&expected), "expected diagnostic {expected}, got {codes:?}");
    }

    // Verify in-memory validate_ir catches out-of-range PBR values, NaN coords, & schema mismatch.
    let mut bad_ir: StagedLevelIr = serde_json::from_slice(&std::fs::read(d.join(IR_FILENAME)).unwrap()).unwrap();
    bad_ir.schema_version = 999;
    bad_ir.coordinate_contract.world_unit_meters = f64::NAN;
    let bad_mat = bad_ir.materials.get_mut("bad_cube").unwrap();
    bad_mat.pbr.roughness_estimate = 2.5;
    bad_mat.pbr.specular_level = f32::NAN;
    bad_mat.pbr.water_flux = Some(blam_cache::ir::WaterFluxSpec {
        enabled: true,
        wave_height_m: f32::INFINITY,
        ripple_map: None,
        reflection_faces: vec![],
        recommended_master: "/Game/MJOLNIR/Water/M_CE_Ocean".into(),
    });
    bad_mat.classic.terrain = Some(blam_cache::ir::TerrainBlendIr {
        blend_map: None,
        global_tint: [1.0; 3],
        weightiest_layer: Some(0),
        mean_colour: None,
        layers: vec![blam_cache::ir::TerrainLayerIr {
            index: 0,
            active: true,
            base: None,
            detail: None,
            bump: None,
            detail_bump: None,
            specular: false,
            mean_weight: Some(f32::NAN),
        }],
    });
    let mem = validate_ir(&bad_ir);
    for code in [
        "IR_SCHEMA_VERSION",
        "COORD_WORLD_UNIT",
        "PBR_ROUGHNESS_RANGE",
        "PBR_SPECULAR_RANGE",
        "WATER_FLUX_WAVE_HEIGHT",
        "TERRAIN_LAYER_WEIGHT",
    ] {
        assert!(
            mem.diagnostics.iter().any(|d| d.code == code && d.severity == Severity::Error),
            "expected error {code}, got {:?}",
            mem.diagnostics
        );
    }

    // Verify roughness formula & derive_pbr_hints never emit NaN/Infinity on pathological inputs.
    assert!((roughness_from_phong_power(0.0) - 0.85).abs() < 1e-6);
    assert!((roughness_from_phong_power(f32::NAN) - 0.85).abs() < 1e-6);
    assert!(roughness_from_phong_power(10000.0) >= 0.04);

    let mut nan_classic = bad_ir.materials["bad_cube"].classic.clone();
    nan_classic.h3_lighting = Some(blam_cache::ir::H3TwoLobePhongIr {
        roughness: Some(f32::NAN),
        normal_power: f32::NAN,
        glancing_power: f32::NAN,
        normal_tint: [1.0; 3],
        glancing_tint: [1.0; 3],
        fresnel_steepness: 5.0,
        tint_blend: f32::NAN,
        anti_shadow: 0.0,
        analytical: 0.5,
        area: 0.05,
        coefficient: f32::NAN,
        no_mask: false,
    });
    nan_classic.water = Some(blam_cache::ir::WaterClassicIr {
        reflection_faces: vec![],
        ripple_map: None,
        wave_height_wu: f32::INFINITY,
        perp_brightness: f32::NAN,
        para_brightness: f32::NAN,
    });
    let safe_pbr = derive_pbr_hints(&MaterialClass::Water, AlphaMode::Blend, true, &nan_classic);
    assert!(safe_pbr.roughness_estimate.is_finite() && (0.0..=1.0).contains(&safe_pbr.roughness_estimate));
    assert!(safe_pbr.metallic_estimate.is_finite() && (0.0..=1.0).contains(&safe_pbr.metallic_estimate));
    assert!(safe_pbr.specular_level.is_finite() && (0.0..=1.0).contains(&safe_pbr.specular_level));
    assert!(safe_pbr.water_flux.as_ref().unwrap().wave_height_m.is_finite());

    // Verify additive blend & foliage PBR derivations.
    let mut classic = bad_ir.materials["bad_cube"].classic.clone();
    classic.framebuffer_blend = Some(3);
    let add_hints = derive_pbr_hints(&MaterialClass::Plasma, AlphaMode::Blend, true, &classic);
    assert_eq!(add_hints.blend_mode, Ue5BlendMode::Additive);
    assert_eq!(add_hints.lumen_policy, LumenSurfacePolicy::EmissiveCard);
}

/// Optional live MCC smoke test: when MCC is installed locally (via `MCC_DIR`
/// or default Steam library), inspects real `.map` headers from Halo 1 through
/// Halo 4 & H2A MP and verifies the `sgat` tag-index sentinel at the decoded
/// `index_header_file_offset + layout.index_magic_offset`. Skips cleanly on CI.
#[test]
fn optional_live_mcc_headers_match_verified_specs() {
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
    let Some(root) = mcc_root.filter(|p| p.is_dir()) else {
        return;
    };

    let probes: &[(&str, EngineProfile, bool)] = &[
        ("halo1/maps/bloodgulch.map", EngineProfile::Halo1Mcc, true),
        ("halo2/h2_maps_win64_dx11/lockout.map", EngineProfile::Halo2Mcc, false),
        ("halo3/maps/guardian.map", EngineProfile::Halo3Mcc, true),
        ("haloreach/maps/20_sword_slayer.map", EngineProfile::HaloReachMcc, true),
        ("halo4/maps/z11_valhalla.map", EngineProfile::Halo4Mcc, true),
        ("groundhog/maps/ca_ascension.map", EngineProfile::Halo2AnniversaryMcc, true),
    ];

    use std::io::{Read, Seek, SeekFrom};
    for &(rel, expected_profile, check_sgat) in probes {
        let path = root.join(rel);
        if !path.is_file() {
            continue;
        }
        let meta = std::fs::metadata(&path).unwrap();
        let mut f = std::fs::File::open(&path).unwrap();
        let mut head = vec![0u8; HEADER_PROBE.min(meta.len() as usize)];
        f.read_exact(&mut head).unwrap();
        let summary = inspect_header(&head, meta.len()).unwrap();
        assert_eq!(summary.profile, expected_profile, "profile mismatch for {rel}");
        assert_eq!(
            summary.header_size,
            expected_profile.header_layout().header_size,
            "header_size mismatch for {rel}"
        );
        if check_sgat {
            let ih_off = summary
                .index_header_file_offset
                .unwrap_or_else(|| panic!("missing index_header_file_offset for {rel}"));
            let magic_off = ih_off + summary.layout.index_magic_offset as u64;
            f.seek(SeekFrom::Start(magic_off)).unwrap();
            let mut magic = [0u8; 4];
            f.read_exact(&mut magic).unwrap();
            assert_eq!(
                &magic, b"sgat",
                "expected b\"sgat\" at {magic_off:#x} (ih={ih_off:#x} + {:#x}) in {rel}",
                summary.layout.index_magic_offset
            );
        }
    }
}

#[test]
fn ir_extracts_physics_lumen_lights_and_animation_clips_and_stays_backwards_compatible() {
    let tmp = TempDir::new("ue5_hints");
    let d = tmp.path();

    write_file(&d.join("bsp/bsp_0.gltf"), b"{}");
    write_file(&d.join("bsp/collision_0.bin"), &[0u8; 32]);
    write_file(&d.join("models/coil.gltf"), b"{}");
    write_file(&d.join("textures/metal.png"), &[0u8; 8]);

    write_json(
        &d.join("bsp/collision_0.json"),
        &json!({
            "layout": "ce_pc_v7",
            "counts": { "surfaces": 120 },
            "scenery_surfaces": { "surfaces": 0 },
            "materials": [{ "game_material": "hard_metal_thick_for" }],
        }),
    );
    write_json(
        &d.join("manifest.json"),
        &json!({
            "source": "halo2_mcc",
            "game": "halo2",
            "map_name": "lockout",
            "scenario": "scenarios\\multi\\lockout\\lockout",
            "map_type": "Multiplayer",
            "units": "meters",
            "world_unit_meters": 3.048,
            "gltf_up_axis": "Y",
            "coordinate_contract": {
                "halo_wu_to_gltf_m": "(x, z, -y) * 3.048",
                "halo_wu_to_ue_cm": "(x, -y, z) * 304.8",
                "yaw_ue_deg": "-degrees(yaw_halo)",
                "halo_wu_to_blam_wu": "identity",
            },
            "bsps": [{
                "tag_path": "scenarios\\multi\\lockout\\lockout",
                "gltf": "bsp/bsp_0.gltf",
                "collision": "bsp/collision_0.json",
                "collision_bin": "bsp/collision_0.bin",
            }],
            "models": [],
        }),
    );
    write_json(
        &d.join("materials.json"),
        &json!({
            "forerunner_metal": {
                "tag_path": "scenarios\\shaders\\forerunner_metal",
                "shader_class": "shad",
                "alpha_mode": "OPAQUE",
                "double_sided": false,
                "base_map": "metal.png",
                "shader": { "shader_class": "shad", "base_map": "metal.png" },
            },
            "single_bump_terrain": {
                "tag_path": "scenarios\\shaders\\single_bump_terrain",
                "shader_class": "shad",
                "alpha_mode": "OPAQUE",
                "double_sided": false,
                "base_map": "metal.png",
                "shader": {
                    "shader_class": "shad",
                    "base_map": "metal.png",
                    "bump": { "map": "metal.png", "scale": 4.0 },
                    "h3_terrain": {
                        "tint": [1.0, 1.0, 1.0],
                        "weightiest": 0,
                        "layers": [
                            { "on": true, "base": "metal.png", "bump": null, "specular": false },
                            { "on": true, "base": "metal.png", "bump": "metal.png", "bump_scale": 4.0, "specular": false }
                        ]
                    }
                }
            }
        }),
    );
    write_json(
        &d.join("placement.json"),
        &json!({
            "player_starts": [{ "pos": [0.0, 0.0, 0.0], "facing": 0.0 }],
            "netgame_flags": [],
            "entries": [
                {
                    "kind": "crate",
                    "tag_class": "bloc",
                    "asset": "objects\\multi\\fusion_coil\\fusion_coil",
                    "model": "models/coil.gltf",
                    "pos": [1.0, 2.0, 3.0],
                    "rot": [std::f64::consts::FRAC_PI_2, 0.0, 0.0],
                    "h2_damage": { "vitality": 40.0 },
                    "h2_physics": { "mass": 25.0 },
                    "lights": [
                        { "offset": [1.0, 0.0, 0.25], "color_rgb": [0.2, 0.8, 1.0], "intensity": 2.0, "radius": 3.0 },
                        { "offset": [0.0, 0.0, 0.5], "color_rgb": [1.0, 1.0, 1.0], "intensity": 0.0, "radius": 1.0 }
                    ],
                },
                {
                    "kind": "machine",
                    "tag_class": "mach",
                    "asset": "scenarios\\objects\\door_big",
                    "skeletal": true,
                    "pos": [5.0, 0.0, 1.0],
                    "h2_door": { "seconds": 2.0 },
                },
                {
                    "kind": "scenery",
                    "tag_class": "ltvl",
                    "asset": "fx\\beacon_glow",
                    "pos": [-2.0, 1.0, 4.0],
                    "color": [1.0, 0.7, 0.3],
                    "intensity": 1.8,
                    "radius": 5.0,
                }
            ]
        }),
    );

    let ir = write_stage_ir(d).unwrap();
    // Explicit per-layer `"bump": null` on weightiest layer 0 must NOT steal layer 1's bump.
    let terrain_mat = &ir.materials["single_bump_terrain"];
    let t_layers = &terrain_mat.classic.terrain.as_ref().unwrap().layers;
    assert!(t_layers[0].bump.is_none(), "weightiest layer with explicit bump=null must stay None");
    assert!(t_layers[1].bump.is_some());
    assert!(!terrain_mat.pbr.supports_per_layer_terrain_normal);

    assert_eq!(ir.physics.breakable_prop_count, 1);
    assert_eq!(ir.physics.rigid_body_prop_count, 1);
    assert_eq!(ir.physics.door_count, 1);
    assert_eq!(
        ir.physics.destructible_assets,
        vec!["objects\\multi\\fusion_coil\\fusion_coil".to_string()]
    );
    // Zero-intensity flare-only light skipped; rotated offset [1,0,0.25] by yaw=pi/2 -> [0,1,0.25]; ltvl matched.
    assert_eq!(ir.lumen_lights.len(), 2);
    assert_eq!(ir.lumen_lights[0].kind, "placed_light");
    assert!((ir.lumen_lights[0].pos_wu[0] - 1.0).abs() < 1e-6);
    assert!((ir.lumen_lights[0].pos_wu[1] - 3.0).abs() < 1e-6);
    assert!((ir.lumen_lights[0].pos_wu[2] - 3.25).abs() < 1e-6);
    assert_eq!(ir.lumen_lights[0].color, [0.2, 0.8, 1.0]);
    assert_eq!(ir.lumen_lights[1].kind, "light_volume");
    assert_eq!(ir.animation_clips.len(), 1);
    assert_eq!(ir.animation_clips[0].motion_kind, "device_door");

    let rep = validate_staging_dir(d);
    assert!(rep.is_ok(true), "{:?}", rep.diagnostics);

    // Backwards compatibility: older v1 stage_ir.json without physics/lumen_lights/animation_clips
    // must still deserialize cleanly.
    let mut raw: serde_json::Value =
        serde_json::from_slice(&std::fs::read(d.join(IR_FILENAME)).unwrap()).unwrap();
    raw.as_object_mut().unwrap().remove("physics");
    raw.as_object_mut().unwrap().remove("lumen_lights");
    raw.as_object_mut().unwrap().remove("animation_clips");
    let legacy_ir: blam_cache::ir::StagedLevelIr = serde_json::from_value(raw).unwrap();
    assert_eq!(legacy_ir.physics.breakable_prop_count, 0);
    assert!(legacy_ir.lumen_lights.is_empty());
    assert!(legacy_ir.animation_clips.is_empty());

    // Validation catches bad lumen_lights.
    let mut bad_ir = ir.clone();
    bad_ir.lumen_lights[0].radius_wu = -1.0;
    let bad_rep = validate_ir(&bad_ir);
    assert!(bad_rep.diagnostics.iter().any(|x| x.code == "LUMEN_LIGHT_INVALID"));
}

#[test]
fn optional_live_h3_valhalla_emits_per_layer_terrain_bumps() {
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
    let Some(map_path) = mcc_root
        .map(|r| r.join("halo3/maps/riverworld.map"))
        .filter(|p| p.is_file())
    else {
        return;
    };
    let tmp = TempDir::new("h3_valhalla_bumps");
    let mut cache = blam_cache::h3::Cache::open(&map_path, None).unwrap();
    blam_cache::h3::stage::stage(&mut cache, tmp.path()).unwrap();
    let ir = blam_cache::ir::from_legacy_staging(tmp.path()).unwrap();
    let multi_bump_terrain = ir.materials.values().any(|m| {
        m.classic.terrain.as_ref().is_some_and(|t| {
            t.layers.iter().filter(|l| l.active && l.bump.is_some()).count() >= 2
                && t.layers.iter().any(|l| l.mean_weight.is_some())
        })
    });
    assert!(
        multi_bump_terrain,
        "expected Halo 3 riverworld.map terrain shader to emit >= 2 per-layer bumps with mean_weight"
    );
    let rep = validate_staging_dir(tmp.path());
    assert!(rep.is_ok(true), "{:?}", rep.diagnostics);
}

#[test]
fn reach_glass_holo_and_animation_node_map_flags_roundtrip_into_ir() {
    use blam_cache::ir::{write_stage_ir, LumenSurfacePolicy, MaterialClass};

    let tmp = TempDir::new("reach_ir_classes");
    let d = tmp.path();
    std::fs::create_dir_all(d.join("textures")).unwrap();
    std::fs::create_dir_all(d.join("bsp")).unwrap();
    write_json(
        &d.join("manifest.json"),
        &json!({
            "source": "reach_mcc",
            "game": "reach",
            "map_name": "20_sword_slayer",
            "map_type": "Multiplayer",
            "units": "meters",
            "world_unit_meters": 3.048,
            "gltf_up_axis": "Y",
            "bsps": [{"tag_path": "levels\\sword", "gltf": "bsp/bsp_0.gltf"}],
            "models": [],
            "animation_graphs": [{
                "tag_path": "objects\\gate\\gate",
                "engine": "halo3",
                "node_count": 3,
                "animation_count": 1,
                "frame_event_count": 2,
                "codecs": [1, 4],
                "has_rigid_node_skin": true,
                "has_per_mesh_node_map": true,
            }],
        }),
    );
    write_json(
        &d.join("materials.json"),
        &json!({
            "swd_glass": {
                "tag_path": "levels\\sword\\shaders\\atrium_glass",
                "shader_class": "schi",
                "alpha_mode": "BLEND",
                "double_sided": true,
                "base_map": "glass.png",
                "shader": {
                    "shader_class": "schi",
                    "shader_flags": 2,
                    "reach_group": "rmgl",
                    "base_map": "glass.png",
                    "reach_glass_holo": {
                        "kind": "glass",
                        "tint": [0.5, 0.7, 0.9, 1.0],
                        "refraction_scale": 0.04,
                        "fresnel_power": 3.0,
                        "scanline_speed": 0.0,
                        "emissive_intensity": 1.0,
                        "overlay_map": "glass_ov.png",
                        "mask_map": "glass_mk.png"
                    }
                }
            },
            "swd_holo": {
                "tag_path": "levels\\sword\\shaders\\floor_holo",
                "shader_class": "schi",
                "alpha_mode": "BLEND",
                "double_sided": true,
                "base_map": "holo.png",
                "shader": {
                    "shader_class": "schi",
                    "shader_flags": 0,
                    "reach_group": "rmhg",
                    "base_map": "holo.png",
                    "reach_glass_holo": {
                        "kind": "hologram",
                        "tint": [0.2, 0.6, 1.0, 1.0],
                        "refraction_scale": 0.0,
                        "fresnel_power": 2.0,
                        "scanline_speed": 1.5,
                        "emissive_intensity": 6.0,
                        "overlay_map": "scanline.png"
                    }
                }
            }
        }),
    );
    write_json(&d.join("placement.json"), &json!({ "entries": [], "player_starts": [], "netgame_flags": [] }));
    let ir = write_stage_ir(d).unwrap();
    let g = &ir.materials["swd_glass"];
    assert_eq!(g.class, MaterialClass::Glass);
    assert_eq!(g.pbr.recommended_master, "/Game/MJOLNIR/CE/M_CE_ReachGlass");
    assert_eq!(g.pbr.lumen_policy, LumenSurfacePolicy::ExcludeFromSurfaceCache);
    let h = &ir.materials["swd_holo"];
    assert_eq!(h.class, MaterialClass::Hologram);
    assert_eq!(h.pbr.lumen_policy, LumenSurfacePolicy::EmissiveCard);
    assert_eq!(ir.animation_node_maps.len(), 1);
    assert!(ir.animation_node_maps[0].has_rigid_node_skin);
    assert!(ir.animation_node_maps[0].has_per_mesh_node_map);
}
