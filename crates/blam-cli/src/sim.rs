//! `mjolnir sim` — load a staged Halo scenario (`stage_ir.json`, `placement.json`,
//! and `bsp/collision_*.bin`) into `blam-sim::SimulationWorld` for deterministic
//! headless 60 Hz verification, BVH spawn grounding checks, and state-digest
//! parity testing.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use blam_cache::ir::{self, EngineProfile, GameCapabilities, StagedLevelIr, IR_FILENAME};
use blam_sbsp::{ce, unpack16};
use blam_sim::ai::{AiBehaviorMask, AI_ACTOR_MAX_COUNT, AI_SQUAD_MAX_COUNT};
use blam_sim::bridge::live_sync::{
    apply_live_snapshot, compare_world_snapshot, export_sim_snapshot, LiveWorldSnapshot,
    ParityReport, SyncCommand, SyncTolerance,
};
use blam_sim::bridge::match_state::MatchStateSnapshot;
use blam_sim::chud::orthonormalize_basis;
use blam_sim::geometry::{
    CollisionTriangle, CollisionWorld, KillVolumeBitset, MachineMotionState,
    PhantomLiftShape, PhantomLiftZone, SoftCeilingBarrier, SoftCeilingBitset, SoftCeilingKind,
    TriggerVolume, TriggerVolumeShape,
};
use blam_sim::hooks::{find_hook, HookCategory, HookModule, MJOLNIR_HOOKS};
use blam_sim::physics::VehiclePhysicsType;
use blam_sim::sandbox::{LivePhysicsState, PhysicsMode};
use blam_sim::sim_core::{
    RecordingHost, SimEngineCapabilities, SimEngineProfile, SimObject, SimSquad, SimulationWorld,
    SIM_TICK_RATE_HZ,
};
use blam_sim::survival::{GameOptionsMode, HAVOK_PROXIES_MAX_COUNT};
use blam_sim::theater::{
    build_synthetic_demo_film, evaluate_replay_upload_policy, inspect_saved_film_header,
    replay_film_in_world, FilmReplayConfig, FilmReplayReport, FilmStreamRecord,
    FilmTimelineEventKind, ReplayBookmark, ReplayBookmarkSet, ReplayUploadDecision,
    ReplayUploadPolicy, SavedFilmDocument, SavedFilmHeaderSummary, SavedFilmPlayerInfo,
};
use blam_sim::world::ObjectClass;
use clap::{Args, Subcommand};
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use flate2::Compression;
use serde::{Deserialize, Serialize};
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
        /// Path to a staged map directory (H1 Classic/MCC, H2 MCC, H3 MCC, Reach MCC, H4 MCC, or H2A MP).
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
    /// Export, compare, or apply a live UE5 runtime snapshot against a deterministic
    /// `SimulationWorld` (`G7.2`), optionally querying a `mjolnir-bridge` directory
    /// (`req_<id>.json` / `res_<id>.json`) without stalling.
    SyncBridge {
        /// Path to a staged map directory.
        dir: PathBuf,
        /// Number of 60 Hz simulation ticks to execute before snapshot sync.
        #[arg(long, default_value_t = 60)]
        ticks: u32,
        /// Deterministic LCG seed for `SimulationWorld`.
        #[arg(long, default_value_t = DEFAULT_SEED)]
        seed: u32,
        /// Optional input `LiveWorldSnapshot` JSON file to compare and apply.
        #[arg(long)]
        snapshot_in: Option<PathBuf>,
        /// Optional output path to write the `SimulationWorld` snapshot JSON.
        #[arg(long)]
        snapshot_out: Option<PathBuf>,
        /// Optional `mjolnir-bridge` IPC directory (`req_1.json` / `res_1.json`).
        #[arg(long)]
        bridge_dir: Option<PathBuf>,
        /// Position drift tolerance in Halo world units.
        #[arg(long, default_value_t = 0.05)]
        tolerance_wu: f32,
        /// Emit the full sync report as JSON.
        #[arg(long)]
        json: bool,
    },
    /// Query verified CU4 MJOLNIR Core hook and runtime patch targets from `blam-sim::hooks`.
    Hooks {
        /// Optional category filter (e.g. `ue5-bridge`, `multiplayer`, `megalo`, `forge`).
        #[arg(long)]
        category: Option<String>,
        /// Optional module filter (`dll` or `exe`).
        #[arg(long)]
        module: Option<String>,
        /// Emit matching hooks as JSON.
        #[arg(long)]
        json: bool,
    },
    /// Decode a binary `BM45` `Host[45]` match-state telemetry dump (`MatchStateSnapshot`).
    DecodeMatchState {
        /// Path to a binary `BM45` match-state file.
        input: PathBuf,
        /// Emit the decoded `MatchStateSnapshot` as JSON.
        #[arg(long)]
        json: bool,
    },
    /// Load a scenario descriptor (or staged directory) + BSP collision files into
    /// `SimulationWorld` and step `N` deterministic 60 Hz ticks.
    RunScenario {
        /// Path to a scenario JSON descriptor (`placement.json` / `.scenario`) or staged directory.
        scenario: PathBuf,
        /// Optional BSP collision file(s) (`.bin` `ce`/`pack16` or `.json` collision metadata).
        #[arg(long)]
        bsp: Vec<PathBuf>,
        /// Number of 60 Hz simulation ticks to execute (default: 60).
        #[arg(long, default_value_t = 60)]
        ticks: u32,
        /// Deterministic LCG seed for `SimulationWorld`.
        #[arg(long, default_value_t = DEFAULT_SEED)]
        seed: u32,
        /// Emit the simulation report as JSON.
        #[arg(long)]
        json: bool,
    },
    /// Inspect or gzip-package `.film` Theater replays with Hub size-tier checks.
    Replay {
        #[command(subcommand)]
        action: ReplayCommand,
    },
}

#[derive(Subcommand)]
pub enum ReplayCommand {
    /// Inspect a `.film` or `.film.gz` replay header, compression ratio, and Hub upload tier.
    Inspect {
        /// Path to a `.film` or `.film.gz` saved film.
        input: PathBuf,
        /// Evaluate automatic sharing with this size limit in MiB. Defaults to manual sharing.
        #[arg(long)]
        auto_limit_mb: Option<f64>,
        /// Match duration in ms used for minimum-duration policy check (default: 60000).
        #[arg(long, default_value_t = 60_000)]
        duration_ms: u32,
        /// Mark as a private match (disables automatic upload; allows optional share).
        #[arg(long)]
        private: bool,
        /// Emit the inspection report as JSON.
        #[arg(long)]
        json: bool,
    },
    /// Compress a `.film` into `.film.gz`, verify SHA-256, and emit Hub upload announcement JSON.
    Pack {
        /// Path to the uncompressed `.film` file.
        input: PathBuf,
        /// Output `.film.gz` path (defaults to `<input>.gz`).
        #[arg(long)]
        out: Option<PathBuf>,
        /// Host match ID (`16..=64` hex chars) linking this replay to `/matches/<id>`.
        #[arg(long)]
        match_id: Option<String>,
        /// Three-character map code (e.g. `BGL`).
        #[arg(long)]
        map_code: Option<String>,
        /// Game type slug (e.g. `slayer`, `ctf`).
        #[arg(long)]
        game_type: Option<String>,
        /// Match duration in ms.
        #[arg(long, default_value_t = 60_000)]
        duration_ms: u32,
        /// Optional JSON file containing bookmarks (`ReplayBookmarkSet` or `[ReplayBookmark]`).
        #[arg(long)]
        bookmarks: Option<PathBuf>,
        /// Evaluate automatic sharing with this size limit in MiB. Defaults to manual sharing.
        #[arg(long)]
        auto_limit_mb: Option<f64>,
        /// Treat as a private match (always optional manual share).
        #[arg(long)]
        private: bool,
        /// Emit the Hub announcement & pack telemetry as JSON.
        #[arg(long)]
        json: bool,
    },
    /// Replay a CU4 `.film` (or `.film.gz`) tick-by-tick inside `blam-sim::SimulationWorld`
    /// and report every triggered incident, weapon fire, Forge edit, and state digest.
    Play {
        /// Path to a `.film` or `.film.gz` saved film.
        input: PathBuf,
        /// Optional staged map directory (`stage_ir.json` + `bsp/collision_*.bin` + `placement.json`).
        #[arg(long)]
        staging: Option<PathBuf>,
        /// Maximum number of recorded ticks to replay (default: entire film).
        #[arg(long)]
        max_ticks: Option<u32>,
        /// Playback speed multiplier (`0.0..=3.0`, default: `1.0`).
        #[arg(long, default_value_t = 1.0)]
        speed: f32,
        /// Deterministic LCG seed for `SimulationWorld`.
        #[arg(long, default_value_t = DEFAULT_SEED)]
        seed: u32,
        /// Run a second independent replay pass and fail if SHA-256 digests diverge.
        #[arg(long)]
        verify_determinism: bool,
        /// Emit the full replay telemetry and chronological event timeline as JSON.
        #[arg(long)]
        json: bool,
    },
    /// Generate a CU4-spec synthetic demo `.film` (or `.film.gz`) for offline testing.
    Synth {
        /// Output `.film` (or `.film.gz`) path.
        out: PathBuf,
        /// Number of simulation update ticks to encode (default: 180 = 3.0 s @ 60 Hz).
        #[arg(long, default_value_t = 180)]
        ticks: u32,
        /// Scenario tag path stored inside the embedded `game_options`.
        #[arg(long, default_value = "levels\\multi\\bloodgulch\\bloodgulch")]
        scenario: String,
        /// Emit synthetic generation summary as JSON.
        #[arg(long)]
        json: bool,
    },
}

/// Decoded CU4 BLF & record summary attached when `inspect` opens a full `.film` container.
#[derive(Debug, Clone, Serialize)]
pub struct ReplayStreamSummary {
    pub scenario_path: String,
    pub length_in_ticks: i32,
    pub marker_count: usize,
    pub simulation_updates: usize,
    pub keyframes: usize,
    pub valid_keyframes: usize,
    pub has_eof: bool,
    pub players: Vec<SavedFilmPlayerInfo>,
}

/// Telemetry returned by `mjolnir sim replay inspect` / `pack`.
#[derive(Debug, Clone, Serialize)]
pub struct ReplayPackReport {
    pub input_path: String,
    pub output_path: Option<String>,
    pub raw_bytes: u64,
    pub compressed_bytes: u64,
    pub compression_ratio: f64,
    pub sha256: String,
    pub header: SavedFilmHeaderSummary,
    pub stream: Option<ReplayStreamSummary>,
    pub decision: ReplayUploadDecision,
    pub hub_announce: Value,
}

/// JSON-serializable view of one `blam_sim::hooks::HookEntry`.
#[derive(Debug, Clone, Serialize)]
pub struct HookReportEntry {
    pub id: String,
    pub module: String,
    pub category: String,
    pub rva: String,
    pub va: String,
    pub symbol: String,
    pub signature: String,
    pub safety: String,
    pub mjolnir_use_case: String,
    pub hazards: String,
}

/// Telemetry returned by `mjolnir sim run-scenario`.
#[derive(Debug, Clone, Serialize)]
pub struct RunScenarioReport {
    pub map_name: String,
    pub ticks_executed: u32,
    pub seed: u32,
    pub bsp_files_loaded: usize,
    pub collision_triangles: usize,
    pub live_objects: usize,
    pub live_players: usize,
    pub rigid_body_contacts_enabled: bool,
    pub state_digest_sha256: String,
}

/// Telemetry returned by `mjolnir sim sync-bridge`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncBridgeReport {
    pub map_name: String,
    pub ticks_executed: u32,
    pub bridge_status: String,
    pub sim_snapshot: LiveWorldSnapshot,
    pub parity: ParityReport,
    pub commands: Vec<SyncCommand>,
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
    pub engine_capabilities: GameCapabilities,
    pub ir_from_sidecar: bool,
    pub seed: u32,
    pub tick_rate_hz: u32,
    pub ticks_executed: u32,
    pub collision_bsp_files: usize,
    pub split_16bit_bsps: usize,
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
    pub lifts_loaded: usize,
    pub trigger_volumes_total: usize,
    pub kill_volumes_count: usize,
    pub safe_volumes_count: usize,
    pub soft_ceilings_count: usize,
    pub physics_props_count: usize,
    pub destructible_props_count: usize,
    pub moving_machines_count: usize,
    pub ai_squads_count: usize,
    pub ai_squad_initial_units: usize,
    pub ai_actors_spawned: usize,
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
                "  collision     {} BSP(s) ({} 16-bit/split), {} surface(s), {} BVH triangle(s)",
                report.collision_bsp_files,
                report.split_16bit_bsps,
                report.collision_surfaces,
                report.collision_triangles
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
            println!(
                "  zones / ai    {} lift(s), {} trigger vol(s) ({} kill, {} safe), {} soft ceiling(s), {} squad(s) ({} actors)",
                report.lifts_loaded,
                report.trigger_volumes_total,
                report.kill_volumes_count,
                report.safe_volumes_count,
                report.soft_ceilings_count,
                report.ai_squads_count,
                report.ai_actors_spawned
            );
            let cls: Vec<String> = report
                .spawned_by_class
                .iter()
                .map(|(k, v)| format!("{k}={v}"))
                .collect();
            println!(
                "  objects       {} live ({}; props={}, destructible={}, moving_mach={}; skipped_cap={}, skipped_invalid={}, in_bounds={})",
                report.spawned_objects_total,
                cls.join(", "),
                report.physics_props_count,
                report.destructible_props_count,
                report.moving_machines_count,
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
        SimCommand::SyncBridge {
            dir,
            ticks,
            seed,
            snapshot_in,
            snapshot_out,
            bridge_dir,
            tolerance_wu,
            json,
        } => {
            let (mut world, stage_report) = load_and_simulate_with_world(
                &dir,
                LoadConfig {
                    ticks,
                    seed,
                    spawn_players: 4,
                },
            )?;
            let mut sim_snapshot = export_sim_snapshot(&world, [0.0, 0.0, 0.0]);

            if let Some(out_path) = &snapshot_out {
                if let Some(parent) = out_path.parent() {
                    if !parent.as_os_str().is_empty() {
                        std::fs::create_dir_all(parent)
                            .with_context(|| format!("creating {}", parent.display()))?;
                    }
                }
                std::fs::write(out_path, serde_json::to_vec_pretty(&sim_snapshot)?)
                    .with_context(|| format!("writing {}", out_path.display()))?;
            }

            let tol = SyncTolerance {
                position_wu: tolerance_wu.max(0.0),
                ..SyncTolerance::default()
            };

            let (live_opt, bridge_status) = if let Some(in_path) = &snapshot_in {
                let bytes = std::fs::read(in_path)
                    .with_context(|| format!("reading {}", in_path.display()))?;
                let snap: LiveWorldSnapshot = serde_json::from_slice(&bytes)
                    .with_context(|| format!("parsing {}", in_path.display()))?;
                (Some(snap), "snapshot_in".to_string())
            } else if let Some(bdir) = &bridge_dir {
                query_bridge_snapshot(bdir, world.tick)?
            } else {
                (None, "export_only".to_string())
            };

            let (parity, commands) = if let Some(live) = live_opt {
                if live.origin_wu != sim_snapshot.origin_wu {
                    sim_snapshot = export_sim_snapshot(&world, live.origin_wu);
                }
                let parity = compare_world_snapshot(&sim_snapshot, &live, &tol);
                let commands = apply_live_snapshot(&mut world, &live, &tol);
                (parity, commands)
            } else {
                let parity = compare_world_snapshot(&sim_snapshot, &sim_snapshot, &tol);
                (parity, Vec::new())
            };

            let report = SyncBridgeReport {
                map_name: stage_report.map_name,
                ticks_executed: stage_report.ticks_executed,
                bridge_status,
                sim_snapshot,
                parity,
                commands,
            };

            if json {
                println!("{}", serde_json::to_string_pretty(&report)?);
            } else {
                println!(
                    "mjolnir sim sync-bridge: {} ({} ticks, status={})",
                    report.map_name, report.ticks_executed, report.bridge_status
                );
                println!(
                    "  actors={} machines={} within_tolerance={} max_drift_wu={:.4} commands={}",
                    report.sim_snapshot.actors.len(),
                    report.sim_snapshot.machines.len(),
                    report.parity.within_tolerance,
                    report.parity.max_position_drift_wu,
                    report.commands.len()
                );
            }
            Ok(())
        }
        SimCommand::Hooks {
            category,
            module,
            json,
        } => {
            let entries = collect_hooks(category.as_deref(), module.as_deref())?;
            if json {
                println!("{}", serde_json::to_string_pretty(&entries)?);
            } else {
                println!("mjolnir sim hooks: {} matching target(s)", entries.len());
                for h in &entries {
                    println!(
                        "  {:<32} {:<30} {:<18} {} ({}) [{}]",
                        h.id, h.module, h.category, h.rva, h.symbol, h.safety
                    );
                }
            }
            Ok(())
        }
        SimCommand::DecodeMatchState { input, json } => {
            let snap = decode_match_state_file(&input)?;
            if json {
                println!("{}", serde_json::to_string_pretty(&snap)?);
            } else {
                let skulls = snap.active_skull_indices();
                println!("mjolnir sim decode-match-state: {}", input.display());
                println!(
                    "  map={} mode={} difficulty={} end_reason={} net={}",
                    snap.map_or_variant_name,
                    snap.mode.as_str(),
                    snap.difficulty.as_str(),
                    snap.end_reason.as_str(),
                    snap.network_kind.as_str()
                );
                println!(
                    "  elapsed={}s tick_or_id={} prev={} active_skulls={:?}",
                    snap.elapsed_seconds,
                    snap.current_tick_or_id,
                    snap.previous_tick_or_id,
                    skulls
                );
            }
            Ok(())
        }
        SimCommand::RunScenario {
            scenario,
            bsp,
            ticks,
            seed,
            json,
        } => {
            if ticks > MAX_SIM_TICKS {
                bail!("--ticks {ticks} exceeds limit {MAX_SIM_TICKS}");
            }
            let report = run_scenario(&scenario, &bsp, ticks, seed)?;
            if json {
                println!("{}", serde_json::to_string_pretty(&report)?);
            } else {
                println!("mjolnir sim run-scenario: {}", report.map_name);
                println!(
                    "  ticks={} @ {} Hz (seed {:#010x}) bsp_files={} triangles={}",
                    report.ticks_executed,
                    SIM_TICK_RATE_HZ,
                    report.seed,
                    report.bsp_files_loaded,
                    report.collision_triangles
                );
                println!(
                    "  objects={} players={} rigid_body_contacts={} sha256={}",
                    report.live_objects,
                    report.live_players,
                    report.rigid_body_contacts_enabled,
                    report.state_digest_sha256
                );
            }
            Ok(())
        }
        SimCommand::Replay { action } => match action {
            ReplayCommand::Inspect {
                input,
                auto_limit_mb,
                duration_ms,
                private,
                json,
            } => {
                let policy = policy_from_auto_limit(auto_limit_mb)?;
                let report = inspect_replay_file(&input, duration_ms, !private, &policy)?;
                if json {
                    println!("{}", serde_json::to_string_pretty(&report)?);
                } else {
                    println!("mjolnir sim replay inspect: {}", report.input_path);
                    println!(
                        "  raw={} B  compressed={} B  ratio={:.2}x  magic={}  mode={:?}",
                        report.raw_bytes,
                        report.compressed_bytes,
                        report.compression_ratio,
                        report.header.magic_found,
                        report.header.film_mode
                    );
                    if let Some(st) = &report.stream {
                        println!(
                            "  blf={}  ticks={}  updates={}  keyframes={}/{} valid  markers={}  eof={}",
                            st.scenario_path,
                            st.length_in_ticks,
                            st.simulation_updates,
                            st.valid_keyframes,
                            st.keyframes,
                            st.marker_count,
                            st.has_eof
                        );
                        if !st.players.is_empty() {
                            println!("  players ({}):", st.players.len());
                            for p in &st.players {
                                let tag = p
                                    .service_tag
                                    .as_deref()
                                    .map(|s| format!(" [{s}]"))
                                    .unwrap_or_default();
                                println!(
                                    "    slot {:2}  {}{}  team={}  xuid=0x{:016x}  tick={}  ({})",
                                    p.slot, p.effective_name(), tag, p.team, p.xuid, p.first_seen_tick, p.source
                                );
                            }
                        }
                    }
                    println!(
                        "  sha256={}  decision={:?}",
                        report.sha256, report.decision
                    );
                }
                Ok(())
            }
            ReplayCommand::Pack {
                input,
                out,
                match_id,
                map_code,
                game_type,
                duration_ms,
                bookmarks,
                auto_limit_mb,
                private,
                json,
            } => {
                let policy = policy_from_auto_limit(auto_limit_mb)?;
                let out_path = out.unwrap_or_else(|| PathBuf::from(format!("{}.gz", input.display())));
                let report = pack_replay_file(
                    &input,
                    &out_path,
                    ReplayPackOptions {
                        host_match_id: match_id,
                        map_code,
                        game_type,
                        duration_ms,
                        bookmarks_path: bookmarks,
                        is_public_match: !private,
                        policy,
                    },
                )?;
                if json {
                    println!("{}", serde_json::to_string_pretty(&report)?);
                } else {
                    println!(
                        "mjolnir sim replay pack: {} -> {}",
                        report.input_path,
                        report.output_path.as_deref().unwrap_or("")
                    );
                    println!(
                        "  raw={} B -> compressed={} B ({:.2}x)  decision={:?}",
                        report.raw_bytes,
                        report.compressed_bytes,
                        report.compression_ratio,
                        report.decision
                    );
                    println!("  sha256={}", report.sha256);
                }
                Ok(())
            }
            ReplayCommand::Play {
                input,
                staging,
                max_ticks,
                speed,
                seed,
                verify_determinism,
                json,
            } => {
                let report = play_replay_file(
                    &input,
                    staging.as_deref(),
                    FilmReplayConfig {
                        max_ticks,
                        playback_speed: speed,
                        ..FilmReplayConfig::default()
                    },
                    seed,
                    verify_determinism,
                )?;
                if json {
                    println!("{}", serde_json::to_string_pretty(&report)?);
                } else {
                    println!("mjolnir sim replay play: {}", input.display());
                    println!(
                        "  scenario={}  rate={} Hz  ticks={}  keyframes={}/{} valid  eof={}",
                        report.scenario_path,
                        report.tick_rate,
                        report.updates_replayed,
                        report.valid_keyframes,
                        report.keyframes_seen,
                        report.has_eof
                    );
                    println!(
                        "  triggered: shots={}  incidents={}  sounds={}  effects={}  forge={}  queue_events={}  entities=+{}/~{}",
                        report.shots_fired,
                        report.incidents_triggered,
                        report.sounds_triggered,
                        report.effects_triggered,
                        report.forge_requests_applied,
                        report.queue_events_dispatched,
                        report.entity_creations,
                        report.entity_updates
                    );
                    println!(
                        "  world: tick={}  objects={}  players={}  digest={}",
                        report.final_sim_tick,
                        report.live_objects_end,
                        report.live_players_end,
                        report.state_digest_sha256
                    );
                    if !report.players.is_empty() {
                        println!("  players ({}):", report.players.len());
                        for p in &report.players {
                            let tag = p
                                .service_tag
                                .as_deref()
                                .map(|s| format!(" [{s}]"))
                                .unwrap_or_default();
                            let bot_flag = if p.is_bot_or_left { " [bot/left]" } else { "" };
                            println!(
                                "    slot {:2}  {}{}{}  team={}  xuid=0x{:016x}  seen_t={}  actions={}  shots={}  jumps={}",
                                p.slot,
                                p.effective_name(),
                                tag,
                                bot_flag,
                                p.team,
                                p.xuid,
                                p.first_seen_tick,
                                p.action_ticks,
                                p.shots_fired,
                                p.jumps
                            );
                        }
                    }
                    let notable: Vec<_> = report
                        .events
                        .iter()
                        .filter(|e| {
                            !matches!(
                                e.detail,
                                FilmTimelineEventKind::PlayerFire { .. }
                                    | FilmTimelineEventKind::SoundImpulse { .. }
                            )
                        })
                        .take(25)
                        .collect();
                    if !notable.is_empty() {
                        println!("  notable timeline events ({} shown):", notable.len());
                        for ev in notable {
                            println!("    t={:4}  {:?}", ev.tick, ev.detail);
                        }
                    }
                }
                Ok(())
            }
            ReplayCommand::Synth {
                out,
                ticks,
                scenario,
                json,
            } => {
                let rep = write_synthetic_demo_film(&out, ticks, &scenario)?;
                if json {
                    println!("{}", serde_json::to_string_pretty(&rep)?);
                } else {
                    println!(
                        "mjolnir sim replay synth: {} (ticks={} raw={} B -> file={} B)",
                        rep.output_path, rep.ticks, rep.raw_bytes, rep.written_bytes
                    );
                }
                Ok(())
            }
        },
    }
}

#[derive(Debug, Clone)]
pub struct ReplayPackOptions {
    pub host_match_id: Option<String>,
    pub map_code: Option<String>,
    pub game_type: Option<String>,
    pub duration_ms: u32,
    pub bookmarks_path: Option<PathBuf>,
    pub is_public_match: bool,
    pub policy: ReplayUploadPolicy,
}

fn policy_from_auto_limit(auto_limit_mb: Option<f64>) -> Result<ReplayUploadPolicy> {
    let mut policy = ReplayUploadPolicy::default();
    if let Some(mb) = auto_limit_mb {
        if !mb.is_finite() || mb < 0.0 {
            bail!("--auto-limit-mb must be finite and >= 0.0");
        }
        policy.auto_upload_max_bytes = (mb * 1024.0 * 1024.0).round() as u64;
        policy.auto_upload_enabled = mb > 0.0;
    }
    Ok(policy)
}

fn sha256_hex(bytes: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(bytes);
    format!("{:x}", h.finalize())
}

fn gzip_compress(raw: &[u8]) -> Result<Vec<u8>> {
    use std::io::Write;
    let mut enc = GzEncoder::new(Vec::new(), Compression::default());
    enc.write_all(raw)?;
    Ok(enc.finish()?)
}

/// Maximum decompressed `.film` payload accepted by `mjolnir sim replay` (256 MiB).
const MAX_REPLAY_DECOMPRESS_BYTES: u64 = 256 * 1024 * 1024;

fn read_film_raw_and_compressed(path: &Path) -> Result<(Vec<u8>, Vec<u8>)> {
    use std::io::Read;
    let file_bytes =
        std::fs::read(path).with_context(|| format!("reading replay {}", path.display()))?;
    if file_bytes.len() >= 2 && file_bytes[0] == 0x1f && file_bytes[1] == 0x8b {
        let dec = GzDecoder::new(file_bytes.as_slice());
        let mut raw = Vec::new();
        dec.take(MAX_REPLAY_DECOMPRESS_BYTES + 1)
            .read_to_end(&mut raw)
            .with_context(|| format!("gunzipping {}", path.display()))?;
        if (raw.len() as u64) > MAX_REPLAY_DECOMPRESS_BYTES {
            bail!(
                "decompressed replay {} exceeds {} MiB safety cap",
                path.display(),
                MAX_REPLAY_DECOMPRESS_BYTES / (1024 * 1024)
            );
        }
        Ok((raw, file_bytes))
    } else {
        let compressed = gzip_compress(&file_bytes)?;
        Ok((file_bytes, compressed))
    }
}

fn summarize_film_stream(raw: &[u8]) -> Option<ReplayStreamSummary> {
    let doc = SavedFilmDocument::parse(raw).ok()?;
    let players = doc.extract_players();
    let mut simulation_updates = 0usize;
    let mut keyframes = 0usize;
    let mut valid_keyframes = 0usize;
    for rec in &doc.records {
        match rec {
            FilmStreamRecord::SimulationUpdate(_) => simulation_updates += 1,
            FilmStreamRecord::GamestateHeader { hash_valid, .. } => {
                keyframes += 1;
                if *hash_valid {
                    valid_keyframes += 1;
                }
            }
            _ => {}
        }
    }
    Some(ReplayStreamSummary {
        scenario_path: doc.header.scenario_path,
        length_in_ticks: doc.header.length_in_ticks,
        marker_count: doc.header.markers.len(),
        simulation_updates,
        keyframes,
        valid_keyframes,
        has_eof: doc.has_eof,
        players,
    })
}

#[derive(Debug, Clone, Serialize)]
pub struct ReplaySynthReport {
    pub output_path: String,
    pub ticks: u32,
    pub raw_bytes: usize,
    pub written_bytes: usize,
}

/// Generates a CU4-spec synthetic `.film` (or `.film.gz` if `out` ends with `.gz`).
pub fn write_synthetic_demo_film(
    out: &Path,
    ticks: u32,
    scenario: &str,
) -> Result<ReplaySynthReport> {
    if ticks == 0 || ticks > MAX_SIM_TICKS {
        bail!("--ticks {ticks} must be in 1..={MAX_SIM_TICKS}");
    }
    let doc = build_synthetic_demo_film(ticks, scenario)
        .map_err(|e| anyhow::anyhow!("building synthetic film: {e}"))?;
    let raw = doc
        .encode()
        .map_err(|e| anyhow::anyhow!("encoding synthetic film: {e}"))?;
    if let Some(parent) = out.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("creating {}", parent.display()))?;
        }
    }
    let write_gz = out
        .extension()
        .and_then(|s| s.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("gz"));
    let out_bytes = if write_gz {
        gzip_compress(&raw)?
    } else {
        raw.clone()
    };
    std::fs::write(out, &out_bytes).with_context(|| format!("writing {}", out.display()))?;
    Ok(ReplaySynthReport {
        output_path: out.display().to_string(),
        ticks,
        raw_bytes: raw.len(),
        written_bytes: out_bytes.len(),
    })
}

/// Replays a `.film` or `.film.gz` inside [`SimulationWorld`], optionally grounded on `staging`.
pub fn play_replay_file(
    input: &Path,
    staging: Option<&Path>,
    cfg: FilmReplayConfig,
    seed: u32,
    verify_determinism: bool,
) -> Result<FilmReplayReport> {
    let (raw, _) = read_film_raw_and_compressed(input)?;
    let doc = SavedFilmDocument::parse(&raw)
        .map_err(|e| anyhow::anyhow!("parsing saved film {}: {e}", input.display()))?;

    let build_world = || -> Result<SimulationWorld> {
        if let Some(dir) = staging {
            let (w, _) = load_and_simulate_with_world(
                dir,
                LoadConfig {
                    ticks: 0,
                    seed,
                    spawn_players: 0,
                },
            )?;
            Ok(w)
        } else {
            Ok(SimulationWorld::new(GameOptionsMode::Multiplayer, seed))
        }
    };

    let mut world = build_world()?;
    let report = replay_film_in_world(&doc, &mut world, &cfg);
    if verify_determinism {
        let mut world2 = build_world()?;
        let report2 = replay_film_in_world(&doc, &mut world2, &cfg);
        if report.state_digest_sha256 != report2.state_digest_sha256 {
            bail!(
                "nondeterministic film replay digest: pass1={} vs pass2={}",
                report.state_digest_sha256,
                report2.state_digest_sha256
            );
        }
    }
    Ok(report)
}

/// Inspects a `.film` or `.film.gz` replay and classifies its Hub upload tier.
pub fn inspect_replay_file(
    input: &Path,
    duration_ms: u32,
    is_public_match: bool,
    policy: &ReplayUploadPolicy,
) -> Result<ReplayPackReport> {
    let (raw, compressed) = read_film_raw_and_compressed(input)?;
    let header = inspect_saved_film_header(&raw);
    let stream = summarize_film_stream(&raw);
    let raw_bytes = raw.len() as u64;
    let compressed_bytes = compressed.len() as u64;
    let compression_ratio = if compressed_bytes > 0 {
        raw_bytes as f64 / compressed_bytes as f64
    } else {
        0.0
    };
    let sha256 = sha256_hex(&compressed);
    let decision =
        evaluate_replay_upload_policy(compressed_bytes, duration_ms, is_public_match, policy);

    Ok(ReplayPackReport {
        input_path: input.display().to_string(),
        output_path: None,
        raw_bytes,
        compressed_bytes,
        compression_ratio,
        sha256: sha256.clone(),
        header,
        stream,
        decision,
        hub_announce: serde_json::json!({
            "encoding": "gzip",
            "raw_bytes": raw_bytes,
            "compressed_bytes": compressed_bytes,
            "sha256": sha256,
            "duration_ms": duration_ms,
            "auto_uploaded": decision.should_auto_upload(),
        }),
    })
}

/// Gzip-compresses a `.film` to `out_path` and emits a Hub `/api/v1/matches/replays` payload.
pub fn pack_replay_file(
    input: &Path,
    out_path: &Path,
    opts: ReplayPackOptions,
) -> Result<ReplayPackReport> {
    let (mut raw, _) = read_film_raw_and_compressed(input)?;
    mjolnir_film::prepare_share(&mut raw).map_err(anyhow::Error::msg)?;
    // Always create a fresh gzip header without an original filename or comment.
    let compressed = gzip_compress(&raw)?;
    if let Some(parent) = out_path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("creating {}", parent.display()))?;
        }
    }
    std::fs::write(out_path, &compressed)
        .with_context(|| format!("writing {}", out_path.display()))?;

    let header = inspect_saved_film_header(&raw);
    let stream = summarize_film_stream(&raw);
    let raw_bytes = raw.len() as u64;
    let compressed_bytes = compressed.len() as u64;
    let compression_ratio = if compressed_bytes > 0 {
        raw_bytes as f64 / compressed_bytes as f64
    } else {
        0.0
    };
    let sha256 = sha256_hex(&compressed);
    let decision = evaluate_replay_upload_policy(
        compressed_bytes,
        opts.duration_ms,
        opts.is_public_match,
        &opts.policy,
    );

    let bookmarks: Vec<ReplayBookmark> = if let Some(bpath) = &opts.bookmarks_path {
        let text = std::fs::read_to_string(bpath)
            .with_context(|| format!("reading bookmarks {}", bpath.display()))?;
        let raw_bms: Vec<ReplayBookmark> = if let Ok(set) = serde_json::from_str::<ReplayBookmarkSet>(&text) {
            set.bookmarks
        } else {
            serde_json::from_str::<Vec<ReplayBookmark>>(&text)
                .with_context(|| format!("parsing bookmarks {}", bpath.display()))?
        };
        let mut bounded = ReplayBookmarkSet::default();
        for bm in raw_bms {
            bounded.push_capped(bm);
        }
        bounded.bookmarks
    } else {
        Vec::new()
    };

    let film_name = format!("replay-{}.film", &sha256[..12]);
    let host_match_id = opts
        .host_match_id
        .unwrap_or_else(|| sha256[..32].to_string());
    let tick_count = ((opts.duration_ms as u64) * u64::from(header.tick_rate)) / 1000;

    let hub_announce = serde_json::json!({
        "host_match_id": host_match_id,
        "map_code": opts.map_code.unwrap_or_else(|| "BGL".into()),
        "game_type": opts.game_type.unwrap_or_else(|| "slayer".into()),
        "film_name": film_name,
        "encoding": "gzip",
        "raw_bytes": raw_bytes,
        "compressed_bytes": compressed_bytes,
        "sha256": sha256,
        "duration_ms": opts.duration_ms,
        "tick_count": tick_count,
        "tick_rate": header.tick_rate,
        "auto_uploaded": decision.should_auto_upload(),
        "bookmarks": bookmarks,
    });

    Ok(ReplayPackReport {
        input_path: input.display().to_string(),
        output_path: Some(out_path.display().to_string()),
        raw_bytes,
        compressed_bytes,
        compression_ratio,
        sha256,
        header,
        stream,
        decision,
        hub_announce,
    })
}

/// Filters `blam_sim::hooks::MJOLNIR_HOOKS` by optional category slug and module (`dll`/`exe`).
pub fn collect_hooks(
    category: Option<&str>,
    module: Option<&str>,
) -> Result<Vec<HookReportEntry>> {
    let cat_filter = match category {
        Some(c) => Some(
            HookCategory::from_slug(c)
                .ok_or_else(|| anyhow::anyhow!("unknown hook category {c:?}"))?,
        ),
        None => None,
    };
    let mod_filter = match module {
        Some(m) => {
            let norm = m.trim().to_ascii_lowercase();
            match norm.as_str() {
                "dll" | "sim" | "halosimulation_tag_release.dll" => {
                    Some(HookModule::SimulationDll)
                }
                "exe" | "host" | "ue5" | "halocampaignedvolved.exe" => {
                    Some(HookModule::Ue5HostExe)
                }
                _ => bail!("unknown hook module {m:?} (expected 'dll' or 'exe')"),
            }
        }
        None => None,
    };

    let _ = find_hook; // ensure symbol remains linked
    let entries = MJOLNIR_HOOKS
        .iter()
        .filter(|h| cat_filter.is_none_or(|c| h.category == c))
        .filter(|h| mod_filter.is_none_or(|m| h.module == m))
        .map(|h| {
            let pin = match h.module {
                HookModule::SimulationDll => blam_sim::build_pin::CU4,
                HookModule::Ue5HostExe => blam_sim::build_pin::CU4_HOST_EXE,
            };
            HookReportEntry {
                id: h.id.to_string(),
                module: h.module.as_str().to_string(),
                category: h.category.slug().to_string(),
                rva: format!("{:#010x}", h.rva),
                va: format!("{:#018x}", pin.va(h.rva)),
                symbol: h.symbol.to_string(),
                signature: h.signature.to_string(),
                safety: h.safety.as_str().to_string(),
                mjolnir_use_case: h.mjolnir_use_case.to_string(),
                hazards: h.hazards.to_string(),
            }
        })
        .collect();
    Ok(entries)
}

/// Decodes a binary `BM45` match-state telemetry dump from disk.
pub fn decode_match_state_file(path: &Path) -> Result<MatchStateSnapshot> {
    let bytes = std::fs::read(path).with_context(|| format!("reading {}", path.display()))?;
    MatchStateSnapshot::from_wire_bytes(&bytes)
        .ok_or_else(|| anyhow::anyhow!("{}: invalid BM45 match-state payload", path.display()))
}

fn load_single_bsp_triangles(path: &Path, out: &mut Vec<CollisionTriangle>) -> Result<usize> {
    if !path.is_file() {
        bail!("{}: BSP collision file not found", path.display());
    }
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| s.to_ascii_lowercase());
    if ext.as_deref() == Some("json") {
        let text =
            std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
        let meta: Value =
            serde_json::from_str(&text).with_context(|| format!("parsing {}", path.display()))?;
        if let Some(tris) = meta.get("triangles").and_then(Value::as_array) {
            let mut added = 0usize;
            for tv in tris {
                if let (Some(v0), Some(v1), Some(v2)) = (
                    json_vec3(tv.get("v0")),
                    json_vec3(tv.get("v1")),
                    json_vec3(tv.get("v2")),
                ) {
                    let tri = CollisionTriangle {
                        v0,
                        v1,
                        v2,
                        material_index: tv
                            .get("material_index")
                            .and_then(Value::as_u64)
                            .unwrap_or(0) as u16,
                        double_sided: tv
                            .get("double_sided")
                            .and_then(Value::as_bool)
                            .unwrap_or(true),
                    };
                    if tri.is_valid() && out.len() < MAX_COLLISION_TRIANGLES {
                        out.push(tri);
                        added += 1;
                    }
                }
            }
            return Ok(added);
        }
        let bin_path = meta
            .get("bin")
            .and_then(Value::as_str)
            .map(|rel| path.parent().unwrap_or_else(|| Path::new(".")).join(rel))
            .unwrap_or_else(|| path.with_extension("bin"));
        return load_single_bsp_triangles(&bin_path, out);
    }

    let bytes = std::fs::read(path).with_context(|| format!("reading {}", path.display()))?;
    let col = if let Ok(parsed) = ce::parse_bin(&bytes) {
        parsed
    } else {
        parse_pack16_bin(&bytes)
            .with_context(|| format!("parsing collision BSP {}", path.display()))?
    };
    Ok(triangulate_ce_collision(&col, out, MAX_COLLISION_TRIANGLES))
}

/// Executes a standalone `.scenario`/JSON descriptor or staged directory against explicit
/// `.structure_bsp` / collision BSP files inside `SimulationWorld`.
pub fn run_scenario(
    scenario: &Path,
    bsp_paths: &[PathBuf],
    ticks: u32,
    seed: u32,
) -> Result<RunScenarioReport> {
    if ticks > MAX_SIM_TICKS {
        bail!("ticks {ticks} exceeds maximum {MAX_SIM_TICKS}");
    }
    if scenario.is_dir() && bsp_paths.is_empty() {
        let (world, rep) = load_and_simulate_with_world(
            scenario,
            LoadConfig {
                ticks,
                seed,
                spawn_players: 4,
            },
        )?;
        return Ok(RunScenarioReport {
            map_name: rep.map_name,
            ticks_executed: rep.ticks_executed,
            seed: rep.seed,
            bsp_files_loaded: rep.collision_bsp_files,
            collision_triangles: rep.collision_triangles,
            live_objects: world.objects.len(),
            live_players: world.players.len(),
            rigid_body_contacts_enabled: world.enable_rigid_body_contacts,
            state_digest_sha256: rep.state_digest_sha256,
        });
    }

    let text = std::fs::read_to_string(scenario)
        .with_context(|| format!("reading {}", scenario.display()))?;
    let doc: Value = serde_json::from_str(&text)
        .with_context(|| format!("parsing {}", scenario.display()))?;
    let map_name = doc
        .get("map_name")
        .and_then(Value::as_str)
        .unwrap_or_else(|| {
            scenario
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("scenario")
        })
        .to_string();
    let game_mode = doc
        .get("game_mode")
        .and_then(Value::as_str)
        .map(map_game_mode)
        .unwrap_or(GameOptionsMode::Multiplayer);

    let mut tris = Vec::new();
    let mut bsp_files_loaded = 0usize;
    let base_dir = scenario.parent().unwrap_or_else(|| Path::new("."));
    if let Some(arr) = doc.get("bsps").and_then(Value::as_array) {
        for entry in arr {
            if let Some(rel) = entry.as_str() {
                let p = base_dir.join(rel);
                if p.is_file() {
                    let _ = load_single_bsp_triangles(&p, &mut tris)?;
                    bsp_files_loaded += 1;
                }
            }
        }
    }
    for explicit in bsp_paths {
        let _ = load_single_bsp_triangles(explicit, &mut tris)?;
        bsp_files_loaded += 1;
    }

    let mut world = SimulationWorld::new(game_mode, seed);
    world.collision = CollisionWorld::build(tris);

    if let Some(starts) = doc.get("player_starts").and_then(Value::as_array) {
        for (idx, s) in starts.iter().take(MAX_PLAYERS).enumerate() {
            if let Some(pos) = json_vec3(s.get("pos").or(Some(s))) {
                let biped = SimObject::new(ObjectClass::Biped, 0x1000 + idx as u32, pos);
                if let Some(uh) = world.spawn_object(biped) {
                    let team = s.get("team").and_then(Value::as_i64).unwrap_or(0) as i8;
                    let _ = world.spawn_player(Some(idx as u8), team, uh);
                }
            }
        }
    }
    if let Some(objs) = doc.get("objects").and_then(Value::as_array) {
        for (idx, o) in objs.iter().enumerate() {
            let Some(pos) = json_vec3(o.get("pos")) else {
                continue;
            };
            let class_str = o
                .get("class")
                .and_then(Value::as_str)
                .unwrap_or("crate");
            let class = match class_str {
                "biped" => ObjectClass::Biped,
                "vehicle" => ObjectClass::Vehicle,
                "weapon" => ObjectClass::Weapon,
                "equipment" => ObjectClass::Equipment,
                "scenery" => ObjectClass::Scenery,
                _ => ObjectClass::Crate,
            };
            let mut obj = SimObject::new(class, 0x2000 + idx as u32, pos);
            if let Some(vel) = json_vec3(o.get("vel")) {
                obj.velocity = vel;
            }
            if let Some(mass) = o.get("mass").and_then(Value::as_f64) {
                if mass.is_finite() && mass > 0.0 {
                    obj.mass = mass as f32;
                }
            }
            if let Some(radius) = o.get("radius").and_then(Value::as_f64) {
                if radius.is_finite() && radius > 0.0 {
                    obj.bounding_radius = radius as f32;
                }
            }
            let _ = world.spawn_object(obj);
        }
    }

    let mut host = RecordingHost::default();
    for _ in 0..ticks {
        world.step(&mut host);
    }

    Ok(RunScenarioReport {
        map_name,
        ticks_executed: world.tick,
        seed,
        bsp_files_loaded,
        collision_triangles: world.collision.triangle_count(),
        live_objects: world.objects.len(),
        live_players: world.players.len(),
        rigid_body_contacts_enabled: world.enable_rigid_body_contacts,
        state_digest_sha256: compute_state_digest(&world, &host),
    })
}

/// Non-stalling query against a `mjolnir-bridge` IPC directory (`req_1.json` / `res_1.json`).
fn query_bridge_snapshot(
    bridge_dir: &Path,
    tick: u32,
) -> Result<(Option<LiveWorldSnapshot>, String)> {
    std::fs::create_dir_all(bridge_dir)
        .with_context(|| format!("creating {}", bridge_dir.display()))?;
    let req_path = bridge_dir.join("req_1.json");
    let res_path = bridge_dir.join("res_1.json");
    let req = serde_json::json!({
        "id": "1",
        "op": "snapshot",
        "tick": tick,
    });
    std::fs::write(&req_path, serde_json::to_vec_pretty(&req)?)
        .with_context(|| format!("writing {}", req_path.display()))?;

    for attempt in 0..3 {
        if res_path.is_file() {
            let bytes = std::fs::read(&res_path)
                .with_context(|| format!("reading {}", res_path.display()))?;
            if let Ok(snap) = serde_json::from_slice::<LiveWorldSnapshot>(&bytes) {
                return Ok((Some(snap), "bridge_response".to_string()));
            }
            let val: Value = serde_json::from_slice(&bytes)
                .with_context(|| format!("parsing {}", res_path.display()))?;
            if let Some(res_val) = val.get("result") {
                let snap: LiveWorldSnapshot = serde_json::from_value(res_val.clone())
                    .context("parsing bridge response result as LiveWorldSnapshot")?;
                return Ok((Some(snap), "bridge_response".to_string()));
            }
            return Ok((None, "bridge_invalid_response".to_string()));
        }
        if attempt < 2 {
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }
    Ok((None, "bridge_no_response".to_string()))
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
    h.update(b"mjolnir-sim-staging-v2\0");
    h.update([world.engine_profile as u8]);
    h.update(world.tick.to_le_bytes());
    h.update(world.rng.seed.to_le_bytes());
    h.update((world.collision.triangle_count() as u64).to_le_bytes());
    h.update((world.objects.len() as u64).to_le_bytes());
    h.update((world.players.len() as u64).to_le_bytes());
    h.update((world.actors.len() as u64).to_le_bytes());
    h.update((world.squads.len() as u64).to_le_bytes());
    h.update((world.lift_zones.len() as u64).to_le_bytes());
    h.update((world.trigger_volumes.len() as u64).to_le_bytes());
    h.update((world.soft_ceiling_barriers.len() as u64).to_le_bytes());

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
        for c in o.up {
            h.update(canonical_f32_bits(c).to_le_bytes());
        }
        for c in o.velocity {
            h.update(canonical_f32_bits(c).to_le_bytes());
        }
        h.update(canonical_f32_bits(o.mass).to_le_bytes());
        h.update(canonical_f32_bits(o.body_vitality).to_le_bytes());
        h.update(canonical_f32_bits(o.shield_vitality).to_le_bytes());
        if let Some(dev) = o.device_state {
            h.update([1u8, u8::from(dev.operates_automatically)]);
            h.update(canonical_f32_bits(dev.power).to_le_bytes());
            h.update(canonical_f32_bits(dev.position).to_le_bytes());
            h.update(canonical_f32_bits(dev.target_position).to_le_bytes());
        } else {
            h.update([0u8]);
        }
        if let Some(m) = &o.machine_motion {
            h.update([1u8]);
            h.update(canonical_f32_bits(m.phase_secs).to_le_bytes());
            h.update(canonical_f32_bits(m.current_angle_deg).to_le_bytes());
        } else {
            h.update([0u8]);
        }
    }

    let mut actors: Vec<_> = world.actors.iter().map(|(dh, a)| (dh.0, a)).collect();
    actors.sort_by_key(|(dh, _)| *dh);
    for (dh, a) in actors {
        h.update(dh.to_le_bytes());
        h.update(a.unit_handle.0.to_le_bytes());
        h.update(a.squad_index.to_le_bytes());
        h.update([a.team as u8, u8::from(a.uses_havok_proxy)]);
    }

    let mut squads: Vec<_> = world.squads.iter().map(|(dh, s)| (dh.0, s)).collect();
    squads.sort_by_key(|(dh, _)| *dh);
    for (dh, s) in squads {
        h.update(dh.to_le_bytes());
        h.update(s.name.as_bytes());
        h.update((s.initial_count as u64).to_le_bytes());
        h.update((s.spawned_actors as u64).to_le_bytes());
    }

    h.update((host.ticks_seen.len() as u64).to_le_bytes());
    h.update((host.object_syncs.len() as u64).to_le_bytes());
    h.update((host.observer_snapshots.len() as u64).to_le_bytes());
    h.update((host.flush_count as u64).to_le_bytes());
    let digest = h.finalize();
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

fn map_engine_profile(profile: EngineProfile) -> SimEngineProfile {
    match profile {
        EngineProfile::Halo1Classic => SimEngineProfile::Halo1Classic,
        EngineProfile::Halo1Mcc => SimEngineProfile::Halo1Mcc,
        EngineProfile::Halo2Classic => SimEngineProfile::Halo2Classic,
        EngineProfile::Halo2Mcc => SimEngineProfile::Halo2Mcc,
        EngineProfile::Halo3Mcc => SimEngineProfile::Halo3Mcc,
        EngineProfile::Halo3OdstMcc => SimEngineProfile::Halo3OdstMcc,
        EngineProfile::HaloReachMcc => SimEngineProfile::HaloReachMcc,
        EngineProfile::Halo4Mcc => SimEngineProfile::Halo4Mcc,
        EngineProfile::Halo2AnniversaryMcc => SimEngineProfile::Halo2AnniversaryMcc,
    }
}

fn map_engine_capabilities(profile: EngineProfile, caps: &GameCapabilities) -> SimEngineCapabilities {
    let is_post_ce = !matches!(
        profile,
        EngineProfile::Halo1Classic | EngineProfile::Halo1Mcc
    );
    let supports_soft_ceilings = matches!(
        profile,
        EngineProfile::Halo3Mcc
            | EngineProfile::Halo3OdstMcc
            | EngineProfile::HaloReachMcc
            | EngineProfile::Halo4Mcc
            | EngineProfile::Halo2AnniversaryMcc
    );
    SimEngineCapabilities {
        supports_multi_bsp: true,
        supports_instanced_geometry: caps.supports_instanced_geometry,
        supports_decorators: caps.supports_decorators,
        supports_jmad_codecs: caps.supports_jmad_codecs,
        supports_play_zone_resources: caps.supports_play_zone_resources,
        supports_phantom_lifts: is_post_ce,
        supports_soft_ceilings,
    }
}

fn map_game_mode(map_type: &str) -> GameOptionsMode {
    let lower = map_type.to_ascii_lowercase();
    if lower.contains("campaign") || lower.contains("single") {
        GameOptionsMode::Campaign
    } else if lower.contains("survival") || lower.contains("firefight") {
        GameOptionsMode::Survival
    } else {
        GameOptionsMode::Multiplayer
    }
}

fn ce_rotate(rot: [f32; 3], v: [f32; 3]) -> [f32; 3] {
    let (cy, sy) = (rot[0].cos(), rot[0].sin());
    let (cp, sp) = (rot[1].cos(), rot[1].sin());
    let (cr, sr) = (rot[2].cos(), rot[2].sin());
    let x1 = cy * v[0] - sy * v[1];
    let y1 = sy * v[0] + cy * v[1];
    let z1 = v[2];
    let x2 = cp * x1 - sp * z1;
    let y2 = y1;
    let z2 = sp * x1 + cp * z1;
    [x2, cr * y2 - sr * z2, sr * y2 + cr * z2]
}

fn normalize_vec3(v: [f32; 3], fallback: [f32; 3]) -> [f32; 3] {
    let len_sq = v[0] * v[0] + v[1] * v[1] + v[2] * v[2];
    if len_sq.is_finite() && len_sq > 1e-12 {
        let inv = 1.0 / len_sq.sqrt();
        [v[0] * inv, v[1] * inv, v[2] * inv]
    } else {
        fallback
    }
}

fn json_vec2(v: Option<&Value>) -> Option<[f32; 2]> {
    let arr = v?.as_array()?;
    if arr.len() < 2 {
        return None;
    }
    let out = [arr[0].as_f64()? as f32, arr[1].as_f64()? as f32];
    out.iter().all(|c| c.is_finite()).then_some(out)
}

fn json_vec4(v: Option<&Value>) -> Option<[f32; 4]> {
    let arr = v?.as_array()?;
    if arr.len() < 4 {
        return None;
    }
    let out = [
        arr[0].as_f64()? as f32,
        arr[1].as_f64()? as f32,
        arr[2].as_f64()? as f32,
        arr[3].as_f64()? as f32,
    ];
    out.iter().all(|c| c.is_finite()).then_some(out)
}

fn merge_bounds(world_bounds: &mut Option<[f32; 6]>, cand: [f32; 6]) {
    if cand.iter().all(|v| v.is_finite()) && cand[0] < cand[1] && cand[2] < cand[3] && cand[4] < cand[5]
    {
        *world_bounds = Some(match *world_bounds {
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

/// Element sizes for packed 16-bit Meteorite collision `.bin` tables (`pack16` / `unpack16`).
const PACK16_SIZES: [usize; 8] = [8, 16, 8, 4, 16, 14, 12, 16];

fn parse_pack16_bin(bin: &[u8]) -> Result<ce::Collision> {
    let mut at = 0usize;
    let mut slices: [&[u8]; 8] = [&[]; 8];
    for (slot, &elem_size) in PACK16_SIZES.iter().enumerate() {
        let hdr = bin
            .get(at..at + 4)
            .ok_or_else(|| anyhow::anyhow!("pack16 collision.bin truncated before array {slot}"))?;
        let count = u32::from_le_bytes(hdr.try_into().unwrap()) as usize;
        at += 4;
        let byte_len = count
            .checked_mul(elem_size)
            .ok_or_else(|| anyhow::anyhow!("pack16 array {slot} size overflow"))?;
        let body = bin
            .get(at..at + byte_len)
            .ok_or_else(|| anyhow::anyhow!("pack16 collision.bin truncated in array {slot}"))?;
        slices[slot] = body;
        at += byte_len;
    }
    if at != bin.len() {
        bail!("pack16 collision.bin has {} trailing byte(s)", bin.len() - at);
    }
    let tables = unpack16::Tables {
        bsp3d_nodes: slices[0],
        planes: slices[1],
        leaves: slices[2],
        bsp2d_references: slices[3],
        bsp2d_nodes: slices[4],
        surfaces: slices[5],
        edges: slices[6],
        vertices: slices[7],
    };
    let (col, _) = unpack16::unpack(&tables).map_err(|e| anyhow::anyhow!("{e}"))?;
    Ok(col)
}

struct CollisionSourceCandidate {
    json_path: Option<PathBuf>,
    bin_path: Option<PathBuf>,
    split_hint: bool,
}

struct LoadedCollision {
    triangles: Vec<CollisionTriangle>,
    bsp_files: usize,
    split_16bit_bsps: usize,
    surfaces: usize,
}

fn load_collision_bsps(
    dir: &Path,
    ir_doc: &StagedLevelIr,
    world_bounds: &mut Option<[f32; 6]>,
) -> Result<LoadedCollision> {
    let mut seen_keys: BTreeSet<String> = BTreeSet::new();
    let mut candidates: Vec<CollisionSourceCandidate> = Vec::new();

    let mut push_candidate = |json_rel: Option<String>, bin_rel: Option<String>, split_hint: bool| {
        if candidates.len() >= MAX_COLLISION_BSPS {
            return;
        }
        let json_path = json_rel
            .as_deref()
            .map(|r| dir.join(r))
            .filter(|p| p.is_file());
        let bin_path = bin_rel
            .as_deref()
            .map(|r| dir.join(r))
            .filter(|p| p.is_file());
        if json_path.is_none() && bin_path.is_none() {
            return;
        }
        let key = json_rel
            .or(bin_rel)
            .unwrap_or_default()
            .replace('\\', "/");
        if seen_keys.insert(key) {
            candidates.push(CollisionSourceCandidate {
                json_path,
                bin_path,
                split_hint,
            });
        }
    };

    for bsp in &ir_doc.bsps {
        push_candidate(
            bsp.collision_json.clone(),
            bsp.collision_bin.clone(),
            bsp.split_required_16bit,
        );
    }

    for i in 0..MAX_COLLISION_BSPS {
        let j_rel = format!("bsp/collision_{i}.json");
        let b_rel = format!("bsp/collision_{i}.bin");
        push_candidate(Some(j_rel), Some(b_rel), false);
        for prefix in ["part", "split"] {
            for p in 0..16 {
                let sj = format!("bsp/collision_{i}_{prefix}_{p}.json");
                let sb = format!("bsp/collision_{i}_{prefix}_{p}.bin");
                if !dir.join(&sj).is_file() && !dir.join(&sb).is_file() {
                    break;
                }
                push_candidate(Some(sj), Some(sb), true);
            }
        }
    }

    let mut triangles = Vec::new();
    let mut bsp_files = 0usize;
    let mut split_16bit_bsps = 0usize;
    let mut surfaces = 0usize;

    for cand in candidates.into_iter().take(MAX_COLLISION_BSPS) {
        let (col, is_split_or_16bit) = if let Some(ref json_path) = cand.json_path {
            let text = std::fs::read_to_string(json_path)
                .with_context(|| format!("reading {}", json_path.display()))?;
            let meta: Value = serde_json::from_str(&text)
                .with_context(|| format!("parsing {}", json_path.display()))?;
            let layout = meta
                .get("layout")
                .and_then(Value::as_str)
                .unwrap_or("ce_pc_v7");
            if let (Some(lo), Some(hi)) = (
                json_vec3(meta.pointer("/world_bounds/min")),
                json_vec3(meta.pointer("/world_bounds/max")),
            ) {
                merge_bounds(world_bounds, [lo[0], hi[0], lo[1], hi[1], lo[2], hi[2]]);
            }
            let resolved_bin = meta
                .get("bin")
                .and_then(Value::as_str)
                .map(|rel| dir.join(rel))
                .filter(|p| p.is_file())
                .or_else(|| {
                    let sib = json_path.with_extension("bin");
                    sib.is_file().then_some(sib)
                })
                .or(cand.bin_path.clone())
                .ok_or_else(|| {
                    anyhow::anyhow!("missing collision .bin sibling for {}", json_path.display())
                })?;
            let bytes = std::fs::read(&resolved_bin)
                .with_context(|| format!("reading {}", resolved_bin.display()))?;
            match layout {
                "ce_pc_v7" => {
                    let parsed = ce::parse_bin(&bytes)
                        .map_err(|e| anyhow::anyhow!("parsing {}: {e}", resolved_bin.display()))?;
                    let split = cand.split_hint || parsed.fits_16bit().is_err();
                    (parsed, split)
                }
                "meteorite_16bit" | "pack16" | "split_16bit" => {
                    let parsed = parse_pack16_bin(&bytes).with_context(|| {
                        format!("parsing 16-bit collision {}", resolved_bin.display())
                    })?;
                    (parsed, true)
                }
                other => bail!("unsupported collision layout {other:?} in {}", json_path.display()),
            }
        } else if let Some(ref bin_path) = cand.bin_path {
            let bytes = std::fs::read(bin_path)
                .with_context(|| format!("reading {}", bin_path.display()))?;
            if let Ok(parsed) = ce::parse_bin(&bytes) {
                let split = cand.split_hint || parsed.fits_16bit().is_err();
                (parsed, split)
            } else {
                let parsed = parse_pack16_bin(&bytes)
                    .with_context(|| format!("parsing collision {}", bin_path.display()))?;
                (parsed, true)
            }
        } else {
            continue;
        };

        bsp_files += 1;
        if is_split_or_16bit {
            split_16bit_bsps += 1;
        }
        if let Some(b) = col.bounds() {
            merge_bounds(
                world_bounds,
                [b.min[0], b.max[0], b.min[1], b.max[1], b.min[2], b.max[2]],
            );
        }
        surfaces += triangulate_ce_collision(&col, &mut triangles, MAX_COLLISION_TRIANGLES);
    }

    Ok(LoadedCollision {
        triangles,
        bsp_files,
        split_16bit_bsps,
        surfaces,
    })
}

fn transform_phantom_lift(
    base_name: &str,
    pos: [f32; 3],
    rot: [f32; 3],
    scale: f32,
    ph: &Value,
) -> Option<PhantomLiftZone> {
    let s = if scale.is_finite() && scale > 0.01 {
        scale
    } else {
        1.0
    };
    let xform_pt = |p: [f32; 3]| -> [f32; 3] {
        let r = ce_rotate(rot, p);
        [pos[0] + s * r[0], pos[1] + s * r[1], pos[2] + s * r[2]]
    };

    let shape_val = ph.get("shape")?;
    let shape = if let Some(pill) = shape_val.get("pill").and_then(Value::as_array) {
        if pill.len() < 2 {
            return None;
        }
        let a = xform_pt(json_vec3(pill.first())?);
        let b = xform_pt(json_vec3(pill.get(1))?);
        let radius = shape_val.get("radius").and_then(Value::as_f64)? as f32 * s;
        if !radius.is_finite() || radius <= 0.0 {
            return None;
        }
        PhantomLiftShape::Pill { a, b, radius }
    } else if let Some(planes_arr) = shape_val.get("planes").and_then(Value::as_array) {
        let mut planes = Vec::with_capacity(planes_arr.len());
        for plv in planes_arr {
            let pl = json_vec4(Some(plv))?;
            let nw = normalize_vec3(ce_rotate(rot, [pl[0], pl[1], pl[2]]), [0.0, 0.0, 1.0]);
            let dw = s * pl[3] - (nw[0] * pos[0] + nw[1] * pos[1] + nw[2] * pos[2]);
            if !dw.is_finite() {
                return None;
            }
            planes.push([nw[0], nw[1], nw[2], dw]);
        }
        if planes.is_empty() {
            return None;
        }
        PhantomLiftShape::Planes { planes }
    } else {
        return None;
    };

    let bounds = if let Some(b_arr) = shape_val.get("bounds").and_then(Value::as_array) {
        if b_arr.len() >= 2 {
            let bc = json_vec3(b_arr.first()).map(xform_pt).unwrap_or(pos);
            let br = b_arr.get(1).and_then(Value::as_f64).unwrap_or(0.0) as f32 * s;
            [bc[0], bc[1], bc[2], if br.is_finite() { br.max(0.0) } else { 0.0 }]
        } else {
            [pos[0], pos[1], pos[2], 0.0]
        }
    } else {
        [pos[0], pos[1], pos[2], 0.0]
    };

    let origin = json_vec3(ph.get("origin")).map(xform_pt).unwrap_or(pos);
    let forward = json_vec3(ph.get("forward"))
        .map(|f| normalize_vec3(ce_rotate(rot, f), [0.0, 0.0, 1.0]))
        .unwrap_or([0.0, 0.0, 1.0]);
    let center = json_vec2(ph.get("center")).unwrap_or([0.0, 0.0]);
    let axis = json_vec2(ph.get("axis")).unwrap_or([0.0, 0.0]);
    let direction = json_vec2(ph.get("direction")).unwrap_or([0.0, 0.0]);
    let negates_gravity = ph
        .get("negates_gravity")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let marker = ph.get("marker").and_then(Value::as_str).unwrap_or("");
    let name = if marker.is_empty() {
        base_name.to_string()
    } else {
        format!("{base_name}:{marker}")
    };

    Some(PhantomLiftZone {
        name,
        shape,
        bounds,
        origin,
        forward,
        center,
        axis,
        direction,
        negates_gravity,
    })
}

fn load_lifts(placement: Option<&Value>) -> Vec<PhantomLiftZone> {
    let mut zones = Vec::new();
    let Some(doc) = placement else {
        return zones;
    };
    let mut ingest_lift_obj = |obj: &Value| {
        let Some(pos) = json_vec3(obj.get("pos")) else {
            return;
        };
        let rot = json_vec3(obj.get("rot")).unwrap_or([0.0; 3]);
        let scale = obj.get("scale").and_then(Value::as_f64).unwrap_or(1.0) as f32;
        let asset = obj.get("asset").and_then(Value::as_str).unwrap_or("lift");
        if let Some(phantoms) = obj.get("phantoms").and_then(Value::as_array) {
            for ph in phantoms {
                if let Some(zone) = transform_phantom_lift(asset, pos, rot, scale, ph) {
                    zones.push(zone);
                }
            }
        } else if let Some(h2_lift) = obj.get("h2_lift").filter(|v| v.is_object()) {
            if let Some(zone) = transform_phantom_lift(asset, pos, rot, scale, h2_lift) {
                zones.push(zone);
            }
        }
    };

    if let Some(lifts) = doc.get("lifts").and_then(Value::as_array) {
        for l in lifts {
            ingest_lift_obj(l);
        }
    }
    if let Some(entries) = doc.get("entries").and_then(Value::as_array) {
        for e in entries {
            let is_lift_entry = e.get("kind").and_then(Value::as_str) == Some("lift")
                || e.get("h2_lift").is_some_and(|v| !v.is_null());
            if is_lift_entry {
                ingest_lift_obj(e);
            }
        }
    }
    zones
}

fn load_trigger_volumes(
    ir_doc: &StagedLevelIr,
    placement: Option<&Value>,
    world: &mut SimulationWorld,
) -> (usize, usize) {
    let mut kill_count = 0usize;
    let mut safe_count = 0usize;
    let mut next_kill_idx = 0usize;

    let mut push_tv = |name: String,
                       pos: [f32; 3],
                       fwd: [f32; 3],
                       up: [f32; 3],
                       extents: [f32; 3],
                       is_kill: bool,
                       is_safe: bool| {
        if !pos.iter().all(|v| v.is_finite())
            || !extents.iter().all(|v| v.is_finite() && *v > 0.0)
        {
            return;
        }
        let (f, l, u) = orthonormalize_basis(fwd, up);
        let kill_volume_index = if is_kill && next_kill_idx < KillVolumeBitset::MAX_VOLUMES {
            let idx = next_kill_idx as u16;
            next_kill_idx += 1;
            kill_count += 1;
            Some(idx)
        } else {
            None
        };
        let tv_idx = world.trigger_volumes.len();
        world.trigger_volumes.push(TriggerVolume {
            name,
            scale: 1.0,
            basis: [f, l, u],
            origin: pos,
            shape: TriggerVolumeShape::Box { extents },
            kill_volume_index,
        });
        if is_safe {
            world.safe_volume_indices.push(tv_idx);
            safe_count += 1;
        }
    };

    if !ir_doc.trigger_volumes.is_empty() {
        for tv in &ir_doc.trigger_volumes {
            push_tv(
                tv.name.clone(),
                tv.pos_wu.map(|c| c as f32),
                tv.forward.map(|c| c as f32),
                tv.up.map(|c| c as f32),
                tv.extents_wu.map(|c| c as f32),
                tv.is_kill,
                tv.is_safe,
            );
        }
    } else if let Some(arr) = placement
        .and_then(|d| d.get("trigger_volumes"))
        .and_then(Value::as_array)
    {
        for tv in arr {
            let Some(name) = tv.get("name").and_then(Value::as_str) else {
                continue;
            };
            let Some(pos) =
                json_vec3(tv.get("position")).or_else(|| json_vec3(tv.get("pos_wu")))
            else {
                continue;
            };
            let fwd = json_vec3(tv.get("forward")).unwrap_or([1.0, 0.0, 0.0]);
            let up = json_vec3(tv.get("up")).unwrap_or([0.0, 0.0, 1.0]);
            let Some(extents) =
                json_vec3(tv.get("extents")).or_else(|| json_vec3(tv.get("extents_wu")))
            else {
                continue;
            };
            let is_kill = tv.get("is_kill").and_then(Value::as_bool).unwrap_or(false);
            let is_safe = tv.get("is_safe").and_then(Value::as_bool).unwrap_or(false);
            push_tv(name.to_string(), pos, fwd, up, extents, is_kill, is_safe);
        }
    }

    (kill_count, safe_count)
}

fn parse_soft_ceiling_kind(kind: &str) -> SoftCeilingKind {
    match kind {
        "slip_surface" => SoftCeilingKind::SlipSurface,
        "soft_kill" => SoftCeilingKind::SoftKill,
        _ => SoftCeilingKind::SoftCeiling,
    }
}

fn load_soft_ceilings(
    ir_doc: &StagedLevelIr,
    placement: Option<&Value>,
    world: &mut SimulationWorld,
) {
    let raw_arr = placement
        .and_then(|d| d.get("soft_ceilings"))
        .and_then(Value::as_array);
    if let Some(arr) = raw_arr.filter(|a| !a.is_empty()) {
        for sc in arr {
            if world.soft_ceiling_barriers.len() >= SoftCeilingBitset::MAX_CEILINGS {
                break;
            }
            let Some(name) = sc.get("name").and_then(Value::as_str) else {
                continue;
            };
            let kind = parse_soft_ceiling_kind(
                sc.get("kind")
                    .and_then(Value::as_str)
                    .unwrap_or("soft_ceiling"),
            );
            let planes: Vec<[f32; 4]> = sc
                .get("planes")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|p| json_vec4(Some(p)))
                .collect();
            let index = world.soft_ceiling_barriers.len();
            let _ = world.soft_ceilings.set_enabled(index, true);
            world.soft_ceiling_barriers.push(SoftCeilingBarrier {
                name: name.to_string(),
                index,
                kind,
                planes,
            });
        }
    } else {
        for sc in &ir_doc.soft_ceilings {
            if world.soft_ceiling_barriers.len() >= SoftCeilingBitset::MAX_CEILINGS {
                break;
            }
            let index = world.soft_ceiling_barriers.len();
            let _ = world.soft_ceilings.set_enabled(index, true);
            world.soft_ceiling_barriers.push(SoftCeilingBarrier {
                name: sc.name.clone(),
                index,
                kind: parse_soft_ceiling_kind(&sc.kind),
                planes: Vec::new(),
            });
        }
    }
}

fn parse_h2_motion(v: &Value, yaw: f32) -> Option<MachineMotionState> {
    let obj = v.as_object()?;
    let period = obj.get("period").and_then(Value::as_f64).unwrap_or(0.0) as f32;
    let axis = json_vec3(obj.get("axis")).unwrap_or([0.0, 0.0, 1.0]);
    let mut keys = Vec::new();
    if let Some(arr) = obj.get("keys").and_then(Value::as_array) {
        for item in arr {
            if let Some(k) = json_vec2(Some(item)) {
                keys.push((k[0], k[1]));
            }
        }
    }
    let rest_fwd = yaw_to_forward(yaw);
    Some(MachineMotionState::new(
        period,
        axis,
        keys,
        rest_fwd,
        [0.0, 0.0, 1.0],
    ))
}

fn parse_h2_door(v: &Value) -> Option<(f32, bool, f32)> {
    let obj = v.as_object()?;
    let secs = obj
        .get("seconds")
        .and_then(Value::as_f64)
        .or_else(|| {
            obj.get("machine")
                .and_then(|m| m.get("door_open_time"))
                .and_then(Value::as_f64)
        })
        .unwrap_or(1.0) as f32;
    let transition = if secs.is_finite() && secs > 0.0 {
        secs
    } else {
        1.0
    };
    let auto_radius = obj
        .get("machine")
        .and_then(|m| m.get("automatic_radius"))
        .and_then(Value::as_f64)
        .unwrap_or(0.0) as f32;
    let auto_rad = if auto_radius.is_finite() && auto_radius > 0.0 {
        auto_radius
    } else {
        0.0
    };
    Some((transition, auto_rad > 0.0, auto_rad))
}

fn is_dynamic_h2_physics(v: &Value) -> bool {
    let Some(obj) = v.as_object() else {
        return false;
    };
    let constraints = obj.get("constraints").and_then(Value::as_u64).unwrap_or(0);
    if constraints > 0 {
        return false;
    }
    match obj.get("motion") {
        Some(Value::Number(n)) => n.as_u64().is_some_and(|m| m < 4),
        Some(Value::String(s)) => !matches!(s.as_str(), "fixed" | "keyframed"),
        _ => true,
    }
}

struct PendingObject {
    priority: u8,
    class: ObjectClass,
    asset: String,
    pos: [f32; 3],
    yaw: f32,
    team: i8,
    fixed: bool,
    mass: f32,
    vitality: Option<f32>,
    damageable_override: Option<bool>,
    vehicle_physics: Option<VehiclePhysicsType>,
    machine_motion: Option<MachineMotionState>,
    door_spec: Option<(f32, bool, f32)>,
}

struct StagedSquadSpec {
    name: String,
    cell_count: usize,
    initial_count: usize,
    zone: Option<String>,
    team: i8,
    pos: Option<[f32; 3]>,
}

fn collect_ai_squads(ir_doc: &StagedLevelIr, placement: Option<&Value>) -> Vec<StagedSquadSpec> {
    if !ir_doc.ai_squads.is_empty() {
        return ir_doc
            .ai_squads
            .iter()
            .map(|s| StagedSquadSpec {
                name: s.name.clone(),
                cell_count: s.cell_count,
                initial_count: s.initial_count,
                zone: s.zone.clone(),
                team: 1,
                pos: None,
            })
            .collect();
    }
    placement
        .and_then(|d| d.get("ai_squads"))
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|s| {
            let name = s.get("name").and_then(Value::as_str)?.to_string();
            Some(StagedSquadSpec {
                name,
                cell_count: s.get("cell_count").and_then(Value::as_u64).unwrap_or(1) as usize,
                initial_count: s.get("initial_count").and_then(Value::as_u64).unwrap_or(0) as usize,
                zone: s.get("zone").and_then(Value::as_str).map(str::to_string),
                team: s
                    .get("team")
                    .and_then(Value::as_i64)
                    .map(|t| t.clamp(-1, 15) as i8)
                    .unwrap_or(1),
                pos: json_vec3(s.get("pos")),
            })
        })
        .collect()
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

    // 2. Load multi-BSP & split 16-bit collision geometry (`bsp/collision_*.{json,bin}`) into BVH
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
    for bsp in &ir_doc.bsps {
        if let Some(wb) = bsp.world_bounds {
            merge_bounds(
                &mut world_bounds,
                [
                    wb.min[0] as f32,
                    wb.max[0] as f32,
                    wb.min[1] as f32,
                    wb.max[1] as f32,
                    wb.min[2] as f32,
                    wb.max[2] as f32,
                ],
            );
        }
    }
    let loaded_col = load_collision_bsps(dir, &ir_doc, &mut world_bounds)?;

    // 3. Construct deterministic SimulationWorld with per-engine profile & capabilities
    let game_mode = map_game_mode(&ir_doc.map_type);
    let mut world = SimulationWorld::new(game_mode, cfg.seed);
    world.engine_profile = map_engine_profile(ir_doc.profile);
    world.engine_capabilities = map_engine_capabilities(ir_doc.profile, &ir_doc.capabilities);
    world.collision = CollisionWorld::build(loaded_col.triangles);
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

    // 4. Parse `placement.json` (zones, lifts, player starts, gameplay & scenery entries, AI squads)
    let placement_path = dir.join("placement.json");
    let placement_doc: Option<Value> = if placement_path.is_file() {
        let text = std::fs::read_to_string(&placement_path)
            .with_context(|| format!("reading {}", placement_path.display()))?;
        Some(
            serde_json::from_str(&text)
                .with_context(|| format!("parsing {}", placement_path.display()))?,
        )
    } else {
        None
    };

    world.lift_zones = load_lifts(placement_doc.as_ref());
    let (kill_volumes_count, safe_volumes_count) =
        load_trigger_volumes(&ir_doc, placement_doc.as_ref(), &mut world);
    load_soft_ceilings(&ir_doc, placement_doc.as_ref(), &mut world);

    let mut total_player_starts = 0usize;
    let mut grounded_player_starts = 0usize;
    let mut spawned_players = 0usize;
    let mut skipped_capacity = 0usize;
    let mut skipped_invalid_transform = 0usize;
    let mut physics_props_count = 0usize;
    let mut destructible_props_count = 0usize;
    let mut moving_machines_count = 0usize;
    let mut spawned_by_class: BTreeMap<String, usize> = BTreeMap::new();
    let mut pending: Vec<PendingObject> = Vec::new();
    let mut parsed_spawns: Vec<([f32; 3], f32, i8, Option<f32>)> = Vec::new();

    if let Some(doc) = &placement_doc {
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

                let (priority, class, mut fixed, vehicle_physics) = match kind {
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
                    "crate" => (4u8, ObjectClass::Crate, true, None),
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

                let h2_phys = e.get("h2_physics").filter(|v| !v.is_null());
                let h2_dmg = e.get("h2_damage").filter(|v| !v.is_null());
                let h2_mot = e.get("h2_motion").filter(|v| !v.is_null());
                let h2_dr = e.get("h2_door").filter(|v| !v.is_null());

                let mut mass = 1.0f32;
                if let Some(p_val) = h2_phys {
                    if let Some(m) = p_val.get("mass").and_then(Value::as_f64) {
                        if m.is_finite() && m > 0.0 {
                            mass = m as f32;
                        }
                    }
                    if is_dynamic_h2_physics(p_val) {
                        fixed = false;
                    }
                }
                let vitality = h2_dmg
                    .and_then(|d| d.get("vitality"))
                    .and_then(Value::as_f64)
                    .filter(|v| v.is_finite() && *v > 0.0)
                    .map(|v| v as f32);
                let damageable_override = h2_dmg.map(|_| true);

                let machine_motion = h2_mot.and_then(|m| parse_h2_motion(m, rot[0]));
                let door_spec = h2_dr.and_then(parse_h2_door);

                if class == ObjectClass::Crate || tag_class == "bloc" || h2_phys.is_some() {
                    physics_props_count += 1;
                }
                if h2_dmg.is_some() || class == ObjectClass::Crate || tag_class == "bloc" {
                    destructible_props_count += 1;
                }
                if machine_motion.is_some() || door_spec.is_some() {
                    moving_machines_count += 1;
                }

                pending.push(PendingObject {
                    priority,
                    class,
                    asset,
                    pos,
                    yaw: rot[0],
                    team,
                    fixed,
                    mass,
                    vitality,
                    damageable_override,
                    vehicle_physics,
                    machine_motion,
                    door_spec,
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

    // 6. Register staged AI squads and spawn initial AI units within CU4 caps
    let staged_squads = collect_ai_squads(&ir_doc, placement_doc.as_ref());
    let mut ai_squad_initial_units = 0usize;
    let mut ai_actors_spawned = 0usize;
    let default_ai_anchor = parsed_spawns
        .first()
        .map(|s| [s.0[0] + 4.0, s.0[1] + 4.0, s.3.unwrap_or(s.0[2]) + 0.5])
        .or_else(|| {
            world_bounds.map(|b| [0.5 * (b[0] + b[1]), 0.5 * (b[2] + b[3]), b[4] + 1.0])
        })
        .unwrap_or([0.0, 0.0, 1.0]);

    for (squad_idx, sq) in staged_squads.into_iter().take(AI_SQUAD_MAX_COUNT).enumerate() {
        ai_squad_initial_units += sq.initial_count;
        if sq.initial_count > 0 && world.game_mode == GameOptionsMode::Multiplayer {
            world.stock_ai_gate_patched = true;
        }
        let Some(sq_handle) = world.register_squad(SimSquad {
            name: sq.name.clone(),
            cell_count: sq.cell_count,
            initial_count: sq.initial_count,
            spawned_actors: 0,
            team: sq.team,
            zone: sq.zone.clone(),
        }) else {
            break;
        };
        let base_pos = sq.pos.unwrap_or(default_ai_anchor);
        let mut spawned_here = 0usize;
        for unit_i in 0..sq.initial_count {
            if world.actors.len() >= AI_ACTOR_MAX_COUNT {
                break;
            }
            let pos = [
                base_pos[0] + (unit_i as f32) * 1.25,
                base_pos[1] + (squad_idx as f32) * 1.25,
                base_pos[2],
            ];
            let mut ai_unit = SimObject::new(
                ObjectClass::Biped,
                hash_tag_handle(&format!("ai\\squad\\{}", sq.name)),
                pos,
            );
            ai_unit.team = sq.team;
            let Some(unit_h) = world.spawn_object(ai_unit) else {
                skipped_capacity += 1;
                break;
            };
            let use_proxy = world.havok_proxies_in_use < HAVOK_PROXIES_MAX_COUNT;
            let mask = AiBehaviorMask::from_names(&["root", "engage", "fight"]);
            if world
                .spawn_actor(unit_h, squad_idx as u16, sq.team, mask, use_proxy)
                .is_some()
            {
                spawned_here += 1;
                ai_actors_spawned += 1;
                *spawned_by_class
                    .entry(class_label(ObjectClass::Biped).to_string())
                    .or_insert(0) += 1;
            } else {
                let _ = world.delete_object(unit_h);
                break;
            }
        }
        if let Some(sq_entry) = world.squads.get_mut(sq_handle) {
            sq_entry.spawned_actors = spawned_here;
        }
    }

    // 7. Spawn remaining objects in deterministic priority order within CU4's 2,048-object cap
    pending.sort_by_key(|p| p.priority);
    for p in pending {
        let mut obj = SimObject::new(p.class, hash_tag_handle(&p.asset), p.pos);
        obj.forward = yaw_to_forward(p.yaw);
        obj.team = p.team;
        obj.mass = p.mass;
        if let Some(vit) = p.vitality {
            obj.body_vitality = vit;
            obj.body_max = vit;
        }
        if let Some(dmg) = p.damageable_override {
            obj.damageable = dmg;
        }
        if p.fixed {
            obj.physics_mode = PhysicsMode::Fixed;
            obj.live_physics = LivePhysicsState::Fixed;
        } else {
            obj.physics_mode = PhysicsMode::Normal;
            obj.live_physics = LivePhysicsState::Normal;
        }
        obj.vehicle_physics = p.vehicle_physics;
        obj.machine_motion = p.machine_motion;
        if let Some((transition_secs, auto_op, auto_rad)) = p.door_spec {
            let mut dev = obj.device_state.unwrap_or_default();
            dev.position_transition_time_secs = transition_secs;
            dev.operates_automatically = auto_op;
            dev.automatic_radius = auto_rad;
            obj.device_state = Some(dev);
        }
        if world.spawn_object(obj).is_some() {
            *spawned_by_class
                .entry(class_label(p.class).to_string())
                .or_insert(0) += 1;
        } else {
            skipped_capacity += 1;
        }
    }

    // 8. Execute deterministic 60 Hz ticks with RecordingHost
    let mut host = RecordingHost::default();
    for _ in 0..cfg.ticks {
        world.step(&mut host);
    }

    let objects_inside_world_bounds = if world
        .trigger_volumes
        .iter()
        .any(|v| v.name == "map_world_bounds")
    {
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
        engine_capabilities: ir_doc.capabilities,
        ir_from_sidecar,
        seed: cfg.seed,
        tick_rate_hz: SIM_TICK_RATE_HZ,
        ticks_executed: world.tick,
        collision_bsp_files: loaded_col.bsp_files,
        split_16bit_bsps: loaded_col.split_16bit_bsps,
        collision_surfaces: loaded_col.surfaces,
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
        lifts_loaded: world.lift_zones.len(),
        trigger_volumes_total: world.trigger_volumes.len(),
        kill_volumes_count,
        safe_volumes_count,
        soft_ceilings_count: world.soft_ceiling_barriers.len(),
        physics_props_count,
        destructible_props_count,
        moving_machines_count,
        ai_squads_count: world.squads.len(),
        ai_squad_initial_units,
        ai_actors_spawned,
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

    #[test]
    fn multi_bsp_split_16bit_lifts_doors_gears_props_and_safe_volumes_step_accurately() {
        let dir = std::env::temp_dir().join(format!(
            "mjolnir_sim_runtime_parity_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("bsp")).unwrap();

        // BSP 0 (ce_pc_v7) + split 16-bit part 0 + non-contiguous BSP 2 (ce_pc_v7)
        let bin0 = build_floor_collision_bin();
        let col0 = ce::parse_bin(&bin0).unwrap();
        let packed = blam_sbsp::pack16::pack(&col0, &|m: i16| m).unwrap();
        let mut p16_bin = Vec::new();
        for (data, stride) in [
            (&packed.bsp3d_nodes, 8usize),
            (&packed.planes, 16),
            (&packed.leaves, 8),
            (&packed.bsp2d_references, 4),
            (&packed.bsp2d_nodes, 16),
            (&packed.surfaces, 14),
            (&packed.edges, 12),
            (&packed.vertices, 16),
        ] {
            p16_bin.extend_from_slice(&((data.len() / stride) as u32).to_le_bytes());
            p16_bin.extend_from_slice(data);
        }

        std::fs::write(dir.join("bsp/collision_0.bin"), &bin0).unwrap();
        std::fs::write(
            dir.join("bsp/collision_0.json"),
            serde_json::to_vec_pretty(&json!({
                "layout": "ce_pc_v7",
                "bin": "bsp/collision_0.bin",
                "world_bounds": {"min": [-50.0, -50.0, -5.0], "max": [50.0, 50.0, 50.0]}
            }))
            .unwrap(),
        )
        .unwrap();
        std::fs::write(dir.join("bsp/collision_0_part_0.bin"), &p16_bin).unwrap();
        std::fs::write(
            dir.join("bsp/collision_0_part_0.json"),
            serde_json::to_vec_pretty(&json!({
                "layout": "meteorite_16bit",
                "bin": "bsp/collision_0_part_0.bin",
                "world_bounds": {"min": [-50.0, -50.0, -5.0], "max": [50.0, 50.0, 50.0]}
            }))
            .unwrap(),
        )
        .unwrap();
        std::fs::write(dir.join("bsp/collision_2.bin"), &bin0).unwrap();
        std::fs::write(
            dir.join("bsp/collision_2.json"),
            serde_json::to_vec_pretty(&json!({
                "layout": "ce_pc_v7",
                "bin": "bsp/collision_2.bin",
                "world_bounds": {"min": [-50.0, -50.0, -5.0], "max": [50.0, 50.0, 50.0]}
            }))
            .unwrap(),
        )
        .unwrap();

        std::fs::write(
            dir.join("manifest.json"),
            serde_json::to_vec_pretty(&json!({
                "source": "haloreach_mcc",
                "game": "haloreach",
                "map_name": "runtime_parity",
                "map_type": "Multiplayer",
                "bsps": [{"index": 0, "collision": "bsp/collision_0.json"}]
            }))
            .unwrap(),
        )
        .unwrap();

        std::fs::write(
            dir.join("placement.json"),
            serde_json::to_vec_pretty(&json!({
                "player_starts": [{"pos": [0.0, 0.0, 0.2], "facing": 0.0, "team": 0}],
                "entries": [
                    {
                        "kind": "crate",
                        "asset": "objects\\crates\\fusion_coil",
                        "tag_class": "bloc",
                        "pos": [10.0, 0.0, 1.0],
                        "rot": [0.0, 0.0, 0.0],
                        "h2_physics": {"mass": 18.0, "motion": 2, "bodies": 1, "constraints": 0},
                        "h2_damage": {"vitality": 15.0, "responses": []}
                    },
                    {
                        "kind": "machine",
                        "asset": "levels\\test\\gear",
                        "tag_class": "mach",
                        "pos": [-10.0, 0.0, 2.0],
                        "rot": [0.0, 0.0, 0.0],
                        "h2_motion": {"period": 4.0, "axis": [0.0, 0.0, 1.0], "keys": [[0.0, 0.0], [4.0, 360.0]]}
                    },
                    {
                        "kind": "machine",
                        "asset": "levels\\test\\door",
                        "tag_class": "mach",
                        "pos": [1.5, 0.0, 0.5],
                        "rot": [0.0, 0.0, 0.0],
                        "h2_door": {"seconds": 0.5, "machine": {"automatic_radius": 5.0}}
                    }
                ],
                "lifts": [{
                    "asset": "objects\\grav_lift",
                    "pos": [10.0, 0.0, 0.0],
                    "rot": [0.0, 0.0, 0.0],
                    "scale": 1.0,
                    "phantoms": [{
                        "shape": {"pill": [[0.0, 0.0, 0.0], [0.0, 0.0, 6.0]], "radius": 2.0, "bounds": [[0.0, 0.0, 3.0], 5.0]},
                        "marker": "push",
                        "origin": [0.0, 0.0, 0.0],
                        "forward": [0.0, 0.0, 1.0],
                        "center": [0.0, 0.0],
                        "axis": [0.0, 0.0],
                        "direction": [25.0, 15.0],
                        "negates_gravity": true
                    }]
                }],
                "trigger_volumes": [{
                    "name": "safe_zone",
                    "position": [-5.0, -5.0, -2.0],
                    "forward": [1.0, 0.0, 0.0],
                    "up": [0.0, 0.0, 1.0],
                    "extents": [10.0, 10.0, 10.0],
                    "is_kill": false,
                    "is_safe": true
                }],
                "soft_ceilings": [{
                    "name": "kill_outer",
                    "kind": "soft_kill",
                    "planes": [[0.0, 0.0, -1.0, 100.0]]
                }],
                "ai_squads": [{
                    "name": "doomed_squad",
                    "cell_count": 1,
                    "initial_count": 1,
                    "team": 1,
                    "pos": [25.0, 0.0, 1.0]
                }]
            }))
            .unwrap(),
        )
        .unwrap();

        let (world, report) = load_and_simulate_with_world(
            &dir,
            LoadConfig {
                ticks: 30,
                seed: DEFAULT_SEED,
                spawn_players: 1,
            },
        )
        .expect("runtime parity sim");

        assert_eq!(report.collision_bsp_files, 3);
        assert_eq!(report.split_16bit_bsps, 1);
        assert_eq!(report.collision_triangles, 6);
        assert_eq!(report.lifts_loaded, 1);
        assert_eq!(report.safe_volumes_count, 1);
        assert_eq!(report.soft_ceilings_count, 1);
        assert_eq!(report.physics_props_count, 1);
        assert_eq!(report.destructible_props_count, 1);
        assert_eq!(report.moving_machines_count, 2);
        assert_eq!(report.ai_squads_count, 1);
        assert_eq!(report.ai_actors_spawned, 1);

        // Player inside safe_zone survives SoftKill; AI outside safe_zone dies and frees its actor slot
        let player_unit = world.players.iter().next().unwrap().1.unit_handle;
        assert!(world.objects.get(player_unit).unwrap().alive);
        let ai_unit_obj = world
            .objects
            .iter()
            .find(|(_, o)| o.class == ObjectClass::Biped && o.owner_player.is_none())
            .unwrap()
            .1;
        assert!(!ai_unit_obj.alive);
        assert_eq!(world.actors.len(), 0);

        // Crate inside grav lift rose above z=1.0 and has mass=18.0 & vitality=15.0
        let crate_obj = world
            .objects
            .iter()
            .find(|(_, o)| o.class == ObjectClass::Crate)
            .unwrap()
            .1;
        assert!((crate_obj.mass - 18.0).abs() < 1e-4);
        assert!((crate_obj.body_max - 15.0).abs() < 1e-4);
        assert!(crate_obj.position[2] > 1.5);

        // Turning gear rotated; automatic door opened near player
        let gear_obj = world
            .objects
            .iter()
            .find(|(_, o)| o.machine_motion.is_some())
            .unwrap()
            .1;
        assert!(gear_obj.machine_motion.as_ref().unwrap().current_angle_deg > 40.0);
        let door_obj = world
            .objects
            .iter()
            .find(|(_, o)| o.device_state.is_some_and(|d| d.operates_automatically))
            .unwrap()
            .1;
        assert!(door_obj.device_state.unwrap().position > 0.9);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn live_world_snapshot_deserializes_machine_name_and_zone_sets() {
        let payload = serde_json::json!({
            "tick": 0,
            "engine_profile": "campaign_evolved",
            "origin_wu": [0.0, 0.0, 0.0],
            "actors": [],
            "machines": [{
                "handle": 1,
                "name": "BP_LST_Machine0_C",
                "tag_handle": 0,
                "position_wu": [1.0, 2.0, 3.0],
                "device_position": 0.5,
                "target_position": 0.5,
                "power": 1.0,
                "phase_secs": 0.0,
                "current_angle_deg": 90.0
            }],
            "triggers": [],
            "zone_sets": {
                "initialized": true,
                "active_zone": 0,
                "active_bsps": [0, 1],
                "transitions": 1
            }
        });
        let parsed: LiveWorldSnapshot = serde_json::from_value(payload).unwrap();
        assert_eq!(parsed.machines.len(), 1);
        assert_eq!(parsed.machines[0].name, "BP_LST_Machine0_C");
        let zs = parsed.zone_sets.as_ref().unwrap();
        assert!(zs.initialized);
        assert_eq!(zs.active_zone, Some(0));
        assert_eq!(zs.active_bsps, vec![0, 1]);
        assert_eq!(zs.transitions, 1);
    }

    #[test]
    fn cli_hooks_decode_match_state_and_run_scenario_commands_work() {
        // 1. mjolnir sim hooks
        let all_hooks = collect_hooks(None, None).unwrap();
        assert_eq!(all_hooks.len(), MJOLNIR_HOOKS.len());
        let forge_hooks = collect_hooks(Some("forge"), Some("dll")).unwrap();
        assert!(!forge_hooks.is_empty());
        assert!(collect_hooks(Some("nonexistent"), None).is_err());

        // 2. mjolnir sim decode-match-state
        let dir = std::env::temp_dir().join(format!("mjolnir_cli_sim_w3_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let match_path = dir.join("pgcr_test.bin");
        let snap = MatchStateSnapshot {
            map_or_variant_name: "blood_gulch".into(),
            display_name: "Team Slayer".into(),
            elapsed_seconds: 120,
            active_skull_mask: 0b101,
            ..MatchStateSnapshot::default()
        };
        std::fs::write(&match_path, snap.to_wire_bytes()).unwrap();
        let decoded = decode_match_state_file(&match_path).unwrap();
        assert_eq!(decoded.map_or_variant_name, "blood_gulch");
        assert_eq!(decoded.active_skull_indices(), vec![0, 2]);

        // 3. mjolnir sim run-scenario with binary BSP floor
        let bsp_path = dir.join("floor.bin");
        std::fs::write(&bsp_path, build_floor_collision_bin()).unwrap();
        let scen_path = dir.join("test.scenario");
        std::fs::write(
            &scen_path,
            serde_json::to_vec_pretty(&json!({
                "map_name": "synthetic_gulch",
                "game_mode": "multiplayer",
                "player_starts": [{"pos": [0.0, 0.0, 1.0], "team": 0}],
                "objects": [
                    {"class": "crate", "pos": [-0.55, 0.0, 1.0], "vel": [3.0, 0.0, 0.0], "mass": 1.0, "radius": 0.5},
                    {"class": "crate", "pos": [0.55, 0.0, 1.0], "vel": [-3.0, 0.0, 0.0], "mass": 1.0, "radius": 0.5}
                ]
            }))
            .unwrap(),
        )
        .unwrap();

        let rep = run_scenario(&scen_path, &[bsp_path], 30, DEFAULT_SEED).unwrap();
        assert_eq!(rep.map_name, "synthetic_gulch");
        assert_eq!(rep.ticks_executed, 30);
        assert_eq!(rep.bsp_files_loaded, 1);
        assert_eq!(rep.collision_triangles, 2);
        assert_eq!(rep.live_objects, 3);
        assert_eq!(rep.live_players, 1);
        assert!(rep.rigid_body_contacts_enabled);

        // 4. mjolnir sim replay inspect & pack (auto-attach vs optional-share)
        let film_path = dir.join("bloodgulch.film");
        let mut fake_film = vec![0u8; blam_sim::theater::SAVED_FILM_HEADER_BYTES + 4096];
        fake_film[..4].copy_from_slice(b"_blf");
        fake_film[0x30..0x34].copy_from_slice(b"chdr");
        fake_film[0x340..0x344].copy_from_slice(b"flmh");
        fake_film[0x3d4..0x3df].copy_from_slice(b"workstation");
        fake_film[0x1f9a8..0x1f9ac].copy_from_slice(b"flmd");
        fake_film[0x1f9ac..0x1f9b0].copy_from_slice(&32u32.to_le_bytes());
        fake_film[0x1f9cc..0x1f9d0].copy_from_slice(b"_eof");
        fake_film[0x20..0x30].copy_from_slice(blam_sim::theater::SAVED_FILM_MAGIC);
        std::fs::write(&film_path, &fake_film).unwrap();

        let gz_path = dir.join("bloodgulch.film.gz");
        let packed = pack_replay_file(
            &film_path,
            &gz_path,
            ReplayPackOptions {
                host_match_id: Some("0123456789abcdef0123456789abcdef".into()),
                map_code: Some("BGL".into()),
                game_type: Some("slayer".into()),
                duration_ms: 90_000,
                bookmarks_path: None,
                is_public_match: true,
                policy: ReplayUploadPolicy::default(),
            },
        )
        .unwrap();
        assert!(packed.header.magic_found);
        assert!(packed.compressed_bytes < packed.raw_bytes);
        assert!(matches!(packed.decision, ReplayUploadDecision::OptionalManualShare { .. }));
        assert_eq!(packed.hub_announce["auto_uploaded"], false);
        let (packed_raw, _) = read_film_raw_and_compressed(&gz_path).unwrap();
        assert_eq!(&packed_raw[0x3d4..0x3df], &[0; 11]);
        assert_eq!(std::fs::read(&film_path).unwrap(), fake_film);

        let inspected = inspect_replay_file(
            &gz_path,
            90_000,
            true,
            &ReplayUploadPolicy {
                auto_upload_max_bytes: 16,
                ..ReplayUploadPolicy::default()
            },
        )
        .unwrap();
        assert!(matches!(
            inspected.decision,
            ReplayUploadDecision::OptionalManualShare { .. }
        ));
        assert_eq!(inspected.sha256, packed.sha256);
        assert!(inspected.stream.is_none());

        // 5. mjolnir sim replay synth -> inspect -> play --verify-determinism (raw & .gz)
        let synth_film = dir.join("demo_duel.film");
        let synth_rep = write_synthetic_demo_film(
            &synth_film,
            180,
            "levels\\multi\\bloodgulch\\bloodgulch",
        )
        .unwrap();
        assert_eq!(synth_rep.ticks, 180);
        let synth_inspected =
            inspect_replay_file(&synth_film, 3_000, true, &ReplayUploadPolicy::default()).unwrap();
        let stream_info = synth_inspected.stream.expect("decoded BLF stream summary");
        assert_eq!(stream_info.simulation_updates, 180);
        assert_eq!(stream_info.valid_keyframes, 1);
        assert!(stream_info.has_eof);

        let play_rep =
            play_replay_file(&synth_film, None, FilmReplayConfig::default(), DEFAULT_SEED, true)
                .unwrap();
        assert_eq!(play_rep.updates_replayed, 180);
        assert!(play_rep.incidents_triggered >= 1);
        assert_eq!(play_rep.forge_requests_applied, 1);
        assert_eq!(play_rep.queue_events_dispatched, 1);

        let synth_gz = dir.join("demo_duel.film.gz");
        let _ = write_synthetic_demo_film(
            &synth_gz,
            60,
            "levels\\multi\\bloodgulch\\bloodgulch",
        )
        .unwrap();
        let gz_play =
            play_replay_file(&synth_gz, None, FilmReplayConfig::default(), DEFAULT_SEED, true)
                .unwrap();
        assert_eq!(gz_play.updates_replayed, 60);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
