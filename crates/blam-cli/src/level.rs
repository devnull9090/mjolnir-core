//! `mjolnir level` — validate, self-test, and bake `.level.json` files.
//!
//! A custom level is a **map variant** over a shipped campaign scenario
//! (docs/level_format.md): the canvas map's world and BSP stay, and the level's
//! solid half bakes into a scenario-tag override — player starts, vehicles,
//! weapons, equipment, and structures built from scenery/crate placements.
//! (The Blam sim ignores Unreal geometry entirely, so the `decor` section is
//! the runtime mod's business, not this command's.)
//!
//! New placements are clones of a shipped element re-pointed field by field
//! ([`blam_tag::blockedit`]), so no novel `string id` is introduced. Every bake
//! goes out through [`blam_pack::build_override`] and the same verification the
//! `pack` command uses.

use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use clap::{Args, Subcommand};

use crate::index;
use crate::Source;
use blam_tag::blockedit::{self, Op};
use blam_tag::{Scalar, TagFile};
use std::collections::BTreeMap;

mod encounters;
mod locations;
pub(crate) use locations::validate_pack as validate_pack_locations;

/// 1 Blam world unit in Unreal centimeters.
const WU_CM: f64 = 304.8;

/// Base for the `unique id` given to cloned placements. High byte spells "MJ".
const UNIQUE_ID_BASE: i64 = 0x4D4A_0000;

const PALETTE_MAP: &str = include_str!("../../../defs/level/palette-map.json");

#[derive(Args)]
pub struct LevelArgs {
    #[command(subcommand)]
    pub command: LevelCommand,
}

#[derive(Subcommand)]
pub enum LevelCommand {
    /// Check a level file: schema shape, palette names, capacities.
    Validate(ValidateArgs),
    /// Prove the block resizer is byte-exact: a no-op resize of every
    /// placement block of every shipped scenario must reproduce the tag.
    Selftest(SelftestArgs),
    /// Bake a level file into a scenario override container.
    Bake(BakeArgs),
    /// Export a shipped mission's Unreal geometry as glTF: one `.glb` per
    /// World Partition cell, every placed static mesh at its world
    /// transform, instanced components expanded, plus a manifest of what was
    /// placed and what was skipped.
    Export(ExportArgs),
    /// Convert a classic CE collision BSP (halo2ue's `collision_<N>.json`)
    /// into a canvas structure BSP the simulation walks on, and write the
    /// transform that places everything else on it.
    Collision(crate::level_collision::CollisionArgs),
    /// Write a staged collision BSP (a machine part's, in its own space)
    /// into a collision model cloned from a shipped one: the collision a
    /// biped meets on a machine the simulation turns.
    MachineCollision(crate::level_collision::MachineCollisionArgs),
    /// Re-solve a classic map's lightmaps (tool.exe's radiosity, on the GPU
    /// unless `--cpu`) at a multiple of the shipped pages' size, for
    /// `ce_material_spec.py --lightmaps`.
    Lightmaps(crate::level_lightmaps::LightmapsArgs),
    /// Rebuild the registration container and the multiplayer menu's map list
    /// from every installed map: the map packs in `ue4ss/MJOLNIRMaps` and the
    /// maps installed by `bake --install-test` (docs/map_distribution.md).
    /// What the launcher runs after a map install or removal.
    Register(RegisterArgs),
    /// Write a map's walkable ground as navmesh JSON: the AI pathfinding the
    /// bake builds, as areas and the doorways between them (tools/bot).
    Navmesh(crate::level_navmesh::NavmeshArgs),
}

#[derive(Args)]
pub struct RegisterArgs {
    #[command(flatten)]
    pub src: Source,
}

#[derive(Args)]
pub struct ExportArgs {
    #[command(flatten)]
    pub src: Source,
    /// The mission folder, e.g. `a30` or `e20`.
    #[arg(long)]
    pub mission: String,
    /// Only cells whose id contains this (case-insensitive).
    #[arg(long)]
    pub cell: Option<String>,
    /// Directory for the `.glb` files and `manifest.json`.
    #[arg(long, default_value = ".")]
    pub out: PathBuf,
    /// Use the full-detail Nanite geometry for each mesh instead of the
    /// classic fallback LOD. Files get much larger.
    #[arg(long)]
    pub nanite: bool,
    /// Place the hierarchical-LOD proxies as well as the real meshes.
    #[arg(long)]
    pub hlod: bool,
    /// Stop after this many cells.
    #[arg(long)]
    pub limit: Option<usize>,
    /// Read and report only; write no `.glb`.
    #[arg(long)]
    pub dry_run: bool,
}

#[derive(Args)]
pub struct ValidateArgs {
    /// The .level.json file.
    pub file: PathBuf,
    /// Check AI starts, labelled holds, wave kinds, tiers and squad budgets.
    #[arg(long)]
    pub encounters: bool,
    /// Also compare the authored AI plan to the bake's <CODE>.bots.json.
    #[arg(long, value_name = "FILE")]
    pub baked_bots: Option<PathBuf>,
}

#[derive(Args)]
pub struct SelftestArgs {
    #[command(flatten)]
    pub src: Source,
}

#[derive(Args)]
pub struct BakeArgs {
    /// The .level.json file.
    pub file: PathBuf,
    #[command(flatten)]
    pub src: Source,
    /// A second Paks directory for tags the first lacks: the CE runtime's bot
    /// characters (`bots.waves.vitality`) when `--paks` is a bare game copy.
    #[arg(long, value_name = "PAKS")]
    pub extra_paks: Option<PathBuf>,
    /// Directory to write the container into.
    #[arg(long, default_value = ".")]
    pub out_dir: PathBuf,
    /// Install straight into the game: the container plus its stub .pak go to
    /// the Paks folder, and the level file is copied to the loader's levels
    /// directory so decor arrives too.
    #[arg(long)]
    pub install_test: bool,
    /// Bake a STANDALONE map: instead of overriding the canvas scenario, ship
    /// the baked scenario as a brand-new tag package under this codename —
    /// exactly three characters (every shipped scenario's is three, and the
    /// package rename is same-length surgery). The canvas world and collision
    /// still host the level; the codename is a new launchable scenario name.
    #[arg(long, value_name = "CODE")]
    pub standalone: Option<String>,
    /// Write the map and its registration record for `map pack`. Leave
    /// the shared registration container to the launcher at install time.
    #[arg(long, requires = "standalone", conflicts_with = "install_test")]
    pub pack_only: bool,
    /// With `--standalone`: give structure BSP `INDEX` of the canvas
    /// scenario its own tag under the codename's folder, carrying `PAYLOAD`
    /// (a scenario_structure_bsp tag file, e.g. a collision transplant), and
    /// point the baked scenario at it. The canvas mission's own BSP is then
    /// untouched: no override container is needed for the geometry.
    /// Repeatable.
    #[arg(long = "bsp", value_name = "INDEX=PAYLOAD")]
    pub bsps: Vec<String>,
    /// Scenario-only rebake. Reuse the BSP and lighting packages from the
    /// map's existing container. The supplied BSP payload must still match.
    #[arg(long, value_name = "UTOC", requires_all = ["bsps", "pack_only"])]
    pub reuse_bsp_from: Option<PathBuf>,
    /// The payload of the level's structure BSP, read to generate AI
    /// pathfinding (`blam.pathfinding`) and not written anywhere: for a level
    /// that plays on a canvas BSP as it ships.
    #[arg(long = "pathfinding-bsp", value_name = "PAYLOAD")]
    pub pathfinding_bsp: Option<PathBuf>,
    /// With `--standalone`: a cooked world package (`.umap`, plus a `.ubulk`
    /// beside it when it has one) to ship as the map's own Unreal world,
    /// renamed from the canvas mission's path to the codename's (same-length
    /// surgery over every name, so a World Partition donor's cells point
    /// nowhere and never stream), with the registration row pointing at it.
    /// The canvas mission's own world is the donor that keeps the player
    /// alive: its persistent level carries the BlamWorldSettings, the
    /// BlamScenario actor and the player starts the game mode needs.
    #[arg(long, value_name = "FILE")]
    pub world: Option<PathBuf>,
    /// With `--standalone`: point the registration row's `UnrealLevel` at
    /// this shipped world instead (an object path such as
    /// `/Game/Levels/Test/Testing_Clouds/Testing_Clouds.Testing_Clouds`),
    /// without shipping a world package. A test-map world no mission uses
    /// keeps the canvas mission's world out of the map.
    #[arg(long, value_name = "OBJECT")]
    pub world_object: Option<String>,
    /// Also write the baked scenario tag payload here, for `mjolnir
    /// tag-file` to read.
    #[arg(long, value_name = "FILE")]
    pub write_tag: Option<PathBuf>,
}

pub fn run(a: LevelArgs) -> Result<()> {
    match a.command {
        LevelCommand::Validate(a) => validate_cmd(a),
        LevelCommand::Selftest(a) => selftest(a),
        LevelCommand::Bake(a) => bake(a),
        LevelCommand::Export(a) => export(a),
        LevelCommand::Collision(a) => crate::level_collision::run(a),
        LevelCommand::MachineCollision(a) => crate::level_collision::run_machine(a),
        LevelCommand::Lightmaps(a) => crate::level_lightmaps::run(a),
        LevelCommand::Register(a) => register(a),
        LevelCommand::Navmesh(a) => crate::level_navmesh::run(a),
    }
}

// -----------------------------------------------------------------------------
// The level file
// -----------------------------------------------------------------------------

#[derive(Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
#[allow(dead_code)] // several fields exist so files carrying them deserialize
pub struct LevelFile {
    pub schema_version: u32,
    /// Runtime kill plane in Unreal centimetres; the level loader enforces it.
    #[serde(default)]
    pub kill_floor: Option<f64>,
    pub name: String,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub author: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    pub canvas: Canvas,
    /// A multiplayer map: the runtime loader starts it under the simulation's
    /// Megalo engine instead of the campaign (docs/re/megalo_engine.md).
    /// Opaque to the bake.
    #[serde(default)]
    pub multiplayer: bool,
    /// The Megalo variant to run (`"slayer"`): MJOLNIRLevelLoader asks the
    /// simulation to load it from `mjolnir.mglo` (`mjolnir megalo write`).
    /// Opaque to the bake.
    #[serde(default)]
    pub variant: Option<String>,
    /// Native Warfare adapter/layout contract, consumed by the runtime loader.
    /// The baker preserves the separate named cutscene flags in `blam`.
    #[serde(default)]
    pub warfare: Option<WarfareMetadata>,
    /// The game the map comes from, `halo1` or `halo2`: listed in the
    /// `maps.json` an install writes, for the map select's game filter;
    /// otherwise opaque to the bake.
    #[serde(default)]
    pub game: Option<String>,
    /// The game types the multiplayer menu offers for the map (`["slayer"]`),
    /// each a variant MJOLNIRLevelLoader has installed. Listed in the
    /// `maps.json` an install writes; otherwise opaque to the bake.
    #[serde(default)]
    pub modes: Vec<String>,
    /// Sky and lighting, consumed by the runtime loader; opaque to the bake.
    #[serde(default)]
    pub environment: Option<serde_json::Value>,
    #[serde(default)]
    pub blam: BlamSection,
    #[serde(default)]
    pub decor: Vec<serde_json::Value>,
    #[serde(default)]
    pub markers: Vec<serde_json::Value>,
    /// Capture the Flag's look (the flag mesh, its materials, the stands),
    /// consumed by the runtime loader; opaque to the bake.
    #[serde(default)]
    pub ctf: Option<serde_json::Value>,
    /// The CE health pack's look (mesh, transform, materials), which the
    /// loader puts on the pack's actor; opaque to the bake.
    #[serde(default)]
    pub health_pack: Option<serde_json::Value>,
    /// CE's vehicle sets: each vehicle's Megalo label with the game types
    /// it is in by default and allowed in (tools/level/gen_ce_level.py),
    /// from which the loader picks the labels the game variant requires;
    /// opaque to the bake.
    #[serde(default)]
    pub vehicle_sets: Option<serde_json::Value>,
    /// King of the Hill's hills in rotation order, x, y, z and radius in
    /// Unreal cm (tools/level/ce_objectives.py), which MJOLNIRHud's hill
    /// marker reads; opaque to the bake.
    #[serde(default)]
    pub koth_hills: Option<serde_json::Value>,
    /// Optional hill half extents, yaw and vertical bounds for the HUD. Scoring
    /// still comes from the labelled scenery in the scenario.
    #[serde(default)]
    pub koth_bounds: Option<serde_json::Value>,
    /// Race's checkpoints by rank, x, y, z and radius in Unreal cm
    /// (tools/level/ce_objectives.py), which MJOLNIRHud's checkpoint marker
    /// reads; opaque to the bake.
    #[serde(default)]
    pub race_flags: Option<serde_json::Value>,
    /// Each game type's spawn filters (tools/level/gen_ce_level.py
    /// `spawn_sets`), which the loader applies at match start; opaque to
    /// the bake.
    #[serde(default)]
    pub spawn_sets: Option<serde_json::Value>,
    /// The item collections a map's random item spots draw from
    /// (tools/level/gen_ce_level.py `random_items`): each group's number and slot,
    /// families, respawn time and items, which the loader writes into the
    /// game variant at match start; opaque to the bake.
    #[serde(default)]
    pub random_items: Option<serde_json::Value>,
    /// Halo 2's lifts, jump pads and vents (tools/level/gen_ce_level.py
    /// `h2_lifts`), which the loader's lifts.lua pushes players with;
    /// opaque to the bake. Without it Coagulation's level file (its grav
    /// lifts) did not bake.
    #[serde(default)]
    pub lifts: Option<serde_json::Value>,
    /// Reach/Gen4 kill & safe trigger volumes (tools/level/gen_ce_level.py
    /// `staged_kill_volumes`), which the loader's kill_floor.lua evaluates;
    /// opaque to the bake.
    #[serde(default)]
    pub kill_volumes: Option<serde_json::Value>,
    /// Soft ceiling / soft-kill plane clusters (tools/level/gen_ce_level.py
    /// `staged_soft_ceilings`); opaque to the bake.
    #[serde(default)]
    pub soft_ceilings: Option<serde_json::Value>,
    /// Halo 2 aircraft floor, ceiling and sphere in level centimetres.
    /// The loader gives these to the native spatial simulation.
    #[serde(default)]
    pub flight_limits: Option<serde_json::Value>,
    /// BSP acoustic cluster / portal / weather-polyhedron graph
    /// (tools/level/gen_ce_level.py `staged_cluster_graph`), which
    /// MJOLNIRLevelLoader's clusters.lua evaluates; opaque to the bake.
    #[serde(default)]
    pub cluster_graph: Option<serde_json::Value>,
    /// Skinned glTF asset & AnimSequence clip bindings
    /// (tools/level/gen_ce_level.py `staged_skinned_anims`), which
    /// MJOLNIRLevelLoader's anims.lua attaches; opaque to the bake.
    #[serde(default)]
    pub skinned_anims: Option<serde_json::Value>,
    /// Parametric UE5 Niagara VFX emitter specs
    /// (tools/level/gen_ce_level.py `staged_niagara_fx`), which
    /// MJOLNIRLevelLoader's niagara_fx.lua spawns; opaque to the bake.
    #[serde(default)]
    pub niagara_fx: Option<serde_json::Value>,
    /// Multi-BSP zone-set masks & seam streaming volumes
    /// (tools/level/gen_ce_level.py `staged_zone_sets`), which
    /// MJOLNIRLevelLoader's zonesets.lua evaluates; opaque to the bake.
    #[serde(default)]
    pub zone_sets: Option<serde_json::Value>,
    /// Cutscene camera points, flags & recorded animations
    /// (tools/level/gen_ce_level.py `staged_cinematics`), which
    /// MJOLNIRLevelLoader's cinematics.lua drives; opaque to the bake.
    #[serde(default)]
    pub cinematics: Option<serde_json::Value>,
    /// The game's grass, tufts and stones on the map's ground
    /// (tools/level/scatter_foliage.py), which the loader spawns; opaque to
    /// the bake.
    #[serde(default)]
    pub foliage: Option<serde_json::Value>,
    /// What a player spawns holding, by family of game types (tools/level/
    /// gen_ce_level.py `starting_kits`, from the source scenario's starting
    /// equipment). The entry marked `profile` becomes the scenario's first
    /// player starting profile, which the simulation equips a multiplayer
    /// spawn from when the variant's weapon traits say "the map's"; every
    /// entry's `traits` are for MJOLNIRLevelLoader, which writes those of
    /// the match's game type into the variant it stages.
    #[serde(default)]
    pub starting_equipment: Vec<StartingEquipment>,
    /// CE's "generic" starting kit (tools/level/gen_ce_level.py
    /// `generic_kit`): what a host who chooses GENERIC starting equipment
    /// gets instead of the map's kits. The loader's alone; opaque to the
    /// bake.
    #[serde(default)]
    pub generic_equipment: Option<serde_json::Value>,
    /// CE's scripted devices (tools/level/add_devices.py), which the loader's
    /// devices.lua binds to their machine actors; opaque to the bake (the
    /// machines themselves are `blam.objects`). Without it Yoyorast Island's
    /// base level file (its gates and panic shields) does not bake.
    #[serde(default)]
    pub devices: Option<serde_json::Value>,
    /// Halo 2's machines that move in parts (tools/level/gen_ce_level.py
    /// `add_doors`): each placement's machines and part meshes, which the
    /// loader's doors.lua attaches together; opaque to the bake (the
    /// machines themselves are `blam.objects`).
    #[serde(default)]
    pub doors: Option<serde_json::Value>,
    /// Halo 2's turning parts worn by their machines' actors
    /// (tools/level/gen_ce_level.py `add_gears`), which the loader's
    /// gears.lua dresses and plays the sounds of; opaque to the bake.
    #[serde(default)]
    pub gears: Option<serde_json::Value>,
    /// The look the loader's props.lua puts on a prop's crates (a fresh
    /// Halo 2 conversion's breakable props, tools/level/gen_ce_level.py
    /// `add_physics_props`; an upgrade's `physics_props`): the prop's mesh,
    /// materials and death effects; opaque to the bake (the crates
    /// themselves are `blam.objects`).
    #[serde(default)]
    pub dress: Option<serde_json::Value>,
    /// Fluid Flux over the level's water (the loader's Effects.flux: a
    /// coast domain for a sea, tools/level/gen_ce_level.py `flux_sea`);
    /// opaque to the bake.
    #[serde(default)]
    pub flux: Option<serde_json::Value>,
    /// Opt-in UE5 render mode (`"classic"` or `"ue5"`), recorded for downstream
    /// UE5 upgrade tooling; opaque to the bake.
    #[serde(default)]
    pub render_mode: Option<String>,
    /// World-space & kill/safe trigger volumes for `triggers.lua`; opaque to the bake.
    #[serde(default)]
    pub trigger_volumes: Vec<serde_json::Value>,
    /// Scenario starting profiles (H1/H2 `starting_profiles`) carried into runtime; opaque to the bake.
    #[serde(default)]
    pub starting_profiles: Vec<serde_json::Value>,
    /// Declarative H1/H2/H3 scenario script bindings (startup & volume triggers) for `scenario_scripts.lua`; opaque to the bake.
    #[serde(default)]
    pub scenario_scripts: Option<serde_json::Value>,
    /// Staged campaign AI encounters / squads / zones / firing positions (Wave 3); opaque to the bake.
    #[serde(default)]
    pub ai_encounters: Option<serde_json::Value>,
    /// Opt-in Lumen point/emissive lights (`tools/level/emissive_lights.py`,
    /// `gen_ce_level.py --lumen`); opaque to the bake.
    #[serde(default)]
    pub lights: Option<serde_json::Value>,
    /// Opt-in Lumen mesh-card structure cells (`tools/level/structure_chunks.py`);
    /// opaque to the bake.
    #[serde(default)]
    pub lumen_cells: Option<serde_json::Value>,
    /// Opt-in Lumen shadow shell mesh (`tools/level/shadow_shell.py`);
    /// opaque to the bake.
    #[serde(default)]
    pub shadow_shell: Option<serde_json::Value>,
}

#[derive(Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Canvas {
    pub scenario: String,
    pub origin: [f64; 3],
}

#[derive(Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WarfareMetadata {
    pub protocol: u16,
    pub layout_revision: u16,
    /// Moving zones: extra capture spots per site, Unreal cm (the HUD's fields;
    /// the simulation reads `koth_hill` markers with spawn order site + 3 * k).
    #[serde(default)]
    #[allow(dead_code)]
    pub capture_candidates: Option<Vec<Vec<[f64; 3]>>>,
}

#[derive(Debug, Default, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BlamSection {
    #[serde(default)]
    pub clear: Clear,
    #[serde(default)]
    pub player_starts: Vec<PlayerStart>,
    /// Who players are on this map: replaces the globals' `player
    /// representation` rows, so give every row the game has, in its order.
    /// Each row is `field name: value` as `--set` takes them, for example
    /// `"third person unit": "bipd:objects\\mjolnir\\x\\rider"`. Sets the
    /// scenario's `override globals` flag.
    #[serde(default)]
    pub player_representations: Vec<BTreeMap<String, String>>,
    /// Cutscene flags at these points: the canvas's own first flags, moved
    /// (cloned past the canvas's count). A flag with no `name` keeps the
    /// canvas's name, a `string id` it already has. For `player_teleport` /
    /// `object_teleport`, from the Blam console or a level's script. Kept by
    /// a `clear` of "cutscene flags".
    #[serde(default)]
    pub cutscene_flags: Vec<CutsceneFlag>,
    /// Script point sets (`scripting data`'s `point sets`), for a level's
    /// command scripts (`cs_fly_to ps_name/p0`). They replace the canvas's
    /// own: each is a clone of the canvas set with the most points (so its
    /// points keep their shipped `p0`, `p1` ... ids), renamed and moved, as
    /// flying points (no sector). Written before the clears, which keep them.
    #[serde(default)]
    pub point_sets: Vec<PointSet>,
    /// Names a script can call objects by. A placement claims one with its
    /// `name`; a name no placement claims stays in the block and the engine
    /// refuses any script that uses it. Kept by a `clear` of "object names".
    #[serde(default)]
    pub object_names: Vec<String>,
    /// Device groups, for a placement's `power_group` / `position_group`.
    /// Kept by a `clear` of "device groups".
    #[serde(default)]
    pub device_groups: Vec<DeviceGroup>,
    /// Box trigger volumes, for a script's `volume_test_*`. Kept by a `clear`
    /// of "trigger volumes".
    #[serde(default)]
    pub trigger_volumes: Vec<TriggerVolume>,
    /// HUD callouts in canvas-relative centimetres. Untranslated string IDs
    /// are never passed to the host's global BlamStrings table.
    #[serde(default)]
    pub named_locations: Option<blam_cache::locations::NamedLocations>,
    #[serde(default)]
    pub vehicles: Vec<TypedPlacement>,
    #[serde(default)]
    pub weapons: Vec<TypedPlacement>,
    #[serde(default)]
    pub equipment: Vec<TypedPlacement>,
    #[serde(default)]
    pub objects: Vec<ObjectPlacement>,
    /// Widen a structure BSP's world box (Halo wu). The scenario's boxes tile
    /// the world and decide which BSP a point belongs to; transplanted terrain
    /// larger than its host BSP falls "outside the world" past the old edge.
    #[serde(default)]
    pub world_bounds: Vec<WorldBounds>,
    /// Any other scenario field, by its path in the tag layout, set to a
    /// value in the form the inspector prints — e.g. `"type": "multiplayer"`.
    /// Applied last.
    #[serde(default)]
    pub set: BTreeMap<String, String>,
    /// Give the scenario a map variant palette listing every weapon, vehicle
    /// and scenery tag the level places. Under a multiplayer (Megalo) engine
    /// the simulation builds its map variant from the scenario's placements
    /// and keeps only those whose object has multiplayer data AND whose tag
    /// is in a `map variant palettes` entry; everything else with multiplayer
    /// data is never created (docs/re/megalo_engine.md).
    #[serde(default)]
    pub map_variant: bool,
    /// Forge's budget and quotas for this level, over the palette map's
    /// `forge` defaults: see [`ForgeLimits`].
    #[serde(default)]
    pub forge: Option<ForgeLimits>,
    /// Namespaced building pieces to preload into this map's Forge palette.
    /// The map archive pins these packs as dependencies; their order is saved
    /// in the scenario and never depends on a player's installed pack order.
    #[serde(default)]
    pub forge_packs: Vec<ForgePackRef>,
    /// Existing runtime utility objects available to Forge without placing
    /// hidden instances in the starting layout (spawns and teleporters).
    #[serde(default)]
    pub forge_objects: Vec<ForgeObjectRef>,
    /// Load only these structure BSPs (scenario indices) in the starting zone
    /// set. A standalone map built on its own BSP needs none of the canvas
    /// mission's others, and any that stay active claim their own space:
    /// their collision and their inside-the-world test apply wherever their
    /// boxes reach. The zone set's PVS keeps its entries for these BSPs only
    /// (they are stored one per BSP of the set, in index order).
    #[serde(default)]
    pub active_bsps: Vec<usize>,
    /// Make this structure BSP (a scenario index, the one `active_bsps`
    /// lists) the scenario's only one, at index 0, and drop the canvas
    /// mission's zone sets, designs, seams and other insertion points with
    /// the rest of its BSPs. Applied after `--bsp`, so `--bsp` and
    /// `world_bounds` still name the canvas index. The BSP's own tag must be
    /// built for index 0 (`level collision --bsp-index 0`).
    #[serde(default)]
    pub single_bsp: Option<usize>,
    /// AI bots for a multiplayer game (docs/bots.md): one single-actor squad
    /// per bot cloned from a canvas squad, one zone of firing positions over
    /// the walkable ground, one objective that sends them after the players,
    /// and AI pathfinding generated from the kept BSP's collision.
    #[serde(default)]
    pub bots: Option<Bots>,
    /// Generate AI pathfinding for the level's BSP from its instanced
    /// geometry (docs/engine_ai_pathfinding.md), replacing what the canvas
    /// scenario carries for that BSP. For ground that lives in instances: a
    /// campaign BSP, or a converted terrain. Needs the BSP's payload
    /// (`--bsp` or `--pathfinding-bsp`).
    #[serde(default)]
    pub pathfinding: Option<InstancePathfinding>,
    /// An `.hsc` file (relative to the level file) compiled into the scenario
    /// next to the startup script `clear.scripts` writes. Its names (objects,
    /// device groups, trigger volumes, flags) resolve against the scenario
    /// as the bake leaves it, so the blocks it names must not be cleared.
    /// Needs `clear.scripts`.
    #[serde(default)]
    pub script: Option<PathBuf>,
}

#[derive(Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InstancePathfinding {
    /// Which instances get sectors. `static`: those whose `pathfinding
    /// policy` in the BSP is already static, the only ones the simulation
    /// reads. `ground`: every instance that carries walkable ground (after
    /// `min_ground` has dropped what is too small to matter); the bake sets
    /// their policy to static in the BSP's payload, so this needs `--bsp`.
    pub instances: PathfindingInstances,
    /// How far a sector's points may lie from its plane, wu.
    #[serde(default = "default_plane_tolerance")]
    pub plane_tolerance: f32,
    /// How far a sector's corner may lie inside its convex hull, wu.
    #[serde(default)]
    pub dent: f32,
    /// How far the border between two sectors may move when it is
    /// straightened, wu.
    #[serde(default)]
    pub border: f32,
    /// The most corners a sector may have, straight runs not counted.
    #[serde(default = "default_max_corners")]
    pub max_corners: usize,
    /// Connected ground smaller than this (wu^2 in plan) gets no sectors.
    #[serde(default)]
    pub min_ground: f32,
    /// Floor that shares edges with less than this much floor (wu^2) is left
    /// out before anything else: a rock's facets, say.
    #[serde(default)]
    pub min_island: f32,
    /// A floor with another piece of ground less than this (wu) above it is
    /// cut away there: the upper one is the ground. Both then end on one
    /// line, where a seam joins them. 0: floors are never cut, and a
    /// structure standing on the terrain stays a piece of its own.
    #[serde(default)]
    pub headroom: f32,
    /// How far apart in height two floors' edges may be for a seam to join
    /// them, wu: how far a pad may stand above the ground it lies on.
    #[serde(default = "default_seam_step")]
    pub seam_step: f32,
    /// Water too deep to walk in, from the level's baked Fluid Flux states.
    #[serde(default)]
    pub water: Option<PathfindingWater>,
    /// Optional path (relative to level file) to extracted `ImportedPathfinding` JSON.
    /// When present and non-empty, imports original BSP sectors/links/hints directly
    /// before falling back to regenerated geometry pathfinding.
    #[serde(default)]
    pub original_pathfinding: Option<PathBuf>,
}

/// Standing and running water an AI must not walk into, from the level's
/// baked Fluid Flux states ([flux_water.md](../../../docs/flux_water.md)).
/// The simulation has no water: a river bed is ordinary collision.
#[derive(Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PathfindingWater {
    /// Each baked state's `state.json`, relative to the level file. Its
    /// `height.exr` and `velocity.exr` (and `ground.exr`, when the state
    /// has one) lie beside it.
    pub states: Vec<String>,
    /// Floor further than this under the water's surface (wu) gets no
    /// sectors. About 0.5 is knee to waist deep.
    pub max_depth: f32,
}

/// One baked Fluid Flux state: per texel, the water's surface and its bed,
/// in Unreal centimetres, or no water.
struct WaterState {
    centre: [f64; 2],
    cell: f64,
    res: [usize; 2],
    /// Surface z, cm; NaN where the texel is dry.
    surface: Vec<f32>,
    /// Bed z, cm, when the state carries the ground it was baked on.
    bed: Option<Vec<f32>>,
}

impl WaterState {
    fn load(state: &Path) -> Result<WaterState> {
        let text = std::fs::read_to_string(state).with_context(|| format!("cannot read {}", state.display()))?;
        let v: serde_json::Value = serde_json::from_str(&text).with_context(|| format!("{}", state.display()))?;
        let num = |x: &serde_json::Value| x.as_f64().context("a number");
        let three = |k: &str| -> Result<[f64; 3]> {
            let a = v[k].as_array().with_context(|| format!("{}: no {k}", state.display()))?;
            Ok([num(&a[0])?, num(&a[1])?, num(&a[2])?])
        };
        // A state with no schema is the first format: no ground, no origin.
        if !v["schema"].is_null() && v["schema"].as_str() != Some("mjolnir-flux-state-v2") {
            bail!("{}: schema {} is not one this reads (mjolnir-flux-state-v2, or none)", state.display(), v["schema"]);
        }
        let centre = three("centre")?;
        let origin = if v["origin"].is_null() { [0.0; 3] } else { three("origin")? };
        if origin != [0.0; 3] {
            bail!("{}: a state with a canvas origin other than zero is not read yet", state.display());
        }
        let cell = num(&v["cell"])?;
        let capture = num(&v["capture"])?;
        let res = v["res"].as_array().context("res")?;
        let res = [num(&res[0])? as usize, num(&res[1])? as usize];
        // One channel of a texture, row by row.
        let channel = |name: &str, pick: usize| -> Result<Vec<f32>> {
            let file = Path::new(v[name].as_str().with_context(|| format!("{}: no {name}", state.display()))?)
                .file_name()
                .context("a file name")?
                .to_owned();
            let path = state.with_file_name(file);
            let image = exr::prelude::read_first_rgba_layer_from_file(
                &path,
                |size, _| (size.width(), vec![0f32; size.width() * size.height()]),
                move |(width, pixels): &mut (usize, Vec<f32>), at, (r, g, b, a): (f32, f32, f32, f32)| {
                    pixels[at.y() * *width + at.x()] = [r, g, b, a][pick];
                },
            )
            .with_context(|| format!("cannot read {}", path.display()))?;
            let (width, pixels) = image.layer_data.channel_data.pixels;
            if width != res[0] || pixels.len() != res[0] * res[1] {
                bail!("{}: {} texels, the state says {} x {}", path.display(), pixels.len(), res[0], res[1]);
            }
            Ok(pixels)
        };
        // Height's red is the surface above the capture plane's zero;
        // velocity's blue is the depth; ground's red is the bed under the
        // domain's centre height. All centimetres (tools/level/audit_flux_state.py).
        let (height, depth) = (channel("height", 0)?, channel("velocity", 2)?);
        let surface = height.iter().zip(&depth).map(|(&h, &d)| if d > 1.0 { h + capture as f32 } else { f32::NAN }).collect();
        let bed = if v["ground"].is_null() { None } else { Some(channel("ground", 0)?.iter().map(|&g| centre[2] as f32 - g).collect()) };
        Ok(WaterState { centre: [centre[0], centre[1]], cell, res, surface, bed })
    }

    /// The texel over a point given in simulation world units.
    fn texel(&self, x: f32, y: f32) -> Option<usize> {
        // Unreal centimetres: 304.8 to the world unit, y the other way.
        let col = (x as f64 * 304.8 - self.centre[0]) / self.cell + self.res[0] as f64 / 2.0;
        let row = (-(y as f64) * 304.8 - self.centre[1]) / self.cell + self.res[1] as f64 / 2.0;
        (col >= 0.0 && row >= 0.0 && (col as usize) < self.res[0] && (row as usize) < self.res[1])
            .then(|| row as usize * self.res[0] + col as usize)
    }
}

struct Water {
    states: Vec<WaterState>,
    max_depth: f32,
}

impl Water {
    fn load(cfg: &PathfindingWater, level_dir: &Path) -> Result<Water> {
        let states = cfg.states.iter().map(|s| WaterState::load(&level_dir.join(s))).collect::<Result<Vec<_>>>()?;
        Ok(Water { states, max_depth: cfg.max_depth })
    }

    /// How far under water a point is, wu: the deepest any state says.
    fn depth(&self, p: [f32; 3]) -> Option<f32> {
        self.states
            .iter()
            .filter_map(|s| s.texel(p[0], p[1]).map(|t| s.surface[t]).filter(|z| !z.is_nan()))
            .map(|surface| surface / 304.8 - p[2])
            .reduce(f32::max)
    }

    /// How far a point is from the bed the state was baked on, wu: a check
    /// that the state and the collision are the same place.
    fn off_bed(&self, p: [f32; 3]) -> Option<f32> {
        self.states
            .iter()
            .filter_map(|s| {
                let bed = s.bed.as_ref()?;
                s.texel(p[0], p[1]).filter(|&t| !s.surface[t].is_nan()).map(|t| (bed[t] / 304.8 - p[2]).abs())
            })
            .reduce(f32::min)
    }
}


fn default_seam_step() -> f32 {
    blam_sbsp::pathfinding::STEP_HEIGHT
}

#[derive(Debug, Clone, Copy, PartialEq, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PathfindingInstances {
    Static,
    Ground,
}

/// Pathfinding generated for a BSP's instanced geometry
/// ([`generate_ground`]), before it is written into the scenario.
struct Ground {
    instances: Vec<blam_sbsp::navmesh::Instance>,
    polygons: usize,
    /// Floors cut where another piece of ground lies closely over them, and
    /// surfaces that are no ground themselves and name the sector beneath.
    cut: usize,
    beneath: usize,
    /// Floors left out as under water, their plan area, and how far their
    /// middles lie from the bed the water was baked on (median, wu).
    drowned: (usize, f64, Option<f32>),
    /// Each connected piece of ground that got sectors, largest first: its
    /// plan area (wu^2), its middle, and how many sectors.
    pieces: Vec<(f64, [f64; 2], usize)>,
    mesh: blam_sbsp::navmesh::Mesh,
    pf: blam_sbsp::pathfinding::Pathfinding,
    /// For each instance that gets a pathfinding object, one ref per
    /// collision surface of its definition: a sector, or -1.
    refs: BTreeMap<usize, Vec<i32>>,
}

/// Generate sectors over a BSP payload's instanced geometry
/// (docs/engine_ai_pathfinding.md).
fn generate_ground(cfg: &InstancePathfinding, sbsp: &[u8], level_dir: &Path) -> Result<Ground> {
    use blam_sbsp::navmesh::{self, Options, POLICY_STATIC};
    use blam_sbsp::pathfinding;
    // An instance that copies the shell is not ground of its own.
    let copies = pathfinding::shell_collision(sbsp)
        .and_then(|shell| pathfinding::shell_copies(sbsp, &shell))
        .unwrap_or_default();
    let (instances, polygons) = navmesh::instance_polygons(sbsp, &|i, inst| {
        (cfg.instances == PathfindingInstances::Ground || inst.policy == POLICY_STATIC)
            && !copies.get(i).copied().unwrap_or(false)
    })
    .map_err(|e| anyhow::anyhow!("pathfinding: {e}"))?;
    let options = Options {
        plane_tolerance: cfg.plane_tolerance,
        max_ring: cfg.max_corners,
        dent: cfg.dent,
        border: cfg.border,
        min_island_area: cfg.min_island,
        seam_step: cfg.seam_step,
        ..Options::default()
    };
    // Floor too deep under water is no ground. A polygon is judged at its
    // middle: a bridge deck over a river is above the surface there.
    let water = cfg.water.as_ref().map(|w| Water::load(w, level_dir)).transpose()?;
    let middle = |p: &navmesh::Polygon| {
        let n = p.ring.len().max(1) as f32;
        [0, 1, 2].map(|k| p.ring.iter().map(|v| v[k]).sum::<f32>() / n)
    };
    let dry = |_: usize, p: &navmesh::Polygon| water.as_ref().is_none_or(|w| w.depth(middle(p)).is_none_or(|d| d <= w.max_depth));
    // Where one piece of ground lies closely over another, the lower one
    // gives way, so the pieces meet on a line and join.
    let raw = polygons;
    let (polygons, cut) = if cfg.headroom > 0.0 {
        let piece = navmesh::ground_pieces(&raw, &dry, &options).map_err(|e| anyhow::anyhow!("pathfinding: {e}"))?;
        navmesh::cut_covered(&raw, &piece, cfg.headroom)
    } else {
        (raw.clone(), navmesh::Cut { source: (0..raw.len() as u32).collect(), touched: vec![false; raw.len()], ..Default::default() })
    };
    let (mesh, pf) = navmesh::generate(&polygons, &dry, &options, cfg.min_ground)
        .map_err(|e| anyhow::anyhow!("pathfinding: {e}"))?;
    let mut by_piece: BTreeMap<usize, (f64, [f64; 2], usize)> = BTreeMap::new();
    for (sector, &surface) in pf.sector_surface.iter().enumerate() {
        let ring = blam_sbsp::unpack16::polygon(&mesh.collision, surface);
        let n = ring.len();
        let area = (0..n).map(|k| (ring[k][0] * ring[(k + 1) % n][1] - ring[(k + 1) % n][0] * ring[k][1]) as f64).sum::<f64>().abs() / 2.0;
        let e = by_piece.entry(pf.component[sector]).or_insert((0.0, [0.0; 2], 0));
        e.0 += area;
        for k in 0..2 {
            e.1[k] += area * ring.iter().map(|v| v[k] as f64).sum::<f64>() / n as f64;
        }
        e.2 += 1;
    }
    let mut pieces: Vec<(f64, [f64; 2], usize)> =
        by_piece.into_values().map(|(a, c, n)| (a, [c[0] / a.max(1e-9), c[1] / a.max(1e-9)], n)).collect();
    pieces.sort_by(|x, y| y.0.total_cmp(&x.0));
    let mut drowned = (0usize, 0f64, None);
    if let Some(w) = &water {
        let mut off: Vec<f32> = Vec::new();
        for p in raw.iter().filter(|p| p.ring.len() >= 3 && !dry(0, p)) {
            let (a, b, c) = (p.ring[0], p.ring[1], p.ring[2]);
            let up = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
            let n = p.ring.len();
            let twice: f32 = (0..n).map(|k| p.ring[k][0] * p.ring[(k + 1) % n][1] - p.ring[(k + 1) % n][0] * p.ring[k][1]).sum();
            if up > 0.0 {
                drowned.0 += 1;
                drowned.1 += twice.abs() as f64 / 2.0;
                off.extend(w.off_bed(middle(p)));
            }
        }
        off.sort_by(f32::total_cmp);
        drowned.2 = off.get(off.len() / 2).copied();
    }
    pf.check_rings().map_err(|e| anyhow::anyhow!("pathfinding: {e}"))?;
    pf.check_hints().map_err(|e| anyhow::anyhow!("pathfinding: {e}"))?;
    let mut refs: BTreeMap<usize, Vec<i32>> = BTreeMap::new();
    if cfg.instances == PathfindingInstances::Static {
        // Every static instance is read, sectors or not.
        for p in &polygons {
            refs.entry(p.object as usize).or_insert_with(|| vec![-1; instances[p.object as usize].surfaces]);
        }
    }
    // A surface names the sector of the largest piece of it that is ground.
    let plan = |ring: &[[f32; 3]]| -> f64 {
        let mut twice = 0f64;
        for k in 0..ring.len() {
            let (a, b) = (ring[k], ring[(k + 1) % ring.len()]);
            twice += a[0] as f64 * b[1] as f64 - b[0] as f64 * a[1] as f64;
        }
        twice.abs() / 2.0
    };
    let mut largest: Vec<f64> = vec![-1.0; raw.len()];
    for (n, p) in polygons.iter().enumerate() {
        if let Some(sector) = mesh.surface_of[n].and_then(|s| pf.surface_sector[s as usize]) {
            let (i, source, area) = (p.object as usize, cut.source[n] as usize, plan(&p.ring));
            if area > largest[source] {
                largest[source] = area;
                refs.entry(i).or_insert_with(|| vec![-1; instances[i].surfaces])[p.surface as usize] = sector as i32;
            }
        }
    }
    // An instance we make static loses the simulation's own fallback for a
    // surface with no sector, a ray 4 wu down to whatever ground is there.
    // Give it back: a surface an AI could stand on that is no ground itself
    // (a trim strip, a facet too small to count) names the sector under its
    // middle, within those 4 wu, or failing that the nearest one beside it.
    let mut beneath = 0;
    if cfg.instances == PathfindingInstances::Ground {
        const CELL: f32 = 8.0;
        let mut grid: std::collections::HashMap<(i32, i32), Vec<usize>> = Default::default();
        for (sector, &surface) in pf.sector_surface.iter().enumerate() {
            let ring = blam_sbsp::unpack16::polygon(&mesh.collision, surface);
            let (mut lo, mut hi) = ([f32::MAX; 2], [f32::MIN; 2]);
            for v in &ring {
                for k in 0..2 {
                    lo[k] = lo[k].min(v[k]);
                    hi[k] = hi[k].max(v[k]);
                }
            }
            for x in (lo[0] / CELL).floor() as i32..=(hi[0] / CELL).floor() as i32 {
                for y in (lo[1] / CELL).floor() as i32..=(hi[1] / CELL).floor() as i32 {
                    grid.entry((x, y)).or_default().push(sector);
                }
            }
        }
        for p in &raw {
            let Some(r) = refs.get_mut(&(p.object as usize)) else { continue };
            if r[p.surface as usize] >= 0 || p.ring.len() < 3 {
                continue;
            }
            let n = p.ring.len() as f32;
            let m = [0, 1, 2].map(|k| p.ring.iter().map(|v| v[k]).sum::<f32>() / n);
            let (a, b, c) = (p.ring[0], p.ring[1], p.ring[2]);
            let (u, v) = ([b[0] - a[0], b[1] - a[1], b[2] - a[2]], [c[0] - a[0], c[1] - a[1], c[2] - a[2]]);
            let normal = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
            let len = (normal[0] * normal[0] + normal[1] * normal[1] + normal[2] * normal[2]).sqrt();
            if len < 1e-9 || normal[2] / len < 0.3 {
                continue;
            }
            let mut best: Option<(usize, f32)> = None;
            for &sector in grid.get(&((m[0] / CELL).floor() as i32, (m[1] / CELL).floor() as i32)).into_iter().flatten() {
                if let Some(z) = pathfinding::Pathfinding::surface_z(&mesh.collision, pf.sector_surface[sector], m[0], m[1]) {
                    if z <= m[2] + 0.25 && m[2] - z < 4.0 && best.is_none_or(|(_, bz)| z > bz) {
                        best = Some((sector, z));
                    }
                }
            }
            // Nothing under it (a facet of a steep bank, a bed too deep):
            // the nearest ground beside it, within 3 wu in plan and 2 wu in
            // height, so a unit that slid there can find its way out.
            if best.is_none() {
                let (cx, cy) = ((m[0] / CELL).floor() as i32, (m[1] / CELL).floor() as i32);
                let mut nearest: Option<(usize, f32)> = None;
                for x in cx - 1..=cx + 1 {
                    for y in cy - 1..=cy + 1 {
                        for &sector in grid.get(&(x, y)).into_iter().flatten() {
                            let ring = blam_sbsp::unpack16::polygon(&mesh.collision, pf.sector_surface[sector]);
                            for k in 0..ring.len() {
                                let (a, b) = (ring[k], ring[(k + 1) % ring.len()]);
                                let d = [b[0] - a[0], b[1] - a[1]];
                                let t = (((m[0] - a[0]) * d[0] + (m[1] - a[1]) * d[1]) / (d[0] * d[0] + d[1] * d[1]).max(1e-9)).clamp(0.0, 1.0);
                                let q = [a[0] + d[0] * t, a[1] + d[1] * t, a[2] + (b[2] - a[2]) * t];
                                let far = ((q[0] - m[0]).powi(2) + (q[1] - m[1]).powi(2)).sqrt();
                                if far < 3.0 && (q[2] - m[2]).abs() < 2.0 && nearest.is_none_or(|(_, n)| far < n) {
                                    nearest = Some((sector, far));
                                }
                            }
                        }
                    }
                }
                best = nearest;
            }
            if let Some((sector, _)) = best {
                r[p.surface as usize] = sector as i32;
                beneath += 1;
            }
        }
    }
    if refs.is_empty() {
        bail!(match cfg.instances {
            PathfindingInstances::Static => "pathfinding: no instance of the BSP has a static pathfinding policy",
            PathfindingInstances::Ground => "pathfinding: no instance of the BSP carries walkable ground",
        });
    }
    Ok(Ground { instances, polygons: raw.len(), cut: cut.cut, beneath, drowned, pieces, mesh, pf, refs })
}

fn default_plane_tolerance() -> f32 {
    0.2
}

fn default_max_corners() -> usize {
    16
}

#[derive(Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Bots {
    /// The canvas squad each bot squad is cloned from, by name: its character
    /// palette entry, team and designer cell come with it.
    pub squad: String,
    /// How many bot squads, `bot_0` .. `bot_<n-1>`. Defaults to one per spawn.
    #[serde(default)]
    pub count: Option<usize>,
    /// Where each bot squad stands when placed (cycled). Defaults to the
    /// level's player starts.
    #[serde(default)]
    pub spawns: Vec<PlayerStart>,
    /// The bots' weapon: a substring of a weapon palette entry's tag path
    /// (`plasma_rifle`). Unset keeps the donor's.
    #[serde(default)]
    pub weapon: Option<String>,
    /// Firing position grid spacing, Halo wu; widened until the zone's 2048
    /// limit holds, or narrowed (to 1 wu at most) until each area can have
    /// eight.
    #[serde(default = "default_bot_spacing")]
    pub spacing: f64,
    /// How many areas the firing positions are split into (a grid).
    #[serde(default = "default_bot_areas")]
    pub areas: usize,
    /// The canvas zone and objective the bots' own are cloned from.
    #[serde(default)]
    pub zone: usize,
    #[serde(default)]
    pub objective: usize,
    /// Megalo labels whose objects are places to hold (`koth_hill`): each
    /// such object with a boundary gets a zone area of its own, firing
    /// positions inside its boundary, and a task named after it,
    /// `<label>_<spawn order>`, that a squad is sent to with `ai_set_task`.
    #[serde(default)]
    pub objectives: Vec<String>,
    /// Squads that come to a place to hold in waves: for every labelled
    /// object `objectives` picks, `squads` single-actor squads
    /// `wave_<place>_<k>`, standing on the ground just outside its boundary,
    /// with that place's task as their first. A game type's director places
    /// them (`ai_place`) and they go and hold it.
    #[serde(default)]
    pub waves: Option<BotWaves>,
    /// The kinds of bot the map offers, each with `count` squads of its own
    /// named `<name>_<k>`: MJOLNIRHud places the kind the host chose. Without
    /// any, one kind `bot` from the donor squad and `weapon`.
    #[serde(default)]
    pub types: Vec<BotType>,
}

#[derive(Debug, Clone, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BotWaves {
    /// Squads per place, `wave_<place>_0` .. `wave_<place>_<squads - 1>`.
    /// With `transport`, its troop seats instead.
    #[serde(default)]
    pub squads: usize,
    /// The vehicle that brings a place's wave, whose troop seats set
    /// `squads`: one single-actor squad per seat, so a full wave fills it.
    #[serde(default)]
    pub transport: Option<WaveTransport>,
    /// `"legendary"`: the bake adds a script per place,
    /// `wave_vitality_<place>`, that raises each of its wave squads' units to
    /// the legendary body and shield vitality of its character's tag. A
    /// Megalo match plays at Normal, so AI otherwise take their normal
    /// vitality (an Elite 75 and 75, legendary 100 and 135). It sets the
    /// maximum only: a unit at full stays full, a hurt one is not healed. A
    /// game type's director calls it after placing the place's wave.
    #[serde(default)]
    pub vitality: Option<String>,
    /// The kind of bot each squad is (cycled): names of `bots.types`.
    #[serde(default)]
    pub kinds: Vec<String>,
    /// How far outside a place's boundary its wave squads stand, wu.
    #[serde(default = "default_wave_distance")]
    pub distance: f32,
    /// Waves that get harder: instead of squads per place, a pool per tier
    /// of `forks` transports' worth, `wave_t<tier>_<fork>_<k>` (`squads` per
    /// fork). A game type's director picks the tier, sends a fork's squads to
    /// the place it attacks (`ai_set_task`) and calls `wave_vitality_t<tier>`.
    /// `kinds` and `vitality` above are then unused.
    #[serde(default)]
    pub tiers: Vec<WaveTier>,
    /// How many of a tier's transports may be out at once (one per site).
    #[serde(default = "default_wave_forks")]
    pub forks: usize,
}

fn default_wave_distance() -> f32 {
    6.0
}

fn default_wave_forks() -> usize {
    3
}

#[derive(Debug, Clone, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WaveTier {
    /// The kind of bot each seat is (cycled): names of `bots.types`.
    pub kinds: Vec<String>,
    /// `"legendary"`: the tier's script raises each unit's maximum vitality to
    /// its character's legendary values (times `scale`). Unset: as placed.
    #[serde(default)]
    pub vitality: Option<String>,
    /// A multiple of `vitality`'s values.
    #[serde(default = "default_tier_scale")]
    pub scale: f32,
}

fn default_tier_scale() -> f32 {
    1.0
}

impl BotWaves {
    /// Every wave squad the bake makes: per place, or the tiers' pools.
    fn total(&self, places: usize) -> usize {
        if self.tiers.is_empty() {
            self.squads * places
        } else {
            self.tiers.len() * self.forks * self.squads
        }
    }
}

#[derive(Debug, Clone, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WaveTransport {
    /// The vehicle tag (`objects\vehicles\covenant\tuning_fork\tuning_fork`).
    pub vehicle: String,
    /// The label its troop seats start with, the one a runtime loads and
    /// unloads by (`fork_p`). Its seats so labelled whose AI seat type is
    /// passenger are the troop seats (cargo seats share the prefix).
    pub seats: String,
}

/// A character tag's legendary (body, shield) vitality.
fn character_legendary_vitality(indices: &[&index::Index], oodle: &[PathBuf], character: &str) -> Result<(f32, f32)> {
    let want = format!("/{}-character", character.replace('\\', "/").to_lowercase());
    let mut file = None;
    for idx in indices {
        let by_group = idx.by_group();
        if let Some(entry) = by_group
            .get("character")
            .and_then(|v| v.iter().find(|e| e.path.to_lowercase().replace('\\', "/").contains(&want)).copied())
        {
            file = Some(idx.read(entry, None, oodle)?);
            break;
        }
    }
    let file = file.with_context(|| format!("bots.waves.vitality: no character tag {character} (the CE runtime's bot characters: --extra-paks)"))?;
    let v = read_many(
        &file,
        &[
            "vitality properties[0].legendary body vitality".to_string(),
            "vitality properties[0].legendary shield vitality".to_string(),
        ],
    )?;
    match (&v[0], &v[1]) {
        (Some(Scalar::Real(body)), Some(Scalar::Real(shield))) if *body > 0.0 => Ok((*body, *shield)),
        _ => bail!("bots.waves.vitality: {character} has no legendary vitality of its own"),
    }
}

/// The `wave_vitality_<place>` scripts (`BotWaves::vitality`).
fn wave_vitality_scripts(indices: &[&index::Index], oodle: &[PathBuf], bots: &Bots, places: &[String]) -> Result<String> {
    let character_of = |kind: &String| -> Result<&str> {
        bots.types
            .iter()
            .find(|t| &t.name == kind)
            .and_then(|t| t.character.as_deref())
            .with_context(|| format!("bots.waves.vitality: bot type {kind:?} names no character"))
    };
    // Tiers: a script per tier with vitality, over its whole pool.
    if let Some(w) = bots.waves.as_ref().filter(|w| !w.tiers.is_empty() && w.squads > 0) {
        let mut out = String::from("\n; bots.waves.tiers: each tier's legendary vitality, from its characters\n");
        let mut said = Vec::new();
        for (t, tier) in w.tiers.iter().enumerate() {
            match tier.vitality.as_deref() {
                None => continue,
                Some("legendary") => {}
                Some(other) => bail!("bots.waves.tiers[{t}].vitality: {other:?}; only \"legendary\" is known"),
            }
            let mut kinds = Vec::new();
            for kind in &tier.kinds {
                let (b, sh) = character_legendary_vitality(indices, oodle, character_of(kind)?)?;
                kinds.push((b * tier.scale, sh * tier.scale));
            }
            out.push_str(&format!("(script static void wave_vitality_t{t}\n"));
            for f in 0..w.forks {
                for k in 0..w.squads {
                    let (body, shield) = kinds[k % kinds.len()];
                    out.push_str(&format!("  (units_set_maximum_vitality (ai_actors wave_t{t}_{f}_{k}) {body} {shield})\n"));
                }
            }
            out.push_str(")\n");
            said.push(format!("t{t} x{}", tier.scale));
        }
        if !said.is_empty() {
            println!("  bots    wave vitality: {}", said.join(", "));
        }
        return Ok(out);
    }
    let Some(w) = bots.waves.as_ref().filter(|w| w.vitality.is_some() && w.squads > 0) else {
        return Ok(String::new());
    };
    if w.vitality.as_deref() != Some("legendary") {
        bail!("bots.waves.vitality: only \"legendary\" is known");
    }
    let mut kinds = Vec::new();
    for kind in &w.kinds {
        let character = bots
            .types
            .iter()
            .find(|t| &t.name == kind)
            .and_then(|t| t.character.as_deref())
            .with_context(|| format!("bots.waves.vitality: bot type {kind:?} names no character"))?;
        kinds.push(character_legendary_vitality(indices, oodle, character)?);
    }
    let mut out = String::from("\n; bots.waves.vitality: each wave squad's legendary vitality, from its character\n");
    for place in places {
        out.push_str(&format!("(script static void wave_vitality_{place}\n"));
        for k in 0..w.squads {
            let (body, shield) = kinds[k % kinds.len()];
            out.push_str(&format!("  (units_set_maximum_vitality (ai_actors wave_{place}_{k}) {body} {shield})\n"));
        }
        out.push_str(")\n");
    }
    println!(
        "  bots    wave vitality: {} script(s), legendary {}",
        places.len(),
        kinds.iter().map(|(b, s)| format!("{b}/{s}")).collect::<Vec<_>>().join(", ")
    );
    Ok(out)
}

/// How many troop seats `t.vehicle` has: seats labelled `t.seats...` with AI
/// seat type passenger, read from its tag.
fn transport_troop_seats(idx: &index::Index, oodle: &[PathBuf], t: &WaveTransport) -> Result<usize> {
    let want = t.vehicle.replace('\\', "/").to_lowercase();
    let by_group = idx.by_group();
    let entry = by_group
        .get("vehicle")
        .and_then(|v| v.iter().find(|e| e.path.to_lowercase().replace('\\', "/").contains(&format!("{want}-vehicle"))).copied())
        .with_context(|| format!("bots.waves.transport: no vehicle tag {}", t.vehicle))?;
    let file = idx.read(entry, None, oodle)?;
    let mut paths = Vec::new();
    for k in 0..64 {
        paths.push(format!("unit.seats[{k}].label"));
        paths.push(format!("unit.seats[{k}].ai seat type"));
    }
    let values = read_many(&file, &paths)?;
    let mut seats = 0;
    for pair in values.chunks(2) {
        let (Some(label), Some(kind)) = (&pair[0], &pair[1]) else { break };
        let label = label.display();
        if label.trim_matches('"').starts_with(&t.seats) && kind.display().to_lowercase().contains("passenger") {
            seats += 1;
        }
    }
    if seats == 0 {
        let seen: Vec<String> = values.iter().take(6).map(|v| v.as_ref().map_or("-".into(), |s| s.display())).collect();
        bail!("bots.waves.transport: {} has no passenger seats labelled {}* (read {})", t.vehicle, t.seats, seen.join(", "));
    }
    Ok(seats)
}

#[derive(Debug, Clone, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BotType {
    /// The squads' name prefix (`spartan` -> `spartan_0` ..).
    pub name: String,
    /// The character: a substring of a `character palette` entry's tag path,
    /// or a character tag's full path (`objects\characters\...`), added to
    /// the palette when no entry names it. Unset keeps the donor squad's.
    #[serde(default)]
    pub character: Option<String>,
    /// A substring of a weapon palette entry's path; unset, `bots.weapon`.
    #[serde(default)]
    pub weapon: Option<String>,
    /// Weapons handed out in turn, squad `k` taking the `k`th (cycled): a
    /// mixed arsenal. Replaces `weapon` when given.
    #[serde(default)]
    pub weapons: Vec<String>,
    /// The squads' team (`covenant`, `berserk_hostile_to_all` ...). A human
    /// character fights players only on a team that is not theirs.
    #[serde(default)]
    pub team: Option<String>,
    /// A kind for `waves` alone: no `<name>_<k>` squads of its own (a map's
    /// squads are few, 512 on a scenario).
    #[serde(default)]
    pub wave_only: bool,
}

impl Bots {
    /// The kinds with squads of their own.
    fn kinds(&self) -> Vec<BotType> {
        if self.types.is_empty() {
            vec![BotType { name: "bot".into(), character: None, weapon: None, weapons: Vec::new(), team: None, wave_only: false }]
        } else {
            self.types.iter().filter(|t| !t.wave_only).cloned().collect()
        }
    }
}

fn default_bot_spacing() -> f64 {
    2.5
}

fn default_bot_areas() -> usize {
    16
}

/// A bot kind as the bake resolved it: name, character palette entry,
/// weapon palette entries, team.
type ResolvedKind = (String, Option<usize>, Vec<usize>, Option<String>);

/// A place for bots to hold: a placed object whose Megalo label is one of
/// `bots.objectives`, with its boundary.
#[derive(Debug, Clone)]
pub struct BotObjective {
    /// The selected label, before spawn order and any duplicate suffix.
    label: String,
    /// The task's and area's name, `<label>_<spawn order>`.
    pub name: String,
    /// Where it stands, relative to the canvas origin, Unreal cm.
    pub pos: [f64; 3],
    /// Its boundary: a cylinder `radius` across, from `down` under to `up`
    /// over its position, wu.
    pub radius: f32,
    pub up: f32,
    pub down: f32,
}

/// The objects of the level a bot can hold: those whose Megalo label is one
/// of `labels` and whose boundary is a cylinder, sphere or box, in the level's
/// order. Two with the same spawn order take a running suffix.
fn bot_objectives(objects: &[ObjectPlacement], labels: &[String]) -> Result<Vec<BotObjective>> {
    let mut out: Vec<BotObjective> = Vec::new();
    for o in objects {
        let field = |k: &str| o.set.get(&format!("multiplayer data.{k}")).map(String::as_str);
        let Some(label) = field("megalo label").filter(|l| labels.iter().any(|w| w == l)) else { continue };
        let shape = field("boundary shape").unwrap_or("none");
        if !matches!(shape, "cylinder" | "sphere" | "box") {
            println!("  note    bots: a {label} object with a {shape} boundary is not held");
            continue;
        }
        let num = |k: &str| -> Result<f32> {
            let v = field(k).with_context(|| format!("bots: a {label} object has no {k}"))?;
            v.parse::<f32>().with_context(|| format!("bots: {label} {k} = {v}"))
        };
        // Keep bots' firing positions within the inscribed circle, which
        // fits whatever the box's facing.
        let width = num("boundary width or radius")?;
        let radius = if shape == "box" { width.min(num("boundary box length")?) / 2.0 } else { width };
        let (up, down) = if shape == "sphere" { (radius, radius) } else { (num("boundary positive height")?, num("boundary negative height")?) };
        let order = field("spawn order").unwrap_or("0");
        let mut name = format!("{label}_{order}");
        let mut k = 1;
        while out.iter().any(|x| x.name == name) {
            name = format!("{label}_{order}_{k}");
            k += 1;
        }
        out.push(BotObjective { label: label.to_owned(), name, pos: o.pos, radius, up, down });
    }
    Ok(out)
}

/// The grids a place's firing positions are tried on, coarsest first, wu: the
/// first that gives `BOT_HOLD_WANT` is kept. A Halo 1 hill is 2.3 wu across,
/// a Pelican Warfare capture site 6.6.
const BOT_HOLD_SPACING: [f32; 7] = [3.0, 2.5, 2.0, 1.5, 1.0, 0.75, 0.5];
/// Enough positions to stand a few squads in; at most `BOT_HOLD_MAX`, to
/// leave the zone's 2048 to the rest of the map.
const BOT_HOLD_WANT: usize = 32;
const BOT_HOLD_MAX: usize = 64;
/// How far inside a place's boundary its firing positions stay, wu, and at
/// most a quarter of its radius: an AI stops short of its position, and one
/// stopped 0.3 wu outside a Pelican Warfare hill from a position on its rim.
const BOT_HOLD_INSET: f32 = 1.0;

/// The area tasks the bots' objective always has, `area_0` .. `area_15`:
/// MJOLNIRHud sends a roaming bot to a random one of them (`Bots.AREAS` in
/// Scripts/bots.lua) whatever the map baked, so a map with fewer areas
/// repeats them and one with more shares them out.
const BOT_AREA_TASKS: usize = 16;

/// Grid cells with no firing positions are dropped before enforcing this limit.
const BOT_MAX_AREAS: usize = 32;

fn bot_grid_side(areas: usize) -> usize {
    (areas.clamp(1, BOT_MAX_AREAS) as f32).sqrt().ceil() as usize
}

/// The areas task `area_<task>` covers, of `areas` (at least one): every
/// area whose index is `task` modulo the task count or, on a map with fewer
/// areas than tasks, the area at `task` modulo the area count.
fn area_task_members(task: usize, areas: usize) -> Vec<usize> {
    let shared: Vec<usize> = (task..areas).step_by(BOT_AREA_TASKS).collect();
    if shared.is_empty() {
        vec![task % areas]
    } else {
        shared
    }
}

/// The order the bots' squads take `points` (the spawns) in: the first, then
/// each time the one farthest from all those already taken. A level lists its
/// starts a base at a time, so in its own order the first bots of a match all
/// stood at one base.
fn spread_order(points: &[[f64; 3]]) -> Vec<usize> {
    let mut order = Vec::with_capacity(points.len());
    // Each untaken point's distance to the nearest taken one; None once taken.
    let mut nearest: Vec<Option<f64>> = vec![Some(f64::INFINITY); points.len()];
    let mut next = (!points.is_empty()).then_some(0);
    while let Some(taken) = next {
        order.push(taken);
        nearest[taken] = None;
        for (i, p) in points.iter().enumerate() {
            if let Some(d) = nearest[i] {
                let dd: f64 = (0..3).map(|k| (p[k] - points[taken][k]).powi(2)).sum();
                nearest[i] = Some(d.min(dd));
            }
        }
        // The farthest; on a tie the earliest.
        next = nearest
            .iter()
            .enumerate()
            .filter_map(|(i, d)| d.map(|d| (i, d)))
            .max_by(|a, b| a.1.total_cmp(&b.1).then(b.0.cmp(&a.0)))
            .map(|(i, _)| i);
    }
    order
}

/// `<CODE>.bots.json`, which a map's pack ships beside its level file
/// (`map/bots.json`), in Unreal cm, the frame the game's actors report:
/// - `starts`: where each bot squad index stands (every kind's squad `k` on
///   start `k`); MJOLNIRHud places each bot on the free squad whose start
///   suits its side (docs/bots.md "Where bots spawn");
/// - `areas`: each zone area's extent, `[x0, y0, x1, y1]`, the grid cell
///   its firing positions came from;
/// - `tasks`: the areas each task `area_<k>` covers. MJOLNIRHud places a
///   bot again when it stays put under an area task far from that task's
///   areas (docs/bots.md "Why bots stand still").
fn bots_record(starts: &[[f64; 3]], areas: &[[f64; 4]]) -> serde_json::Value {
    let tenth = |v: f64| (v * 10.0).round() / 10.0;
    let tasks: Vec<Vec<usize>> = if areas.is_empty() {
        Vec::new()
    } else {
        (0..BOT_AREA_TASKS).map(|k| area_task_members(k, areas.len())).collect()
    };
    serde_json::json!({
        "schema_version": 1,
        "starts": starts.iter().map(|p| p.map(tenth)).collect::<Vec<_>>(),
        "areas": areas.iter().map(|a| a.map(tenth)).collect::<Vec<_>>(),
        "tasks": tasks,
    })
}

/// The finest grid the bots' firing positions narrow to, wu.
const BOT_SPACING_MIN: f32 = 1.0;
/// The firing positions per area the grid narrows to give, where it can.
const BOT_POSITIONS_PER_AREA: usize = 8;

#[derive(Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorldBounds {
    pub bsp: usize,
    pub min: [f64; 3],
    pub max: [f64; 3],
}

#[derive(Debug, Default, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Clear {
    #[serde(default)]
    pub squads: bool,
    #[serde(default)]
    pub bipeds: bool,
    #[serde(default)]
    pub weapons: bool,
    #[serde(default)]
    pub vehicles: bool,
    #[serde(default)]
    pub equipment: bool,
    #[serde(default)]
    pub scripts: bool,
    /// Any other root block to empty, by its name in the tag layout, e.g.
    /// `"machines"` or `"scenario kill triggers"`. Named before the flags so a
    /// file can strip a mission down to bare geometry in one list.
    #[serde(default)]
    pub blocks: Vec<String>,
}

#[derive(Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlayerStart {
    pub pos: [f64; 3],
    #[serde(default)]
    pub yaw: f64,
}

#[derive(Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CutsceneFlag {
    pub pos: [f64; 3],
    #[serde(default)]
    pub yaw: f64,
    /// Degrees, positive up.
    #[serde(default)]
    pub pitch: f64,
    #[serde(default)]
    pub name: Option<String>,
}

/// A named point set: positions in Unreal centimetres from the canvas origin,
/// like every other position, named `p0`, `p1` ... in order.
#[derive(Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PointSet {
    pub name: String,
    pub points: Vec<[f64; 3]>,
}

#[derive(Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeviceGroup {
    pub name: String,
    #[serde(default)]
    pub initial_value: f64,
    #[serde(default)]
    pub flags: u32,
}

/// A box volume. `pos` is its corner, in Unreal centimetres from the canvas
/// origin like every other position; `forward` and `up` are unit vectors in
/// Blam's frame and `extents` its size along forward, left and up, in wu.
#[derive(Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TriggerVolume {
    pub name: String,
    pub pos: [f64; 3],
    pub forward: [f64; 3],
    pub up: [f64; 3],
    pub extents: [f64; 3],
}

#[derive(Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TypedPlacement {
    #[serde(rename = "type")]
    pub kind: String,
    /// A tag of the level's own, by path, in place of the one `type` names
    /// in the palette map: a custom vehicle or weapon built with `new-tag`.
    /// `type` then only labels it.
    #[serde(default)]
    pub tag: Option<String>,
    pub pos: [f64; 3],
    #[serde(default)]
    pub yaw: f64,
    #[serde(default)]
    pub pitch: f64,
    #[serde(default)]
    pub roll: f64,
    /// An entry of `blam.object_names`, for a level's script.
    #[serde(default)]
    pub name: Option<String>,
    /// `false` leaves it for a script's `object_create` ("not automatically").
    #[serde(default = "yes")]
    pub placed: bool,
    /// Further fields of the placement, relative to its element, e.g.
    /// `"permutation data.variant name": "rocket"` (the Warthog's rocket
    /// turret).
    #[serde(default)]
    pub set: BTreeMap<String, String>,
}

/// Custom script-only tags must stay out of the independent multiplayer
/// creation path. Scenario placements and their named palette references are
/// retained for HaloScript object_create; stock Forge choices remain available.
fn typed_map_variant_tags(
    items: &[TypedPlacement],
    table: &BTreeMap<String, String>,
    group: &str,
) -> BTreeMap<(String, String), usize> {
    let mut tags = BTreeMap::new();
    for item in items.iter().filter(|item| item.placed) {
        if let Some(path) = item.tag.as_ref().or_else(|| table.get(&item.kind)) {
            let variant = item.set.get("permutation data.variant name").cloned().unwrap_or_default();
            *tags.entry((format!("{group}:{path}"), variant)).or_default() += 1;
        }
    }
    for (kind, path) in table {
        if !FORGE_WHERE_PLACED.contains(&kind.as_str()) {
            tags.entry((format!("{group}:{path}"), String::new())).or_default();
        }
    }
    tags
}

#[derive(Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
#[allow(dead_code)]
pub struct ObjectPlacement {
    pub tag: String,
    pub group: String,
    pub pos: [f64; 3],
    #[serde(default)]
    pub rot: [f64; 3],
    /// An entry of `blam.object_names`, for a level's script.
    #[serde(default)]
    pub name: Option<String>,
    /// `false` leaves it for a script's `object_create` ("not automatically").
    #[serde(default = "yes")]
    pub placed: bool,
    /// Machines and controls: entries of `blam.device_groups`. With neither,
    /// the engine gives the device private groups of its own, which is all a
    /// script that watches a control needs.
    #[serde(default)]
    pub power_group: Option<String>,
    #[serde(default)]
    pub position_group: Option<String>,
    /// Further fields of the placement, relative to its element, e.g.
    /// `"multiplayer data.owner team": "neutral"`.
    #[serde(default)]
    pub set: BTreeMap<String, String>,
}

/// Forge's limits, which the simulation enforces when placing
/// (`0x3049e0`): the scenario's `sandbox budget`, and per palette entry a
/// `maximum allowed` (0: no quota) and a `price per instance` that counts
/// against the budget. Keys are palette-map kinds (`"scorpion"`) or, for
/// scenery, tag paths. A budget of 0 with every price 0 is no limit at all.
#[derive(Debug, Default, Clone, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ForgeLimits {
    #[allow(dead_code)]
    #[serde(default)]
    comment: Option<String>,
    #[serde(default)]
    pub budget: Option<f32>,
    #[serde(default)]
    pub price: BTreeMap<String, i32>,
    #[serde(default)]
    pub maximum: BTreeMap<String, i32>,
}

#[derive(Debug, Clone, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ForgePackRef {
    pub slug: String,
    pub version: String,
    pub blocks: Vec<ForgeBlockRef>,
}

#[derive(Debug, Clone, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ForgeBlockRef {
    pub id: String,
    pub tag: String,
}

#[derive(Debug, Clone, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ForgeObjectRef {
    pub group: String,
    pub tag: String,
}

impl ForgeObjectRef {
    fn fourcc(&self) -> &'static str {
        if self.group == "scenery" { "scen" } else { "bloc" }
    }
}

fn validate_forge_objects(objects: &[ForgeObjectRef]) -> Result<()> {
    if objects.len() > 64 { bail!("forge_objects permits at most 64 utility references"); }
    let mut seen = std::collections::BTreeSet::new();
    for object in objects {
        if !matches!(object.group.as_str(), "scenery" | "crates")
            || !object.tag.starts_with("objects\\") || object.tag.len() >= 224
            || object.tag.split('\\').any(|part| part.is_empty() || !part.bytes().all(|b|
                b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-'))
            || !seen.insert((&object.group, &object.tag)) {
            bail!("invalid or duplicate Forge utility {}:{}", object.group, object.tag);
        }
        if object.tag.starts_with("objects\\mjolnir\\forge\\") {
            bail!("custom Forge pieces belong in forge_packs with an exact dependency version");
        }
    }
    Ok(())
}

pub(crate) fn validate_forge_packs(packs: &[ForgePackRef]) -> Result<()> {
    // Map archives already depend on the CE runtime; the launcher accepts 64
    // archive dependencies total, including the packs below.
    if packs.len() > 63 { bail!("forge_packs permits at most 63 packs beside the map runtime dependency"); }
    let mut slugs = std::collections::BTreeSet::new();
    let mut total = 0;
    for pack in packs {
        if !crate::forge::valid_slug(&pack.slug) || !slugs.insert(&pack.slug) {
            bail!("forge_packs has an invalid or duplicate slug {:?}", pack.slug);
        }
        // A complete version is required: a changing range must never change
        // what a saved flat palette index means.
        if pack.version.len() > 96 || semver::Version::parse(&pack.version).is_err() {
            bail!("forge pack {} needs an exact semantic version", pack.slug);
        }
        let mut ids = std::collections::BTreeSet::new();
        for block in &pack.blocks {
            let id_ok = crate::forge::valid_block_id(&block.id);
            let expected = format!("objects\\mjolnir\\forge\\{}\\{}", pack.slug, block.id);
            if !id_ok || !ids.insert(&block.id) || block.tag != expected {
                bail!("forge pack {} has an invalid, duplicate or foreign block {:?}", pack.slug, block.id);
            }
        }
        if pack.blocks.is_empty() { bail!("forge pack {} lists no blocks", pack.slug); }
        total += pack.blocks.len();
    }
    if total > 200 { bail!("forge_packs lists {total} blocks; at most 200 leave room for the map's standard palette"); }
    Ok(())
}

impl ForgeLimits {
    /// `over`'s values where it has them, else these.
    fn merged(&self, over: Option<&ForgeLimits>) -> ForgeLimits {
        let mut out = self.clone();
        if let Some(o) = over {
            if o.budget.is_some() {
                out.budget = o.budget;
            }
            out.price.extend(o.price.iter().map(|(k, v)| (k.clone(), *v)));
            out.maximum.extend(o.maximum.iter().map(|(k, v)| (k.clone(), *v)));
        }
        out
    }
}

/// One starting kit of a level's `starting_equipment`.
#[derive(Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
#[allow(dead_code)] // `traits` is the loader's
pub struct StartingEquipment {
    /// The families of game types that spawn with it (`slayer`, `ctf`, ...).
    pub families: Vec<String>,
    /// Up to two weapon types of the palette map: primary, secondary.
    #[serde(default)]
    pub weapons: Vec<String>,
    #[serde(default)]
    pub frag_grenades: u8,
    #[serde(default)]
    pub plasma_grenades: u8,
    /// The kit the bake writes into the scenario's first starting profile.
    #[serde(default)]
    pub profile: bool,
    /// The variant's base player traits for this kit, by trait name; read
    /// by the loader alone.
    #[serde(default)]
    pub traits: BTreeMap<String, u8>,
}

/// The name of the starting profile the bake writes (a 32-byte field).
const STARTING_PROFILE_NAME: &str = "mjolnir_starting_kit";
/// The grenade types a starting profile counts, as the shipped scenarios
/// name them.
const PROFILE_FRAG: &str = "human_fragmentation";
const PROFILE_PLASMA: &str = "covenant_plasma";

#[derive(Debug, serde::Deserialize)]
struct PaletteMap {
    vehicles: std::collections::BTreeMap<String, String>,
    weapons: std::collections::BTreeMap<String, String>,
    equipment: std::collections::BTreeMap<String, String>,
    /// Forge building blocks, `group:path` by kind (and a `comment`).
    #[serde(default)]
    blocks: std::collections::BTreeMap<String, String>,
    #[serde(default)]
    forge: ForgeLimits,
    #[allow(dead_code)]
    #[serde(flatten)]
    rest: serde_json::Value,
}

/// The form the engine keeps a name in (lowercase, spaces and hyphens as
/// underscores): two names that fold together are one name to it, and it
/// silently clears the second object to claim one.
fn fold_name(name: &str) -> String {
    name.to_lowercase().replace([' ', '-'], "_")
}

/// Every name a placement uses exists, and no name is claimed twice: the
/// engine would say nothing and the script would drive the wrong object.
fn validate_script_names(blam: &BlamSection) -> Result<()> {
    let mut names = std::collections::BTreeMap::new();
    for n in &blam.object_names {
        if n.is_empty() || n.len() > 127 {
            bail!("object name {n:?} is empty or over 127 characters");
        }
        if names.insert(fold_name(n), false).is_some() {
            bail!("object name {n:?} is listed twice");
        }
    }
    let placements = blam.vehicles.iter().chain(&blam.weapons).chain(&blam.equipment)
        .map(|p| &p.name).chain(blam.objects.iter().map(|o| &o.name));
    for name in placements.flatten() {
        match names.get_mut(&fold_name(name)) {
            None => bail!("placement name {name:?} is not in blam.object_names"),
            Some(true) => bail!("two placements claim the name {name:?}"),
            Some(claimed) => *claimed = true,
        }
    }
    let groups: Vec<&str> = blam.device_groups.iter().map(|g| g.name.as_str()).collect();
    for g in blam.objects.iter().flat_map(|o| [&o.power_group, &o.position_group]).flatten() {
        if !groups.contains(&g.as_str()) {
            bail!("device group {g:?} is not in blam.device_groups");
        }
    }
    if let Some(g) = blam.device_groups.iter().find(|g| g.name.len() > 31) {
        bail!("device group {:?} is over 31 characters", g.name);
    }
    Ok(())
}

fn yes() -> bool {
    true
}

fn load_level(path: &Path) -> Result<LevelFile> {
    let raw =
        std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
    let level: LevelFile =
        serde_json::from_str(&raw).with_context(|| format!("parsing {}", path.display()))?;
    if level.schema_version != 1 {
        bail!("schema_version {} is not supported", level.schema_version);
    }
    Ok(level)
}

fn palette_map() -> Result<PaletteMap> {
    serde_json::from_str(PALETTE_MAP).context("parsing the built-in palette map")
}

/// Palette-map kinds a map's Forge palettes list only where the level places
/// one: the campaign-only vehicles, which have no multiplayer data so the
/// sandbox cannot create them, and the battle rifle, which no stock canvas
/// carries (Night Lockout places one).
const FORGE_WHERE_PLACED: [&str; 4] = ["pelican", "space_banshee", "seraph", "battle_rifle"];

const SCENARIOS: [&str; 13] = [
    "A15", "A30", "A50", "B30", "B40", "C10", "C20", "C45", "D20", "D40", "E10", "E20", "E30",
];

fn validate_level(level: &LevelFile) -> Result<Vec<String>> {
    let mut notes = Vec::new();
    if let Some(set) = &level.blam.named_locations {
        locations::validate(set, level.canvas.origin)?;
    }
    validate_forge_packs(&level.blam.forge_packs)?;
    validate_forge_objects(&level.blam.forge_objects)?;
    if (!level.blam.forge_packs.is_empty() || !level.blam.forge_objects.is_empty()) && !level.blam.map_variant {
        bail!("forge_packs and forge_objects require blam.map_variant=true");
    }
    if level.kill_floor.is_some_and(|z| !z.is_finite()) {
        bail!("kill_floor must be finite Unreal centimetres");
    }
    if let Some(warfare) = &level.warfare {
        if !(1..=32767).contains(&warfare.protocol) || !(1..=32767).contains(&warfare.layout_revision) {
            bail!("warfare protocol and layout_revision must be integers in 1..=32767");
        }
    }
    let scen = level.canvas.scenario.to_uppercase();
    if !SCENARIOS.contains(&scen.as_str()) {
        bail!(
            "canvas.scenario {:?} is not one of the 13 launchable scenarios",
            level.canvas.scenario
        );
    }
    if !level
        .name
        .chars()
        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
        || level.name.is_empty()
    {
        bail!("name {:?} must be a [a-z0-9_]+ slug", level.name);
    }
    let map = palette_map()?;
    for v in &level.blam.vehicles {
        if v.tag.is_none() && !map.vehicles.contains_key(&v.kind) {
            bail!("unknown vehicle type {:?}", v.kind);
        }
    }
    for w in &level.blam.weapons {
        if w.tag.is_none() && !map.weapons.contains_key(&w.kind) {
            bail!("unknown weapon type {:?}", w.kind);
        }
    }
    for e in &level.blam.equipment {
        if e.tag.is_none() && !map.equipment.contains_key(&e.kind) {
            bail!("unknown equipment type {:?}", e.kind);
        }
    }
    if level.starting_equipment.iter().filter(|k| k.profile).count() > 1 {
        bail!("starting_equipment marks more than one kit as the scenario's profile");
    }
    for kit in &level.starting_equipment {
        if kit.weapons.len() > 2 {
            bail!("a starting kit holds at most two weapons, got {:?}", kit.weapons);
        }
        if let Some(w) = kit.weapons.iter().find(|w| !map.weapons.contains_key(*w)) {
            bail!("unknown weapon type {w:?} in starting_equipment");
        }
        if kit.frag_grenades > 127 || kit.plasma_grenades > 127 {
            bail!("a starting kit's grenade counts are at most 127");
        }
    }
    for o in &level.blam.objects {
        if !matches!(o.group.as_str(), "scenery" | "crates" | "machines" | "controls") {
            bail!(
                "objects[].group must be \"scenery\", \"crates\", \"machines\" or \"controls\", got {:?}",
                o.group
            );
        }
        if !o.tag.starts_with("objects\\") {
            bail!(
                "objects[].tag must be a tag path under objects\\, got {:?}",
                o.tag
            );
        }
    }
    validate_script_names(&level.blam)?;
    if level.blam.player_starts.len() == 1 {
        notes.push("only one player start: co-op needs at least two".to_string());
    }
    if level.blam.clear.squads || level.blam.clear.bipeds {
        notes.push(
            "clear.squads / clear.bipeds leave the mission's scripts pointing at \
             missing AI — experimental until script stubbing lands"
                .to_string(),
        );
    }
    if level.blam.clear.scripts {
        notes.push(
            "clear.scripts replaces the mission's script with one startup script that fades in and hands the camera and input to the player"
                .to_string(),
        );
    }
    Ok(notes)
}

fn validate_cmd(a: ValidateArgs) -> Result<()> {
    let level = load_level(&a.file)?;
    let mut notes = validate_level(&level)?;
    if a.encounters || a.baked_bots.is_some() {
        notes.extend(encounters::inspect(&level, a.baked_bots.as_deref())?);
    }
    println!(
        "{}: level '{}' on {} — ok",
        a.file.display(),
        level.name,
        level.canvas.scenario
    );
    println!(
        "  {} start(s), {} vehicle(s), {} weapon(s), {} equipment, {} object(s), {} decor",
        level.blam.player_starts.len(),
        level.blam.vehicles.len(),
        level.blam.weapons.len(),
        level.blam.equipment.len(),
        level.blam.objects.len(),
        level.decor.len()
    );
    for n in notes {
        println!("  note: {n}");
    }
    Ok(())
}

// -----------------------------------------------------------------------------
// Coordinate conversion (docs/level_format.md — the one table)
// -----------------------------------------------------------------------------

/// UE cm (level origin already added) -> Blam world units. Y is negated.
fn ue_to_blam(pos: [f64; 3]) -> (f64, f64, f64) {
    (pos[0] / WU_CM, -pos[1] / WU_CM, pos[2] / WU_CM)
}

/// UE yaw in degrees -> Blam yaw in radians. UE's yaw sense flips with the Y
/// axis. Provisional until verified against a live spawn.
fn ue_yaw_to_blam(yaw_deg: f64) -> f64 {
    (-yaw_deg).to_radians()
}

/// Convert UE5 `[pitch_deg, yaw_deg, roll_deg]` (`FRotator`) into Blam
/// `(yaw_rad, pitch_rad, roll_rad)` matching `R_halo = Rx(+r) * Ry(-p) * Rz(+y) = S * R_ue * S`.
fn ue_rot_to_blam(rot_deg: [f64; 3]) -> (f64, f64, f64) {
    let (p, y, r) = (rot_deg[0].to_radians(), rot_deg[1].to_radians(), rot_deg[2].to_radians());
    let (sp, cp) = p.sin_cos();
    let (sy, cy) = y.sin_cos();
    let (sr, cr) = r.sin_cos();
    // Columns of FRotationMatrix(P, Y, R) in UE axes, negated Y for Halo S * R_ue * S:
    // X_halo = [cp*cy, -cp*sy, sp],
    // Y_halo = [-(sr*sp*cy - cr*sy), +(sr*sp*sy + cr*cy), -sr*cp] (negated original Y),
    // Z_halo = [-(cr*sp*cy + sr*sy), -(cy*sr - cr*sp*sy), cr*cp].
    let m00 = cp * cy;
    let m01 = -(sr * sp * cy - cr * sy);
    let m02 = -(cr * sp * cy + sr * sy);
    let m10 = -(cp * sy);
    let m11 = sr * sp * sy + cr * cy;
    let m12 = -(cy * sr - cr * sp * sy);
    let m22 = cr * cp;
    let pitch = -m02.clamp(-1.0, 1.0).asin();
    let (yaw, roll) = if (1.0 - m02.abs()) < 1e-6 {
        (m10.atan2(m11), 0.0)
    } else {
        ((-m01).atan2(m00), (-m12).atan2(m22))
    };
    (yaw, pitch, roll)
}

fn abs_pos(origin: [f64; 3], rel: [f64; 3]) -> [f64; 3] {
    [origin[0] + rel[0], origin[1] + rel[1], origin[2] + rel[2]]
}

// -----------------------------------------------------------------------------
// Field patching on top of blockedit
// -----------------------------------------------------------------------------

/// The path a tag-reference field currently holds, without its group.
fn reference_path(
    l: &blam_tag::Layout,
    file: &[u8],
    block: &blam_tag::Block<'_>,
    path: &str,
) -> Result<String> {
    let target = blam_tag::patch::resolve(l, file, block, path)?;
    match &target.current {
        Scalar::Reference { path: p, .. } if !p.is_empty() => Ok(p.clone()),
        other => bail!("{path} is {} rather than a tag reference", other.display()),
    }
}

/// Parse-and-set one field by path, mirroring what `mjolnir pack --set` does.
fn apply_set(file: &mut Vec<u8>, path: &str, value: &str) -> Result<()> {
    let tag = TagFile::parse(file, Some(file.len()))?;
    let l = tag.layout()?;
    let block = tag.read_data(&l)?;
    let target = blam_tag::patch::resolve(&l, file, &block, path)?;
    let parsed: Scalar = match target.type_name.as_str() {
        "string id" => Scalar::Text(value.trim_matches('"').to_string()),
        "tag reference" => crate::parse_reference(value)?,
        _ => blam_tag::value::parse(&l, &target.field, value)?,
    };
    let (out, _) = if target.section.is_some() {
        blam_tag::patch::set_text(&l, file, &block, path, &parsed)?
    } else {
        blam_tag::patch::set(&l, file, &block, path, &parsed)?
    };
    *file = out;
    Ok(())
}

/// Read one field's current value.
fn read_value(file: &[u8], path: &str) -> Result<Scalar> {
    let tag = TagFile::parse(file, Some(file.len()))?;
    let l = tag.layout()?;
    let block = tag.read_data(&l)?;
    Ok(blam_tag::patch::resolve(&l, file, &block, path)?.current)
}

/// Read many fields from one parse (resolving re-walks nothing between paths).
fn read_many(file: &[u8], paths: &[String]) -> Result<Vec<Option<Scalar>>> {
    let tag = TagFile::parse(file, Some(file.len()))?;
    let l = tag.layout()?;
    let block = tag.read_data(&l)?;
    Ok(paths
        .iter()
        .map(|p| {
            blam_tag::patch::resolve(&l, file, &block, p)
                .ok()
                .map(|t| t.current)
        })
        .collect())
}

/// The placement element closest to the level origin, to clone from.
///
/// Placements spawn only while their `origin bsp index` is in the active zone
/// set (verified on B40: donors from BSPs outside the play area never spawn).
/// Cloning the *nearest* shipped placement inherits the BSP the level actually
/// sits in, along with every other locality-sensitive field.
fn nearest_donor(
    file: &[u8],
    block: &str,
    count: usize,
    origin_wu: (f64, f64, f64),
) -> Result<usize> {
    let paths: Vec<String> = (0..count)
        .map(|i| format!("{block}[{i}].object data.position"))
        .collect();
    let values = read_many(file, &paths)?;
    let mut best = 0usize;
    let mut best_d = f64::MAX;
    for (i, v) in values.iter().enumerate() {
        if let Some(Scalar::Reals(p)) = v {
            if p.len() >= 3 {
                let d = (p[0] as f64 - origin_wu.0).powi(2)
                    + (p[1] as f64 - origin_wu.1).powi(2)
                    + (p[2] as f64 - origin_wu.2).powi(2);
                if d < best_d {
                    best_d = d;
                    best = i;
                }
            }
        }
    }
    Ok(best)
}

/// Indexes of a palette's entries by tag path (case-insensitive).
fn palette_index(file: &[u8], palette_block: &str, tag_path: &str) -> Result<Option<usize>> {
    let want = tag_path.to_ascii_lowercase();
    for i in 0.. {
        let path = format!("{palette_block}[{i}].name");
        match read_value(file, &path) {
            Ok(Scalar::Reference { path, .. }) => {
                if path.to_ascii_lowercase() == want {
                    return Ok(Some(i));
                }
            }
            Ok(_) => {}
            Err(_) => return Ok(None), // ran off the end
        }
    }
    unreachable!()
}

fn block_count(file: &[u8], block: &str) -> Result<usize> {
    // A no-op resize reports the count without changing anything.
    let (_, r) = blockedit::resize(file, block, &[])?;
    Ok(r.before as usize)
}

/// The element count of the block at any path, nested ones included.
fn block_count_at(file: &[u8], path: &str) -> Result<usize> {
    let tag = TagFile::parse(file, Some(file.len()))?;
    let l = tag.layout()?;
    let root = tag.read_data(&l)?;
    Ok(blockedit::find_block(&l, file, &root, path)?.block.count as usize)
}

/// The element size of the block at any path.
fn block_element_size(file: &[u8], path: &str) -> Result<usize> {
    let tag = TagFile::parse(file, Some(file.len()))?;
    let l = tag.layout()?;
    let root = tag.read_data(&l)?;
    Ok(blockedit::find_block(&l, file, &root, path)?.block.element_size as usize)
}

/// Byte offsets of fields within one element (`element` names it, `zones[0]
/// .firing positions[0]`), relative to its first field, which `fields[0]`
/// must be.
fn field_offsets(file: &[u8], element: &str, fields: &[&str]) -> Result<Vec<usize>> {
    let tag = TagFile::parse(file, Some(file.len()))?;
    let l = tag.layout()?;
    let root = tag.read_data(&l)?;
    let at = |f: &str| -> Result<usize> {
        Ok(blam_tag::patch::resolve(&l, file, &root, &format!("{element}.{f}"))
            .with_context(|| format!("{element}.{f}"))?
            .file_offset)
    };
    let base = at(fields[0])?;
    fields.iter().map(|f| Ok(at(f)? - base)).collect()
}

fn put_i16(e: &mut [u8], at: usize, v: i16) {
    e[at..at + 2].copy_from_slice(&v.to_le_bytes());
}

fn put_f32s(e: &mut [u8], at: usize, v: &[f32]) {
    for (i, f) in v.iter().enumerate() {
        e[at + 4 * i..at + 4 * i + 4].copy_from_slice(&f.to_le_bytes());
    }
}

/// Write a fixed-length `string` field (zero-padded; the last byte stays 0).
fn set_fixed_string(file: &mut [u8], path: &str, text: &str) -> Result<()> {
    let tag = TagFile::parse(file, Some(file.len()))?;
    let l = tag.layout()?;
    let root = tag.read_data(&l)?;
    let target = blam_tag::patch::resolve(&l, file, &root, path)?;
    let size = l.field_size(&target.field).unwrap_or(0) as usize;
    if target.type_name != "string" || size == 0 || text.len() >= size {
        bail!("{path} ({}, {size} bytes) cannot hold {text:?}", target.type_name);
    }
    let at = target.file_offset;
    file[at..at + size].fill(0);
    file[at..at + text.len()].copy_from_slice(text.as_bytes());
    Ok(())
}

/// Where `bots_clone` put the bots' blocks, as indices after the clears.
struct BotIndices {
    squad: usize,
    count: usize,
    /// Wave squads, after every kind's: `waves` per labelled place, in the
    /// level's order of those objects.
    waves: usize,
    zone: usize,
    objective: usize,
    hint: usize,
    spawns: Vec<([f64; 3], f64)>,
}

// -----------------------------------------------------------------------------
// Selftest: no-op resizes must be byte-exact on every shipped scenario
// -----------------------------------------------------------------------------

/// Insertion points a single-BSP scenario keeps, all copies of its first: one
/// per game type MJOLNIRLobby can start (slot order in
/// mods/MJOLNIRLevelLoader `GAME_TYPE_SLOTS`).
const GAME_TYPE_SLOTS: usize = 8;

/// Root blocks of placed objects, each element with an `object data`.
const OBJECT_BLOCKS: [&str; 12] = [
    "scenery",
    "bipeds",
    "vehicles",
    "equipment",
    "weapons",
    "machines",
    "terminals",
    "controls",
    "sound scenery",
    "giants",
    "effect scenery",
    "crates",
];

const PLACEMENT_BLOCKS: [&str; 14] = [
    "object names",
    "device groups",
    "trigger volumes",
    "cutscene flags",
    "machines",
    "controls",
    "player starting locations",
    "vehicles",
    "weapons",
    "equipment",
    "scenery",
    "crates",
    "bipeds",
    "squads",
];

fn selftest(a: SelftestArgs) -> Result<()> {
    let idx = index::build(&a.src.paks)?;
    let by_group = idx.by_group();
    let entries = by_group.get("scenario").context("no scenario tags")?;
    let mut checked = 0;
    for entry in entries {
        let file = idx.read(entry, None, &a.src.oodle_roots())?;
        for block in PLACEMENT_BLOCKS {
            let (out, r) = blockedit::resize(&file, block, &[])
                .with_context(|| format!("{}: {block}", entry.path))?;
            if out != file {
                bail!(
                    "{}: a no-op resize of {block:?} changed the bytes ({} vs {})",
                    entry.path,
                    out.len(),
                    file.len()
                );
            }
            checked += 1;
            println!(
                "  ok  {:40} {:28} {} element(s)",
                entry.path, block, r.before
            );
        }
    }
    println!("\n{checked} no-op resizes, all byte-exact.");
    Ok(())
}

// -----------------------------------------------------------------------------
// Bake
// -----------------------------------------------------------------------------

struct Baker {
    file: Vec<u8>,
    origin: [f64; 3],
    next_unique: i64,
    /// Elements this bake appended per block, so a clear keeps them.
    added: std::collections::BTreeMap<&'static str, usize>,
    /// Where each bot squad index stands, in Unreal cm (`bots_finish`), for
    /// the `<CODE>.bots.json` MJOLNIRHud places bots from (`bots_record`).
    bot_starts: Vec<[f64; 3]>,
    /// Each zone area's extent, `[x0, y0, x1, y1]` in Unreal cm, for the same
    /// file.
    bot_areas: Vec<[f64; 4]>,
    /// The places to hold: name (= task), zone area, centre (Unreal cm,
    /// absolute) and radius (cm).
    bot_objectives: Vec<(String, usize, [f64; 3], f64)>,
    /// Each `blam.object_names` entry's final index, by folded name.
    object_index: std::collections::BTreeMap<String, usize>,
    /// Each `blam.device_groups` entry's final index.
    group_index: std::collections::BTreeMap<String, usize>,
}

/// The scenario flag that makes its override blocks replace the globals'.
const OVERRIDE_GLOBALS: u32 = 0x10;

impl Baker {
    /// Append one default element to the block at `path`, returning its index.
    fn add_element(&mut self, path: &str) -> Result<usize> {
        let tag = TagFile::parse(&self.file, Some(self.file.len()))?;
        let l = tag.layout()?;
        let block = tag.read_data(&l)?;
        let (out, _) = blam_tag::patch::edit_elements(
            &l,
            &self.file,
            &block,
            path,
            blam_tag::patch::ElementOp::Add,
        )?;
        self.file = out;
        Ok(block_count_at(&self.file, path)? - 1)
    }

    /// The Forge palettes: one `map variant palettes` element per category,
    /// whose entries name its tags (`(group:path, model variant)`, how many
    /// the level places), one variant each. A model variant ("rocket" for the
    /// rocket Warthog) gets an entry of its own, or the map variant builds the
    /// tag's default. No entry sets `maximum allowed`: 0 is no quota, so
    /// Forge can place and duplicate as many as the map variant holds.
    fn map_variant_palettes(
        &mut self,
        palettes: &[(&str, Vec<((String, String), usize)>)],
        limits: &ForgeLimits,
        kinds: &BTreeMap<String, String>,
    ) -> Result<()> {
        let flat: usize = palettes.iter().map(|(_, tags)| tags.len()).sum();
        if flat > 255 {
            bail!("{flat} map variant palette entries; a map variant counts at most 255");
        }
        for (category, tags) in palettes {
            if tags.is_empty() {
                continue;
            }
            let p = self.add_element("map variant palettes")?;
            for ((tag, variant), placed) in tags {
                let entries = format!("map variant palettes[{p}].entries");
                let e = self.add_element(&entries)?;
                let variants = format!("{entries}[{e}].variants");
                let v = self.add_element(&variants)?;
                apply_set(&mut self.file, &format!("{variants}[{v}].object"), tag)
                    .with_context(|| format!("{variants}[{v}].object = {tag}"))?;
                if !variant.is_empty() {
                    apply_set(
                        &mut self.file,
                        &format!("{variants}[{v}].variant name"),
                        variant,
                    )
                    .with_context(|| format!("{variants}[{v}].variant name = {variant}"))?;
                }
                // Limits by kind, else by tag path (scenery has no kind).
                let path = tag.split_once(':').map_or(tag.as_str(), |(_, p)| p);
                let key = kinds.get(path).map_or(path, String::as_str);
                let entry = format!("{entries}[{e}]");
                let mut limited = String::new();
                if let Some(max) = limits.maximum.get(key) {
                    apply_set(&mut self.file, &format!("{entry}.maximum allowed"), &max.to_string())?;
                    limited += &format!(" max {max}");
                }
                if let Some(price) = limits.price.get(key) {
                    apply_set(&mut self.file, &format!("{entry}.price per instance"), &price.to_string())?;
                    limited += &format!(" ${price}");
                }
                let shown = if variant.is_empty() {
                    String::new()
                } else {
                    format!(" variant {variant:?}")
                };
                println!("  mapvar  palette[{p}] {category} entry {e}: {tag}{shown} ({placed} placed){limited}");
            }
        }
        if let Some(budget) = limits.budget {
            apply_set(&mut self.file, "sandbox budget", &budget.to_string())?;
            println!("  mapvar  sandbox budget {budget}");
        }
        Ok(())
    }

    /// The map's own `override player representations`.
    fn player_representations(&mut self, rows: &[BTreeMap<String, String>]) -> Result<()> {
        if rows.is_empty() {
            return Ok(());
        }
        for row in rows {
            let i = self.add_element("override player representations")?;
            for (field, value) in row {
                let path = format!("override player representations[{i}].{field}");
                apply_set(&mut self.file, &path, value)
                    .with_context(|| format!("{path} = {value}"))?;
            }
        }
        println!("  players {} representation row(s)", rows.len());
        Ok(())
    }

    /// The map's starting kit as the scenario's first player starting
    /// profile. A multiplayer spawn starts from that profile (the simulation
    /// reads profile 0 under the Megalo engine) and takes a weapon from the
    /// variant's traits instead only where a trait names one, so with the
    /// traits at "the map's" a player spawns with exactly this: the two
    /// weapons, each with its own tag's loaded and reserve rounds (-1), and
    /// the grenade counts. Nothing else of the canvas's profile is kept.
    fn starting_profile(&mut self, kit: &StartingEquipment, weapons: &BTreeMap<String, String>) -> Result<()> {
        if block_count(&self.file, "player starting profile")? == 0 {
            self.add_element("player starting profile")?;
        }
        let p = |f: &str| format!("player starting profile[0].{f}");
        set_fixed_string(&mut self.file, &p("name"), STARTING_PROFILE_NAME)?;
        let weapon = |i: usize| -> Result<String> {
            match kit.weapons.get(i) {
                Some(kind) => {
                    let path = weapons.get(kind).with_context(|| format!("unknown weapon type {kind:?}"))?;
                    Ok(format!("weap:{path}"))
                }
                None => Ok("none".to_string()),
            }
        };
        let grenade = |count: u8, name: &str| if count > 0 { name.to_string() } else { String::new() };
        let fields: Vec<(String, String)> = vec![
            (p("starting health damage"), "0".into()),
            (p("starting shield damage"), "0".into()),
            (p("primary weapon"), weapon(0)?),
            (p("primaryrounds loaded"), "-1".into()),
            (p("primaryrounds total"), "-1".into()),
            (p("secondary weapon"), weapon(1)?),
            (p("secondaryrounds loaded"), "-1".into()),
            (p("secondaryrounds total"), "-1".into()),
            (p("starting fragmentation grenade count"), kit.frag_grenades.to_string()),
            (p("starting plasma grenade count"), kit.plasma_grenades.to_string()),
            (p("starting grenades[0].grenade type name"), grenade(kit.frag_grenades, PROFILE_FRAG)),
            (p("starting grenades[0].grenade count"), kit.frag_grenades.to_string()),
            (p("starting grenades[1].grenade type name"), grenade(kit.plasma_grenades, PROFILE_PLASMA)),
            (p("starting grenades[1].grenade count"), kit.plasma_grenades.to_string()),
            (p("starting equipment"), "none".into()),
        ];
        for (path, value) in &fields {
            apply_set(&mut self.file, path, value).with_context(|| format!("{path} = {value}"))?;
        }
        println!(
            "  kit      starting profile 0: {}, {} frag, {} plasma (for {})",
            if kit.weapons.is_empty() { "no weapon".to_string() } else { kit.weapons.join(" + ") },
            kit.frag_grenades,
            kit.plasma_grenades,
            kit.families.join(", "),
        );
        Ok(())
    }

    /// Set after `blam.set`, which can name the same flags word.
    fn override_globals(&mut self) -> Result<()> {
        let flags = read_value(&self.file, "flags")?.display();
        let now = flags
            .rsplit_once("(0x")
            .and_then(|(_, h)| u32::from_str_radix(h.trim_end_matches(')'), 16).ok())
            .with_context(|| format!("flags reads as {flags}"))?;
        apply_set(&mut self.file, "flags", &format!("{:#x}", now | OVERRIDE_GLOBALS))?;
        Ok(())
    }

    /// Trim the starting zone set (zone set 0) to `keep`, and its PVS with it.
    fn active_bsps(&mut self, keep: &[usize]) -> Result<()> {
        let flags = |file: &[u8], path: &str| -> Result<u32> {
            match read_value(file, path)? {
                Scalar::Int(v) => Ok(v as u32),
                other => Ok(other
                    .display()
                    .rsplit_once("(0x")
                    .and_then(|(_, h)| u32::from_str_radix(h.trim_end_matches(')'), 16).ok())
                    .with_context(|| format!("{path} reads as {}", other.display()))?),
            }
        };
        let before = flags(&self.file, "zone sets[0].bsp zone flags")?;
        let mask: u32 = keep.iter().map(|b| 1u32 << b).sum();
        if before & mask != mask {
            bail!("zone set 0 ({before:#x}) does not load every BSP of {keep:?}");
        }
        let pvs = match read_value(&self.file, "zone sets[0].pvs index")? {
            Scalar::BlockIndex(i) => i as usize,
            other => bail!("zone sets[0].pvs index reads as {}", other.display()),
        };
        // The PVS stores one element per BSP of the set, in index order.
        let members: Vec<usize> = (0..32).filter(|b| before & (1 << b) != 0).collect();
        let slots: Vec<usize> = keep
            .iter()
            .map(|b| members.iter().position(|m| m == b).unwrap())
            .collect();
        let hex = format!("{mask:#x}");
        apply_set(&mut self.file, "zone sets[0].bsp zone flags", &hex)?;
        apply_set(&mut self.file, "zone sets[0].runtime bsp zone flags", &hex)?;
        apply_set(
            &mut self.file,
            &format!("zone set pvs[{pvs}].structure bsp mask"),
            &hex,
        )?;
        let mut edits = Vec::new();
        for block in ["bsp checksums", "structure bsp pvs"] {
            let path = format!("zone set pvs[{pvs}].{block}");
            let mut elements = Vec::new();
            let mut wrappers = Vec::new();
            for &slot in &slots {
                let (e, w) = blockedit::element_with_wrapper(&self.file, &path, slot)?;
                elements.extend_from_slice(&e);
                wrappers.push(w);
            }
            edits.push(blockedit::NestedReplace {
                path,
                count: slots.len() as u32,
                elements,
                wrappers: Some(wrappers),
            });
        }
        self.file = blockedit::replace_nested(&self.file, &edits)?;

        // Inside each kept BSP's PVS, every cluster holds one bit vector per
        // BSP of the set, and its seam cluster mappings name clusters of any
        // BSP of the set: keep the kept BSPs' only.
        let mut refs = Vec::new();
        let mut bits = Vec::new();
        {
            let tag = TagFile::parse(&self.file, Some(self.file.len()))?;
            let l = tag.layout()?;
            let root = tag.read_data(&l)?;
            let count = |path: &str| -> Result<usize> {
                Ok(blockedit::find_block(&l, &self.file, &root, path)?
                    .block
                    .count as usize)
            };
            for j in 0..slots.len() {
                let base = format!("zone set pvs[{pvs}].structure bsp pvs[{j}]");
                for which in ["cluster pvs", "cluster pvs doors closed"] {
                    for c in 0..count(&format!("{base}.{which}"))? {
                        let path = format!("{base}.{which}[{c}].cluster pvs bit vectors");
                        if count(&path)? == members.len() {
                            bits.push((path, slots.clone()));
                        }
                    }
                }
                let mappings = format!("{base}.bsp cluster mapings");
                for c in 0..count(&mappings)? {
                    for list in ["root clusters", "attached clusters", "connected clusters"] {
                        let path = format!("{mappings}[{c}].{list}");
                        let found = blockedit::find_block(&l, &self.file, &root, &path)?;
                        let mut elements = Vec::new();
                        let mut kept = 0u32;
                        for i in 0..found.block.count as usize {
                            let e = found.block.element(i).context("cluster reference")?;
                            // [bsp index (char), cluster index (byte)]
                            if keep.contains(&(e[0] as i8 as usize)) {
                                elements.extend_from_slice(e);
                                kept += 1;
                            }
                        }
                        refs.push(blockedit::NestedReplace {
                            path,
                            count: kept,
                            elements,
                            wrappers: None,
                        });
                    }
                }
            }
        }
        self.file = blockedit::replace_nested(&self.file, &refs)?;
        self.file = blockedit::select(&self.file, &bits)?;
        println!(
            "  zones   zone set 0 loads BSP(s) {keep:?} only ({before:#x} -> {mask:#x}); pvs[{pvs}] keeps slot(s) {slots:?} of {members:?} ({} cluster bit vector list(s), {} seam cluster list(s))",
            bits.len(),
            refs.len()
        );
        Ok(())
    }

    /// Make structure BSP `keep` the scenario's only one, at index 0: the
    /// map is new, not the canvas mission with BSPs switched off. Runs after
    /// [`Self::active_bsps`] has trimmed zone set 0 to `keep` and after the
    /// `--bsp` clones are pointed at, so every earlier step uses the canvas
    /// index.
    ///
    /// The per-BSP tables (`structure bsps`, `ai pathfinding data`,
    /// `scenario cluster data`, and each PVS's and audibility's per-BSP
    /// mappings) keep `keep`'s element; only zone set 0 and its PVS and
    /// audibility entries stay; every reference to a BSP by index or mask
    /// becomes 0; and the canvas's designs, soft ceilings, seams, other
    /// insertion points and their player starts go. The structure BSP itself
    /// must be built for index 0 (`level collision --bsp-index 0`).
    fn single_bsp(&mut self, keep: usize) -> Result<()> {
        let flags = |file: &[u8], path: &str| -> Result<u32> {
            match read_value(file, path)? {
                Scalar::Flags { raw, .. } => Ok(raw as u32),
                Scalar::Int(v) => Ok(v as u32),
                other => bail!("{path} reads as {}", other.display()),
            }
        };
        let index = |file: &[u8], path: &str| -> Result<i64> {
            match read_value(file, path)? {
                Scalar::BlockIndex(i) => Ok(i),
                other => bail!("{path} reads as {}", other.display()),
            }
        };
        let zones = flags(&self.file, "zone sets[0].bsp zone flags")?;
        if zones != 1 << keep {
            bail!("single_bsp {keep}: zone set 0 loads {zones:#x}; list only BSP {keep} in active_bsps");
        }
        let pvs = index(&self.file, "zone sets[0].pvs index")?;
        let audibility = index(&self.file, "zone sets[0].audibility index")?;
        if pvs < 0 {
            bail!("zone set 0 has no PVS");
        }
        let bsps = block_count(&self.file, "structure bsps")?;
        if keep >= bsps {
            bail!("single_bsp {keep}: the scenario has {bsps} structure BSP(s)");
        }
        let sbsp = {
            let tag = TagFile::parse(&self.file, Some(self.file.len()))?;
            let l = tag.layout()?;
            let block = tag.read_data(&l)?;
            reference_path(
                &l,
                &self.file,
                &block,
                &format!("structure bsps[{keep}].structure bsp"),
            )?
        };

        // Per-BSP tables, where they hold one element per structure BSP.
        let mut per_bsp: Vec<String> = vec![
            "structure bsps".into(),
            "ai pathfinding data".into(),
            "scenario cluster data".into(),
            format!("zone set pvs[{pvs}].portal=>device mapping"),
        ];
        if audibility >= 0 {
            per_bsp.push(format!(
                "zone set audibility[{audibility}].game portal to door occluder mapping"
            ));
            per_bsp.push(format!(
                "zone set audibility[{audibility}].bsp cluster to room bounds"
            ));
        }
        let mut select: Vec<(String, Vec<usize>)> = Vec::new();
        for path in per_bsp {
            match block_count_at(&self.file, &path)? {
                n if n == bsps => select.push((path, vec![keep])),
                0 => {}
                n => println!("  single  {path}: {n} element(s) for {bsps} BSP(s), left alone"),
            }
        }
        // The canvas mission's other insertion points, and the player starts
        // that belong to them.
        let starts = block_count(&self.file, "player starting locations")?;
        let paths: Vec<String> = (0..starts)
            .map(|i| format!("player starting locations[{i}].insertion point index"))
            .collect();
        let own: Vec<usize> = read_many(&self.file, &paths)?
            .iter()
            .enumerate()
            .filter(|(_, v)| matches!(v, Some(Scalar::BlockIndex(0))))
            .map(|(i, _)| i)
            .collect();
        let dropped_starts = starts - own.len();
        select.push(("player starting locations".into(), own));
        // The map's one insertion point, copied once per game type slot: the
        // insertion point index is the one number the host's travel carries
        // to fireteam clients (`?InsertionPointIndex=N`), so MJOLNIRLobby
        // starts game type N at insertion point N and every machine's loader
        // reads the game type from it (docs/multiplayer_menu.md).
        if block_count(&self.file, "insertion points")? > 0 {
            select.push(("insertion points".into(), vec![0; GAME_TYPE_SLOTS]));
        }
        for path in ["structure designs", "soft ceilings"] {
            select.push((path.into(), Vec::new()));
        }
        self.file = blockedit::select(&self.file, &select)?;
        // The zone set tables hold the per-BSP mappings above, so they go second.
        let mut zones = vec![
            ("zone sets".to_string(), vec![0]),
            ("zone set pvs".to_string(), vec![pvs as usize]),
        ];
        if audibility >= 0 {
            zones.push(("zone set audibility".to_string(), vec![audibility as usize]));
        }
        self.file = blockedit::select(&self.file, &zones)?;
        apply_set(&mut self.file, "zone sets[0].pvs index", "#0")?;
        if audibility >= 0 {
            apply_set(&mut self.file, "zone sets[0].audibility index", "#0")?;
        }
        for path in [
            "zone sets[0].bsp zone flags",
            "zone sets[0].runtime bsp zone flags",
            "zone set pvs[0].structure bsp mask",
        ] {
            apply_set(&mut self.file, path, "0x1")?;
        }
        for path in [
            "zone sets[0].structure design zone flags",
            "zone sets[0].sruntime tructure design zone flags",
        ] {
            apply_set(&mut self.file, path, "0x0")?;
        }
        apply_set(
            &mut self.file,
            "scenario cluster data[0].bsp",
            &format!("sbsp:{sbsp}"),
        )?;
        for path in ["structure seams", "local structure seams"] {
            apply_set(&mut self.file, path, "none")?;
        }

        // Seam cluster references in the kept PVS name the kept BSP only
        // (active_bsps); renumber them.
        let mut refs = Vec::new();
        {
            let tag = TagFile::parse(&self.file, Some(self.file.len()))?;
            let l = tag.layout()?;
            let root = tag.read_data(&l)?;
            let pvs_bsps = "zone set pvs[0].structure bsp pvs";
            let n = blockedit::find_block(&l, &self.file, &root, pvs_bsps)?
                .block
                .count;
            for j in 0..n {
                let mappings = format!("{pvs_bsps}[{j}].bsp cluster mapings");
                let m = blockedit::find_block(&l, &self.file, &root, &mappings)?
                    .block
                    .count;
                for c in 0..m {
                    for list in ["root clusters", "attached clusters", "connected clusters"] {
                        let path = format!("{mappings}[{c}].{list}");
                        let found = blockedit::find_block(&l, &self.file, &root, &path)?;
                        let mut elements = found.block.elements.to_vec();
                        for e in elements.chunks_mut(found.block.element_size as usize) {
                            if e[0] as usize == keep {
                                e[0] = 0;
                            }
                        }
                        refs.push(blockedit::NestedReplace {
                            path,
                            count: found.block.count,
                            elements,
                            wrappers: None,
                        });
                    }
                }
            }
        }
        self.file = blockedit::replace_nested(&self.file, &refs)?;

        // Every placement: its origin BSP is 0 and it may attach to BSP 0.
        let mut placed = 0;
        let mut writes: Vec<(usize, Vec<u8>)> = Vec::new();
        {
            let tag = TagFile::parse(&self.file, Some(self.file.len()))?;
            let l = tag.layout()?;
            let root = tag.read_data(&l)?;
            for block in OBJECT_BLOCKS {
                let Ok(found) = blockedit::find_block(&l, &self.file, &root, block) else {
                    continue;
                };
                for i in 0..found.block.count as usize {
                    let at = |f: &str| {
                        blam_tag::patch::resolve(
                            &l,
                            &self.file,
                            &root,
                            &format!("{block}[{i}].object data.{f}"),
                        )
                        .with_context(|| format!("{block}[{i}]"))
                    };
                    let origin = at("object id.origin bsp index")?;
                    writes.push((origin.file_offset, 0u16.to_le_bytes().to_vec()));
                    let attach = at("can attach to bsp flags")?;
                    let old = match attach.current {
                        Scalar::Flags { raw, .. } => raw as u32,
                        _ => 0,
                    };
                    writes.push((
                        attach.file_offset,
                        (1u32 | old & 0x8000_0000).to_le_bytes().to_vec(),
                    ));
                    let manual = at("manual bsp flags")?;
                    writes.push((manual.file_offset, 0u32.to_le_bytes().to_vec()));
                    placed += 1;
                }
            }
        }
        for (offset, bytes) in writes {
            self.file[offset..offset + bytes.len()].copy_from_slice(&bytes);
        }
        println!(
            "  single  structure BSP {keep} is now the only one (of {bsps}), at index 0: zone set 0, pvs[{pvs}] and audibility[{audibility}] kept; designs, soft ceilings and seams cleared; {} other insertion point start(s) dropped; {placed} placement(s) on BSP 0",
            dropped_starts
        );
        Ok(())
    }

    fn unique_id(&mut self) -> i64 {
        let id = self.next_unique;
        self.next_unique += 1;
        id
    }

    /// Maximum elements in Blam's `player starting locations` scenario block.
    const MAX_SCENARIO_PLAYER_STARTS: usize = 256;

    fn capped_scenario_player_starts(starts: &[PlayerStart]) -> &[PlayerStart] {
        &starts[..starts.len().min(Self::MAX_SCENARIO_PLAYER_STARTS)]
    }

    /// Rewrite mission-start player spawns: the elements with insertion point
    /// 0 are re-pointed in place, and extras are cloned as needed.
    fn player_starts(&mut self, starts: &[PlayerStart]) -> Result<()> {
        if starts.is_empty() {
            return Ok(());
        }
        if starts.len() > Self::MAX_SCENARIO_PLAYER_STARTS {
            println!(
                "  starts  capping scenario player starting locations from {} to {} (Blam block limit; all {} multiplayer player_spawn scenery placements remain)",
                starts.len(),
                Self::MAX_SCENARIO_PLAYER_STARTS,
                starts.len()
            );
        }
        let starts = Self::capped_scenario_player_starts(starts);
        let count = block_count(&self.file, "player starting locations")?;
        let mut mission_starts = Vec::new();
        for i in 0..count {
            let v = read_value(
                &self.file,
                &format!("player starting locations[{i}].insertion point index"),
            )?;
            if matches!(v, Scalar::BlockIndex(0)) {
                mission_starts.push(i);
            }
        }
        if mission_starts.is_empty() {
            bail!("the canvas scenario has no insertion-point-0 player starts to re-point");
        }
        if starts.len() > mission_starts.len() {
            let donor = mission_starts[0];
            let extra = starts.len() - mission_starts.len();
            let (out, _) = blockedit::resize(
                &self.file,
                "player starting locations",
                &[Op::CloneAppend {
                    donor,
                    copies: extra,
                }],
            )?;
            self.file = out;
            for k in 0..extra {
                mission_starts.push(count + k);
            }
        }
        for (j, start) in starts.iter().enumerate() {
            let i = mission_starts[j];
            let (x, y, z) = ue_to_blam(abs_pos(self.origin, start.pos));
            let p = |f: &str| format!("player starting locations[{i}].{f}");
            apply_set(&mut self.file, &p("position"), &format!("({x}, {y}, {z})"))?;
            apply_set(
                &mut self.file,
                &p("facing"),
                &format!("{}", ue_yaw_to_blam(start.yaw)),
            )?;
            apply_set(&mut self.file, &p("pitch"), "0")?;
            apply_set(&mut self.file, &p("insertion point index"), "#0")?;
            apply_set(
                &mut self.file,
                &p("campaign player slot"),
                &format!("{}", j.min(3)),
            )?;
            println!(
                "  start   [{i}] <- ({x:.3}, {y:.3}, {z:.3}) wu, slot {}",
                j.min(3)
            );
        }
        Ok(())
    }

    /// Move the canvas's first cutscene flags to `flags` (see
    /// `BlamSection::cutscene_flags`), printing each one's name.
    fn cutscene_flags(&mut self, flags: &[CutsceneFlag]) -> Result<()> {
        if flags.is_empty() {
            return Ok(());
        }
        let count = block_count(&self.file, "cutscene flags")?;
        // Keep the first ones: a clear keeps the block's last `added` elements.
        let op = if flags.len() > count {
            if count == 0 {
                bail!("{} cutscene flag(s) asked for, the canvas has none to clone", flags.len());
            }
            Op::CloneAppend { donor: 0, copies: flags.len() - count }
        } else {
            Op::Truncate { keep: flags.len() }
        };
        let (out, _) = blockedit::resize(&self.file, "cutscene flags", &[op])?;
        self.file = out;
        for (i, f) in flags.iter().enumerate() {
            let (x, y, z) = ue_to_blam(abs_pos(self.origin, f.pos));
            let p = |n: &str| format!("cutscene flags[{i}].{n}");
            apply_set(&mut self.file, &p("position"), &format!("({x}, {y}, {z})"))?;
            apply_set(&mut self.file, &p("facing"), &format!("({}, {})", ue_yaw_to_blam(f.yaw), f.pitch.to_radians()))?;
            if let Some(name) = &f.name {
                apply_set(&mut self.file, &p("name"), &fold_name(name))?;
            }
            let name = read_value(&self.file, &p("name"))?;
            println!("  flag    [{i}] {} <- ({x:.3}, {y:.3}, {z:.3}) wu", name.display());
        }
        *self.added.entry("cutscene flags").or_default() += flags.len();
        Ok(())
    }

    /// Replace the scenario's point sets with `sets` (see
    /// `BlamSection::point_sets`). `bsp` is the structure BSP's final index.
    fn point_sets(&mut self, sets: &[PointSet], bsp: usize) -> Result<()> {
        if sets.is_empty() {
            return Ok(());
        }
        const SETS: &str = "scripting data[0].point sets";
        if block_count(&self.file, "scripting data")? == 0 {
            bail!("blam.point_sets: the canvas has no scripting data to clone point sets from");
        }
        // The donor: the set with the longest run of points named `p0`, `p1`
        // ... in order, so every point a set needs is one of its own, with its
        // shipped `pN` id. The engine finds a point by that name: B40's
        // banshee path has 28 points, but after `p4` they are `pa0`,
        // `pa0_turn` ..., and a script naming its `p5` was dropped at load.
        let count = block_count_at(&self.file, SETS)?;
        let mut donor = None;
        let mut most = 0;
        for j in 0..count {
            let n = block_count_at(&self.file, &format!("{SETS}[{j}].points"))?;
            let paths: Vec<String> = (0..n).map(|k| format!("{SETS}[{j}].points[{k}].name")).collect();
            let ids = read_many(&self.file, &paths)?;
            let run = ids
                .iter()
                .enumerate()
                .take_while(|(k, id)| matches!(id, Some(Scalar::Text(t)) if *t == format!("p{k}")))
                .count();
            if run > most {
                most = run;
                donor = Some(j);
            }
        }
        let donor = donor.context("blam.point_sets: the canvas has no point set with points to clone")?;
        for s in sets {
            if s.points.is_empty() || s.points.len() > most {
                bail!("point set {:?} has {} point(s); 1 to {most} are possible (the canvas set with the longest p0, p1 ... run)", s.name, s.points.len());
            }
        }
        self.file = blockedit::select(&self.file, &[(SETS.to_string(), vec![donor; sets.len()])])?;
        let keep: Vec<(String, Vec<usize>)> = sets
            .iter()
            .enumerate()
            .map(|(j, s)| (format!("{SETS}[{j}].points"), (0..s.points.len()).collect()))
            .collect();
        self.file = blockedit::select(&self.file, &keep)?;
        for (j, s) in sets.iter().enumerate() {
            let set = |n: &str| format!("{SETS}[{j}].{n}");
            set_fixed_string(&mut self.file, &set("name"), &s.name)?;
            for field in ["bsp index", "manual reference frame", "editor folder"] {
                apply_set(&mut self.file, &set(field), "none")?;
            }
            apply_set(&mut self.file, &set("flags"), "0x0")?;
            for (k, p) in s.points.iter().enumerate() {
                let (x, y, z) = ue_to_blam(abs_pos(self.origin, *p));
                let q = |n: &str| format!("{SETS}[{j}].points[{k}].{n}");
                apply_set(&mut self.file, &q("position"), &format!("({x}, {y}, {z})"))?;
                apply_set(&mut self.file, &q("reference frame"), "none")?;
                apply_set(&mut self.file, &q("structure bsp"), &format!("#{bsp}"))?;
                // Flying points, as Bungie's flight paths: no BSP, no sector.
                apply_set(&mut self.file, &q("bsp index"), "-1")?;
                apply_set(&mut self.file, &q("sector index"), "-1")?;
                apply_set(&mut self.file, &q("facing direction"), "(0, 0)")?;
            }
            println!("  points  {} <- {} point(s), cloned from point set [{donor}]", s.name, s.points.len());
        }
        // A clear of "scripting data" keeps its last element: this one.
        self.added.insert("scripting data", 1);
        Ok(())
    }

    /// The index a block's next appended element will have once `clears`
    /// has run: those before it are gone if the block is cleared.
    fn final_index(&self, block: &str, clear: &Clear, before: usize) -> usize {
        if clear.blocks.iter().any(|b| b == block) {
            self.added.get(block).copied().unwrap_or(0)
        } else {
            before
        }
    }

    /// Append `blam.object_names`. Only a name is written: the engine fills
    /// each one's object type and index at load, from the placements whose
    /// `name` points at it.
    fn object_names(&mut self, names: &[String], clear: &Clear) -> Result<()> {
        if names.is_empty() {
            return Ok(());
        }
        let before = block_count(&self.file, "object names")?;
        if before == 0 {
            bail!("the canvas has no object names to clone");
        }
        let base = self.final_index("object names", clear, before);
        let (out, _) = blockedit::resize(
            &self.file,
            "object names",
            &[Op::CloneAppend { donor: 0, copies: names.len() }],
        )?;
        self.file = out;
        for (j, name) in names.iter().enumerate() {
            let folded = fold_name(name);
            apply_set(&mut self.file, &format!("object names[{}].name", before + j), &folded)?;
            self.object_index.insert(folded, base + j);
        }
        *self.added.entry("object names").or_default() += names.len();
        println!("  names   {} object name(s)", names.len());
        Ok(())
    }

    /// Append `blam.device_groups`.
    fn device_groups(&mut self, groups: &[DeviceGroup], clear: &Clear) -> Result<()> {
        if groups.is_empty() {
            return Ok(());
        }
        let before = block_count(&self.file, "device groups")?;
        if before == 0 {
            bail!("the canvas has no device groups to clone");
        }
        let base = self.final_index("device groups", clear, before);
        let (out, _) = blockedit::resize(
            &self.file,
            "device groups",
            &[Op::CloneAppend { donor: 0, copies: groups.len() }],
        )?;
        self.file = out;
        for (j, g) in groups.iter().enumerate() {
            let p = |f: &str| format!("device groups[{}].{f}", before + j);
            apply_set(&mut self.file, &p("name"), &g.name)?;
            apply_set(&mut self.file, &p("initial value"), &format!("{}", g.initial_value))?;
            apply_set(&mut self.file, &p("flags"), &format!("{:#x}", g.flags))?;
            apply_set(&mut self.file, &p("editor folder"), "none")?;
            self.group_index.insert(g.name.clone(), base + j);
        }
        *self.added.entry("device groups").or_default() += groups.len();
        println!("  groups  {} device group(s)", groups.len());
        Ok(())
    }

    /// Append `blam.trigger_volumes`, cloned from the canvas's first plain
    /// box (a kill volume or one tied to an object would bring that along).
    fn trigger_volumes(&mut self, volumes: &[TriggerVolume]) -> Result<()> {
        if volumes.is_empty() {
            return Ok(());
        }
        let before = block_count(&self.file, "trigger volumes")?;
        let mut donor = None;
        for i in 0..before {
            let p = |f: &str| format!("trigger volumes[{i}].{f}");
            let ty = read_value(&self.file, &p("type"))?.display();
            let kill = read_value(&self.file, &p("kill trigger volume"))?.display();
            if ty.contains("bounding box") && kill.contains("none") {
                donor = Some(i);
                break;
            }
        }
        let donor = donor.context("the canvas has no plain box trigger volume to clone")?;
        let (out, _) = blockedit::resize(
            &self.file,
            "trigger volumes",
            &[Op::CloneAppend { donor, copies: volumes.len() }],
        )?;
        self.file = out;
        for (j, v) in volumes.iter().enumerate() {
            let i = before + j;
            let (x, y, z) = ue_to_blam(abs_pos(self.origin, v.pos));
            let p = |f: &str| format!("trigger volumes[{i}].{f}");
            let vec3 = |a: [f64; 3]| format!("({}, {}, {})", a[0], a[1], a[2]);
            apply_set(&mut self.file, &p("name"), &fold_name(&v.name))?;
            apply_set(&mut self.file, &p("object name"), "none")?;
            apply_set(&mut self.file, &p("forward"), &vec3(v.forward))?;
            apply_set(&mut self.file, &p("up"), &vec3(v.up))?;
            apply_set(&mut self.file, &p("position"), &format!("({x}, {y}, {z})"))?;
            apply_set(&mut self.file, &p("extents"), &vec3(v.extents))?;
            apply_set(&mut self.file, &p("z sink"), "0")?;
            let half = 0.5 * v.extents.iter().map(|e| e * e).sum::<f64>().sqrt();
            apply_set(&mut self.file, &p("C"), &format!("{half}"))?;
            for k in 0..4 {
                apply_set(
                    &mut self.file,
                    &p(&format!("sector points[{k}].position")),
                    &format!("({}, {}, {})", x + if k % 3 == 0 { -0.5 } else { 0.5 }, y + if k < 2 { -0.5 } else { 0.5 }, z),
                )?;
            }
            apply_set(&mut self.file, &p("editor folder"), "none")?;
        }
        *self.added.entry("trigger volumes").or_default() += volumes.len();
        println!("  volumes {} trigger volume(s) from [{donor}]", volumes.len());
        Ok(())
    }

    /// The `name` field's value for a placement.
    fn name_ref(&self, name: Option<&String>) -> Result<String> {
        Ok(match name {
            None => "none".to_string(),
            Some(n) => format!(
                "#{}",
                self.object_index.get(&fold_name(n)).with_context(|| format!("no object name {n:?}"))?
            ),
        })
    }

    /// Append typed placements (vehicles / weapons / equipment) cloned from
    /// element 0 and re-pointed at the palette entry the type names.
    fn typed(
        &mut self,
        block: &str,
        palette: &str,
        items: &[TypedPlacement],
        map: &std::collections::BTreeMap<String, String>,
    ) -> Result<()> {
        if items.is_empty() {
            return Ok(());
        }
        let before = block_count(&self.file, block)?;
        let palette_before = block_count(&self.file, palette)?;
        if before == 0 || palette_before == 0 {
            bail!(
                "the canvas scenario's {block:?} block or its palette is empty — no donor to clone"
            );
        }
        let ref_group = match block {
            "vehicles" => "vehi",
            "weapons" => "weap",
            _ => "eqip",
        };
        // Resolve every palette index before touching anything. A type the
        // canvas palette does not carry (the shotgun, the fuel rod: B40 has
        // neither) gets an entry of its own, cloned from entry 0 and
        // re-pointed, as the structures lane does for scenery.
        let mut indices = Vec::new();
        let mut appended = 0usize;
        for item in items {
            let tag_path = item
                .tag
                .as_ref()
                .or_else(|| map.get(&item.kind))
                .with_context(|| format!("unknown type {:?}", item.kind))?;
            let idx = match palette_index(&self.file, palette, tag_path)? {
                Some(i) => i,
                None => {
                    let (out, _) = blockedit::resize(
                        &self.file,
                        palette,
                        &[Op::CloneAppend {
                            donor: 0,
                            copies: 1,
                        }],
                    )?;
                    self.file = out;
                    let i = palette_before + appended;
                    apply_set(
                        &mut self.file,
                        &format!("{palette}[{i}].name"),
                        &format!("{ref_group}:{tag_path}"),
                    )?;
                    println!("  palette {palette}[{i}] <- {tag_path}");
                    appended += 1;
                    i
                }
            };
            indices.push(idx);
        }
        let donor = nearest_donor(&self.file, block, before, ue_to_blam(self.origin))?;
        println!("  {block:9} donor [{donor}] (nearest to the level origin)");
        let (out, _) = blockedit::resize(
            &self.file,
            block,
            &[Op::CloneAppend {
                donor,
                copies: items.len(),
            }],
        )?;
        self.file = out;
        *self
            .added
            .entry(match block {
                "vehicles" => "vehicles",
                "weapons" => "weapons",
                _ => "equipment",
            })
            .or_default() += items.len();
        for (j, (item, palette_idx)) in items.iter().zip(&indices).enumerate() {
            let i = before + j;
            let (x, y, z) = ue_to_blam(abs_pos(self.origin, item.pos));
            let (yaw, pitch, roll) = ue_rot_to_blam([item.pitch, item.yaw, item.roll]);
            let uid = self.unique_id();
            let p = |f: &str| format!("{block}[{i}].{f}");
            apply_set(&mut self.file, &p("type"), &format!("#{palette_idx}"))?;
            let name = self.name_ref(item.name.as_ref())?;
            apply_set(&mut self.file, &p("name"), &name)?;
            apply_set(
                &mut self.file,
                &p("object data.position"),
                &format!("({x}, {y}, {z})"),
            )?;
            apply_set(
                &mut self.file,
                &p("object data.rotation"),
                &format!("({yaw}, {pitch}, {roll})"),
            )?;
            // Bit 0 is "not automatically" (never spawns without a script);
            // bit 5 is "create at rest". Clones must actually spawn, unless
            // a script is to create them.
            let flags = if item.placed { "0x20" } else { "0x21" };
            apply_set(&mut self.file, &p("object data.placement flags"), flags)?;
            apply_set(
                &mut self.file,
                &p("object data.object id.unique id"),
                &format!("{uid}"),
            )?;
            for (field, value) in &item.set {
                apply_set(&mut self.file, &p(field), value)
                    .with_context(|| format!("{block}[{i}].{field} = {value}"))?;
            }
            println!(
                "  {block:9} [{i}] {} at ({x:.3}, {y:.3}, {z:.3}) wu (palette #{palette_idx}){}",
                item.kind,
                if item.set.is_empty() {
                    String::new()
                } else {
                    format!(" {:?}", item.set)
                }
            );
        }
        Ok(())
    }

    /// The structures lane: scenery/crate/machine placements, growing the
    /// palette when the tag is not in it yet (clone entry 0, re-point its
    /// reference). A machine (a Halo 2 gear whose collision turns with it)
    /// is cloned from the canvas's own and cut loose from its device
    /// groups, which the clear empties.
    fn objects(&mut self, items: &[ObjectPlacement]) -> Result<()> {
        for group in ["scenery", "crates", "machines", "controls"] {
            let of_group: Vec<&ObjectPlacement> =
                items.iter().filter(|o| o.group == group).collect();
            if of_group.is_empty() {
                continue;
            }
            let (block, palette, ref_group) = match group {
                "scenery" => ("scenery", "scenery palette", "scen"),
                "machines" => ("machines", "machine palette", "mach"),
                "controls" => ("controls", "control palette", "ctrl"),
                _ => ("crates", "crate palette", "bloc"),
            };
            let before = block_count(&self.file, block)?;
            let palette_before = block_count(&self.file, palette)?;
            if before == 0 || palette_before == 0 {
                bail!(
                    "the canvas scenario's {block:?} block or its palette is empty — \
                     no donor to clone"
                );
            }
            // Grow the palette first so placement indices are final.
            let mut indices = Vec::new();
            let mut appended = 0usize;
            for o in &of_group {
                match palette_index(&self.file, palette, &o.tag)? {
                    Some(i) => indices.push(i),
                    None => {
                        let (out, _) = blockedit::resize(
                            &self.file,
                            palette,
                            &[Op::CloneAppend {
                                donor: 0,
                                copies: 1,
                            }],
                        )?;
                        self.file = out;
                        let i = palette_before + appended;
                        apply_set(
                            &mut self.file,
                            &format!("{palette}[{i}].name"),
                            &format!("{ref_group}:{}", o.tag),
                        )?;
                        println!("  palette {palette}[{i}] <- {}", o.tag);
                        indices.push(i);
                        appended += 1;
                    }
                }
            }
            let donor = nearest_donor(&self.file, block, before, ue_to_blam(self.origin))?;
            println!("  {block:9} donor [{donor}] (nearest to the level origin)");
            let (out, _) = blockedit::resize(
                &self.file,
                block,
                &[Op::CloneAppend {
                    donor,
                    copies: of_group.len(),
                }],
            )?;
            self.file = out;
            for (j, (o, palette_idx)) in of_group.iter().zip(&indices).enumerate() {
                let i = before + j;
                let (x, y, z) = ue_to_blam(abs_pos(self.origin, o.pos));
                let (yaw, pitch, roll) = ue_rot_to_blam(o.rot);
                let uid = self.unique_id();
                let p = |f: &str| format!("{block}[{i}].{f}");
                apply_set(&mut self.file, &p("type"), &format!("#{palette_idx}"))?;
                let name = self.name_ref(o.name.as_ref())?;
                apply_set(&mut self.file, &p("name"), &name)?;
                apply_set(
                    &mut self.file,
                    &p("object data.position"),
                    &format!("({x}, {y}, {z})"),
                )?;
                apply_set(
                    &mut self.file,
                    &p("object data.rotation"),
                    &format!("({yaw}, {pitch}, {roll})"),
                )?;
                let flags = if o.placed { "0x20" } else { "0x21" };
                apply_set(&mut self.file, &p("object data.placement flags"), flags)?;
                apply_set(
                    &mut self.file,
                    &p("object data.object id.unique id"),
                    &format!("{uid}"),
                )?;
                if matches!(group, "machines" | "controls") {
                    for (field, g) in [
                        ("device data.power group", &o.power_group),
                        ("device data.position group", &o.position_group),
                    ] {
                        let value = match g {
                            None => "none".to_string(),
                            Some(g) => format!("#{}", self.group_index.get(g).with_context(|| format!("no device group {g:?}"))?),
                        };
                        apply_set(&mut self.file, &p(field), &value)?;
                    }
                }
                for (field, value) in &o.set {
                    apply_set(&mut self.file, &p(field), value)
                        .with_context(|| format!("{block}[{i}].{field} = {value:?}"))?;
                }
                println!("  {block:9} [{i}] {} at ({x:.3}, {y:.3}, {z:.3}) wu", o.tag);
            }
            // So a clear of the canvas's own scenery keeps these, the way the
            // typed lanes' appends are kept.
            *self.added.entry(block).or_default() += of_group.len();
        }
        Ok(())
    }

    /// Replace the mission's whole script section with one startup script.
    ///
    /// Emptying the block would be simpler, but a Blam map boots with the
    /// screen faded out, the HUD hidden and every player input faded to
    /// nothing: the mission's own script is what hands those back. A map with
    /// no script at all therefore loads black and frozen, with a live
    /// simulation behind it — and `(player_enable_input true)` alone is not
    /// the key. This engine's missions enter gameplay through
    /// `f_insertion_fade_to_gameplay` (see any shipped scenario's
    /// `global_scripts`): wait for the players to be active, then
    /// `player_control_fade_in_all_input`, bring the HUD and screen back, and
    /// raise the weapon; an outro cinematic locks with `player_disable_movement`
    /// and `player_control_lock_gaze` as well, so those are released too. Without the input fade-in the player can look around
    /// but not move, shoot or switch weapons, exactly as a cutscene holds
    /// them. This writes the smallest script that does all of that. The wait
    /// is bounded, so a level never hangs on a predicate this build might
    /// never satisfy, and the weapon is lowered first the way the shipped
    /// helper does — which also makes a stalled script visible: a lowered
    /// weapon on a playable map means the wait never returned.
    ///
    /// `extra` is the level's own script (`blam.script`), compiled with it.
    /// Its names resolve against the scenario as the clears left it.
    fn stub_scripts(&mut self, extra: Option<(&Path, &str)>) -> Result<()> {
        const STUB: &str = "(script startup mjolnir_level_startup
  (begin
    (unit_lower_weapon player0 1)
    (sleep_until (game_all_players_active) 1 (game_ticks_from_seconds 5.0))
    (sleep 1)
    (player_control_fade_in_all_input 1.0)
    (chud_cinematic_fade 1.0 30)
    (fade_in 0.0 0.0 0.0 30)
    (camera_control false)
    (player_enable_input true)
    (player_disable_movement false)
    (player_control_unlock_gaze player0)
    (unit_raise_weapon player0 30)))
";
        let corpus_path = crate::resolve_data_path(Path::new("defs/hce/scripting.json"));
        let corpus = crate::console::corpus_with_declared(&corpus_path).with_context(|| {
            format!(
                "clear.scripts needs the scripting corpus at {}; run `mjolnir scripting` first",
                corpus_path.display()
            )
        })?;

        let tag = TagFile::parse(&self.file, None)?;
        let layout = tag.layout()?;
        let block = tag.read_data(&layout)?;
        let original = blam_hsc::read::read(&layout, &block, &self.file)?;

        let names = blam_hsc::read::names(&layout, &block);
        let mut files = vec![("mjolnir_level_startup", STUB)];
        if let Some((_, text)) = extra {
            files.push(("level", text));
        }
        let compiled = blam_hsc::Compiler::from_corpus(&corpus)
            .with_names(&names)
            .compile(&files);
        if !compiled.ok() {
            let what = match extra {
                Some((path, _)) => format!("{} (with the startup script)", path.display()),
                None => "the startup script".to_string(),
            };
            let all: Vec<String> = compiled.errors().map(|e| e.to_string()).collect();
            bail!("{what} did not compile:\n  {}", all.join("\n  "));
        }

        // A string_id literal the game has not registered makes its load-time
        // check fail, and the scenario then loads without its scripts, with
        // nothing said anywhere (docs/re/ce_map_scripts.md). The startup
        // script itself was lost this way for every level from 2026-09-10 to
        // 2026-11-02 over one incident's `"mjolnir"`.
        let mut unregistered: Vec<String> = Vec::new();
        for e in &compiled.section.expressions {
            if e.is_free() || e.kind() != blam_hsc::expr::ExpressionType::Expression {
                continue;
            }
            if compiled.section.value_types.name_of(e.value_type) != Some("string_id") {
                continue;
            }
            let text = compiled.section.string_at(e.string_offset);
            // A script's own name registers in the compiler's first pass,
            // before any literal is read (sim 0x1f60fa), so a level can make
            // an id legal with `(script static void <id> (sleep 0))`.
            let declared = compiled.section.scripts.iter().any(|s| s.name.eq_ignore_ascii_case(text));
            if !declared && !blam_live::stringid::is_shipped(text) && !unregistered.iter().any(|u| u == text) {
                unregistered.push(text.to_string());
            }
        }
        if !unregistered.is_empty() {
            bail!(
                "the level's script uses string ids the game does not register: {} (the engine drops any script that does; see defs/hce/string-ids.json, or declare a static script of that name)",
                unregistered.join(", ")
            );
        }

        let mut section = compiled.section;
        section.shapes = original.shapes;
        // The source text goes with it. The engine needs it: a scenario whose
        // scripts have no source files loads with none of its scripts (CU4,
        // docs/re/ce_map_scripts.md), and with it a failing script is
        // reported, by line, to the console's output capture. It also keeps
        // `mjolnir script --source` showing what the level runs.

        self.file = blam_hsc::emit::rewrite(&section, &self.file)
            .map_err(|e| anyhow::anyhow!("writing the startup script: {e}"))?;
        println!(
            "  clear   scripts: {} -> {} script(s) (startup: wait for players, fade input, HUD and screen in{})",
            original.scripts.len(),
            section.scripts.len(),
            if extra.is_some() { "; plus blam.script" } else { "" }
        );
        Ok(())
    }

    /// Clone the bots' squads, zone and objective from the canvas's own, before
    /// the clears (which keep this bake's appends). Returns the indices they
    /// will have once the clears have run.
    fn bots_clone(&mut self, bots: &Bots, starts: &[PlayerStart], clear: &Clear, places: usize) -> Result<BotIndices> {
        let spawns = if bots.spawns.is_empty() { starts } else { &bots.spawns };
        if spawns.is_empty() {
            bail!("bots: no spawns and no player starts to stand them on");
        }
        let count = bots.count.unwrap_or(spawns.len());
        let squads = block_count(&self.file, "squads")?;
        let names: Vec<String> = (0..squads).map(|i| format!("squads[{i}].name")).collect();
        let donor = read_many(&self.file, &names)?
            .iter()
            .position(|v| v.as_ref().is_some_and(|s| s.display().trim_matches('"') == bots.squad))
            .with_context(|| format!("bots: the canvas has no squad named {:?}", bots.squad))?;
        let mut base = |name: &'static str, donor: usize, copies: usize| -> Result<usize> {
            let before = block_count(&self.file, name)?;
            if donor >= before {
                bail!("bots: {name}[{donor}] is past the canvas's {before}");
            }
            let (out, _) = blockedit::resize(&self.file, name, &[Op::CloneAppend { donor, copies }])?;
            self.file = out;
            let kept = *self.added.get(name).unwrap_or(&0);
            *self.added.entry(name).or_default() += copies;
            let cleared = match name {
                "squads" => clear.squads,
                _ => clear.blocks.iter().any(|b| b == name),
            };
            Ok(if cleared { kept } else { before })
        };
        let waves = bots.waves.as_ref().map_or(0, |w| w.total(places));
        let squad = base("squads", donor, count * bots.kinds().len() + waves)?;
        let zone = base("zones", bots.zone, 1)?;
        let objective = base("ai objectives", bots.objective, 1)?;
        // The AI reads `ai user hint data[0]` without checking the block has
        // an element (sim+0x16d020 faulted on Blood Gulch, whose bake clears
        // it): keep one, emptied in `bots_finish`.
        let hint = base("ai user hint data", 0, 1)?;
        println!(
            "  bots    {count} squad(s) of {} kind(s) from {:?} (squads[{donor}]), zone from zones[{}], objective from ai objectives[{}]",
            bots.kinds().len(),
            bots.squad,
            bots.zone,
            bots.objective
        );
        if waves > 0 {
            println!("  bots    {waves} wave squad(s) for {places} labelled place(s)");
        }
        Ok(BotIndices { squad, count, waves, zone, objective, hint, spawns: spawns.iter().map(|s| (s.pos, s.yaw)).collect() })
    }

    /// Replace BSP `bsp`'s pathfinding with sectors generated from its
    /// instanced geometry (`sbsp` is the BSP's payload). The simulation finds
    /// an AI's sector through the instance it stands on: `instanced geometry
    /// refs[instance]` names an `object refs` element whose refs hold one
    /// entry per collision surface of the instance's definition
    /// (docs/engine_ai_pathfinding.md).
    ///
    /// Existing object refs keep their indices, because scenario objects name
    /// them by index. An instance reuses the object it already has when that
    /// object is its alone and the right size; otherwise it gets a new one,
    /// cloned from such an object with its child blocks. Every other ref (the
    /// shell's, and objects that are not instances) becomes none: the sectors
    /// they named are gone.
    fn shell_pathfinding(&mut self, bsp: usize, pf: &blam_sbsp::pathfinding::Pathfinding) -> Result<()> {
        use blockedit::NestedReplace;
        let pfp = format!("ai pathfinding data[{bsp}]");
        let refs_bytes: Vec<u8> = pf.refs.iter().flat_map(|r| r.to_le_bytes()).collect();
        let table = |name: &str, count: usize, elements: Vec<u8>| NestedReplace {
            path: format!("{pfp}.{name}"),
            count: count as u32,
            elements,
            wrappers: None,
        };
        let edits = vec![
            table("sectors", pf.sectors.len(), pf.sectors_bytes()),
            table("links", pf.links.len(), pf.links_bytes()),
            table("bsp2d refs", pf.refs.len(), refs_bytes),
            table("bsp2d nodes", 0, Vec::new()),
            table("vertices", pf.vertices.len(), pf.vertices_bytes()),
            table("pathfinding hints", pf.hints.len(), pf.hints_bytes()),
        ];
        self.file = blockedit::replace_nested(&self.file, &edits)?;
        println!(
            "  path    bsp {bsp}: imported {} sector(s), {} link(s), {} hint(s) from original pathfinding",
            pf.sectors.len(),
            pf.links.len(),
            pf.hints.len()
        );
        Ok(())
    }

    fn instance_pathfinding(&mut self, bsp: usize, ground: &Ground) -> Result<()> {
        use blockedit::{element_with_wrapper, NestedReplace};
        let Ground { instances, mesh, pf, refs, .. } = ground;

        // What the scenario has now.
        let pfp = format!("ai pathfinding data[{bsp}]");
        struct Old {
            /// `object id` is unset: an object for instanced geometry.
            plain: bool,
            /// The ref count of each `bsps` entry.
            bsps: Vec<usize>,
        }
        let (old, mut igr, shell_refs) = {
            let tag = TagFile::parse(&self.file, Some(self.file.len()))?;
            let l = tag.layout()?;
            let root = tag.read_data(&l)?;
            let block = |path: &str| blockedit::find_block(&l, &self.file, &root, path).map(|f| f.block);
            let objects = block(&format!("{pfp}.object refs"))?;
            let mut old = Vec::new();
            for o in 0..objects.count as usize {
                let e = objects.element(o).context("object ref")?;
                let entries = block(&format!("{pfp}.object refs[{o}].bsps"))?.count as usize;
                let mut bsps = Vec::new();
                for k in 0..entries {
                    bsps.push(block(&format!("{pfp}.object refs[{o}].bsps[{k}].bsp2d refs"))?.count as usize);
                }
                old.push(Old { plain: e[16..].iter().all(|&b| b == 0xff), bsps });
            }
            let igr = block(&format!("{pfp}.instanced geometry refs"))?;
            if igr.element_size != 4 {
                bail!("pathfinding: instanced geometry refs are {} bytes each, not 4", igr.element_size);
            }
            // A BSP of the map's own has its own instances: the canvas BSP's
            // entries mean nothing for them, so every one starts as none.
            let igr = if igr.count as usize == instances.len() {
                igr.elements.to_vec()
            } else {
                [0xff, 0xff, 0, 0].repeat(instances.len())
            };
            (old, igr, block(&format!("{pfp}.bsp2d refs"))?.count as usize)
        };
        let named = |igr: &[u8], i: usize| i16::from_le_bytes([igr[i * 4], igr[i * 4 + 1]]);
        let mut users = vec![0usize; old.len()];
        for &i in refs.keys() {
            if let Some(u) = usize::try_from(named(&igr, i)).ok().and_then(|o| users.get_mut(o)) {
                *u += 1;
            }
        }
        // The object each instance gets.
        let mut object_of: BTreeMap<usize, usize> = BTreeMap::new();
        let mut added = 0;
        for (&i, r) in refs {
            let reuse = usize::try_from(named(&igr, i))
                .ok()
                .filter(|&o| o < old.len() && users[o] == 1 && old[o].plain && old[o].bsps == [r.len()]);
            object_of.insert(i, reuse.unwrap_or_else(|| {
                added += 1;
                old.len() + added - 1
            }));
        }
        let objects_path = format!("{pfp}.object refs");
        if added > 0 {
            let donor = (0..old.len())
                .find(|&o| old[o].plain && old[o].bsps.len() == 1)
                .context("pathfinding: the scenario has no instanced-geometry object ref to clone new ones from")?;
            let (donor_element, donor_wrapper) = element_with_wrapper(&self.file, &objects_path, donor)?;
            let (mut elements, mut wrappers) = (Vec::new(), Vec::new());
            for o in 0..old.len() {
                let (e, w) = element_with_wrapper(&self.file, &objects_path, o)?;
                elements.extend(e);
                wrappers.push(w);
            }
            for _ in 0..added {
                elements.extend(&donor_element);
                wrappers.push(donor_wrapper.clone());
            }
            if old.len() + added > 8192 {
                bail!("pathfinding: {} object refs; a BSP holds 8192", old.len() + added);
            }
            self.file = blockedit::replace_nested(
                &self.file,
                &[NestedReplace {
                    path: objects_path.clone(),
                    count: (old.len() + added) as u32,
                    elements,
                    wrappers: Some(wrappers),
                }],
            )?;
        }
        // Each object's refs: an instance's own, or none.
        let leaf = |path: String, values: &[i32]| NestedReplace {
            path,
            count: values.len() as u32,
            elements: values.iter().flat_map(|v| v.to_le_bytes()).collect(),
            wrappers: None,
        };
        let instance_of: BTreeMap<usize, usize> = object_of.iter().map(|(&i, &o)| (o, i)).collect();
        for o in 0..old.len() + added {
            match instance_of.get(&o) {
                Some(i) => {
                    let path = format!("{objects_path}[{o}].bsps[0].bsp2d refs");
                    self.file = blockedit::replace_nested(&self.file, &[leaf(path, &refs[i])])?;
                    if o >= old.len() {
                        // A clone: the entry's own fields are the donor's;
                        // `vertex offset`, which the simulation never reads,
                        // is cleared.
                        let entries = format!("{objects_path}[{o}].bsps");
                        let (mut element, wrapper) = element_with_wrapper(&self.file, &entries, 0)?;
                        let n = element.len();
                        element[n - 4..].fill(0);
                        self.file = blockedit::replace_nested(
                            &self.file,
                            &[NestedReplace { path: entries, count: 1, elements: element, wrappers: Some(vec![wrapper]) }],
                        )?;
                    }
                }
                None => {
                    for (k, &count) in old[o].bsps.iter().enumerate() {
                        let path = format!("{objects_path}[{o}].bsps[{k}].bsp2d refs");
                        self.file = blockedit::replace_nested(&self.file, &[leaf(path, &vec![-1; count])])?;
                    }
                }
            }
        }
        for (&i, &o) in &object_of {
            igr[i * 4..i * 4 + 2].copy_from_slice(&(o as i16).to_le_bytes());
        }
        let table = |name: &str, count: usize, elements: Vec<u8>| NestedReplace {
            path: format!("{pfp}.{name}"),
            count: count as u32,
            elements,
            wrappers: None,
        };
        let mut edits = vec![
            table("sectors", pf.sectors.len(), pf.sectors_bytes()),
            table("links", pf.links.len(), pf.links_bytes()),
            table("bsp2d refs", shell_refs, (-1i32).to_le_bytes().repeat(shell_refs)),
            table("bsp2d nodes", 0, Vec::new()),
            table("vertices", pf.vertices.len(), pf.vertices_bytes()),
            table("pathfinding hints", pf.hints.len(), pf.hints_bytes()),
            table("instanced geometry refs", instances.len(), igr),
        ];
        // These name links and sectors that are gone.
        for name in ["giant pathfinding data", "seams", "jump seams", "doors"] {
            edits.push(table(name, 0, Vec::new()));
        }
        self.file = blockedit::replace_nested(&self.file, &edits)?;

        // Every firing position on this BSP stores the sector it stands on,
        // and an AI plans its way to a position through that sector: the old
        // indices now name other sectors, or none. Look each one up again.
        // A position in a moving object's frame keeps no sector.
        let zones = block_count(&self.file, "zones")?;
        let (mut placed, mut lost) = (0, 0);
        for z in 0..zones {
            let fpp = format!("zones[{z}].firing positions");
            let (count, size, mut elements) = {
                let tag = TagFile::parse(&self.file, Some(self.file.len()))?;
                let l = tag.layout()?;
                let root = tag.read_data(&l)?;
                let b = blockedit::find_block(&l, &self.file, &root, &fpp)?.block;
                (b.count as usize, b.element_size as usize, b.elements.to_vec())
            };
            if count == 0 {
                continue;
            }
            let off = field_offsets(
                &self.file,
                &format!("{fpp}[0]"),
                &["position (local)", "reference frame", "structure bsp", "bsp index", "sector index"],
            )?;
            let mut changed = false;
            for e in elements.chunks_exact_mut(size) {
                let short = |e: &[u8], o: usize| i16::from_le_bytes([e[o], e[o + 1]]);
                if short(e, off[2]) != bsp as i16 && short(e, off[3]) != bsp as i16 {
                    continue;
                }
                let sector = if short(e, off[1]) >= 0 {
                    None
                } else {
                    let p = [0, 4, 8].map(|k| f32::from_le_bytes(e[off[0] + k..off[0] + k + 4].try_into().unwrap()));
                    // The floor at or just under the point, no further down
                    // than an AI stands tall.
                    pf.sector_at(&mesh.collision, p).filter(|&(_, floor)| p[2] - floor < 1.0).map(|(s, _)| s)
                };
                match sector {
                    Some(_) => placed += 1,
                    None => lost += 1,
                }
                put_i16(e, off[4], sector.map_or(-1, |s| s as u16 as i16));
                changed = true;
            }
            if changed {
                self.file = blockedit::replace_nested(
                    &self.file,
                    &[NestedReplace { path: fpp, count: count as u32, elements, wrappers: None }],
                )?;
            }
        }
        println!("  path    firing positions on BSP {bsp}: {placed} on a sector, {lost} on none");
        println!(
            "  path    {} piece(s) of ground: {}",
            ground.pieces.len(),
            ground
                .pieces
                .iter()
                .take(8)
                .map(|(a, c, n)| format!("{a:.0} wu^2 in {n} sector(s) about ({:.0}, {:.0})", c[0], c[1]))
                .collect::<Vec<_>>()
                .join("; ")
        );
        if ground.drowned.0 > 0 {
            println!(
                "  path    water: {} upward polygon(s), {:.0} wu^2 in plan, lie too deep to be ground; {}",
                ground.drowned.0,
                ground.drowned.1,
                match ground.drowned.2 {
                    Some(off) => format!("their middles are {off:.2} wu (median) from the bed the water was baked on"),
                    None => "the states carry no bed to check them against".to_string(),
                }
            );
        }
        if ground.cut > 0 || ground.beneath > 0 {
            println!(
                "  path    {} floor(s) cut where another piece of ground lies closely over them; {} surface(s) that are no ground name the sector beneath or beside them",
                ground.cut, ground.beneath
            );
        }
        println!(
            "  path    pathfinding[{bsp}]: {} instance(s) of {} with a pathfinding object, {} polygon(s) -> {} sector(s) ({} step(s)), {} link(s) ({} seam(s)), {} vertices; {} object ref(s) reused, {} added, {} emptied",
            refs.len(),
            instances.len(),
            ground.polygons,
            pf.sectors.len(),
            pf.sectors.iter().filter(|s| !s.is_floor()).count(),
            pf.links.len(),
            pf.hints.len() / 2,
            pf.vertices.len(),
            refs.len() - added,
            added,
            old.len() + added - refs.len()
        );
        Ok(())
    }

    /// Point the cloned squads, zone and objective at each other and at the
    /// map, and write the BSP's generated pathfinding. Runs after
    /// `single_bsp`, with `bsp` the BSP's final index and `sbsp` its payload.
    ///
    /// With `ground` (the level's `blam.pathfinding`, already written by
    /// [`Self::instance_pathfinding`]) the bots stand and fight on those
    /// sectors, and the shell's are not built.
    fn bots_finish(
        &mut self,
        bots: &Bots,
        ix: &BotIndices,
        bsp: usize,
        sbsp: &[u8],
        ground: Option<&Ground>,
        objectives: &[BotObjective],
    ) -> Result<()> {
        use blam_sbsp::pathfinding::{self, Pathfinding};
        let built;
        let (shell, pf): (&blam_sbsp::ce::Collision, &Pathfinding) = match ground {
            Some(g) => (&g.mesh.collision, &g.pf),
            None => {
                let shell = pathfinding::shell_collision(sbsp).map_err(|e| anyhow::anyhow!("bots: {e}"))?;
                let pf = Pathfinding::build(&shell).map_err(|e| anyhow::anyhow!("bots: {e}"))?;
                pf.check_rings().map_err(|e| anyhow::anyhow!("bots: pathfinding {e}"))?;
                pf.check_hints().map_err(|e| anyhow::anyhow!("bots: pathfinding {e}"))?;
                built = (shell, pf);
                (&built.0, &built.1)
            }
        };
        if ground.is_none() {
        let instances = pathfinding::instance_count(sbsp).map_err(|e| anyhow::anyhow!("bots: {e}"))?;

        // The tables. One `instanced geometry refs` entry per instance, none
        // with a pathfinding object.
        let pfp = format!("ai pathfinding data[{bsp}]");
        let igr = block_element_size(&self.file, &format!("{pfp}.instanced geometry refs"))?;
        let mut none = vec![0u8; igr];
        none[..2].copy_from_slice(&(-1i16).to_le_bytes());
        let table = |name: &str, count: usize, elements: Vec<u8>| blockedit::NestedReplace {
            path: format!("{pfp}.{name}"),
            count: count as u32,
            elements,
            wrappers: None,
        };
        let mut edits = vec![
            table("sectors", pf.sectors.len(), pf.sectors_bytes()),
            table("links", pf.links.len(), pf.links_bytes()),
            table("bsp2d refs", pf.refs.len(), pf.refs_bytes()),
            table("bsp2d nodes", 0, Vec::new()),
            table("vertices", pf.vertices.len(), pf.vertices_bytes()),
            table("pathfinding hints", pf.hints.len(), pf.hints_bytes()),
            table("instanced geometry refs", instances, none.repeat(instances)),
        ];
        for name in ["object refs", "giant pathfinding data", "seams", "jump seams", "doors"] {
            edits.push(table(name, 0, Vec::new()));
        }
        self.file = blockedit::replace_nested(&self.file, &edits)?;
        let flags_path = format!("structure bsps[{bsp}].flags");
        let flags = match read_value(&self.file, &flags_path)? {
            Scalar::Flags { raw, .. } => raw as u32,
            other => bail!("{flags_path} reads as {}", other.display()),
        };
        // `no default structure pathfinding` off: the shell's refs count.
        apply_set(&mut self.file, &flags_path, &format!("{:#x}", flags & !0x8))?;
        println!(
            "  bots    pathfinding[{bsp}]: {} sector(s) ({} step(s)), {} link(s) ({} crack seam(s)), {} vertices, {} surface ref(s), {} instance ref(s)",
            pf.sectors.len(),
            pf.sectors.iter().filter(|s| !s.is_floor()).count(),
            pf.links.len(),
            pf.hints.len() / 2,
            pf.vertices.len(),
            pf.refs.len(),
            instances
        );
        if pf.cracks_dropped > 0 {
            println!(
                "  note    bots: {} crack seam(s) left out, the shortest, to keep the links within 16-bit indices",
                pf.cracks_dropped
            );
        }
        }

        // Firing positions over the ground the spawns stand on.
        let spawn_wu: Vec<[f32; 3]> = ix
            .spawns
            .iter()
            .map(|(pos, _)| {
                let (x, y, z) = ue_to_blam(abs_pos(self.origin, *pos));
                [x as f32, y as f32, z as f32]
            })
            .collect();
        // Only the walkable ground most spawns share: a bot placed on a piece
        // the pathfinding does not join to it could never leave it. (Every
        // Blood Gulch start is on one piece.)
        let spawn_components: Vec<Option<usize>> = spawn_wu
            .iter()
            .map(|p| pf.sector_at(shell, *p).map(|(s, _)| pf.component[s]))
            .collect();
        let mut tally: BTreeMap<usize, usize> = BTreeMap::new();
        for c in spawn_components.iter().flatten() {
            *tally.entry(*c).or_default() += 1;
        }
        let Some((&main, &on_main)) = tally.iter().max_by_key(|(c, n)| (**n, std::cmp::Reverse(**c))) else {
            bail!("bots: no spawn stands on a walkable surface");
        };
        let components = vec![main];
        let spawns: Vec<([f64; 3], f64)> = ix
            .spawns
            .iter()
            .zip(&spawn_components)
            .filter(|(_, c)| **c == Some(main))
            .map(|(s, _)| *s)
            .collect();
        println!(
            "  bots    {on_main} of {} spawn(s) on the main walkable ground (component {main} of {} the spawns stand on)",
            ix.spawns.len(),
            tally.len()
        );
        // Squad k stands on the k-th of these: farthest first, so a match's
        // first bots spread over the map.
        let points: Vec<[f64; 3]> = spawns.iter().map(|(p, _)| *p).collect();
        let spawns: Vec<([f64; 3], f64)> = spread_order(&points).into_iter().map(|i| spawns[i]).collect();
        self.bot_starts = (0..ix.count).map(|i| abs_pos(self.origin, spawns[i % spawns.len()].0)).collect();

        // The places to hold: firing positions inside each one's boundary,
        // on the main ground, from the finest grid that keeps them few enough.
        let holds: Vec<(&BotObjective, [f32; 3])> = objectives
            .iter()
            .map(|o| {
                let (x, y, z) = ue_to_blam(abs_pos(self.origin, o.pos));
                (o, [x as f32, y as f32, z as f32])
            })
            .collect();
        // `inset` keeps a held place's own positions off its rim; the grid
        // leaves the whole boundary to it.
        let within = |o: &BotObjective, c: [f32; 3], p: [f32; 3], inset: f32| {
            let r = o.radius - inset.min(o.radius / 4.0);
            let (dx, dy, dz) = (p[0] - c[0], p[1] - c[1], p[2] - c[2]);
            dx * dx + dy * dy <= r * r && dz <= o.up && dz >= -o.down
        };
        let mut held: Vec<(String, Vec<pathfinding::FiringPosition>)> = Vec::new();
        if !holds.is_empty() {
            let mut left: Vec<usize> = (0..holds.len()).collect();
            let mut found: Vec<Option<Vec<pathfinding::FiringPosition>>> = vec![None; holds.len()];
            for (n, &spacing) in BOT_HOLD_SPACING.iter().enumerate() {
                if left.is_empty() {
                    break;
                }
                let all = pf.firing_positions(shell, spacing, &components, 0.0);
                left.retain(|&h| {
                    let (o, c) = holds[h];
                    let mine: Vec<_> = all.iter().filter(|f| within(o, c, f.point, BOT_HOLD_INSET)).cloned().collect();
                    let last = n + 1 == BOT_HOLD_SPACING.len();
                    if mine.len() >= BOT_HOLD_WANT || last {
                        // Too many: an even share of them, not the first sectors'.
                        let step = (mine.len() as f32 / BOT_HOLD_MAX as f32).max(1.0);
                        let kept = (0..mine.len().min(BOT_HOLD_MAX)).map(|i| mine[(i as f32 * step) as usize]).collect();
                        found[h] = Some(kept);
                        false
                    } else {
                        true
                    }
                });
            }
            for ((o, c), mine) in holds.iter().zip(found) {
                let mine = mine.unwrap_or_default();
                if mine.len() < BOT_POSITIONS_PER_AREA {
                    println!(
                        "  note    bots: {} at ({:.1}, {:.1}, {:.1}) wu is not held: {} firing position(s) inside its boundary on the main ground, fewer than {BOT_POSITIONS_PER_AREA}",
                        o.name, c[0], c[1], c[2], mine.len()
                    );
                    continue;
                }
                println!("  bots    {}: {} firing position(s) inside its boundary at ({:.1}, {:.1}, {:.1}) wu", o.name, mine.len(), c[0], c[1], c[2]);
                held.push((o.name.clone(), mine));
            }
        }
        let held_count: usize = held.iter().map(|h| h.1.len()).sum();
        let budget = 2048usize.saturating_sub(held_count);
        // The grid leaves the held places to their own areas.
        let free = |f: &pathfinding::FiringPosition| !holds.iter().any(|&(o, c)| within(o, c, f.point, 0.0));

        let mut spacing = bots.spacing as f32;
        let grid = |spacing: f32| -> Vec<pathfinding::FiringPosition> {
            pf.firing_positions(shell, spacing, &components, 0.0).into_iter().filter(free).collect()
        };
        let mut fps = grid(spacing);
        while fps.len() > budget {
            spacing *= 1.15;
            fps = grid(spacing);
        }
        // Narrow ground falls between the grid's points (Night Lockout's
        // walkways had 12 at 2.5 wu): a finer grid, down to 1 wu, while the
        // areas would have fewer than eight positions each.
        let want = bots.areas.clamp(1, BOT_MAX_AREAS) * BOT_POSITIONS_PER_AREA;
        while fps.len() < want && spacing > BOT_SPACING_MIN {
            let finer_spacing = (spacing / 1.25).max(BOT_SPACING_MIN);
            let finer = grid(finer_spacing);
            if finer.len() > budget {
                break;
            }
            (spacing, fps) = (finer_spacing, finer);
        }
        if fps.is_empty() {
            bail!("bots: no firing positions");
        }
        // Areas: a grid over the positions' extent, empty cells dropped.
        let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for f in &fps {
            x0 = x0.min(f.point[0]);
            y0 = y0.min(f.point[1]);
            x1 = x1.max(f.point[0]);
            y1 = y1.max(f.point[1]);
        }
        let side = bot_grid_side(bots.areas);
        let cell = |f: &pathfinding::FiringPosition| {
            let cx = (((f.point[0] - x0) / (x1 - x0 + 1e-3)) * side as f32) as usize;
            let cy = (((f.point[1] - y0) / (y1 - y0 + 1e-3)) * side as f32) as usize;
            cy.min(side - 1) * side + cx.min(side - 1)
        };
        let mut cells: BTreeMap<usize, Vec<pathfinding::FiringPosition>> = BTreeMap::new();
        for f in fps {
            cells.entry(cell(&f)).or_default().push(f);
        }
        // Each area's extent, its cell, for bots.json (Blam y runs the other
        // way to Unreal's).
        let (w, h) = ((x1 - x0 + 1e-3) / side as f32, (y1 - y0 + 1e-3) / side as f32);
        self.bot_areas = cells
            .keys()
            .map(|&k| {
                let (cx, cy) = ((k % side) as f32, (k / side) as f32);
                let (ax0, ay0) = (x0 + cx * w, y0 + cy * h);
                let (ax1, ay1) = (ax0 + w, ay0 + h);
                [ax0, -ay1, ax1, -ay0].map(|v| v as f64 * WU_CM)
            })
            .collect();
        let mut areas: Vec<Vec<pathfinding::FiringPosition>> = cells.into_values().collect();
        // The roaming tasks and bots.json know the grid's areas, which come
        // first; the held places follow.
        let grid_areas = areas.len();
        if grid_areas + held.len() > BOT_MAX_AREAS {
            bail!(
                "bots: {grid_areas} area(s) of grid and {} place(s) to hold; a zone's tasks name at most 32 areas: lower bots.areas",
                held.len()
            );
        }
        let held_names: Vec<String> = held.iter().map(|h| h.0.clone()).collect();
        areas.extend(held.into_iter().map(|h| h.1));

        let zp = format!("zones[{}]", ix.zone);
        let fpp = format!("{zp}.firing positions");
        let fp_size = block_element_size(&self.file, &fpp)?;
        let (donor_fp, _) = blockedit::element_with_wrapper(&self.file, &fpp, 0)?;
        let off = field_offsets(
            &self.file,
            &format!("{fpp}[0]"),
            &["position (local)", "reference frame", "structure bsp", "flags", "posture flags", "area", "cluster index", "bsp index", "sector index", "normal", "facing"],
        )?;
        let mut elements = Vec::new();
        for (a, members) in areas.iter().enumerate() {
            for f in members {
                let mut e = donor_fp.clone();
                put_f32s(&mut e, off[0], &f.point);
                put_i16(&mut e, off[1], -1);
                put_i16(&mut e, off[2], bsp as i16);
                // open | ground point | automatically generated
                put_i16(&mut e, off[3], 0x141);
                put_i16(&mut e, off[4], 0);
                put_i16(&mut e, off[5], a as i16);
                put_i16(&mut e, off[6], 0);
                put_i16(&mut e, off[7], bsp as i16);
                put_i16(&mut e, off[8], f.sector as i16);
                let yaw = f.normal[1].atan2(f.normal[0]);
                let pitch = f.normal[2].clamp(-1.0, 1.0).asin();
                put_f32s(&mut e, off[9], &[yaw, pitch]);
                put_f32s(&mut e, off[10], &[0.0]);
                debug_assert_eq!(e.len(), fp_size);
                elements.extend_from_slice(&e);
            }
        }
        let total: usize = areas.iter().map(Vec::len).sum();
        let ap = format!("{zp}.areas");
        let (donor_area, donor_wrapper) = blockedit::element_with_wrapper(&self.file, &ap, 0)?;
        self.file = blockedit::replace_nested(
            &self.file,
            &[
                blockedit::NestedReplace { path: fpp.clone(), count: total as u32, elements, wrappers: None },
                blockedit::NestedReplace {
                    path: ap.clone(),
                    count: areas.len() as u32,
                    elements: donor_area.repeat(areas.len()),
                    wrappers: Some(vec![donor_wrapper; areas.len()]),
                },
            ],
        )?;
        let empties: Vec<blockedit::NestedReplace> = (0..areas.len())
            .flat_map(|k| ["points", "flight_hints"].map(|b| blockedit::NestedReplace {
                path: format!("{ap}[{k}].{b}"),
                count: 0,
                elements: Vec::new(),
                wrappers: None,
            }))
            .collect();
        self.file = blockedit::replace_nested(&self.file, &empties)?;
        set_fixed_string(&mut self.file, &format!("{zp}.name"), "mjolnir_bots")?;
        apply_set(&mut self.file, &format!("{zp}.runtime bsp flags"), &format!("{:#x}", 1u32 << bsp))?;
        let mut start = 0usize;
        for (k, members) in areas.iter().enumerate() {
            let a = format!("{ap}[{k}]");
            let n = members.len() as f32;
            let mut mean = [0f32; 3];
            for f in members {
                for (m, p) in mean.iter_mut().zip(f.point) {
                    *m += p / n;
                }
            }
            let var = members
                .iter()
                .map(|f| (0..3).map(|i| (f.point[i] - mean[i]).powi(2)).sum::<f32>())
                .sum::<f32>()
                / n;
            let area_name = if k < grid_areas { format!("bots_area_{k}") } else { held_names[k - grid_areas].clone() };
            set_fixed_string(&mut self.file, &format!("{a}.name"), &area_name)?;
            for (field, value) in [
                ("runtime relative mean point", format!("({}, {}, {})", mean[0], mean[1], mean[2])),
                ("runtime standard deviation", format!("{}", var.sqrt())),
                ("runtime starting index", format!("{start}")),
                ("runtime count", format!("{}", members.len())),
                ("bsp index", format!("#{bsp}")),
                ("structure index", "none".to_string()),
            ] {
                apply_set(&mut self.file, &format!("{a}.{field}"), &value)
                    .with_context(|| format!("{a}.{field} = {value}"))?;
            }
            start += members.len();
        }
        println!(
            "  bots    zone {:?}: {total} firing position(s) ({held_count} in places to hold) at {spacing:.2} wu in {} area(s) ({} to hold)",
            "mjolnir_bots",
            areas.len(),
            held_names.len()
        );
        self.bot_objectives = held_names
            .iter()
            .enumerate()
            .map(|(j, name)| {
                let o = objectives.iter().find(|o| &o.name == name).expect("held from these");
                (name.clone(), grid_areas + j, abs_pos(self.origin, o.pos), o.radius as f64 * WU_CM)
            })
            .collect();

        // The user hints: none of the canvas's, which name its BSPs.
        let hp = format!("ai user hint data[{}]", ix.hint);
        let empty = |path: String| blockedit::NestedReplace { path, count: 0, elements: Vec::new(), wrappers: None };
        let mut hints: Vec<blockedit::NestedReplace> = [
            "line segment geometry", "parallelogram geometry", "jump hints", "climb hints", "well hints",
            "flight hints", "volume avoidance hints", "spline hints", "cookie cutters",
        ]
        .iter()
        .map(|b| empty(format!("{hp}.{b}")))
        .collect();
        for (block, inner) in [("giant hints", &["giant sector hints", "giant rail hints"][..]), ("flood hints", &["flood sector hints"][..])] {
            if block_count_at(&self.file, &format!("{hp}.{block}"))? > 0 {
                hints.extend(inner.iter().map(|b| empty(format!("{hp}.{block}[0].{b}"))));
            }
        }
        self.file = blockedit::replace_nested(&self.file, &hints)?;

        // The objective `mjolnir_bots`: task `hunt` over every area, where the
        // bots start, then the tasks `area_0` .. `area_15`, each over its share
        // of the areas, which MJOLNIRHud sends a bot to (`ai_set_task`) to roam
        // the map. Every task sees the players.
        let n = areas.len();
        let tasks = BOT_AREA_TASKS + 1 + held_names.len();
        let op = format!("ai objectives[{}]", ix.objective);
        self.file = blockedit::select(
            &self.file,
            &[(format!("{op}.tasks"), vec![0; tasks]), (format!("{op}.opposing objectives"), vec![])],
        )?;
        let tap0 = format!("{op}.tasks[0].areas");
        let ta_size = block_element_size(&self.file, &tap0)?;
        let (donor_ta, _) = blockedit::element_with_wrapper(&self.file, &tap0, 0)?;
        let toff = field_offsets(&self.file, &format!("{tap0}[0]"), &["area type", "zone", "area", "connection flags 0", "connection flags 1"])?;
        let every: u32 = if n >= 32 { u32::MAX } else { (1u32 << n) - 1 };
        let area_entry = |k: usize| {
            let mut e = donor_ta.clone();
            put_i16(&mut e, toff[0], 0);
            put_i16(&mut e, toff[1], ix.zone as i16);
            put_i16(&mut e, toff[2], k as i16);
            e[toff[3]..toff[3] + 4].copy_from_slice(&every.to_le_bytes());
            debug_assert_eq!(e.len(), ta_size);
            e
        };
        let mut task_areas = vec![blockedit::NestedReplace {
            path: tap0,
            count: n as u32,
            elements: (0..n).flat_map(area_entry).collect(),
            wrappers: None,
        }];
        for (j, _) in held_names.iter().enumerate() {
            task_areas.push(blockedit::NestedReplace {
                path: format!("{op}.tasks[{}].areas", BOT_AREA_TASKS + 1 + j),
                count: 1,
                elements: area_entry(grid_areas + j),
                wrappers: None,
            });
        }
        for k in 0..BOT_AREA_TASKS {
            let members = area_task_members(k, grid_areas);
            task_areas.push(blockedit::NestedReplace {
                path: format!("{op}.tasks[{}].areas", k + 1),
                count: members.len() as u32,
                elements: members.iter().flat_map(|&a| area_entry(a)).collect(),
                wrappers: None,
            });
        }
        self.file = blockedit::replace_nested(&self.file, &task_areas)?;
        let mut sets = vec![
            (format!("{op}.name"), "mjolnir_bots".to_string()),
            (format!("{op}.zone index"), format!("#{}", ix.zone)),
            (format!("{op}.first task index"), "#0".to_string()),
        ];
        for t in 0..tasks {
            let tp = format!("{op}.tasks[{t}]");
            let name = match t {
                0 => "hunt".to_string(),
                t if t <= BOT_AREA_TASKS => format!("area_{}", t - 1),
                t => held_names[t - BOT_AREA_TASKS - 1].clone(),
            };
            sets.extend([
                (format!("{tp}.name"), name),
                (format!("{tp}.flags"), "0x200".to_string()),
                // The roaming tasks go where their area is, not after player 0.
                (format!("{tp}.follow"), if t == 0 { "1" } else { "0" }.to_string()),
                // `hunt` keeps its bots within reach of the players it follows.
                (format!("{tp}.follow radius"), if t == 0 { "3" } else { "0" }.to_string()),
                // Every player slot, not the donor's first four.
                (format!("{tp}.follow players"), if t == 0 { "0xffff" } else { "0x0" }.to_string()),
                (format!("{tp}.first_child"), "none".to_string()),
                (format!("{tp}.next_sibling"), if t + 1 < tasks { format!("#{}", t + 1) } else { "none".to_string() }),
                (format!("{tp}.parent"), "none".to_string()),
                (format!("{tp}.filter"), "0".to_string()),
                (format!("{tp}.filter flags"), "0x0".to_string()),
                (format!("{tp}.Squad group filter"), "none".to_string()),
            ]);
        }
        for (field, value) in sets {
            apply_set(&mut self.file, &field, &value).with_context(|| format!("{field} = {value}"))?;
        }
        println!(
            "  bots    objective \"mjolnir_bots\": task hunt over {n} area(s), tasks area_0 .. area_{} sharing the {grid_areas} of grid{}",
            BOT_AREA_TASKS - 1,
            if held_names.is_empty() { String::new() } else { format!(", tasks {} holding one each", held_names.join(", ")) }
        );

        // The squads: one actor each, standing on its spawn, `count` of each
        // kind.
        let palette_index = |file: &[u8], palette: &str, field: &str, want: &str| -> Result<Option<usize>> {
            let n = block_count(file, palette)?;
            let names: Vec<String> = (0..n).map(|i| format!("{palette}[{i}].{field}")).collect();
            Ok(read_many(file, &names)?
                .iter()
                .position(|v| v.as_ref().is_some_and(|s| s.display().to_lowercase().contains(&want.to_lowercase()))))
        };
        let keep: Vec<(String, Vec<usize>)> = (0..ix.count * bots.kinds().len() + ix.waves)
            .flat_map(|i| {
                let s = format!("squads[{}]", ix.squad + i);
                [(format!("{s}.spawn points"), vec![0]), (format!("{s}.spawn formations"), vec![])]
            })
            .collect();
        self.file = blockedit::select(&self.file, &keep)?;
        // Each kind's character and weapons, for the wave squads.
        let mut resolved: Vec<ResolvedKind> = Vec::new();
        let wave_only: Vec<BotType> = bots.types.iter().filter(|t| t.wave_only).cloned().collect();
        for (t, kind) in bots.kinds().iter().chain(wave_only.iter()).enumerate() {
            let wanted: Vec<&String> = if kind.weapons.is_empty() {
                kind.weapon.as_ref().or(bots.weapon.as_ref()).into_iter().collect()
            } else {
                kind.weapons.iter().collect()
            };
            // One arsenal serves every map (defs/level/bots.json). A weapon
            // named by its full tag path (`objects\weapons\...`) is added to
            // the palette when the map lacks it, as a character is, so a bot
            // starts with what a player starts with on every map. A bare name
            // the palette lacks is left out of the turn, and with none left
            // the donor's stays.
            let mut weapons = Vec::new();
            for want in wanted {
                match palette_index(&self.file, "weapon palette", "name", want)? {
                    Some(w) => weapons.push(w),
                    None if want.contains('\\') => {
                        let i = self.add_element("weapon palette")?;
                        apply_set(&mut self.file, &format!("weapon palette[{i}].name"), &format!("weap:{want}"))
                            .with_context(|| format!("bots: weapon {want}"))?;
                        println!("  palette weapon palette[{i}] <- {want}");
                        weapons.push(i);
                    }
                    None => println!("  note    bots: {}: no weapon palette entry matching {want:?}, left out", kind.name),
                }
            }
            if let Some(c) = kind.character.as_deref().filter(|c| c.chars().any(char::is_control)) {
                bail!("bots: character {c:?} holds a control character (an unescaped \\a?)");
            }
            let character = match &kind.character {
                Some(want) => Some(match palette_index(&self.file, "character palette", "reference", want)? {
                    Some(i) => i,
                    None if want.contains('\\') => {
                        let i = self.add_element("character palette")?;
                        apply_set(&mut self.file, &format!("character palette[{i}].reference"), &format!("char:{want}"))
                            .with_context(|| format!("bots: character {want}"))?;
                        println!("  palette character palette[{i}] <- {want}");
                        i
                    }
                    None => bail!("bots: no character palette entry matching {:?}", want),
                }),
                None => None,
            };
            resolved.push((kind.name.clone(), character, weapons.clone(), kind.team.clone()));
            if kind.wave_only {
                continue;
            }
            for i in 0..ix.count {
                let s = format!("squads[{}]", ix.squad + t * ix.count + i);
                let (pos, yaw) = spawns[i % spawns.len()];
                let (x, y, z) = ue_to_blam(abs_pos(self.origin, pos));
                set_fixed_string(&mut self.file, &format!("{s}.name"), &format!("{}_{i}", kind.name))?;
                let mut sets = vec![
                    (format!("{s}.flags"), "0x0".to_string()),
                    (format!("{s}.parent"), "none".to_string()),
                    (format!("{s}.initial zone"), format!("#{}", ix.zone)),
                    (format!("{s}.initial objective"), format!("#{}", ix.objective)),
                    (format!("{s}.initial task"), "#0".to_string()),
                    (format!("{s}.editor folder"), "none".to_string()),
                    (format!("{s}.spawn points[0].position"), format!("({x}, {y}, {})", z + 0.1)),
                    (format!("{s}.spawn points[0].reference frame"), "none".to_string()),
                    (format!("{s}.spawn points[0].structure bsp"), format!("#{bsp}")),
                    (format!("{s}.spawn points[0].facing (yaw, pitch)"), format!("({}, 0)", ue_yaw_to_blam(yaw))),
                ];
                if let Some(w) = weapons.get(i % weapons.len().max(1)) {
                    sets.push((format!("{s}.spawn points[0].initial weapon"), format!("#{w}")));
                }
                if let Some(c) = character {
                    sets.push((format!("{s}.spawn points[0].character type"), format!("#{c}")));
                }
                if let Some(team) = &kind.team {
                    sets.push((format!("{s}.team"), team.clone()));
                }
                for (field, value) in sets {
                    apply_set(&mut self.file, &field, &value).with_context(|| format!("{field} = {value}"))?;
                }
            }
            println!(
                "  bots    {} squad(s) {}_0 .. {}_{}{}{}",
                ix.count,
                kind.name,
                kind.name,
                ix.count - 1,
                character.map(|c| format!(", character palette[{c}]")).unwrap_or_default(),
                if weapons.is_empty() { String::new() } else { format!(", weapon palette {weapons:?}") }
            );
        }
        if let Some(w) = &bots.waves {
            self.bots_waves(bots, w, ix, bsp, &resolved, objectives, &held_names, pf, shell, &components)?;
        }
        Ok(())
    }

    /// The wave squads: per labelled place, `waves.squads` single-actor
    /// squads `wave_<place>_<k>` of the kinds `waves.kinds` names in turn,
    /// standing on the main ground `waves.distance` outside its boundary,
    /// spread round it, with its task first. A place that is not held keeps
    /// its squads under `wave_unheld_<j>_<k>`, which no director asks for.
    #[allow(clippy::too_many_arguments)]
    fn bots_waves(
        &mut self,
        bots: &Bots,
        w: &BotWaves,
        ix: &BotIndices,
        bsp: usize,
        resolved: &[ResolvedKind],
        objectives: &[BotObjective],
        held_names: &[String],
        pf: &blam_sbsp::pathfinding::Pathfinding,
        shell: &blam_sbsp::ce::Collision,
        components: &[usize],
    ) -> Result<()> {
        let pooled = !w.tiers.is_empty();
        if w.squads == 0 || (!pooled && w.kinds.is_empty()) {
            return Ok(());
        }
        let resolve = |names: &[String]| -> Result<Vec<&ResolvedKind>> {
            if names.is_empty() {
                bail!("bots.waves: a tier names no kinds");
            }
            names
                .iter()
                .map(|k| resolved.iter().find(|r| &r.0 == k).with_context(|| format!("bots.waves: no bot type named {k:?}")))
                .collect()
        };
        let kinds: Vec<&ResolvedKind> = if pooled { Vec::new() } else { resolve(&w.kinds)? };
        let tier_kinds: Vec<Vec<&ResolvedKind>> = w.tiers.iter().map(|t| resolve(&t.kinds)).collect::<Result<_>>()?;
        let first = ix.squad + ix.count * bots.kinds().len();
        // Ground round each place: positions on the main ground in a ring
        // outside its boundary, with nothing over them for a body's height.
        // A rock lying on the terrain is not ground: a squad placed under one
        // stood on it with no sector, or inside it, and never moved.
        let ring = pf.firing_positions(shell, 1.5, components, 0.0);
        let rings: Vec<[f32; 4]> = objectives
            .iter()
            .map(|o| {
                let (x, y, _) = ue_to_blam(abs_pos(self.origin, o.pos));
                let reach = o.radius + w.distance * 1.5 + 1.0;
                [x as f32 - reach, y as f32 - reach, x as f32 + reach, y as f32 + reach]
            })
            .collect();
        let mut over: Vec<(usize, [f32; 4])> = Vec::new();
        for surface in 0..shell.surfaces.len() {
            let poly = blam_sbsp::unpack16::polygon(shell, surface);
            if poly.is_empty() {
                continue;
            }
            let mut b = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
            for v in &poly {
                b = [b[0].min(v[0]), b[1].min(v[1]), b[2].max(v[0]), b[3].max(v[1])];
            }
            if rings.iter().any(|r| b[0] <= r[2] && b[2] >= r[0] && b[1] <= r[3] && b[3] >= r[1]) {
                over.push((surface, b));
            }
        }
        const HEADROOM: f32 = 2.5;
        let clear = |p: [f32; 3]| {
            !over.iter().any(|&(surface, b)| {
                p[0] >= b[0]
                    && p[0] <= b[2]
                    && p[1] >= b[1]
                    && p[1] <= b[3]
                    && blam_sbsp::pathfinding::Pathfinding::surface_z(shell, surface, p[0], p[1])
                        .is_some_and(|z| z > p[2] + 0.05 && z < p[2] + HEADROOM)
            })
        };
        let (mut placed, mut unheld) = (0usize, 0usize);
        for (j, o) in objectives.iter().enumerate() {
            let held = held_names.iter().position(|n| n == &o.name);
            let (x, y, z) = ue_to_blam(abs_pos(self.origin, o.pos));
            let c = [x as f32, y as f32, z as f32];
            let (lo, hi) = (o.radius + w.distance * 0.5, o.radius + w.distance * 1.5);
            let mut around: Vec<(f32, [f32; 3])> = ring
                .iter()
                .filter_map(|f| {
                    let (dx, dy) = (f.point[0] - c[0], f.point[1] - c[1]);
                    let d = (dx * dx + dy * dy).sqrt();
                    (d >= lo && d <= hi && (f.point[2] - c[2]).abs() < 4.0 && clear(f.point)).then(|| (dy.atan2(dx), f.point))
                })
                .collect();
            around.sort_by(|a, b| a.0.total_cmp(&b.0));
            if held.is_some() && around.is_empty() {
                println!("  note    bots: {}: no ground {lo:.1} to {hi:.1} wu from it for wave squads; they stand at its centre", o.name);
            }
            // (squad index, name, kind, where it stands, which weapon), then written alike.
            let mut jobs: Vec<(usize, String, &ResolvedKind, [f32; 3], usize)> = Vec::new();
            if pooled {
                // The tiers' pools stand round the first place held; a director
                // loads them into a transport at once and sends them on.
                if held.is_none() || placed > 0 {
                    continue;
                }
                let total = w.total(0);
                for (t, tk) in tier_kinds.iter().enumerate() {
                    for f in 0..w.forks {
                        for k in 0..w.squads {
                            let n = (t * w.forks + f) * w.squads + k;
                            let at = if around.is_empty() { c } else { around[n * around.len() / total].1 };
                            jobs.push((first + n, format!("wave_t{t}_{f}_{k}"), tk[k % tk.len()], at, k));
                        }
                    }
                }
            } else {
                for k in 0..w.squads {
                    let at = if around.is_empty() { c } else { around[k * around.len() / w.squads].1 };
                    let squad_name = match held {
                        Some(_) => format!("wave_{}_{k}", o.name),
                        None => format!("wave_unheld_{j}_{k}"),
                    };
                    jobs.push((first + j * w.squads + k, squad_name, kinds[k % kinds.len()], at, k));
                }
            }
            let count = jobs.len();
            for (index, squad_name, kind, at, k) in jobs {
                let s = format!("squads[{index}]");
                let (name, character, weapons, team) = kind;
                set_fixed_string(&mut self.file, &format!("{s}.name"), &squad_name)?;
                // Facing the place.
                let yaw = (c[1] - at[1]).atan2(c[0] - at[0]);
                let task = held.map_or(0, |h| BOT_AREA_TASKS + 1 + h);
                let mut sets = vec![
                    (format!("{s}.flags"), "0x0".to_string()),
                    (format!("{s}.parent"), "none".to_string()),
                    (format!("{s}.initial zone"), format!("#{}", ix.zone)),
                    (format!("{s}.initial objective"), format!("#{}", ix.objective)),
                    (format!("{s}.initial task"), format!("#{task}")),
                    (format!("{s}.editor folder"), "none".to_string()),
                    (format!("{s}.spawn points[0].position"), format!("({}, {}, {})", at[0], at[1], at[2] + 0.1)),
                    (format!("{s}.spawn points[0].reference frame"), "none".to_string()),
                    (format!("{s}.spawn points[0].structure bsp"), format!("#{bsp}")),
                    (format!("{s}.spawn points[0].facing (yaw, pitch)"), format!("({yaw}, 0)")),
                    (format!("{s}.team"), team.clone().unwrap_or_else(|| "covenant".to_string())),
                ];
                if let Some(wp) = weapons.get(k % weapons.len().max(1)) {
                    sets.push((format!("{s}.spawn points[0].initial weapon"), format!("#{wp}")));
                }
                if let Some(ch) = character {
                    sets.push((format!("{s}.spawn points[0].character type"), format!("#{ch}")));
                }
                for (field, value) in sets {
                    apply_set(&mut self.file, &field, &value).with_context(|| format!("{field} = {value} ({name})"))?;
                }
            }
            match held {
                Some(_) => placed += count,
                None => unheld += count,
            }
        }
        if unheld > 0 && w.vitality.is_some() && !pooled {
            bail!("bots.waves.vitality: {unheld} wave squad(s) are for places not held, which its scripts name by place");
        }
        if pooled {
            println!(
                "  bots    wave squads: {} tier(s) of {} fork(s) of {}: {placed} ({})",
                w.tiers.len(),
                w.forks,
                w.squads,
                w.tiers.iter().map(|t| t.kinds.join("+")).collect::<Vec<_>>().join(" / ")
            );
        } else {
            println!(
                "  bots    wave squads: {placed} for {} place(s) to hold ({}), {unheld} for places not held",
                held_names.len(),
                w.kinds.join(", ")
            );
        }
        Ok(())
    }

    /// Drop the host mission's own placements, keeping this bake's appends.
    /// Runs AFTER the placement passes so their donors still existed.
    fn clears(&mut self, clear: &Clear, script: Option<(&Path, &str)>) -> Result<()> {
        let added = self.added.clone();
        let mut wipe = |name: &str| -> Result<()> {
            let keep = added.get(name).copied().unwrap_or(0);
            let op = if keep > 0 {
                Op::KeepLast { keep }
            } else {
                Op::Truncate { keep: 0 }
            };
            let (out, r) = blockedit::resize(&self.file, name, &[op])?;
            self.file = out;
            println!("  clear   {name}: {} -> {} element(s)", r.before, r.after);
            Ok(())
        };
        if clear.vehicles {
            wipe("vehicles")?;
        }
        if clear.weapons {
            wipe("weapons")?;
        }
        if clear.equipment {
            wipe("equipment")?;
        }
        if clear.bipeds {
            wipe("bipeds")?;
        }
        if clear.squads {
            wipe("squads")?;
        }
        for name in &clear.blocks {
            wipe(name)?;
        }
        drop(wipe);
        if clear.scripts {
            self.stub_scripts(script)?;
        }
        Ok(())
    }
}

/// A scenario-only update must not silently switch to the current game's
/// shader references or lighting. Keep each original wrapper with its bulk
/// data, and register its own imports in the rebuilt container.
fn original_bsp_part(
    source: &ue_iostore::Container,
    name: &str,
    expected: Option<&[u8]>,
    oodle: &[PathBuf],
) -> Result<blam_pack::NewPackage> {
    let id = ue_iostore::city::package_id(name);
    let read = |kind| -> Result<Vec<u8>> {
        let chunk = source
            .chunks
            .iter()
            .find(|c| c.chunk_id == id && c.chunk_type == kind)
            .with_context(|| format!("--reuse-bsp-from: missing {name} chunk {kind}"))?;
        Ok(ue_iostore::read_chunk(source, chunk, None, oodle)?)
    };
    let uasset = read(1)?;
    let ubulk = read(2)?;
    let package = ue_asset::zen::Package::parse(&uasset)
        .map_err(|e| anyhow::anyhow!("original BSP package {name}: {e}"))?;
    if package.name != name {
        bail!("--reuse-bsp-from: expected {name}, found {}", package.name);
    }
    if expected.is_some_and(|payload| payload != ubulk) {
        bail!("--reuse-bsp-from: the supplied BSP differs from {name}");
    }
    let (uasset_meta, ubulk_meta) =
        blam_pack::newtag::donor_chunk_meta(source, id).map_err(|e| anyhow::anyhow!(e))?;
    Ok(blam_pack::NewPackage {
        package_name: package.name,
        uasset,
        ubulk,
        imported_package_ids: package
            .imported_package_names
            .iter()
            .map(|n| ue_iostore::city::package_id(n))
            .collect(),
        uasset_meta,
        ubulk_meta,
    })
}

fn bake(a: BakeArgs) -> Result<()> {
    let mut level = load_level(&a.file)?;
    for note in validate_level(&level)? {
        println!("note: {note}");
    }
    if (!level.blam.forge_packs.is_empty() || !level.blam.forge_objects.is_empty()) && a.standalone.is_none() {
        bail!("Forge pack palettes require --standalone so their package preloads are registered");
    }
    let map = palette_map()?;
    let scen = level.canvas.scenario.to_uppercase();
    let level_dir = a.file.parent().unwrap_or(Path::new("."));

    let idx = index::build(&a.src.paks)?;
    let by_group = idx.by_group();
    let entries = by_group.get("scenario").context("no scenario tags")?;
    let want = format!("{}-scenario", scen.to_lowercase());
    let entry = entries
        .iter()
        .find(|e| e.path.to_lowercase().contains(&want))
        .copied()
        .with_context(|| format!("no scenario tag for {scen}"))?;

    let original = idx.read(entry, None, &a.src.oodle_roots())?;
    println!("{}", entry.path);
    println!("  source   {} bytes", original.len());
    // A wave's transport fills: one wave squad per troop seat its tag has.
    if let Some(w) = level.blam.bots.as_mut().and_then(|b| b.waves.as_mut()) {
        if let Some(t) = &w.transport {
            let seats = transport_troop_seats(&idx, &a.src.oodle_roots(), t)?;
            println!("  bots    {seats} wave squad(s) per place: the troop seats of {}", t.vehicle);
            w.squads = seats;
        }
    }

    let mut baker = Baker {
        file: original.clone(),
        origin: level.canvas.origin,
        next_unique: UNIQUE_ID_BASE,
        added: Default::default(),
        bot_starts: Vec::new(),
        bot_areas: Vec::new(),
        bot_objectives: Vec::new(),
        object_index: Default::default(),
        group_index: Default::default(),
    };

    // Placements first — their donors are cloned from the shipped blocks —
    // then the clears, which keep only what this bake appended. Clears never
    // touch player starts or the structure blocks.
    baker.object_names(&level.blam.object_names, &level.blam.clear)?;
    baker.device_groups(&level.blam.device_groups, &level.blam.clear)?;
    baker.player_starts(&level.blam.player_starts)?;
    if let Some(kit) = level.starting_equipment.iter().find(|k| k.profile) {
        baker.starting_profile(kit, &palette_map()?.weapons)?;
    }
    baker.player_representations(&level.blam.player_representations)?;
    baker.cutscene_flags(&level.blam.cutscene_flags)?;
    baker.trigger_volumes(&level.blam.trigger_volumes)?;
    baker.typed(
        "vehicles",
        "vehicle palette",
        &level.blam.vehicles,
        &map.vehicles,
    )?;
    baker.typed(
        "weapons",
        "weapon palette",
        &level.blam.weapons,
        &map.weapons,
    )?;
    baker.typed(
        "equipment",
        "equipment palette",
        &level.blam.equipment,
        &map.equipment,
    )?;
    baker.objects(&level.blam.objects)?;
    let bots = match &level.blam.bots {
        Some(b) => {
            let places = bot_objectives(&level.blam.objects, &b.objectives)?.len();
            Some(baker.bots_clone(b, &level.blam.player_starts, &level.blam.clear, places)?)
        }
        None => None,
    };
    let points_bsp = if level.blam.single_bsp.is_some() {
        0
    } else {
        level.blam.active_bsps.first().copied().unwrap_or(0)
    };
    baker.point_sets(&level.blam.point_sets, points_bsp)?;
    let script = match &level.blam.script {
        Some(rel) => {
            if !level.blam.clear.scripts {
                bail!("blam.script needs clear.scripts: the script is compiled beside the startup script that clear writes");
            }
            let path = a.file.parent().unwrap_or(Path::new(".")).join(rel);
            let mut text = std::fs::read_to_string(&path)
                .with_context(|| format!("reading blam.script {}", path.display()))?;
            if let Some(b) = &level.blam.bots {
                // Every labelled place to hold (the wave squads' names); the
                // bots' own pass, which keeps only those it can hold, runs later.
                let places: Vec<String> =
                    bot_objectives(&level.blam.objects, &b.objectives)?.into_iter().map(|o| o.name).collect();
                let extra = a.extra_paks.as_ref().map(index::build).transpose()?;
                let indices: Vec<&index::Index> = std::iter::once(&idx).chain(extra.as_ref()).collect();
                text.push_str(&wave_vitality_scripts(&indices, &a.src.oodle_roots(), b, &places)?);
            }
            Some((path, text))
        }
        None => {
            if level.blam.bots.as_ref().and_then(|b| b.waves.as_ref()).is_some_and(|w| w.vitality.is_some()) {
                bail!("bots.waves.vitality needs blam.script: its scripts are compiled with the level's own");
            }
            None
        }
    };
    baker.clears(&level.blam.clear, script.as_ref().map(|(p, t)| (p.as_path(), t.as_str())))?;
    if level.blam.map_variant {
        // Equipment too: grenades, the overshield and camouflage are created
        // only through the map variant as well (they never appeared on Blood
        // Gulch while the palette listed vehicles and weapons alone). Every
        // kind the palette map knows is listed, placed or not, so Forge can
        // place the whole arsenal, except those `FORGE_WHERE_PLACED` keeps
        // to the maps that place them.
        let mut palettes = Vec::new();
        for (category, items, table, group) in [
            ("weapons", &level.blam.weapons, &map.weapons, "weap"),
            ("vehicles", &level.blam.vehicles, &map.vehicles, "vehi"),
            ("equipment", &level.blam.equipment, &map.equipment, "eqip"),
        ] {
            let tags = typed_map_variant_tags(items, table, group);
            palettes.push((category, tags.into_iter().collect()));
        }
        let mut tags: BTreeMap<(String, String), usize> = BTreeMap::new();
        for o in &level.blam.objects {
            // A tag listed in a map variant palette is not created from its
            // placement (sim 0x5ef0cc), which would lose the level's devices.
            if matches!(o.group.as_str(), "machines" | "controls") {
                continue;
            }
            if level.blam.forge_packs.iter().flat_map(|p| &p.blocks).any(|b| b.tag == o.tag)
                || level.blam.forge_objects.iter().any(|u| u.tag == o.tag && u.group == o.group) {
                continue; // retain the declared palette order even when pieces are preplaced
            }
            let group = if o.group == "scenery" { "scen" } else { "bloc" };
            *tags
                .entry((format!("{group}:{}", o.tag), String::new()))
                .or_default() += 1;
        }
        palettes.push(("scenery", tags.into_iter().collect()));
        // The building blocks, placed or not (docs/forge_blocks.md).
        let blocks: Vec<((String, String), usize)> = map
            .blocks
            .iter()
            .filter(|(kind, _)| kind.as_str() != "comment")
            .map(|(_, tag)| ((tag.clone(), String::new()), 0))
            .collect();
        palettes.push(("blocks", blocks));
        // Keep every custom reference in one extra palette: the engine has
        // only four bits for the palette number. Author order is deliberate.
        let custom: Vec<_> = level.blam.forge_packs.iter().flat_map(|pack| {
            pack.blocks.iter().map(|block| ((format!("bloc:{}", block.tag), String::new()),
                level.blam.objects.iter().filter(|o| o.tag == block.tag && o.group == "crates").count()))
        }).collect();
        palettes.push(("forge packs", custom));
        let utilities = level.blam.forge_objects.iter().map(|object| {
            ((format!("{}:{}", object.fourcc(), object.tag), String::new()),
                level.blam.objects.iter().filter(|o| o.tag == object.tag && o.group == object.group).count())
        }).collect();
        palettes.push(("utilities", utilities));
        let mut kinds: BTreeMap<String, String> = [&map.weapons, &map.vehicles, &map.equipment]
            .into_iter()
            .flat_map(|t| t.iter().map(|(k, p)| (p.clone(), k.clone())))
            .collect();
        for (kind, tag) in &map.blocks {
            if let Some((_, path)) = tag.split_once(':') {
                kinds.insert(path.to_string(), kind.clone());
            }
        }
        let limits = map.forge.merged(level.blam.forge.as_ref());
        baker.map_variant_palettes(&palettes, &limits, &kinds)?;
    }
    if !level.blam.active_bsps.is_empty() {
        baker.active_bsps(&level.blam.active_bsps)?;
    }
    for (path, value) in &level.blam.set {
        apply_set(&mut baker.file, path, value)
            .with_context(|| format!("blam.set {path:?} = {value:?}"))?;
        println!("  set     {path} = {value}");
    }
    if !level.blam.player_representations.is_empty() {
        baker.override_globals()?;
    }
    for wb in &level.blam.world_bounds {
        for (axis, name) in ["x", "y", "z"].iter().enumerate() {
            apply_set(
                &mut baker.file,
                &format!("structure bsps[{}].world bounds {name}", wb.bsp),
                &format!("({}, {})", wb.min[axis], wb.max[axis]),
            )?;
        }
        println!(
            "  bounds  structure bsps[{}] -> ({:.2}, {:.2}, {:.2}) .. ({:.2}, {:.2}, {:.2}) wu",
            wb.bsp, wb.min[0], wb.min[1], wb.min[2], wb.max[0], wb.max[1], wb.max[2]
        );
    }

    // Structure BSPs of the standalone map's own: each `--bsp` clones the
    // referenced BSP tag and its lighting-info tag under the codename's
    // folder — the BSP with the given body, the lighting info as shipped —
    // and repoints the scenario's references. The clones are the shipped
    // wrappers with the codename swapped into the package path (same-length
    // surgery, like the scenario's own), which is what the simulation derives
    // the tag path from; a wrapper rebuilt from scratch for this group loads
    // but the map never starts. Ordinary new tags resolve by name the moment
    // a reference names them, so the scenario package needs no import.
    let mut extra_packages: Vec<blam_pack::NewPackage> = Vec::new();
    // The level's BSP, by its canvas index, and the pathfinding generated
    // for it once its payload is in hand.
    let level_bsp = level.blam.single_bsp.or_else(|| level.blam.active_bsps.first().copied());
    let mut ground: Option<Ground> = None;
    if !a.bsps.is_empty() {
        let code = a
            .standalone
            .as_deref()
            .context("--bsp needs --standalone: a canvas override keeps the canvas BSPs")?
            .to_uppercase();
        let oodle = a.src.oodle_roots();
        let old_seg = format!("\\{}\\", scen.to_lowercase());
        let new_seg = format!("\\{}\\", code.to_lowercase());
        ensure_same_len(&old_seg, &new_seg)?;
        let previous = a.reuse_bsp_from.as_ref().map(ue_iostore::load_container).transpose()?;
        for spec in &a.bsps {
            let (index, payload) = spec
                .split_once('=')
                .with_context(|| format!("--bsp takes INDEX=PAYLOAD, got {spec:?}"))?;
            let index: usize = index
                .parse()
                .with_context(|| format!("--bsp index {index:?}"))?;
            let mut new_body = std::fs::read(payload)
                .with_context(|| format!("cannot read BSP payload {payload}"))?;
            // A converted map's collision is there twice, as the shell and as
            // a copy behind an instance, at one height, and which one a query
            // meets is down to rounding: an AI that met the copy was on no
            // sector (docs/re/ai_in_multiplayer.md "The flag rooms"). Lowered
            // a hair, the copy is never the nearer.
            use blam_sbsp::pathfinding::{lower_shell_copies, COPY_DROP};
            if previous.is_none() {
                match lower_shell_copies(&mut new_body, COPY_DROP) {
                    Ok(0) => {}
                    Ok(n) => println!("  bsp {index}: {n} copy of the shell lowered {COPY_DROP} wu"),
                    Err(e) => println!("  bsp {index}: no copy of the shell looked for ({e})"),
                }
            }
            if let Some(cfg) = level.blam.pathfinding.as_ref().filter(|_| Some(index) == level_bsp) {
                let g = generate_ground(cfg, &new_body, level_dir)?;
                if cfg.instances == PathfindingInstances::Ground {
                    // The simulation reads an instance's sectors only when
                    // its policy is not none.
                    let chosen: Vec<usize> = g.refs.keys().copied().collect();
                    let set = blam_sbsp::navmesh::set_instance_policy(
                        &mut new_body,
                        &chosen,
                        blam_sbsp::navmesh::POLICY_STATIC,
                    )
                    .map_err(|e| anyhow::anyhow!("pathfinding: {e}"))?;
                    println!(
                        "  bsp {index}: {} of {} instance(s) carry walkable ground; {set} set to a static pathfinding policy",
                        chosen.len(),
                        g.instances.len()
                    );
                }
                ground = Some(g);
            }
            // (field, group directory, four-CC, replacement body)
            let parts: [(String, &str, &str, Option<&[u8]>); 2] = [
                (
                    format!("structure bsps[{index}].structure bsp"),
                    "scenario_structure_bsp",
                    "sbsp",
                    Some(&new_body),
                ),
                (
                    format!("structure bsps[{index}].structure lighting_info"),
                    "scenario_structure_lighting_info",
                    "stli",
                    None,
                ),
            ];
            for (field, group, cc, body) in parts {
                let current = {
                    let tag = TagFile::parse(&baker.file, Some(baker.file.len()))?;
                    let l = tag.layout()?;
                    let block = tag.read_data(&l)?;
                    reference_path(&l, &baker.file, &block, &field)?
                };
                let new_path = current.replace(&old_seg, &new_seg);
                if new_path == current {
                    bail!("{field} = {current:?} does not carry the canvas codename to replace");
                }
                let leaf = current.rsplit('\\').next().unwrap_or(&current).to_string();
                let want = format!("/{}/_generated_/{leaf}-{group}", scen.to_lowercase());
                let entries = by_group
                    .get(group)
                    .with_context(|| format!("no {group} tags"))?;
                let donor_entry = entries
                    .iter()
                    .find(|e| e.path.to_ascii_lowercase().contains(&want))
                    .copied()
                    .with_context(|| format!("no shipped {group} tag package for {current}"))?;
                let source = &idx.containers[donor_entry.container];
                let uasset_chunk = source
                    .chunks
                    .iter()
                    .find(|c| c.chunk_id == donor_entry.chunk.chunk_id && c.chunk_type == 1)
                    .context("the tag has no package chunk beside its payload")?;
                let donor_uasset = ue_iostore::read_chunk(source, uasset_chunk, None, &oodle)?;
                let donor_pkg = ue_asset::zen::Package::parse(&donor_uasset)
                    .map_err(|e| anyhow::anyhow!("{group} donor package: {e}"))?;
                let old_pkg = donor_pkg.name.clone();
                let new_pkg = old_pkg.replace(
                    &format!("/{}/", scen.to_uppercase()),
                    &format!("/{}/", code),
                );
                ensure_same_len(&old_pkg, &new_pkg)?;
                apply_set(&mut baker.file, &field, &format!("{cc}:{new_path}"))?;
                if let Some(previous) = &previous {
                    extra_packages.push(original_bsp_part(previous, &new_pkg, body, &oodle)?);
                    println!("  {cc}     [{index}] retained {new_pkg}");
                    continue;
                }
                let donor_body = idx.read(donor_entry, None, &oodle)?;
                let body: Vec<u8> = body
                    .map(<[u8]>::to_vec)
                    .unwrap_or_else(|| donor_body.clone());
                let (uasset_meta, ubulk_meta) =
                    blam_pack::newtag::donor_chunk_meta(source, donor_entry.chunk.chunk_id)
                        .map_err(|e| anyhow::anyhow!(e))?;
                let uasset = crate::rename::clone_tag_uasset(
                    &donor_uasset,
                    &[(old_pkg.clone(), new_pkg.clone())],
                    donor_body.len(),
                    body.len(),
                )?;
                let imported: Vec<u64> = donor_pkg
                    .imported_package_names
                    .iter()
                    .map(|n| ue_iostore::city::package_id(n))
                    .collect();
                println!(
                    "  {cc}     [{index}] {current}\n        -> {new_path} ({} bytes)",
                    body.len()
                );
                extra_packages.push(blam_pack::NewPackage {
                    package_name: new_pkg,
                    uasset,
                    ubulk: body,
                    imported_package_ids: imported,
                    uasset_meta,
                    ubulk_meta,
                });
            }
        }
    }

    if let Some(keep) = level.blam.single_bsp {
        baker.single_bsp(keep)?;
    }
    if let Some(cfg) = &level.blam.pathfinding {
        let canvas_bsp = level_bsp.context("pathfinding: name the level's BSP with single_bsp or active_bsps")?;
        let bsp = if level.blam.single_bsp.is_some() { 0 } else { canvas_bsp };
        let mut imported_pf: Option<blam_sbsp::pathfinding::Pathfinding> = None;
        if let Some(rel_pf) = &cfg.original_pathfinding {
            let pf_path = if rel_pf.is_absolute() {
                rel_pf.clone()
            } else {
                level_dir.join(rel_pf)
            };
            if pf_path.exists() {
                let raw = std::fs::read(&pf_path)
                    .with_context(|| format!("cannot read original pathfinding {}", pf_path.display()))?;
                let orig: blam_sbsp::pathfinding::ImportedPathfinding = serde_json::from_slice(&raw)
                    .with_context(|| format!("invalid ImportedPathfinding JSON in {}", pf_path.display()))?;
                let payload = a
                    .bsps
                    .iter()
                    .filter_map(|s| s.split_once('='))
                    .find(|(i, _)| i.parse::<usize>().ok() == Some(canvas_bsp))
                    .map(|(_, p)| std::path::PathBuf::from(p))
                    .or_else(|| a.pathfinding_bsp.clone());
                if let Some(p) = payload {
                    let sbsp = std::fs::read(&p)
                        .with_context(|| format!("cannot read BSP payload {}", p.display()))?;
                    let shell = blam_sbsp::pathfinding::shell_collision(&sbsp)
                        .map_err(|e| anyhow::anyhow!("pathfinding: {e}"))?;
                    let (pf, used_orig) = blam_sbsp::pathfinding::build_or_import_pathfinding(&shell, Some(&orig))
                        .map_err(|e| anyhow::anyhow!("pathfinding: {e}"))?;
                    if used_orig {
                        imported_pf = Some(pf);
                    }
                }
            }
        }
        if let Some(pf) = imported_pf {
            baker.shell_pathfinding(bsp, &pf)?;
        } else {
            if ground.is_none() {
                // A level on a canvas BSP as it ships: nothing to change in the
                // BSP, so only instances that are static already.
                if cfg.instances == PathfindingInstances::Ground {
                    bail!("pathfinding: instances \"ground\" changes the BSP, so it needs --bsp {canvas_bsp}=<payload>");
                }
                let payload = a
                    .pathfinding_bsp
                    .as_ref()
                    .with_context(|| format!("pathfinding: --bsp {canvas_bsp}=<payload> or --pathfinding-bsp <payload> is needed"))?;
                let sbsp = std::fs::read(payload).with_context(|| format!("cannot read BSP payload {}", payload.display()))?;
                ground = Some(generate_ground(cfg, &sbsp, level_dir)?);
            }
            baker.instance_pathfinding(bsp, ground.as_ref().expect("generated"))?;
        }
    }
    if let (Some(b), Some(ix)) = (&level.blam.bots, &bots) {
        // The bots walk the BSP the level plays on: its `--bsp` payload.
        let canvas_bsp = level
            .blam
            .single_bsp
            .or_else(|| level.blam.active_bsps.first().copied())
            .context("bots: name the level's BSP with single_bsp or active_bsps")?;
        let payload = a
            .bsps
            .iter()
            .filter_map(|s| s.split_once('='))
            .find(|(i, _)| i.parse::<usize>().ok() == Some(canvas_bsp))
            .map(|(_, p)| p)
            .with_context(|| format!("bots: --bsp {canvas_bsp}=<payload> is needed to generate pathfinding"))?;
        let sbsp = std::fs::read(payload).with_context(|| format!("cannot read BSP payload {payload}"))?;
        let bsp = if level.blam.single_bsp.is_some() { 0 } else { canvas_bsp };
        let objectives = bot_objectives(&level.blam.objects, &b.objectives)?;
        baker.bots_finish(b, ix, bsp, &sbsp, ground.as_ref(), &objectives)?;
    }

    // The map's own Unreal world, when one is given: the bare level renamed
    // under the codename (a world with no cells refers to itself by nothing
    // but its name) and added beside the scenario. The registration row then
    // points its `UnrealLevel` at it instead of the canvas mission's world.
    let mut world_object: Option<String> = a.world_object.clone();
    if world_object.is_some() && a.standalone.is_none() {
        bail!("--world-object needs --standalone");
    }
    if let Some(world_file) = &a.world {
        let code = a
            .standalone
            .as_deref()
            .context("--world needs --standalone: a canvas override keeps the canvas world")?
            .to_uppercase();
        let data = std::fs::read(world_file)
            .with_context(|| format!("cannot read world {}", world_file.display()))?;
        let mut zp = ue_asset::package::ZenPackage::parse(&data)
            .map_err(|e| anyhow::anyhow!("world package: {e}"))?;
        let old_pkg = zp.name();
        // A world named for a mission sits at `/<X>/<X>`: the canvas
        // mission's (a shipped donor) or an earlier map's (a bare world taken
        // back out of a standalone bake). Either renames to the codename.
        let (parent, leaf) = old_pkg.rsplit_once('/').unwrap_or(("", ""));
        let own = parent.rsplit('/').next().unwrap_or("");
        if leaf.is_empty() || !own.eq_ignore_ascii_case(leaf) {
            bail!("world {old_pkg} is not at a mission's /<X>/<X> path (canvas /{scen}/{scen})");
        }
        let new_pkg = format!("{}/{code}/{code}", &parent[..parent.len() - own.len() - 1]);
        ensure_same_len(&old_pkg, &new_pkg)?;
        if new_pkg != old_pkg {
            for line in zp
                .rename_world(&new_pkg)
                .map_err(|e| anyhow::anyhow!("world rename: {e}"))?
            {
                println!("  world    {line}");
            }
        } else {
            println!("  world    {old_pkg} already carries the codename");
        }
        for line in blam_world_settings(&mut zp, &idx.containers, &a.src.oodle_roots())? {
            println!("  world    {line}");
        }
        // Each with its FName number folded back in: a package named
        // `SM_Foo_6` is stored as `SM_Foo` and 7, and hashing the bare name
        // pointed the world's imports of a baked tree's 147 numbered pieces
        // at `SM_Foo` (they drew nothing, 2026-10-18).
        let imported: Vec<u64> = zp
            .imported_package_names
            .names
            .iter()
            .enumerate()
            .map(|(i, n)| {
                let number = zp.imported_package_name_numbers.get(i).copied().unwrap_or(0);
                ue_iostore::city::package_id(&ue_asset::tagwrap::fname_join(n, number))
            })
            .collect();
        // A shipped world's bulk data (its textures) rides a `.ubulk` beside
        // the `.umap`; the bare MapKit world has none.
        let ubulk_file = world_file.with_extension("ubulk");
        let ubulk = if ubulk_file.is_file() {
            let b = std::fs::read(&ubulk_file)?;
            println!(
                "  world    bulk data {} ({} bytes)",
                ubulk_file.display(),
                b.len()
            );
            b
        } else {
            Vec::new()
        };
        extra_packages.push(blam_pack::NewPackage {
            package_name: new_pkg.clone(),
            uasset: zp.write(),
            ubulk,
            imported_package_ids: imported,
            uasset_meta: Vec::new(),
            ubulk_meta: Vec::new(),
        });
        world_object = Some(format!("{new_pkg}.{code}"));
    }

    let mut preload_targets = Vec::new();
    if let Some(set) = &level.blam.named_locations {
        let package = match &a.standalone {
            Some(code) => locations::bake(set, code, baker.origin, &mut baker.file, &idx, &a.src.oodle_roots())?,
            None => None,
        };
        let route = if let Some(package) = package {
            preload_targets.push(package.package_name.clone());
            extra_packages.push(package);
            "scenario + location name globals"
        } else {
            "map-local HUD labels"
        };
        println!("  places   {} polygons, {} territories ({route})", set.volumes.len(), set.territories.len());
    }
    let bot_starts = std::mem::take(&mut baker.bot_starts);
    let bot_areas = std::mem::take(&mut baker.bot_areas);
    let bot_objectives = std::mem::take(&mut baker.bot_objectives);
    let file = baker.file;

    // The same exactness gate `pack` applies before anything leaves the tool.
    let tag = TagFile::parse(&file, Some(file.len()))?;
    let l = tag.layout()?;
    let block = tag.read_data(&l)?;
    let payload = tag.data().context("baked tag has no bdat section")?;
    if block.consumed != payload.size as usize {
        bail!("the baked tag no longer walks exactly");
    }
    println!(
        "  payload  {} -> {} bytes, walks exactly",
        original.len(),
        file.len()
    );
    if let Some(p) = &a.write_tag {
        std::fs::write(p, &file).with_context(|| format!("writing {}", p.display()))?;
        println!("  tag      wrote {}", p.display());
    }

    let source = &idx.containers[entry.container];
    let (built, name) = if let Some(code) = &a.standalone {
        let code = code.to_uppercase();
        if code.len() != 3 || !code.chars().all(|c| c.is_ascii_alphanumeric()) {
            bail!("--standalone takes exactly three [A-Z0-9] characters, got {code:?}");
        }
        // The donor package: the canvas scenario's own .uasset, renamed.
        let toc = ue_iostore::toc::Toc::read(&source.utoc_path)
            .map_err(|e| anyhow::anyhow!("{}: {e}", source.utoc_path.display()))?;
        let uasset_chunk = source
            .chunks
            .iter()
            .find(|c| c.chunk_id == entry.chunk.chunk_id && c.chunk_type == 1)
            .context("the scenario has no package chunk beside its payload")?;
        let donor_uasset =
            ue_iostore::read_chunk(source, uasset_chunk, None, &a.src.oodle_roots())?;
        let meta_of = |kind: u8| -> Vec<u8> {
            toc.chunk_ids
                .iter()
                .position(|c| c.id == entry.chunk.chunk_id && c.kind == kind)
                .and_then(|slot| toc.meta(slot))
                .map(<[u8]>::to_vec)
                .unwrap_or_default()
        };

        let donor = ue_asset::zen::Package::parse(&donor_uasset)
            .map_err(|e| anyhow::anyhow!("donor package: {e}"))?;
        let old_pkg = donor.name.clone(); // "/Game/Tags/.../B40-scenario"
        let old_leaf = old_pkg
            .rsplit('/')
            .next()
            .context("donor package name has no leaf")?
            .to_string();
        let new_leaf = format!("{code}-scenario");
        ensure_same_len(&old_leaf, &new_leaf)?;
        // The campaign flow derives the scenario tag's package path from the
        // data-table row name — `.../Solo/<NAME>/_Generated_/<NAME>-scenario`
        // — so the new package must sit in a folder named after the codename,
        // not in the donor's. The folder segment is the donor's own codename
        // (same length), so the rename stays same-length surgery.
        let old_code = old_leaf.trim_end_matches("-scenario").to_string();
        let old_dir = old_pkg.rsplit_once('/').map(|(d, _)| d).unwrap_or("");
        let new_dir = old_dir.replace(&format!("/{old_code}/"), &format!("/{code}/"));
        let new_pkg = format!("{new_dir}/{new_leaf}");
        ensure_same_len(&old_pkg, &new_pkg)?;
        let mut uasset = crate::rename::clone_tag_uasset(
            &donor_uasset,
            &[
                (old_leaf.clone(), new_leaf.clone()),
                (old_pkg.clone(), new_pkg.clone()),
            ],
            original.len(),
            file.len(),
        )?;
        if !level.blam.forge_packs.is_empty() || !level.blam.forge_objects.is_empty() {
            let resolve = crate::newtag::body_ref_resolver(&idx, &a.src.oodle_roots())?;
            let mut targets = forge_preload_targets(&level.blam.forge_packs, &resolve)?;
            for object in &level.blam.forge_objects {
                targets.push(resolve(object.fourcc(), &object.tag).with_context(|| format!(
                    "Forge utility {} is unavailable; include its runtime containers in the bake input Paks", object.tag
                ))?);
            }
            println!("  forge    {} custom and utility package preloads", targets.len());
            preload_targets.extend(targets);
        }
        if !preload_targets.is_empty() {
            uasset = append_scenario_preloads(&uasset, &preload_targets, crate::embedded_usmap()?)?;
        }
        // The container store and wrapper must agree on these indices. Keep
        // FName numbers: hashing the stored base alone addresses another asset.
        let package = ue_asset::package::ZenPackage::parse(&uasset)?;
        let imported: Vec<u64> = package.imported_package_names.names.iter()
            .zip(&package.imported_package_name_numbers)
            .map(|(base, number)| ue_iostore::city::package_id(&ue_asset::tagwrap::fname_join(base, *number)))
            .collect();
        println!(
            "  package  {old_pkg}\n        -> {new_pkg}\n  imports  {} package(s)",
            imported.len()
        );

        let container_name = format!("pakchunk997-MJOLNIRMAP-{code}");
        let mut packages = vec![blam_pack::NewPackage {
            package_name: new_pkg,
            uasset,
            ubulk: file.clone(),
            imported_package_ids: imported,
            uasset_meta: meta_of(1),
            ubulk_meta: meta_of(2),
        }];
        packages.append(&mut extra_packages);
        let built =
            blam_pack::build_addition(source, &a.src.oodle_roots(), &container_name, &packages)
                .map_err(|e| anyhow::anyhow!(e))?;
        (built, format!("{container_name}_P"))
    } else {
        let built = blam_pack::build_override(
            source,
            &a.src.oodle_roots(),
            &[blam_pack::ChunkEdit {
                label: entry.path.clone(),
                chunk: entry.chunk,
                original_len: original.len(),
                patched: file.clone(),
            }],
        )
        .map_err(|e| anyhow::anyhow!(e))?;
        (built, format!("pakchunk998-MJOLNIRLEVEL-{}_P", level.name))
    };
    let out_dir = if a.install_test {
        a.src.paks.clone()
    } else {
        a.out_dir.clone()
    };
    std::fs::create_dir_all(&out_dir)?;
    let utoc = out_dir.join(format!("{name}.utoc"));
    let ucas = out_dir.join(format!("{name}.ucas"));
    // Write to temp names and rename into place: a running game keeps the
    // mounted .ucas locked, and a direct write leaves a mismatched pair the
    // verifier then rejects. The rename either fully lands or fully fails.
    let stage = |target: &Path, bytes: &[u8]| -> Result<()> {
        let tmp = target.with_extension("mjolnir-tmp");
        std::fs::write(&tmp, bytes)?;
        std::fs::rename(&tmp, target).with_context(|| {
            format!(
                "installing {} — if the game is running, quit it first",
                target.display()
            )
        })
    };
    stage(&utoc, &built.utoc)?;
    stage(&ucas, &built.ucas)?;
    blam_pack::verify_written(&utoc, &a.src.oodle_roots(), &built.expect)
        .map_err(|e| anyhow::anyhow!(e))?;
    println!("  wrote    {} ({} bytes)", utoc.display(), built.utoc.len());
    println!("  wrote    {} ({} bytes)", ucas.display(), built.ucas.len());

    // A standalone codename also has to be registered: a cooked
    // `DT_Scenarios` row and a `ScenarioList` handle, which is what the
    // simulation's map registry is built from at boot
    // (`blam_pack::scenario`). The scenario package alone launches nothing.
    let mut undo = format!("the three {name}.* files");
    let mut registration = None;
    if let Some(code) = &a.standalone {
        let code = code.to_uppercase();
        let reg = blam_pack::scenario::Registration {
            code: code.clone(),
            from: scen.to_uppercase(),
            title: level.title.clone(),
            description: level.description.clone(),
            world: world_object.clone(),
        };
        // The record also goes beside the bake's output: `mjolnir map pack`
        // ships it in the map's pack, and the launcher registers the map from
        // it (docs/map_distribution.md).
        if !a.install_test {
            let record = out_dir.join(format!("{code}.registration.json"));
            std::fs::write(&record, serde_json::to_vec_pretty(&reg)?)?;
            println!("  wrote    {}", record.display());
        }
        if !a.pack_only {
            registration = Some(reg);
        }
    }
    if let Some(reg) = registration {
        let code = &reg.code;
        let oodle = a.src.oodle_roots();
        let usmap = crate::mesh::usmap()?;
        let scripts = crate::mesh::script_objects(&idx.containers, &oodle)?;
        // Every installed map shares one registration container (the table
        // and the campaign asset are single shipped packages), so the
        // container is built from this map plus every map recorded beside the
        // loader: neither an install nor a bake copied in by hand unregisters
        // another map. Only an install records this one.
        let mut regs = vec![reg.clone()];
        if let Some(dir) = loader_registry_dir(&a.src.paks).filter(|d| a.install_test || d.is_dir())
        {
            if a.install_test {
                std::fs::create_dir_all(&dir)?;
                std::fs::write(
                    dir.join(format!("{code}.json")),
                    serde_json::to_vec_pretty(&reg)?,
                )?;
            }
            let mut files: Vec<PathBuf> = std::fs::read_dir(&dir)?
                .filter_map(|e| e.ok().map(|e| e.path()))
                .filter(|p| p.extension().map(|x| x == "json").unwrap_or(false))
                .collect();
            files.sort();
            for f in files {
                let r: blam_pack::scenario::Registration =
                    serde_json::from_slice(&std::fs::read(&f)?)
                        .with_context(|| format!("registration record {}", f.display()))?;
                if r.code != reg.code {
                    regs.push(r);
                }
            }
            regs.sort_by(|x, y| x.code.cmp(&y.code));
            println!(
                "  register {} map(s) recorded in {}: {}",
                regs.len(),
                dir.display(),
                regs.iter()
                    .map(|r| r.code.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            );
            // Per-map registration containers from older bakes would
            // shadow the shared one.
            for e in std::fs::read_dir(&out_dir)?.filter_map(|e| e.ok()) {
                let n = e.file_name().to_string_lossy().to_string();
                if n.starts_with("pakchunk996-MJOLNIRREG-") {
                    std::fs::remove_file(e.path())?;
                    println!(
                        "  removed  {n} (superseded by {})",
                        blam_pack::scenario::CONTAINER
                    );
                }
            }
        }
        let (built, reg_name, log) =
            blam_pack::scenario::register(&idx.containers, &oodle, &usmap, &scripts, &regs)
                .map_err(|e| anyhow::anyhow!(e))?;
        for line in &log {
            println!("  register {line}");
        }
        let utoc = out_dir.join(format!("{reg_name}.utoc"));
        let ucas = out_dir.join(format!("{reg_name}.ucas"));
        stage(&utoc, &built.utoc)?;
        stage(&ucas, &built.ucas)?;
        blam_pack::verify_written(&utoc, &oodle, &built.expect).map_err(|e| anyhow::anyhow!(e))?;
        println!("  wrote    {} ({} bytes)", utoc.display(), built.utoc.len());
        println!("  wrote    {} ({} bytes)", ucas.display(), built.ucas.len());
        if a.install_test {
            let pak = out_dir.join(format!("{reg_name}.pak"));
            std::fs::write(&pak, ue_iostore::pak::stub_for(&reg_name))?;
            println!("  wrote    {} (stub)", pak.display());
        }
        undo = format!("the three {name}.* and three {reg_name}.* files");
    }

    // The loader keys a standalone map's decor by its codename, a canvas
    // override's by the canvas scenario; the bots' starts go by the same key.
    let file_key = a
        .standalone
        .as_ref()
        .map(|c| c.to_uppercase())
        .unwrap_or_else(|| scen.to_string());
    let write_bots = |dir: &Path| -> Result<()> {
        let path = dir.join(format!("{file_key}.bots.json"));
        let mut record = bots_record(&bot_starts, &bot_areas);
        if !bot_objectives.is_empty() {
            // Not under a name the HUD already reads: it takes the first
            // "starts", "areas" and "tasks" in the file.
            let tenth = |v: f64| (v * 10.0).round() / 10.0;
            record["holds"] = serde_json::Value::Array(
                bot_objectives
                    .iter()
                    .map(|(name, area, pos, radius)| serde_json::json!({ "name": name, "area": area, "pos": pos.map(tenth), "radius": tenth(*radius) }))
                    .collect(),
            );
        }
        std::fs::write(&path, serde_json::to_vec_pretty(&record)?)?;
        println!(
            "  wrote    {} ({} bot start(s), {} area(s))",
            path.display(),
            bot_starts.len(),
            bot_areas.len()
        );
        Ok(())
    };
    if !a.install_test && !bot_starts.is_empty() {
        // `mjolnir map pack` ships it as `map/bots.json`.
        write_bots(&out_dir)?;
    }

    if a.install_test {
        // A .utoc/.ucas pair never mounts without a .pak sibling
        // (docs/iostore_packaging.md).
        let pak = out_dir.join(format!("{name}.pak"));
        std::fs::write(&pak, ue_iostore::pak::stub_for(&name))?;
        println!("  wrote    {} (stub)", pak.display());

        if let Some(loader_levels) = loader_levels_dir(&a.src.paks) {
            std::fs::create_dir_all(&loader_levels)?;
            let dest = loader_levels.join(format!("{file_key}.level.json"));
            std::fs::copy(&a.file, &dest)?;
            println!("  wrote    {} (decor for the loader)", dest.display());
            // MJOLNIRHud reads a test install's bots file here: the launcher
            // prunes what no installed release ships from MJOLNIRMaps.
            if !bot_starts.is_empty() {
                write_bots(&loader_levels)?;
            }
            if a.standalone.is_some() {
                write_maps_index(&a.src.paks)?;
            }
        } else {
            println!("  note: UE4SS Mods directory not found; decor file not installed");
        }
        println!(
            "
  Launch {file_key} through the game's own menu (mjolnir_mission does"
        );
        println!("  not cold-start the simulation on current builds).");
        println!("  To undo: delete {undo}.");
    } else if a.pack_only {
        println!("\n  Ready for map pack. The launcher registers this map on install.");
    } else {
        println!("\n  Install: copy both files plus a stub .pak sibling into the game's");
        println!("  Paks folder, or re-run with --install-test.");
    }
    Ok(())
}

/// Every package in the containers by `/Game/...` name: the container and
/// chunk of its `.uasset`/`.umap`, and of its `.ubulk` when it has one. A
/// later container (an override) replaces an earlier one's entry.
/// Container and chunk index of a package's `.uasset`/`.umap`, and of its
/// `.ubulk` when it has one.
type PackageSlot = (usize, usize, Option<(usize, usize)>);

struct PackageIndex {
    entries: std::collections::HashMap<String, PackageSlot>,
}

impl PackageIndex {
    fn build(containers: &[ue_iostore::Container]) -> PackageIndex {
        let mut entries: std::collections::HashMap<String, PackageSlot> =
            std::collections::HashMap::new();
        for (ci, c) in containers.iter().enumerate() {
            for (rel, chunk_index) in &c.files {
                let full = c.full_path(rel);
                if full.ends_with(".uptnl") {
                    continue;
                }
                let Some(name) = ue_asset::level::package_name_of(&full) else {
                    continue;
                };
                let is_bulk = full.ends_with(".ubulk");
                let entry = entries.entry(name.to_ascii_lowercase()).or_insert((
                    usize::MAX,
                    usize::MAX,
                    None,
                ));
                if is_bulk {
                    entry.2 = Some((ci, *chunk_index));
                } else {
                    entry.0 = ci;
                    entry.1 = *chunk_index;
                }
            }
        }
        entries.retain(|_, e| e.0 != usize::MAX);
        PackageIndex { entries }
    }

    fn get(&self, name: &str) -> Option<&PackageSlot> {
        self.entries.get(&name.to_ascii_lowercase())
    }
}

fn export(a: ExportArgs) -> Result<()> {
    use ue_asset::level::{mission_cells, ExportOptions, Exporter};

    let containers = ue_iostore::load_all(&a.src.paks)?;
    let oodle = a.src.oodle_roots();
    let index = PackageIndex::build(&containers);
    let usmap = crate::mesh::usmap()?;
    let scripts = crate::mesh::script_objects(&containers, &oodle)?;
    let read = |ci: usize, chunk: usize| -> Option<Vec<u8>> {
        ue_iostore::read_chunk(&containers[ci], &containers[ci].chunks[chunk], None, &oodle).ok()
    };
    let load_package = |name: &str| -> Option<Vec<u8>> {
        let (ci, chunk, _) = index.get(name)?;
        read(*ci, *chunk)
    };
    let load_bulk = |name: &str| -> Option<Vec<u8>> {
        let (_, _, bulk) = index.get(name)?;
        let (ci, chunk) = (*bulk)?;
        read(ci, chunk)
    };
    let mut exporter = Exporter::new(
        &usmap,
        &scripts,
        &load_package,
        &load_bulk,
        ExportOptions {
            nanite: a.nanite,
            include_hlod: a.hlod,
        },
    );

    let mut cells = mission_cells(index.entries.keys().map(|k| k.as_str()), &a.mission);
    if let Some(want) = &a.cell {
        let want = want.to_ascii_lowercase();
        cells.retain(|k| k.contains(&want));
    }
    if let Some(limit) = a.limit {
        cells.truncate(limit);
    }
    if cells.is_empty() {
        bail!("no level package for mission {:?}", a.mission);
    }
    std::fs::create_dir_all(&a.out)?;

    let mut manifest_cells: Vec<serde_json::Value> = Vec::new();
    let mut total_placements = 0usize;
    let mut total_instanced = 0usize;
    let mut total_skips: BTreeMap<String, usize> = BTreeMap::new();
    let mut files = 0usize;
    for key in &cells {
        let cell = match exporter.export_cell(key, !a.dry_run) {
            Ok(c) => c,
            Err(e) => {
                eprintln!("{e}");
                continue;
            }
        };
        total_placements += cell.placements;
        total_instanced += cell.instanced;
        for (k, v) in &cell.skips {
            *total_skips.entry(k.clone()).or_default() += v;
        }
        let skips: Vec<String> = cell.skips.iter().map(|(k, v)| format!("{v} {k}")).collect();
        println!(
            "{}: {} actors, {} placements ({} instanced) of {} meshes{}",
            cell.id,
            cell.actors,
            cell.placements,
            cell.instanced,
            cell.meshes,
            if skips.is_empty() {
                String::new()
            } else {
                format!("; skipped {}", skips.join(", "))
            }
        );
        let mut entry = serde_json::json!({
            "package": cell.package,
            "actors": cell.actors,
            "placements": cell.placements,
            "instanced": cell.instanced,
            "meshes": cell.meshes,
            "skips": cell.skips,
        });
        if !cell.missing.is_empty() {
            let list: Vec<String> = cell
                .missing
                .iter()
                .take(5)
                .map(|(k, v)| format!("{k} ×{v}"))
                .collect();
            println!(
                "  {} mesh(es) not readable, placements dropped: {}",
                cell.missing.len(),
                list.join(", ")
            );
            entry["missing_meshes"] = serde_json::json!(cell.missing);
        }
        if let Some(glb) = &cell.glb {
            let path = a.out.join(format!("{}.glb", cell.id));
            std::fs::write(&path, glb).with_context(|| format!("writing {}", path.display()))?;
            entry["file"] = serde_json::json!(path.file_name().unwrap().to_string_lossy());
            entry["bytes"] = serde_json::json!(glb.len());
            files += 1;
        }
        manifest_cells.push(entry);
    }
    let manifest = serde_json::json!({
        "mission": a.mission,
        "nanite": a.nanite,
        "hlod": a.hlod,
        "cells": manifest_cells,
        "totals": {
            "cells": cells.len(),
            "placements": total_placements,
            "instanced": total_instanced,
            "files": files,
            "skips": total_skips,
        },
    });
    if !a.dry_run {
        std::fs::write(
            a.out.join("manifest.json"),
            serde_json::to_string_pretty(&manifest)?,
        )?;
    }
    let skips: Vec<String> = total_skips
        .iter()
        .map(|(k, v)| format!("{v} {k}"))
        .collect();
    println!(
        "{} cells, {total_placements} placements ({total_instanced} instanced), {files} file(s){}",
        cells.len(),
        if skips.is_empty() {
            String::new()
        } else {
            format!("; skipped {}", skips.join(", "))
        }
    );
    Ok(())
}

fn ensure_same_len(old: &str, new: &str) -> Result<()> {
    anyhow::ensure!(
        old.len() == new.len(),
        "codename length mismatch: {old:?} vs {new:?}"
    );
    Ok(())
}

/// `<paks>/../../Binaries/Win64/ue4ss/Mods/MJOLNIRLevelLoader/levels`, if the
/// UE4SS mods tree exists.
/// Make the world's settings a `BlamWorldSettings`, as every shipped level's
/// are. The game creates some world subsystems only for a Blam world: on the
/// bare MapKit world (plain `WorldSettings`) `HaloMaterialResponseWorldSubsystem`
/// and `BlamMapGlueOuterSubsystem` never existed, and with them went bullet
/// impacts, tracers and surface-dependent footsteps (2026-10-01, compared
/// with B40's world). The export keeps its properties: unversioned slots
/// number a class's own properties first, so each moves up by the
/// subclass's count.
fn blam_world_settings(
    zp: &mut ue_asset::package::ZenPackage,
    containers: &[ue_iostore::Container],
    oodle: &[PathBuf],
) -> Result<Vec<String>> {
    use ue_asset::package::script_import_index;
    let plain = script_import_index("/Script/Engine.WorldSettings");
    let plain_cdo = script_import_index("/Script/Engine.Default__WorldSettings");
    let blam = script_import_index("/Script/BlamEngine.BlamWorldSettings");
    let blam_cdo = script_import_index("/Script/BlamEngine.Default__BlamWorldSettings");
    if zp.export_map.iter().any(|e| e.class == blam) {
        return Ok(vec!["settings are already BlamWorldSettings".into()]);
    }
    let Some(i) = zp.export_map.iter().position(|e| e.class == plain) else {
        return Ok(vec![
            "no WorldSettings export; settings left as they are".into()
        ]);
    };
    let usmap = crate::mesh::usmap()?;
    let scripts = crate::mesh::script_objects(containers, oodle)?;
    let mut edit =
        ue_asset::edit::open_export(zp, &usmap, &scripts, i).map_err(|e| anyhow::anyhow!(e))?;
    let shift = usmap.total_slots("BlamWorldSettings") - usmap.total_slots("WorldSettings");
    for (slot, _) in edit.block.values.iter_mut() {
        *slot += shift;
    }
    edit.class = "BlamWorldSettings".into();
    // The subsystems' gate (the glue engine subsystem's slot 93, CU4
    // +0x7b93a50) requires a BlamWorldSettings whose DefaultScenario path is
    // set; a shipped level points it at its BlamScenario actor. Ours names
    // one in the persistent level by the same convention.
    let world_pkg = zp.name();
    let world_leaf = world_pkg.rsplit('/').next().unwrap_or_default().to_string();
    let package = zp.names.intern(&world_pkg);
    let asset = zp.names.intern(&world_leaf);
    let default_scenario = slot_named(&usmap, "BlamWorldSettings", "DefaultScenario")?;
    edit.block.set(
        default_scenario,
        ue_asset::props::Val::SoftObject {
            package: ue_asset::props::Name {
                index: package,
                number: 0,
            },
            asset: ue_asset::props::Name {
                index: asset,
                number: 0,
            },
            sub: "PersistentLevel.BlamScenario".into(),
        },
    );
    let e = &mut zp.export_map[i];
    e.class = blam;
    if e.template == plain_cdo {
        e.template = blam_cdo;
    }
    for imp in zp.import_map.iter_mut() {
        if *imp == plain {
            *imp = blam;
        } else if *imp == plain_cdo {
            *imp = blam_cdo;
        }
    }
    ue_asset::edit::write_export(zp, &usmap, &edit).map_err(|e| anyhow::anyhow!(e))?;
    Ok(vec![format!(
        "settings export {i} is now BlamWorldSettings ({} propert(ies) moved {shift} slot(s))",
        edit.block.values.len()
    )])
}

fn register(a: RegisterArgs) -> Result<()> {
    let layout = blam_pack::maps::Layout::for_paks(&a.src.paks);
    let usmap = crate::mesh::usmap()?;
    let done = blam_pack::maps::rebuild(&layout, &a.src.oodle_roots(), &usmap)
        .map_err(|e| anyhow::anyhow!(e))?;
    for line in &done.log {
        println!("  {line}");
    }
    println!(
        "{} map(s) registered{}",
        done.maps.len(),
        if done.maps.is_empty() {
            String::new()
        } else {
            format!(": {}", done.maps.join(", "))
        }
    );
    Ok(())
}

/// The multiplayer menu's list of installed maps (MJOLNIRLobby reads it,
/// since Lua cannot list a directory): every registered map's code, title,
/// description and game types, the level file's `modes` or else its
/// `variant`. Written beside the loader's `levels` directory as `maps.json`.
fn write_maps_index(paks: &Path) -> Result<()> {
    let (Some(registry), Some(levels)) = (loader_registry_dir(paks), loader_levels_dir(paks))
    else {
        return Ok(());
    };
    if !registry.is_dir() {
        return Ok(());
    }
    let mut files: Vec<PathBuf> = std::fs::read_dir(&registry)?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().map(|x| x == "json").unwrap_or(false))
        .collect();
    files.sort();
    let mut maps = Vec::new();
    for f in files {
        let reg: blam_pack::scenario::Registration = serde_json::from_slice(&std::fs::read(&f)?)
            .with_context(|| format!("registration record {}", f.display()))?;
        let level: Option<serde_json::Value> =
            std::fs::read(levels.join(format!("{}.level.json", reg.code)))
                .ok()
                .and_then(|b| serde_json::from_slice(&b).ok());
        let modes = level
            .as_ref()
            .and_then(|l| l.get("modes").cloned())
            .or_else(|| {
                level
                    .as_ref()
                    .and_then(|l| l.get("variant"))
                    .map(|v| serde_json::json!([v]))
            })
            .unwrap_or_else(|| serde_json::json!(["slayer"]));
        let mut entry = serde_json::json!({
            "code": reg.code,
            "title": reg.title,
            "description": reg.description,
            "modes": modes,
        });
        if let Some(game) = level.as_ref().and_then(|l| l.get("game")).and_then(|g| g.as_str()) {
            entry["game"] = serde_json::json!(game);
        }
        maps.push(entry);
    }
    let dest = levels.with_file_name("maps.json");
    std::fs::write(&dest, serde_json::to_vec_pretty(&maps)?)?;
    println!(
        "  wrote    {} ({} map(s) for the multiplayer menu)",
        dest.display(),
        maps.len()
    );
    Ok(())
}

/// Where installed maps record their registrations (one JSON file each).
fn loader_registry_dir(paks: &Path) -> Option<PathBuf> {
    loader_levels_dir(paks).map(|l| l.with_file_name("registry"))
}

fn loader_levels_dir(paks: &Path) -> Option<PathBuf> {
    let meteorite = paks.parent()?.parent()?;
    let mods = meteorite
        .join("Binaries")
        .join("Win64")
        .join("ue4ss")
        .join("Mods");
    if mods.is_dir() {
        Some(mods.join("MJOLNIRLevelLoader").join("levels"))
    } else {
        None
    }
}

/// A property's unversioned slot in `class` (its own properties first, then
/// each super's), by name.
fn slot_named(usmap: &ue_asset::Usmap, class: &str, want: &str) -> Result<u16> {
    let total = usmap.total_slots(class);
    let mut slot = 0u16;
    while slot < total {
        if let Some((_, prop)) = usmap.resolve(class, slot) {
            if prop.name == want {
                return Ok(slot);
            }
            slot += prop.array_dim.max(1) as u16;
        } else {
            slot += 1;
        }
    }
    bail!("{class} has no property {want}")
}

fn forge_preload_targets(
    packs: &[ForgePackRef],
    resolve: impl Fn(&str, &str) -> Option<String>,
) -> Result<Vec<String>> {
    packs.iter().flat_map(|pack| &pack.blocks).map(|block| {
        resolve("bloc", &block.tag).with_context(|| format!(
            "Forge crate {} is unavailable; include the pack's cooked containers in the bake input Paks", block.tag
        ))
    }).collect()
}

/// Keep the proven scenario wrapper, including donor flags/native data, while
/// adding map assets to its loader preloads and dependency bundle. Rebuilding
/// scenario wrappers from scratch has not been proven to launch a map.
fn append_scenario_preloads(data: &[u8], targets: &[String], usmap: &ue_asset::Usmap) -> Result<Vec<u8>> {
    use ue_asset::{package::{name_hash, ZenPackage, NAME_HASH_VERSION}, props::Val, tagwrap};
    let mut pkg = ZenPackage::parse(data)?;
    if pkg.export_map.len() != 1 || pkg.dependency_bundle_headers.len() != 1 {
        bail!("scenario preload relink needs a single-export tag wrapper");
    }
    let header = pkg.dependency_bundle_headers[0];
    if header.first_entry_index != 0 || header.counts.iter().map(|n| *n as usize).sum::<usize>() != pkg.dependency_bundle_entries.len() {
        bail!("invalid scenario dependency bundle");
    }
    let schema = tagwrap::schema_class(usmap, "scenario");
    let slot = slot_named(usmap, &schema, "CookedAssetsReferencedByTag")?;
    let mut block = ue_asset::props::decode_tag_body(usmap, &schema, &pkg.export_data)?;
    let mut refs = match block.get(slot) {
        Some(Val::Array(refs)) => refs.clone(),
        None => Vec::new(),
        _ => bail!("scenario cooked preloads are not an array"),
    };
    let mut dependencies = Vec::new();
    for path in targets {
        let target = tagwrap::ImportTarget::asset(path);
        let existing = (0..pkg.import_map.len()).find(|i| {
            tagwrap::resolve_import(&pkg, -(*i as i32) - 1).as_ref() == Some(&target)
        });
        let index = if let Some(i) = existing { -(i as i32) - 1 } else {
            let (base, number) = tagwrap::fname_split(path);
            let package_index = pkg.imported_package_names.names.iter().enumerate().find(|(i, n)| {
                n.as_str() == base && pkg.imported_package_name_numbers.get(*i) == Some(&number)
            }).map(|(i, _)| i).unwrap_or_else(|| {
                let i = pkg.imported_package_names.names.len();
                pkg.imported_package_names.names.push(base.into());
                pkg.imported_package_names.hashes.push(name_hash(base));
                pkg.imported_package_names.hash_version = NAME_HASH_VERSION;
                pkg.imported_package_name_numbers.push(number);
                pkg.import_map.push(u64::MAX); // package's Null import slot
                i
            });
            let hash_index = pkg.imported_public_export_hashes.len();
            pkg.imported_public_export_hashes.push(target.object_hash);
            pkg.import_map.push((2u64 << 62) | ((package_index as u64) << 32) | hash_index as u64);
            -(pkg.import_map.len() as i32)
        };
        if !refs.iter().any(|value| matches!(value, Val::Object(i) if *i == index)) {
            refs.push(Val::Object(index));
        }
        if !pkg.dependency_bundle_entries.contains(&index) && !dependencies.contains(&index) {
            dependencies.push(index);
        }
    }
    block.set(slot, Val::Array(refs));
    pkg.set_export_data(ue_asset::props::encode_tag_body(usmap, &schema, &block)?)?;
    // Match cooked tag wrappers' create-before-serialize group; preserve any
    // existing serialize-before-serialize entries after the insertion.
    let insert = header.counts[..3].iter().map(|n| *n as usize).sum::<usize>();
    pkg.dependency_bundle_headers[0].counts[2] += dependencies.len() as u32;
    pkg.dependency_bundle_entries.splice(insert..insert, dependencies);
    // CookedHeaderSize describes the legacy header, not this Zen header. Its
    // import-name data is unavailable and tag loads do not consult the field
    // (docs/iostore_packaging.md); retain it instead of inventing a Zen delta.
    let out = pkg.write();
    let reread = ZenPackage::parse(&out)?;
    let read = tagwrap::read(&reread, usmap)?;
    for path in targets {
        let target = tagwrap::ImportTarget::asset(path);
        if !read.spec.cooked_refs.contains(&target) || !read.dependencies.contains(&target) {
            bail!("scenario preload readback lost {path}");
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    #[test]
    fn pack_only_requires_a_standalone_bake_and_cannot_install() {
        use clap::Args;
        let parse = |options: &[&str]| {
            super::BakeArgs::augment_args(clap::Command::new("bake"))
                .try_get_matches_from(
                    ["bake", "map.json", "--paks", "Paks", "--pack-only"]
                        .iter()
                        .chain(options)
                        .copied(),
                )
        };
        assert!(parse(&["--standalone", "MAP"]).is_ok());
        assert!(parse(&[]).is_err());
        assert!(parse(&["--standalone", "MAP", "--install-test"]).is_err());
        assert!(parse(&["--standalone", "MAP", "--reuse-bsp-from", "map.utoc"]).is_err());
        assert!(parse(&["--standalone", "MAP", "--bsp", "8=map.sbsp", "--reuse-bsp-from", "map.utoc"]).is_ok());
    }

    /// A baked water state of the first format, written and read back.
    #[test]
    fn a_baked_water_state_says_how_deep_a_point_is() {
        use exr::prelude::*;
        let dir = std::env::temp_dir().join(format!("mjolnir-water-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // 4 x 2 texels of 100 cm about the origin; the left half is water
        // 150 cm deep with its surface at 300 cm (capture -200 + height 500).
        let wet = |x: usize| x < 2;
        write_rgba_file(dir.join("height.exr"), 4, 2, |x, _| (if wet(x) { 500f32 } else { 0.0 }, 0f32, 0f32, 1f32)).unwrap();
        write_rgba_file(dir.join("velocity.exr"), 4, 2, |x, _| (0f32, 0f32, if wet(x) { 150f32 } else { 0.0 }, 0f32)).unwrap();
        std::fs::write(
            dir.join("state.json"),
            r#"{"height": "flux_state/height.exr", "velocity": "flux_state/velocity.exr", "centre": [0, 0, 1000], "res": [4, 2], "cell": 100.0, "height_cm": 500.0, "capture": -200.0}"#,
        )
        .unwrap();
        let water = super::Water::load(&super::PathfindingWater { states: vec!["state.json".into()], max_depth: 0.5 }, &dir).unwrap();
        std::fs::remove_dir_all(&dir).ok();
        // (-150 cm, 50 cm) in Unreal is (-0.49, -0.16) wu, y the other way.
        let depth = water.depth([-150.0 / 304.8, -50.0 / 304.8, 150.0 / 304.8]).expect("wet");
        assert!((depth - 150.0 / 304.8).abs() < 1e-4, "{depth}");
        assert!(water.depth([150.0 / 304.8, -50.0 / 304.8, 0.0]).is_none(), "the right half is dry");
        assert!(water.depth([50.0, 0.0, 0.0]).is_none(), "outside the state is dry");
        assert!(water.off_bed([-0.4, 0.1, 0.0]).is_none(), "no ground in this format");
    }

    /// Reads a real state when MJOLNIR_FLUX_STATE names its state.json.
    #[test]
    fn a_shipped_water_state_loads() {
        let Some(path) = std::env::var_os("MJOLNIR_FLUX_STATE") else { return };
        let path = std::path::PathBuf::from(path);
        let cfg = super::PathfindingWater { states: vec![path.file_name().unwrap().to_string_lossy().into_owned()], max_depth: 0.5 };
        let water = super::Water::load(&cfg, path.parent().unwrap()).unwrap();
        let s = &water.states[0];
        let wet: Vec<f32> = s.surface.iter().copied().filter(|z| !z.is_nan()).collect();
        let (lo, hi) = wet.iter().fold((f32::MAX, f32::MIN), |(lo, hi), &z| (lo.min(z), hi.max(z)));
        println!("{} of {} texels wet; surface {lo:.0} to {hi:.0} cm; ground {}", wet.len(), s.surface.len(), s.bed.is_some());
        assert!(!wet.is_empty());
    }

    use super::*;

    #[test]
    fn warfare_metadata_is_typed_and_unknown_fields_still_fail() {
        let document = serde_json::json!({
            "schema_version": 1, "name": "pwr",
            "canvas": { "scenario": "B30", "origin": [0, 0, 0] },
            "warfare": {"protocol": 20568, "layout_revision": 2}
        });
        let level: LevelFile = serde_json::from_value(document.clone()).unwrap();
        validate_level(&level).unwrap();
        let metadata = level.warfare.unwrap();
        assert_eq!(metadata.protocol, 20568);
        assert_eq!(metadata.layout_revision, 2);
        let mut unknown = document.clone();
        unknown["warfares"] = serde_json::json!({});
        assert!(serde_json::from_value::<LevelFile>(unknown).is_err());
        let mut unknown = document.clone();
        unknown["warfare"]["layout_revison"] = serde_json::json!(2);
        assert!(serde_json::from_value::<LevelFile>(unknown).is_err());
        for field in ["protocol", "layout_revision"] {
            for invalid in [serde_json::json!(0), serde_json::json!(32768)] {
                let mut bad = document.clone();
                bad["warfare"][field] = invalid;
                let level: LevelFile = serde_json::from_value(bad).unwrap();
                assert!(validate_level(&level).is_err());
            }
            for invalid in [serde_json::json!(-1), serde_json::json!(1.5), serde_json::json!("2")] {
                let mut bad = document.clone();
                bad["warfare"][field] = invalid;
                assert!(serde_json::from_value::<LevelFile>(bad).is_err());
            }
        }
    }

    #[test]
    fn custom_script_transports_are_not_automatic_map_variant_objects() {
        let custom = r"objects\mjolnir\warfare\pelican\pwr_pelican";
        let items: Vec<TypedPlacement> = serde_json::from_value(serde_json::json!([
            {"type":"pelican", "tag":custom, "name":"pwr_pelican_red", "placed":false, "pos":[0,0,15000]},
            {"type":"pelican", "tag":custom, "name":"pwr_pelican_blue", "placed":false, "pos":[1000,0,15000]},
            {"type":"warthog", "pos":[0,0,0]},
            {"type":"warthog", "pos":[1000,0,0], "set":{"permutation data.variant name":"rocket"}}
        ])).unwrap();
        let table = BTreeMap::from([
            ("pelican".into(), r"objects\vehicles\human\pelican\pelican".into()),
            ("warthog".into(), r"objects\vehicles\human\warthog\warthog".into()),
        ]);
        let tags = typed_map_variant_tags(&items, &table, "vehi");
        assert!(!tags.keys().any(|(tag, _)| tag.contains("pwr_pelican")),
            "map-variant copies ignore scenario not-automatically and duplicate script carriers");
        assert_eq!(tags[&(r"vehi:objects\vehicles\human\warthog\warthog".into(), String::new())], 1);
        assert_eq!(tags[&(r"vehi:objects\vehicles\human\warthog\warthog".into(), "rocket".into())], 1);
        assert_eq!(items[0].name.as_deref(), Some("pwr_pelican_red"));
        assert_eq!(items[1].tag.as_deref(), Some(custom));
    }

    #[test]
    fn converted_spawn_sets_are_accepted_without_relaxing_unknown_field_checks() {
        let mut document = serde_json::json!({
            "schema_version": 1, "name": "spawn families",
            "canvas": { "scenario": "b30", "origin": [0, 0, 0] },
            "spawn_sets": [{"label": "spawn_set_0", "families": ["king", "slayer"]}]
        });
        let level: LevelFile = serde_json::from_value(document.clone()).unwrap();
        assert_eq!(level.spawn_sets.unwrap(), document["spawn_sets"]);
        document["spawn_setss"] = serde_json::json!([]);
        assert!(serde_json::from_value::<LevelFile>(document).is_err());
    }

    #[test]
    fn converted_random_items_are_accepted() {
        let document = serde_json::json!({
            "schema_version": 1, "name": "random items",
            "canvas": { "scenario": "b30", "origin": [0, 0, 0] },
            "random_items": [{"slot": 0, "order": 1, "label": "random_item", "families": ["slayer"], "respawn_seconds": 60, "limited": true,
                "items": [{"type": "overshield", "section": "equipment", "object_type": 21, "weight": 1, "tag_weight": 50.0},
                          {"type": "active_camouflage", "section": "equipment", "object_type": 22, "weight": 1, "tag_weight": 50.0}]}]
        });
        let level: LevelFile = serde_json::from_value(document.clone()).unwrap();
        assert_eq!(level.random_items.unwrap(), document["random_items"]);
    }

    #[test]
    fn starting_kits_are_typed_and_checked() {
        let kit = |weapons: serde_json::Value, profile: bool| {
            serde_json::json!({
                "families": ["slayer"], "weapons": weapons, "frag_grenades": 2, "plasma_grenades": 0,
                "profile": profile,
                "traits": {"primary_weapon": 254, "secondary_weapon": 254, "grenades": 1}
            })
        };
        let document = |kits: serde_json::Value| {
            serde_json::json!({
                "schema_version": 1, "name": "kits",
                "canvas": { "scenario": "b40", "origin": [0, 0, 0] },
                "starting_equipment": kits
            })
        };
        let level: LevelFile =
            serde_json::from_value(document(serde_json::json!([kit(serde_json::json!(["battle_rifle", "smg"]), true)])))
                .unwrap();
        assert_eq!(level.starting_equipment[0].weapons, ["battle_rifle", "smg"]);
        assert_eq!(level.starting_equipment[0].traits["primary_weapon"], 254);
        validate_level(&level).unwrap();
        // CE's generic kit is the loader's: any shape passes the bake.
        let mut with_generic = document(serde_json::json!([]));
        with_generic["generic_equipment"] = serde_json::json!({"weapons": ["assault_rifle", "magnum"]});
        assert!(serde_json::from_value::<LevelFile>(with_generic).unwrap().generic_equipment.is_some());
        // A level without kits has none, and bakes as before.
        let none: LevelFile = serde_json::from_value(document(serde_json::json!([]))).unwrap();
        assert!(none.starting_equipment.is_empty());
        let refused = |kits: serde_json::Value| {
            let level: LevelFile = serde_json::from_value(document(kits)).unwrap();
            validate_level(&level).unwrap_err().to_string()
        };
        assert!(refused(serde_json::json!([kit(serde_json::json!(["smg"]), true), kit(serde_json::json!(["smg"]), true)]))
            .contains("more than one"));
        assert!(refused(serde_json::json!([kit(serde_json::json!(["smg", "magnum", "shotgun"]), false)]))
            .contains("at most two"));
        assert!(refused(serde_json::json!([kit(serde_json::json!(["bfg"]), false)])).contains("unknown weapon type"));
        // An unknown field in a kit still fails.
        let mut odd = kit(serde_json::json!(["smg"]), false);
        odd["ammo"] = serde_json::json!(1);
        assert!(serde_json::from_value::<LevelFile>(document(serde_json::json!([odd]))).is_err());
    }

    #[test]
    fn utility_palette_refs_reject_aliases_traversal_duplicates_and_unpinned_packs() {
        let sender = ForgeObjectRef { group: "scenery".into(), tag: "objects\\multi\\teleporters\\teleporter_sender".into() };
        validate_forge_objects(std::slice::from_ref(&sender)).unwrap();
        assert_eq!(sender.fourcc(), "scen");
        let crate_ref = ForgeObjectRef { group: "crates".into(), tag: "objects\\props\\crate-test".into() };
        validate_forge_objects(std::slice::from_ref(&crate_ref)).unwrap();
        assert_eq!(crate_ref.fourcc(), "bloc");
        for (group, tag) in [
            ("machines", sender.tag.as_str()), ("scen", sender.tag.as_str()),
            ("scenery", "objects\\..\\teleporter"), ("scenery", "objects\\multi\\"),
            ("scenery", "objects\\multi\\\\teleporter"), ("scenery", "objects/multi/teleporter"),
            ("scenery", "Objects\\multi\\teleporter"), ("scenery", "objects\\multi\\Teleporter"),
            ("crates", "objects\\mjolnir\\forge\\foundry\\light_pylon"),
        ] {
            let bad = ForgeObjectRef { group: group.into(), tag: tag.into() };
            assert!(validate_forge_objects(&[bad]).is_err(), "{group}:{tag}");
        }
        assert!(validate_forge_objects(&[sender.clone(), sender]).is_err());
        let many: Vec<_> = (0..65).map(|i| ForgeObjectRef {
            group: "scenery".into(), tag: format!("objects\\utility\\marker_{i}"),
        }).collect();
        validate_forge_objects(&many[..64]).unwrap();
        assert!(validate_forge_objects(&many).unwrap_err().to_string().contains("64 utility"));
        let long = ForgeObjectRef { group: "scenery".into(), tag: format!("objects\\{}", "x".repeat(216)) };
        assert!(validate_forge_objects(&[long]).is_err());
        assert!(serde_json::from_value::<ForgeObjectRef>(serde_json::json!({
            "group":"scenery", "tag":"objects\\multi\\marker", "script":"ignored?"
        })).is_err());
    }

    #[test]
    fn utility_palettes_need_map_variants_and_kill_floor_is_finite_runtime_centimetres() {
        let mut level: LevelFile = serde_json::from_value(serde_json::json!({
            "schema_version":1, "name":"forge_test", "canvas":{"scenario":"A30", "origin":[0,0,0]},
            "kill_floor":-600,
            "blam":{"map_variant":true,"forge_objects":[{
                "group":"scenery","tag":"objects\\multi\\teleporters\\teleporter_sender"
            }]}
        })).unwrap();
        validate_level(&level).unwrap();
        assert_eq!(level.kill_floor, Some(-600.0));
        level.blam.map_variant = false;
        assert!(validate_level(&level).unwrap_err().to_string().contains("map_variant=true"));
        level.blam.map_variant = true;
        for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            level.kill_floor = Some(bad);
            assert!(validate_level(&level).unwrap_err().to_string().contains("kill_floor"));
        }
        for floor in [None, Some(0.0), Some(-10000.0), Some(1234.5)] {
            level.kill_floor = floor;
            validate_level(&level).unwrap();
        }
    }

    #[test]
    fn level_file_accepts_kill_volumes_and_soft_ceilings() {
        let level: LevelFile = serde_json::from_value(serde_json::json!({
            "schema_version": 1,
            "name": "swd_test",
            "canvas": {"scenario": "A30", "origin": [0, 0, 0]},
            "kill_volumes": [{
                "name": "kill_pit",
                "pos": [0.0, 0.0, -500.0],
                "forward": [1.0, 0.0, 0.0],
                "left": [0.0, -1.0, 0.0],
                "up": [0.0, 0.0, 1.0],
                "extents": [1000.0, 1000.0, 500.0],
                "is_kill": true,
                "is_safe": false
            }],
            "soft_ceilings": [{
                "name": "upper_cap",
                "kind": "soft_ceiling",
                "planes": [[0.0, 0.0, 1.0, -9144.0]]
            }],
            "flight_limits": {"floor": 0.0, "ceiling": 3352.8, "radius": 12192.0, "center": [0, 0, 0]},
            "cluster_graph": {
                "clusters": [{"index": 0, "bounds_min": [-1000, -1000, -1000], "bounds_max": [1000, 1000, 1000], "reverb_preset": "exterior"}],
                "portals": []
            },
            "skinned_anims": {
                "assets": [{"id": "crate_anim", "skeletal_mesh": "/Game/MJOLNIR/Maps/TST/Anims/SK_Crate.SK_Crate"}]
            },
            "niagara_fx": {
                "emitters": [{"id": "steam_0", "template": "NS_CE_Steam", "position_cm": [0, 0, 100]}]
            },
            "zone_sets": {
                "zone_sets": [{"index": 0, "name": "default", "bsp_mask": 3, "bsp_indices": [0, 1]}],
                "seams": []
            },
            "cinematics": {
                "camera_points": [{"index": 0, "name": "intro_cam", "position": [0, 0, 1], "fov_deg": 78.0}]
            },
            "blam": {
                "map_variant": true,
                "active_bsps": [0, 1],
                "pathfinding": {
                    "instances": "static",
                    "original_pathfinding": "imported_pf.json"
                }
            }
        }))
        .unwrap();
        validate_level(&level).unwrap();
        assert!(level.cluster_graph.is_some());
        assert!(level.skinned_anims.is_some());
        assert!(level.niagara_fx.is_some());
        assert!(level.zone_sets.is_some());
        assert!(level.cinematics.is_some());
        assert_eq!(level.blam.active_bsps, vec![0, 1]);
        assert!(level.blam.single_bsp.is_none());
        assert_eq!(
            level.blam.pathfinding.as_ref().and_then(|p| p.original_pathfinding.as_ref()).map(|p| p.to_str().unwrap()),
            Some("imported_pf.json")
        );
        assert_eq!(level.kill_volumes.as_ref().unwrap().as_array().unwrap().len(), 1);
        assert_eq!(level.soft_ceilings.as_ref().unwrap().as_array().unwrap().len(), 1);
        assert_eq!(level.flight_limits.as_ref().unwrap()["floor"], 0.0);
    }

    #[test]
    fn names_fold_as_the_engine_keeps_them() {
        assert_eq!(fold_name("Gate-Main Control"), "gate_main_control");
    }

    fn scripted(names: &[&str], placed: &[&str]) -> BlamSection {
        BlamSection {
            object_names: names.iter().map(|n| n.to_string()).collect(),
            objects: placed
                .iter()
                .map(|n| ObjectPlacement {
                    tag: "objects\\x".into(), group: "machines".into(), pos: [0.0; 3], rot: [0.0; 3],
                    name: Some(n.to_string()), placed: true, power_group: None, position_group: None,
                    set: Default::default(),
                })
                .collect(),
            ..Default::default()
        }
    }

    #[test]
    fn a_placement_name_must_exist_and_be_claimed_once() {
        assert!(validate_script_names(&scripted(&["gate"], &["gate"])).is_ok());
        assert!(validate_script_names(&scripted(&["gate"], &["door"])).is_err());
        assert!(validate_script_names(&scripted(&["gate"], &["gate", "GATE"])).is_err());
        assert!(validate_script_names(&scripted(&["gate", "Gate"], &[])).is_err());
    }

    #[test]
    fn appended_elements_land_after_the_clear() {
        let mut baker = Baker { file: vec![], origin: [0.0; 3], next_unique: 0,
            added: Default::default(), bot_starts: vec![], bot_areas: vec![], bot_objectives: vec![],
            object_index: Default::default(), group_index: Default::default() };
        let clear = Clear { blocks: vec!["object names".into()], ..Default::default() };
        assert_eq!(baker.final_index("object names", &clear, 405), 0);
        baker.added.insert("object names", 3);
        assert_eq!(baker.final_index("object names", &clear, 408), 3);
        assert_eq!(baker.final_index("device groups", &clear, 7), 7);
    }

    #[test]
    fn palette_limit_counts_utilities_and_packs_before_editing_the_scenario() {
        let entry = (("scen:objects\\multi\\marker".to_string(), String::new()), 0);
        let palettes = vec![("standard", vec![entry.clone(); 32]), ("packs", vec![entry.clone(); 200]),
                            ("utilities", vec![entry; 24])];
        let mut baker = Baker { file: vec![0x42], origin: [0.0;3], next_unique: 0,
            added: Default::default(), bot_starts: vec![], bot_areas: vec![], bot_objectives: vec![],
            object_index: Default::default(), group_index: Default::default() };
        let error = baker.map_variant_palettes(&palettes, &ForgeLimits::default(), &BTreeMap::new()).unwrap_err();
        assert!(error.to_string().contains("256 map variant palette entries"));
        assert_eq!(baker.file, vec![0x42]); // refuse before touching the donor
    }

    #[test]
    fn utility_preloads_are_retained_once_and_include_all_three_teleporter_types() {
        use ue_asset::{package::ZenPackage, tagwrap::{self, ImportTarget, WrapperSpec}};
        let usmap = crate::embedded_usmap().unwrap();
        let sender = "/Game/Tags/objects/multi/teleporters/teleporter_sender-scenery";
        let donor = tagwrap::build(&WrapperSpec {
            group: "scenario".into(), package_path: "/Game/Tags/levels/FCL/FCL-scenario".into(),
            ubulk_len: 64, cooked_refs: vec![ImportTarget::asset(sender)], ..Default::default()
        }, usmap).unwrap();
        let targets = vec![sender.into(), sender.into(),
            "/Game/Tags/objects/multi/teleporters/teleporter_receiver-scenery".into(),
            "/Game/Tags/objects/multi/teleporters/teleporter_2way-scenery".into()];
        let out = append_scenario_preloads(&donor.write(), &targets, usmap).unwrap();
        let package = ZenPackage::parse(&out).unwrap();
        let read = tagwrap::read(&package, usmap).unwrap();
        assert_eq!(read.spec.cooked_refs.len(), 3);
        for target in targets {
            let target = ImportTarget::asset(&target);
            assert_eq!(read.spec.cooked_refs.iter().filter(|r| **r == target).count(), 1);
            assert!(read.dependencies.contains(&target));
        }
    }

    #[test]
    fn forge_preloads_preserve_donor_and_bind_new_package_store_indices() {
        use ue_asset::{package::ZenPackage, tagwrap::{self, ImportTarget, WrapperSpec}};
        let usmap = crate::embedded_usmap().unwrap();
        let old = ImportTarget::asset("/Game/Tags/objects/props/existing-crate");
        let donor = tagwrap::build(&WrapperSpec {
            group: "scenario".into(), package_path: "/Game/Tags/levels/FPK/FPK-scenario".into(),
            ubulk_len: 4321, cooked_refs: vec![old.clone()], ..Default::default()
        }, usmap).unwrap();
        let targets = vec!["/Game/Tags/objects/mjolnir/forge/foundry/floor_2x2-crate".into(),
                           "/Game/Numbered_4".into()];
        let out = append_scenario_preloads(&donor.write(), &targets, usmap).unwrap();
        let pkg = ZenPackage::parse(&out).unwrap();
        let read = tagwrap::read(&pkg, usmap).unwrap();
        assert_eq!(read.spec.cooked_refs.len(), 3);
        assert_eq!(read.spec.cooked_refs[0], old);
        assert_eq!(pkg.bulk, donor.bulk);
        assert_eq!(pkg.package_flags, donor.package_flags);
        assert_eq!(pkg.cooked_header_size, donor.cooked_header_size);
        assert_eq!(pkg.export_map[0].class, donor.export_map[0].class);
        assert_eq!(&pkg.import_map[..donor.import_map.len()], donor.import_map);
        let ids: Vec<_> = pkg.imported_package_names.names.iter().zip(&pkg.imported_package_name_numbers)
            .map(|(base, n)| ue_iostore::city::package_id(&tagwrap::fname_join(base, *n))).collect();
        for target in &targets { assert!(ids.contains(&ue_iostore::city::package_id(target))); }
        assert_eq!(append_scenario_preloads(&out, &targets, usmap).unwrap(), out);
    }

    #[test]
    fn forge_preloads_refuse_missing_crates_instead_of_emitting_dangling_palette() {
        let packs = vec![ForgePackRef { slug: "foundry".into(), version: "0.1.0".into(), blocks: vec![
            ForgeBlockRef { id: "floor_2x2".into(), tag: "objects\\mjolnir\\forge\\foundry\\floor_2x2".into() }
        ] }];
        assert!(forge_preload_targets(&packs, |_, _| None).unwrap_err().to_string().contains("unavailable"));
        let target = "/Game/Tags/objects/mjolnir/forge/foundry/floor_2x2-crate";
        assert_eq!(forge_preload_targets(&packs, |cc, path| {
            assert_eq!(cc, "bloc"); assert_eq!(path, packs[0].blocks[0].tag); Some(target.into())
        }).unwrap(), vec![target]);
    }

    #[test]
    fn forge_pack_refs_pin_exact_versions_and_namespaced_unique_blocks() {
        let valid = ForgePackRef { slug: "foundry".into(), version: "1.0.0-beta.1".into(), blocks: vec![
            ForgeBlockRef { id: "platform_4x4".into(), tag: "objects\\mjolnir\\forge\\foundry\\platform_4x4".into() }
        ] };
        validate_forge_packs(std::slice::from_ref(&valid)).unwrap();
        for slug in ["a", "-foundry", "_foundry", "Foundry", "../foundry"] {
            let mut bad = valid.clone(); bad.slug = slug.into();
            assert!(validate_forge_packs(&[bad]).is_err());
        }
        for version in ["1", "1.0", "01.0.0", "1.0.0-", "^1.0.0", "1.0.0-01", "1.0.0+", "latest"] {
            let mut bad = valid.clone(); bad.version = version.into();
            assert!(validate_forge_packs(&[bad]).is_err(), "{version}");
        }
        assert!(validate_forge_packs(&[valid.clone(), valid.clone()]).is_err());
        let mut bad = valid.clone(); bad.blocks.push(bad.blocks[0].clone());
        assert!(validate_forge_packs(&[bad]).is_err());
        let mut bad = valid.clone(); bad.blocks[0].tag = "objects\\mjolnir\\forge\\another\\platform_4x4".into();
        assert!(validate_forge_packs(&[bad]).is_err());
        let mut bad = valid; bad.blocks.clear();
        assert!(validate_forge_packs(&[bad]).is_err());
        let many: Vec<_> = (0..64).map(|i| ForgePackRef {
            slug: format!("pack-{i}"), version: "1.0.0".into(), blocks: vec![ForgeBlockRef {
                id: "floor".into(), tag: format!("objects\\mjolnir\\forge\\pack-{i}\\floor")
            }]
        }).collect();
        validate_forge_packs(&many[..63]).unwrap();
        assert!(validate_forge_packs(&many).unwrap_err().to_string().contains("63 packs"));
    }

    #[test]
    fn palette_map_blocks_name_object_tags() {
        let map = palette_map().unwrap();
        let blocks: Vec<&String> = map.blocks.iter().filter(|(k, _)| k.as_str() != "comment").map(|(_, v)| v).collect();
        assert!(!blocks.is_empty());
        for tag in blocks {
            let (group, path) = tag.split_once(':').expect("group:path");
            assert!(["scen", "bloc", "mach", "ctrl"].contains(&group), "{tag}");
            assert!(path.starts_with("objects\\"), "{tag}");
        }
    }

    #[test]
    fn forge_limits_default_to_none_and_levels_override_them() {
        let map = palette_map().unwrap();
        assert!(map.forge.budget.is_none() && map.forge.price.is_empty() && map.forge.maximum.is_empty());
        let level: ForgeLimits = serde_json::from_str(
            r#"{ "budget": 500, "price": { "scorpion": 150 }, "maximum": { "scorpion": 2 } }"#,
        )
        .unwrap();
        let limits = map.forge.merged(Some(&level));
        assert_eq!(limits.budget, Some(500.0));
        assert_eq!(limits.price.get("scorpion"), Some(&150));
        assert_eq!(limits.maximum.get("scorpion"), Some(&2));
        assert!(serde_json::from_str::<ForgeLimits>(r#"{ "budgte": 1 }"#).is_err());
    }

    #[test]
    fn every_area_task_names_an_area() {
        // Fewer areas than tasks: each task one area, all areas reached.
        let few: Vec<Vec<usize>> = (0..BOT_AREA_TASKS).map(|k| area_task_members(k, 5)).collect();
        assert!(few.iter().all(|m| m.len() == 1 && m[0] < 5));
        for a in 0..5 {
            assert!(few.iter().any(|m| m[0] == a));
        }
        // More areas than tasks: shared out, each area in exactly one task.
        let many: Vec<Vec<usize>> = (0..BOT_AREA_TASKS).map(|k| area_task_members(k, 25)).collect();
        let mut seen: Vec<usize> = many.concat();
        seen.sort_unstable();
        assert_eq!(seen, (0..25).collect::<Vec<_>>());
        // A single area serves every task.
        assert!((0..BOT_AREA_TASKS).all(|k| area_task_members(k, 1) == vec![0]));
    }

    #[test]
    fn spawns_are_taken_farthest_first() {
        // Two bases of three starts each, listed a base at a time.
        let points = [
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [100.0, 0.0, 0.0],
            [101.0, 0.0, 0.0],
            [100.0, 1.0, 0.0],
        ];
        let order = spread_order(&points);
        assert_eq!(order.len(), points.len());
        // The first two bots stand at different bases.
        assert_eq!(order[0], 0);
        assert!(order[1] >= 3);
        let mut sorted = order.clone();
        sorted.sort_unstable();
        assert_eq!(sorted, (0..points.len()).collect::<Vec<_>>());
        assert!(spread_order(&[]).is_empty());
        assert_eq!(spread_order(&[[5.0, 5.0, 5.0], [5.0, 5.0, 5.0]]), vec![0, 1]);
    }

    #[test]
    fn bots_record_lists_each_squads_start() {
        let r = bots_record(&[[30020.84, 48048.36, 824.44], [12265.3, -24116.8, -30.5]], &[]);
        assert_eq!(r["schema_version"], 1);
        assert_eq!(r["starts"], serde_json::json!([[30020.8, 48048.4, 824.4], [12265.3, -24116.8, -30.5]]));
        assert_eq!(bots_record(&[], &[])["starts"], serde_json::json!([]));
        assert_eq!(r["tasks"], serde_json::json!([]));
    }

    #[test]
    fn bot_objectives_takes_labelled_objects_with_a_boundary() {
        let hill = |order: &str, shape: &str| ObjectPlacement {
            tag: "objects\\multi\\ctf\\flag_stand".into(),
            group: "scenery".into(),
            pos: [100.0, 200.0, 300.0],
            rot: [0.0; 3],
            name: None,
            placed: true,
            power_group: None,
            position_group: None,
            set: [
                ("multiplayer data.megalo label", "koth_hill"),
                ("multiplayer data.spawn order", order),
                ("multiplayer data.boundary shape", shape),
                ("multiplayer data.boundary width or radius", "6.5"),
                ("multiplayer data.boundary box length", "4"),
                ("multiplayer data.boundary positive height", "1.25"),
                ("multiplayer data.boundary negative height", "0.5"),
            ]
            .into_iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect(),
        };
        let mut ball = hill("0", "cylinder");
        ball.set.insert("multiplayer data.megalo label".into(), "oddball_spawn".into());
        let objects = vec![hill("4", "cylinder"), hill("4", "cylinder"), hill("2", "box"), ball, hill("1", "sphere")];
        let held = bot_objectives(&objects, &["koth_hill".to_string()]).unwrap();
        let names: Vec<&str> = held.iter().map(|o| o.name.as_str()).collect();
        assert_eq!(names, ["koth_hill_4", "koth_hill_4_1", "koth_hill_2", "koth_hill_1"]);
        assert_eq!((held[0].radius, held[0].up, held[0].down), (6.5, 1.25, 0.5));
        assert_eq!((held[2].radius, held[2].up, held[2].down), (2.0, 1.25, 0.5));
        assert_eq!((held[3].up, held[3].down), (6.5, 6.5), "a sphere reaches its radius both ways");
        assert!(bot_objectives(&objects, &[]).unwrap().is_empty(), "no labels, nothing held");
    }

    #[test]
    fn bots_record_lists_each_area_and_what_each_task_covers() {
        let r = bots_record(&[], &[[0.0, -100.04, 50.0, 0.0], [50.0, -100.0, 100.0, 0.0]]);
        assert_eq!(r["areas"], serde_json::json!([[0.0, -100.0, 50.0, 0.0], [50.0, -100.0, 100.0, 0.0]]));
        let tasks = r["tasks"].as_array().unwrap();
        assert_eq!(tasks.len(), BOT_AREA_TASKS);
        assert_eq!(tasks[0], serde_json::json!([0]));
        assert_eq!(tasks[1], serde_json::json!([1]));
        assert_eq!(tasks[15], serde_json::json!([1]));
    }

    #[test]
    fn ue5_dual_path_level_fields_deserialize_without_relaxing_unknown_field_checks() {
        let valid = serde_json::json!({
            "schema_version": 1,
            "name": "bloodgulch_ue5",
            "canvas": { "scenario": "C10", "origin": [0.0, 0.0, 0.0] },
            "render_mode": "ue5",
            "lights": [{ "name": "lamp_0", "pos": [0.0, 0.0, 300.0], "colour": [1.0, 0.9, 0.8], "intensity": 1500.0, "radius": 1200.0 }],
            "lumen_cells": { "item": "terrain", "cells": [] },
            "shadow_shell": { "mesh": "/Game/MJOLNIR/Maps/TST/SM_TST_ShadowShell.SM_TST_ShadowShell" }
        });
        let lf: LevelFile = serde_json::from_value(valid).unwrap();
        assert_eq!(lf.render_mode.as_deref(), Some("ue5"));
        assert!(lf.lights.is_some());
        assert!(lf.lumen_cells.is_some());
        assert!(lf.shadow_shell.is_some());

        let with_wave2 = serde_json::json!({
            "schema_version": 1,
            "name": "zanzibar_runtime",
            "canvas": { "scenario": "ZAN", "origin": [0.0, 0.0, 0.0] },
            "trigger_volumes": [{ "index": 0, "name": "kill_sharks", "is_kill": true }],
            "starting_profiles": [{ "name": "default", "primary_weapon": "battle_rifle" }],
            "scenario_scripts": { "startup": [{ "action": "fade_in" }] },
            "ai_encounters": { "encounters": [] }
        });
        let lf2: LevelFile = serde_json::from_value(with_wave2).unwrap();
        assert_eq!(lf2.trigger_volumes.len(), 1);
        assert_eq!(lf2.starting_profiles.len(), 1);
        assert!(lf2.scenario_scripts.is_some());
        assert!(lf2.ai_encounters.is_some());

        let misspelled = serde_json::json!({
            "schema_version": 1,
            "name": "bad",
            "canvas": { "scenario": "C10", "origin": [0.0, 0.0, 0.0] },
            "lumen_cellz": {}
        });
        assert!(serde_json::from_value::<LevelFile>(misspelled).is_err());
    }

    #[test]
    fn level_file_accepts_opaque_ce_devices_field() {
        let valid = serde_json::json!({
            "schema_version": 1,
            "name": "yoyorast_island_v2",
            "canvas": { "scenario": "B30", "origin": [0.0, 0.0, 0.0] },
            "devices": [{
                "name": "gateflag1_machine",
                "class": "BP_ElevatorAB40_C",
                "pos": [-1647.4, 1447.8, -17441.3],
                "decor": ["dev_gateflag1_machine"],
                "shield": false
            }]
        });
        let lf: LevelFile = serde_json::from_value(valid).unwrap();
        assert!(lf.devices.is_some());

        let misspelled = serde_json::json!({
            "schema_version": 1,
            "name": "bad",
            "canvas": { "scenario": "B30", "origin": [0.0, 0.0, 0.0] },
            "devicez": []
        });
        assert!(serde_json::from_value::<LevelFile>(misspelled).is_err());
    }

    #[test]
    fn scenario_player_starts_caps_at_256_block_limit() {
        let make = |n: usize| -> Vec<PlayerStart> {
            (0..n)
                .map(|i| PlayerStart {
                    pos: [i as f64, 0.0, 0.0],
                    yaw: 0.0,
                })
                .collect()
        };
        assert_eq!(Baker::MAX_SCENARIO_PLAYER_STARTS, 256);
        assert_eq!(Baker::capped_scenario_player_starts(&make(183)).len(), 183);
        assert_eq!(Baker::capped_scenario_player_starts(&make(325)).len(), 256);
    }

    #[test]
    fn ue_rot_to_blam_preserves_full_3d_orientation_matrix() {
        for rot in [
            [0.0_f64, -90.0, 0.0],
            [25.0, 0.0, 0.0],
            [0.0, 0.0, -35.0],
            [32.0, -115.0, 41.0],
            [-45.0, 65.0, -20.0],
        ] {
            let (p, y, r) = (rot[0].to_radians(), rot[1].to_radians(), rot[2].to_radians());
            let (sp, cp) = p.sin_cos();
            let (sy, cy) = y.sin_cos();
            let (sr, cr) = r.sin_cos();
            let expected = [
                [cp * cy, -(sr * sp * cy - cr * sy), -(cr * sp * cy + sr * sy)],
                [-cp * sy, sr * sp * sy + cr * cy, -(cy * sr - cr * sp * sy)],
                [sp, sr * cp, cr * cp],
            ];
            let (hy, hp, hr) = ue_rot_to_blam(rot);
            let (hsy, hcy) = hy.sin_cos();
            let (hsp, hcp) = hp.sin_cos();
            let (hsr, hcr) = hr.sin_cos();
            let halo_rot = |v: [f64; 3]| -> [f64; 3] {
                let (x1, y1, z1) = (hcy * v[0] - hsy * v[1], hsy * v[0] + hcy * v[1], v[2]);
                let (x2, y2, z2) = (hcp * x1 - hsp * z1, y1, hsp * x1 + hcp * z1);
                [x2, hcr * y2 - hsr * z2, hsr * y2 + hcr * z2]
            };
            let cols = [
                halo_rot([1.0, 0.0, 0.0]),
                halo_rot([0.0, 1.0, 0.0]),
                halo_rot([0.0, 0.0, 1.0]),
            ];
            for col in 0..3 {
                for row in 0..3 {
                    assert!(
                        (cols[col][row] - expected[row][col]).abs() < 1e-6,
                        "rot={rot:?} row={row} col={col}: got {}, want {}",
                        cols[col][row],
                        expected[row][col]
                    );
                }
            }
        }
    }
}
