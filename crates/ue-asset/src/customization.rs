//! What a player can dress a Spartan and its weapons in: the join of the
//! game's customization tables, its Blam globals tag and the mesh lists of
//! its actors, and the check of a look (docs/armory.md) against them.
//!
//! Nothing here reads files. The caller hands over what it decoded; every
//! link between the parts is one the data itself states, and a link that does
//! not hold is an error rather than a piece quietly left out.
//!
//! ```text
//! table row  -- tag -------> CustomizationIndicesLookup -> (definition, selection)
//! selection  -- variant ---> model tag -> one permutation per region
//!            \- per area --> the globals tag's own (region, permutation) lists
//! permutation -------------> RuntimeRegions of the object's actor -> meshes
//! ```

use std::collections::{BTreeMap, HashMap, HashSet};

use crate::edit::{export_class, name_text, slot_of};
use crate::package::{public_export_hash, ZenPackage};
use crate::props::{decode_prefix, Block, Val};
use crate::tagwrap::resolve_import;
use crate::usmap::PropType;
use crate::zen::{ObjectIndex, ScriptObjects};
use crate::Usmap;

/// The pairs a player's configuration can carry: the simulation refuses 20.
pub const MAX_PAIRS: usize = 19;
/// The highest selection the simulation takes from another machine.
const MAX_SELECTION: usize = 127;
pub const MAX_TAG_LENGTH: usize = 96;
pub const MAX_WEAPONS: usize = 24;
pub const MAX_LOOK_BYTES: usize = 8 * 1024;
/// The per-area choices, in the order a selection stores them.
pub const AREAS: [&str; 7] = [
    "Helmet",
    "LeftShoulder",
    "RightShoulder",
    "Chest",
    "Wrist",
    "Utility",
    "Kneepads",
];
const HELMET: usize = 0;
const CHEST: usize = 3;

/// Engine names and tag names compare without case.
fn same(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b)
}

fn key(s: &str) -> String {
    s.to_ascii_lowercase()
}

// ---------------------------------------------------------------- mesh lists

#[derive(Debug, Clone, PartialEq)]
pub struct Material {
    pub slot: String,
    pub asset: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Attach {
    pub bone: String,
    pub location: [f64; 3],
    pub rotation: [f64; 4],
    pub scale: [f64; 3],
}

/// One mesh of a permutation: a static mesh hangs on a bone.
#[derive(Debug, Clone, PartialEq)]
pub struct Mesh {
    pub asset: String,
    pub class: String,
    pub materials: Vec<Material>,
    pub attach: Option<Attach>,
    /// A shell over the whole object that the game draws effects on (active
    /// camo, a shield), not a part of its look: its component class has the
    /// tag [`OVERLAY_TAG`]. The class is in another package, so whoever reads
    /// that sets this.
    pub overlay: bool,
}

/// The component tag the game's effect shells carry.
pub const OVERLAY_TAG: &str = "translucent";

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Parts {
    pub skeletal: Vec<Mesh>,
    pub fixed: Vec<Mesh>,
}

/// One region of an actor, with each permutation's meshes.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Region {
    pub name: String,
    pub permutations: Vec<(String, Parts)>,
}

/// The components that carry a list of meshes per region and permutation.
pub fn is_mesh_component(class: &str) -> bool {
    matches!(
        class,
        "BlamMeshSynchronizationComponent" | "BlamMeshCustomizationComponent"
    )
}

/// The first export of a package whose class `want` accepts.
pub fn export_of(
    pkg: &ZenPackage,
    scripts: &ScriptObjects,
    want: impl Fn(&str) -> bool,
) -> Option<usize> {
    (0..pkg.export_map.len()).find(|i| export_class(pkg, scripts, *i).is_some_and(|c| want(&c)))
}

/// The native class a package's own Blueprint class derives from directly.
pub fn native_parent(pkg: &ZenPackage, scripts: &ScriptObjects) -> Option<String> {
    let class = export_of(pkg, scripts, |c| c == "BlueprintGeneratedClass")?;
    let parent = ObjectIndex(pkg.export_map[class].super_);
    scripts.leaf(parent).map(str::to_string)
}

/// The tags a component Blueprint's default object sets, read by the layout
/// of the native class it derives from; none when it leaves them to its
/// parent.
pub fn component_tags(
    pkg: &ZenPackage,
    usmap: &Usmap,
    native: &str,
) -> Result<Option<Vec<String>>, String> {
    const CLASS_DEFAULT_OBJECT: u32 = 0x10;
    let at = (pkg.export_map.iter())
        .position(|e| e.object_flags & CLASS_DEFAULT_OBJECT != 0)
        .ok_or("no default object")?;
    let bytes = pkg.export_bytes(at).ok_or("no default object")?;
    let (block, _) = decode_prefix(usmap, native, bytes).map_err(|e| e.to_string())?;
    tags_of(pkg, usmap, native, &block)
}

fn tags_of(
    pkg: &ZenPackage,
    usmap: &Usmap,
    native: &str,
    block: &Block,
) -> Result<Option<Vec<String>>, String> {
    match member(usmap, native, block, "ComponentTags") {
        None => Ok(None),
        Some((Val::Zeroed, _)) => Ok(Some(Vec::new())),
        Some((Val::Array(items), _)) => (items.iter())
            .map(|i| match i {
                Val::Name(n) => Ok(name_text(&pkg.names.names, *n)),
                other => Err(format!("{other:?} is not a component tag")),
            })
            .collect::<Result<_, _>>()
            .map(Some),
        Some((other, _)) => Err(format!("ComponentTags is {other:?}")),
    }
}

/// A property by name, with its type; none when the block leaves it out.
pub fn member<'b>(
    usmap: &Usmap,
    class: &str,
    block: &'b Block,
    name: &str,
) -> Option<(&'b Val, PropType)> {
    let (slot, ty, _) = slot_of(usmap, class, name)?;
    Some((block.get(slot)?, ty))
}

/// The package an object property refers to.
pub fn object_package(
    pkg: &ZenPackage,
    usmap: &Usmap,
    class: &str,
    block: &Block,
    name: &str,
) -> Option<String> {
    match member(usmap, class, block, name)?.0 {
        Val::Object(i) => resolve_import(pkg, *i).map(|t| t.package),
        _ => None,
    }
}

/// The Blueprint a package's own class derives from, when that is another
/// package's.
pub fn parent_blueprint(pkg: &ZenPackage, scripts: &ScriptObjects) -> Option<String> {
    let class = export_of(pkg, scripts, |c| c == "BlueprintGeneratedClass")?;
    let parent = pkg.export_map[class].super_;
    let at = pkg.import_map.iter().position(|raw| *raw == parent)?;
    resolve_import(pkg, -(at as i32) - 1).map(|t| t.package)
}

struct Reader<'a> {
    pkg: &'a ZenPackage,
    usmap: &'a Usmap,
}

impl Reader<'_> {
    fn name(&self, v: Option<&Val>) -> String {
        match v {
            Some(Val::Name(n)) => name_text(&self.pkg.names.names, *n),
            _ => String::new(),
        }
    }

    /// An asset's object path; empty when the property names nothing.
    fn asset(&self, v: Option<&Val>) -> Result<String, String> {
        match v {
            None | Some(Val::Zeroed) | Some(Val::Object(0)) => Ok(String::new()),
            Some(Val::SoftObject { package, asset, .. }) => {
                let names = &self.pkg.names.names;
                let package = name_text(names, *package);
                if same(&package, "None") {
                    return Ok(String::new());
                }
                Ok(format!("{package}.{}", name_text(names, *asset)))
            }
            // An import's object is known by hash only: take the name the
            // package gives it, and only if the hash agrees.
            Some(Val::Object(i)) => {
                let t = resolve_import(self.pkg, *i)
                    .ok_or_else(|| format!("object reference {i} names no package"))?;
                let leaf = t.package.rsplit('/').next().unwrap_or("").to_string();
                [leaf.clone(), format!("{leaf}_C")]
                    .into_iter()
                    .find(|n| public_export_hash(n) == t.object_hash)
                    .map(|n| format!("{}.{n}", t.package))
                    .ok_or_else(|| format!("{}: the object's name is not known", t.package))
            }
            Some(other) => Err(format!("{other:?} is not an asset")),
        }
    }

    /// A vector of doubles: absent is `default`, masked as zero is zeros.
    fn doubles<const N: usize>(
        &self,
        v: Option<&Val>,
        default: [f64; N],
    ) -> Result<[f64; N], String> {
        match v {
            None => Ok(default),
            Some(Val::Zeroed) => Ok([0.0; N]),
            Some(Val::Native(b)) if b.len() == N * 8 => {
                let mut out = [0.0; N];
                for (o, c) in out.iter_mut().zip(b.chunks_exact(8)) {
                    *o = f64::from_le_bytes(c.try_into().unwrap());
                }
                Ok(out)
            }
            Some(other) => Err(format!("{other:?} is not {N} doubles")),
        }
    }

    fn items<'v>(
        &self,
        class: &str,
        block: &'v Block,
        name: &str,
    ) -> Result<Vec<(String, &'v Block)>, String> {
        let Some((v, ty)) = member(self.usmap, class, block, name) else {
            return Ok(Vec::new());
        };
        match (v, ty) {
            (Val::Zeroed, _) => Ok(Vec::new()),
            (Val::Array(items), PropType::Array(inner)) => match *inner {
                PropType::Struct(s) => items
                    .iter()
                    .map(|i| match i {
                        Val::Struct(b) => Ok((s.clone(), b)),
                        _ => Err(format!("{name}: an entry that is not a struct")),
                    })
                    .collect(),
                _ => Err(format!("{name} is not an array of structs")),
            },
            _ => Err(format!("{name} is not an array of structs")),
        }
    }

    fn mesh(&self, class: &str, b: &Block, fixed: bool) -> Result<Mesh, String> {
        let get = |name: &str| member(self.usmap, class, b, name);
        let mut materials = Vec::new();
        for (s, m) in self.items(class, b, "MaterialOverrides")? {
            let get = |name: &str| member(self.usmap, &s, m, name).map(|(v, _)| v);
            let asset = self.asset(get("OverrideMaterial"))?;
            if !asset.is_empty() {
                let slot = self.name(get("MaterialSlotName"));
                materials.push(Material { slot, asset });
            }
        }
        let attach = if fixed {
            let zero = Block::default();
            let (t, ty) = match get("Transform") {
                Some((Val::Struct(t), PropType::Struct(ty))) => (t, ty),
                None => (&zero, "Transform".to_string()),
                Some((other, _)) => return Err(format!("Transform is {other:?}")),
            };
            let part = |name: &str| member(self.usmap, &ty, t, name).map(|(v, _)| v);
            Some(Attach {
                bone: self.name(get("ParentBoneName").map(|(v, _)| v)),
                location: self.doubles(part("Translation"), [0.0; 3])?,
                rotation: self.doubles(part("Rotation"), [0.0, 0.0, 0.0, 1.0])?,
                scale: self.doubles(part("Scale3D"), [1.0; 3])?,
            })
        } else {
            None
        };
        Ok(Mesh {
            asset: self.asset(get("Asset").map(|(v, _)| v))?,
            class: self.asset(get("Class").map(|(v, _)| v))?,
            materials,
            attach,
            overlay: false,
        })
    }

    fn meshes(&self, class: &str, b: &Block, name: &str, fixed: bool) -> Result<Vec<Mesh>, String> {
        let mut out = Vec::new();
        for (s, item) in self.items(class, b, name)? {
            let mesh = self.mesh(&s, item, fixed)?;
            if !mesh.asset.is_empty() {
                out.push(mesh);
            }
        }
        Ok(out)
    }

    /// A map from names to structs: the struct's schema, and the pairs.
    #[allow(clippy::type_complexity)]
    fn map<'v>(
        &self,
        class: &str,
        block: &'v Block,
        name: &str,
    ) -> Result<Option<(String, Vec<(String, &'v Block)>)>, String> {
        let Some((v, ty)) = member(self.usmap, class, block, name) else {
            return Ok(None);
        };
        let PropType::Map(_, value) = ty else {
            return Err(format!("{class}.{name} is not a map"));
        };
        let (Val::Map(pairs), PropType::Struct(s)) = (v, *value) else {
            return Err(format!("{class}.{name} is not a map of structs"));
        };
        let pairs = pairs
            .iter()
            .map(|(k, v)| match v {
                Val::Struct(b) => Ok((self.name(Some(k)), b)),
                _ => Err(format!("{class}.{name}: an entry that is not a struct")),
            })
            .collect::<Result<_, _>>()?;
        Ok(Some((s, pairs)))
    }
}

/// A mesh component's `RuntimeRegions`; none when the block leaves them to
/// the Blueprint it derives from.
pub fn regions(
    pkg: &ZenPackage,
    usmap: &Usmap,
    class: &str,
    block: &Block,
) -> Result<Option<Vec<Region>>, String> {
    let r = Reader { pkg, usmap };
    let Some((region_type, pairs)) = r.map(class, block, "RuntimeRegions")? else {
        return Ok(None);
    };
    let mut out = Vec::new();
    for (name, region) in pairs {
        let mut permutations = Vec::new();
        if let Some((ty, list)) = r.map(&region_type, region, "Permutations")? {
            for (permutation, b) in list {
                let read = |what, fixed| {
                    r.meshes(&ty, b, what, fixed)
                        .map_err(|e| format!("{name}/{permutation}: {e}"))
                };
                let parts = Parts {
                    skeletal: read("SkeletalMeshes", false)?,
                    fixed: read("StaticMeshes", true)?,
                };
                permutations.push((permutation, parts));
            }
        }
        out.push(Region { name, permutations });
    }
    Ok(Some(out))
}

/// The mesh a skeletal mesh component is given; none when it names none.
pub fn component_mesh(
    pkg: &ZenPackage,
    usmap: &Usmap,
    class: &str,
    block: &Block,
) -> Result<Option<Mesh>, String> {
    let r = Reader { pkg, usmap };
    let asset = r.asset(member(usmap, class, block, "SkeletalMesh").map(|(v, _)| v))?;
    Ok((!asset.is_empty()).then(|| Mesh {
        asset,
        class: format!("/Script/Engine.{class}"),
        materials: Vec::new(),
        attach: None,
        overlay: false,
    }))
}

/// A permutation of an actor's region, with the spelling the actor uses.
fn permutation<'r>(actor: &'r [Region], region: &str, name: &str) -> Option<&'r (String, Parts)> {
    actor
        .iter()
        .find(|r| same(&r.name, region))?
        .permutations
        .iter()
        .find(|(n, _)| same(n, name))
}

// ------------------------------------------------------------------- inputs

/// A text as a table names it: an entry of a string table, or plain.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Text {
    pub table: String,
    pub key: String,
    /// The English, when it is known.
    pub english: Option<String>,
}

/// One row of a `DT_*Customization` table. Unset names are empty.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Row {
    pub tag: String,
    /// The entitlement package; empty when everyone has the piece.
    pub package: String,
    pub per_area: bool,
    pub variant: String,
    pub areas: [String; 7],
    pub name: Text,
    pub description: Text,
    pub image: String,
}

/// One selection of the globals tag.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Selection {
    pub name: String,
    pub per_area: bool,
    pub areas: [Option<usize>; 7],
}

/// One entry of a per-area block: the permutations it puts on.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct AreaEntry {
    pub name: String,
    /// `(region, permutation)`
    pub bits: Vec<(String, String)>,
}

/// One model variant: the permutation of each region.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Variant {
    pub name: String,
    pub regions: Vec<(String, String)>,
}

/// Everything read about one object definition.
#[derive(Debug, Clone, Default)]
pub struct ObjectInput {
    pub blam_tag: String,
    pub is_weapon: bool,
    pub table: String,
    pub model: String,
    pub actor: String,
    pub rows: Vec<Row>,
    pub selections: Vec<Selection>,
    pub variants: Vec<Variant>,
    pub regions: Vec<Region>,
    /// The mesh of the actor's own skeletal component, when it names one.
    pub frame: Option<Mesh>,
}

/// One row of `DT_ArmorColorChoices`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Color {
    pub set: String,
    pub skin: String,
    pub name: Text,
    /// Linear RGBA.
    pub swatch: [f64; 4],
    pub order: i64,
}

#[derive(Debug, Clone, Default)]
pub struct Input {
    /// By definition index.
    pub objects: Vec<ObjectInput>,
    /// The globals tag's per-area blocks, as [`AREAS`].
    pub areas: [Vec<AreaEntry>; 7],
    /// Tag, definition, selection.
    pub lookup: Vec<(String, usize, usize)>,
    pub colors: Vec<Color>,
    /// Weapon display names, by the last part of the object's tag.
    pub object_names: Vec<(String, Text)>,
}

// ------------------------------------------------------------------ catalog

#[derive(Debug, Clone, PartialEq)]
pub struct Piece {
    pub row: Row,
    /// None for the object's default, which is worn when nothing is sent.
    pub selection: Option<usize>,
    /// The number it goes by in MJOLNIR matches: its selection, or for a
    /// variant the globals give none, one of [`spare_code`]'s.
    pub code: Option<usize>,
    /// What the piece puts on: `(region, permutation)`.
    pub permutations: Vec<(String, String)>,
    /// The Spartan's two, spelled as its actor does; none when it has none.
    pub body: Option<String>,
    pub head: Option<String>,
    pub color: Option<Color>,
}

impl Piece {
    /// Whether its helmet can go on another set, and another helmet on it:
    /// it has a head of its own and a number to send.
    pub fn mixable(&self) -> bool {
        self.head.is_some() && self.code.is_some()
    }
}

/// The number of a model variant that has no selection (HELMET_SPARE_CODE in
/// native/map_registry/helmet_core.h): counted down from the last one the
/// simulation lets through, and never one of the object's own.
fn spare_code(object: &ObjectInput, name: &str) -> Option<usize> {
    let index = object.variants.iter().position(|v| same(&v.name, name))?;
    MAX_SELECTION
        .checked_sub(index)
        .filter(|code| *code >= object.selections.len())
}

/// Something the model has and no table offers.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Hidden {
    pub name: String,
    /// The model tag has a variant of this name.
    pub variant: bool,
    /// The actor's regions with a permutation of this name.
    pub regions: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Object {
    pub tag: String,
    pub definition: usize,
    pub name: Text,
    pub blam_tag: String,
    pub is_weapon: bool,
    pub table: String,
    pub model: String,
    pub actor: String,
    pub pieces: Vec<Piece>,
    pub hidden: Vec<Hidden>,
    /// The hidden variants that can be worn and look like no other piece.
    /// Their tags are this library's: the game has none for them.
    pub extras: Vec<Piece>,
    regions: Vec<Region>,
    frame: Option<Mesh>,
}

impl Object {
    pub fn piece(&self, tag: &str) -> Option<&Piece> {
        (self.pieces.iter().chain(&self.extras)).find(|p| same(&p.row.tag, tag))
    }

    /// The meshes a piece of this object is made of.
    pub fn parts(&self, piece: &Piece) -> Result<Parts, String> {
        let mut out = Parts::default();
        for (region, name) in &piece.permutations {
            if name.is_empty() {
                continue;
            }
            let (_, parts) = permutation(&self.regions, region, name).ok_or_else(|| {
                format!("{}: {} has no {region}/{name}", piece.row.tag, self.actor)
            })?;
            out.skeletal.extend(parts.skeletal.iter().cloned());
            out.fixed.extend(parts.fixed.iter().cloned());
        }
        if out.skeletal.is_empty() && out.fixed.is_empty() {
            return Err(format!("{} draws nothing", piece.row.tag));
        }
        // Parts that hang on bones, and no permutation mesh to give them:
        // the bones are those of the actor's own mesh (the energy sword).
        if out.skeletal.is_empty() {
            let frame = self.frame.clone();
            out.skeletal.push(frame.ok_or_else(|| {
                format!(
                    "{}: {} has no mesh to hang parts on",
                    piece.row.tag, self.actor
                )
            })?);
        }
        Ok(out)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Catalog {
    pub objects: Vec<Object>,
}

/// `Blam.Customization.<Object>` of a skin's tag.
pub fn object_of(tag: &str) -> Option<&str> {
    let (object, skin) = tag.rsplit_once('.')?;
    (is_tag_name(tag) && !skin.is_empty() && object.matches('.').count() == 2).then_some(object)
}

/// The one region an area's entries dress, or an error if they disagree.
fn area_region(entries: &[AreaEntry], area: usize) -> Result<String, String> {
    let mut regions = entries.iter().flat_map(|e| &e.bits).map(|(r, _)| r);
    let first = regions
        .next()
        .ok_or_else(|| format!("no {} entry names a region", AREAS[area]))?;
    match regions.find(|r| !same(r, first)) {
        Some(other) => Err(format!("{} entries dress {first} and {other}", AREAS[area])),
        None => Ok(first.clone()),
    }
}

/// Check one selection of the tag against the row that claims it.
fn agree(input: &Input, row: &Row, s: &Selection) -> Result<(), String> {
    if row.per_area != s.per_area {
        return Err("only one of row and selection is per area".into());
    }
    if !row.per_area {
        return if same(&row.variant, &s.name) {
            Ok(())
        } else {
            Err(format!(
                "the row wears {} and the selection {}",
                row.variant, s.name
            ))
        };
    }
    for (area, pick) in s.areas.iter().enumerate() {
        let entry = match pick {
            None => None,
            Some(i) => Some(
                input.areas[area]
                    .get(*i)
                    .ok_or_else(|| format!("no {} entry {i}", AREAS[area]))?,
            ),
        };
        let ok = match entry {
            // A blank entry dresses nothing, which is what no name means.
            Some(e) => {
                same(&e.name, &row.areas[area]) || row.areas[area].is_empty() && e.bits.is_empty()
            }
            None => row.areas[area].is_empty(),
        };
        if !ok {
            return Err(format!(
                "{} is {:?} in the row and {:?} in the tag",
                AREAS[area],
                row.areas[area],
                entry.map(|e| e.name.as_str())
            ));
        }
    }
    Ok(())
}

/// The permutations a row puts on.
fn wears(input: &Input, object: &ObjectInput, row: &Row) -> Result<Vec<(String, String)>, String> {
    if !row.per_area {
        return object
            .variants
            .iter()
            .find(|v| same(&v.name, &row.variant))
            .map(|v| v.regions.clone())
            .ok_or_else(|| format!("the model has no variant {:?}", row.variant));
    }
    let mut out = Vec::new();
    for (area, name) in row.areas.iter().enumerate() {
        if name.is_empty() {
            continue;
        }
        let entry = input.areas[area]
            .iter()
            .find(|e| same(&e.name, name))
            .ok_or_else(|| format!("no {} entry named {name:?}", AREAS[area]))?;
        out.extend(entry.bits.iter().cloned());
    }
    Ok(out)
}

/// Join the parts. Every row, every selection and every lookup entry has to
/// meet its counterparts.
pub fn build(input: &Input) -> Result<Catalog, String> {
    let mut lookup: HashMap<String, (usize, usize)> = HashMap::new();
    let mut claimed: HashSet<(usize, usize)> = HashSet::new();
    for (tag, definition, selection) in &input.lookup {
        if lookup.insert(key(tag), (*definition, *selection)).is_some() {
            return Err(format!("{tag} is numbered twice"));
        }
        if !claimed.insert((*definition, *selection)) {
            return Err(format!("({definition}, {selection}) has two tags"));
        }
    }
    let mut objects: Vec<Object> = Vec::new();
    for (definition, object) in input.objects.iter().enumerate() {
        let err = |e: String| format!("{}: {e}", object.table);
        // The Spartan's regions, by what the helmet and chest entries dress.
        let ends = if object.is_weapon {
            None
        } else {
            Some((
                area_region(&input.areas[CHEST], CHEST).map_err(err)?,
                area_region(&input.areas[HELMET], HELMET).map_err(err)?,
            ))
        };
        let mut tag: Option<String> = None;
        let mut pieces = Vec::new();
        let mut defaults = 0;
        for row in &object.rows {
            let parent = object_of(&row.tag)
                .ok_or_else(|| err(format!("{:?} is not a skin's tag", row.tag)))?;
            if tag.get_or_insert_with(|| parent.to_string()) != parent {
                return Err(err(format!("{} is under another object", row.tag)));
            }
            let at = |e: String| err(format!("{}: {e}", row.tag));
            let selection = match lookup.remove(&key(&row.tag)) {
                None => {
                    defaults += 1;
                    None
                }
                Some((d, _)) if d != definition => {
                    return Err(at(format!("numbered under definition {d}")));
                }
                Some((_, s)) => {
                    let chosen = object
                        .selections
                        .get(s)
                        .ok_or_else(|| at(format!("the tag has no selection {s}")))?;
                    agree(input, row, chosen).map_err(at)?;
                    Some(s)
                }
            };
            let permutations = wears(input, object, row).map_err(at)?;
            let on = |region: &str| {
                let (_, name) = permutations.iter().find(|(r, _)| same(r, region))?;
                Some(permutation(&object.regions, region, name)?.0.clone())
            };
            let (body, head) = match &ends {
                // A set can come without a head of its own, never without a
                // body.
                Some((body, head)) => {
                    let worn = on(body)
                        .ok_or_else(|| at(format!("{} has no {body} for it", object.actor)))?;
                    (Some(worn), on(head))
                }
                None => (None, None),
            };
            pieces.push(Piece {
                row: row.clone(),
                selection,
                code: selection.or_else(|| spare_code(object, &row.variant)),
                permutations,
                body,
                head,
                color: None,
            });
        }
        if defaults != 1 {
            return Err(err(format!("{defaults} rows have no number, expected one")));
        }
        if pieces.len() != object.selections.len() + 1 {
            return Err(err(format!(
                "{} rows for {} selections and a default",
                pieces.len(),
                object.selections.len()
            )));
        }
        let tag = tag.ok_or_else(|| err("no rows".into()))?;
        let leaf = tag.rsplit('.').next().unwrap_or("");
        let name = input.object_names.iter().find(|(n, _)| same(n, leaf));
        objects.push(Object {
            definition,
            name: name.map(|(_, t)| t.clone()).unwrap_or_default(),
            blam_tag: object.blam_tag.clone(),
            is_weapon: object.is_weapon,
            table: object.table.clone(),
            model: object.model.clone(),
            actor: object.actor.clone(),
            pieces,
            hidden: Vec::new(),
            extras: Vec::new(),
            regions: object.regions.clone(),
            frame: object.frame.clone(),
            tag,
        });
    }
    if let Some(tag) = lookup.keys().min() {
        return Err(format!("{tag} has a number and no row"));
    }
    for c in &input.colors {
        let known = |tag: &str| objects.iter().any(|o| o.piece(tag).is_some());
        if !known(&c.set) {
            return Err(format!("the color set {} has no row", c.set));
        }
        let piece = objects
            .iter_mut()
            .flat_map(|o| &mut o.pieces)
            .find(|p| same(&p.row.tag, &c.skin))
            .ok_or_else(|| format!("the color {} has no row", c.skin))?;
        if piece.color.replace(c.clone()).is_some() {
            return Err(format!("{} is two colors", c.skin));
        }
    }
    let hidden: Vec<Vec<Hidden>> = (input.objects.iter())
        .map(|o| hidden(o, &objects))
        .collect();
    for ((o, h), i) in objects.iter_mut().zip(hidden).zip(&input.objects) {
        o.hidden = h;
        o.extras = extras(input, i, o);
    }
    Ok(Catalog { objects })
}

/// What a model has that no table offers. Two objects can share a model, so
/// the rows of every object of that model count.
fn hidden(object: &ObjectInput, objects: &[Object]) -> Vec<Hidden> {
    let mut offered: HashSet<String> = HashSet::new();
    for o in objects.iter().filter(|o| same(&o.model, &object.model)) {
        for p in &o.pieces {
            offered.insert(key(&p.row.variant));
            offered.extend(p.permutations.iter().map(|(_, name)| key(name)));
        }
    }
    let mut out: BTreeMap<String, Hidden> = BTreeMap::new();
    for v in &object.variants {
        if !offered.contains(&key(&v.name)) {
            let h = out.entry(key(&v.name)).or_default();
            (h.name, h.variant) = (v.name.clone(), true);
        }
    }
    for r in &object.regions {
        for (name, _) in &r.permutations {
            if offered.contains(&key(name)) {
                continue;
            }
            let h = out.entry(key(name)).or_default();
            if h.name.is_empty() {
                h.name = name.clone();
            }
            h.regions.push(r.name.clone());
        }
    }
    out.into_values().collect()
}

/// The pieces no table offers. A variant without a mesh, or with those of a
/// piece there already, is left out.
fn extras(input: &Input, from: &ObjectInput, object: &Object) -> Vec<Piece> {
    let mut out: Vec<Piece> = Vec::new();
    for h in object.hidden.iter().filter(|h| h.variant) {
        let (Some(v), Some(code)) = (
            from.variants.iter().find(|v| same(&v.name, &h.name)),
            spare_code(from, &h.name),
        ) else {
            continue;
        };
        let on = |area: usize| {
            let region = area_region(&input.areas[area], area).ok()?;
            let (_, name) = v.regions.iter().find(|(r, _)| same(r, &region))?;
            Some(permutation(&from.regions, &region, name)?.0.clone())
        };
        let (body, head) = match object.is_weapon {
            true => (None, None),
            false => (on(CHEST), on(HELMET)),
        };
        let piece = Piece {
            row: Row {
                tag: format!("{}.{}", object.tag, v.name),
                variant: v.name.clone(),
                ..Row::default()
            },
            selection: None,
            code: Some(code),
            permutations: v.regions.clone(),
            body,
            head,
            color: None,
        };
        let Ok(parts) = object.parts(&piece) else {
            continue;
        };
        let known = |p: &Piece| object.parts(p).is_ok_and(|q| q == parts);
        if is_tag_name(&piece.row.tag)
            && (object.is_weapon || piece.body.is_some())
            && !object.pieces.iter().chain(&out).any(known)
        {
            out.push(piece);
        }
    }
    out
}

impl Catalog {
    pub fn object(&self, tag: &str) -> Option<&Object> {
        self.objects.iter().find(|o| same(&o.tag, tag))
    }

    fn piece(&self, tag: &str) -> Option<(&Object, &Piece)> {
        let object = self.object(object_of(tag)?)?;
        Some((object, object.piece(tag)?))
    }
}

// --------------------------------------------------------------------- look

/// `^Blam\.Customization\.[A-Za-z0-9_]+(\.[A-Za-z0-9_]+)?$`, at most 96.
pub fn is_tag_name(name: &str) -> bool {
    let word = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
    name.len() <= MAX_TAG_LENGTH
        && name
            .strip_prefix("Blam.Customization.")
            .is_some_and(|rest| match rest.split_once('.') {
                Some((object, skin)) => word(object) && word(skin),
                None => word(rest),
            })
}

fn is_color(text: &str) -> bool {
    text.len() == 7
        && text.strip_prefix('#').is_some_and(|hex| {
            hex.bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        })
}

/// A version 1 look document (docs/armory.md), as read: nothing checked.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Look {
    /// The set, and a helmet other than its own.
    pub armor: Option<(String, Option<String>)>,
    /// The player's own color over the set's, `#rrggbb`.
    pub color: Option<String>,
    /// Weapon tag to skin tag.
    pub weapons: Vec<(String, String)>,
}

impl Look {
    /// Check the document by itself, and put it in its clean form: the set's
    /// own helmet left out, the weapons in order.
    pub fn clean(mut self) -> Result<Look, Vec<String>> {
        let mut wrong = Vec::new();
        if let Some((set, helmet)) = &mut self.armor {
            for (what, name) in [
                ("armor.set", Some(&*set)),
                ("armor.helmet", helmet.as_ref()),
            ] {
                if name.is_some_and(|n| !is_tag_name(n)) {
                    wrong.push(format!("{what} is not a customization name"));
                }
            }
            if helmet.as_ref().is_some_and(|h| same(h, set)) {
                *helmet = None;
            }
        } else if self.weapons.is_empty() {
            wrong.push("the look is empty".into());
        }
        if self.color.as_ref().is_some_and(|c| !is_color(c)) {
            wrong.push("armor.color is not a color".into());
        } else if self.color.is_some() && self.armor.is_none() {
            wrong.push("a color needs an armor set".into());
        }
        if self.weapons.len() > MAX_WEAPONS {
            wrong.push(format!(
                "{} weapons; at most {MAX_WEAPONS}",
                self.weapons.len()
            ));
        }
        let mut seen = HashSet::new();
        for (weapon, skin) in &self.weapons {
            if !is_tag_name(weapon) || !is_tag_name(skin) {
                wrong.push(format!(
                    "{:?}: not a customization name",
                    weapon.chars().take(MAX_TAG_LENGTH).collect::<String>()
                ));
            } else if skin
                .strip_prefix(weapon.as_str())
                .is_none_or(|s| !s.starts_with('.'))
            {
                wrong.push(format!("{skin} is not a skin of {weapon}"));
            } else if !seen.insert(key(weapon)) {
                wrong.push(format!("{weapon} is named twice"));
            }
        }
        self.weapons.sort();
        if wrong.is_empty() && self.canonical().len() > MAX_LOOK_BYTES {
            wrong.push(format!("the look is over {MAX_LOOK_BYTES} bytes"));
        }
        if wrong.is_empty() {
            Ok(self)
        } else {
            Err(wrong)
        }
    }

    /// The canonical text of a clean look: sorted keys and no spaces. Names
    /// hold nothing JSON escapes.
    pub fn canonical(&self) -> String {
        let mut fields = Vec::new();
        if let Some((set, helmet)) = &self.armor {
            let color = self.color.as_ref().map(|c| format!("\"color\":\"{c}\","));
            let helmet = helmet.as_ref().map(|h| format!("\"helmet\":\"{h}\","));
            fields.push(format!(
                "\"armor\":{{{}{}\"set\":\"{set}\"}}",
                color.unwrap_or_default(),
                helmet.unwrap_or_default()
            ));
        }
        fields.push("\"schema_version\":1".into());
        if !self.weapons.is_empty() {
            let list: Vec<String> = (self.weapons.iter())
                .map(|(k, v)| format!("\"{k}\":\"{v}\""))
                .collect();
            fields.push(format!("\"weapons\":{{{}}}", list.join(",")));
        }
        format!("{{{}}}", fields.join(","))
    }
}

/// What a look comes to on the wire.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Resolved {
    /// `(definition, selection)`, one per object, the armor first.
    pub pairs: Vec<(usize, usize)>,
    /// The set whose helmet is worn, sent as one more pair after the others.
    pub helmet: Option<(usize, usize)>,
    /// Pieces that are their object's default: nothing is sent for them.
    pub defaults: Vec<String>,
    /// The entitlement packages the pieces belong to.
    pub packages: Vec<String>,
}

/// Resolve a clean look against the catalog.
pub fn resolve(catalog: &Catalog, look: &Look) -> Result<Resolved, Vec<String>> {
    let mut wrong = Vec::new();
    let mut out = Resolved::default();
    let find = |tag: &str, weapon: bool, wrong: &mut Vec<String>| {
        let found = catalog.piece(tag).filter(|(o, _)| o.is_weapon == weapon);
        if found.is_none() {
            let what = if weapon { "weapon skin" } else { "armor set" };
            wrong.push(format!("the game has no {what} {tag}"));
        }
        found
    };
    // A default is what is worn when nothing is sent, except under or as
    // another set's helmet.
    let take = |out: &mut Resolved, object: &Object, piece: &Piece, mix: bool| {
        let extra = object.extras.contains(piece);
        match piece.selection.or(piece.code.filter(|_| mix || extra)) {
            Some(s) => out.pairs.push((object.definition, s)),
            None => out.defaults.push(piece.row.tag.clone()),
        }
        let package = &piece.row.package;
        if !package.is_empty() && !out.packages.iter().any(|p| same(p, package)) {
            out.packages.push(package.clone());
        }
    };
    if let Some((set, helmet)) = &look.armor {
        let set = find(set, false, &mut wrong);
        let donor = helmet.as_ref().and_then(|h| find(h, false, &mut wrong));
        if let Some((object, piece)) = set {
            take(&mut out, object, piece, donor.is_some());
        }
        if let (Some((_, set)), Some((object, donor))) = (set, donor) {
            for p in [set, donor] {
                if p.code.is_none() {
                    wrong.push(format!("{} has no number and cannot be mixed", p.row.tag));
                } else if p.head.is_none() {
                    wrong.push(format!("{} has no separate helmet", p.row.tag));
                }
            }
            let mut only = Resolved::default();
            take(&mut only, object, donor, true);
            out.helmet = only.pairs.first().copied();
            for p in only.packages {
                if !out.packages.iter().any(|q| same(q, &p)) {
                    out.packages.push(p);
                }
            }
        }
    }
    for (_, skin) in &look.weapons {
        if let Some((object, piece)) = find(skin, true, &mut wrong) {
            take(&mut out, object, piece, false);
        }
    }
    let sent = out.pairs.len() + out.helmet.iter().len();
    if sent > MAX_PAIRS {
        wrong.push(format!(
            "{sent} choices; the game sends at most {MAX_PAIRS}"
        ));
    }
    if wrong.is_empty() {
        Ok(out)
    } else {
        Err(wrong)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SPARTAN: &str = "Blam.Customization.Trooper";

    fn mesh(asset: &str) -> Parts {
        Parts {
            skeletal: vec![Mesh {
                asset: asset.into(),
                class: String::new(),
                materials: vec![],
                attach: None,
                overlay: false,
            }],
            fixed: vec![],
        }
    }

    fn region(name: &str, permutations: &[&str]) -> Region {
        Region {
            name: name.into(),
            permutations: (permutations.iter())
                .map(|p| (p.to_string(), mesh(&format!("/Game/{name}/{p}.{p}"))))
                .collect(),
        }
    }

    fn row(tag: &str, variant: &str) -> Row {
        Row {
            tag: tag.into(),
            variant: variant.into(),
            ..Row::default()
        }
    }

    fn variant(name: &str, regions: &[(&str, &str)]) -> Variant {
        Variant {
            name: name.into(),
            regions: (regions.iter())
                .map(|(r, p)| (r.to_string(), p.to_string()))
                .collect(),
        }
    }

    fn selection(name: &str) -> Selection {
        Selection {
            name: name.into(),
            ..Selection::default()
        }
    }

    /// A trooper with a default, a set, a per-area color and a set without a
    /// helmet of its own, and `weapons` weapons with one skin each.
    fn input(weapons: usize) -> Input {
        let mut areas: [Vec<AreaEntry>; 7] = Default::default();
        for (area, region) in [(HELMET, "head"), (CHEST, "body")] {
            areas[area] = vec![
                AreaEntry::default(),
                AreaEntry {
                    name: "red".into(),
                    bits: vec![(region.into(), "red_001".into())],
                },
            ];
        }
        let mut red = row(&format!("{SPARTAN}.Red_001"), "");
        red.per_area = true;
        red.package = "Blam.CustomizationPackage.Paint".into();
        red.areas[HELMET] = "red".into();
        red.areas[CHEST] = "red".into();
        let mut picks = [None; 7];
        (picks[HELMET], picks[CHEST]) = (Some(1), Some(1));
        let both = |n: &'static str| variant(n, &[("body", n), ("head", n)]);
        let mut objects = vec![ObjectInput {
            table: "DT_Trooper".into(),
            model: "m/trooper".into(),
            actor: "BP_Trooper".into(),
            rows: vec![
                row(&format!("{SPARTAN}.Default"), "default"),
                row(&format!("{SPARTAN}.Set_001"), "set_001"),
                red,
                row(&format!("{SPARTAN}.Old_001"), "old_001"),
            ],
            selections: vec![
                selection("old_001"),
                selection("set_001"),
                Selection {
                    name: "red".into(),
                    per_area: true,
                    areas: picks,
                },
            ],
            variants: vec![
                both("default"),
                both("set_001"),
                both("old_001"),
                both("stone_001"),
            ],
            regions: vec![
                region(
                    "body",
                    &["default", "Set_001", "Red_001", "old_001", "stone_001"],
                ),
                region("head", &["default", "Set_001", "Red_001", "stone_001"]),
            ],
            ..ObjectInput::default()
        }];
        let mut lookup = vec![
            (format!("{SPARTAN}.Old_001"), 0, 0),
            (format!("{SPARTAN}.Set_001"), 0, 1),
            (format!("{SPARTAN}.Red_001"), 0, 2),
        ];
        for w in 0..weapons {
            let tag = format!("Blam.Customization.W{w}");
            objects.push(ObjectInput {
                is_weapon: true,
                table: format!("DT_W{w}"),
                model: format!("m/w{w}"),
                actor: format!("BP_W{w}"),
                rows: vec![
                    row(&format!("{tag}.Plain"), "plain"),
                    row(&format!("{tag}.Gold_001"), "gold_001"),
                ],
                selections: vec![selection("gold_001")],
                // Regions with permutations of their own names.
                variants: vec![
                    variant("plain", &[("grip", "a"), ("blade", "")]),
                    variant("gold_001", &[("grip", "a"), ("blade", "shiny")]),
                ],
                regions: vec![region("Grip", &["A"]), region("Blade", &["Shiny"])],
                ..ObjectInput::default()
            });
            lookup.push((format!("{tag}.Gold_001"), w + 1, 0));
        }
        Input {
            objects,
            areas,
            lookup,
            colors: vec![Color {
                set: format!("{SPARTAN}.Set_001"),
                skin: format!("{SPARTAN}.Red_001"),
                ..Color::default()
            }],
            object_names: vec![],
        }
    }

    fn piece<'c>(c: &'c Catalog, leaf: &str) -> &'c Piece {
        c.objects[0].piece(&format!("{SPARTAN}.{leaf}")).unwrap()
    }

    #[test]
    fn rows_selections_and_permutations_join() {
        let c = build(&input(1)).unwrap();
        let red = piece(&c, "red_001");
        assert_eq!((red.selection, red.mixable()), (Some(2), true));
        assert_eq!(red.head.as_deref(), Some("Red_001"));
        assert!(red.color.is_some());
        // No head of its own; and a head, but none of the game's numbers.
        assert_eq!(piece(&c, "Old_001").head, None);
        assert!(!piece(&c, "Old_001").mixable());
        assert!(piece(&c, "Default").head.is_some());
        assert_eq!(piece(&c, "Default").selection, None);
        assert_eq!(piece(&c, "Default").code, Some(127));
        assert!(piece(&c, "Default").mixable());
        let gold = c.objects[1]
            .piece("Blam.Customization.W0.Gold_001")
            .unwrap();
        let parts = c.objects[1].parts(gold).unwrap();
        assert_eq!(parts.skeletal.len(), 2, "one mesh from each region");
        assert_eq!(gold.head, None);
        assert_eq!(
            c.objects[1]
                .parts(&c.objects[1].pieces[0])
                .unwrap()
                .skeletal
                .len(),
            1
        );
    }

    #[test]
    fn parts_without_bones_hang_on_the_actors_mesh() {
        let mut i = input(1);
        for r in &mut i.objects[1].regions {
            for (_, p) in &mut r.permutations {
                p.fixed = std::mem::take(&mut p.skeletal);
            }
        }
        let bare = build(&i).unwrap();
        let o = &bare.objects[1];
        assert!(o.parts(&o.pieces[1]).unwrap_err().contains("no mesh"));
        i.objects[1].frame = mesh("/Game/SK.SK").skeletal.pop();
        let c = build(&i).unwrap();
        let o = &c.objects[1];
        let parts = o.parts(&o.pieces[1]).unwrap();
        assert_eq!(parts.skeletal[0].asset, "/Game/SK.SK");
        assert_eq!((parts.skeletal.len(), parts.fixed.len()), (1, 2));
    }

    #[test]
    fn what_no_table_offers_is_hidden() {
        let mut i = input(2);
        // Two weapons of one model: neither hides the other's variants.
        i.objects[2].model = i.objects[1].model.clone();
        i.objects[1]
            .variants
            .push(variant("only_2", &[("grip", "a")]));
        i.objects[2]
            .variants
            .push(variant("only_2", &[("grip", "a")]));
        i.objects[2].rows[1].variant = "only_2".into();
        i.objects[2].selections[0].name = "only_2".into();
        let c = build(&i).unwrap();
        let stone = Hidden {
            name: "stone_001".into(),
            variant: true,
            regions: vec!["body".into(), "head".into()],
        };
        assert_eq!(c.objects[0].hidden, [stone]);
        let [extra] = &c.objects[0].extras[..] else {
            panic!("{:?}", c.objects[0].extras)
        };
        assert_eq!(extra.row.tag, format!("{SPARTAN}.stone_001"));
        assert_eq!((extra.selection, extra.code), (None, Some(124)));
        assert!(extra.mixable());
        assert_eq!(c.objects[1].hidden, []);
        assert_eq!(c.objects[2].hidden, []);
    }

    #[test]
    fn only_variants_that_can_be_told_apart_are_extra() {
        let mut i = input(1);
        let weapon = &mut i.objects[1];
        let of = |name: &str, blade: &str| variant(name, &[("grip", "a"), ("blade", blade)]);
        weapon.variants.extend([
            of("same_001", "shiny"),
            of("dull_001", "dull"),
            of("dull_002", "dull"),
            of("gone_001", "lost"),
            variant("void_001", &[("grip", "")]),
        ]);
        let dull = region("Blade", &["Dull"]).permutations.remove(0);
        weapon.regions[1].permutations.push(dull);
        let c = build(&i).unwrap();
        let names: Vec<_> = (c.objects[1].extras.iter())
            .map(|p| (p.row.variant.as_str(), p.code))
            .collect();
        assert_eq!(names, [("dull_001", Some(124))]);
        let mut worn = look("Set_001", None, 0);
        worn.weapons = vec![(
            "Blam.Customization.W0".into(),
            "Blam.Customization.W0.Dull_001".into(),
        )];
        let r = resolve(&c, &worn).unwrap();
        assert_eq!((r.pairs, r.defaults.len()), (vec![(0, 1), (1, 124)], 0));
        // A model whose variants reach down to the numbers in use.
        assert_eq!(spare_code(&i.objects[1], "gold_001"), Some(126));
        i.objects[1].selections = vec![Selection::default(); 127];
        assert_eq!(spare_code(&i.objects[1], "gold_001"), None);
        assert_eq!(spare_code(&i.objects[1], "plain"), Some(127));
    }

    #[test]
    fn a_link_that_does_not_hold_is_an_error() {
        type Change = fn(&mut Input);
        let broken: [(&str, Change); 11] = [
            ("and the selection", |i| {
                i.objects[0].selections[1].name = "x".into()
            }),
            ("only one of row", |i| {
                i.objects[0].selections[2].per_area = false
            }),
            ("Helmet is", |i| {
                i.objects[0].selections[2].areas[HELMET] = Some(0)
            }),
            ("no number", |i| drop(i.lookup.remove(1))),
            ("no variant", |i| drop(i.objects[0].variants.remove(0))),
            ("no row", |i| {
                i.lookup.push(("Blam.Customization.Q.Z".into(), 5, 0))
            }),
            ("two tags", |i| i.lookup[1].2 = 0),
            ("numbered under", |i| i.lookup[0].1 = 7),
            ("the color", |i| {
                i.colors[0].skin = "Blam.Customization.Q.Z".into()
            }),
            // The actor lost a set's body; and a set that names no body.
            ("Set_001: BP_Trooper has no body", |i| {
                drop(i.objects[0].regions[0].permutations.remove(1))
            }),
            ("Set_001: BP_Trooper has no body", |i| {
                drop(i.objects[0].variants[1].regions.remove(0))
            }),
        ];
        for (want, change) in broken {
            let mut i = input(1);
            change(&mut i);
            let e = build(&i).unwrap_err();
            assert!(e.contains(want), "{want:?} not in {e:?}");
        }
    }

    #[test]
    fn tag_names_follow_the_contract() {
        for good in ["Blam.Customization.A", "Blam.Customization.A_1.b_2"] {
            assert!(is_tag_name(good), "{good}");
        }
        for bad in [
            "",
            "Blam.Customization.",
            "Blam.Customization.A.",
            "Blam.Customization.A.B.C",
            "blam.customization.A",
            "Blam.Customization.A-B",
            "Blam.Customization.A\n",
            "/Game/A",
        ] {
            assert!(!is_tag_name(bad), "{bad:?}");
        }
        let name = |n: usize| format!("Blam.Customization.{}", "a".repeat(n - 19));
        assert!(is_tag_name(&name(96)) && !is_tag_name(&name(97)));
        assert_eq!(
            object_of("Blam.Customization.A.B"),
            Some("Blam.Customization.A")
        );
        assert_eq!(object_of("Blam.Customization.A"), None);
    }

    fn look(set: &str, helmet: Option<&str>, weapons: usize) -> Look {
        Look {
            armor: Some((
                format!("{SPARTAN}.{set}"),
                helmet.map(|h| format!("{SPARTAN}.{h}")),
            )),
            color: None,
            weapons: (0..weapons)
                .map(|w| {
                    let tag = format!("Blam.Customization.W{w}");
                    (tag.clone(), format!("{tag}.Gold_001"))
                })
                .collect(),
        }
    }

    #[test]
    fn a_look_is_checked_by_itself() {
        let own = look("Set_001", Some("set_001"), 1).clean().unwrap();
        assert_eq!(
            own.canonical(),
            "{\"armor\":{\"set\":\"Blam.Customization.Trooper.Set_001\"},\
             \"schema_version\":1,\
             \"weapons\":{\"Blam.Customization.W0\":\"Blam.Customization.W0.Gold_001\"}}"
        );
        assert!(Look::default().clean().is_err());
        assert!(look("Set_001", None, 24).clean().is_ok());
        assert!(look("Set_001", None, 25).clean().is_err());
        let with = |weapon: &str, skin: &str| Look {
            color: None,
            armor: None,
            weapons: vec![
                (
                    "Blam.Customization.W0".into(),
                    "Blam.Customization.W0.A".into(),
                ),
                (weapon.into(), skin.into()),
            ],
        };
        assert!(with("Blam.Customization.W1", "Blam.Customization.W1.A")
            .clean()
            .is_ok());
        assert!(with("Blam.Customization.W1", "Blam.Customization.W11.A")
            .clean()
            .is_err());
        assert!(with("Blam.Customization.W0", "Blam.Customization.W0.B")
            .clean()
            .is_err());
        assert!(with("Blam.Customization.w0", "Blam.Customization.w0.B")
            .clean()
            .is_err());
    }

    #[test]
    fn a_look_resolves_to_pairs_and_a_donor() {
        let c = build(&input(2)).unwrap();
        let r = resolve(&c, &look("Set_001", Some("Red_001"), 2)).unwrap();
        assert_eq!(r.pairs, [(0, 1), (1, 0), (2, 0)]);
        assert_eq!(r.helmet, Some((0, 2)));
        assert_eq!(r.packages, ["Blam.CustomizationPackage.Paint"]);
        let r = resolve(&c, &look("default", None, 0)).unwrap();
        assert_eq!((r.pairs.len(), r.defaults.len()), (0, 1));
        let r = resolve(&c, &look("Default", Some("Red_001"), 0)).unwrap();
        assert_eq!((r.pairs, r.helmet), (vec![(0, 127)], Some((0, 2))));
        let r = resolve(&c, &look("Red_001", Some("Default"), 0)).unwrap();
        assert_eq!((r.pairs, r.helmet), (vec![(0, 2)], Some((0, 127))));
        for (set, helmet) in [
            ("Old_001", "Red_001"),
            ("Red_001", "Old_001"),
            ("Red_001", "Nothing"),
        ] {
            assert!(
                resolve(&c, &look(set, Some(helmet), 0)).is_err(),
                "{set} {helmet}"
            );
        }
        // Armor is not a weapon, nor a weapon armor.
        let mut swapped = look("Set_001", None, 0);
        swapped.weapons = vec![(SPARTAN.into(), format!("{SPARTAN}.Red_001"))];
        assert!(resolve(&c, &swapped).is_err());
        swapped = look("Set_001", None, 0);
        swapped.armor = Some(("Blam.Customization.W0.Gold_001".into(), None));
        assert!(resolve(&c, &swapped).is_err());
    }

    #[test]
    fn nineteen_choices_fit_and_twenty_do_not() {
        let c = build(&input(18)).unwrap();
        let full = look("Set_001", Some("Red_001"), 17);
        let r = resolve(&c, &full).unwrap();
        assert_eq!(r.pairs.len() + 1, MAX_PAIRS);
        assert!(resolve(&c, &look("Set_001", None, 18)).is_ok());
        assert!(resolve(&c, &look("Set_001", Some("Red_001"), 18)).is_err());
    }

    #[test]
    fn a_mesh_component_reads_out() {
        use crate::props::Name;
        use crate::usmap::{Prop, Schema};
        let mut usmap = Usmap::default();
        let mut put = |name: &str, members: Vec<(&str, PropType)>| {
            let props: Vec<Prop> = (members.into_iter().enumerate())
                .map(|(i, (n, ty))| Prop {
                    schema_index: i as u16,
                    array_dim: 1,
                    name: n.into(),
                    ty,
                })
                .collect();
            let schema = Schema {
                name: name.into(),
                super_name: None,
                prop_count: props.len() as u16,
                props,
            };
            usmap.structs.insert(name.into(), schema);
        };
        let of = |n: &str| PropType::Struct(n.into());
        let list = |n: &str| PropType::Array(Box::new(of(n)));
        let map = |n: &str| PropType::Map(Box::new(PropType::Name), Box::new(of(n)));
        put("C", vec![("RuntimeRegions", map("R"))]);
        let names = PropType::Array(Box::new(PropType::Name));
        put("T", vec![("ComponentTags", names)]);
        put("R", vec![("Permutations", map("P"))]);
        put(
            "P",
            vec![("SkeletalMeshes", list("M")), ("StaticMeshes", list("M"))],
        );
        put(
            "M",
            vec![
                ("Asset", PropType::SoftObject),
                ("MaterialOverrides", list("O")),
                ("ParentBoneName", PropType::Name),
                ("Transform", of("Transform")),
            ],
        );
        put(
            "O",
            vec![
                ("MaterialSlotName", PropType::Name),
                ("OverrideMaterial", PropType::SoftObject),
            ],
        );
        put(
            "Transform",
            vec![
                ("Rotation", of("Quat")),
                ("Translation", of("Vector")),
                ("Scale3D", of("Vector")),
            ],
        );
        let mut pkg = ZenPackage::bare_tag("b", "/Game/Tags/a-b", 0);
        let mut n = |s: &str| {
            pkg.names.names.push(s.into());
            Name {
                index: pkg.names.names.len() as u32 - 1,
                number: 0,
            }
        };
        let block = |values: Vec<(u16, Val)>| Block { values };
        let soft = |p, a| Val::SoftObject {
            package: p,
            asset: a,
            sub: String::new(),
        };
        let (package, asset) = (n("/Game/SM"), n("SM"));
        let over = block(vec![
            (0, Val::Name(n("Slot"))),
            (1, soft(n("/Game/MI"), n("MI"))),
        ]);
        let quarter = [0.0f64, 0.0, 0.5, 0.5];
        let turned = quarter.iter().flat_map(|v| v.to_le_bytes()).collect();
        // Scale left out, location masked as zero.
        let transform = block(vec![(0, Val::Native(turned)), (1, Val::Zeroed)]);
        let fixed = block(vec![
            (0, soft(package, asset)),
            (1, Val::Array(vec![Val::Struct(over)])),
            (2, Val::Name(n("Bone"))),
            (3, Val::Struct(transform)),
        ]);
        let none = n("None");
        let shell = n(OVERLAY_TAG);
        let empty = block(vec![(0, soft(none, none))]);
        let permutation = block(vec![
            (0, Val::Array(vec![Val::Struct(empty)])),
            (1, Val::Array(vec![Val::Struct(fixed)])),
        ]);
        let one = |name, b| Val::Map(vec![(Val::Name(name), Val::Struct(b))]);
        let region = block(vec![(0, one(n("gold"), permutation))]);
        let component = block(vec![(0, one(n("default"), region))]);

        let read = regions(&pkg, &usmap, "C", &component).unwrap().unwrap();
        assert_eq!((read.len(), read[0].name.as_str()), (1, "default"));
        let (name, parts) = &read[0].permutations[0];
        assert_eq!(name, "gold");
        assert!(parts.skeletal.is_empty(), "an unset asset is no mesh");
        let mesh = &parts.fixed[0];
        assert_eq!(mesh.asset, "/Game/SM.SM");
        assert_eq!(mesh.materials[0].slot, "Slot");
        assert_eq!(mesh.materials[0].asset, "/Game/MI.MI");
        let attach = mesh.attach.as_ref().unwrap();
        assert_eq!(attach.bone, "Bone");
        assert_eq!(attach.rotation, quarter);
        assert_eq!((attach.location, attach.scale), ([0.0; 3], [1.0; 3]));
        assert_eq!(regions(&pkg, &usmap, "C", &Block::default()), Ok(None));

        let tags = |v: Option<Val>| {
            let values = v.into_iter().map(|v| (0, v)).collect();
            tags_of(&pkg, &usmap, "T", &Block { values })
        };
        let set = tags(Some(Val::Array(vec![Val::Name(shell)])));
        assert_eq!(set, Ok(Some(vec![OVERLAY_TAG.to_string()])));
        assert_eq!(tags(None), Ok(None), "left to the parent");
        assert_eq!(tags(Some(Val::Zeroed)), Ok(Some(vec![])));
        assert!(tags(Some(Val::Array(vec![Val::Zeroed]))).is_err());
    }
}
