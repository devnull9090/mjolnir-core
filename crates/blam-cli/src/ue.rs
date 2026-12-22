//! `mjolnir ue` — read and edit the properties of any cooked Unreal package,
//! not just a tag: a material instance's parameters, a data asset's fields,
//! a component template's settings.
//!
//! `get` flattens an export's property block to `path = value` rows; `set`
//! changes one value by path and writes the package into an override
//! container the game loads in front of the shipped one (the `_P` sibling
//! model every other override here uses). The block goes through the
//! lossless encoder in `ue_asset::props`, so every byte the cook wrote and
//! this command did not touch comes back as it was — including the class's
//! native tail after the properties. `set` cannot retarget an object
//! reference; `clone` repoints a whole imported package, keeping its leaf name.

use std::path::PathBuf;

use anyhow::{bail, Context, Result};
use clap::{Args, Subcommand};

use ue_asset::props::Val;
use ue_asset::usmap::PropType;

use crate::Source;

#[derive(Args)]
pub struct UeArgs {
    #[command(subcommand)]
    pub command: UeCommand,
}

#[derive(Subcommand)]
pub enum UeCommand {
    /// List an export's properties as `path = value` rows; a data table's
    /// rows follow, as `[row].path = value`.
    Get(GetArgs),
    /// Read every data table: decode each one's rows, encode them again and
    /// count the tables that come back byte for byte; with `--out-dir`, also
    /// write each as JSON.
    Tables(TablesArgs),
    /// Set one property by path and write an override container.
    Set(SetArgs),
    /// Overwrite bytes of a package at given offsets, checking what was
    /// there first, and write an override container: for natively
    /// serialized data the property codec does not model (a Niagara
    /// system's fixed bounds).
    Patch(PatchArgs),
    /// Decode and re-encode every export of the packages matching a
    /// substring, counting the ones that come back byte for byte.
    Roundtrip(RoundtripArgs),
    /// Add a button to a menu widget (the main menu by default) that opens
    /// one of our screens, and write the menu into an override container.
    MenuButton(MenuButtonArgs),
    /// Print a Blueprint function's bytecode, statement by statement.
    Disasm(DisasmArgs),
    /// Re-encode a cooked container's packages from stock UE 5.5's property
    /// layout into the game's, and write the changed ones as an override.
    Retarget(RetargetArgs),
    /// Print matching property rows of every export of a class across the
    /// packages matching a substring: which material instances expose a
    /// `Detail` parameter, which data assets carry a field.
    Scan(ScanArgs),
    /// Copy a shipped package under a path of our own, optionally repointing
    /// the packages it imports and setting properties, and write it as a
    /// brand-new package in an addition container. Nothing shipped changes:
    /// a material instance of our own can sit on textures of our own.
    Clone(CloneArgs),
}

#[derive(Args)]
pub struct MenuButtonArgs {
    #[command(flatten)]
    pub src: Source,
    /// The menu widget's package.
    #[arg(long, default_value = "ui/Frontend/MainMenu/Widgets/WBP_MainMenu")]
    pub package: String,
    /// The new button's name (also its class variable's).
    #[arg(long, default_value = "MultiplayerButton")]
    pub name: String,
    /// Its label.
    #[arg(long, default_value = "MULTIPLAYER")]
    pub label: String,
    /// The button to copy; the new one goes right after it.
    #[arg(long, default_value = "RemixButton")]
    pub template: String,
    /// The widget class the button opens.
    #[arg(
        long,
        default_value = "/Game/MJOLNIR/UI/WBP_MJOLNIRLobby.WBP_MJOLNIRLobby_C"
    )]
    pub opens: String,
    /// A substring of the class path in the menu's own push to copy.
    #[arg(long, default_value = "WBP_CustomizationCategoryMenu")]
    pub push_like: String,
    /// Directory to write the container into.
    #[arg(long, default_value = ".")]
    pub out_dir: PathBuf,
    /// Container name (`_P` is added when missing).
    #[arg(long, default_value = "pakchunk985-MJOLNIRMENU_P")]
    pub container: String,
}

#[derive(Args)]
pub struct DisasmArgs {
    #[command(flatten)]
    pub src: Source,
    /// The package, as `/Game/...` or a substring of its path.
    #[arg(long)]
    pub package: String,
    /// The function export, by index or name.
    #[arg(long)]
    pub export: String,
}

#[derive(Args)]
pub struct GetArgs {
    #[command(flatten)]
    pub src: Source,
    /// The package, as `/Game/...` or a substring of its path.
    #[arg(long)]
    pub package: String,
    /// Which export; the first with a script class when omitted.
    #[arg(long)]
    pub export: Option<usize>,
    /// Only rows whose path contains this.
    #[arg(long)]
    pub filter: Option<String>,
    /// Print the export as JSON instead, a data table's rows included.
    #[arg(long, conflicts_with = "filter")]
    pub json: bool,
}

#[derive(Args)]
pub struct TablesArgs {
    #[command(flatten)]
    pub src: Source,
    /// Packages whose path contains this (case-insensitive); all of them
    /// when omitted, which takes a couple of minutes.
    #[arg(long, default_value = "")]
    pub package: String,
    /// Write each table here as `<table>.json`.
    #[arg(long)]
    pub out_dir: Option<PathBuf>,
}

#[derive(Args)]
pub struct SetArgs {
    #[command(flatten)]
    pub src: Source,
    /// The package, as `/Game/...` or a substring of its path.
    #[arg(long)]
    pub package: String,
    /// Which export; the first with a script class when omitted.
    #[arg(long)]
    pub export: Option<usize>,
    /// The property path, e.g. `ScalarParameterValues[0].ParameterValue`.
    /// Repeat with `--value` to set several in one container.
    #[arg(long, required = true)]
    pub field: Vec<String>,
    /// The new value as text, one per `--field`.
    #[arg(long, required = true)]
    pub value: Vec<String>,
    /// Directory to write the container into.
    #[arg(long, default_value = ".")]
    pub out_dir: PathBuf,
    /// Container name (the game needs a `_P` suffix to treat it as an
    /// override; it is added when missing).
    #[arg(long, default_value = "pakchunk996-MJOLNIRUE_P")]
    pub name: String,
}

#[derive(Args)]
pub struct PatchArgs {
    #[command(flatten)]
    pub src: Source,
    /// The package, as `/Game/...` or a substring of its path.
    #[arg(long)]
    pub package: String,
    /// `offset:old-hex:new-hex`, offset in bytes into the package (decimal
    /// or 0x), old and new the same length. Repeat for several.
    #[arg(long, required = true)]
    pub edit: Vec<String>,
    /// Directory to write the container into.
    #[arg(long, default_value = ".")]
    pub out_dir: PathBuf,
    /// Container name (`_P` is added when missing).
    #[arg(long, default_value = "pakchunk996-MJOLNIRUE_P")]
    pub name: String,
}

#[derive(Args)]
pub struct RetargetArgs {
    /// Directory holding the cooked container and a `global.utoc` (the
    /// cook's staged `Paks` folder, or the game's).
    #[arg(long)]
    pub paks: PathBuf,
    /// Path to `oo2core_*_win64.dll`, or a directory containing one.
    #[arg(long, env = "OODLE")]
    pub oodle: Option<PathBuf>,
    /// The container whose packages to re-encode, by file stem (e.g.
    /// `pakchunk988-Windows`).
    #[arg(long)]
    pub container: String,
    /// Only exports of these classes; the rest of a package is kept as
    /// cooked.
    #[arg(long, value_delimiter = ',', default_value = "Material")]
    pub classes: Vec<String>,
    /// Directory to write the override container into.
    #[arg(long, default_value = ".")]
    pub out_dir: PathBuf,
    /// Output container name: an override (`_P` is added when missing), or
    /// with `--rewrite` the whole container's file stem.
    #[arg(long)]
    pub name: String,
    /// Write the whole container again, every chunk (its shader library
    /// too) with the re-encoded packages in place, instead of an override.
    /// A container keeps its shader library by the chunk number in its
    /// name, and a hub-mounted container is a `_P` itself, so an override
    /// beside it would tie with it; the cook rewrites its staged containers
    /// this way (tools/ue/cook.ps1).
    #[arg(long)]
    pub rewrite: bool,
    /// Re-encode a container even though it looks like one this command
    /// already wrote (not one compressed block).
    #[arg(long)]
    pub force: bool,
    /// Print every dropped property, not just the per-package summary.
    #[arg(long)]
    pub verbose: bool,
}

#[derive(Args)]
pub struct RoundtripArgs {
    #[command(flatten)]
    pub src: Source,
    /// Packages whose path contains this.
    #[arg(long)]
    pub filter: String,
    /// Stop after this many packages.
    #[arg(long, default_value_t = 500)]
    pub limit: usize,
}

#[derive(Args)]
pub struct ScanArgs {
    #[command(flatten)]
    pub src: Source,
    /// Packages whose path contains this (case-insensitive); empty for all.
    #[arg(long, default_value = "")]
    pub package: String,
    /// Only exports of this script class (e.g. `MaterialInstanceConstant`).
    #[arg(long)]
    pub class: String,
    /// Only rows whose path or value contains this (case-insensitive).
    #[arg(long)]
    pub filter: Option<String>,
    /// Stop after this many matching packages; 0 for no limit.
    #[arg(long, default_value_t = 0)]
    pub limit: usize,
    /// Only the package name and the number of matching rows.
    #[arg(long)]
    pub count: bool,
}

#[derive(Args)]
pub struct CloneArgs {
    #[command(flatten)]
    pub src: Source,
    /// The shipped package to copy, as `/Game/...` or a substring.
    #[arg(long)]
    pub package: String,
    /// The new package path (`/Game/MJOLNIR/BGL/MI_Ground`). Its leaf names
    /// the main export, as the donor's leaf named the donor's.
    #[arg(long = "as", value_name = "PATH")]
    pub new_name: String,
    /// Repoint an imported package: `OLD=NEW`, both full package paths. The
    /// object names inside must match (the import map refers to objects by
    /// name hash), so a texture clone keeps the texture's leaf name.
    #[arg(long = "reimport", value_name = "OLD=NEW")]
    pub reimports: Vec<String>,
    /// Which export to edit with `--field`; the first with a script class
    /// when omitted.
    #[arg(long)]
    pub export: Option<usize>,
    /// A property path to set, paired with `--value`; repeatable.
    #[arg(long)]
    pub field: Vec<String>,
    #[arg(long)]
    pub value: Vec<String>,
    /// Directory to write the container into.
    #[arg(long, default_value = ".")]
    pub out_dir: PathBuf,
    /// Container name (`_P` is added when missing).
    #[arg(long, default_value = "pakchunk995-MJOLNIRASSET_P")]
    pub name: String,
    /// Add to a container written by an earlier `clone` with the same name
    /// instead of replacing it: the packages already there are kept.
    #[arg(long)]
    pub append: bool,
}

pub fn run(a: UeArgs) -> Result<()> {
    match a.command {
        UeCommand::Get(a) => get(a),
        UeCommand::Tables(a) => tables(a),
        UeCommand::Set(a) => set(a),
        UeCommand::Patch(a) => patch(a),
        UeCommand::Roundtrip(a) => roundtrip(a),
        UeCommand::MenuButton(a) => menu_button(a),
        UeCommand::Disasm(a) => disasm(a),
        UeCommand::Retarget(a) => retarget(a),
        UeCommand::Scan(a) => scan(a),
        UeCommand::Clone(a) => clone(a),
    }
}

/// The bundled usmap with the layouts later builds changed put over it.
pub(crate) fn usmap() -> Result<ue_asset::Usmap> {
    let mut usmap = crate::mesh::usmap()?;
    ue_asset::cu5::apply(&mut usmap);
    Ok(usmap)
}

/// Where each package lives, by lowercase name. The first container to name
/// one wins, as it does for the game.
pub(crate) type PackageIndex = std::collections::HashMap<String, (usize, usize)>;

pub(crate) fn package_index(containers: &[ue_iostore::Container]) -> PackageIndex {
    let mut index = PackageIndex::new();
    for (ci, c) in containers.iter().enumerate() {
        for (rel, chunk) in &c.files {
            let full = c.full_path(rel);
            if !(full.ends_with(".uasset") || full.ends_with(".umap")) {
                continue;
            }
            if let Some(name) = ue_asset::level::package_name_of(&full) {
                index
                    .entry(name.to_ascii_lowercase())
                    .or_insert((ci, *chunk));
            }
        }
    }
    index
}

/// A data table's rows, and the name of the schema they are in: `usmap`
/// gains it when the row struct is a user-defined one.
pub(crate) fn table_rows(
    containers: &[ue_iostore::Container],
    index: &PackageIndex,
    oodle: &[PathBuf],
    pkg: &ue_asset::package::ZenPackage,
    usmap: &mut ue_asset::Usmap,
    scripts: &ue_asset::zen::ScriptObjects,
    edit: &ue_asset::edit::ExportEdit,
) -> std::result::Result<(String, Vec<ue_asset::datatable::Row>), String> {
    let mut load = |name: &str| {
        let (ci, chunk) = index
            .get(&name.to_ascii_lowercase())
            .ok_or_else(|| format!("no package {name}"))?;
        let c = &containers[*ci];
        ue_iostore::read_chunk(c, &c.chunks[*chunk], None, oodle).map_err(|e| e.to_string())
    };
    let row_struct = ue_asset::datatable::row_struct(pkg, usmap, scripts, edit, &mut load)?;
    let rows = ue_asset::datatable::decode_exact(usmap, &row_struct, &edit.tail)
        .map_err(|e| format!("{row_struct}: {e}"))?;
    Ok((row_struct, rows))
}

/// Turns decoded values into JSON a person or a script can read: names,
/// enum entries and object references by name rather than by index.
pub(crate) struct Json<'a> {
    pub(crate) pkg: &'a ue_asset::package::ZenPackage,
    pub(crate) usmap: &'a ue_asset::Usmap,
    pub(crate) scripts: &'a ue_asset::zen::ScriptObjects,
}

impl Json<'_> {
    /// The object an `FPackageIndex` refers to. An import's object is known
    /// by hash only; it is almost always the one the package is named for.
    fn object(&self, index: i32) -> serde_json::Value {
        if index == 0 {
            return serde_json::Value::Null;
        }
        if index > 0 {
            let export = self.pkg.export_map.get(index as usize - 1);
            return export
                .map(|e| format!("export:{}", self.pkg.mapped_name(e.name_index, e.name_number)))
                .into();
        }
        if let Some(t) = ue_asset::tagwrap::resolve_import(self.pkg, index) {
            let leaf = t.package.rsplit('/').next().unwrap_or("").to_string();
            for name in [leaf.clone(), format!("{leaf}_C")] {
                if ue_asset::package::public_export_hash(&name) == t.object_hash {
                    return format!("{}.{name}", t.package).into();
                }
            }
            return format!("{}#{:016x}", t.package, t.object_hash).into();
        }
        let id = self.pkg.import_map.get(-(index + 1) as usize);
        match id.and_then(|id| self.scripts.paths.get(id)) {
            Some(path) => path.clone().into(),
            None => format!("import {}", -(index + 1)).into(),
        }
    }

    fn block(&self, class: &str, block: &ue_asset::props::Block) -> serde_json::Value {
        let mut out = serde_json::Map::new();
        for (slot, value) in &block.values {
            let Some((_, prop)) = self.usmap.resolve(class, *slot) else {
                continue;
            };
            let mut name = ue_asset::user_types::authored_name(&prop.name).to_string();
            if out.contains_key(&name) {
                name = prop.name.clone();
            }
            if prop.array_dim > 1 {
                // `slot` counts from the class; the element index is how far
                // it is from the first slot that resolves to this property.
                let first = (0..*slot)
                    .rev()
                    .take_while(|s| {
                        self.usmap
                            .resolve(class, *s)
                            .is_some_and(|(_, p)| std::ptr::eq(p, prop))
                    })
                    .count();
                name = format!("{name}[{first}]");
            }
            out.insert(name, self.value(&prop.ty, value));
        }
        out.into()
    }

    fn enum_entry(&self, name: &str, value: i64) -> serde_json::Value {
        self.usmap
            .enums
            .get(name)
            .and_then(|e| e.iter().find(|(v, _)| *v == value))
            .map(|(_, n)| n.clone().into())
            .unwrap_or_else(|| value.into())
    }

    fn value(&self, ty: &PropType, v: &Val) -> serde_json::Value {
        use serde_json::{json, Value};
        let names = &self.pkg.names.names;
        let text = || Value::String(ue_asset::edit::value_text(names, Some(ty), v));
        match (ty, v) {
            (PropType::Enum(_, name), _) => {
                let n = match v {
                    Val::Zeroed => Some(0),
                    Val::Byte(n) => Some(*n as i64),
                    Val::Int8(n) => Some(*n as i64),
                    Val::Int16(n) => Some(*n as i64),
                    Val::UInt16(n) => Some(*n as i64),
                    Val::Int(n) => Some(*n as i64),
                    Val::UInt32(n) => Some(*n as i64),
                    Val::Int64(n) => Some(*n),
                    _ => None,
                };
                n.map_or_else(text, |n| self.enum_entry(name, n))
            }
            // A single-name wrapper reads better as the name itself.
            (PropType::Struct(name), Val::Struct(b)) if name == "GameplayTag" => {
                match b.values.first() {
                    Some((_, Val::Name(n))) => ue_asset::edit::name_text(names, *n).into(),
                    _ => "None".into(),
                }
            }
            (PropType::Struct(name), Val::Struct(b)) => self.block(name, b),
            (PropType::Struct(name), Val::Native(b)) => match (name.as_str(), b.len()) {
                ("LinearColor", 16) => {
                    let f = |i: usize| f32::from_le_bytes(b[i * 4..][..4].try_into().unwrap());
                    json!({"r": f(0), "g": f(1), "b": f(2), "a": f(3)})
                }
                // Stored as the packed DWORD, blue first.
                ("Color", 4) => json!({"r": b[2], "g": b[1], "b": b[0], "a": b[3]}),
                ("GameplayTagContainer", _) => b[4..]
                    .chunks_exact(8)
                    .map(|c| {
                        let part = |i: usize| u32::from_le_bytes(c[i..i + 4].try_into().unwrap());
                        let name = ue_asset::props::Name {
                            index: part(0),
                            number: part(4),
                        };
                        ue_asset::edit::name_text(names, name)
                    })
                    .collect::<Vec<_>>()
                    .into(),
                _ => text(),
            },
            (PropType::Array(inner), Val::Array(items))
            | (PropType::Set(inner), Val::Set(items)) => {
                items.iter().map(|i| self.value(inner, i)).collect()
            }
            // Pairs, not an object: keys can be structs, and order matters.
            (PropType::Map(key, value), Val::Map(pairs)) => pairs
                .iter()
                .map(|(k, v)| json!({"key": self.value(key, k), "value": self.value(value, v)}))
                .collect(),
            (_, Val::Object(i)) => self.object(*i),
            (_, Val::Bool(b)) => (*b).into(),
            (_, Val::Byte(n)) => (*n).into(),
            (_, Val::Int8(n)) => (*n).into(),
            (_, Val::Int16(n)) => (*n).into(),
            (_, Val::UInt16(n)) => (*n).into(),
            (_, Val::Int(n)) => (*n).into(),
            (_, Val::UInt32(n)) => (*n).into(),
            (_, Val::Int64(n)) => (*n).into(),
            (_, Val::UInt64(n)) => (*n).into(),
            (_, Val::Float(n)) => (*n).into(),
            (_, Val::Double(n)) => (*n).into(),
            (_, Val::Str(s)) => s.clone().into(),
            (_, Val::Text(b)) => match ue_asset::props::read_text(b) {
                Some(t) => match t.table {
                    Some(table) => {
                        json!({"table": ue_asset::edit::name_text(names, table), "key": t.key})
                    }
                    None if t.key.is_empty() => t.source.unwrap_or_default().into(),
                    None => json!({"namespace": t.namespace, "key": t.key, "source": t.source}),
                },
                None => text(),
            },
            (ty, Val::Zeroed) => match ty {
                PropType::Bool => false.into(),
                PropType::Float | PropType::Double => 0.0.into(),
                PropType::Str | PropType::Text => "".into(),
                PropType::Name => "None".into(),
                PropType::Struct(name) if name == "GameplayTag" => "None".into(),
                PropType::Struct(_) => json!({}),
                PropType::Array(_) | PropType::Set(_) | PropType::Map(..) => json!([]),
                PropType::Object
                | PropType::WeakObject
                | PropType::Interface
                | PropType::SoftObject
                | PropType::AssetObject => Value::Null,
                _ => 0.into(),
            },
            _ => text(),
        }
    }

    /// One export: its class, its properties, and for a table its rows. A
    /// property left out of a row is at its default.
    pub(crate) fn export(
        &self,
        name: &str,
        edit: &ue_asset::edit::ExportEdit,
        table: Option<&(String, Vec<ue_asset::datatable::Row>)>,
    ) -> serde_json::Value {
        let mut out = serde_json::json!({
            "package": name,
            "export": edit.index,
            "class": edit.class,
            "properties": self.block(&edit.class, &edit.block),
        });
        if let Some((row_struct, rows)) = table {
            let total = self.usmap.total_slots(row_struct);
            let fields: Vec<_> = (0..total)
                .filter_map(|s| self.usmap.resolve(row_struct, s))
                .map(|(_, p)| serde_json::json!({"name": p.name, "type": format!("{:?}", p.ty)}))
                .collect();
            out["row_struct"] = row_struct.as_str().into();
            out["fields"] = fields.into();
            out["rows"] = rows
                .iter()
                .map(|r| {
                    let name = ue_asset::edit::name_text(&self.pkg.names.names, r.name);
                    serde_json::json!({"name": name, "values": self.block(row_struct, &r.block)})
                })
                .collect();
        }
        out
    }
}

/// The package's container, chunk and full path, by `/Game/...` name or a
/// path substring (exact name first).
fn locate(
    containers: &[ue_iostore::Container],
    want: &str,
) -> Result<(usize, ue_iostore::ChunkEntry, String)> {
    let lower = want.to_ascii_lowercase();
    // The exact name wins, then an exact leaf, then the first substring hit.
    let mut by_leaf: Option<(usize, ue_iostore::ChunkEntry, String)> = None;
    let mut by_substring: Option<(usize, ue_iostore::ChunkEntry, String)> = None;
    for (ci, c) in containers.iter().enumerate() {
        for (rel, chunk_index) in &c.files {
            let full = c.full_path(rel);
            if !(full.ends_with(".uasset") || full.ends_with(".umap")) {
                continue;
            }
            let Some(name) = ue_asset::level::package_name_of(&full) else {
                continue;
            };
            if name.eq_ignore_ascii_case(want) {
                return Ok((ci, c.chunks[*chunk_index], name));
            }
            let leaf = name.rsplit('/').next().unwrap_or(&name);
            if by_leaf.is_none() && leaf.eq_ignore_ascii_case(want) {
                by_leaf = Some((ci, c.chunks[*chunk_index], name.clone()));
            }
            if by_substring.is_none() && full.to_ascii_lowercase().contains(&lower) {
                by_substring = Some((ci, c.chunks[*chunk_index], name));
            }
        }
    }
    by_leaf
        .or(by_substring)
        .with_context(|| format!("no package matching {want:?}"))
}

fn open_package(
    a_src: &Source,
    want: &str,
) -> Result<(
    Vec<ue_iostore::Container>,
    Vec<PathBuf>,
    usize,
    ue_iostore::ChunkEntry,
    String,
    Vec<u8>,
    ue_asset::package::ZenPackage,
    ue_asset::Usmap,
    ue_asset::zen::ScriptObjects,
)> {
    let containers = ue_iostore::load_all(&a_src.paks)?;
    let oodle = a_src.oodle_roots();
    let (ci, chunk, name) = locate(&containers, want)?;
    let data = ue_iostore::read_chunk(&containers[ci], &chunk, None, &oodle)?;
    let pkg = ue_asset::package::ZenPackage::parse(&data)?;
    let usmap = usmap()?;
    let scripts = crate::mesh::script_objects(&containers, &oodle)?;
    Ok((containers, oodle, ci, chunk, name, data, pkg, usmap, scripts))
}

fn open_export_edit(
    pkg: &ue_asset::package::ZenPackage,
    usmap: &ue_asset::Usmap,
    scripts: &ue_asset::zen::ScriptObjects,
    name: &str,
    export: Option<usize>,
) -> Result<ue_asset::edit::ExportEdit> {
    let index = match export {
        Some(i) => i,
        None => (0..pkg.export_map.len())
            .find(|i| ue_asset::edit::export_class(pkg, scripts, *i).is_some())
            .context("no export with a script class")?,
    };
    ue_asset::edit::open_export(pkg, usmap, scripts, index)
        .map_err(|e| anyhow::anyhow!("{name}: {e}"))
}

fn open(
    a_src: &Source,
    want: &str,
    export: Option<usize>,
) -> Result<(
    Vec<ue_iostore::Container>,
    Vec<PathBuf>,
    usize,
    ue_iostore::ChunkEntry,
    String,
    Vec<u8>,
    ue_asset::package::ZenPackage,
    ue_asset::Usmap,
    ue_asset::zen::ScriptObjects,
    ue_asset::edit::ExportEdit,
)> {
    let (containers, oodle, ci, chunk, name, data, pkg, usmap, scripts) =
        open_package(a_src, want)?;
    let edit = open_export_edit(&pkg, &usmap, &scripts, &name, export)?;
    Ok((
        containers, oodle, ci, chunk, name, data, pkg, usmap, scripts, edit,
    ))
}

fn get(a: GetArgs) -> Result<()> {
    let (containers, oodle, _, _, name, _, pkg, mut usmap, scripts, edit) =
        open(&a.src, &a.package, a.export)?;
    let table = if ue_asset::datatable::is_table(&edit.class) {
        let index = package_index(&containers);
        Some(table_rows(
            &containers,
            &index,
            &oodle,
            &pkg,
            &mut usmap,
            &scripts,
            &edit,
        ))
    } else {
        None
    };
    if a.json {
        let table = table
            .transpose()
            .map_err(|e| anyhow::anyhow!("{name}: rows: {e}"))?;
        let json = Json {
            pkg: &pkg,
            usmap: &usmap,
            scripts: &scripts,
        };
        let out = json.export(&name, &edit, table.as_ref());
        println!("{}", serde_json::to_string_pretty(&out)?);
        return Ok(());
    }
    println!("{name}");
    for (i, e) in pkg.export_map.iter().enumerate() {
        let class = ue_asset::edit::export_class(&pkg, &scripts, i)
            .unwrap_or_else(|| "(Blueprint class)".into());
        println!(
            "  export {i}: {} : {class}, {} bytes{}",
            pkg.mapped_name(e.name_index, e.name_number),
            e.cooked_serial_size,
            if i == edit.index { "  <- shown" } else { "" }
        );
    }
    let filter = a.filter.map(|f| f.to_ascii_lowercase());
    let shown = |path: &str| {
        filter
            .as_ref()
            .is_none_or(|f| path.to_ascii_lowercase().contains(f))
    };
    let names = &pkg.names.names;
    for r in ue_asset::edit::describe(&usmap, &edit.class, names, &edit.block) {
        if shown(&r.path) {
            println!("  {} = {}   ({})", r.path, r.value, r.ty);
        }
    }
    println!("  native tail: {} bytes", edit.tail.len());
    match table {
        None => {}
        Some(Err(e)) => println!("  rows: not decoded: {e}"),
        Some(Ok((row_struct, rows))) => {
            println!("  rows: {} of {row_struct}", rows.len());
            for row in rows {
                let key = ue_asset::edit::name_text(names, row.name);
                let values = ue_asset::edit::describe(&usmap, &row_struct, names, &row.block);
                if values.is_empty() && shown(&key) {
                    println!("  [{key}]");
                }
                for r in values {
                    let path = format!("[{key}].{}", r.path);
                    if shown(&path) {
                        println!("  {path} = {}   ({})", r.value, r.ty);
                    }
                }
            }
        }
    }
    Ok(())
}

fn tables(a: TablesArgs) -> Result<()> {
    let containers = ue_iostore::load_all(&a.src.paks)?;
    let oodle = a.src.oodle_roots();
    let mut usmap = usmap()?;
    let scripts = crate::mesh::script_objects(&containers, &oodle)?;
    let index = package_index(&containers);
    let want = a.package.to_ascii_lowercase();
    if let Some(dir) = &a.out_dir {
        std::fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
    }
    let mut wanted: Vec<(&String, &(usize, usize))> =
        index.iter().filter(|(n, _)| n.contains(&want)).collect();
    // In container order, which reads a container front to back; the report
    // is put in name order afterwards.
    wanted.sort_by_key(|(_, at)| **at);
    let mut report: Vec<String> = Vec::new();
    let (mut found, mut exact, mut rows_total, mut unread) = (0usize, 0usize, 0usize, 0usize);
    let mut written = std::collections::HashSet::new();
    for (_, (ci, chunk)) in wanted {
        let c = &containers[*ci];
        let pkg = ue_iostore::read_chunk(c, &c.chunks[*chunk], None, &oodle)
            .ok()
            .and_then(|data| ue_asset::package::ZenPackage::parse(&data).ok());
        let Some(pkg) = pkg else {
            unread += 1;
            continue;
        };
        let name = pkg.name();
        for i in 0..pkg.export_map.len() {
            let class = ue_asset::edit::export_class(&pkg, &scripts, i);
            if !class.is_some_and(|c| ue_asset::datatable::is_table(&c)) {
                continue;
            }
            found += 1;
            let read = ue_asset::edit::open_export(&pkg, &usmap, &scripts, i).and_then(|edit| {
                let rows = table_rows(
                    &containers,
                    &index,
                    &oodle,
                    &pkg,
                    &mut usmap,
                    &scripts,
                    &edit,
                )?;
                Ok((edit, rows))
            });
            let (edit, table) = match read {
                Ok(r) => r,
                Err(e) => {
                    report.push(format!("{name}  FAILED: {e}"));
                    continue;
                }
            };
            exact += 1;
            rows_total += table.1.len();
            report.push(format!("{name}  {} row(s) of {}", table.1.len(), table.0));
            if let Some(dir) = &a.out_dir {
                let json = Json {
                    pkg: &pkg,
                    usmap: &usmap,
                    scripts: &scripts,
                };
                let leaf = name.rsplit('/').next().unwrap_or(&name);
                // Two tables can share a leaf name; the second keeps its path.
                let file = if written.insert(leaf.to_ascii_lowercase()) {
                    leaf.to_string()
                } else {
                    name.trim_start_matches('/').replace('/', "__")
                };
                let path = dir.join(format!("{file}.json"));
                let out = json.export(&name, &edit, Some(&table));
                std::fs::write(&path, serde_json::to_string_pretty(&out)?)
                    .with_context(|| format!("writing {}", path.display()))?;
            }
        }
    }
    report.sort();
    for line in &report {
        println!("{line}");
    }
    println!("{exact} of {found} table(s) byte-exact, {rows_total} row(s)");
    if unread > 0 {
        println!("{unread} package(s) could not be read");
    }
    if exact < found {
        bail!("{} table(s) did not decode", found - exact);
    }
    Ok(())
}

fn set(a: SetArgs) -> Result<()> {
    let (containers, oodle, ci, chunk, name, data, mut pkg, usmap, _scripts, mut edit) =
        open(&a.src, &a.package, a.export)?;
    if a.field.len() != a.value.len() {
        bail!("{} --field but {} --value", a.field.len(), a.value.len());
    }
    let names_before = pkg.names.names.clone();
    println!("{name} export {} ({})", edit.index, edit.class);
    let mut set_values: Vec<ue_asset::props::Val> = Vec::new();
    for (field, value) in a.field.iter().zip(&a.value) {
        let (before, ty) =
            match ue_asset::edit::get(&usmap, &edit.class, &pkg.names.names, &edit.block, field) {
                Ok((v, ty)) => (
                    ue_asset::edit::value_text(&pkg.names.names, Some(&ty), &v),
                    Some(ty),
                ),
                Err(_) => ("(absent)".to_string(), None),
            };
        let new = ue_asset::edit::set(
            &usmap,
            &edit.class,
            &mut pkg.names,
            &mut edit.block,
            field,
            value,
        )
        .map_err(|e| anyhow::anyhow!("{name}: {e}"))?;
        let after = ue_asset::edit::value_text(&pkg.names.names, ty.as_ref(), &new);
        println!("  {field} : {before} -> {after}");
        set_values.push(new);
    }
    if pkg.names.names.len() != names_before.len() {
        println!(
            "  {} name(s) added to the package",
            pkg.names.names.len() - names_before.len()
        );
    }
    ue_asset::edit::write_export(&mut pkg, &usmap, &edit)
        .map_err(|e| anyhow::anyhow!("{name}: {e}"))?;
    let patched = pkg.write();

    // Read it back the way the game will: the same export decodes to the
    // values that were set.
    let check = ue_asset::package::ZenPackage::parse(&patched)?;
    let scripts = crate::mesh::script_objects(&containers, &oodle)?;
    let back = ue_asset::edit::open_export(&check, &usmap, &scripts, edit.index)
        .map_err(|e| anyhow::anyhow!(e))?;
    for (field, new) in a.field.iter().zip(&set_values) {
        let (v, _) =
            ue_asset::edit::get(&usmap, &back.class, &check.names.names, &back.block, field)
                .map_err(|e| anyhow::anyhow!(e))?;
        if v != *new {
            bail!("the rewritten package reads back differently at {field}: {v:?}");
        }
    }

    write_override(
        &containers[ci],
        &oodle,
        chunk,
        &name,
        data.len(),
        patched,
        &a.out_dir,
        &a.name,
    )
}

fn patch(a: PatchArgs) -> Result<()> {
    let containers = ue_iostore::load_all(&a.src.paks)?;
    let oodle = a.src.oodle_roots();
    let (ci, chunk, name) = locate(&containers, &a.package)?;
    let data = ue_iostore::read_chunk(&containers[ci], &chunk, None, &oodle)?;
    let mut patched = data.clone();
    let hex = |t: &str| -> Result<Vec<u8>> {
        let t: String = t.chars().filter(|c| !c.is_whitespace()).collect();
        if t.len() % 2 != 0 {
            bail!("{t:?}: odd number of hex digits");
        }
        (0..t.len() / 2)
            .map(|i| {
                u8::from_str_radix(&t[i * 2..i * 2 + 2], 16)
                    .with_context(|| format!("{t:?} is not hex"))
            })
            .collect()
    };
    println!("{name}");
    for e in &a.edit {
        let parts: Vec<&str> = e.split(':').collect();
        let [at, old, new] = parts[..] else {
            bail!("{e:?} is not offset:old-hex:new-hex");
        };
        let at = match at.strip_prefix("0x") {
            Some(h) => usize::from_str_radix(h, 16)?,
            None => at.parse::<usize>()?,
        };
        let (old, new) = (hex(old)?, hex(new)?);
        if old.len() != new.len() {
            bail!("{e:?}: old and new differ in length");
        }
        let end = at + old.len();
        if end > patched.len() || patched[at..end] != old[..] {
            bail!("{e:?}: the package does not hold those bytes at {at}");
        }
        patched[at..end].copy_from_slice(&new);
        println!("  {at}: {} bytes replaced", new.len());
    }
    ue_asset::package::ZenPackage::parse(&patched)?;
    write_override(
        &containers[ci],
        &oodle,
        chunk,
        &name,
        data.len(),
        patched,
        &a.out_dir,
        &a.name,
    )
}

/// Put a rewritten package into an override container (`_P`), read it back
/// through its perfect hash, and write the stub `.pak` beside it.
#[allow(clippy::too_many_arguments)]
fn write_override(
    source: &ue_iostore::Container,
    oodle: &[PathBuf],
    chunk: ue_iostore::ChunkEntry,
    name: &str,
    original_len: usize,
    patched: Vec<u8>,
    out_dir: &std::path::Path,
    container_name: &str,
) -> Result<()> {
    let patched_len = patched.len();
    let utoc = write_packages(
        source,
        oodle,
        vec![(format!("{name}.uasset"), chunk, patched)],
        out_dir,
        container_name,
    )?;
    println!(
        "  wrote {} ({original_len} -> {patched_len} bytes in the package)",
        utoc.display()
    );
    Ok(())
}

/// Rewritten packages of `source`, as `(label, chunk, bytes)`, in one
/// override container (`_P`), read back through its perfect hash, with the
/// stub `.pak` beside it. Returns the `.utoc` path.
fn write_packages(
    source: &ue_iostore::Container,
    oodle: &[PathBuf],
    packages: Vec<(String, ue_iostore::ChunkEntry, Vec<u8>)>,
    out_dir: &std::path::Path,
    container_name: &str,
) -> Result<PathBuf> {
    let edits: Vec<blam_pack::ChunkEdit> = packages
        .into_iter()
        .map(|(label, chunk, patched)| blam_pack::ChunkEdit {
            label,
            chunk,
            // A cooked Unreal package has no Blam `BinaryBlobSize` to keep in
            // step: declaring the patched length keeps the packer on the
            // plain-replacement path (package_override.rs).
            original_len: patched.len(),
            patched,
        })
        .collect();
    let built = blam_pack::build_override(source, oodle, &edits).map_err(|e| anyhow::anyhow!(e))?;
    let mut container = container_name.to_string();
    if !container.ends_with("_P") {
        container.push_str("_P");
    }
    std::fs::create_dir_all(out_dir)?;
    let utoc = out_dir.join(format!("{container}.utoc"));
    let ucas = out_dir.join(format!("{container}.ucas"));
    std::fs::write(&utoc, &built.utoc)?;
    std::fs::write(&ucas, &built.ucas)?;
    blam_pack::verify_written(&utoc, oodle, &built.expect).map_err(|e| anyhow::anyhow!(e))?;
    std::fs::write(
        out_dir.join(format!("{container}.pak")),
        ue_iostore::pak::stub_for(&container),
    )?;
    Ok(utoc)
}

/// Stock UE 5.5's reflected layouts (the editor's `WriteUsmap`), which our
/// cook writes unversioned property blocks against.
fn stock_usmap() -> Result<ue_asset::Usmap> {
    static BYTES: &[u8] = include_bytes!("../../../defs/ue/UE-5.5-stock.usmap");
    Ok(ue_asset::Usmap::parse(BYTES)?)
}

/// Our cook runs a stock UE 5.5 editor and writes property blocks by stock
/// schema slot; 343's engine numbers the slots differently (its `Material`
/// carries `PhysicalMaterialMap`, `bIs6Point`, `bSupportsFirstPerson` and
/// more), so a cooked material is misread from the first shifted slot on:
/// `bUsedWithNanite` arrived as `bUsesDistortion`, and Nanite cladding drew
/// through its fallback mesh (2026-10-12). This re-encodes the chosen
/// classes by property name (`ue_asset::retarget`) and packs every package
/// that changed into an override; the cooked container keeps its shader
/// library and everything else.
fn retarget(a: RetargetArgs) -> Result<()> {
    let oodle: Vec<PathBuf> = a.oodle.clone().into_iter().collect();
    let containers = ue_iostore::load_all(&a.paks)?;
    let ci = containers
        .iter()
        .position(|c| {
            c.utoc_path
                .file_stem()
                .is_some_and(|s| s.to_string_lossy().eq_ignore_ascii_case(&a.container))
        })
        .with_context(|| format!("no container {:?} in {}", a.container, a.paks.display()))?;
    let source = &containers[ci];
    // Re-encoding is not idempotent: a block already in the game's layout,
    // read against stock's, is misread again. The cook compresses what it
    // stages and `--rewrite` writes uncompressed, so an uncompressed
    // container has most likely been through here already.
    if source.blocks.iter().all(|b| b.method_index == 0) && !a.force {
        bail!(
            "{} is uncompressed, so this command has probably rewritten it already; re-encode the cook's own output (or pass --force)",
            source.utoc_path.display()
        );
    }
    let scripts = crate::mesh::script_objects(&containers, &oodle)?;
    let stock = stock_usmap()?;
    let game = usmap()?;
    let wanted = |c: &str| a.classes.iter().any(|w| w == c);
    let mut files: Vec<(&String, &usize)> = source
        .files
        .iter()
        .filter(|(rel, _)| rel.ends_with(".uasset") || rel.ends_with(".umap"))
        .collect();
    files.sort();
    let mut out = Vec::new();
    let mut kept = 0usize;
    for (rel, chunk_index) in files {
        let chunk = source.chunks[*chunk_index];
        let data = ue_iostore::read_chunk(source, &chunk, None, &oodle)?;
        let mut pkg = ue_asset::package::ZenPackage::parse(&data)?;
        let lines = ue_asset::retarget::package_where(&mut pkg, &stock, &game, &scripts, wanted)
            .map_err(|e| anyhow::anyhow!("{rel}: {e}"))?;
        let patched = pkg.write();
        if patched == data {
            kept += 1;
            continue;
        }
        let full = source.full_path(rel);
        let dropped = lines.iter().filter(|l| l.starts_with("  ")).count();
        println!("{full}: re-encoded, {dropped} property(ies) dropped");
        for l in &lines {
            if (a.verbose || !l.starts_with("  ")) && !l.ends_with("kept") {
                println!("  {}", l.trim_start());
            }
        }
        // Read it back the way the game will: every export of a chosen class
        // decodes against the game's layout.
        let check = ue_asset::package::ZenPackage::parse(&patched)?;
        for i in 0..check.export_map.len() {
            if ue_asset::edit::export_class(&check, &scripts, i).is_some_and(|c| wanted(&c)) {
                let back = ue_asset::edit::open_export(&check, &game, &scripts, i)
                    .map_err(|e| anyhow::anyhow!("{full}: export {i} reads back badly: {e}"))?;
                if a.verbose {
                    let names = &check.names.names;
                    for r in ue_asset::edit::describe(&game, &back.class, names, &back.block) {
                        println!("    {} = {}", r.path, r.value);
                    }
                }
            }
        }
        out.push((full, chunk, patched));
    }
    if out.is_empty() {
        println!("nothing to re-encode ({kept} package(s) already read the same)");
        return Ok(());
    }
    let n = out.len();
    let utoc = if a.rewrite {
        rewrite_container(source, &oodle, out, &a.out_dir, &a.name)?
    } else {
        write_packages(source, &oodle, out, &a.out_dir, &a.name)?
    };
    println!(
        "{n} package(s) re-encoded, {kept} unchanged; wrote {}",
        utoc.display()
    );
    Ok(())
}

/// `source` written again in full as `<out_dir>/<name>.utoc/.ucas`: the
/// same container id, mount point and directory index, every chunk in its
/// order, the rewritten packages in place of theirs. Every chunk is read
/// before anything is written, so `out_dir` may be the source's own folder.
fn rewrite_container(
    source: &ue_iostore::Container,
    oodle: &[PathBuf],
    packages: Vec<(String, ue_iostore::ChunkEntry, Vec<u8>)>,
    out_dir: &std::path::Path,
    name: &str,
) -> Result<PathBuf> {
    let toc = ue_iostore::toc::Toc::read(&source.utoc_path)
        .with_context(|| source.utoc_path.display().to_string())?;
    if toc.chunk_ids.len() != source.chunks.len() {
        bail!(
            "{}: {} index entries but {} chunks",
            source.utoc_path.display(),
            toc.chunk_ids.len(),
            source.chunks.len()
        );
    }
    let mut entries = Vec::with_capacity(source.chunks.len());
    for (i, c) in source.chunks.iter().enumerate() {
        let id = toc.chunk_ids[i];
        if id.id != c.chunk_id || id.kind != c.chunk_type {
            bail!(
                "{}: index entry {i} does not match its chunk",
                source.utoc_path.display()
            );
        }
        let data = match packages.iter().find(|(_, p, _)| {
            p.chunk_id == c.chunk_id
                && p.chunk_index == c.chunk_index
                && p.chunk_type == c.chunk_type
        }) {
            Some((_, _, patched)) => patched.clone(),
            None => ue_iostore::read_chunk(source, c, None, oodle)?,
        };
        entries.push(ue_iostore::pack::Entry {
            id,
            data,
            meta: Vec::new(),
        });
    }
    let files: Vec<(String, usize)> = source
        .files
        .iter()
        .map(|(rel, i)| (rel.clone(), *i))
        .collect();
    let built = ue_iostore::pack::build_indexed(
        &toc,
        toc.container_id,
        &entries,
        Some((source.mount_point.as_str(), &files)),
    );
    std::fs::create_dir_all(out_dir)?;
    let utoc = out_dir.join(format!("{name}.utoc"));
    std::fs::write(&utoc, &built.utoc)?;
    std::fs::write(out_dir.join(format!("{name}.ucas")), &built.ucas)?;
    let expect: Vec<_> = entries.into_iter().map(|e| (e.id, e.data)).collect();
    blam_pack::verify_written(&utoc, oodle, &expect).map_err(|e| anyhow::anyhow!(e))?;
    let pak = out_dir.join(format!("{name}.pak"));
    if !pak.exists() {
        std::fs::write(&pak, ue_iostore::pak::stub_for(name))?;
    }
    Ok(utoc)
}

fn menu_button(a: MenuButtonArgs) -> Result<()> {
    let containers = ue_iostore::load_all(&a.src.paks)?;
    let oodle = a.src.oodle_roots();
    let (ci, chunk, name) = locate(&containers, &a.package)?;
    let data = ue_iostore::read_chunk(&containers[ci], &chunk, None, &oodle)?;
    let mut pkg = ue_asset::package::ZenPackage::parse(&data)?;
    let usmap = usmap()?;
    let scripts = crate::mesh::script_objects(&containers, &oodle)?;
    let spec = ue_asset::menu_button::MenuButton {
        name: &a.name,
        label: &a.label,
        template: &a.template,
        opens: &a.opens,
        push_like: &a.push_like,
    };
    let added = ue_asset::menu_button::add_menu_button(&mut pkg, &usmap, &scripts, &spec)
        .map_err(|e| anyhow::anyhow!("{name}: {e}"))?;
    println!("{name}");
    println!(
        "  {} after {} (container index {}), labelled {:?}",
        a.name, a.template, added.position, a.label
    );
    println!(
        "  exports {} (click), {} (slot), {} (button); the click enters the ubergraph at {}",
        added.function, added.slot, added.button, added.entry
    );
    println!("  opens {}", a.opens);
    let patched = pkg.write();
    ue_asset::package::ZenPackage::parse(&patched)?;
    write_override(
        &containers[ci],
        &oodle,
        chunk,
        &name,
        data.len(),
        patched,
        &a.out_dir,
        &a.container,
    )
}

/// Export names and `/Script` import leaves, for the disassembly.
struct PkgNames<'a> {
    pkg: &'a ue_asset::package::ZenPackage,
    scripts: &'a ue_asset::zen::ScriptObjects,
}

impl ue_asset::kismet::Names for PkgNames<'_> {
    fn name(&self, index: u32, number: u32) -> String {
        self.pkg.mapped_name(index, number)
    }
    fn object(&self, index: i32) -> String {
        if index > 0 {
            let e = &self.pkg.export_map[(index - 1) as usize];
            self.pkg.mapped_name(e.name_index, e.name_number)
        } else if index < 0 {
            let id = self
                .pkg
                .import_map
                .get((-index - 1) as usize)
                .copied()
                .unwrap_or(u64::MAX);
            self.scripts
                .leaf(ue_asset::zen::ObjectIndex(id))
                .map(str::to_string)
                .unwrap_or_else(|| format!("import{}", -index - 1))
        } else {
            "null".into()
        }
    }
}

fn disasm(a: DisasmArgs) -> Result<()> {
    let containers = ue_iostore::load_all(&a.src.paks)?;
    let oodle = a.src.oodle_roots();
    let (ci, chunk, name) = locate(&containers, &a.package)?;
    let data = ue_iostore::read_chunk(&containers[ci], &chunk, None, &oodle)?;
    let pkg = ue_asset::package::ZenPackage::parse(&data)?;
    let scripts = crate::mesh::script_objects(&containers, &oodle)?;
    let index = match a.export.parse::<usize>() {
        Ok(i) => i,
        Err(_) => (0..pkg.export_map.len())
            .find(|&i| {
                let e = &pkg.export_map[i];
                pkg.mapped_name(e.name_index, e.name_number) == a.export
            })
            .with_context(|| format!("no export named {}", a.export))?,
    };
    let bytes = pkg.export_bytes(index).context("export out of range")?;
    let names = PkgNames {
        pkg: &pkg,
        scripts: &scripts,
    };
    let script = ue_asset::kismet::script(bytes, &names)
        .map_err(|e| anyhow::anyhow!("{name} export {index}: {e}"))?;
    println!(
        "{name} export {index}: {} statement(s), {} bytes in memory",
        script.stmts.len(),
        script.memory_size
    );
    for s in &script.stmts {
        println!("{:6}: {}", s.offset, s.text);
    }
    Ok(())
}

fn roundtrip(a: RoundtripArgs) -> Result<()> {
    let containers = ue_iostore::load_all(&a.src.paks)?;
    let oodle = a.src.oodle_roots();
    let usmap = usmap()?;
    let scripts = crate::mesh::script_objects(&containers, &oodle)?;
    let lower = a.filter.to_ascii_lowercase();
    let mut by_class: std::collections::BTreeMap<String, (usize, usize, usize)> =
        Default::default();
    let mut first: Option<String> = None;
    let mut packages = 0usize;
    'outer: for c in &containers {
        let mut names: Vec<&String> = c.files.keys().collect();
        names.sort();
        for rel in names {
            let full = c.full_path(rel);
            if !(full.ends_with(".uasset") || full.ends_with(".umap"))
                || !full.to_ascii_lowercase().contains(&lower)
            {
                continue;
            }
            if packages >= a.limit {
                break 'outer;
            }
            packages += 1;
            let data = ue_iostore::read_chunk(c, &c.chunks[c.files[rel]], None, &oodle)?;
            let Ok(pkg) = ue_asset::package::ZenPackage::parse(&data) else {
                continue;
            };
            // The whole package must also come back byte for byte.
            let whole = pkg.write() == data;
            for i in 0..pkg.export_map.len() {
                let Some(class) = ue_asset::edit::export_class(&pkg, &scripts, i) else {
                    continue;
                };
                let entry = by_class.entry(class.clone()).or_default();
                let bytes = pkg.export_bytes(i).unwrap_or(&[]);
                match ue_asset::props::decode_prefix(&usmap, &class, bytes) {
                    Ok((block, used)) => match block.encode(&usmap, &class) {
                        Ok(back) if back == bytes[..used] && whole => entry.0 += 1,
                        Ok(_) => {
                            entry.1 += 1;
                            first.get_or_insert_with(|| {
                                format!(
                                    "{full} [{i}] {class}: bytes differ{}",
                                    if whole { "" } else { " (package layout)" }
                                )
                            });
                        }
                        Err(e) => {
                            entry.2 += 1;
                            first.get_or_insert_with(|| format!("{full} [{i}] {class}: {e}"));
                        }
                    },
                    Err(e) => {
                        entry.2 += 1;
                        first.get_or_insert_with(|| format!("{full} [{i}] {class}: {e}"));
                    }
                }
            }
        }
    }
    println!("{packages} package(s)");
    println!("{:>7} {:>7} {:>7}  class", "exact", "differ", "unsupp");
    for (class, (a, b, c)) in &by_class {
        println!("{a:7} {b:7} {c:7}  {class}");
    }
    if let Some(f) = first {
        println!("first problem: {f}");
    }
    Ok(())
}

fn scan(a: ScanArgs) -> Result<()> {
    let containers = ue_iostore::load_all(&a.src.paks)?;
    let oodle = a.src.oodle_roots();
    let usmap = usmap()?;
    let scripts = crate::mesh::script_objects(&containers, &oodle)?;
    let want = a.package.to_ascii_lowercase();
    let filter = a.filter.as_ref().map(|f| f.to_ascii_lowercase());
    let mut seen = std::collections::HashSet::new();
    let mut hits = 0usize;
    'outer: for c in &containers {
        let mut names: Vec<&String> = c.files.keys().collect();
        names.sort();
        for rel in names {
            let full = c.full_path(rel);
            if !(full.ends_with(".uasset") || full.ends_with(".umap"))
                || !full.to_ascii_lowercase().contains(&want)
            {
                continue;
            }
            let Some(name) = ue_asset::level::package_name_of(&full) else {
                continue;
            };
            // Overrides shadow: the first container to name a package wins.
            if !seen.insert(name.clone()) {
                continue;
            }
            let Ok(data) = ue_iostore::read_chunk(c, &c.chunks[c.files[rel]], None, &oodle)
            else {
                continue;
            };
            let Ok(pkg) = ue_asset::package::ZenPackage::parse(&data) else {
                continue;
            };
            let mut printed_name = false;
            for i in 0..pkg.export_map.len() {
                let Some(class) = ue_asset::edit::export_class(&pkg, &scripts, i) else {
                    continue;
                };
                if class != a.class {
                    continue;
                }
                let Ok(edit) = ue_asset::edit::open_export(&pkg, &usmap, &scripts, i) else {
                    continue;
                };
                let rows = ue_asset::edit::describe(&usmap, &edit.class, &pkg.names.names, &edit.block);
                let matching: Vec<_> = rows
                    .iter()
                    .filter(|r| match &filter {
                        Some(f) => {
                            r.path.to_ascii_lowercase().contains(f)
                                || r.value.to_ascii_lowercase().contains(f)
                        }
                        None => true,
                    })
                    .collect();
                if matching.is_empty() {
                    continue;
                }
                if !printed_name {
                    printed_name = true;
                    hits += 1;
                    if a.count {
                        println!("{name} [{i}]: {} row(s)", matching.len());
                    } else {
                        println!("{name} [{i}]");
                    }
                }
                if !a.count {
                    for r in matching {
                        println!("  {} = {}   ({})", r.path, r.value, r.ty);
                    }
                }
            }
            if a.limit != 0 && hits >= a.limit {
                break 'outer;
            }
        }
    }
    println!("{hits} package(s) matched");
    Ok(())
}

/// Packages an addition container already carries, read back so another
/// `clone --append` can keep them.
fn existing_packages(
    utoc: &std::path::Path,
    oodle: &[PathBuf],
) -> Result<Vec<blam_pack::NewPackage>> {
    if !utoc.is_file() {
        return Ok(Vec::new());
    }
    let c = ue_iostore::load_container(utoc)?;
    let mut out = Vec::new();
    let mut names: Vec<&String> = c.files.keys().collect();
    names.sort();
    for rel in names {
        let full = c.full_path(rel);
        if !(full.ends_with(".uasset") || full.ends_with(".umap")) {
            continue;
        }
        let Some(name) = ue_asset::level::package_name_of(&full) else {
            continue;
        };
        let uasset = ue_iostore::read_chunk(&c, &c.chunks[c.files[rel]], None, oodle)?;
        let id = ue_iostore::city::package_id(&name);
        let ubulk = match c
            .chunks
            .iter()
            .find(|ch| ch.chunk_id == id && ch.chunk_type == 2)
        {
            Some(ch) => ue_iostore::read_chunk(&c, ch, None, oodle)?,
            None => Vec::new(),
        };
        // The store entry's import list is the package's own imported
        // package names, as it was when the package was cloned.
        let imported_package_ids = ue_asset::package::ZenPackage::parse(&uasset)
            .map(|z| {
                z.imported_package_names
                    .names
                    .iter()
                    .map(|n| ue_iostore::city::package_id(n))
                    .collect()
            })
            .unwrap_or_default();
        out.push(blam_pack::NewPackage {
            package_name: name.clone(),
            uasset,
            ubulk,
            imported_package_ids,
            uasset_meta: Vec::new(),
            ubulk_meta: Vec::new(),
        });
    }
    Ok(out)
}

fn clone(a: CloneArgs) -> Result<()> {
    let (containers, oodle, _ci, _chunk, name, _data, mut pkg, usmap, scripts) =
        open_package(&a.src, &a.package)?;
    if a.field.len() != a.value.len() {
        bail!("{} --field but {} --value", a.field.len(), a.value.len());
    }
    if !a.new_name.starts_with('/') || a.new_name.ends_with('/') {
        bail!("--as wants a package path like /Game/MJOLNIR/BGL/MI_Ground");
    }
    let mut edit = if a.field.is_empty() {
        None
    } else {
        Some(open_export_edit(&pkg, &usmap, &scripts, &name, a.export)?)
    };
    println!("{name} -> {}", a.new_name);

    // The bulk payload rides along unchanged (a texture's mips).
    let source_id = ue_iostore::city::package_id(&name);
    let mut ubulk = Vec::new();
    for c in &containers {
        if let Some(ch) = c
            .chunks
            .iter()
            .find(|ch| ch.chunk_id == source_id && ch.chunk_type == 2)
        {
            ubulk = ue_iostore::read_chunk(c, ch, None, &oodle)?;
            break;
        }
    }

    for line in pkg
        .rename_package(&a.new_name)
        .map_err(|e| anyhow::anyhow!("{e}"))?
    {
        println!("  {line}");
    }
    for r in &a.reimports {
        let Some((old, new)) = r.split_once('=') else {
            bail!("--reimport wants OLD=NEW, got {r:?}");
        };
        let old_leaf = old.rsplit('/').next().unwrap_or(old);
        let new_leaf = new.rsplit('/').next().unwrap_or(new);
        if old_leaf != new_leaf {
            bail!(
                "--reimport {old} -> {new}: the leaf must stay ({old_leaf} vs {new_leaf}), the import map refers to the object by its name hash"
            );
        }
        let names = &mut pkg.imported_package_names;
        let Some(i) = names.names.iter().position(|n| n == old) else {
            bail!("{name} does not import {old}");
        };
        names.names[i] = new.to_string();
        names.hashes[i] = ue_asset::package::name_hash(new);
        println!("  import {old} -> {new}");
    }
    if let Some(ref mut edit) = edit {
        for (field, value) in a.field.iter().zip(&a.value) {
            let new = ue_asset::edit::set(
                &usmap,
                &edit.class,
                &mut pkg.names,
                &mut edit.block,
                field,
                value,
            )
            .map_err(|e| anyhow::anyhow!("{name}: {e}"))?;
            println!(
                "  {field} = {}",
                ue_asset::edit::value_text(&pkg.names.names, None, &new)
            );
        }
        ue_asset::edit::write_export(&mut pkg, &usmap, edit)
            .map_err(|e| anyhow::anyhow!("{name}: {e}"))?;
    }
    let uasset = pkg.write();
    let back = ue_asset::package::ZenPackage::parse(&uasset)?;
    if back.name() != a.new_name {
        bail!("the rewritten package reads back as {}", back.name());
    }
    let imported: Vec<u64> = back
        .imported_package_names
        .names
        .iter()
        .map(|n| ue_iostore::city::package_id(n))
        .collect();
    println!(
        "  {} bytes, {} bytes of bulk data, {} imported package(s)",
        uasset.len(),
        ubulk.len(),
        imported.len()
    );

    let mut container = a.name.clone();
    if !container.ends_with("_P") {
        container.push_str("_P");
    }
    let utoc = a.out_dir.join(format!("{container}.utoc"));
    let ucas = a.out_dir.join(format!("{container}.ucas"));
    let mut packages = if a.append {
        existing_packages(&utoc, &oodle)?
    } else {
        Vec::new()
    };
    packages.retain(|p| p.package_name != a.new_name);
    let kept = packages.len();
    packages.push(blam_pack::NewPackage {
        package_name: a.new_name.clone(),
        uasset,
        ubulk,
        imported_package_ids: imported,
        uasset_meta: Vec::new(),
        ubulk_meta: Vec::new(),
    });
    let template = containers
        .iter()
        .find(|c| {
            c.utoc_path
                .file_name()
                .map(|n| n.to_string_lossy().starts_with("pakchunk0-"))
                .unwrap_or(false)
        })
        .context("no pakchunk0 to use as a TOC template")?;
    let built = blam_pack::build_addition(template, &oodle, &container, &packages)
        .map_err(|e| anyhow::anyhow!(e))?;
    std::fs::create_dir_all(&a.out_dir)?;
    std::fs::write(&utoc, &built.utoc)?;
    std::fs::write(&ucas, &built.ucas)?;
    blam_pack::verify_written(&utoc, &oodle, &built.expect).map_err(|e| anyhow::anyhow!(e))?;
    std::fs::write(
        a.out_dir.join(format!("{container}.pak")),
        ue_iostore::pak::stub_for(&container),
    )?;
    println!(
        "  wrote {} ({} package(s){})",
        utoc.display(),
        packages.len(),
        if kept > 0 {
            format!(", {kept} kept from the earlier container")
        } else {
            String::new()
        }
    );
    Ok(())
}
