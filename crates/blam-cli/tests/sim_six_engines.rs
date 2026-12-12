//! End-to-end integration tests for `mjolnir sim load-staging` across all 6 MCC
//! engines (`halo1_mcc`, `halo2_mcc`, `halo3_mcc`, `haloreach_mcc`, `halo4_mcc`,
//! `halo2a_mcc`) plus `halo1_classic`.
//!
//! Exercises multi-BSP & 16-bit packed/split `collision_*.bin` loading,
//! staged `lifts`, `trigger_volumes` (`is_kill` / `is_safe`), `soft_ceilings`,
//! destructible `physics_props` / `crates` (`bloc` / `h2_physics` / `h2_damage`),
//! moving `machines` (`h2_motion` / `h2_door`), `ai_squads`, and bit-identical
//! 60 Hz SHA-256 `--verify-determinism`.

use std::path::{Path, PathBuf};
use std::process::Command;

use blam_cache::ir::{self, AiSquadSummaryIr, EngineProfile};
use blam_sbsp::{ce, pack16};
use serde_json::{json, Value};

fn mjolnir_bin() -> &'static str {
    env!("CARGO_BIN_EXE_mjolnir")
}

/// Builds a valid `ce_pc_v7` collision BSP with one floor quad at `z = z_level`
/// spanning `[x0, x1] x [y0, y1]` with `+Z` normal.
fn build_quad_ce_collision(x0: f32, x1: f32, y0: f32, y1: f32, z_level: f32) -> ce::Collision {
    let mut col = ce::Collision::default();
    col.planes.push(ce::Plane {
        n: [0.0, 0.0, 1.0],
        d: z_level,
    });
    col.surfaces.push(ce::Surface {
        plane: 0,
        first_edge: 0,
        flags: 0,
        breakable: -1,
        material: 0,
    });
    for (start, end, fwd, rev) in [(0, 1, 1, 3), (1, 2, 2, 0), (2, 3, 3, 1), (3, 0, 0, 2)] {
        col.edges.push(ce::Edge {
            start,
            end,
            forward: fwd,
            reverse: rev,
            left: 0,
            right: -1,
        });
    }
    for (x, y, z, fe) in [
        (x0, y0, z_level, 0),
        (x1, y0, z_level, 1),
        (x1, y1, z_level, 2),
        (x0, y1, z_level, 3),
    ] {
        col.vertices.push(ce::Vertex {
            point: [x, y, z],
            first_edge: fe,
        });
    }
    col
}

fn encode_ce_bin(c: &ce::Collision) -> Vec<u8> {
    let mut bin = Vec::new();
    let push_u32 = |b: &mut Vec<u8>, v: u32| b.extend_from_slice(&v.to_le_bytes());
    let push_i32 = |b: &mut Vec<u8>, v: i32| b.extend_from_slice(&v.to_le_bytes());
    let push_i16 = |b: &mut Vec<u8>, v: i16| b.extend_from_slice(&v.to_le_bytes());
    let push_f32 = |b: &mut Vec<u8>, v: f32| b.extend_from_slice(&v.to_le_bytes());

    push_u32(&mut bin, c.bsp3d_nodes.len() as u32);
    for n in &c.bsp3d_nodes {
        push_i32(&mut bin, n.plane);
        push_i32(&mut bin, n.back);
        push_i32(&mut bin, n.front);
    }
    push_u32(&mut bin, c.planes.len() as u32);
    for p in &c.planes {
        push_f32(&mut bin, p.n[0]);
        push_f32(&mut bin, p.n[1]);
        push_f32(&mut bin, p.n[2]);
        push_f32(&mut bin, p.d);
    }
    push_u32(&mut bin, c.leaves.len() as u32);
    for l in &c.leaves {
        bin.extend_from_slice(&l.flags.to_le_bytes());
        push_i16(&mut bin, l.reference_count);
        push_i32(&mut bin, l.first_reference);
    }
    push_u32(&mut bin, c.bsp2d_references.len() as u32);
    for r in &c.bsp2d_references {
        push_i32(&mut bin, r.plane);
        push_i32(&mut bin, r.node);
    }
    push_u32(&mut bin, c.bsp2d_nodes.len() as u32);
    for n in &c.bsp2d_nodes {
        push_f32(&mut bin, n.plane[0]);
        push_f32(&mut bin, n.plane[1]);
        push_f32(&mut bin, n.plane[2]);
        push_i32(&mut bin, n.left);
        push_i32(&mut bin, n.right);
    }
    push_u32(&mut bin, c.surfaces.len() as u32);
    for s in &c.surfaces {
        push_i32(&mut bin, s.plane);
        push_i32(&mut bin, s.first_edge);
        bin.push(s.flags);
        bin.push(s.breakable as u8);
        push_i16(&mut bin, s.material);
    }
    push_u32(&mut bin, c.edges.len() as u32);
    for e in &c.edges {
        push_i32(&mut bin, e.start);
        push_i32(&mut bin, e.end);
        push_i32(&mut bin, e.forward);
        push_i32(&mut bin, e.reverse);
        push_i32(&mut bin, e.left);
        push_i32(&mut bin, e.right);
    }
    push_u32(&mut bin, c.vertices.len() as u32);
    for v in &c.vertices {
        push_f32(&mut bin, v.point[0]);
        push_f32(&mut bin, v.point[1]);
        push_f32(&mut bin, v.point[2]);
        push_i32(&mut bin, v.first_edge);
    }
    bin
}

fn encode_pack16_bin(c: &ce::Collision) -> Vec<u8> {
    let packed = pack16::pack(c, &|m: i16| m).expect("pack16 collision");
    let mut bin = Vec::new();
    let push_table = |b: &mut Vec<u8>, data: &[u8], stride: usize| {
        let count = (data.len() / stride) as u32;
        b.extend_from_slice(&count.to_le_bytes());
        b.extend_from_slice(data);
    };
    push_table(&mut bin, &packed.bsp3d_nodes, 8);
    push_table(&mut bin, &packed.planes, 16);
    push_table(&mut bin, &packed.leaves, 8);
    push_table(&mut bin, &packed.bsp2d_references, 4);
    push_table(&mut bin, &packed.bsp2d_nodes, 16);
    push_table(&mut bin, &packed.surfaces, 14);
    push_table(&mut bin, &packed.edges, 12);
    push_table(&mut bin, &packed.vertices, 16);
    bin
}

fn write_collision_json(
    path: &Path,
    bin_rel: &str,
    layout: &str,
    min: [f32; 3],
    max: [f32; 3],
) {
    std::fs::write(
        path,
        serde_json::to_vec_pretty(&json!({
            "layout": layout,
            "bin": bin_rel,
            "coordinate_space": "halo_wu",
            "world_bounds": {"min": min, "max": max},
            "materials": [{
                "index": 0,
                "shader_class": "shad",
                "shader_path": "ground",
                "game_material": "tough_terrain_grass"
            }]
        }))
        .unwrap(),
    )
    .unwrap();
}

struct EngineFixtureSpec {
    profile: EngineProfile,
    game_slug: &'static str,
    map_type: &'static str,
    use_pack16_second_bsp: bool,
    with_sidecar_ir: bool,
}

fn write_engine_fixture(dir: &Path, spec: &EngineFixtureSpec) {
    let _ = std::fs::remove_dir_all(dir);
    std::fs::create_dir_all(dir.join("bsp")).unwrap();

    let c0 = build_quad_ce_collision(-60.0, 60.0, -60.0, 60.0, 0.0);
    std::fs::write(dir.join("bsp/collision_0.bin"), encode_ce_bin(&c0)).unwrap();
    write_collision_json(
        &dir.join("bsp/collision_0.json"),
        "bsp/collision_0.bin",
        "ce_pc_v7",
        [-60.0, -60.0, -5.0],
        [60.0, 60.0, 40.0],
    );

    let c1 = build_quad_ce_collision(60.0, 140.0, -40.0, 40.0, 2.0);
    if spec.use_pack16_second_bsp {
        std::fs::write(dir.join("bsp/collision_1.bin"), encode_pack16_bin(&c1)).unwrap();
        write_collision_json(
            &dir.join("bsp/collision_1.json"),
            "bsp/collision_1.bin",
            "meteorite_16bit",
            [60.0, -40.0, -5.0],
            [140.0, 40.0, 40.0],
        );
    } else {
        std::fs::write(dir.join("bsp/collision_1.bin"), encode_ce_bin(&c1)).unwrap();
        write_collision_json(
            &dir.join("bsp/collision_1.json"),
            "bsp/collision_1.bin",
            "ce_pc_v7",
            [60.0, -40.0, -5.0],
            [140.0, 40.0, 40.0],
        );
    }

    let source = spec.profile.source_slug();
    std::fs::write(
        dir.join("manifest.json"),
        serde_json::to_vec_pretty(&json!({
            "source": source,
            "game": spec.game_slug,
            "map_name": format!("parity_{}", spec.game_slug),
            "map_type": spec.map_type,
            "bsps": [
                {
                    "index": 0,
                    "tag_path": "levels\\test\\bsp_0",
                    "gltf": "bsp/bsp_0.gltf",
                    "collision": "bsp/collision_0.json",
                    "collision_bin": "bsp/collision_0.bin",
                    "world_bounds": {"min": [-60.0, -60.0, -5.0], "max": [60.0, 60.0, 40.0]}
                },
                {
                    "index": 1,
                    "tag_path": "levels\\test\\bsp_1",
                    "gltf": "bsp/bsp_1.gltf",
                    "collision": "bsp/collision_1.json",
                    "collision_bin": "bsp/collision_1.bin",
                    "split_required_16bit": spec.use_pack16_second_bsp,
                    "world_bounds": {"min": [60.0, -40.0, -5.0], "max": [140.0, 40.0, 40.0]}
                }
            ]
        }))
        .unwrap(),
    )
    .unwrap();

    std::fs::write(
        dir.join("placement.json"),
        serde_json::to_vec_pretty(&json!({
            "units": "halo_wu",
            "player_starts": [
                {"pos": [0.0, 0.0, 0.2], "facing": 0.0, "team": 0},
                {"pos": [80.0, 0.0, 2.2], "facing": 1.57, "team": 1}
            ],
            "entries": [
                {
                    "kind": "vehicle",
                    "asset": "objects\\vehicles\\warthog\\warthog",
                    "tag_class": "vehi",
                    "vehicle_type": "human_jeep",
                    "pos": [12.0, 0.0, 1.5],
                    "rot": [0.0, 0.0, 0.0],
                    "team": 0
                },
                {
                    "kind": "crate",
                    "asset": "objects\\crates\\fusion_coil\\fusion_coil",
                    "tag_class": "bloc",
                    "pos": [6.0, 10.0, 1.0],
                    "rot": [0.0, 0.0, 0.0],
                    "h2_physics": {"mass": 25.0, "motion": 2, "bodies": 1, "constraints": 0},
                    "h2_damage": {"vitality": 15.0, "responses": []}
                },
                {
                    "kind": "machine",
                    "asset": "levels\\test\\radar_dish",
                    "tag_class": "mach",
                    "pos": [-15.0, 5.0, 3.0],
                    "rot": [0.0, 0.0, 0.0],
                    "h2_motion": {
                        "period": 4.0,
                        "axis": [0.0, 0.0, 1.0],
                        "keys": [[0.0, 0.0], [4.0, 360.0]]
                    }
                },
                {
                    "kind": "machine",
                    "asset": "levels\\test\\auto_door",
                    "tag_class": "mach",
                    "pos": [1.5, 0.0, 0.5],
                    "rot": [0.0, 0.0, 0.0],
                    "h2_door": {
                        "frames": 30,
                        "seconds": 0.5,
                        "machine": {"type": 0, "flags": 0, "door_open_time": 0.5, "automatic_radius": 6.0}
                    }
                }
            ],
            "lifts": [
                {
                    "asset": "objects\\grav_lift",
                    "tag_class": "bloc",
                    "pos": [6.0, 10.0, 0.0],
                    "rot": [0.0, 0.0, 0.0],
                    "scale": 1.0,
                    "phantoms": [
                        {
                            "shape": {
                                "pill": [[0.0, 0.0, 0.0], [0.0, 0.0, 6.0]],
                                "radius": 2.5,
                                "bounds": [[0.0, 0.0, 3.0], 5.5]
                            },
                            "marker": "lift_push",
                            "origin": [0.0, 0.0, 0.0],
                            "forward": [0.0, 0.0, 1.0],
                            "center": [0.0, 0.0],
                            "axis": [4.0, 2.0],
                            "direction": [24.0, 12.0],
                            "negates_gravity": true
                        }
                    ]
                }
            ],
            "trigger_volumes": [
                {
                    "name": "safe_arena",
                    "position": [-20.0, -20.0, -2.0],
                    "forward": [1.0, 0.0, 0.0],
                    "up": [0.0, 0.0, 1.0],
                    "extents": [40.0, 40.0, 20.0],
                    "is_kill": false,
                    "is_safe": true
                },
                {
                    "name": "abyss_kill",
                    "position": [-50.0, -50.0, -40.0],
                    "forward": [1.0, 0.0, 0.0],
                    "up": [0.0, 0.0, 1.0],
                    "extents": [100.0, 100.0, 10.0],
                    "is_kill": true,
                    "is_safe": false
                }
            ],
            "soft_ceilings": [
                {
                    "name": "sky_cap",
                    "kind": "soft_ceiling",
                    "plane_count": 1,
                    "planes": [[0.0, 0.0, -1.0, -30.0]]
                },
                {
                    "name": "out_of_bounds_kill",
                    "kind": "soft_kill",
                    "plane_count": 1,
                    "planes": [[1.0, 0.0, 0.0, -55.0]]
                }
            ],
            "ai_squads": [
                {
                    "name": "cov_vanguard",
                    "cell_count": 2,
                    "initial_count": 3,
                    "zone": "center_arena",
                    "team": 1,
                    "pos": [4.0, -6.0, 0.5]
                }
            ]
        }))
        .unwrap(),
    )
    .unwrap();

    if spec.with_sidecar_ir {
        let mut ir_doc = ir::from_legacy_staging(dir).expect("synthesize IR");
        ir_doc.ai_squads = vec![AiSquadSummaryIr {
            name: "cov_vanguard".to_string(),
            cell_count: 2,
            initial_count: 3,
            zone: Some("center_arena".to_string()),
            squad_group: None,
            character: None,
            team: 1,
            spawn_point_count: 1,
        }];
        std::fs::write(
            dir.join(ir::IR_FILENAME),
            serde_json::to_string_pretty(&ir_doc).unwrap() + "\n",
        )
        .unwrap();
    }
}

fn run_load_staging_json(dir: &Path, ticks: u32, seed: u32) -> Value {
    let output = Command::new(mjolnir_bin())
        .args([
            "sim",
            "load-staging",
            dir.to_str().unwrap(),
            "--ticks",
            &ticks.to_string(),
            "--seed",
            &seed.to_string(),
            "--spawn-players",
            "2",
            "--verify-determinism",
            "--json",
        ])
        .output()
        .expect("spawn mjolnir sim load-staging");
    assert!(
        output.status.success(),
        "mjolnir sim load-staging failed ({:?}): stderr={}",
        output.status.code(),
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).expect("parse SimStagingReport JSON")
}

#[test]
fn six_mcc_engines_and_classic_pass_load_staging_and_verify_determinism() {
    let specs = [
        EngineFixtureSpec {
            profile: EngineProfile::Halo1Classic,
            game_slug: "halo1_classic",
            map_type: "Multiplayer",
            use_pack16_second_bsp: false,
            with_sidecar_ir: false,
        },
        EngineFixtureSpec {
            profile: EngineProfile::Halo1Mcc,
            game_slug: "halo1",
            map_type: "Multiplayer",
            use_pack16_second_bsp: false,
            with_sidecar_ir: true,
        },
        EngineFixtureSpec {
            profile: EngineProfile::Halo2Mcc,
            game_slug: "halo2",
            map_type: "Multiplayer",
            use_pack16_second_bsp: true,
            with_sidecar_ir: true,
        },
        EngineFixtureSpec {
            profile: EngineProfile::Halo3Mcc,
            game_slug: "halo3",
            map_type: "Campaign",
            use_pack16_second_bsp: false,
            with_sidecar_ir: true,
        },
        EngineFixtureSpec {
            profile: EngineProfile::HaloReachMcc,
            game_slug: "haloreach",
            map_type: "Multiplayer",
            use_pack16_second_bsp: true,
            with_sidecar_ir: true,
        },
        EngineFixtureSpec {
            profile: EngineProfile::Halo4Mcc,
            game_slug: "halo4",
            map_type: "Multiplayer",
            use_pack16_second_bsp: false,
            with_sidecar_ir: true,
        },
        EngineFixtureSpec {
            profile: EngineProfile::Halo2AnniversaryMcc,
            game_slug: "halo2a",
            map_type: "Multiplayer",
            use_pack16_second_bsp: true,
            with_sidecar_ir: true,
        },
    ];

    let base_dir: PathBuf =
        std::env::temp_dir().join(format!("mjolnir_sim_six_engines_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base_dir);

    for spec in &specs {
        let dir = base_dir.join(spec.profile.source_slug());
        write_engine_fixture(&dir, spec);

        let r1 = run_load_staging_json(&dir, 60, 0xC0DE_1170);
        let r2 = run_load_staging_json(&dir, 60, 0xC0DE_1170);

        assert_eq!(r1["engine_profile"], spec.profile.source_slug());
        assert_eq!(r1["determinism_verified"], true);
        assert_eq!(r1["ticks_executed"], 60);
        assert_eq!(r1["tick_rate_hz"], 60);
        assert_eq!(r1["collision_bsp_files"], 2);
        assert_eq!(r1["collision_surfaces"], 2);
        assert_eq!(r1["collision_triangles"], 4);
        assert_eq!(
            r1["split_16bit_bsps"],
            if spec.use_pack16_second_bsp { 1 } else { 0 }
        );
        assert_eq!(r1["total_player_starts"], 2);
        assert_eq!(r1["grounded_player_starts"], 2);
        assert_eq!(r1["spawned_players"], 2);
        assert_eq!(r1["lifts_loaded"], 1);
        assert_eq!(r1["trigger_volumes_total"], 3); // map_world_bounds + safe_arena + abyss_kill
        assert_eq!(r1["kill_volumes_count"], 1);
        assert_eq!(r1["safe_volumes_count"], 1);
        assert_eq!(r1["soft_ceilings_count"], 2);
        assert_eq!(r1["physics_props_count"], 1);
        assert_eq!(r1["destructible_props_count"], 1);
        assert_eq!(r1["moving_machines_count"], 2);
        assert_eq!(r1["ai_squads_count"], 1);
        assert_eq!(r1["ai_squad_initial_units"], 3);
        assert_eq!(r1["ai_actors_spawned"], 3);
        assert!(r1["engine_capabilities"].is_object());
        assert_eq!(
            r1["state_digest_sha256"], r2["state_digest_sha256"],
            "digest mismatch across repeated runs for {}",
            spec.profile.source_slug()
        );

        let r_short = run_load_staging_json(&dir, 15, 0xC0DE_1170);
        assert_ne!(
            r1["state_digest_sha256"], r_short["state_digest_sha256"],
            "distinct tick count must yield distinct digest for {}",
            spec.profile.source_slug()
        );
    }

    let _ = std::fs::remove_dir_all(&base_dir);
}
