//! `mjolnir map` — package a converted map for the mod hub
//! (docs/map_distribution.md).
//!
//! `map pack` turns a conversion's output folder (tools/level/convert_ce_map.sh)
//! into a `.mjolnir` archive of type `map`: the map's own containers, its
//! level file and its registration record. The archive is unsigned; the tag
//! editor signs it with the author's device key as it publishes, the same
//! key every other release of theirs carries.

use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use clap::{Args, Subcommand};

#[derive(Args)]
pub struct MapArgs {
    #[command(subcommand)]
    pub command: MapCommand,
}

#[derive(Subcommand)]
pub enum MapCommand {
    /// Package a converted map as a `.mjolnir` map pack.
    Pack(PackArgs),
    /// Package the CE runtime pack (tools/level/build_ce_runtime.sh's output)
    /// as the `.mjolnir` content mod every map pack depends on.
    Runtime(RuntimeArgs),
}

#[derive(Args)]
pub struct RuntimeArgs {
    /// The folder of runtime containers (`.utoc`/`.ucas` pairs).
    pub dir: PathBuf,
    /// The release version (semver).
    #[arg(long)]
    pub version: String,
    /// The archive to write; `mjolnir-ce-runtime-<version>.mjolnir` in the
    /// current folder by default.
    #[arg(long)]
    pub out: Option<PathBuf>,
    #[command(flatten)]
    pub signing: Signing,
}

/// How an archive is signed. The hub refuses unsigned uploads.
#[derive(Args)]
pub struct Signing {
    /// Sign the archive with this machine's device key, the one the tag
    /// editor created and registered on the hub.
    #[arg(long, conflicts_with = "sign_seed")]
    pub sign: bool,
    /// Sign with the key in this seed file (32 raw bytes or 64 hex
    /// characters) instead. Register its public key on the hub first.
    #[arg(long, value_name = "FILE")]
    pub sign_seed: Option<PathBuf>,
}

#[derive(Args)]
pub struct PackArgs {
    /// The conversion's output folder.
    pub dir: PathBuf,
    /// The map's codename (three characters), as converted.
    #[arg(long)]
    pub code: String,
    /// The release version (semver).
    #[arg(long)]
    pub version: String,
    /// The hub slug; `ce-<title>` by default (`ce-blood-gulch`), `h2-<title>`
    /// for a Halo 2 map.
    #[arg(long)]
    pub slug: Option<String>,
    /// The game the map comes from, `halo1` or `halo2`, for the hub's game
    /// filter; the staging manifest's `game` by default (a Halo 2
    /// conversion's says `halo2`), else `halo1`.
    #[arg(long, value_parser = ["halo1", "halo2", "halo3"])]
    pub game: Option<String>,
    /// The catalog's size: `small`, `medium` or `large`.
    #[arg(long, value_parser = ["small", "medium", "large"])]
    pub size: Option<String>,
    /// The player counts it suits, `MIN-MAX` (`2-8`).
    #[arg(long, value_name = "MIN-MAX")]
    pub players: Option<String>,
    /// Whether it has vehicles.
    #[arg(long)]
    pub vehicles: Option<bool>,
    /// The display name; the level file's title by default.
    #[arg(long)]
    pub name: Option<String>,
    /// One line for the hub card.
    #[arg(long, default_value = "")]
    pub summary: String,
    /// The CE runtime pack's version range this map needs. A level whose
    /// `random_items` name object types a later runtime added
    /// (defs/level/object-types.json `runtime`) is refused for a range that
    /// admits an older one.
    #[arg(long, default_value = "^1.0.0")]
    pub runtime: String,
    /// A README for the hub page.
    #[arg(long)]
    pub readme: Option<PathBuf>,
    /// The archive to write; `<slug>-<version>.mjolnir` in the current folder
    /// by default.
    #[arg(long)]
    pub out: Option<PathBuf>,
    #[command(flatten)]
    pub signing: Signing,
}

/// The CE runtime pack every converted map depends on.
pub const RUNTIME_SLUG: &str = "mjolnir-ce-runtime";

const RUNTIME_SUMMARY: &str = "What every classic CE map shares: the CE materials, the CTF \
    flag, health packs, spawn points, teleporters, event sounds and the multiplayer screens.";

pub fn run(a: MapArgs) -> Result<()> {
    match a.command {
        MapCommand::Pack(p) => pack(p),
        MapCommand::Runtime(r) => runtime(r),
    }
}

/// The map's own containers in a conversion folder: its scenario, world and
/// mesh containers, each a `.utoc`/`.ucas` pair whose name ends in
/// `-<CODE>_P`, plus its cooked textures when they have a container of their
/// own. The shared ones (registration, materials cook, spawn and CTF scenery)
/// are not the map's: they come from the runtime pack or are built on the
/// player's machine.
fn containers(dir: &Path, code: &str) -> Result<Vec<PathBuf>> {
    let mut found = Vec::new();
    for e in std::fs::read_dir(dir).with_context(|| format!("reading {}", dir.display()))? {
        let path = e?.path();
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let Some(stem) = name.strip_suffix(".utoc") else {
            continue;
        };
        if stem.ends_with(&format!("-{code}_P")) && !stem.contains("MJOLNIRREG") {
            if !path.with_extension("ucas").is_file() {
                bail!("{} has no .ucas beside it", path.display());
            }
            found.push(path);
        }
    }
    found.sort();
    if found.is_empty() {
        bail!(
            "no -{code}_P containers in {}: run the conversion (and its bake) first",
            dir.display()
        );
    }
    // A Halo 2 map's turning parts and doors: a container per tag of each
    // machine (`machines/pakchunk986-MJOLNIRMACH-<CODE>-<k><g>_P`,
    // tools/level/h2_machines.py, h2_door_machines.py), and the actors that
    // draw them, all in one container each beside them
    // (`pakchunk987-MJOLNIRGEAR-<CODE>_P`, `-MJOLNIRACT-<CODE>_P`). Without
    // the tags the parts turn but their collision stays where it was baked;
    // without the actors nothing draws the parts. (pack_remastered.py and
    // pack_local_map.py put the actors beside the map's own containers, which
    // the loop above takes.)
    let machines = dir.join("machines");
    if machines.is_dir() {
        let actors = [format!("-MJOLNIRGEAR-{code}_P"), format!("-MJOLNIRACT-{code}_P")];
        let mut more: Vec<PathBuf> = std::fs::read_dir(&machines)?
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| {
                p.file_name()
                    .and_then(|n| n.to_str())
                    .and_then(|n| n.strip_suffix(".utoc"))
                    .is_some_and(|stem| {
                        (stem.contains(&format!("-MJOLNIRMACH-{code}-")) && stem.ends_with("_P"))
                            || actors.iter().any(|a| stem.ends_with(a.as_str()))
                    })
            })
            .filter(|p| !found.iter().any(|f| f.file_name() == p.file_name()))
            .collect();
        more.sort();
        for path in more {
            if !path.with_extension("ucas").is_file() {
                bail!("{} has no .ucas beside it", path.display());
            }
            found.push(path);
        }
    }
    Ok(found)
}

/// Required map assets as lower-case paths. Machines and controls can also
/// come from the game or runtime. An ordinary spawn always travels with the
/// map, even if the conversion mistakenly used the wrong code for its tag.
fn own_machines(level: &serde_json::Value, code: &str) -> BTreeSet<String> {
    let folder = format!("objects/mjolnir/{}/", code.to_lowercase());
    let objects = level.pointer("/blam/objects").and_then(|v| v.as_array());
    objects
        .into_iter()
        .flatten()
        .filter_map(|object| {
            let tag = object
                .get("tag")?
                .as_str()?
                .replace('\\', "/")
                .to_lowercase();
            let kind = match object.get("group")?.as_str()? {
                "machines" => "device_machine",
                "controls" => "device_control",
                "crates" => "crate",
                "scenery" if tag.starts_with("objects/mjolnir/") && tag.ends_with("/player_respawn") => {
                    return Some(format!("{tag}-scenery.uasset"));
                }
                _ => return None,
            };
            tag.starts_with(&folder)
                .then(|| format!("{tag}-{kind}.uasset"))
        })
        .collect()
}

/// The Blueprint of each actor the loader looks for to draw a Halo 2 map's
/// turning parts (`gears[].class`) and doors (`doors[].machines[].class`), as
/// the lower-case end of its cooked path (`BP_FND_Gear0_C` is
/// `/bp_fnd_gear0.uasset`). A pack without them loads with no error, its
/// machines turning unseen: Foundation's fans in its first plain pack (an
/// unpublished candidate, 2026-12-01; Ivory Tower's and Waterworks' lacked
/// their door actors too).
fn level_actors(level: &serde_json::Value) -> BTreeSet<String> {
    let gears = level.get("gears").and_then(|v| v.as_array()).into_iter().flatten();
    let doors = level
        .get("doors")
        .and_then(|v| v.as_array())
        .into_iter()
        .flatten()
        .filter_map(|d| d.get("machines").and_then(|v| v.as_array()))
        .flatten();
    gears
        .chain(doors)
        .filter_map(|o| o.get("class")?.as_str())
        .map(|class| class.strip_suffix("_C").unwrap_or(class))
        .filter(|name| !name.is_empty())
        .map(|name| format!("/{}.uasset", name.to_lowercase()))
        .collect()
}

/// Those of `wanted` that no path in `files` ends with.
fn absent<'a>(wanted: &'a BTreeSet<String>, files: &[String]) -> Vec<&'a str> {
    wanted
        .iter()
        .filter(|asset| !files.iter().any(|file| file.ends_with(asset.as_str())))
        .map(String::as_str)
        .collect()
}

/// Follow the generated crate's own references, including soft mesh paths in
/// the actor's name map. A plain crate on a stock actor is dressed in Lua.
/// A synchronized crate requires its actor, rigid parts and cooked materials
/// in this map even when they don't occur in the level's decor.
fn crate_assets(
    wanted: &BTreeSet<String>,
    code: &str,
    mut references: impl FnMut(&str) -> Result<Option<Vec<String>>>,
) -> Result<BTreeSet<String>> {
    let root = format!("/game/mjolnir/maps/{}/", code.to_ascii_lowercase());
    let packages = |names: Vec<String>, section: &str| {
        let prefix = format!("{root}{section}");
        names
            .into_iter()
            .map(|s| s.to_ascii_lowercase())
            .filter(|s| s.starts_with(&prefix))
            .map(|s| format!("{}.uasset", &s["/game".len()..]))
            .collect::<BTreeSet<_>>()
    };
    let mut extra = BTreeSet::new();
    for wrapper in wanted {
        let Some(tag) = wrapper.strip_suffix("-crate.uasset") else {
            continue;
        };
        let Some(imports) = references(wrapper)? else {
            continue; // The original missing wrapper is already in wanted.
        };
        for actor in packages(imports, "machines/bp_") {
            for group in [
                "crate",
                "model",
                "physics_model",
                "collision_model",
                "skeleton_model",
                "model_animation_graph",
            ] {
                for ext in ["uasset", "ubulk"] {
                    extra.insert(format!("{tag}-{group}.{ext}"));
                }
            }
            extra.insert(actor.clone());
            if let Some(names) = references(&actor)? {
                let meshes = packages(names, "sm_");
                if meshes.is_empty() {
                    bail!("{actor} names no synchronized meshes under {root}");
                }
                for mesh in meshes {
                    if let Some(materials) = references(&mesh)? {
                        extra.extend(packages(materials, "machinematerials/"));
                    }
                    extra.insert(mesh);
                }
            }
        }
    }
    Ok(extra)
}

/// Candidates only. A custom vehicle may instead come from another pack.
fn vehicle_roots(level: &serde_json::Value, code: &str) -> BTreeSet<String> {
    let folder = format!("objects/mjolnir/{}/", code.to_ascii_lowercase());
    level
        .pointer("/blam/vehicles")
        .and_then(|v| v.as_array())
        .into_iter()
        .flatten()
        .filter_map(|v| v.get("tag")?.as_str())
        .map(|tag| tag.replace('\\', "/").to_ascii_lowercase())
        .filter(|tag| tag.starts_with(&folder))
        .map(|tag| format!("/tags/{tag}-vehicle"))
        .collect()
}

/// Follow hard imports from vehicles this pack supplies. A gun is often a
/// child of the model, with a weapon and projectile of its own. Stock and
/// shared imports stay with their respective packs.
fn vehicle_assets(
    roots: BTreeSet<String>,
    code: &str,
    present: impl Fn(&str) -> bool,
    mut read: impl FnMut(&str) -> Result<Option<ue_asset::package::ZenPackage>>,
) -> Result<BTreeSet<String>> {
    let prefix = format!("/game/tags/objects/mjolnir/{}/", code.to_ascii_lowercase());
    let mut pending: Vec<_> = roots
        .into_iter()
        .filter(|root| present(&format!("{root}.uasset")) || present(&format!("{root}.ubulk")))
        .collect();
    let mut needed = BTreeSet::new();
    while let Some(tag) = pending.pop() {
        let wrapper = format!("{tag}.uasset");
        if !needed.insert(wrapper.clone()) {
            continue;
        }
        let Some(package) = read(&wrapper)? else {
            continue; // Already included in the missing-file report.
        };
        // blam-pack writes no .ubulk for packages without a payload.
        if package
            .bulk
            .iter()
            .any(|b| b.flags == ue_asset::package::BULK_FLAGS && b.serial_size > 0)
        {
            needed.insert(format!("{tag}.ubulk"));
        }
        for (base, n) in package
            .imported_package_names
            .names
            .iter()
            .zip(package.imported_package_name_numbers)
        {
            let path = ue_asset::tagwrap::fname_join(base, n).to_ascii_lowercase();
            if path.starts_with(&prefix) {
                pending.push(path["/game".len()..].to_owned());
            }
        }
    }
    Ok(needed)
}

/// Stop the pack if it lacks a placed machine, crate, control, local vehicle
/// dependency or actor drawing a door or gear. The map would still load, with no
/// error, and with those objects simply gone: on Yoyorast that was every gate,
/// button and shield, and a machine that held the containers loose in its Paks
/// folder could not tell.
fn check_machines(level: &serde_json::Value, code: &str, utocs: &[PathBuf]) -> Result<()> {
    let mut wanted = own_machines(level, code);
    wanted.extend(level_actors(level));
    let vehicles = vehicle_roots(level, code);
    if wanted.is_empty() && vehicles.is_empty() {
        return Ok(());
    }
    let mut containers = Vec::new();
    let mut index = BTreeMap::new();
    for utoc in utocs {
        let container = ue_iostore::load_container(utoc)
            .with_context(|| format!("reading {}", utoc.display()))?;
        for (file, chunk) in &container.files {
            // Cooks can mount directly at the map's folder. A leaf alone
            // cannot distinguish similarly named assets on different maps.
            let full = container.full_path(file).replace('\\', "/").to_lowercase();
            index.insert(full, (containers.len(), *chunk));
        }
        containers.push(container);
    }
    let read_package = |path: &str| -> Result<Option<ue_asset::package::ZenPackage>> {
        let Some((_, &(id, slot))) = index.iter().find(|(name, _)| name.ends_with(path)) else {
            return Ok(None);
        };
        let container = &containers[id];
        let chunk = container
            .chunks
            .get(slot)
            .with_context(|| format!("no chunk for {path}"))?;
        let data = ue_iostore::read_chunk(container, chunk, None, &[])
            .with_context(|| format!("reading {path}"))?;
        let package = ue_asset::package::ZenPackage::parse(&data)
            .with_context(|| format!("reading dependencies of {path}"))?;
        Ok(Some(package))
    };
    let extra = crate_assets(&wanted, code, |path| {
        let Some(mut package) = read_package(path)? else {
            return Ok(None);
        };
        package
            .names
            .names
            .extend(package.imported_package_names.names);
        Ok(Some(package.names.names))
    })?;
    wanted.extend(extra);
    let vehicle_tags = vehicle_assets(
        vehicles,
        code,
        |path| index.keys().any(|name| name.ends_with(path)),
        read_package,
    )?;
    let files: Vec<_> = index.into_keys().collect();
    let missing = absent(&vehicle_tags, &files);
    if !missing.is_empty() {
        bail!(
            "missing vehicle tag files: {}. Include the vehicle and its map-local \
             dependencies in -{code}_P.utoc and -{code}_P.ucas pairs beside the scenario",
            missing.join(", ")
        );
    }
    let missing = absent(&wanted, &files);
    if !missing.is_empty() {
        bail!(
            "the level needs {} map asset(s) no container here \
             holds: {}. Put the map's -MJOLNIRMACH-{code}- containers and its \
             pakchunk987-MJOLNIRGEAR-{code}_P and -MJOLNIRACT-{code}_P actors in the folder's \
             machines/",
            missing.len(),
            missing.join(", ")
        );
    }
    Ok(())
}

/// The Wwise banks in a container's `.pak` (tools/level/ce_vehicle_audio.py), by
/// id; none in an empty stub. A `.pak` can hold any game file, so anything but
/// `WwiseAudio/<id>.bnk`, or a bank the hub and launcher would refuse, stops the
/// pack here.
fn banks_in(pak: &Path) -> Result<Vec<(u32, Vec<u8>)>> {
    let archive =
        ue_iostore::pak::load_pak(pak).with_context(|| format!("reading {}", pak.display()))?;
    let mut banks = Vec::new();
    for (rel, entry) in &archive.files {
        let full = archive.full_path(rel);
        let Some(id) = bank_id(&full) else {
            bail!("{}: {full} is not a bank", pak.display());
        };
        let bytes = ue_iostore::pak::read_file(&archive, entry, None, &[])
            .with_context(|| format!("reading {full}"))?;
        ue_iostore::bank::check(id, &bytes)
            .map_err(|e| anyhow::anyhow!("{}: {e}", pak.display()))?;
        banks.push((id, bytes));
    }
    Ok(banks)
}

/// The id in `../../../Meteorite/Content/WwiseAudio/<id>.bnk`.
fn bank_id(path: &str) -> Option<u32> {
    let id = path
        .strip_prefix("../../../")?
        .strip_prefix(ue_iostore::bank::BANK_DIR)?
        .strip_suffix(".bnk")?;
    if id.is_empty() || !id.bytes().all(|c| c.is_ascii_digit()) {
        return None;
    }
    id.parse().ok()
}

/// The game a conversion's staging says it comes from (`staging/manifest.json`
/// `game`: `halo2` for `mjolnir cache stage`), if it says.
fn staged_game(dir: &Path) -> Option<String> {
    let bytes = std::fs::read(dir.join("staging").join("manifest.json")).ok()?;
    let manifest: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
    match manifest.get("game")?.as_str()? {
        g @ ("halo1" | "halo2" | "halo3") => Some(g.to_string()),
        _ => None,
    }
}

fn level_file(dir: &Path) -> Result<PathBuf> {
    let mut found: Vec<PathBuf> = std::fs::read_dir(dir)?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.to_string_lossy().ends_with(".level.json"))
        .collect();
    found.sort();
    match found.len() {
        1 => Ok(found.remove(0)),
        0 => bail!("no .level.json in {}", dir.display()),
        _ => bail!("more than one .level.json in {}: {found:?}", dir.display()),
    }
}

/// The bake's registration record, or the same record rebuilt from the level
/// file for a bake that predates writing it: the canvas mission it clones,
/// the level's title and description, and the world renamed to the codename.
fn registration(
    dir: &Path,
    code: &str,
    level: &serde_json::Value,
) -> Result<blam_pack::scenario::Registration> {
    let record = dir.join(format!("{code}.registration.json"));
    if record.is_file() {
        return serde_json::from_slice(&std::fs::read(&record)?)
            .with_context(|| format!("reading {}", record.display()));
    }
    let from = level
        .pointer("/canvas/scenario")
        .and_then(|v| v.as_str())
        .context("the level file has no canvas.scenario")?
        .to_uppercase();
    let text = |k: &str| level.get(k).and_then(|v| v.as_str()).map(String::from);
    println!(
        "  note     no {}; rebuilt from the level file",
        record.display()
    );
    Ok(blam_pack::scenario::Registration {
        code: code.to_string(),
        from,
        title: text("title"),
        description: text("description"),
        world: Some(format!("/Game/Levels/Halo1/Solo/{code}/{code}.{code}")),
    })
}

/// Now, as RFC 3339 UTC to the second (`2026-10-01T22:15:00Z`), for the
/// signed statement.
fn signed_at_now() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let (days, rem) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    // Civil date from days since the epoch (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}

/// A title as a hub slug: lowercase words joined by hyphens ("Blood Gulch"
/// -> "blood-gulch").
fn slugify(title: &str) -> String {
    title
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(|w| w.to_ascii_lowercase())
        .collect::<Vec<_>>()
        .join("-")
}

fn pack(a: PackArgs) -> Result<()> {
    let code = a.code.to_uppercase();
    if code.len() != 3 {
        bail!("--code must be three characters");
    }
    let level_path = level_file(&a.dir)?;
    let level_bytes = std::fs::read(&level_path)?;
    let level: serde_json::Value = serde_json::from_slice(&level_bytes)
        .with_context(|| format!("reading {}", level_path.display()))?;
    if level.get("multiplayer") != Some(&serde_json::Value::Bool(true)) {
        bail!(
            "{} is not a multiplayer level (\"multiplayer\": true)",
            level_path.display()
        );
    }
    crate::level::validate_pack_locations(&level)?;
    // A level whose random item groups name object types a later runtime
    // added would lose its game types' scripts on an older one.
    let problems = crate::megalo::random_item_runtime_problems(&level, &a.runtime)?;
    if !problems.is_empty() {
        bail!(
            "{}: on an older runtime these would cost every game type its script:\n  {}\nNothing was packed. Pass a --runtime range that starts at that runtime.",
            level_path.display(),
            problems.join("\n  ")
        );
    }
    let reg = registration(&a.dir, &code, &level)?;
    let map_name = level
        .get("name")
        .and_then(|v| v.as_str())
        .unwrap_or(&code)
        .to_string();
    let title = reg.title.clone().unwrap_or_else(|| map_name.clone());
    let game = match &a.game {
        Some(g) => g.clone(),
        None => staged_game(&a.dir).unwrap_or_else(|| "halo1".into()),
    };
    let prefix = match game.as_str() {
        "halo2" => "h2",
        "halo3" => "h3",
        _ => "ce",
    };
    let slug = a
        .slug
        .clone()
        .unwrap_or_else(|| format!("{prefix}-{}", slugify(&title)));
    let name = a.name.clone().unwrap_or_else(|| title.clone());
    let modes = level
        .get("modes")
        .cloned()
        .unwrap_or_else(|| serde_json::json!(["slayer"]));

    let manifest = serde_json::json!({
        "schema_version": 1,
        "name": name,
        "version": a.version,
        "type": "map",
        "summary": a.summary,
        "map": { "code": code, "title": title, "modes": modes },
        "deps": [{ "slug": RUNTIME_SLUG, "range": a.runtime }],
    });
    let mut manifest = manifest;
    // The hub's catalog lists Halo CE and Halo 2 maps and refuses any other
    // game, so a Halo 3 map goes up with no game named until it has a third.
    if game != "halo3" {
        manifest["map"]["game"] = game.clone().into();
    }
    if let Some(packs) = level.pointer("/blam/forge_packs") {
        let packs: Vec<crate::level::ForgePackRef> =
            serde_json::from_value(packs.clone()).context("reading blam.forge_packs")?;
        crate::level::validate_forge_packs(&packs)?;
        // The map names its pieces by tag path, so a later release in the
        // pack's caret line, which the Hub requires to keep every earlier
        // entry, serves it as well: an update never strands a map.
        for pack in packs {
            manifest["deps"]
                .as_array_mut()
                .unwrap()
                .push(serde_json::json!({
                    "slug": pack.slug, "range": format!("^{}", pack.version)
                }));
        }
    }
    if let Some(size) = &a.size {
        manifest["map"]["size"] = serde_json::json!(size);
    }
    if let Some(players) = &a.players {
        let (min, max) = players
            .split_once('-')
            .and_then(|(lo, hi)| {
                Some((lo.trim().parse::<u8>().ok()?, hi.trim().parse::<u8>().ok()?))
            })
            .filter(|(lo, hi)| (1..=16).contains(lo) && (1..=16).contains(hi) && lo <= hi)
            .with_context(|| format!("--players {players:?}: want MIN-MAX, 1 to 16"))?;
        manifest["map"]["players"] = serde_json::json!({ "min": min, "max": max });
    }
    if let Some(vehicles) = a.vehicles {
        manifest["map"]["vehicles"] = serde_json::json!(vehicles);
    }

    let mut members: Vec<(String, Vec<u8>)> =
        vec![("mjolnir.json".into(), serde_json::to_vec_pretty(&manifest)?)];
    let utocs = containers(&a.dir, &code)?;
    check_machines(&level, &code, &utocs)?;
    for utoc in utocs {
        for path in [utoc.clone(), utoc.with_extension("ucas")] {
            let file = path.file_name().unwrap().to_string_lossy().to_string();
            members.push((format!("content/{file}"), std::fs::read(&path)?));
        }
        // A vehicle's banks ride in the `.pak` beside its container here, and
        // leave it to travel as bare `.bnk` members: an archive never holds a
        // `.pak`, which could hold any game file. The launcher builds one.
        let pak = utoc.with_extension("pak");
        if pak.is_file() {
            let stem = utoc.file_stem().unwrap().to_string_lossy().to_string();
            for (id, bytes) in banks_in(&pak)? {
                members.push((format!("content/{stem}/{id}.bnk"), bytes));
            }
        }
    }
    // A remastered map's data beside its level file (the loader reads them
    // relative to it): the foliage placements the level names, and its
    // decals' textures.
    let mut extra = Vec::new();
    if let Some(file) = level.pointer("/foliage/file").and_then(|v| v.as_str()) {
        if file.contains(['/', '\\']) || file.starts_with('.') {
            bail!("foliage.file {file:?} must be a plain file name beside the level file");
        }
        extra.push((file.to_string(), a.dir.join(file)));
    }
    let decals = a.dir.join("decals");
    if decals.is_dir() {
        let mut files: Vec<PathBuf> = std::fs::read_dir(&decals)?
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.is_file())
            .collect();
        files.sort();
        for p in files {
            let name = p.file_name().unwrap().to_string_lossy().to_string();
            extra.push((format!("decals/{name}"), p));
        }
    }
    // Preserve legacy flat bakes and every declared named v2 domain.
    extra.extend(flux_state_members(&level, &a.dir)?);
    members.push(("map/level.json".into(), level_bytes));
    members.push((
        "map/registration.json".into(),
        serde_json::to_vec_pretty(&reg)?,
    ));
    // Where the bots' squads stand, which MJOLNIRHud reads beside the level
    // file (docs/bots.md); a map baked without bots has none.
    let bots = a.dir.join(format!("{code}.bots.json"));
    if bots.is_file() {
        let bytes = std::fs::read(&bots)?;
        serde_json::from_slice::<serde_json::Value>(&bytes)
            .with_context(|| format!("reading {}", bots.display()))?;
        members.push(("map/bots.json".into(), bytes));
    }
    // A custom vehicle's sounds and lights, which the loader reads from the
    // level's folder (docs/custom_vehicles.md).
    let vehicle_sounds = a.dir.join("vehicle_sounds.json");
    if vehicle_sounds.is_file() {
        let bytes = std::fs::read(&vehicle_sounds)?;
        serde_json::from_slice::<serde_json::Value>(&bytes)
            .with_context(|| format!("reading {}", vehicle_sounds.display()))?;
        members.push(("map/vehicle_sounds.json".into(), bytes));
    }
    for (rel, path) in extra {
        let bytes = std::fs::read(&path).with_context(|| format!("reading {}", path.display()))?;
        members.push((format!("map/{rel}"), bytes));
    }
    if let Some(readme) = &a.readme {
        members.push(("docs/README.md".into(), std::fs::read(readme)?));
    }

    let out = a
        .out
        .clone()
        .unwrap_or_else(|| PathBuf::from(format!("{slug}-{}.mjolnir", a.version)));
    write_archive(members, &slug, &a.version, &a.signing, &out)?;
    println!(
        "  {slug} {}: map {code} \"{title}\", modes {modes}",
        a.version
    );
    Ok(())
}

/// The CE runtime pack: every container in the folder, as a content mod.
fn runtime(a: RuntimeArgs) -> Result<()> {
    let manifest = serde_json::json!({
        "schema_version": 1,
        "name": "MJOLNIR CE runtime",
        "version": a.version,
        "type": "content",
        "summary": RUNTIME_SUMMARY,
    });
    let mut members: Vec<(String, Vec<u8>)> =
        vec![("mjolnir.json".into(), serde_json::to_vec_pretty(&manifest)?)];
    let mut utocs: Vec<PathBuf> = std::fs::read_dir(&a.dir)
        .with_context(|| format!("reading {}", a.dir.display()))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "utoc"))
        .collect();
    utocs.sort();
    if utocs.is_empty() {
        bail!(
            "no containers in {}: run tools/level/build_ce_runtime.sh first",
            a.dir.display()
        );
    }
    for utoc in utocs {
        let ucas = utoc.with_extension("ucas");
        if !ucas.is_file() {
            bail!("{} has no .ucas beside it", utoc.display());
        }
        for path in [utoc, ucas] {
            let file = path.file_name().unwrap().to_string_lossy().to_string();
            members.push((format!("content/{file}"), std::fs::read(&path)?));
        }
    }
    let out = a
        .out
        .clone()
        .unwrap_or_else(|| PathBuf::from(format!("{RUNTIME_SLUG}-{}.mjolnir", a.version)));
    write_archive(members, RUNTIME_SLUG, &a.version, &a.signing, &out)
}

/// Sign (when asked) and zip an archive's members. The signature covers
/// every other member's digest, built from the same list that is zipped, so
/// the two cannot drift.
pub(crate) fn write_archive(
    mut members: Vec<(String, Vec<u8>)>,
    slug: &str,
    version: &str,
    signing: &Signing,
    out: &Path,
) -> Result<()> {
    // Store inspectable IoStore blocks. ZIP still compresses them for transfer.
    const LIMIT: usize = 2 * 1024 * 1024 * 1024;
    let mut remaining = LIMIT;
    for i in 0..members.len() {
        if let Some(stem) = members[i].0.strip_suffix(".utoc") {
            let paired = format!("{stem}.ucas");
            let j = members.iter().position(|(name, _)| name == &paired)
                .context("Missing IoStore data file")?;
            if let Some(pair) = ue_iostore::share::inspectable(&members[i].1, &members[j].1, remaining)
                .map_err(anyhow::Error::msg)?
            {
                members[i].1 = pair.utoc;
                members[j].1 = pair.ucas;
            }
            remaining = remaining.checked_sub(members[j].1.len()).context("Archive too large")?;
        }
    }
    let mut total_bytes = 0usize;
    for (name, data) in &members {
        total_bytes = total_bytes.checked_add(data.len()).context("Archive too large")?;
        if total_bytes > LIMIT {
            bail!("The unpacked archive exceeds the Hub size limit");
        }
        mjolnir_privacy::validate(name, data).map_err(anyhow::Error::msg)?;
    }
    // Never package a `.mglo` the simulation could not decode safely: the file
    // loader runs its unbounded decoder, so a crafted variant distributed in a
    // map or runtime pack would overrun it on every client that installs it
    // (docs/re/variant_network_safety.md). Validated here, before the archive
    // that gets uploaded even exists.
    for (path, bytes) in &members {
        if Path::new(path)
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("mglo"))
        {
            blam_megalo::Variant::validate(bytes).with_context(|| {
                format!("{path} is not a variant the simulation can decode safely; refusing to package it")
            })?;
        }
    }

    let signer = if signing.sign {
        Some(crate::signkey::device_identity()?)
    } else if let Some(seed) = &signing.sign_seed {
        Some(crate::signkey::seed_file_identity(seed)?)
    } else {
        None
    };
    if let Some(identity) = &signer {
        let refs: Vec<(String, &[u8])> = members
            .iter()
            .map(|(p, b)| (p.clone(), b.as_slice()))
            .collect();
        let envelope = identity
            .sign_members(slug, version, None, &signed_at_now(), &refs)
            .map_err(|e| anyhow::anyhow!("signing: {e}"))?;
        mjolnir_privacy::validate(mjolnir_sign::SIGNATURE_MEMBER, envelope.as_bytes())
            .map_err(anyhow::Error::msg)?;
        println!("  signed   key {}", identity.fingerprint());
        members.push((
            mjolnir_sign::SIGNATURE_MEMBER.to_string(),
            envelope.into_bytes(),
        ));
    }

    let file = std::fs::File::create(out).with_context(|| format!("creating {}", out.display()))?;
    let mut zip = zip::ZipWriter::new(file);
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    let mut total = 0usize;
    for (path, bytes) in &members {
        zip.start_file(path.as_str(), options)?;
        zip.write_all(bytes)?;
        total += bytes.len();
        println!("  member   {path} ({} bytes)", bytes.len());
    }
    zip.finish()?;
    let size = std::fs::metadata(out)?.len();
    println!("wrote {} ({size} bytes, {total} unpacked)", out.display());
    if signer.is_none() {
        println!("unsigned: the hub refuses unsigned uploads; pass --sign to sign with this machine's device key");
    }
    Ok(())
}

fn flux_state_members(level: &serde_json::Value, dir: &Path) -> Result<Vec<(String, PathBuf)>> {
    let mut members = Vec::new();
    let named = level.pointer("/flux/domains");
    if named.is_none()
        && level.pointer("/flux/schema").and_then(|v| v.as_str()) != Some("mjolnir-flux-v2")
    {
        // Existing single-domain archives retain their flat-directory behavior.
        if level.pointer("/flux/state").is_some_and(|v| v.is_object()) {
            let state_dir = dir.join("flux_state");
            if !state_dir.join("state.json").is_file() {
                bail!("level names baked water but flux_state/state.json is missing");
            }
            let mut files: Vec<PathBuf> = std::fs::read_dir(&state_dir)?
                .map(|e| e.map(|e| e.path()))
                .collect::<std::io::Result<_>>()?;
            files.sort();
            for path in files {
                if path.is_symlink() || !path.is_file() {
                    bail!("flux_state must contain regular files: {}", path.display());
                }
                let name = path.file_name().unwrap().to_string_lossy().to_string();
                members.push((format!("flux_state/{name}"), path));
            }
        }
        return Ok(members);
    }
    if level.pointer("/flux/schema").and_then(|v| v.as_str()) != Some("mjolnir-flux-v2")
        || level.pointer("/flux/state").is_some()
    {
        bail!("named Flux domains require mjolnir-flux-v2 without a legacy flux.state");
    }
    let domains = named
        .and_then(|v| v.as_array())
        .context("Flux domains must be an array")?;
    if !(1..=8).contains(&domains.len()) {
        bail!("Flux requires 1..8 named domains");
    }
    let base = dir.canonicalize()?;
    let mut ids = BTreeSet::new();
    for domain in domains {
        let id = domain
            .get("id")
            .and_then(|v| v.as_str())
            .context("Flux domain id missing")?;
        if !id.as_bytes().first().is_some_and(u8::is_ascii_lowercase)
            || !id
                .bytes()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_')
            || !ids.insert(id)
        {
            bail!("Invalid or duplicate Flux domain id {id:?}");
        }
        if domain.get("playback").and_then(|v| v.as_str()) != Some("baked") {
            bail!("Flux domain {id} must use baked playback before packaging");
        }
        let state = domain
            .get("state")
            .filter(|v| v.is_object())
            .context("Named Flux state missing")?;
        if state.get("schema").and_then(|v| v.as_str()) != Some("mjolnir-flux-state-v2") {
            bail!("Flux domain {id} requires mjolnir-flux-state-v2 metadata");
        }
        let prefix = format!("flux_state/{id}");
        for leaf in ["state.json", "height.exr", "velocity.exr", "ground.exr"] {
            let relative = format!("{prefix}/{leaf}");
            if let Some(kind) = leaf.strip_suffix(".exr") {
                if state.get(kind).and_then(|v| v.as_str()) != Some(relative.as_str()) {
                    bail!("Flux {id} {kind} must name {relative}");
                }
            }
            let path = dir.join(&relative);
            let metadata = std::fs::symlink_metadata(&path)
                .with_context(|| format!("missing Flux file {relative}"))?;
            if metadata.file_type().is_symlink()
                || !metadata.is_file()
                || metadata.len() == 0
                || !path.canonicalize()?.starts_with(&base)
            {
                bail!("Flux state requires a nonempty regular map-local file: {relative}");
            }
            let bytes = std::fs::read(&path)?;
            if leaf == "state.json" {
                let copy: serde_json::Value = serde_json::from_slice(&bytes)?;
                if &copy != state {
                    bail!("Flux {id} state.json differs from the level metadata");
                }
            } else {
                let key = format!("{}_sha256", leaf.strip_suffix(".exr").unwrap());
                if let Some(seal) = state.get(&key) {
                    use sha2::Digest;
                    let digest = format!("{:x}", sha2::Sha256::digest(&bytes));
                    if seal.as_str() != Some(digest.as_str()) {
                        bail!("Flux {id} {leaf} changed after sealing");
                    }
                }
            }
            members.push((relative, path));
        }
    }
    Ok(members)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct FluxFixture {
        dir: PathBuf,
        level: serde_json::Value,
    }
    impl FluxFixture {
        fn new() -> Self {
            static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
            let dir = std::env::temp_dir().join(format!(
                "mjolnir-flux-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
            ));
            std::fs::create_dir_all(&dir).unwrap();
            let mut domains = Vec::new();
            for id in ["upper_river", "lower_lake"] {
                let prefix = format!("flux_state/{id}");
                std::fs::create_dir_all(dir.join(&prefix)).unwrap();
                let state = serde_json::json!({"schema":"mjolnir-flux-state-v2",
                    "height":format!("{prefix}/height.exr"),"velocity":format!("{prefix}/velocity.exr"),
                    "ground":format!("{prefix}/ground.exr")});
                std::fs::write(
                    dir.join(&prefix).join("state.json"),
                    serde_json::to_vec(&state).unwrap(),
                )
                .unwrap();
                for leaf in ["height.exr", "velocity.exr", "ground.exr"] {
                    std::fs::write(dir.join(&prefix).join(leaf), b"opaque texture fixture")
                        .unwrap();
                }
                domains.push(serde_json::json!({"id":id,"playback":"baked","state":state}));
            }
            Self {
                dir,
                level: serde_json::json!({"flux":{"schema":"mjolnir-flux-v2","domains":domains}}),
            }
        }
    }
    impl Drop for FluxFixture {
        fn drop(&mut self) {
            let target = self.dir.canonicalize().unwrap();
            assert_eq!(
                target.parent().unwrap(),
                std::env::temp_dir().canonicalize().unwrap()
            );
            std::fs::remove_dir_all(target).unwrap();
        }
    }

    #[test]
    fn named_flux_pack_contains_all_three_textures_and_sidecars() {
        let f = FluxFixture::new();
        let members = flux_state_members(&f.level, &f.dir).unwrap();
        assert_eq!(members.len(), 8);
        for id in ["upper_river", "lower_lake"] {
            for name in ["state.json", "height.exr", "velocity.exr", "ground.exr"] {
                assert!(members
                    .iter()
                    .any(|(p, _)| p == &format!("flux_state/{id}/{name}")));
            }
        }
    }

    #[test]
    fn named_flux_pack_rejects_missing_empty_stale_and_unbaked_states() {
        let mut f = FluxFixture::new();
        f.level["flux"]["domains"][0]["playback"] = serde_json::json!("simulate");
        assert!(flux_state_members(&f.level, &f.dir).is_err());
        f.level["flux"]["domains"][0]["playback"] = serde_json::json!("baked");
        let ground = f.dir.join("flux_state/upper_river/ground.exr");
        std::fs::remove_file(&ground).unwrap();
        assert!(flux_state_members(&f.level, &f.dir).is_err());
        std::fs::write(&ground, []).unwrap();
        assert!(flux_state_members(&f.level, &f.dir).is_err());
        std::fs::write(&ground, b"texture").unwrap();
        f.level["flux"]["domains"][0]["state"]["capture"] = serde_json::json!(123);
        assert!(flux_state_members(&f.level, &f.dir)
            .unwrap_err()
            .to_string()
            .contains("differs"));
    }

    #[test]
    fn named_flux_pack_rejects_unsafe_duplicate_and_cross_domain_names() {
        let f = FluxFixture::new();
        for id in ["../escape", "Upper", "a/b", "a\\b", ""] {
            let mut bad = f.level.clone();
            bad["flux"]["domains"][0]["id"] = serde_json::json!(id);
            assert!(flux_state_members(&bad, &f.dir).is_err(), "{id}");
        }
        let mut bad = f.level.clone();
        bad["flux"]["domains"][0]["state"]["ground"] =
            serde_json::json!("flux_state/lower_lake/ground.exr");
        assert!(flux_state_members(&bad, &f.dir).is_err());
        let mut duplicate = f.level.clone();
        duplicate["flux"]["domains"]
            .as_array_mut()
            .unwrap()
            .push(f.level["flux"]["domains"][0].clone());
        assert!(flux_state_members(&duplicate, &f.dir)
            .unwrap_err()
            .to_string()
            .contains("duplicate"));
    }

    #[test]
    fn named_flux_pack_verifies_texture_seals_and_legacy_stays_flat() {
        let mut f = FluxFixture::new();
        f.level["flux"]["domains"][0]["state"]["ground_sha256"] = serde_json::json!("0".repeat(64));
        std::fs::write(
            f.dir.join("flux_state/upper_river/state.json"),
            serde_json::to_vec(&f.level["flux"]["domains"][0]["state"]).unwrap(),
        )
        .unwrap();
        assert!(flux_state_members(&f.level, &f.dir)
            .unwrap_err()
            .to_string()
            .contains("sealing"));
        let legacy = f.dir.join("legacy");
        std::fs::create_dir_all(legacy.join("flux_state")).unwrap();
        for name in ["state.json", "height.exr", "velocity.exr"] {
            std::fs::write(legacy.join("flux_state").join(name), b"fixture").unwrap();
        }
        assert_eq!(
            flux_state_members(&serde_json::json!({"flux":{"state":{}}}), &legacy)
                .unwrap()
                .len(),
            3
        );
        assert!(flux_state_members(&serde_json::json!({}), &legacy)
            .unwrap()
            .is_empty());
    }

    #[test]
    fn only_a_numbered_bank_in_wwise_audio_is_a_bank() {
        assert_eq!(
            bank_id("../../../Meteorite/Content/WwiseAudio/241312720.bnk"),
            Some(241312720)
        );
        for other in [
            "../../../Meteorite/Content/WwiseAudio/name.bnk",
            "../../../Meteorite/Content/WwiseAudio/.bnk",
            "../../../Meteorite/Content/WwiseAudio/241312720.wem",
            "../../../Meteorite/Content/WwiseAudio/sub/241312720.bnk",
            "../../../Meteorite/Content/Movies/241312720.bnk",
            "../../../Meteorite/Binaries/Win64/241312720.bnk",
        ] {
            assert_eq!(bank_id(other), None, "{other}");
        }
    }

    fn in_a_pak(name: &str, bytes: &[u8]) -> Result<Vec<(u32, Vec<u8>)>> {
        let dir = std::env::temp_dir().join(format!("mjolnir-pak-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let pak = dir.join("test.pak");
        std::fs::write(&pak, bytes).unwrap();
        let found = banks_in(&pak);
        std::fs::remove_dir_all(&dir).unwrap();
        found
    }

    #[test]
    fn a_stub_carries_no_banks() {
        let stub = ue_iostore::pak::stub_for("pakchunk996-MJOLNIRBANK-RWC_P");
        assert!(in_a_pak("stub", &stub).unwrap().is_empty());
    }

    #[test]
    fn a_banks_pak_gives_up_its_banks() {
        let bank = ue_iostore::bank::sample(99);
        let pak = ue_iostore::bank::bank_pak("c", &[(99, bank.clone())]);
        assert_eq!(in_a_pak("bank", &pak).unwrap(), [(99, bank)]);
    }

    #[test]
    fn anything_else_in_a_pak_stops_the_pack() {
        let file = [("Replaced.uasset".to_string(), &b"not a bank"[..])];
        let pak = ue_iostore::pak::write_files("Meteorite/Content/Sneaky/", &file, 1);
        assert!(in_a_pak("other", &pak)
            .unwrap_err()
            .to_string()
            .contains("not a bank"));
    }

    #[test]
    fn a_shipped_bank_stops_the_pack() {
        let id = 833622567;
        let pak = ue_iostore::bank::bank_pak("c", &[(id, ue_iostore::bank::sample(id))]);
        assert!(in_a_pak("shipped", &pak)
            .unwrap_err()
            .to_string()
            .contains("ships"));
    }

    fn placed() -> serde_json::Value {
        serde_json::json!({ "blam": { "objects": [
            { "group": "machines", "tag": "objects\\mjolnir\\yoy\\1464" },
            { "group": "machines", "tag": "objects\\mjolnir\\yoy\\1464" },
            { "group": "controls", "tag": "objects\\mjolnir\\yoy\\button" },
            { "group": "scenery", "tag": "objects\\mjolnir\\yoy\\1464" },
            { "group": "scenery", "tag": "objects\\multi\\spawning\\player_spawn" },
            { "group": "machines", "tag": "levels\\b40\\devices\\lift" },
            { "group": "machines", "tag": "objects\\mjolnir\\asc\\1" },
        ] } })
    }

    #[test]
    fn only_the_maps_own_machines_and_controls_are_wanted() {
        let wanted = own_machines(&placed(), "YOY");
        assert_eq!(
            wanted.into_iter().collect::<Vec<_>>(),
            [
                "objects/mjolnir/yoy/1464-device_machine.uasset",
                "objects/mjolnir/yoy/button-device_control.uasset",
            ]
        );
    }

    #[test]
    fn an_ordinary_spawn_requires_the_maps_own_scenery_package() {
        let level = serde_json::json!({"blam": {"objects": [
            {"group": "scenery", "tag": "objects\\mjolnir\\LCK\\player_respawn"},
            {"group": "scenery", "tag": "objects\\multi\\spawning\\player_spawn"}
        ]}});
        assert_eq!(
            absent(&own_machines(&level, "LCK"), &[]),
            ["objects/mjolnir/lck/player_respawn-scenery.uasset"]
        );
        assert!(check_machines(&level, "LCK", &[]).is_err());
        assert!(check_machines(&level, "BAD", &[]).is_err());
    }

    #[test]
    fn a_map_with_no_machines_wants_nothing() {
        assert!(own_machines(&serde_json::json!({ "blam": {} }), "BGL").is_empty());
        assert!(own_machines(&serde_json::json!({}), "BGL").is_empty());
    }

    #[test]
    fn vehicle_dependencies_start_at_explicit_tags_supplied_by_this_pack() {
        let level = serde_json::json!({"blam": {"vehicles": [
            {"type": "warthog"},
            {"tag": "objects/vehicles/human/warthog/warthog"},
            {"tag": "objects/mjolnir/other/jeep"},
            {"tag": "objects/mjolnir/abc_extra/jeep"},
            {"tag": "objects\\mjolnir\\ABC\\Jeep"},
            {"tag": "objects/mjolnir/abc/jeep"}
        ]}});
        let root = "/tags/objects/mjolnir/abc/jeep-vehicle";
        let roots = vehicle_roots(&level, "ABC");
        assert_eq!(roots, BTreeSet::from([root.to_owned()]));
        // A separate vehicle pack can supply the whole tag, even under the
        // same code. One half in this pack is evidence of an incomplete pair.
        assert!(check_machines(&level, "ABC", &[]).is_ok());
        let files = [format!("meteorite/content{root}.ubulk")];
        let wanted =
            vehicle_assets(roots, "ABC", |path| files[0].ends_with(path), |_| Ok(None)).unwrap();
        assert_eq!(absent(&wanted, &files), [format!("{root}.uasset")]);
    }

    #[test]
    fn a_vehicle_needs_only_the_payload_its_wrapper_declares() {
        let root = "/tags/objects/mjolnir/abc/jeep-vehicle";
        let mut package = ue_asset::package::ZenPackage::bare_tag("vehicle", root, 0);
        package.imported_package_names.names = vec![format!("/Game{root}")];
        package.imported_package_name_numbers = vec![3];
        let wanted = vehicle_assets(
            BTreeSet::from([root.to_owned()]),
            "ABC",
            |_| true,
            |path| Ok((path == format!("{root}.uasset")).then(|| package.clone())),
        )
        .unwrap();
        assert_eq!(
            wanted,
            BTreeSet::from([format!("{root}.uasset"), format!("{root}_2.uasset")])
        );
    }

    #[test]
    fn a_vehicle_requires_its_local_turret_weapon_and_projectile() {
        let folder = "/tags/objects/mjolnir/abc/";
        let tags = [
            "jeep-vehicle",
            "jeep-model",
            "gun-vehicle",
            "gun-weapon",
            "round-projectile",
        ];
        let files: Vec<_> = tags
            .iter()
            .flat_map(|tag| ["uasset", "ubulk"].map(|ext| format!("{folder}{tag}.{ext}")))
            .collect();
        let required = |held: &[String]| {
            let mut visited = BTreeSet::new();
            let present = |path: &str| held.iter().any(|name| name == path);
            vehicle_assets(
                BTreeSet::from([format!("{folder}{}", tags[0])]),
                "ABC",
                present,
                |path| {
                    assert!(visited.insert(path.to_owned()), "cycle revisited {path}");
                    if !present(path) {
                        return Ok(None);
                    }
                    let mut imports = vec![
                        "/Game/Tags/objects/vehicles/stock-model".to_owned(),
                        "/Game/Tags/objects/mjolnir/xyz/round-projectile".to_owned(),
                        "/Game/MJOLNIR/Vehicles/ABC/BP_Turret".to_owned(),
                    ];
                    for pair in tags.windows(2) {
                        if path.ends_with(&format!("{}.uasset", pair[0])) {
                            imports.push(format!("/Game/Tags/Objects/MJOLNIR/ABC/{}", pair[1]));
                        }
                    }
                    imports.push(format!("/game{folder}{}", tags[0]));
                    let mut package = ue_asset::package::ZenPackage::bare_tag("vehicle", path, 64);
                    package.imported_package_name_numbers = vec![0; imports.len()];
                    package.imported_package_names.names = imports;
                    Ok(Some(package))
                },
            )
            .unwrap()
        };
        assert_eq!(required(&files), files.iter().cloned().collect());
        for item in &files {
            let mut held = files.clone();
            held.retain(|file| file != item);
            held.push(item.replace("/abc/", "/xyz/"));
            assert_eq!(absent(&required(&held), &held), [item.as_str()]);
        }
    }

    #[test]
    fn a_tag_no_container_holds_is_absent() {
        let wanted = own_machines(&placed(), "YOY");
        let held = "meteorite/content/mjolnir/objects/mjolnir/yoy/1464-device_machine.uasset";
        assert_eq!(
            absent(&wanted, &[held.into()]),
            ["objects/mjolnir/yoy/button-device_control.uasset"]
        );
        assert_eq!(
            absent(&wanted, &[]).len(),
            2,
            "a pack with none lacks them all"
        );
    }

    #[test]
    fn a_tags_other_assets_are_not_the_tag() {
        let wanted = own_machines(&placed(), "YOY");
        let others = ["objects/mjolnir/yoy/1464-collision_model.uasset".to_string()];
        assert_eq!(absent(&wanted, &others).len(), 2);
    }

    #[test]
    fn the_actors_that_draw_gears_and_doors_are_wanted() {
        let level = serde_json::json!({
            "gears": [{ "class": "BP_FND_Gear0_C" }, { "class": "BP_FND_Gear1_C" }],
            "doors": [{ "machines": [{ "class": "BP_WTR_Machine0_C" }] }, { "parts": [] }],
        });
        let wanted = level_actors(&level);
        assert_eq!(
            wanted.iter().map(String::as_str).collect::<Vec<_>>(),
            ["/bp_fnd_gear0.uasset", "/bp_fnd_gear1.uasset", "/bp_wtr_machine0.uasset"]
        );
        let dir = "../../../meteorite/content/mjolnir/maps/fnd/machines";
        let held = [format!("{dir}/bp_fnd_gear0.uasset"), format!("{dir}/bp_fnd_gear10.uasset")];
        assert_eq!(
            absent(&wanted, &held),
            ["/bp_fnd_gear1.uasset", "/bp_wtr_machine0.uasset"],
            "another Blueprint whose name runs on is not this one"
        );
        assert!(level_actors(&serde_json::json!({})).is_empty());
    }

    #[test]
    fn stock_crates_never_require_a_map_actor() {
        let level = serde_json::json!({"blam": {"objects": [
            {"group": "crates", "tag": "objects/props/box"},
            {"group": "crates", "tag": "objects/mjolnir/forge/tool/box"}
        ]}});
        assert!(check_machines(&level, "TST", &[]).is_ok());
        let plain = BTreeSet::from(["objects/mjolnir/tst/barrel/barrel-crate.uasset".into()]);
        let assets =
            crate_assets(&plain, "TST", |_| Ok(Some(vec!["/Game/Env/BP_Box".into()]))).unwrap();
        assert!(assets.is_empty());
    }

    #[test]
    fn a_synchronized_crate_requires_its_actor_mesh_material_and_blam_tags() {
        let tag = "objects/mjolnir/tst/deck/deck";
        let level = serde_json::json!({"blam": {"objects": [
            {"group": "crates", "tag": tag}, {"group": "crates", "tag": tag}
        ]}});
        let wanted = own_machines(&level, "TST");
        assert_eq!(wanted, BTreeSet::from([format!("{tag}-crate.uasset")]));
        assert!(check_machines(&level, "TST", &[]).is_err());
        let other = crate_assets(&wanted, "TST", |path| {
            let names = if path.ends_with("-crate.uasset") {
                vec!["/Game/MJOLNIR/Maps/TST/Machines/BP_TST_Moving"]
            } else if path.ends_with("/bp_tst_moving.uasset") {
                vec!["/Game/MJOLNIR/Maps/TST/SM_TST_Part", "/Game/Env/SM_Donor"]
            } else {
                vec!["/Game/MJOLNIR/Maps/TST/MachineMaterials/MI_Deck"]
            };
            Ok(Some(names.into_iter().map(str::to_owned).collect()))
        })
        .unwrap();
        let mut held = Vec::new();
        for kind in [
            "crate",
            "model",
            "physics_model",
            "collision_model",
            "skeleton_model",
            "model_animation_graph",
        ] {
            for ext in ["uasset", "ubulk"] {
                held.push(format!(
                    "../../../meteorite/content/tags/{tag}-{kind}.{ext}"
                ));
            }
        }
        for part in [
            "machines/bp_tst_moving",
            "sm_tst_part",
            "machinematerials/mi_deck",
        ] {
            held.push(format!(
                "../../../meteorite/content/mjolnir/maps/tst/{part}.uasset"
            ));
        }
        assert!(absent(&other, &held).is_empty());
        for item in &held {
            let mut wrong = held.clone();
            wrong.retain(|file| file != item);
            wrong.push(item.replace("/tst/", "/xyz/"));
            assert_eq!(absent(&other, &wrong).len(), 1, "missing {item}");
        }
        let no_mesh = crate_assets(&wanted, "TST", |_| {
            Ok(Some(vec!["/Game/MJOLNIR/Maps/TST/Machines/BP_New".into()]))
        });
        assert!(no_mesh
            .unwrap_err()
            .to_string()
            .contains("no synchronized meshes"));
    }

    #[test]
    fn a_conversions_machine_actors_are_packed() {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "mjolnir-pack-actors-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        std::fs::create_dir_all(dir.join("machines")).unwrap();
        let pair = |rel: &str| {
            for ext in ["utoc", "ucas"] {
                std::fs::write(dir.join(format!("{rel}.{ext}")), b"x").unwrap();
            }
        };
        pair("pakchunk997-MJOLNIRMAP-FND_P");
        pair("machines/pakchunk986-MJOLNIRMACH-FND-0C_P");
        pair("machines/pakchunk987-MJOLNIRGEAR-FND_P");
        pair("machines/pakchunk987-MJOLNIRACT-FND_P");
        pair("machines/pakchunk987-MJOLNIRGEAR-ZAN_P");
        let names: Vec<String> = containers(&dir, "FND")
            .unwrap()
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        let target = dir.canonicalize().unwrap();
        assert_eq!(target.parent().unwrap(), std::env::temp_dir().canonicalize().unwrap());
        std::fs::remove_dir_all(target).unwrap();
        assert_eq!(
            names,
            [
                "pakchunk997-MJOLNIRMAP-FND_P.utoc",
                "pakchunk986-MJOLNIRMACH-FND-0C_P.utoc",
                "pakchunk987-MJOLNIRACT-FND_P.utoc",
                "pakchunk987-MJOLNIRGEAR-FND_P.utoc",
            ]
        );
    }
}
