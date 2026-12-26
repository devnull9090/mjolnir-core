//! `mjolnir customization` -- what a player can wear and carry, read out of
//! the installed game, and the check of a look document (docs/armory.md).
//!
//! The joins and the checks are in `ue_asset::customization`; this reads the
//! tables, the Blam tags, the actors and the string table, and writes JSON.
//! Only the game's own containers are read, so what is installed beside them
//! never reaches a generated file.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use anyhow::{anyhow, bail, ensure, Context, Result};
use blam_tag::view::{Kind, Node};
use blam_tag::{Scalar, TagFile};
use clap::{Args, Subcommand};
use serde_json::{json, Value};
use ue_asset::customization as model;
use ue_asset::edit::ExportEdit;
use ue_asset::package::ZenPackage;

use crate::{index, ue, Source};

const GLOBALS: &str =
    "/Game/Tags/globals/player_model_customization-player_model_customization_globals";
const COLORS: &str = "/Game/UI/Frontend/Customization/Data/DT_ArmorColorChoices";
const WEAPONS: &str = "/Game/UI/Frontend/Customization/Data/DT_WeaponCategories";

/// The globals tag's per-area blocks and a selection's index into each, in
/// the order of `model::AREAS`. The kneepads index the paint scheme block.
const AREA_BLOCKS: [(&str, &str); 7] = [
    ("helmet selections", "helmet selection"),
    ("left shoulder selections", "left shoulder selection"),
    ("right shoulder selections", "right shoulder selection"),
    ("chest selections", "chest selection"),
    ("wrist selections", "wrist selection"),
    ("utility selections", "utility selection"),
    ("paint scheme selections", "kneepads selection"),
];

#[derive(Args)]
pub struct CustomizationArgs {
    #[command(subcommand)]
    pub command: CustomizationCommand,
}

#[derive(Subcommand)]
pub enum CustomizationCommand {
    /// Every armor set, helmet, color and weapon skin of the game as JSON:
    /// tags, network numbers, packages, names, pictures and permutations.
    Catalog(CatalogArgs),
    /// The meshes and materials each weapon skin is made of, by asset name,
    /// for the Armory's preview.
    Meshes(MeshesArgs),
    /// The game's names for the pieces, for the Hub's look pages.
    HubNames(HubNamesArgs),
    /// Which armor sets can lend or take another set's helmet, as the mask
    /// the map registry DLL takes (native/map_registry/helmet_exports.md).
    HelmetMask(HelmetMaskArgs),
    /// The model variants no table offers, with the numbers they go by in
    /// MJOLNIR matches, for the Armory.
    Extras(ExtrasArgs),
    /// The parts of the Spartan's model behind each armor number a player can
    /// have, for the HUD's victory podium.
    ArmorParts(ArmorPartsArgs),
    /// Check a look document against the game, and print the numbers it
    /// comes to. Ownership is the game's to answer and is not checked.
    Check(CheckArgs),
}

#[derive(Args)]
pub struct Game {
    #[command(flatten)]
    pub src: Source,
    /// Read Unreal's layouts from this `.usmap` instead of the bundled one.
    #[arg(long)]
    pub usmap: Option<PathBuf>,
}

#[derive(Args)]
pub struct CatalogArgs {
    #[command(flatten)]
    pub game: Game,
    /// The game build to record; read from the game's executable if omitted.
    #[arg(long)]
    pub build: Option<String>,
    /// Write the JSON here instead of printing it.
    #[arg(long)]
    pub out: Option<PathBuf>,
}

#[derive(Args)]
pub struct MeshesArgs {
    #[command(flatten)]
    pub game: Game,
    /// The game build to record; read from the game's executable if omitted.
    #[arg(long)]
    pub build: Option<String>,
    /// The file to write.
    #[arg(long, default_value = "mods/MJOLNIRArmory/Scripts/meshes.json")]
    pub out: PathBuf,
}

#[derive(Args)]
pub struct HubNamesArgs {
    #[command(flatten)]
    pub game: Game,
    /// The file to write.
    #[arg(long, default_value = "hub/src/generated/looks-catalog.json")]
    pub out: PathBuf,
}

#[derive(Args)]
pub struct HelmetMaskArgs {
    #[command(flatten)]
    pub game: Game,
    /// The file to write.
    #[arg(
        long,
        default_value = "mods/MJOLNIRLevelLoader/Scripts/helmet_mask.lua"
    )]
    pub out: PathBuf,
}

#[derive(Args)]
pub struct ExtrasArgs {
    #[command(flatten)]
    pub game: Game,
    /// The file to write.
    #[arg(long, default_value = "mods/MJOLNIRArmory/Scripts/extras.lua")]
    pub out: PathBuf,
}

#[derive(Args)]
pub struct ArmorPartsArgs {
    #[command(flatten)]
    pub game: Game,
    /// The file to write.
    #[arg(long, default_value = "mods/MJOLNIRHud/Scripts/armor_parts.lua")]
    pub out: PathBuf,
}

#[derive(Args)]
pub struct CheckArgs {
    #[command(flatten)]
    pub game: Game,
    /// The look document.
    pub look: PathBuf,
}

pub fn run(a: CustomizationArgs) -> Result<()> {
    match a.command {
        CustomizationCommand::Catalog(a) => {
            let build = build_number(&a.game.src.paks, a.build)?;
            let catalog = read(&a.game)?;
            let text = serde_json::to_string_pretty(&catalog_json(&catalog, &build))? + "\n";
            match &a.out {
                Some(path) => write(path, &text)?,
                None => print!("{text}"),
            }
            summary(&catalog);
        }
        CustomizationCommand::Meshes(a) => {
            let build = build_number(&a.game.src.paks, a.build)?;
            let catalog = read(&a.game)?;
            let (text, variants) = meshes_text(&catalog, &build).map_err(|e| anyhow!(e))?;
            write(&a.out, &text)?;
            eprintln!("{variants} weapon variants");
        }
        CustomizationCommand::HubNames(a) => {
            let names = hub_names(&read(&a.game)?);
            let lines: Vec<String> = (names.iter())
                .map(|(tag, v)| format!("{}: {v}", json!(tag)))
                .collect();
            write(&a.out, &format!("{{\n  {}\n}}\n", lines.join(",\n  ")))?;
            eprintln!("{} names", names.len());
        }
        CustomizationCommand::HelmetMask(a) => {
            let (mask, count) = helmet_mask(&read(&a.game)?)?;
            write(
                &a.out,
                &format!(
                    "-- Generated: mjolnir customization helmet-mask. The armor selections whose\n\
                 -- helmet is a mesh of its own, selection 0 in the lowest bit.\n\
                 return \"{mask}\"\n"
                ),
            )?;
            eprintln!("{count} sets can mix helmets");
        }
        CustomizationCommand::Extras(a) => {
            let (text, count) = extras_text(&read(&a.game)?);
            write(&a.out, &text)?;
            eprintln!("{count} variants no table offers");
        }
        CustomizationCommand::ArmorParts(a) => {
            let input = input(&a.game)?;
            let catalog = model::build(&input).map_err(|e| anyhow!(e))?;
            let (text, count) = armor_parts_text(&input, &catalog)?;
            write(&a.out, &text)?;
            eprintln!("{count} armor numbers");
        }
        CustomizationCommand::Check(a) => check(a)?,
    }
    Ok(())
}

fn write(path: &Path, text: &str) -> Result<()> {
    std::fs::write(path, text).with_context(|| format!("writing {}", path.display()))?;
    eprintln!("wrote {} ({} bytes)", path.display(), text.len());
    Ok(())
}

fn summary(c: &model::Catalog) {
    let pieces = || c.objects.iter().flat_map(|o| &o.pieces);
    eprintln!(
        "{} objects, {} pieces, {} numbered, {} mixable helmets, {} colors, {} hidden, {} without English",
        c.objects.len(),
        pieces().count(),
        pieces().filter(|p| p.selection.is_some()).count(),
        pieces().filter(|p| p.mixable()).count(),
        pieces().filter(|p| p.color.is_some()).count(),
        c.objects.iter().map(|o| o.hidden.len()).sum::<usize>(),
        pieces().filter(|p| p.row.name.english.is_none()).count(),
    );
}

/// The changelist in the executable's version, `2026.12.15.1174353.4-...`.
fn build_of(exe: &[u8]) -> Option<String> {
    let wide = |s: &str| {
        s.encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect::<Vec<u8>>()
    };
    let marker = wide("FileVersion\0");
    // The version resource is near the end of the file.
    let at = exe.windows(marker.len()).rposition(|w| w == marker)? + marker.len();
    let text: String = exe[at..]
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .skip_while(|c| *c == 0)
        .take_while(|c| *c != 0)
        .take(100)
        .filter_map(|c| char::from_u32(c as u32))
        .collect();
    let number = text.split('.').nth(3)?;
    (!number.is_empty() && number.bytes().all(|b| b.is_ascii_digit())).then(|| number.to_string())
}

fn build_number(paks: &Path, given: Option<String>) -> Result<String> {
    if let Some(b) = given {
        return Ok(b);
    }
    let binaries = paks.join("../../Binaries");
    for platform in ["Win64", "WinGDK"] {
        let Ok(dir) = std::fs::read_dir(binaries.join(platform)) else {
            continue;
        };
        for path in dir.filter_map(|e| Some(e.ok()?.path())) {
            if path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
            {
                if let Some(b) = std::fs::read(&path).ok().and_then(|b| build_of(&b)) {
                    return Ok(b);
                }
            }
        }
    }
    bail!("the game's build could not be read from its executable; give it with --build")
}

// --------------------------------------------------------- reading the game

struct Reader {
    index: index::Index,
    packages: ue::PackageIndex,
    oodle: Vec<PathBuf>,
    usmap: ue_asset::Usmap,
    scripts: ue_asset::zen::ScriptObjects,
    /// Blam tags by lowercase path from the `Tags` folder on.
    tags: HashMap<String, usize>,
    /// The game's string tables, by the name texts use for them.
    strings: HashMap<String, HashMap<String, String>>,
    /// Component classes met so far, and whether each draws effect shells.
    overlays: HashMap<String, bool>,
}

/// A Blueprint actor's meshes, and the asset that says which model they draw.
struct Actor {
    name: String,
    data: String,
    regions: Vec<model::Region>,
    frame: Option<model::Mesh>,
}

impl Reader {
    fn open(game: &Game) -> Result<Reader> {
        let index = index::build_shipped(&game.src.paks)?;
        let oodle = game.src.oodle_roots();
        let usmap = match &game.usmap {
            None => ue::usmap()?,
            Some(path) => {
                let bytes =
                    std::fs::read(path).with_context(|| format!("reading {}", path.display()))?;
                ue_asset::Usmap::parse(&bytes)?
            }
        };
        let scripts = crate::mesh::script_objects(&index.containers, &oodle)?;
        let packages = ue::package_index(&index.containers);
        let mut tags = HashMap::new();
        for (i, t) in index.tags.iter().enumerate() {
            let lower = t.path.to_ascii_lowercase();
            if let Some((_, rel)) = lower.split_once("/tags/") {
                tags.entry(rel.trim_end_matches(".ubulk").to_string())
                    .or_insert(i);
            }
        }
        let strings = string_tables(&game.src.paks, &oodle)?;
        Ok(Reader {
            index,
            packages,
            oodle,
            usmap,
            scripts,
            tags,
            strings,
            overlays: HashMap::new(),
        })
    }

    fn package(&self, name: &str) -> Result<ZenPackage> {
        let (ci, chunk) = self
            .packages
            .get(&name.to_ascii_lowercase())
            .with_context(|| format!("the game has no package {name}"))?;
        let c = &self.index.containers[*ci];
        let data = ue_iostore::read_chunk(c, &c.chunks[*chunk], None, &self.oodle)
            .with_context(|| format!("reading {name}"))?;
        Ok(ZenPackage::parse(&data)?)
    }

    fn export(&self, pkg: &ZenPackage, at: usize) -> Result<ExportEdit> {
        ue_asset::edit::open_export(pkg, &self.usmap, &self.scripts, at)
            .map_err(|e| anyhow!("{}: {e}", pkg.name()))
    }

    /// The package's main export, by class.
    fn asset(&self, name: &str, class: impl Fn(&str) -> bool) -> Result<(ZenPackage, ExportEdit)> {
        let pkg = self.package(name)?;
        let at = model::export_of(&pkg, &self.scripts, class)
            .with_context(|| format!("{name} holds no asset of the expected class"))?;
        let edit = self.export(&pkg, at)?;
        Ok((pkg, edit))
    }

    /// The package an object property of a package's asset names.
    fn refers(&self, pkg: &ZenPackage, edit: &ExportEdit, property: &str) -> Result<String> {
        model::object_package(pkg, &self.usmap, &edit.class, &edit.block, property)
            .with_context(|| format!("{} names no {property}", pkg.name()))
    }

    fn json(&self, pkg: &ZenPackage, edit: &ExportEdit) -> Value {
        let json = ue::Json {
            pkg,
            usmap: &self.usmap,
            scripts: &self.scripts,
        };
        json.export(&pkg.name(), edit, None)
    }

    /// A data table's rows, as `(name, values)`.
    fn table(&mut self, name: &str) -> Result<Vec<(String, Value)>> {
        let (pkg, edit) = self.asset(name, ue_asset::datatable::is_table)?;
        let table = ue::table_rows(
            &self.index.containers,
            &self.packages,
            &self.oodle,
            &pkg,
            &mut self.usmap,
            &self.scripts,
            &edit,
        )
        .map_err(|e| anyhow!("{name}: {e}"))?;
        let json = ue::Json {
            pkg: &pkg,
            usmap: &self.usmap,
            scripts: &self.scripts,
        };
        let mut out = json.export(name, &edit, Some(&table));
        let Value::Array(rows) = out["rows"].take() else {
            bail!("{name}: no rows");
        };
        Ok(rows
            .into_iter()
            .map(|mut r| (string(&r["name"]), r["values"].take()))
            .collect())
    }

    /// Every element of a Blam tag, by its path from the `Tags` folder on.
    fn tag(&self, path: &str) -> Result<Vec<Node>> {
        let at = self
            .tags
            .get(&path.to_ascii_lowercase())
            .with_context(|| format!("the game has no tag {path}"))?;
        let entry = &self.index.tags[*at];
        let bytes = self.index.read(entry, None, &self.oodle)?;
        let tag = TagFile::parse(&bytes, Some(entry.chunk.length as usize))?;
        let layout = tag.layout()?;
        let block = tag
            .read_data(&layout)
            .with_context(|| format!("{path} is not readable"))?;
        let (nodes, cut) = blam_tag::view::root_capped_budget(&layout, &block, 100_000, 4_000_000);
        ensure!(!cut, "{path} is larger than this reader takes in");
        Ok(nodes)
    }

    fn text(&self, v: &Value) -> model::Text {
        // Text without a string table is written into the row itself.
        if let Some(s) = v.as_str().or_else(|| v["source"].as_str()) {
            return model::Text {
                english: (!s.is_empty()).then(|| s.to_string()),
                key: string(&v["key"]),
                ..model::Text::default()
            };
        }
        let (table, key) = (string(&v["table"]), string(&v["key"]));
        let english = self
            .strings
            .get(&table.to_ascii_lowercase())
            .and_then(|t| t.get(&key))
            .cloned();
        model::Text {
            table,
            key,
            english,
        }
    }

    /// The meshes of a Blueprint actor, from the Blueprint it derives from
    /// where it does not set its own, and the actor they were found in.
    fn actor(&self, name: &str) -> Result<Actor> {
        let (mut name, mut data) = (name.to_string(), None);
        for _ in 0..8 {
            let pkg = self.package(&name)?;
            if let Some(at) = model::export_of(&pkg, &self.scripts, model::is_mesh_component) {
                let edit = self.export(&pkg, at)?;
                if data.is_none() {
                    data = self
                        .refers(&pkg, &edit, "MeshSynchronizationDataAsset")
                        .ok();
                }
                let regions = model::regions(&pkg, &self.usmap, &edit.class, &edit.block)
                    .map_err(|e| anyhow!("{name}: {e}"))?;
                if let Some(regions) = regions {
                    let data = data.with_context(|| format!("{name} names no model"))?;
                    let frame =
                        model::export_of(&pkg, &self.scripts, |c| c == "SkeletalMeshComponent")
                            .map(|at| {
                                let edit = self.export(&pkg, at)?;
                                model::component_mesh(&pkg, &self.usmap, &edit.class, &edit.block)
                                    .map_err(|e| anyhow!("{name}: {e}"))
                            })
                            .transpose()?
                            .flatten();
                    return Ok(Actor {
                        name,
                        data,
                        regions,
                        frame,
                    });
                }
            }
            name = model::parent_blueprint(&pkg, &self.scripts)
                .with_context(|| format!("{name} has no meshes and no parent"))?;
        }
        bail!("{name}: too many Blueprints in a row")
    }

    /// Whether a component class marks what it draws as an effect shell. The
    /// tag is on the class's default object, or on a parent's.
    fn is_overlay(&self, class: &str) -> Result<bool> {
        if class.is_empty() || class.starts_with("/Script/") {
            return Ok(false);
        }
        let mut line = Vec::new();
        let mut name = package_of(class);
        let native = loop {
            ensure!(line.len() < 8, "{class}: too many Blueprints in a row");
            let pkg = self.package(&name)?;
            let native = model::native_parent(&pkg, &self.scripts);
            let parent = model::parent_blueprint(&pkg, &self.scripts);
            line.push(pkg);
            match (native, parent) {
                (Some(native), _) => break native,
                (None, Some(parent)) => name = parent,
                (None, None) => bail!("{name} has no parent class"),
            }
        };
        for pkg in &line {
            let tags = model::component_tags(pkg, &self.usmap, &native)
                .map_err(|e| anyhow!("{}: {e}", pkg.name()))?;
            if let Some(tags) = tags {
                return Ok(tags
                    .iter()
                    .any(|t| t.eq_ignore_ascii_case(model::OVERLAY_TAG)));
            }
        }
        Ok(false)
    }

    /// Mark the effect shells among an actor's meshes.
    fn mark_overlays(&mut self, regions: &mut [model::Region]) -> Result<()> {
        let parts = (regions.iter_mut())
            .flat_map(|r| &mut r.permutations)
            .flat_map(|(_, p)| p.skeletal.iter_mut().chain(&mut p.fixed));
        for mesh in parts {
            mesh.overlay = match self.overlays.get(&mesh.class) {
                Some(known) => *known,
                None => {
                    let overlay = self.is_overlay(&mesh.class)?;
                    self.overlays.insert(mesh.class.clone(), overlay);
                    overlay
                }
            };
        }
        Ok(())
    }

    fn object(&mut self, block: &Node, tables: &[(String, String)]) -> Result<model::ObjectInput> {
        let (group, path) = reference(block, "object reference")?;
        // `/Game/Tags/<path>-<group>`; the table map names the same tag.
        let (tag, table) = tables
            .iter()
            .find(|(tag, _)| {
                tag.rsplit_once('-')
                    .is_some_and(|(p, _)| p.eq_ignore_ascii_case(&path))
            })
            .with_context(|| format!("no table for {path}"))?;
        let rows = self
            .table(table)?
            .iter()
            .map(|(_, v)| self.row(v))
            .collect();
        let fields = self.tag(tag)?;
        let mut found = Vec::new();
        models(&fields, &mut found);
        let [model] = &found[..] else {
            bail!("{path}: {} model references", found.len());
        };
        let model = format!("{model}-model");
        let (pkg, edit) = self.asset(&format!("/Game/Tags/{tag}"), |c| {
            c.ends_with("TagDataAsset")
        })?;
        let bound = self.refers(&pkg, &edit, "AssetReference")?;
        let Actor {
            name: actor,
            data,
            mut regions,
            frame,
        } = self.actor(&bound)?;
        self.mark_overlays(&mut regions)?;
        let (pkg, edit) = self.asset(&data, |c| c == "BlamMeshSynchronizationDataAsset")?;
        let drawn = self.refers(&pkg, &edit, "ModelTag")?;
        ensure!(
            drawn.eq_ignore_ascii_case(&format!("/Game/Tags/{model}")),
            "{actor} draws {drawn}, and {path} is {model}"
        );
        Ok(model::ObjectInput {
            blam_tag: tag.clone(),
            is_weapon: group == "weap",
            table: table.clone(),
            rows,
            selections: selections(block)?,
            variants: variants(&self.tag(&model)?)?,
            model,
            actor,
            regions,
            frame,
        })
    }

    fn row(&self, v: &Value) -> model::Row {
        model::Row {
            tag: string(&v["CustomizationName"]),
            package: string(&v["PackageName"]),
            per_area: v["bUsePerAreaPermutations"] == true,
            variant: string(&v["ModelVariantName"]),
            areas: model::AREAS.map(|a| string(&v["PerAreaSelections"][a])),
            name: self.text(&v["UIName"]),
            description: self.text(&v["UIDescription"]),
            image: string(&v["UIPreviewImage"]),
        }
    }
}

/// A JSON string, with the engine's `None` as nothing.
fn string(v: &Value) -> String {
    match v.as_str() {
        None | Some("None") | Some("None.None") => String::new(),
        Some(s) => s.to_string(),
    }
}

/// The package of an object path.
fn package_of(path: &str) -> String {
    path.split('.').next().unwrap_or(path).to_string()
}

fn child<'n>(nodes: &'n [Node], name: &str) -> Result<&'n Node> {
    nodes
        .iter()
        .find(|n| n.name == name)
        .with_context(|| format!("the tag has no field {name:?}"))
}

fn text(nodes: &[Node], name: &str) -> Result<String> {
    match &child(nodes, name)?.value {
        Scalar::Text(s) => Ok(s.clone()),
        Scalar::Empty => Ok(String::new()),
        other => bail!("{name:?} is {other:?}, not a name"),
    }
}

/// A reference's group and path, with the slashes package names use.
fn reference(node: &Node, name: &str) -> Result<(String, String)> {
    match &child(&node.children, name)?.value {
        Scalar::Reference { group, path } => Ok((group.clone(), path.replace('\\', "/"))),
        other => bail!("{name:?} is {other:?}, not a reference"),
    }
}

/// An object tag's own model reference, however deep its structs nest it.
fn models(nodes: &[Node], out: &mut Vec<String>) {
    for n in nodes {
        match (&n.kind, &n.value) {
            (Kind::Struct, _) => models(&n.children, out),
            (Kind::Field, Scalar::Reference { group, path })
                if n.name == "model" && group == "hlmt" && !path.is_empty() =>
            {
                out.push(path.replace('\\', "/"));
            }
            _ => {}
        }
    }
}

fn selections(object: &Node) -> Result<Vec<model::Selection>> {
    let read = |s: &Node| {
        let mut areas = [None; 7];
        for (area, (_, field)) in areas.iter_mut().zip(AREA_BLOCKS) {
            let node = child(&s.children, field)?;
            *area = match &node.value {
                Scalar::Raw(b) if b.len() == 1 => Some(b[0] as i8 as i64),
                Scalar::Int(n) | Scalar::BlockIndex(n) => Some(*n),
                other => bail!("{field:?} is {other:?}, not an index"),
            }
            .and_then(|n| usize::try_from(n).ok());
        }
        let flags = match &child(&s.children, "flags")?.value {
            Scalar::Flags { raw, .. } => *raw,
            other => bail!("the selection's flags are {other:?}"),
        };
        Ok(model::Selection {
            name: text(&s.children, "variant name or customization name")?,
            per_area: flags & 1 != 0,
            areas,
        })
    };
    child(&object.children, "selections")?
        .children
        .iter()
        .map(read)
        .collect()
}

fn area_entries(block: &Node) -> Result<Vec<model::AreaEntry>> {
    let read = |e: &Node| {
        let bits = child(&e.children, "customized bits")?;
        Ok(model::AreaEntry {
            name: text(&e.children, "selection name")?,
            bits: (bits.children.iter())
                .map(|b| {
                    let get = |name| text(&b.children, name);
                    Ok((get("region name")?, get("permutation name")?))
                })
                .collect::<Result<_>>()?,
        })
    };
    block.children.iter().map(read).collect()
}

fn variants(tag: &[Node]) -> Result<Vec<model::Variant>> {
    let read = |v: &Node| {
        let mut regions = Vec::new();
        for r in &child(&v.children, "regions")?.children {
            let permutations = &child(&r.children, "permutations")?.children;
            // The first is the one an object starts with.
            if let Some(p) = permutations.first() {
                regions.push((
                    text(&r.children, "region name")?,
                    text(&p.children, "permutation name")?,
                ));
            }
        }
        Ok(model::Variant {
            name: text(&v.children, "name")?,
            regions,
        })
    };
    child(tag, "variants")?.children.iter().map(read).collect()
}

/// Read a CSV: quoted fields may hold commas, newlines and doubled quotes.
fn csv(text: &str) -> Vec<Vec<String>> {
    let (mut rows, mut row, mut field, mut quoted) = (Vec::new(), Vec::new(), String::new(), false);
    let mut chars = text.trim_start_matches('\u{feff}').chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                chars.next();
                field.push('"');
            }
            '"' => quoted = !quoted,
            ',' if !quoted => row.push(std::mem::take(&mut field)),
            '\r' if !quoted => {}
            '\n' if !quoted => {
                row.push(std::mem::take(&mut field));
                rows.push(std::mem::take(&mut row));
            }
            c => field.push(c),
        }
    }
    if !field.is_empty() || !row.is_empty() {
        row.push(field);
        rows.push(row);
    }
    rows
}

/// A string table's source file: a header naming the columns, then a key and
/// its English on each row. The file writes a line break as `\n`.
fn string_table(text: &str) -> Option<HashMap<String, String>> {
    let rows = csv(text);
    let header = rows.first()?;
    let column = |name: &str| {
        header
            .iter()
            .position(|h| h.trim().eq_ignore_ascii_case(name))
    };
    let (key, source) = (column("Key")?, column("SourceString")?);
    Some(
        rows[1..]
            .iter()
            .filter_map(|r| Some((r.get(key)?.clone(), r.get(source)?.replace("\\n", "\n"))))
            .collect(),
    )
}

/// The string tables the game loads from its `Strings` folder, by file name,
/// which is the name its texts use.
fn string_tables(
    paks: &Path,
    oodle: &[PathBuf],
) -> Result<HashMap<String, HashMap<String, String>>> {
    let mut out = HashMap::new();
    for pak in ue_iostore::pak::load_shipped(paks)? {
        for (rel, entry) in &pak.files {
            let full = pak.full_path(rel).to_ascii_lowercase();
            let Some(name) = full
                .split_once("/strings/")
                .and_then(|(_, leaf)| leaf.strip_suffix(".csv"))
            else {
                continue;
            };
            let bytes = ue_iostore::pak::read_file(&pak, entry, None, oodle)
                .with_context(|| format!("reading {full}"))?;
            if let Some(table) = string_table(&decode(&bytes)) {
                out.entry(name.to_string()).or_insert(table);
            }
        }
    }
    Ok(out)
}

/// UTF-8, or UTF-16 by its byte order mark.
fn decode(bytes: &[u8]) -> String {
    match bytes {
        [0xff, 0xfe, rest @ ..] => {
            let units: Vec<u16> = (rest.chunks_exact(2))
                .map(|c| u16::from_le_bytes([c[0], c[1]]))
                .collect();
            String::from_utf16_lossy(&units)
        }
        _ => String::from_utf8_lossy(bytes).into_owned(),
    }
}

fn read(game: &Game) -> Result<model::Catalog> {
    model::build(&input(game)?).map_err(|e| anyhow!(e))
}

/// Everything the catalog is joined from.
fn input(game: &Game) -> Result<model::Input> {
    let mut r = Reader::open(game)?;
    let (pkg, edit) = r.asset(GLOBALS, |c| {
        c == "BlamPlayerModelCustomizationGlobalsTagDataAsset"
    })?;
    let globals = r.json(&pkg, &edit)["properties"].take();
    let pairs = |name: &str| {
        globals[name]
            .as_array()
            .with_context(|| format!("the globals have no {name}"))
    };
    let tables: Vec<(String, String)> = pairs("CustomizationDataTables")?
        .iter()
        .map(|p| {
            let tag = package_of(&string(&p["key"]));
            let tag = tag.strip_prefix("/Game/Tags/").unwrap_or(&tag);
            (tag.to_string(), package_of(&string(&p["value"])))
        })
        .collect();
    let number = |v: &Value| v.as_u64().map(|n| n as usize).context("not an index");
    let lookup = pairs("CustomizationIndicesLookup")?
        .iter()
        .map(|p| {
            // An index left out of the struct is zero.
            let of = |name| p["value"].get(name).map_or(Ok(0), number);
            let (definition, selection) = (of("CustomizationIndex")?, of("SelectionIndex")?);
            Ok((string(&p["key"]), definition, selection))
        })
        .collect::<Result<_>>()?;

    let tag = r.tag(GLOBALS.trim_start_matches("/Game/Tags/"))?;
    let mut areas: [Vec<model::AreaEntry>; 7] = Default::default();
    for (area, (block, _)) in areas.iter_mut().zip(AREA_BLOCKS) {
        *area = area_entries(child(&tag, block)?)?;
    }
    let mut objects = Vec::new();
    for o in &child(&tag, "object customization selections")?.children {
        objects.push(r.object(o, &tables)?);
    }
    ensure!(
        objects.len() == tables.len(),
        "{} objects and {} tables",
        objects.len(),
        tables.len()
    );
    let colors = r.table(COLORS)?;
    let colors = colors
        .iter()
        .map(|(row, v)| {
            let part = |c: &str| {
                let n = v["SwatchColor"][c].as_f64();
                n.with_context(|| format!("{row}: no swatch"))
            };
            Ok(model::Color {
                set: string(&v["ArmorSet"]),
                skin: string(&v["Skin"]["RowName"]),
                name: r.text(&v["DisplayName"]),
                swatch: [part("r")?, part("g")?, part("b")?, part("a")?],
                order: v["SortOrder"].as_i64().unwrap_or(0),
            })
        })
        .collect::<Result<_>>()?;
    let categories = r.table(WEAPONS)?;
    let object_names = (categories.iter())
        .map(|(_, v)| (string(&v["SubcategoryType"]), r.text(&v["Name"])))
        .collect();
    Ok(model::Input {
        objects,
        areas,
        lookup,
        colors,
        object_names,
    })
}

// ------------------------------------------------------------------ output

fn text_json(t: &model::Text) -> Value {
    json!({ "table": t.table, "key": t.key, "english": t.english })
}

fn catalog_json(c: &model::Catalog, build: &str) -> Value {
    let piece = |o: &model::Object, p: &model::Piece| {
        let mut out = json!({
            "tag": p.row.tag,
            "index": p.selection,
            "package": p.row.package,
            "name": text_json(&p.row.name),
            "description": text_json(&p.row.description),
            "image": p.row.image,
            "variant": (!p.row.per_area).then_some(&p.row.variant),
        });
        if !o.is_weapon {
            out["body"] = json!(p.body);
            out["head"] = json!(p.head);
            out["helmet_mixable"] = p.mixable().into();
            out["color"] = p.color.as_ref().map_or(Value::Null, |c| {
                json!({
                    "set": c.set,
                    "name": text_json(&c.name),
                    "swatch": c.swatch,
                    "order": c.order,
                })
            });
        }
        out
    };
    let object = |o: &model::Object| {
        json!({
            "tag": o.tag,
            "definition": o.definition,
            "name": o.name.english,
            "weapon": o.is_weapon.then_some(&o.blam_tag),
            "object": o.blam_tag,
            "model": o.model,
            "actor": o.actor,
            "table": o.table,
            "selections": o.pieces.iter().map(|p| piece(o, p)).collect::<Vec<_>>(),
            "hidden": o.hidden.iter().map(|h| json!({
                "name": h.name,
                "hidden": true,
                "variant": h.variant,
                "regions": h.regions,
            })).collect::<Vec<_>>(),
        })
    };
    json!({
        "schema_version": 1,
        "build": build,
        "objects": c.objects.iter().map(object).collect::<Vec<_>>(),
    })
}

/// A number to six places, without a trailing `.0` or a negative zero.
fn number(n: f64) -> Value {
    let n = (n * 1e6).round() / 1e6;
    if n.fract() == 0.0 && n.abs() < 1e15 {
        (n as i64).into()
    } else {
        n.into()
    }
}

fn mesh_json(m: &model::Mesh) -> Value {
    let materials: Vec<Value> = (m.materials.iter())
        .map(|m| json!({ "slot": m.slot, "asset": m.asset }))
        .collect();
    let mut out = json!({ "asset": m.asset, "class": m.class, "materials": materials });
    if m.overlay {
        out["overlay"] = true.into();
    }
    if let Some(a) = &m.attach {
        out["bone"] = a.bone.as_str().into();
        out["location"] = a.location.map(number).to_vec().into();
        out["rotation"] = a.rotation.map(number).to_vec().into();
        out["scale"] = a.scale.map(number).to_vec().into();
    }
    out
}

/// `meshes.json`, a variant to a line, and how many variants it holds.
fn meshes_text(c: &model::Catalog, build: &str) -> Result<(String, usize), String> {
    let mut count = 0;
    let mut objects = Vec::new();
    for o in c.objects.iter().filter(|o| o.is_weapon) {
        let mut variants = Vec::new();
        for p in o.pieces.iter().chain(&o.extras) {
            let parts = o.parts(p)?;
            let list = |m: &[model::Mesh]| m.iter().map(mesh_json).collect::<Vec<_>>();
            let parts = json!({ "skeletal": list(&parts.skeletal), "static": list(&parts.fixed) });
            variants.push(format!("{}:{parts}", json!(p.row.variant)));
            count += 1;
        }
        objects.push(format!(
            "{}:{{\"variants\":{{\n{}\n}}}}",
            json!(o.tag),
            variants.join(",\n")
        ));
    }
    let text = format!(
        "{{\"schema_version\":1,\"build\":{},\"objects\":{{\n{}\n}}}}\n",
        json!(build),
        objects.join(",\n")
    );
    Ok((text, count))
}

/// The mixable armor selections as 32 hex digits, and how many there are.
fn helmet_mask(c: &model::Catalog) -> Result<(String, usize)> {
    let (mut mask, mut count) = (0u128, 0);
    for object in c.objects.iter().filter(|o| !o.is_weapon) {
        for piece in (object.pieces.iter().chain(&object.extras)).filter(|p| p.mixable()) {
            let n = piece.code.expect("a mixable piece has a number");
            ensure!(n < 128, "selection {n} does not fit the mask");
            mask |= 1 << n;
            count += 1;
        }
    }
    Ok((format!("{mask:032x}"), count))
}

/// "stone_001" as a name: Stone.
fn extra_name(variant: &str) -> String {
    let word = variant.trim_end_matches(|c: char| c.is_ascii_digit() || c == '_');
    let word = if word.is_empty() { variant } else { word }.replace('_', " ");
    let mut letters = word.chars();
    let first = letters.next().map(|c| c.to_uppercase().to_string());
    first.unwrap_or_default() + letters.as_str()
}

/// `extras.lua`, and how many variants it holds. Each object's default has a
/// number too, which the game's own list does not give it.
fn extras_text(c: &model::Catalog) -> (String, usize) {
    let mut count = 0;
    let mut text = String::from(
        "-- Generated: mjolnir customization extras. The number of each object's default,\n\
         -- and the variants its model has and the game never offers, as MJOLNIR matches\n\
         -- send them (HELMET_SPARE_CODE, native/map_registry/helmet_core.h).\n\
         return {\n",
    );
    for o in &c.objects {
        let default = o.pieces.iter().find(|p| p.selection.is_none());
        let mut fields: Vec<String> = (default.and_then(|p| p.code).iter())
            .map(|code| format!("default = {code}"))
            .collect();
        for p in &o.extras {
            let part = |name: &str, on: &Option<String>| {
                (on.as_ref()).map_or(String::new(), |on| format!(", {name} = \"{on}\""))
            };
            fields.push(format!(
                "{{ variant = \"{}\", name = \"{}\", code = {}{}{} }}",
                p.row.variant,
                extra_name(&p.row.variant),
                p.code.expect("an extra has a number"),
                part("chest", &p.body),
                part("helmet", &p.head),
            ));
            count += 1;
        }
        text += &format!("    [\"{}\"] = {{ {} }},\n", o.tag, fields.join(", "));
    }
    (text + "}\n", count)
}

/// `armor_parts.lua`, and how many numbers it holds: what a player's armor
/// number puts on the Spartan's model. A number is one of the game's own
/// selections or, counted down from 127, the place of a variant in the model
/// (HELMET_SPARE_CODE in native/map_registry/helmet_core.h).
fn armor_parts_text(input: &model::Input, c: &model::Catalog) -> Result<(String, usize)> {
    let (from, object) = (input.objects.iter().zip(&c.objects))
        .find(|(_, o)| !o.is_weapon)
        .context("the game dresses no Spartan")?;
    let default = object.pieces.iter().find(|p| p.selection.is_none());
    let default = default.and_then(|p| p.code).context("no default armor")?;
    let mut rows: BTreeMap<usize, String> = BTreeMap::new();
    for p in object.pieces.iter().chain(&object.extras) {
        let tag = &p.row.tag;
        let number = p.code.with_context(|| format!("{tag} has no number"))?;
        // A color names two parts and no variant. One without a helmet of its
        // own goes on over the variant of the set it is a color of.
        let base = match &p.color {
            Some(color) if p.row.per_area && p.head.is_none() => object.piece(&color.set),
            _ => Some(p),
        };
        let variant = base.map(|b| &b.row.variant).filter(|v| !v.is_empty());
        ensure!(
            variant.is_some() || p.head.is_some(),
            "{tag} has no helmet, and no variant with one"
        );
        let part = |name: &str, on: Option<&String>| on.map(|on| format!("{name} = \"{on}\""));
        let fields = [
            part("variant", variant),
            part("body", p.body.as_ref()),
            part("head", p.head.as_ref()),
        ];
        let fields = fields.into_iter().flatten().collect::<Vec<_>>().join(", ");
        let mixes = if p.mixable() { ", mixes = true" } else { "" };
        rows.insert(number, format!("{fields}{mixes}"));
        if p.row.per_area {
            continue;
        }
        // What a variant puts on by itself has its name: wardrobe.lua, which
        // asks for the variant first, counts on it.
        for on in [&p.body, &p.head].into_iter().flatten() {
            ensure!(
                on.eq_ignore_ascii_case(&p.row.variant),
                "{tag}: the variant {} puts {on} on",
                p.row.variant
            );
        }
        let at = (from.variants.iter()).position(|v| v.name.eq_ignore_ascii_case(&p.row.variant));
        let spare = at.and_then(|at| 127usize.checked_sub(at));
        let spare = spare.filter(|n| *n >= from.selections.len());
        ensure!(
            p.selection.is_some() || spare == Some(number),
            "{tag} is {number}, and by its place in the model {spare:?}"
        );
        if let Some(spare) = spare {
            rows.entry(spare).or_insert(fields);
        }
    }
    let mut text = format!(
        "-- Generated: mjolnir customization armor-parts. What the Spartan's model wears\n\
         -- for each armor number a player can have (mjolnir_helmet_get,\n\
         -- native/map_registry/helmet_exports.md): the game's own selections, and from\n\
         -- 127 down the model's variants. The names are as Wardrobe.wear takes them. Body\n\
         -- and helmet are one piece where there is no `head`; `mixes` says the helmet can\n\
         -- go on another set, and another set's on this one. `default` is the number of a\n\
         -- player who chose none.\n\
         return {{\n    default = {default},\n"
    );
    for (number, fields) in &rows {
        text += &format!("    [{number}] = {{ {fields} }},\n");
    }
    Ok((text + "}\n", rows.len()))
}

/// Tag to name and package, for every piece and weapon with a known name.
fn hub_names(c: &model::Catalog) -> BTreeMap<String, Value> {
    let mut out = BTreeMap::new();
    for o in &c.objects {
        let mut put = |tag: &str, name: &model::Text, package: &str| {
            if let Some(name) = &name.english {
                out.insert(tag.to_string(), json!({ "name": name, "package": package }));
            }
        };
        put(&o.tag, &o.name, "");
        for p in &o.pieces {
            put(&p.row.tag, &p.row.name, &p.row.package);
        }
        for p in &o.extras {
            let name = json!({ "name": extra_name(&p.row.variant), "package": "" });
            out.insert(p.row.tag.clone(), name);
        }
    }
    out
}

// ------------------------------------------------------------------- check

/// JSON with nothing lost: an object keeps every field it was given, so a
/// field named twice is seen rather than overwritten.
#[derive(Debug, Clone, PartialEq)]
enum Raw {
    Object(Vec<(String, Raw)>),
    Text(String),
    Number(f64),
    Other,
}

impl<'de> serde::Deserialize<'de> for Raw {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Raw, D::Error> {
        struct Visitor;
        impl<'de> serde::de::Visitor<'de> for Visitor {
            type Value = Raw;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("JSON")
            }
            fn visit_map<A: serde::de::MapAccess<'de>>(
                self,
                mut map: A,
            ) -> std::result::Result<Raw, A::Error> {
                let mut fields = Vec::new();
                while let Some(field) = map.next_entry()? {
                    fields.push(field);
                }
                Ok(Raw::Object(fields))
            }
            fn visit_seq<A: serde::de::SeqAccess<'de>>(
                self,
                mut seq: A,
            ) -> std::result::Result<Raw, A::Error> {
                while seq.next_element::<Raw>()?.is_some() {}
                Ok(Raw::Other)
            }
            fn visit_str<E>(self, s: &str) -> std::result::Result<Raw, E> {
                Ok(Raw::Text(s.to_string()))
            }
            fn visit_u64<E>(self, n: u64) -> std::result::Result<Raw, E> {
                Ok(Raw::Number(n as f64))
            }
            fn visit_i64<E>(self, n: i64) -> std::result::Result<Raw, E> {
                Ok(Raw::Number(n as f64))
            }
            fn visit_f64<E>(self, n: f64) -> std::result::Result<Raw, E> {
                Ok(Raw::Number(n))
            }
            fn visit_bool<E>(self, _: bool) -> std::result::Result<Raw, E> {
                Ok(Raw::Other)
            }
            fn visit_unit<E>(self) -> std::result::Result<Raw, E> {
                Ok(Raw::Other)
            }
        }
        d.deserialize_any(Visitor)
    }
}

/// The fields of an object: each at most once, and only those allowed.
fn fields(raw: Raw, what: &str, allowed: &[&str]) -> Result<HashMap<String, Raw>> {
    let Raw::Object(list) = raw else {
        bail!("{what} is not an object");
    };
    let mut out = HashMap::new();
    for (name, value) in list {
        ensure!(
            allowed.contains(&name.as_str()),
            "{what} has an unknown field {:?}",
            name.chars().take(40).collect::<String>()
        );
        ensure!(
            out.insert(name.clone(), value).is_none(),
            "{what}.{name} is there twice"
        );
    }
    Ok(out)
}

fn string_of(raw: Raw, what: &str) -> Result<String> {
    match raw {
        Raw::Text(s) => Ok(s),
        _ => bail!("{what} is not a string"),
    }
}

/// A version 1 look document, clean.
fn parse_look(text: &[u8]) -> Result<model::Look> {
    let raw: Raw = serde_json::from_slice(text).context("the look is not JSON")?;
    let mut root = fields(raw, "the look", &["schema_version", "armor", "weapons"])?;
    ensure!(
        root.remove("schema_version") == Some(Raw::Number(1.0)),
        "the look is not schema_version 1"
    );
    let mut look = model::Look::default();
    if let Some(armor) = root.remove("armor") {
        let mut armor = fields(armor, "armor", &["set", "helmet", "color"])?;
        let set = armor.remove("set").context("armor.set is missing")?;
        let helmet = armor.remove("helmet").map(|h| string_of(h, "armor.helmet"));
        look.armor = Some((string_of(set, "armor.set")?, helmet.transpose()?));
        look.color = (armor.remove("color").map(|c| string_of(c, "armor.color"))).transpose()?;
    }
    if let Some(weapons) = root.remove("weapons") {
        let Raw::Object(list) = weapons else {
            bail!("weapons is not an object");
        };
        look.weapons = list
            .into_iter()
            .map(|(weapon, skin)| Ok((weapon, string_of(skin, "a weapon's skin")?)))
            .collect::<Result<_>>()?;
    }
    look.clean().map_err(|e| anyhow!(e.join("\n")))
}

fn check(a: CheckArgs) -> Result<()> {
    let bytes = std::fs::read(&a.look).with_context(|| format!("reading {}", a.look.display()))?;
    let look = parse_look(&bytes)?;
    let catalog = read(&a.game)?;
    let r = model::resolve(&catalog, &look).map_err(|e| anyhow!(e.join("\n")))?;
    let pair = |(definition, selection): (usize, usize)| json!({ "definition": definition, "selection": selection });
    let out = json!({
        "look": look.canonical(),
        "pairs": r.pairs.iter().copied().map(pair).collect::<Vec<_>>(),
        "helmet": r.helmet.map(pair),
        "defaults": r.defaults,
        "packages": r.packages,
    });
    println!("{}", serde_json::to_string_pretty(&out)?);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_look_is_read_strictly() {
        let set = r#""armor":{"set":"Blam.Customization.A.B"}"#;
        let good = format!(r#"{{ {set}, "schema_version": 1 }}"#);
        let look = parse_look(good.as_bytes()).unwrap();
        assert_eq!(look.canonical(), format!(r#"{{{set},"schema_version":1}}"#));
        let own =
            r##"{"armor":{"color":"#12ab9f","set":"Blam.Customization.A.B"},"schema_version":1}"##;
        assert_eq!(parse_look(own.as_bytes()).unwrap().canonical(), own);
        for (bad, why) in [
            ("[1]", "not an object"),
            ("{", "not JSON"),
            (r#"{"schema_version":1}"#, "empty"),
            (r#"{"schema_version":1,"weapons":{}}"#, "empty"),
            (&format!("{{{set}}}"), "schema_version"),
            (
                &format!(r#"{{{set},"schema_version":2}}"#),
                "schema_version",
            ),
            (
                &format!(r#"{{{set},"schema_version":"1"}}"#),
                "schema_version",
            ),
            (
                &format!(r#"{{{set},"schema_version":1,"x":1}}"#),
                "unknown field",
            ),
            (&format!(r#"{{{set},{set},"schema_version":1}}"#), "twice"),
            (r#"{"schema_version":1,"armor":null}"#, "not an object"),
            (
                r##"{"schema_version":1,"armor":{"set":"Blam.Customization.A.B","color":"#FF0000"}}"##,
                "not a color",
            ),
            (r#"{"schema_version":1,"armor":{}}"#, "missing"),
            (
                r#"{"schema_version":1,"armor":{"set":"Blam.Customization.A.B","helmet":null}}"#,
                "not a string",
            ),
            (
                r#"{"schema_version":1,"armor":{"set":"/Game/A.A"}}"#,
                "customization name",
            ),
            (
                r#"{"schema_version":1,"weapons":{"Blam.Customization.A":"Blam.Customization.A.B","Blam.Customization.A":"Blam.Customization.A.C"}}"#,
                "twice",
            ),
            (
                r#"{"schema_version":1,"weapons":["Blam.Customization.A"]}"#,
                "not an object",
            ),
        ] {
            let e = format!("{:#}", parse_look(bad.as_bytes()).unwrap_err());
            assert!(e.contains(why), "{bad}: {e}");
        }
    }

    #[test]
    fn a_string_table_reads_quoted_fields() {
        let t = string_table(
            "\u{feff}Key,SourceString,Comment\r\n\"a\",\"One, \"\"two\"\"\",x\r\nb,\"L1\\nL2\",\r\nc,\"in\nline\"",
        )
        .unwrap();
        assert_eq!(t["a"], "One, \"two\"");
        assert_eq!(t["b"], "L1\nL2");
        assert_eq!(t["c"], "in\nline");
        assert!(string_table("x,y\n1,2").is_none());
        assert_eq!(decode(&[0xff, 0xfe, b'K', 0]), "K");
    }

    #[test]
    fn the_build_comes_from_the_version_resource() {
        let wide = |s: &str| {
            s.encode_utf16()
                .flat_map(u16::to_le_bytes)
                .collect::<Vec<u8>>()
        };
        let mut exe = b"MZ junk".to_vec();
        exe.extend(wide(
            "FileVersion\0\u{0}2026.12.15.1174353.4-Rel\0ProductVersion",
        ));
        assert_eq!(build_of(&exe).as_deref(), Some("1174353"));
        assert_eq!(build_of(&wide("FileVersion\0\u{0}5.5.4.x\0")), None);
        assert_eq!(build_of(b"MZ"), None);
    }

    #[test]
    fn only_effect_shells_are_marked() {
        let mut mesh = model::Mesh {
            asset: "/Game/A.A".into(),
            class: "/Game/B.B_C".into(),
            materials: vec![],
            attach: None,
            overlay: false,
        };
        assert_eq!(mesh_json(&mesh).get("overlay"), None);
        mesh.overlay = true;
        assert_eq!(mesh_json(&mesh)["overlay"], true);
    }

    #[test]
    fn an_extra_is_named_by_its_variant() {
        for (variant, name) in [
            ("stone_001", "Stone"),
            ("two_words_2", "Two words"),
            ("001", "001"),
        ] {
            assert_eq!(extra_name(variant), name);
        }
    }

    /// A Spartan with a default, a set in one piece, one with a helmet of its
    /// own, a color of each, and a variant no table offers.
    fn spartan() -> model::Input {
        const TAG: &str = "Blam.Customization.Trooper";
        let region = |name: &str, permutations: &[&str]| model::Region {
            name: name.into(),
            permutations: (permutations.iter())
                .map(|p| {
                    let mesh = model::Mesh {
                        asset: format!("/Game/{name}/{p}.{p}"),
                        class: String::new(),
                        materials: vec![],
                        attach: None,
                        overlay: false,
                    };
                    let skeletal = vec![mesh];
                    (
                        p.to_string(),
                        model::Parts {
                            skeletal,
                            ..Default::default()
                        },
                    )
                })
                .collect(),
        };
        let variant = |name: &str| model::Variant {
            name: name.into(),
            regions: vec![("body".into(), name.into()), ("head".into(), name.into())],
        };
        let set = |leaf: &str, variant: &str| model::Row {
            tag: format!("{TAG}.{leaf}"),
            variant: variant.into(),
            ..Default::default()
        };
        // The helmet and the chest are the first and the fourth area.
        let color = |leaf: &str, area: &str| {
            let mut row = set(leaf, "");
            row.per_area = true;
            (row.areas[0], row.areas[3]) = (area.into(), area.into());
            row
        };
        let selection = |name: &str, area: Option<usize>| {
            let mut areas = [None; 7];
            (areas[0], areas[3]) = (area, area);
            model::Selection {
                name: name.into(),
                per_area: area.is_some(),
                areas,
            }
        };
        let entry = |name: &str, region: &str| model::AreaEntry {
            name: name.into(),
            bits: vec![(region.into(), format!("{name}_001"))],
        };
        let mut areas: [Vec<model::AreaEntry>; 7] = Default::default();
        areas[0] = vec![entry("red", "head"), entry("old_red", "head")];
        areas[3] = vec![entry("red", "body"), entry("old_red", "body")];
        let of = |skin: &str, set: &str| model::Color {
            set: format!("{TAG}.{set}"),
            skin: format!("{TAG}.{skin}"),
            ..Default::default()
        };
        model::Input {
            objects: vec![model::ObjectInput {
                rows: vec![
                    set("Default", "default"),
                    set("Old_001", "old_001"),
                    set("Set_001", "set_001"),
                    color("Red_001", "red"),
                    color("OldRed_001", "old_red"),
                ],
                selections: vec![
                    selection("old_001", None),
                    selection("set_001", None),
                    selection("red", Some(0)),
                    selection("old_red", Some(1)),
                ],
                variants: ["default", "old_001", "set_001", "stone_001"]
                    .map(variant)
                    .to_vec(),
                regions: vec![
                    region(
                        "body",
                        &[
                            "default",
                            "old_001",
                            "Set_001",
                            "Red_001",
                            "old_red_001",
                            "stone_001",
                        ],
                    ),
                    region("head", &["default", "Set_001", "Red_001", "stone_001"]),
                ],
                ..Default::default()
            }],
            areas,
            lookup: ["Old_001", "Set_001", "Red_001", "OldRed_001"]
                .iter()
                .enumerate()
                .map(|(i, leaf)| (format!("{TAG}.{leaf}"), 0, i))
                .collect(),
            colors: vec![of("Red_001", "Default"), of("OldRed_001", "Old_001")],
            object_names: vec![],
        }
    }

    #[test]
    fn every_armor_number_has_its_parts() {
        let text = |input: &model::Input| {
            let catalog = model::build(input).unwrap();
            let mask = u128::from_str_radix(&helmet_mask(&catalog).unwrap().0, 16).unwrap();
            armor_parts_text(input, &catalog).map(|(text, count)| (text, count, mask))
        };
        let (lua, count, mask) = text(&spartan()).unwrap();
        let rows = lua.split_once("return {\n").unwrap().1;
        assert_eq!(
            rows,
            r#"    default = 127,
    [0] = { variant = "old_001", body = "old_001" },
    [1] = { variant = "set_001", body = "Set_001", head = "Set_001", mixes = true },
    [2] = { body = "Red_001", head = "Red_001", mixes = true },
    [3] = { variant = "old_001", body = "old_red_001" },
    [124] = { variant = "stone_001", body = "stone_001", head = "stone_001", mixes = true },
    [125] = { variant = "set_001", body = "Set_001", head = "Set_001" },
    [126] = { variant = "old_001", body = "old_001" },
    [127] = { variant = "default", body = "default", head = "default", mixes = true },
}
"#
        );
        assert_eq!(count, 8);
        assert_eq!(mask, 1 << 1 | 1 << 2 | 1 << 124 | 1 << 127, "the same sets");

        // A color in one piece needs the variant of its set.
        let mut lone = spartan();
        lone.colors.pop();
        assert!(text(&lone).unwrap_err().to_string().contains("OldRed_001"));
        // And a variant's parts have its name.
        let mut odd = spartan();
        odd.objects[0].variants[2].regions[1].1 = "red_001".into();
        assert!(text(&odd)
            .unwrap_err()
            .to_string()
            .contains("set_001 puts Red_001"));
    }

    #[test]
    fn numbers_are_short() {
        let of = |n: f64| number(n).to_string();
        assert_eq!(of(1.0), "1");
        assert_eq!(of(-0.0), "0");
        assert_eq!(of(-0.1234567891), "-0.123457");
    }

    fn node(kind: Kind, name: &str, value: Scalar, children: Vec<Node>) -> Node {
        Node {
            kind,
            name: name.into(),
            type_name: String::new(),
            offset: 0,
            size: 0,
            value,
            options: vec![],
            block_name: None,
            max_count: None,
            count: None,
            first: 0,
            index_target: None,
            children,
        }
    }

    #[test]
    fn the_globals_tag_reads_by_field_name() {
        let field = |name: &str, value| node(Kind::Field, name, value, vec![]);
        let name = |field_name: &str, s: &str| field(field_name, Scalar::Text(s.into()));
        let mut one = vec![
            name("variant name or customization name", "red"),
            field(
                "flags",
                Scalar::Flags {
                    raw: 1,
                    set: vec![],
                },
            ),
        ];
        for (i, (_, f)) in AREA_BLOCKS.iter().enumerate() {
            let pick = if i == 0 { 39 } else { 0xff };
            one.push(field(f, Scalar::Raw(vec![pick])));
        }
        let element = |children| node(Kind::Element, "[0]", Scalar::Empty, children);
        let block = |name: &str, children| node(Kind::Block, name, Scalar::Empty, children);
        let object = element(vec![block("selections", vec![element(one)])]);
        let read = selections(&object).unwrap();
        assert!(read[0].per_area);
        assert_eq!(read[0].areas[..2], [Some(39), None]);
        assert!(selections(&element(vec![])).is_err());

        let permutation = |p: &str| element(vec![name("permutation name", p)]);
        let region = element(vec![
            name("region name", "head"),
            block("permutations", vec![permutation("a"), permutation("b")]),
        ]);
        let variant = element(vec![name("name", "v"), block("regions", vec![region])]);
        let read = variants(&[block("variants", vec![variant])]).unwrap();
        assert_eq!(read[0].regions, [("head".to_string(), "a".to_string())]);

        let hlmt = Scalar::Reference {
            group: "hlmt".into(),
            path: "a\\b".into(),
        };
        let inner = node(
            Kind::Struct,
            "object",
            Scalar::Empty,
            vec![field("model", hlmt)],
        );
        let mut found = Vec::new();
        models(
            &[node(Kind::Struct, "item", Scalar::Empty, vec![inner])],
            &mut found,
        );
        assert_eq!(found, ["a/b"]);
    }
}
