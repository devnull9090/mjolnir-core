//! Wave 3 Track D (G7.2): end-to-end integration tests for `mjolnir sim sync-bridge`.

use std::path::{Path, PathBuf};
use std::process::Command;

use blam_sbsp::ce;
use blam_sim::bridge::live_sync::{LiveWorldSnapshot, SyncCommand};
use serde_json::{json, Value};

fn mjolnir_bin() -> &'static str {
    env!("CARGO_BIN_EXE_mjolnir")
}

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

fn write_minimal_staging(dir: &Path) {
    let _ = std::fs::remove_dir_all(dir);
    std::fs::create_dir_all(dir.join("bsp")).unwrap();

    let col = build_quad_ce_collision(-50.0, 50.0, -50.0, 50.0, 0.0);
    std::fs::write(dir.join("bsp/collision_0.bin"), encode_ce_bin(&col)).unwrap();
    std::fs::write(
        dir.join("bsp/collision_0.json"),
        serde_json::to_vec_pretty(&json!({
            "layout": "ce_pc_v7",
            "bin": "bsp/collision_0.bin",
            "coordinate_space": "halo_wu",
            "world_bounds": {"min": [-50.0, -50.0, -5.0], "max": [50.0, 50.0, 40.0]},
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

    std::fs::write(
        dir.join("manifest.json"),
        serde_json::to_vec_pretty(&json!({
            "source": "halo1_mcc",
            "game": "h1_mcc",
            "map_name": "sync_test_arena",
            "map_type": "multiplayer",
            "bsps": [{
                "index": 0,
                "tag_path": "levels\\test\\bsp_0",
                "gltf": "bsp/bsp_0.gltf",
                "collision": "bsp/collision_0.json",
                "collision_bin": "bsp/collision_0.bin",
                "world_bounds": {"min": [-50.0, -50.0, -5.0], "max": [50.0, 50.0, 40.0]}
            }]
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
                {"pos": [10.0, 4.0, 0.2], "facing": 1.57, "team": 1}
            ],
            "entries": [
                {
                    "kind": "vehicle",
                    "asset": "objects\\vehicles\\warthog\\warthog",
                    "tag_class": "vehi",
                    "vehicle_type": "human_jeep",
                    "pos": [8.0, 0.0, 1.0],
                    "rot": [0.0, 0.0, 0.0],
                    "team": 0
                },
                {
                    "kind": "machine",
                    "asset": "levels\\test\\auto_door",
                    "tag_class": "mach",
                    "pos": [2.0, -4.0, 0.5],
                    "rot": [0.0, 0.0, 0.0],
                    "h2_door": {
                        "frames": 30,
                        "seconds": 0.5,
                        "machine": {"type": 0, "flags": 0, "door_open_time": 0.5, "automatic_radius": 6.0}
                    }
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
                }
            ]
        }))
        .unwrap(),
    )
    .unwrap();
}

struct TempWorkspace {
    dir: PathBuf,
}

impl TempWorkspace {
    fn new(label: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "mjolnir_wave3_live_sync_{}_{}",
            label,
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Self { dir }
    }
}

impl Drop for TempWorkspace {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn sync_bridge_export_compare_and_apply_drift() {
    let ws = TempWorkspace::new("export_and_drift");
    let stage_dir = ws.dir.join("stage");
    write_minimal_staging(&stage_dir);

    let snap_out = ws.dir.join("sim_snapshot.json");
    let out = Command::new(mjolnir_bin())
        .args([
            "sim",
            "sync-bridge",
            stage_dir.to_str().unwrap(),
            "--ticks",
            "10",
            "--snapshot-out",
            snap_out.to_str().unwrap(),
            "--json",
        ])
        .output()
        .expect("run mjolnir sim sync-bridge export");
    assert!(
        out.status.success(),
        "sync-bridge failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );

    let report: Value = serde_json::from_slice(&out.stdout).expect("parse export JSON report");
    assert_eq!(report["bridge_status"], "export_only");
    assert_eq!(report["ticks_executed"], 10);
    assert_eq!(report["parity"]["within_tolerance"], true);

    let mut snap: LiveWorldSnapshot =
        serde_json::from_slice(&std::fs::read(&snap_out).unwrap()).expect("read snapshot_out");
    assert!(snap.actors.len() >= 2, "expected spawned players/vehicles");
    assert!(!snap.machines.is_empty(), "expected staged machine");
    assert!(!snap.triggers.is_empty(), "expected staged trigger volume");

    // Inject both actor pose drift and machine position drift.
    snap.actors[0].position_wu[0] += 1.5;
    snap.machines[0].device_position = 0.75;
    let snap_in = ws.dir.join("live_drifted.json");
    std::fs::write(&snap_in, serde_json::to_vec_pretty(&snap).unwrap()).unwrap();

    let drift_out = Command::new(mjolnir_bin())
        .args([
            "sim",
            "sync-bridge",
            stage_dir.to_str().unwrap(),
            "--ticks",
            "10",
            "--snapshot-in",
            snap_in.to_str().unwrap(),
            "--tolerance-wu",
            "0.05",
            "--json",
        ])
        .output()
        .expect("run mjolnir sim sync-bridge snapshot-in");
    assert!(
        drift_out.status.success(),
        "sync-bridge snapshot-in failed: {}",
        String::from_utf8_lossy(&drift_out.stderr)
    );

    let drift_report: Value = serde_json::from_slice(&drift_out.stdout).unwrap();
    assert_eq!(drift_report["bridge_status"], "snapshot_in");
    assert_eq!(drift_report["parity"]["within_tolerance"], false);
    assert!(!drift_report["parity"]["drifts"].as_array().unwrap().is_empty());

    let commands: Vec<SyncCommand> =
        serde_json::from_value(drift_report["commands"].clone()).expect("parse SyncCommands");
    assert!(
        commands
            .iter()
            .any(|c| matches!(c, SyncCommand::SetActorPose { .. })),
        "expected SetActorPose command, got {commands:?}"
    );
    assert!(
        commands
            .iter()
            .any(|c| matches!(c, SyncCommand::SetMachinePosition { .. })),
        "expected SetMachinePosition command, got {commands:?}"
    );
}

#[test]
fn sync_bridge_bridge_dir_non_stalling_and_response() {
    let ws = TempWorkspace::new("bridge_dir");
    let stage_dir = ws.dir.join("stage");
    write_minimal_staging(&stage_dir);

    let bridge_dir = ws.dir.join("bridge");
    let no_resp = Command::new(mjolnir_bin())
        .args([
            "sim",
            "sync-bridge",
            stage_dir.to_str().unwrap(),
            "--ticks",
            "5",
            "--bridge-dir",
            bridge_dir.to_str().unwrap(),
            "--json",
        ])
        .output()
        .expect("run sync-bridge with empty bridge dir");
    assert!(
        no_resp.status.success(),
        "sync-bridge empty bridge_dir failed: {}",
        String::from_utf8_lossy(&no_resp.stderr)
    );
    let no_resp_json: Value = serde_json::from_slice(&no_resp.stdout).unwrap();
    assert_eq!(no_resp_json["bridge_status"], "bridge_no_response");
    assert!(bridge_dir.join("req_1.json").is_file());

    // Pre-seed `res_1.json` in mjolnir-bridge envelope format `{ "id": "1", "ok": true, "result": ... }`
    let mut live_snap: LiveWorldSnapshot =
        serde_json::from_value(no_resp_json["sim_snapshot"].clone()).unwrap();
    live_snap.actors[0].position_wu[1] -= 2.0;
    std::fs::write(
        bridge_dir.join("res_1.json"),
        serde_json::to_vec_pretty(&json!({
            "id": "1",
            "ok": true,
            "result": live_snap
        }))
        .unwrap(),
    )
    .unwrap();

    let with_resp = Command::new(mjolnir_bin())
        .args([
            "sim",
            "sync-bridge",
            stage_dir.to_str().unwrap(),
            "--ticks",
            "5",
            "--bridge-dir",
            bridge_dir.to_str().unwrap(),
            "--json",
        ])
        .output()
        .expect("run sync-bridge with seeded res_1.json");
    assert!(
        with_resp.status.success(),
        "sync-bridge seeded response failed: {}",
        String::from_utf8_lossy(&with_resp.stderr)
    );
    let with_resp_json: Value = serde_json::from_slice(&with_resp.stdout).unwrap();
    assert_eq!(with_resp_json["bridge_status"], "bridge_response");
    assert_eq!(with_resp_json["parity"]["within_tolerance"], false);
}
