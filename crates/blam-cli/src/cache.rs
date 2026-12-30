//! `mjolnir cache` — read another Halo game's `.map` cache files: which game
//! and build a map is from, its tags, the staging directory the conversion
//! pipeline (tools/level/convert_ce_map.sh) builds a Campaign Evolved map from,
//! and multi-game dual-path IR inspection & validation (`stage_ir.json`).
//!
//! The pipeline branches on `cache info --field stager`: `halo2ue` for the
//! classic Halo 1 PC/CE/Xbox builds (HalcyonRing's exporter, unchanged),
//! `blam-cache` for MCC Halo 1, Halo 2, Halo 3, Halo: Reach, Halo 4, and H2A MP
//! (`cache stage`). Every other game is identified and its verified header
//! layout and capabilities can be inspected via `cache inspect`.

use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use blam_cache::detect::{self, Identity, HEADER_PROBE};
use blam_cache::h2;
use blam_cache::ir::{self, MaterialClass, Severity, StagedLevelIr, IR_FILENAME};
use clap::{Args, Subcommand, ValueEnum};

#[derive(Args)]
pub struct CacheArgs {
    #[command(subcommand)]
    pub command: CacheCommand,
}

#[derive(Clone, Copy, ValueEnum)]
pub enum Field {
    /// `halo1`, `halo2`, `halo3`, `halo3odst`, `haloreach`, `halo4`, `halo2a`.
    Game,
    /// `xbox`, `pc`, `ce`, `classic`, `mcc`.
    Build,
    /// `halo2ue`, `blam-cache`, or `none`.
    Stager,
    Name,
}

#[derive(Subcommand)]
pub enum CacheCommand {
    /// Read HUD regions and localized text as JSON in MCC world units,
    /// without staging geometry, textures or audio.
    Locations { map: PathBuf },
    /// Identify a cache file: game, build, engine version, map name.
    Info {
        /// The `.map` file.
        file: PathBuf,
        /// Print one field alone (for scripts).
        #[arg(long, value_enum)]
        field: Option<Field>,
        /// Print the identity as JSON.
        #[arg(long)]
        json: bool,
    },
    /// List a Halo 1 (MCC/Classic), MCC Halo 2, MCC Halo 3, MCC Halo: Reach,
    /// MCC Halo 4, or MCC H2A MP map's tags (with `--all`, also include
    /// placeholders for tags in Halo 2 `shared.map`).
    Tags {
        file: PathBuf,
        /// Only this group (`sbsp`, `scnr`, `shad`, ...).
        #[arg(long)]
        group: Option<String>,
        #[arg(long)]
        all: bool,
    },
    /// Stage an MCC Halo 1, Halo 2, Halo 3, Halo: Reach, Halo 4, or H2A MP map
    /// for conversion: collision, render geometry, materials, textures,
    /// placements, and typed `stage_ir.json`.
    Stage {
        /// The scenario `.map` (`halo1/maps/bloodgulch.map`, `halo2/h2_maps_win64_dx11/lockout.map`, or `halo3/maps/guardian.map`).
        map: PathBuf,
        /// Where to write the staging (created; must not exist yet).
        #[arg(long)]
        out: PathBuf,
        /// The folder holding `bitmaps.map`, `sounds.map`, `shared.map`, or `textures.dat`
        /// (default: the map's own).
        #[arg(long)]
        resources: Option<PathBuf>,
        /// Optional folder of stock unprotected `.map` files for recovering
        /// singleton tag names on protected Halo 1 Custom Edition maps.
        #[arg(long)]
        reference_maps: Option<PathBuf>,
        /// Replace `--out` when it is an earlier blam-cache staging (its
        /// manifest says so); any other existing folder is still refused.
        #[arg(long)]
        replace: bool,
    },
    /// Inspect any classic/MCC `.map` header (layout + engine capabilities) or
    /// a staged map directory's typed dual-path IR (`stage_ir.json`).
    Inspect {
        /// Path to a `.map` cache file or a staged map directory.
        path: PathBuf,
        /// Print full structured output as JSON.
        #[arg(long)]
        json: bool,
    },
    /// Validate a staged map directory against cross-game contract invariants
    /// (coordinate contract, shipped collision materials, asset existence, and IR).
    Validate {
        /// Path to a staged map directory.
        dir: PathBuf,
        /// Fail on warnings as well as errors (CI / regression gate mode).
        #[arg(long)]
        strict: bool,
        /// Print validation report as JSON.
        #[arg(long)]
        json: bool,
    },
    /// Audit all `.map` files under a directory (e.g. Steam MCC root) across
    /// Halo 1, Halo 2, Halo 3, Halo: Reach, Halo 4, and H2A MP to inventory
    /// bitmap formats, shader options/templates, and subsystem coverage.
    Census {
        /// Directory tree or single `.map` file to scan.
        path: PathBuf,
        /// Limit deep audit to one game slug (`halo1`, `halo2`, `halo3`, `haloreach`, `halo4`, `halo2a`).
        #[arg(long)]
        game: Option<String>,
        /// Print structured report as JSON.
        #[arg(long)]
        json: bool,
    },
}

pub fn run(a: CacheArgs) -> Result<()> {
    match a.command {
        CacheCommand::Locations { map } => locations(&map),
        CacheCommand::Info { file, field, json } => info(&file, field, json),
        CacheCommand::Tags { file, group, all } => tags(&file, group.as_deref(), all),
        CacheCommand::Stage {
            map,
            out,
            resources,
            reference_maps,
            replace,
        } => stage(
            &map,
            &out,
            resources.as_deref(),
            reference_maps.as_deref(),
            replace,
        ),
        CacheCommand::Inspect { path, json } => inspect(&path, json),
        CacheCommand::Validate { dir, strict, json } => validate(&dir, strict, json),
        CacheCommand::Census { path, game, json } => census(&path, game.as_deref(), json),
    }
}

fn locations(path: &Path) -> Result<()> {
    use blam_cache::{
        detect::{Build, Game},
        h4, locations, mp_props, reach,
    };
    // Reuse staging's objective projection, including its hill corner
    // order. An older conversion can check these against its BSP shift.
    let corners = |summary: mp_props::MpScenarioSummary| {
        summary
            .all_netgame_flags()
            .into_iter()
            .filter(|f| f["type"] == "HillFlag")
            .map(|mut f| serde_json::from_value::<[f32; 3]>(f["pos"].take()))
            .collect::<serde_json::Result<Vec<_>>>()
    };
    let id = identify(path)?;
    if id.build != Build::Mcc {
        bail!("cache locations requires an MCC map");
    }
    let (set, hills) = match id.game {
        Game::Halo2 => locations::halo2_with_hills(&h2::CacheFile::open(path)?).map_err(anyhow::Error::msg)?,
        Game::HaloReach => {
            let map = reach::CacheFile::open(path)?;
            let set = locations::reach(&map).map_err(anyhow::Error::msg)?;
            (set, corners(mp_props::reach_mp_summary(&map))?)
        }
        Game::Halo4 | Game::Halo2Anniversary => {
            let map = h4::CacheFile::open(path)?;
            let set = locations::gen4(&map).map_err(anyhow::Error::msg)?;
            (set, corners(mp_props::gen4_mp_summary(&map))?)
        }
        Game::Halo1 | Game::Halo3 => (locations::NamedLocations::default(), Vec::new()),
        Game::Halo3Odst => bail!("ODST location data has not been verified"),
    };
    println!(
        "{}",
        serde_json::json!({
            "game": id.game.slug(), "name": id.name, "named_locations": set, "hill_points": hills,
        })
    );
    Ok(())
}

/// Identify `file` from its header.
pub fn identify(file: &Path) -> Result<Identity> {
    let len = std::fs::metadata(file).with_context(|| format!("reading {}", file.display()))?.len();
    let mut head = Vec::with_capacity(HEADER_PROBE);
    std::fs::File::open(file)
        .with_context(|| format!("opening {}", file.display()))?
        .take(HEADER_PROBE as u64)
        .read_to_end(&mut head)?;
    detect::identify(&head, len).map_err(|e| anyhow::anyhow!("{}: {e}", file.display()))
}

fn info(file: &Path, field: Option<Field>, as_json: bool) -> Result<()> {
    let id = identify(file)?;
    let stager = id.stager().unwrap_or("none");
    if let Some(f) = field {
        println!(
            "{}",
            match f {
                Field::Game => id.game.slug().to_string(),
                Field::Build => id.build.slug().to_string(),
                Field::Stager => stager.to_string(),
                Field::Name => id.name.clone(),
            }
        );
        return Ok(());
    }
    if as_json {
        let v = serde_json::json!({
            "game": id.game.slug(), "title": id.game.title(), "build": id.build.slug(),
            "version": id.version, "header_size": id.header_size, "name": id.name,
            "scenario": id.scenario, "compressed": id.compressed, "stager": stager,
        });
        println!("{}", serde_json::to_string_pretty(&v)?);
        return Ok(());
    }
    println!("{}", file.display());
    println!("  game      {} ({})", id.game.title(), id.game.slug());
    println!("  build     {} (cache version {})", id.build.slug(), id.version);
    println!("  name      {}", id.name);
    if let Some(s) = &id.scenario {
        println!("  scenario  {s}");
    }
    println!("  header    {:#x} bytes{}", id.header_size, if id.compressed { ", body compressed" } else { "" });
    match id.stager() {
        Some(s) => println!("  converts  yes, staged by {s}"),
        None => println!("  converts  not yet: no stager reads {} {} maps", id.game.title(), id.build.slug()),
    }
    Ok(())
}

fn require_h2_mcc(file: &Path) -> Result<Identity> {
    let id = identify(file)?;
    if id.game != detect::Game::Halo2 || id.build != detect::Build::Mcc {
        bail!(
            "{} is a {} {} map; this command expects an MCC Halo 2 map",
            file.display(),
            id.game.title(),
            id.build.slug()
        );
    }
    Ok(id)
}

/// Halo 3's tag list: every tag is in the map itself (its shared files hold
/// resource pages only), so there is no size column and no `(shared)` mark;
/// the last column counts the resources a tag owns.
fn tags_h3(file: &Path, group: Option<&str>, all: bool) -> Result<()> {
    let map = blam_cache::h3::CacheFile::open(file).map_err(|e| anyhow::anyhow!("{e}"))?;
    let mut shown = 0;
    for e in &map.tags {
        if (!all && e.offset.is_none()) || group.is_some_and(|g| e.group.name() != g) {
            continue;
        }
        println!("{:<4}  {:08x}  {:>3}  {}", e.group.name(), e.datum, map.resources_of(e.datum).len(), e.name);
        shown += 1;
    }
    println!("{shown} tag(s)");
    Ok(())
}

fn tags_h1(file: &Path, group: Option<&str>, all: bool) -> Result<()> {
    let map = blam_cache::h1::CacheFile::open(file).map_err(|e| anyhow::anyhow!("{e}"))?;
    let mut shown = 0;
    for e in &map.tags {
        if (!all && e.data_va == 0) || group.is_some_and(|g| e.group.name() != g) {
            continue;
        }
        let place = if e.externally_indexed { "  (ext)" } else { "" };
        println!("{:<4}  {:08x}  {:08x}  {}{place}", e.group.name(), e.datum, e.data_va, e.name);
        shown += 1;
    }
    println!("{shown} tag(s)");
    Ok(())
}

fn tags_reach(file: &Path, group: Option<&str>, all: bool) -> Result<()> {
    let map = blam_cache::reach::CacheFile::open(file).map_err(|e| anyhow::anyhow!("{e}"))?;
    let mut shown = 0;
    for e in &map.tags {
        if (!all && e.offset.is_none()) || group.is_some_and(|g| e.group.name() != g) {
            continue;
        }
        println!(
            "{:<4}  {:08x}  {:>3}  {}",
            e.group.name(),
            e.datum,
            map.resources_of(e.datum).len(),
            e.name
        );
        shown += 1;
    }
    println!("{shown} tag(s)");
    Ok(())
}

fn tags_h4(file: &Path, group: Option<&str>, all: bool) -> Result<()> {
    let map = blam_cache::h4::CacheFile::open(file).map_err(|e| anyhow::anyhow!("{e}"))?;
    let mut shown = 0;
    for e in &map.tags {
        if (!all && e.offset.is_none()) || group.is_some_and(|g| e.group.name() != g) {
            continue;
        }
        println!(
            "{:<4}  {:08x}  {:>3}  {}",
            e.group.name(),
            e.datum,
            map.resources_of(e.datum).len(),
            e.name
        );
        shown += 1;
    }
    println!("{shown} tag(s)");
    Ok(())
}

fn tags(file: &Path, group: Option<&str>, all: bool) -> Result<()> {
    if let Ok(id) = identify(file) {
        if id.game == detect::Game::Halo1 {
            return tags_h1(file, group, all);
        }
        if (id.game, id.build) == (detect::Game::Halo3, detect::Build::Mcc) {
            return tags_h3(file, group, all);
        }
        if (id.game, id.build) == (detect::Game::HaloReach, detect::Build::Mcc) {
            return tags_reach(file, group, all);
        }
        if matches!(id.game, detect::Game::Halo4 | detect::Game::Halo2Anniversary)
            && id.build == detect::Build::Mcc
        {
            return tags_h4(file, group, all);
        }
    }
    require_h2_mcc(file)?;
    let map = h2::CacheFile::open(file).map_err(|e| anyhow::anyhow!("{e}"))?;
    let mut shown = 0;
    for e in &map.tags {
        if e.datum == u32::MAX || (!all && e.address.is_none()) {
            continue;
        }
        if group.is_some_and(|g| e.group.name() != g) {
            continue;
        }
        let place = if e.address.is_some() { "" } else { "  (shared)" };
        println!("{:<4}  {:08x}  {:>8}  {}{place}", e.group.name(), e.datum, e.size, e.name);
        shown += 1;
    }
    println!("{shown} tag(s)");
    Ok(())
}

/// Whether `dir` is a staging this command wrote (its manifest's `source`).
fn is_cache_staging(dir: &Path) -> bool {
    std::fs::read(dir.join("manifest.json"))
        .ok()
        .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
        .is_some_and(|m| {
            matches!(
                m["source"].as_str(),
                Some(
                    "halo1_mcc"
                        | "halo1_classic"
                        | "halo2_mcc"
                        | "halo3_mcc"
                        | "haloreach_mcc"
                        | "halo4_mcc"
                        | "halo2a_mcc"
                )
            )
        })
}

fn stage(
    map: &Path,
    out: &Path,
    resources: Option<&Path>,
    reference_maps: Option<&Path>,
    replace: bool,
) -> Result<()> {
    let id = identify(map)?;
    let is_h1 = id.game == detect::Game::Halo1;
    let is_h3 = (id.game, id.build) == (detect::Game::Halo3, detect::Build::Mcc);
    let is_reach = (id.game, id.build) == (detect::Game::HaloReach, detect::Build::Mcc);
    let is_h4 = matches!(id.game, detect::Game::Halo4 | detect::Game::Halo2Anniversary)
        && id.build == detect::Build::Mcc;
    if !is_h1 && !is_h3 && !is_reach && !is_h4 {
        require_h2_mcc(map)?;
    }
    if out.exists() {
        // A fresh directory every time, so a bitmap renamed between runs
        // never leaves a stale file beside the new ones.
        if !(replace && is_cache_staging(out)) {
            bail!(
                "{} already exists; staging writes a fresh directory (--replace clears an earlier staging of this command's)",
                out.display()
            );
        }
        std::fs::remove_dir_all(out).with_context(|| format!("clearing {}", out.display()))?;
    }
    let s = if is_h1 {
        let mut cache =
            blam_cache::h1::Cache::open_with_options(map, resources, reference_maps)
                .map_err(|e| anyhow::anyhow!("{e}"))?;
        if cache.bitmaps.is_none() {
            println!("warning: no bitmaps.map beside the map; external bitmaps will be missing");
        }
        if !cache.map.header.is_mcc && cache.sounds_map_path.is_none() {
            println!("warning: no sounds.map beside the map; external CE sounds will be skipped");
        }
        if cache.repair_report.protected_detected {
            let r = &cache.repair_report;
            println!(
                "  repair     {} class(es), {} name(s), {} synth, {} dedup ({} unresolved)",
                r.classes_recovered,
                r.names_recovered,
                r.names_synthesized,
                r.names_deduplicated,
                r.unresolved_classes
            );
        }
        let s = blam_cache::h1::stage::stage(&mut cache, out).map_err(|e| anyhow::anyhow!("{e}"))?;
        println!("staged {} -> {}", cache.map.header.name, out.display());
        s
    } else if is_h3 {
        let mut cache = blam_cache::h3::Cache::open(map, resources).map_err(|e| anyhow::anyhow!("{e}"))?;
        let s = blam_cache::h3::stage::stage(&mut cache, out).map_err(|e| anyhow::anyhow!("{e}"))?;
        println!("staged {} -> {}", cache.map.scenario, out.display());
        s
    } else if is_reach {
        let mut cache = blam_cache::reach::Cache::open(map, resources).map_err(|e| anyhow::anyhow!("{e}"))?;
        let s = blam_cache::reach::stage::stage(&mut cache, out).map_err(|e| anyhow::anyhow!("{e}"))?;
        println!("staged {} -> {}", cache.map.scenario, out.display());
        s
    } else if is_h4 {
        let mut cache = blam_cache::h4::Cache::open(map, resources).map_err(|e| anyhow::anyhow!("{e}"))?;
        let s = blam_cache::h4::stage::stage(&mut cache, out).map_err(|e| anyhow::anyhow!("{e}"))?;
        println!("staged {} -> {}", cache.map.scenario, out.display());
        s
    } else {
        let cache = h2::Cache::open(map, resources).map_err(|e| anyhow::anyhow!("{e}"))?;
        if cache.shared.is_none() {
            println!("warning: no shared.map beside the map; weapons, vehicles and most shaders live there");
        }
        if cache.textures.is_none() {
            println!("warning: no textures.dat beside the map; bitmaps will be missing");
        }
        let s = h2::stage::stage(&cache, out).map_err(|e| anyhow::anyhow!("{e}"))?;
        println!("staged {} -> {}", cache.map.header.scenario, out.display());
        s
    };
    println!(
        "  collision  {} BSP surface(s), {} instance(s) adding {} surface(s)",
        s.bsp_surfaces, s.instances, s.instance_surfaces
    );
    let counts: Vec<String> = s.placements.iter().map(|(k, v)| format!("{v} {k}")).collect();
    println!("  placements {}", counts.join(", "));
    for n in &s.notes {
        println!("  note: {n}");
    }
    Ok(())
}

fn inspect(path: &Path, as_json: bool) -> Result<()> {
    if path.is_dir() {
        return inspect_staging(path, as_json);
    }
    let len = std::fs::metadata(path)
        .with_context(|| format!("reading {}", path.display()))?
        .len();
    let mut head = Vec::with_capacity(HEADER_PROBE);
    std::fs::File::open(path)
        .with_context(|| format!("opening {}", path.display()))?
        .take(HEADER_PROBE as u64)
        .read_to_end(&mut head)?;
    let probe = ir::inspect_header(&head, len).map_err(|e| anyhow::anyhow!("{}: {e}", path.display()))?;
    if as_json {
        println!("{}", serde_json::to_string_pretty(&probe)?);
        return Ok(());
    }
    println!("{}", path.display());
    println!("  profile       {} ({})", probe.profile.display_name(), probe.profile.source_slug());
    println!("  map / build   {} (cache v{}, build {:?})", probe.map_name, probe.version, probe.build_string.as_deref().unwrap_or("-"));
    if let Some(s) = &probe.scenario {
        println!("  scenario      {s}");
    }
    println!(
        "  header        {:#x} bytes, file {} bytes{}",
        probe.header_size,
        probe.file_size,
        if probe.compressed { " (compressed)" } else { "" }
    );
    if let Some(vb) = probe.virtual_base {
        println!("  virtual base  {vb:#x}");
    }
    if let Some(ih) = probe.index_header_file_offset {
        let kind = if probe.compressed { "image offset" } else { "file offset" };
        println!(
            "  tag index     {kind} {ih:#x} (header {:#x} B, magic @{:+#x})",
            probe.layout.index_header_size, probe.layout.index_magic_offset
        );
    }
    if !probe.sections.is_empty() {
        let spans: Vec<String> = probe
            .sections
            .iter()
            .map(|s| format!("{}={:#x} ({:#x})", s.name, s.file_offset, s.size))
            .collect();
        println!("  sections      {}", spans.join(", "));
    }
    let cap = probe.capabilities;
    println!(
        "  subsystems    shaders={:?}, lightmaps={:?}, atmosphere={:?}, audio={:?}, scripts={:?}",
        cap.shader_family, cap.lightmap_family, cap.atmosphere_family, cap.audio_family, cap.script_family
    );
    println!(
        "  capabilities  terrain_layers={}, instances={}, decorators={}, projected_decals={}, world_sky={}, jmad={}, play_zone={}",
        cap.max_terrain_layers,
        cap.supports_instanced_geometry,
        cap.supports_decorators,
        cap.supports_projected_decals,
        cap.supports_world_scale_sky,
        cap.supports_jmad_codecs,
        cap.supports_play_zone_resources
    );
    println!("  staging       {:?}", cap.staging_status);
    if probe.profile == ir::EngineProfile::HaloReachMcc {
        if let Ok(map) = blam_cache::reach::CacheFile::open(path) {
            let summary = blam_cache::reach::scenario::inspect_scenario(&map);
            println!(
                "  reach tags    {} loaded / {} total ({} groups), {} pages, {} resources",
                summary.loaded_tag_count,
                summary.tag_count,
                summary.group_count,
                summary.page_count,
                summary.resource_count
            );
            println!(
                "  reach scene   {} BSP(s), {} scenery placement(s), {} jmad, {} dctr, atgf={}, fogg={}",
                summary.bsps.len(),
                summary.scenery_placements.len(),
                summary.animation_graph_count,
                summary.decorator_set_count,
                summary.atmosphere_globals.len(),
                summary.fog_tags.len()
            );
            if !summary.shader_counts_by_group.is_empty() {
                let sh: Vec<String> = summary
                    .shader_counts_by_group
                    .iter()
                    .map(|(k, v)| format!("{k}={v}"))
                    .collect();
                println!("  reach shaders {}", sh.join(", "));
            }
        }
    }
    if matches!(
        probe.profile,
        ir::EngineProfile::Halo4Mcc | ir::EngineProfile::Halo2AnniversaryMcc
    ) {
        if let Ok(map) = blam_cache::h4::CacheFile::open(path) {
            let summary = blam_cache::h4::scenario::inspect_scenario(&map);
            println!(
                "  gen4 tags     {} loaded / {} total ({} groups), {} pages, {} resources",
                summary.loaded_tag_count,
                summary.tag_count,
                summary.group_count,
                summary.page_count,
                summary.resource_count
            );
            println!(
                "  gen4 scene    {} BSP(s), {} scenery placement(s), {} mode, {} coll, {} jmad, atgf={}, fogg={}",
                summary.bsps.len(),
                summary.scenery_placements.len(),
                summary.render_model_count,
                summary.collision_model_count,
                summary.animation_graph_count,
                summary.atmosphere_globals.len(),
                summary.fog_tags.len()
            );
            println!(
                "  gen4 assets   mat={} (shaders={}, tex_refs={}), mats={}, rmla={}, sbnk={}, hsdt={} (scripts={}, exprs={}), hscn={}",
                summary.materials.mat_count,
                summary.materials.unique_shaders_referenced,
                summary.materials.total_texture_bindings,
                summary.materials.mats_count,
                summary.materials.rmla_count,
                summary.soundbanks.sbnk_tag_count,
                summary.scripts.hsdt_tag_count,
                summary.scripts.total_scripts,
                summary.scripts.total_expressions,
                summary.scripts.hscn_tag_count
            );
        }
    }
    Ok(())
}

fn inspect_staging(dir: &Path, as_json: bool) -> Result<()> {
    let ir_path = dir.join(IR_FILENAME);
    let (ir_doc, from_sidecar): (StagedLevelIr, bool) = if ir_path.exists() {
        let bytes = std::fs::read(&ir_path).with_context(|| format!("reading {}", ir_path.display()))?;
        let parsed = serde_json::from_slice(&bytes).with_context(|| format!("parsing {}", ir_path.display()))?;
        (parsed, true)
    } else {
        (ir::from_legacy_staging(dir).map_err(|e| anyhow::anyhow!("{e}"))?, false)
    };
    if as_json {
        println!("{}", serde_json::to_string_pretty(&ir_doc)?);
        return Ok(());
    }
    println!(
        "{} ({})",
        dir.display(),
        if from_sidecar { IR_FILENAME } else { "projected from legacy staging" }
    );
    println!("  profile       {} ({})", ir_doc.profile.display_name(), ir_doc.profile.source_slug());
    println!("  map           {} [{}]", ir_doc.map_name, ir_doc.map_type);
    if let Some(s) = &ir_doc.scenario {
        println!("  scenario      {s}");
    }
    println!("  render target {:?}", ir_doc.render_target);
    println!("  bsps / models {} BSP(s), {} model(s)", ir_doc.bsps.len(), ir_doc.models.len());

    let mut class_counts: BTreeMap<String, usize> = BTreeMap::new();
    let mut water_flux = 0usize;
    let mut terrain_layers_with_bump = 0usize;
    let mut emissives = 0usize;
    for m in ir_doc.materials.values() {
        let label = match &m.class {
            MaterialClass::Unknown(s) => format!("unknown({s})"),
            other => format!("{other:?}").to_ascii_lowercase(),
        };
        *class_counts.entry(label).or_insert(0) += 1;
        if m.pbr.water_flux.is_some() {
            water_flux += 1;
        }
        if m.pbr.supports_per_layer_terrain_normal {
            terrain_layers_with_bump += 1;
        }
        if m.pbr.emissive_map.is_some() {
            emissives += 1;
        }
    }
    let summary: Vec<String> = class_counts.iter().map(|(k, v)| format!("{k}:{v}")).collect();
    println!("  materials     {} total ({})", ir_doc.materials.len(), summary.join(", "));
    println!(
        "  ue5 readiness emissive={}, water_flux={}, multi_bump_terrain={}, pcg_decorator_sets={}, lumen_sun={}",
        emissives,
        water_flux,
        terrain_layers_with_bump,
        ir_doc.pcg_decorators.len(),
        ir_doc.lighting.lumen.sun_direction_available
    );
    println!(
        "  placements    {} entries, {} starts, {} flags, {} equipment, {} lifts",
        ir_doc.placements.total_entries,
        ir_doc.placements.player_starts,
        ir_doc.placements.netgame_flags,
        ir_doc.placements.starting_equipment_count,
        ir_doc.placements.lifts_count
    );
    println!(
        "  decals / anim {} billboard + {} projected decals | {} moving devices, {} doors, {} skeletal models",
        ir_doc.decals.billboard_quad_count,
        ir_doc.decals.projected_surface_count,
        ir_doc.animations.moving_device_count,
        ir_doc.animations.door_count,
        ir_doc.animations.skeletal_model_count
    );
    println!(
        "  audio         {} sound(s) (formats: {})",
        ir_doc.audio.sound_count,
        if ir_doc.audio.compression_formats.is_empty() {
            "none".to_string()
        } else {
            ir_doc.audio.compression_formats.join(", ")
        }
    );
    Ok(())
}

fn validate(dir: &Path, strict: bool, as_json: bool) -> Result<()> {
    let report = ir::validate_staging_dir(dir);
    if as_json {
        println!("{}", serde_json::to_string_pretty(&report)?);
    } else {
        println!(
            "{}: {} error(s), {} warning(s) [profile: {}]",
            dir.display(),
            report.error_count,
            report.warning_count,
            report
                .profile
                .map(|p| p.source_slug())
                .unwrap_or("unknown")
        );
        for d in &report.diagnostics {
            let sev = match d.severity {
                Severity::Error => "ERROR",
                Severity::Warning => "WARN ",
            };
            println!("  [{sev}] {} ({}): {}", d.code, d.path, d.message);
        }
    }
    if !report.is_ok(strict) {
        bail!(
            "validation failed for {} ({} error(s), {} warning(s){})",
            dir.display(),
            report.error_count,
            report.warning_count,
            if strict { ", --strict" } else { "" }
        );
    }
    Ok(())
}

fn census(path: &Path, game: Option<&str>, as_json: bool) -> Result<()> {
    let report = blam_cache::census::run_census(path, game)?;
    if as_json {
        println!("{}", serde_json::to_string_pretty(&report)?);
        return Ok(());
    }
    println!(
        "MCC census for {}: {} file(s) seen, {} resource-only skipped, {} unreadable, {} unidentified",
        report.root,
        report.total_files_seen,
        report.skipped_resource_maps,
        report.unreadable_files.len(),
        report.unidentified_maps.len()
    );
    for (slug, gc) in &report.games {
        println!(
            "\n=== {slug} === ({} map(s) scanned, {} failed, {} bitm tags / {} submaps, {} uninspected)",
            gc.maps_scanned,
            gc.maps_failed.len(),
            gc.bitmap_tags,
            gc.bitmap_submaps,
            gc.bitmap_submaps_uninspected
        );
        if !gc.maps_failed.is_empty() {
            println!("  FAILED MAPS ({}):", gc.maps_failed.len());
            for m in gc.maps_failed.iter().take(5) {
                println!("    {m}");
            }
        }
        println!("  bitmap kinds:   {:?}", gc.bitmap_kinds);
        println!("  bitmap formats: {:?}", gc.bitmap_formats);
        if gc.unsupported_bitmap_formats.is_empty() {
            println!("  UNSUPPORTED BITMAPS: 0 (100% of inspected!)");
        } else {
            println!("  UNSUPPORTED BITMAPS: {:?}", gc.unsupported_bitmap_formats);
        }
        println!("  shader groups:  {:?}", gc.shader_groups);
        if !gc.approximated_or_unhandled_shaders.is_empty() {
            let mut top: Vec<(&String, &usize)> = gc.approximated_or_unhandled_shaders.iter().collect();
            top.sort_by(|a, b| b.1.cmp(a.1).then_with(|| a.0.cmp(b.0)));
            println!("  APPROXIMATED / UNHANDLED SHADERS ({} distinct):", top.len());
            for (k, v) in top.iter().take(25) {
                println!("    {v:>6}  {k}");
            }
        }
        println!("  subsystem tags: {:?}", gc.subsystem_tags);
    }
    Ok(())
}
