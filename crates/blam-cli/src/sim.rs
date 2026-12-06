//! `mjolnir sim` — load a staged Halo scenario (`stage_ir.json`, `placement.json`,
//! and `bsp/collision_*.bin`) into `blam-sim::SimulationWorld` for deterministic
//! headless 60 Hz verification, BVH spawn grounding checks, and state-digest
//! parity testing.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use blam_cache::ir::{self, StagedLevelIr, IR_FILENAME};
use blam_sbsp::{ce, unpack16};
use blam_sim::geometry::{CollisionTriangle, CollisionWorld, TriggerVolume};
use blam_sim::physics::VehiclePhysicsType;
use blam_sim::sandbox::{LivePhysicsState, PhysicsMode};
use blam_sim::sim_core::{RecordingHost, SimObject, SimulationWorld, SIM_TICK_RATE_HZ};
use blam_sim::survival::GameOptionsMode;
use blam_sim::world::ObjectClass;
use clap::{Args, Subcommand};
use serde::Serialize;
use serde_json::Value;
use sha2::{Digest, Sha256};

/// Maximum ticks accepted by a single CLI run (10 minutes at 60 Hz).
pub const MAX_SIM_TICKS: u32 = 36_000;

/// Maximum BSP collision files probed in a staging directory (`collision_0..63`).
const MAX_COLLISION_BSPS: usize = 64;

/// Maximum collision triangles ingested into the static BVH to protect against malformed `.bin`s.
const MAX_COLLISION_TRIANGLES: usize = 500_000;

/// Maximum local players supported by CU4's `"players"` datum table.
const MAX_PLAYERS: usize = 16;

/// Default deterministic LCG seed for headless scenario verification.
pub const DEFAULT_SEED: u32 = 0xC0DE_1170;

#[derive(Args)]
pub struct SimArgs {
    #[command(subcommand)]
    pub command: SimCommand,
}

#[derive(Subcommand)]
pub enum SimCommand {
    /// Load a staged map directory into `blam-sim::SimulationWorld`, step `N`
    /// deterministic 60 Hz ticks, and report collision, entity, and digest telemetry.
    LoadStaging {
        /// Path to a staged map directory (H1 Classic `halo2ue`, H1 MCC, H2 MCC, or H3 MCC).
        dir: PathBuf,
        /// Number of 60 Hz simulation ticks to execute (default: 60 = 1.0 s).
        #[arg(long, default_value_t = 60)]
        ticks: u32,
        /// Deterministic LCG seed for `SimulationWorld`.
        #[arg(long, default_value_t = DEFAULT_SEED)]
        seed: u32,
        /// Number of player bipeds to spawn at scenario `player_starts` (0..=16).
        #[arg(long, default_value_t = 4)]
        spawn_players: usize,
        /// Run a second independent simulation with identical inputs and fail if
        /// the final SHA-256 state digests diverge.
        #[arg(long)]
        verify_determinism: bool,
        /// Emit the full telemetry report as JSON.
        #[arg(long)]
        json: bool,
    },
}

#[derive(Debug, Clone, Copy)]
pub struct LoadConfig {
    pub ticks: u32,
    pub seed: u32,
    pub spawn_players: usize,
}

impl Default for LoadConfig {
    fn default() -> Self {
        Self {
            ticks: 60,
            seed: DEFAULT_SEED,
            spawn_players: 4,
        }
    }
}

/// Telemetry returned by [`load_and_simulate`].
#[derive(Debug, Clone, Serialize)]
pub struct SimStagingReport {
    pub map_name: String,
    pub engine_profile: String,
    pub ir_from_sidecar: bool,
    pub seed: u32,
    pub tick_rate_hz: u32,
    pub ticks_executed: u32,
    pub collision_bsp_files: usize,
    pub collision_surfaces: usize,
    pub collision_triangles: usize,
    pub world_bounds: Option<[f32; 6]>,
    pub total_player_starts: usize,
    pub grounded_player_starts: usize,
    pub spawned_players: usize,
    pub spawned_objects_total: usize,
    pub spawned_by_class: BTreeMap<String, usize>,
    pub skipped_capacity: usize,
    pub skipped_invalid_transform: usize,
    pub objects_inside_world_bounds: usize,
    pub host_ticks_seen: usize,
    pub host_object_syncs: usize,
    pub host_observer_snapshots: usize,
    pub host_flushes: usize,
    pub state_digest_sha256: String,
    pub determinism_verified: bool,
}

pub fn run(args: SimArgs) -> Result<()> {
    match args.command {
        SimCommand::LoadStaging {
            dir,
            ticks,
            seed,
            spawn_players,
            verify_determinism,
            json,
        } => {
            if ticks > MAX_SIM_TICKS {
                bail!("--ticks {ticks} exceeds limit {MAX_SIM_TICKS}");
            }
            if spawn_players > MAX_PLAYERS {
                bail!("--spawn-players {spawn_players} exceeds CU4 max {MAX_PLAYERS}");
            }
            let cfg = LoadConfig {
                ticks,
                seed,
                spawn_players,
            };
            let mut report = load_and_simulate(&dir, cfg)?;
            if verify_determinism {
                let second = load_and_simulate(&dir, cfg)?;
                if report.state_digest_sha256 != second.state_digest_sha256 {
                    bail!(
                        "nondeterministic simulation digest: run1={} vs run2={}",
                        report.state_digest_sha256,
                        second.state_digest_sha256
                    );
                }
                report.determinism_verified = true;
            }
            if json {
                println!("{}", serde_json::to_string_pretty(&report)?);
                return Ok(());
            }
            println!("{}", dir.display());
            println!(
                "  map / profile {} ({}, ir={})",
                report.map_name,
                report.engine_profile,
                if report.ir_from_sidecar {
                    "stage_ir.json"
                } else {
                    "synthesized"
                }
            );
            println!(
                "  collision     {} BSP(s), {} surface(s), {} BVH triangle(s)",
                report.collision_bsp_files, report.collision_surfaces, report.collision_triangles
            );
            if let Some(b) = report.world_bounds {
                println!(
                    "  world bounds  [{:.2}, {:.2}] x [{:.2}, {:.2}] x [{:.2}, {:.2}] wu",
                    b[0], b[1], b[2], b[3], b[4], b[5]
                );
            }
            println!(
                "  spawns        {} / {} grounded via BVH raycast; {} player(s) spawned",
                report.grounded_player_starts, report.total_player_starts, report.spawned_players
            );
            let cls: Vec<String> = report
                .spawned_by_class
                .iter()
                .map(|(k, v)| format!("{k}={v}"))
                .collect();
            println!(
                "  objects       {} live ({}; skipped_cap={}, skipped_invalid={}, in_bounds={})",
                report.spawned_objects_total,
                cls.join(", "),
                report.skipped_capacity,
                report.skipped_invalid_transform,
                report.objects_inside_world_bounds
            );
            println!(
                "  simulation    {} ticks @ {} Hz (seed {:#010x}), Host[29] syncs={}, Host[21] observers={}",
                report.ticks_executed,
                report.tick_rate_hz,
                report.seed,
                report.host_object_syncs,
                report.host_observer_snapshots
            );
            println!(
                "  state sha256  {}{}",
                report.state_digest_sha256,
                if report.determinism_verified {
                    " (determinism verified)"
                } else {
                    ""
                }
            );
            Ok(())
        }
    }
}

/// Deterministic 32-bit FNV-1a tag handle hash derived from a tag path string.
fn hash_tag_handle(path: &str) -> u32 {
    let mut h: u32 = 0x811C_9DC5;
    for &b in path.as_bytes() {
        h ^= u32::from(b.to_ascii_lowercase());
        h = h.wrapping_mul(0x0100_0193);
    }
    if h == 0 || h == u32::MAX {
        1
    } else {
        h
    }
}

fn canonical_f32_bits(v: f32) -> u32 {
    if v.is_nan() {
        f32::NAN.to_bits()
    } else if v == 0.0 {
        0.0f32.to_bits()
    } else {
        v.to_bits()
    }
}

fn json_vec3(v: Option<&Value>) -> Option<[f32; 3]> {
    let arr = v?.as_array()?;
    if arr.len() < 3 {
        return None;
    }
    let out = [
        arr[0].as_f64()? as f32,
        arr[1].as_f64()? as f32,
        arr[2].as_f64()? as f32,
    ];
    out.iter().all(|c| c.is_finite()).then_some(out)
}

fn yaw_to_forward(yaw_rad: f32) -> [f32; 3] {
    if !yaw_rad.is_finite() {
        return [1.0, 0.0, 0.0];
    }
    [yaw_rad.cos(), yaw_rad.sin(), 0.0]
}

fn match_vehicle_key(key: &str) -> Option<VehiclePhysicsType> {
    if key.contains("scorpion") || key.contains("tank") || key.contains("wraith") {
        Some(VehiclePhysicsType::HumanTank)
    } else if key.contains("banshee") || key.contains("fighter") {
        Some(VehiclePhysicsType::AlienFighter)
    } else if key.contains("scout")
        || key.contains("ghost")
        || key.contains("spectre")
        || key.contains("prowler")
    {
        Some(VehiclePhysicsType::AlienScout)
    } else if key.contains("plane") || key.contains("pelican") || key.contains("longsword") {
        Some(VehiclePhysicsType::HumanPlane)
    } else if key.contains("boat") {
        Some(VehiclePhysicsType::Boat)
    } else if key.contains("revenant") {
        Some(VehiclePhysicsType::Revenant)
    } else if key.contains("chopper") {
        Some(VehiclePhysicsType::Chopper)
    } else if key.contains("hornet") || key.contains("falcon") || key.contains("vtol") {
        Some(VehiclePhysicsType::Vtol)
    } else if key.contains("turret") || key.contains("shade") {
        Some(VehiclePhysicsType::Turret)
    } else if key.contains("mantis") {
        Some(VehiclePhysicsType::Mantis)
    } else if key.contains("jeep") || key.contains("warthog") || key.contains("mongoose") {
        Some(VehiclePhysicsType::HumanJeep)
    } else {
        None
    }
}

fn map_vehicle_physics(vehicle_type: &str, asset: &str) -> VehiclePhysicsType {
    let vt = vehicle_type.to_ascii_lowercase();
    let ast = asset.to_ascii_lowercase();
    match_vehicle_key(&vt)
        .or_else(|| match_vehicle_key(&ast))
        .unwrap_or(VehiclePhysicsType::HumanJeep)
}

fn class_label(class: ObjectClass) -> &'static str {
    match class {
        ObjectClass::Biped => "biped",
        ObjectClass::Vehicle => "vehicle",
        ObjectClass::Weapon => "weapon",
        ObjectClass::Equipment => "equipment",
        ObjectClass::Terminal => "terminal",
        ObjectClass::Projectile => "projectile",
        ObjectClass::Scenery => "scenery",
        ObjectClass::Machine => "machine",
        ObjectClass::Control => "control",
        ObjectClass::SoundScenery => "sound_scenery",
        ObjectClass::Crate => "crate",
        ObjectClass::Creature => "creature",
        ObjectClass::Giant => "giant",
        ObjectClass::EffectScenery => "effect_scenery",
    }
}

/// Extract valid fan-triangulated [`CollisionTriangle`]s from a decoded `ce_pc_v7`
/// collision BSP, aligning each triangle's winding in `f64` with the surface's
/// signed plane normal and filtering invalid/degenerate triangles before counting
/// against `max_tris`.
fn triangulate_ce_collision(
    c: &ce::Collision,
    out: &mut Vec<CollisionTriangle>,
    max_tris: usize,
) -> usize {
    let mut surfaces_seen = 0usize;
    for (s_idx, surf) in c.surfaces.iter().enumerate() {
        if out.len() >= max_tris {
            break;
        }
        surfaces_seen += 1;
        let poly = unpack16::polygon(c, s_idx);
        if poly.len() < 3 {
            continue;
        }
        let plane_idx = (surf.plane as u32 & 0x7FFF_FFFF) as usize;
        let expected_n = c
            .planes
            .get(plane_idx)
            .map(|pl| {
                if (surf.plane as u32 & 0x8000_0000) != 0 {
                    [-pl.n[0], -pl.n[1], -pl.n[2]]
                } else {
                    pl.n
                }
            })
            .filter(|n| n.iter().all(|v| v.is_finite()));
        let mat = surf.material.max(0) as u16;
        let double_sided = (surf.flags & 1) != 0;
        let v0 = poly[0];
        for i in 1..poly.len() - 1 {
            if out.len() >= max_tris {
                break;
            }
            let mut v1 = poly[i];
            let mut v2 = poly[i + 1];
            if let Some(en) = expected_n {
                let e1 = [
                    f64::from(v1[0]) - f64::from(v0[0]),
                    f64::from(v1[1]) - f64::from(v0[1]),
                    f64::from(v1[2]) - f64::from(v0[2]),
                ];
                let e2 = [
                    f64::from(v2[0]) - f64::from(v0[0]),
                    f64::from(v2[1]) - f64::from(v0[1]),
                    f64::from(v2[2]) - f64::from(v0[2]),
                ];
                let cr = [
                    e1[1] * e2[2] - e1[2] * e2[1],
                    e1[2] * e2[0] - e1[0] * e2[2],
                    e1[0] * e2[1] - e1[1] * e2[0],
                ];
                let d = cr[0] * f64::from(en[0])
                    + cr[1] * f64::from(en[1])
                    + cr[2] * f64::from(en[2]);
                if d.is_finite() && d < 0.0 {
                    std::mem::swap(&mut v1, &mut v2);
                }
            }
            let tri = CollisionTriangle {
                v0,
                v1,
                v2,
                material_index: mat,
                double_sided,
            };
            if tri.is_valid() {
                out.push(tri);
            }
        }
    }
    surfaces_seen
}

/// Compute a canonical SHA-256 digest over the simulation world's final state and host telemetry.
fn compute_state_digest(world: &SimulationWorld, host: &RecordingHost) -> String {
    let mut h = Sha256::new();
    h.update(b"mjolnir-sim-staging-v1\0");
    h.update(world.tick.to_le_bytes());
    h.update(world.rng.seed.to_le_bytes());
    h.update((world.collision.triangle_count() as u64).to_le_bytes());
    h.update((world.objects.len() as u64).to_le_bytes());
    h.update((world.players.len() as u64).to_le_bytes());

    let mut objs: Vec<(u32, &SimObject)> = world.objects.iter().map(|(dh, o)| (dh.0, o)).collect();
    objs.sort_by_key(|(dh, _)| *dh);
    for (dh, o) in objs {
        h.update(dh.to_le_bytes());
        h.update([
            o.class as u8,
            u8::from(o.alive),
            u8::from(o.hidden),
            o.team as u8,
            o.live_physics as u8,
        ]);
        h.update(o.tag_handle.to_le_bytes());
        for c in o.position {
            h.update(canonical_f32_bits(c).to_le_bytes());
        }
        for c in o.forward {
            h.update(canonical_f32_bits(c).to_le_bytes());
        }
        for c in o.velocity {
            h.update(canonical_f32_bits(c).to_le_bytes());
        }
        h.update(canonical_f32_bits(o.body_vitality).to_le_bytes());
        h.update(canonical_f32_bits(o.shield_vitality).to_le_bytes());
    }
    h.update((host.ticks_seen.len() as u64).to_le_bytes());
    h.update((host.object_syncs.len() as u64).to_le_bytes());
    h.update((host.observer_snapshots.len() as u64).to_le_bytes());
    h.update((host.flush_count as u64).to_le_bytes());
    let digest = h.finalize();
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

struct PendingObject {
    priority: u8,
    class: ObjectClass,
    asset: String,
    pos: [f32; 3],
    yaw: f32,
    team: i8,
    fixed: bool,
    vehicle_physics: Option<VehiclePhysicsType>,
}

/// Load a staged Halo map directory into a clean-room [`SimulationWorld`], run
/// `cfg.ticks` deterministic 60 Hz ticks with [`RecordingHost`], and return the
/// complete verification report.
pub fn load_and_simulate(dir: &Path, cfg: LoadConfig) -> Result<SimStagingReport> {
    load_and_simulate_with_world(dir, cfg).map(|(_, report)| report)
}

fn load_and_simulate_with_world(
    dir: &Path,
    cfg: LoadConfig,
) -> Result<(SimulationWorld, SimStagingReport)> {
    if !dir.is_dir() {
        bail!("{}: staging directory does not exist", dir.display());
    }
    if cfg.ticks > MAX_SIM_TICKS {
        bail!("ticks {} exceeds maximum {MAX_SIM_TICKS}", cfg.ticks);
    }
    if cfg.spawn_players > MAX_PLAYERS {
        bail!("spawn_players {} exceeds CU4 maximum {MAX_PLAYERS}", cfg.spawn_players);
    }

    // 1. Load or synthesize `stage_ir.json`
    let ir_path = dir.join(IR_FILENAME);
    let (ir_doc, ir_from_sidecar): (StagedLevelIr, bool) = if ir_path.is_file() {
        let bytes = std::fs::read(&ir_path)
            .with_context(|| format!("reading {}", ir_path.display()))?;
        let doc = serde_json::from_slice(&bytes)
            .with_context(|| format!("parsing {}", ir_path.display()))?;
        (doc, true)
    } else {
        let doc = ir::from_legacy_staging(dir).map_err(|e| anyhow::anyhow!("{e}"))?;
        (doc, false)
    };

    // 2. Load BSP collision geometry (`bsp/collision_0..N.{json,bin}`) into BVH
    let mut triangles = Vec::new();
    let mut collision_bsp_files = 0usize;
    let mut collision_surfaces = 0usize;
    let mut world_bounds: Option<[f32; 6]> = ir_doc
        .bsps
        .first()
        .and_then(|b| b.world_bounds)
        .or(ir_doc.world_bounds)
        .map(|wb| {
            [
                wb.min[0] as f32,
                wb.max[0] as f32,
                wb.min[1] as f32,
                wb.max[1] as f32,
                wb.min[2] as f32,
                wb.max[2] as f32,
            ]
        })
        .filter(|b| b.iter().all(|v| v.is_finite()) && b[0] < b[1] && b[2] < b[3] && b[4] < b[5]);

    for i in 0..MAX_COLLISION_BSPS {
        let json_path = dir.join("bsp").join(format!("collision_{i}.json"));
        if !json_path.is_file() {
            if i == 0 {
                continue;
            }
            break;
        }
        let staged = ce::load(&json_path)
            .map_err(|e| anyhow::anyhow!("loading {}: {e}", json_path.display()))?;
        collision_bsp_files += 1;
        collision_surfaces +=
            triangulate_ce_collision(&staged.collision, &mut triangles, MAX_COLLISION_TRIANGLES);
        let b = staged.manifest.world_bounds;
        let cand = [b.min[0], b.max[0], b.min[1], b.max[1], b.min[2], b.max[2]];
        if cand.iter().all(|v| v.is_finite())
            && cand[0] < cand[1]
            && cand[2] < cand[3]
            && cand[4] < cand[5]
        {
            world_bounds = Some(match world_bounds {
                Some(prev) => [
                    prev[0].min(cand[0]),
                    prev[1].max(cand[1]),
                    prev[2].min(cand[2]),
                    prev[3].max(cand[3]),
                    prev[4].min(cand[4]),
                    prev[5].max(cand[5]),
                ],
                None => cand,
            });
        }
    }

    // 3. Construct deterministic SimulationWorld
    let mut world = SimulationWorld::new(GameOptionsMode::Multiplayer, cfg.seed);
    world.collision = CollisionWorld::build(triangles);
    if let Some(b) = world_bounds {
        let extents = [b[1] - b[0], b[3] - b[2], b[5] - b[4]];
        if extents.iter().all(|v| v.is_finite() && *v > 0.0) {
            world.trigger_volumes.push(TriggerVolume::axis_aligned_box(
                "map_world_bounds",
                [b[0], b[2], b[4]],
                extents,
            ));
        }
    }

    // 4. Parse `placement.json` (player starts + gameplay & scenery entries)
    let mut total_player_starts = 0usize;
    let mut grounded_player_starts = 0usize;
    let mut spawned_players = 0usize;
    let mut skipped_capacity = 0usize;
    let mut skipped_invalid_transform = 0usize;
    let mut spawned_by_class: BTreeMap<String, usize> = BTreeMap::new();
    let mut pending: Vec<PendingObject> = Vec::new();
    let mut parsed_spawns: Vec<([f32; 3], f32, i8, Option<f32>)> = Vec::new();

    let placement_path = dir.join("placement.json");
    if placement_path.is_file() {
        let text = std::fs::read_to_string(&placement_path)
            .with_context(|| format!("reading {}", placement_path.display()))?;
        let doc: Value = serde_json::from_str(&text)
            .with_context(|| format!("parsing {}", placement_path.display()))?;

        if let Some(starts) = doc.get("player_starts").and_then(Value::as_array) {
            for s in starts {
                let Some(pos) = json_vec3(s.get("pos")) else {
                    skipped_invalid_transform += 1;
                    continue;
                };
                total_player_starts += 1;
                let facing = s.get("facing").and_then(Value::as_f64).unwrap_or(0.0) as f32;
                let team = s
                    .get("team")
                    .and_then(Value::as_i64)
                    .map(|t| t.clamp(-1, 8) as i8)
                    .unwrap_or(-1);
                let ground_z = world
                    .collision
                    .raycast([pos[0], pos[1], pos[2] + 0.5], [0.0, 0.0, -1.0], 20.0)
                    .map(|hit| hit.point[2]);
                if ground_z.is_some() {
                    grounded_player_starts += 1;
                }
                parsed_spawns.push((pos, facing, team, ground_z));
            }
        }

        if let Some(entries) = doc.get("entries").and_then(Value::as_array) {
            for e in entries {
                let kind = e.get("kind").and_then(Value::as_str).unwrap_or("");
                if kind == "sky" || kind.is_empty() {
                    continue;
                }
                let Some(pos) = json_vec3(e.get("pos")) else {
                    skipped_invalid_transform += 1;
                    continue;
                };
                let rot = json_vec3(e.get("rot")).unwrap_or([0.0; 3]);
                let asset = e
                    .get("asset")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                let tag_class = e
                    .get("tag_class")
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let team = e
                    .get("team")
                    .and_then(Value::as_i64)
                    .map(|t| t.clamp(-1, 8) as i8)
                    .unwrap_or(-1);

                let (priority, class, fixed, vehicle_physics) = match kind {
                    "vehicle" => {
                        let vt = e
                            .get("vehicle_type")
                            .and_then(Value::as_str)
                            .unwrap_or("");
                        (1u8, ObjectClass::Vehicle, false, Some(map_vehicle_physics(vt, &asset)))
                    }
                    "netgame_equipment" | "weapon" | "equipment" => {
                        let levitate = e.get("levitate").and_then(Value::as_bool).unwrap_or(false);
                        let cls = if tag_class == "weap" || kind == "weapon" {
                            ObjectClass::Weapon
                        } else {
                            ObjectClass::Equipment
                        };
                        (2u8, cls, levitate, None)
                    }
                    "machine" => (3u8, ObjectClass::Machine, true, None),
                    "control" => (3u8, ObjectClass::Control, true, None),
                    "sound_scenery" => (4u8, ObjectClass::SoundScenery, true, None),
                    "scenery" => {
                        let is_decorator = e
                            .get("decorator")
                            .and_then(Value::as_bool)
                            .unwrap_or(false);
                        match tag_class {
                            "mach" => (3u8, ObjectClass::Machine, true, None),
                            "ctrl" => (3u8, ObjectClass::Control, true, None),
                            "ssce" => (4u8, ObjectClass::SoundScenery, true, None),
                            "bloc" => (4u8, ObjectClass::Crate, true, None),
                            "ltvl" => (6u8, ObjectClass::EffectScenery, true, None),
                            "DECR" | "dctr" => (6u8, ObjectClass::Scenery, true, None),
                            _ if is_decorator => (6u8, ObjectClass::Scenery, true, None),
                            _ => (5u8, ObjectClass::Scenery, true, None),
                        }
                    }
                    _ => continue,
                };
                pending.push(PendingObject {
                    priority,
                    class,
                    asset,
                    pos,
                    yaw: rot[0],
                    team,
                    fixed,
                    vehicle_physics,
                });
            }
        }
    }

    // 5. Spawn players first (highest priority, up to CU4's 16-player cap)
    let player_target = cfg.spawn_players.min(MAX_PLAYERS).min(parsed_spawns.len());
    for (slot, &(pos, facing, team, ground_z)) in parsed_spawns.iter().take(player_target).enumerate() {
        let mut biped = SimObject::new(
            ObjectClass::Biped,
            hash_tag_handle("objects\\characters\\masterchief\\masterchief"),
            [pos[0], pos[1], ground_z.unwrap_or(pos[2]) + 0.5],
        );
        biped.forward = yaw_to_forward(facing);
        biped.team = team;
        if let Some(unit_handle) = world.spawn_object(biped) {
            if world
                .spawn_player(Some(slot as u8), team, unit_handle)
                .is_some()
            {
                spawned_players += 1;
                *spawned_by_class
                    .entry(class_label(ObjectClass::Biped).to_string())
                    .or_insert(0) += 1;
            }
        } else {
            skipped_capacity += 1;
        }
    }

    // 6. Spawn remaining objects in deterministic priority order within CU4's 2,048-object cap
    pending.sort_by_key(|p| p.priority);
    for p in pending {
        let mut obj = SimObject::new(p.class, hash_tag_handle(&p.asset), p.pos);
        obj.forward = yaw_to_forward(p.yaw);
        obj.team = p.team;
        if p.fixed {
            obj.physics_mode = PhysicsMode::Fixed;
            obj.live_physics = LivePhysicsState::Fixed;
        } else {
            obj.physics_mode = PhysicsMode::Normal;
            obj.live_physics = LivePhysicsState::Normal;
        }
        obj.vehicle_physics = p.vehicle_physics;
        if world.spawn_object(obj).is_some() {
            *spawned_by_class
                .entry(class_label(p.class).to_string())
                .or_insert(0) += 1;
        } else {
            skipped_capacity += 1;
        }
    }

    // 7. Execute deterministic 60 Hz ticks with RecordingHost
    let mut host = RecordingHost::default();
    for _ in 0..cfg.ticks {
        world.step(&mut host);
    }

    let objects_inside_world_bounds = if !world.trigger_volumes.is_empty() {
        world
            .objects
            .iter()
            .filter(|(h, _)| world.volume_test_object("map_world_bounds", *h))
            .count()
    } else {
        0
    };

    let state_digest_sha256 = compute_state_digest(&world, &host);

    let report = SimStagingReport {
        map_name: ir_doc.map_name,
        engine_profile: ir_doc.profile.source_slug().to_string(),
        ir_from_sidecar,
        seed: cfg.seed,
        tick_rate_hz: SIM_TICK_RATE_HZ,
        ticks_executed: world.tick,
        collision_bsp_files,
        collision_surfaces,
        collision_triangles: world.collision.triangle_count(),
        world_bounds,
        total_player_starts,
        grounded_player_starts,
        spawned_players,
        spawned_objects_total: world.objects.len(),
        spawned_by_class,
        skipped_capacity,
        skipped_invalid_transform,
        objects_inside_world_bounds,
        host_ticks_seen: host.ticks_seen.len(),
        host_object_syncs: host.object_syncs.len(),
        host_observer_snapshots: host.observer_snapshots.len(),
        host_flushes: host.flush_count,
        state_digest_sha256,
        determinism_verified: false,
    };
    Ok((world, report))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// Build a minimal valid `ce_pc_v7` `collision_0.bin` containing one horizontal
    /// floor quad at `z = 0.0` spanning `[-50, 50] x [-50, 50]` with upward normal `+Z`.
    fn build_floor_collision_bin() -> Vec<u8> {
        let mut bin = Vec::new();
        let push_u32 = |b: &mut Vec<u8>, v: u32| b.extend_from_slice(&v.to_le_bytes());
        let push_i32 = |b: &mut Vec<u8>, v: i32| b.extend_from_slice(&v.to_le_bytes());
        let push_i16 = |b: &mut Vec<u8>, v: i16| b.extend_from_slice(&v.to_le_bytes());
        let push_f32 = |b: &mut Vec<u8>, v: f32| b.extend_from_slice(&v.to_le_bytes());

        // 0: bsp3d_nodes (0)
        push_u32(&mut bin, 0);
        // 1: planes (1): n = (0, 0, 1), d = 0
        push_u32(&mut bin, 1);
        push_f32(&mut bin, 0.0);
        push_f32(&mut bin, 0.0);
        push_f32(&mut bin, 1.0);
        push_f32(&mut bin, 0.0);
        // 2: leaves (0)
        push_u32(&mut bin, 0);
        // 3: bsp2d_references (0)
        push_u32(&mut bin, 0);
        // 4: bsp2d_nodes (0)
        push_u32(&mut bin, 0);
        // 5: surfaces (1): plane=0, first_edge=0, flags=0, breakable=-1, material=0
        push_u32(&mut bin, 1);
        push_i32(&mut bin, 0);
        push_i32(&mut bin, 0);
        bin.push(0);
        bin.push(0xFF);
        push_i16(&mut bin, 0);
        // 6: edges (4): CCW loop 0->1->2->3->0 on surface 0 (left=0)
        push_u32(&mut bin, 4);
        for (start, end, fwd, rev) in [(0, 1, 1, 3), (1, 2, 2, 0), (2, 3, 3, 1), (3, 0, 0, 2)] {
            push_i32(&mut bin, start);
            push_i32(&mut bin, end);
            push_i32(&mut bin, fwd);
            push_i32(&mut bin, rev);
            push_i32(&mut bin, 0); // left surface = 0
            push_i32(&mut bin, -1); // right surface = -1
        }
        // 7: vertices (4): (-50,-50,0), (50,-50,0), (50,50,0), (-50,50,0)
        push_u32(&mut bin, 4);
        for (x, y, z, fe) in [
            (-50.0f32, -50.0, 0.0, 0),
            (50.0, -50.0, 0.0, 1),
            (50.0, 50.0, 0.0, 2),
            (-50.0, 50.0, 0.0, 3),
        ] {
            push_f32(&mut bin, x);
            push_f32(&mut bin, y);
            push_f32(&mut bin, z);
            push_i32(&mut bin, fe);
        }
        bin
    }

    fn write_synthetic_staging(dir: &Path, extra_scenery: usize) {
        let _ = std::fs::remove_dir_all(dir);
        std::fs::create_dir_all(dir.join("bsp")).unwrap();
        std::fs::write(
            dir.join("manifest.json"),
            serde_json::to_vec_pretty(&json!({
                "source": "halo1_mcc",
                "map_name": "sim_test_arena",
                "bsps": [{"index": 0, "collision": "bsp/collision_0.json"}]
            }))
            .unwrap(),
        )
        .unwrap();
        std::fs::write(
            dir.join("bsp/collision_0.json"),
            serde_json::to_vec_pretty(&json!({
                "layout": "ce_pc_v7",
                "coordinate_space": "halo_world_units",
                "world_bounds": {"min": [-50.0, -50.0, -5.0], "max": [50.0, 50.0, 50.0]},
                "materials": [{"index": 0, "shader_class": "senv", "shader_path": "ground", "game_material": "tough_terrain_grass"}]
            }))
            .unwrap(),
        )
        .unwrap();
        std::fs::write(dir.join("bsp/collision_0.bin"), build_floor_collision_bin()).unwrap();

        let mut entries = vec![
            json!({
                "kind": "vehicle",
                "asset": "vehicles\\warthog\\mp_warthog",
                "tag_class": "vehi",
                "vehicle_type": "human_jeep",
                "pos": [10.0, 0.0, 1.5],
                "rot": [0.0, 0.0, 0.0],
                "team": 0
            }),
            json!({
                "kind": "netgame_equipment",
                "asset": "weapons\\pistol\\pistol",
                "tag_class": "weap",
                "levitate": true,
                "pos": [5.0, 5.0, 1.0],
                "rot": [1.57, 0.0, 0.0]
            }),
            json!({
                "kind": "machine",
                "asset": "levels\\test\\door",
                "tag_class": "mach",
                "pos": [0.0, 12.0, 0.5],
                "rot": [0.0, 0.0, 0.0]
            }),
            json!({
                "kind": "scenery",
                "asset": "scenery\\rock_bad",
                "tag_class": "scen",
                "pos": [f64::NAN, 0.0, 0.0]
            }),
        ];
        for i in 0..extra_scenery {
            entries.push(json!({
                "kind": "scenery",
                "asset": format!("scenery\\prop_{i}"),
                "tag_class": "scen",
                "pos": [(i % 40) as f64 - 20.0, ((i / 40) % 40) as f64 - 20.0, 0.5],
                "rot": [0.0, 0.0, 0.0]
            }));
        }
        std::fs::write(
            dir.join("placement.json"),
            serde_json::to_vec_pretty(&json!({
                "entries": entries,
                "player_starts": [
                    {"pos": [0.0, 0.0, 0.1], "facing": 0.0, "team": 0},
                    {"pos": [4.0, -4.0, 0.1], "facing": 1.57, "team": 1},
                    {"pos": [80.0, 80.0, 0.1], "facing": 0.0, "team": 0}
                ]
            }))
            .unwrap(),
        )
        .unwrap();
    }

    #[test]
    fn staged_arena_loads_collision_bvh_grounds_spawns_and_steps_deterministically() {
        let dir = std::env::temp_dir().join(format!(
            "mjolnir_sim_staging_test_{}",
            std::process::id()
        ));
        write_synthetic_staging(&dir, 3);

        let cfg = LoadConfig {
            ticks: 60,
            seed: DEFAULT_SEED,
            spawn_players: 2,
        };
        let (w1, r1) = load_and_simulate_with_world(&dir, cfg).expect("first sim run");
        let r2 = load_and_simulate(&dir, cfg).expect("second sim run");

        assert_eq!(r1.map_name, "sim_test_arena");
        assert_eq!(r1.engine_profile, "halo1_mcc");
        assert_eq!(r1.collision_bsp_files, 1);
        assert_eq!(r1.collision_surfaces, 1);
        assert_eq!(r1.collision_triangles, 2); // 1 quad = 2 triangles
        assert_eq!(r1.total_player_starts, 3);
        assert_eq!(r1.grounded_player_starts, 2); // (0,0) and (4,-4) hit floor; (80,80) misses
        assert_eq!(r1.spawned_players, 2);
        assert_eq!(r1.spawned_by_class.get("biped"), Some(&2));
        assert_eq!(r1.spawned_by_class.get("vehicle"), Some(&1));
        assert_eq!(r1.spawned_by_class.get("weapon"), Some(&1));
        assert_eq!(r1.spawned_by_class.get("machine"), Some(&1));
        assert_eq!(r1.spawned_by_class.get("scenery"), Some(&3));
        assert_eq!(r1.skipped_invalid_transform, 1); // NaN scenery skipped cleanly
        assert_eq!(r1.ticks_executed, 60);
        assert_eq!(r1.host_ticks_seen, 60);
        assert_eq!(r1.host_flushes, 60);
        assert!(r1.host_object_syncs > 0);
        assert!(r1.host_observer_snapshots > 0);
        assert!(r1.objects_inside_world_bounds >= 6);
        assert_eq!(
            r1.state_digest_sha256, r2.state_digest_sha256,
            "identical runs must produce bit-identical SHA-256 digests"
        );

        // Fixed scenery, machines, and levitating pickups must remain stationary across all 60 ticks!
        let mut checked_fixed = 0usize;
        for (_, obj) in w1.objects.iter() {
            if matches!(
                obj.class,
                ObjectClass::Weapon | ObjectClass::Machine | ObjectClass::Scenery
            ) {
                assert_eq!(obj.live_physics, LivePhysicsState::Fixed);
                assert_eq!(obj.velocity, [0.0, 0.0, 0.0]);
                if obj.class == ObjectClass::Weapon {
                    assert_eq!(obj.position, [5.0, 5.0, 1.0]);
                } else if obj.class == ObjectClass::Machine {
                    assert_eq!(obj.position, [0.0, 12.0, 0.5]);
                }
                checked_fixed += 1;
            }
        }
        assert_eq!(checked_fixed, 5); // 1 levitating weapon + 1 machine + 3 scenery

        let r_short = load_and_simulate(
            &dir,
            LoadConfig {
                ticks: 10,
                seed: DEFAULT_SEED,
                spawn_players: 2,
            },
        )
        .unwrap();
        assert_ne!(r1.state_digest_sha256, r_short.state_digest_sha256);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn triangulate_handles_flip_bit_double_sided_degenerate_and_cap() {
        let mut col = ce::Collision::default();
        // Plane 0: +Z normal
        col.planes.push(ce::Plane {
            n: [0.0, 0.0, 1.0],
            d: 0.0,
        });
        // Vertices:
        // 0..2: degenerate collinear triangle
        // 3..5: NaN triangle
        // 6..8: valid CCW (+Z) triangle with plane flip bit -> must flip to -Z!
        // 9..11: valid double-sided triangle (flags & 1)
        let pts = [
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [2.0, 0.0, 0.0],
            [f32::NAN, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 0.0],
            [4.0, 0.0, 0.0],
            [0.0, 4.0, 0.0],
            [10.0, 0.0, 0.0],
            [14.0, 0.0, 0.0],
            [10.0, 4.0, 0.0],
        ];
        for p in pts {
            col.vertices.push(ce::Vertex {
                point: p,
                first_edge: 0,
            });
        }
        let add_tri_surface = |c: &mut ce::Collision, vbase: i32, plane: i32, flags: u8| {
            let s_idx = c.surfaces.len() as i32;
            let ebase = c.edges.len() as i32;
            c.surfaces.push(ce::Surface {
                plane,
                first_edge: ebase,
                flags,
                breakable: -1,
                material: 3,
            });
            for k in 0..3 {
                c.edges.push(ce::Edge {
                    start: vbase + k,
                    end: vbase + (k + 1) % 3,
                    forward: ebase + (k + 1) % 3,
                    reverse: ebase + (k + 2) % 3,
                    left: s_idx,
                    right: -1,
                });
            }
        };
        add_tri_surface(&mut col, 0, 0, 0); // degenerate
        add_tri_surface(&mut col, 3, 0, 0); // NaN
        add_tri_surface(&mut col, 6, i32::MIN, 0); // plane 0 with flip bit 0x8000_0000
        add_tri_surface(&mut col, 9, 0, 1); // double-sided (bit 0)

        // Cap == 0 must see 0 surfaces and emit 0 triangles
        let mut zero_out = Vec::new();
        assert_eq!(triangulate_ce_collision(&col, &mut zero_out, 0), 0);
        assert!(zero_out.is_empty());

        // Cap == 2: degenerate + NaN must NOT consume cap, so both valid surfaces emit!
        let mut out = Vec::new();
        let seen = triangulate_ce_collision(&col, &mut out, 2);
        assert_eq!(seen, 4);
        assert_eq!(out.len(), 2);
        // Surface 2 had plane flip bit -> normal must point -Z
        assert!(out[0].normal()[2] < -0.99, "expected flipped -Z normal, got {:?}", out[0].normal());
        assert!(!out[0].double_sided);
        // Surface 3 had double-sided flag and +Z plane -> normal +Z and double_sided=true
        assert!(out[1].normal()[2] > 0.99);
        assert!(out[1].double_sided);
        assert_eq!(out[1].material_index, 3);

        // Cap == 1 stops before reading surface 3
        let mut cap1 = Vec::new();
        let seen1 = triangulate_ce_collision(&col, &mut cap1, 1);
        assert_eq!(cap1.len(), 1);
        assert_eq!(seen1, 3);
    }

    #[test]
    fn h2_h3_scenery_devices_and_crates_survive_cap_ahead_of_decorators() {
        let dir = std::env::temp_dir().join(format!(
            "mjolnir_sim_h2h3_prio_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("bsp")).unwrap();
        std::fs::write(
            dir.join("manifest.json"),
            serde_json::to_vec_pretty(&json!({
                "source": "halo3_mcc",
                "map_name": "guardian_prio_test",
                "bsps": [{"index": 0, "collision": "bsp/collision_0.json"}]
            }))
            .unwrap(),
        )
        .unwrap();
        std::fs::write(
            dir.join("bsp/collision_0.json"),
            serde_json::to_vec_pretty(&json!({
                "layout": "ce_pc_v7",
                "coordinate_space": "halo_world_units",
                "world_bounds": {"min": [-50.0, -50.0, -5.0], "max": [50.0, 50.0, 50.0]},
                "materials": [{"index": 0, "shader_class": "rmsh", "shader_path": "stone", "game_material": "hard_terrain_stone"}]
            }))
            .unwrap(),
        )
        .unwrap();
        std::fs::write(dir.join("bsp/collision_0.bin"), build_floor_collision_bin()).unwrap();

        // Put 2,100 visual decorators & plain scenery FIRST in placement.json (exact H2/H3 order),
        // followed by mach, ctrl, bloc, ssce under `"kind": "scenery"`.
        let mut entries = Vec::new();
        for i in 0..1_200 {
            entries.push(json!({
                "kind": "scenery",
                "asset": format!("levels\\dctr\\grass_{i}"),
                "tag_class": if i % 2 == 0 { "dctr" } else { "DECR" },
                "decorator": true,
                "pos": [0.0, 0.0, 0.2],
                "rot": [0.0, 0.0, 0.0]
            }));
        }
        for i in 0..950 {
            entries.push(json!({
                "kind": "scenery",
                "asset": format!("scenery\\pillar_{i}"),
                "tag_class": "scen",
                "pos": [1.0, 0.0, 0.2],
                "rot": [0.0, 0.0, 0.0]
            }));
        }
        entries.push(json!({
            "kind": "scenery",
            "asset": "levels\\guardian\\lift_door",
            "tag_class": "mach",
            "pos": [2.0, 0.0, 0.5],
            "rot": [0.0, 0.0, 0.0]
        }));
        entries.push(json!({
            "kind": "scenery",
            "asset": "levels\\guardian\\switch",
            "tag_class": "ctrl",
            "pos": [3.0, 0.0, 0.5],
            "rot": [0.0, 0.0, 0.0]
        }));
        entries.push(json!({
            "kind": "scenery",
            "asset": "objects\\crates\\fusion_coil",
            "tag_class": "bloc",
            "pos": [4.0, 0.0, 0.5],
            "rot": [0.0, 0.0, 0.0]
        }));
        entries.push(json!({
            "kind": "scenery",
            "asset": "sound\\ambience\\wind",
            "tag_class": "ssce",
            "pos": [5.0, 0.0, 0.5],
            "rot": [0.0, 0.0, 0.0]
        }));
        std::fs::write(
            dir.join("placement.json"),
            serde_json::to_vec_pretty(&json!({
                "entries": entries,
                "player_starts": [{"pos": [0.0, 0.0, 0.1], "facing": 0.0, "team": 0}]
            }))
            .unwrap(),
        )
        .unwrap();

        let r = load_and_simulate(
            &dir,
            LoadConfig {
                ticks: 2,
                seed: DEFAULT_SEED,
                spawn_players: 1,
            },
        )
        .expect("h2/h3 priority overflow");
        assert_eq!(r.spawned_objects_total, 2048);
        assert_eq!(r.spawned_by_class.get("biped"), Some(&1));
        assert_eq!(r.spawned_by_class.get("machine"), Some(&1));
        assert_eq!(r.spawned_by_class.get("control"), Some(&1));
        assert_eq!(r.spawned_by_class.get("crate"), Some(&1));
        assert_eq!(r.spawned_by_class.get("sound_scenery"), Some(&1));
        assert!(r.skipped_capacity > 100);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn vehicle_physics_mapping_covers_all_h1_types_and_h2_h3_assets() {
        // Every h1_vehicle_type emitted by crates/blam-cache/src/h1/stage.rs
        assert_eq!(map_vehicle_physics("human_tank", ""), VehiclePhysicsType::HumanTank);
        assert_eq!(map_vehicle_physics("human_jeep", ""), VehiclePhysicsType::HumanJeep);
        assert_eq!(map_vehicle_physics("human_boat", ""), VehiclePhysicsType::Boat);
        assert_eq!(map_vehicle_physics("human_plane", ""), VehiclePhysicsType::HumanPlane);
        assert_eq!(
            map_vehicle_physics("alien_scout", "vehicles\\ghost\\ghost_mp"),
            VehiclePhysicsType::AlienScout
        );
        assert_eq!(map_vehicle_physics("alien_fighter", ""), VehiclePhysicsType::AlienFighter);
        assert_eq!(map_vehicle_physics("turret", ""), VehiclePhysicsType::Turret);
        // Generic/unknown vehicle_type falls back to asset name
        assert_eq!(
            map_vehicle_physics("unknown_kind", "vehicles\\ghost\\ghost_mp"),
            VehiclePhysicsType::AlienScout
        );
        // H2/H3 asset-only vehicle paths
        assert_eq!(map_vehicle_physics("", "objects\\vehicles\\banshee\\banshee"), VehiclePhysicsType::AlienFighter);
        assert_eq!(map_vehicle_physics("", "objects\\vehicles\\brute_chopper\\brute_chopper"), VehiclePhysicsType::Chopper);
        assert_eq!(map_vehicle_physics("", "objects\\vehicles\\hornet\\hornet"), VehiclePhysicsType::Vtol);
        assert_eq!(map_vehicle_physics("", "objects\\vehicles\\revenant\\revenant"), VehiclePhysicsType::Revenant);
        assert_eq!(map_vehicle_physics("", "objects\\vehicles\\mantis\\mantis"), VehiclePhysicsType::Mantis);
        assert_eq!(map_vehicle_physics("", "objects\\vehicles\\mongoose\\mongoose"), VehiclePhysicsType::HumanJeep);
    }

    #[test]
    fn capacity_overflow_prioritizes_players_and_vehicles_over_excess_scenery() {
        let dir = std::env::temp_dir().join(format!(
            "mjolnir_sim_staging_cap_{}",
            std::process::id()
        ));
        write_synthetic_staging(&dir, 2100);
        let r = load_and_simulate(
            &dir,
            LoadConfig {
                ticks: 5,
                seed: DEFAULT_SEED,
                spawn_players: 2,
            },
        )
        .expect("sim run over 2048 entries");
        assert_eq!(r.spawned_objects_total, 2048);
        assert_eq!(r.spawned_players, 2);
        assert_eq!(r.spawned_by_class.get("vehicle"), Some(&1));
        assert_eq!(r.spawned_by_class.get("weapon"), Some(&1));
        assert_eq!(r.spawned_by_class.get("machine"), Some(&1));
        assert!(r.skipped_capacity >= 50);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn live_mcc_halo1_bloodgulch_stages_and_simulates_deterministically() {
        let mcc = std::env::var_os("MCC_DIR")
            .map(PathBuf::from)
            .filter(|p| p.is_dir())
            .or_else(|| {
                [
                    r"C:\Program Files (x86)\Steam\steamapps\common\Halo The Master Chief Collection",
                    r"D:\SteamLibrary\steamapps\common\Halo The Master Chief Collection",
                    r"E:\SteamLibrary\steamapps\common\Halo The Master Chief Collection",
                ]
                .iter()
                .map(Path::new)
                .find(|p| p.is_dir())
                .map(Path::to_path_buf)
            });
        let Some(mcc_dir) = mcc else { return };
        let map_path = mcc_dir.join("halo1").join("maps").join("bloodgulch.map");
        if !map_path.is_file() {
            return;
        }
        let stage_dir = std::env::temp_dir().join(format!(
            "mjolnir_sim_live_bg_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&stage_dir);
        let mut cache = blam_cache::h1::Cache::open(&map_path, None).expect("open bloodgulch");
        blam_cache::h1::stage::stage(&mut cache, &stage_dir).expect("stage bloodgulch");

        let cfg = LoadConfig {
            ticks: 60,
            seed: DEFAULT_SEED,
            spawn_players: 4,
        };
        let r1 = load_and_simulate(&stage_dir, cfg).expect("sim bloodgulch #1");
        let r2 = load_and_simulate(&stage_dir, cfg).expect("sim bloodgulch #2");

        assert!(r1.ir_from_sidecar);
        assert!(r1.collision_triangles > 1_000, "got {} tris", r1.collision_triangles);
        assert!(r1.total_player_starts >= 16);
        assert!(
            r1.grounded_player_starts > 0,
            "expected grounded bloodgulch spawns"
        );
        assert_eq!(r1.spawned_players, 4);
        assert!(r1.spawned_by_class.get("vehicle").copied().unwrap_or(0) > 0);
        assert_eq!(r1.state_digest_sha256, r2.state_digest_sha256);

        let _ = std::fs::remove_dir_all(&stage_dir);
    }
}
