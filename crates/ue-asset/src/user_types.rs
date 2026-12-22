//! User-defined structs and enums: Blueprint-side types whose reflection
//! lives in their own cooked package, not in the game binary, so no `.usmap`
//! lists them. A data table whose rows are one of these needs its schema
//! read from that package first.
//!
//! A `UUserDefinedStruct` export is
//!
//! ```text
//! property block     its own properties (a Guid)
//! u32                "has guid" flag, zero
//! i32                super struct
//! i32 count + refs   children (UObject fields; none in a cook)
//! i32 count          member records, in schema order:
//!     name           record type: `TextProperty`, `StructProperty`...
//!     name           the member's name, `Title_3_<guid>` as authored
//!     u32            object flags
//!     i32 i32 u64    array dimension, element size, property flags
//!     u16 name u8    replication: index, notify function, condition
//!     ...            by type: the struct, enum or class it refers to, or a
//!                    whole nested record for a container's element
//! u32 u32            script sizes, zero
//! u32                struct flags
//! property block     the default instance, in this very struct's schema
//! ```
//!
//! That last block is the proof: it only consumes the export exactly when
//! the schema read above it is right, so [`register`] checks it.

use crate::edit::export_class;
use crate::package::ZenPackage;
use crate::props::{self, Cursor, Val};
use crate::tagwrap::{resolve_import, ImportTarget};
use crate::usmap::{Prop, PropType, Schema};
use crate::zen::{ObjectIndex, ScriptObjects};
use crate::Usmap;

/// Reads a package's chunk by its full name (`/Game/...`).
pub type Load<'l> = dyn FnMut(&str) -> Result<Vec<u8>, String> + 'l;

/// A member name as its author typed it: the editor appends `_<n>_<guid>`.
pub fn authored_name(name: &str) -> &str {
    let Some((head, guid)) = name.rsplit_once('_') else {
        return name;
    };
    if guid.len() != 32 || !guid.bytes().all(|b| b.is_ascii_hexdigit()) {
        return name;
    }
    match head.rsplit_once('_') {
        Some((base, n))
            if !base.is_empty() && !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) =>
        {
            base
        }
        _ => name,
    }
}

/// A type a member refers to.
enum Target {
    None,
    /// A native type, by leaf name.
    Script(String),
    /// A type in another package.
    Package(ImportTarget),
}

struct Reader<'a, 'l> {
    pkg: &'a ZenPackage,
    scripts: &'a ScriptObjects,
    usmap: &'a mut Usmap,
    load: &'a mut Load<'l>,
}

impl Reader<'_, '_> {
    fn target(&self, index: i32) -> Result<Target, String> {
        if index == 0 {
            return Ok(Target::None);
        }
        if let Some(t) = resolve_import(self.pkg, index) {
            return Ok(Target::Package(t));
        }
        usize::try_from(-(index as i64) - 1)
            .ok()
            .and_then(|i| self.pkg.import_map.get(i))
            .and_then(|id| self.scripts.leaf(ObjectIndex(*id)))
            .map(|s| Target::Script(s.to_string()))
            .ok_or_else(|| format!("object reference {index} does not resolve"))
    }

    fn field(&mut self, c: &mut Cursor<'_>) -> Result<Prop, String> {
        let eof = |e: props::Error| e.to_string();
        let kind = c.name().map_err(eof)?;
        let kind = self.pkg.mapped_name(kind.index, kind.number);
        let name = c.name().map_err(eof)?;
        let name = self.pkg.mapped_name(name.index, name.number);
        c.u32().map_err(eof)?;
        let dim = c.u32().map_err(eof)?;
        let array_dim = u8::try_from(dim)
            .ok()
            .filter(|d| *d > 0)
            .ok_or_else(|| format!("{name}: array dimension {dim}"))?;
        // Element size, property flags, and the replication triple.
        c.bytes(4 + 8 + 2 + 8 + 1).map_err(eof)?;
        let mut object = || c.u32().map(|v| v as i32).map_err(eof);
        let ty = match kind.as_str() {
            "ByteProperty" => match self.target(object()?)? {
                Target::None => PropType::Byte,
                t => PropType::Enum(Box::new(PropType::Byte), self.enum_name(t)?),
            },
            "EnumProperty" => {
                let t = self.target(object()?)?;
                let name = self.enum_name(t)?;
                PropType::Enum(Box::new(self.field(c)?.ty), name)
            }
            "BoolProperty" => {
                c.bytes(6).map_err(eof)?;
                PropType::Bool
            }
            "Int8Property" => PropType::Int8,
            "Int16Property" => PropType::Int16,
            "IntProperty" => PropType::Int,
            "Int64Property" => PropType::Int64,
            "UInt16Property" => PropType::UInt16,
            "UInt32Property" => PropType::UInt32,
            "UInt64Property" => PropType::UInt64,
            "FloatProperty" => PropType::Float,
            "DoubleProperty" => PropType::Double,
            "NameProperty" => PropType::Name,
            "StrProperty" => PropType::Str,
            "TextProperty" => PropType::Text,
            "ObjectProperty" => {
                object()?;
                PropType::Object
            }
            "WeakObjectProperty" => {
                object()?;
                PropType::WeakObject
            }
            "LazyObjectProperty" => {
                object()?;
                PropType::LazyObject
            }
            "InterfaceProperty" => {
                object()?;
                PropType::Interface
            }
            "SoftObjectProperty" => {
                object()?;
                PropType::SoftObject
            }
            // A class reference also names the base class it is limited to.
            "ClassProperty" => {
                object()?;
                object()?;
                PropType::Object
            }
            "SoftClassProperty" => {
                object()?;
                object()?;
                PropType::SoftObject
            }
            "StructProperty" => match self.target(object()?)? {
                Target::None => return Err(format!("{name}: a struct member of no struct")),
                Target::Script(s) => PropType::Struct(s),
                Target::Package(t) => {
                    PropType::Struct(register(self.usmap, self.scripts, &t, self.load)?)
                }
            },
            "ArrayProperty" => PropType::Array(Box::new(self.field(c)?.ty)),
            "SetProperty" => PropType::Set(Box::new(self.field(c)?.ty)),
            "OptionalProperty" => PropType::Optional(Box::new(self.field(c)?.ty)),
            "MapProperty" => {
                let key = self.field(c)?.ty;
                PropType::Map(Box::new(key), Box::new(self.field(c)?.ty))
            }
            other => return Err(format!("{name}: member type {other} is not modelled")),
        };
        Ok(Prop {
            schema_index: 0,
            array_dim,
            name,
            ty,
        })
    }

    fn enum_name(&mut self, t: Target) -> Result<String, String> {
        match t {
            Target::None => Ok(String::new()),
            Target::Script(s) => Ok(s),
            Target::Package(t) => {
                if !self.usmap.enums.contains_key(&t.package) {
                    let data = (self.load)(&t.package)?;
                    let entries = read_enum(&data, self.usmap, self.scripts)
                        .map_err(|e| format!("{}: {e}", t.package))?;
                    self.usmap.enums.insert(t.package.clone(), entries);
                }
                Ok(t.package)
            }
        }
    }
}

/// Read a user-defined enum's entries, by the display names its author gave
/// them (the internal ones are all `NewEnumerator<n>`).
fn read_enum(
    data: &[u8],
    usmap: &Usmap,
    scripts: &ScriptObjects,
) -> Result<Vec<(i64, String)>, String> {
    const CLASS: &str = "UserDefinedEnum";
    let pkg = ZenPackage::parse(data).map_err(|e| e.to_string())?;
    let index = (0..pkg.export_map.len())
        .find(|i| export_class(&pkg, scripts, *i).as_deref() == Some(CLASS))
        .ok_or("no user-defined enum in the package")?;
    let bytes = pkg.export_bytes(index).ok_or("export out of range")?;
    let (block, used) = props::decode_prefix(usmap, CLASS, bytes).map_err(|e| e.to_string())?;
    let mut display = std::collections::HashMap::new();
    for (slot, value) in &block.values {
        let named = usmap.resolve(CLASS, *slot).map(|(_, p)| p.name.as_str());
        if let (Some("DisplayNameMap"), Val::Map(pairs)) = (named, value) {
            for (k, v) in pairs {
                if let (Val::Name(k), Val::Text(t)) = (k, v) {
                    if let Some(text) = props::read_text(t).and_then(|t| t.source) {
                        display.insert(pkg.mapped_name(k.index, k.number), text);
                    }
                }
            }
        }
    }
    let mut c = Cursor { b: bytes, at: used };
    let eof = |e: props::Error| e.to_string();
    if c.u32().map_err(eof)? != 0 {
        return Err("the enum carries an object guid".into());
    }
    let count = c.u32().map_err(eof)?;
    let mut entries = Vec::new();
    for _ in 0..count {
        let n = c.name().map_err(eof)?;
        let full = pkg.mapped_name(n.index, n.number);
        let short = full.rsplit("::").next().unwrap_or(&full);
        let value = c.u64().map_err(eof)? as i64;
        let text = display.get(short).cloned();
        entries.push((value, text.unwrap_or_else(|| short.to_string())));
    }
    Ok(entries)
}

/// Read the user-defined struct `target` names, and every struct and enum it
/// is built from, into `usmap`; returns the name its schema is filed under.
/// That is the full package path: a leaf could collide with a native struct.
pub fn register(
    usmap: &mut Usmap,
    scripts: &ScriptObjects,
    target: &ImportTarget,
    load: &mut Load<'_>,
) -> Result<String, String> {
    let key = target.package.clone();
    if usmap.structs.contains_key(&key) {
        return Ok(key);
    }
    let data = load(&key)?;
    read_struct(&data, usmap, scripts, target, load).map_err(|e| format!("{key}: {e}"))?;
    Ok(key)
}

fn read_struct(
    data: &[u8],
    usmap: &mut Usmap,
    scripts: &ScriptObjects,
    target: &ImportTarget,
    load: &mut Load<'_>,
) -> Result<(), String> {
    const CLASS: &str = "UserDefinedStruct";
    let eof = |e: props::Error| e.to_string();
    let pkg = ZenPackage::parse(data).map_err(|e| e.to_string())?;
    let index = (0..pkg.export_map.len())
        .find(|i| {
            pkg.export_map[*i].public_export_hash == target.object_hash
                && export_class(&pkg, scripts, *i).as_deref() == Some(CLASS)
        })
        .ok_or("no user-defined struct with the hash the import names")?;
    let bytes = pkg.export_bytes(index).ok_or("export out of range")?;
    let (_, used) = props::decode_prefix(usmap, CLASS, bytes).map_err(eof)?;
    let mut c = Cursor { b: bytes, at: used };
    for what in ["object guid", "super struct", "child object"] {
        let n = c.u32().map_err(eof)?;
        if n != 0 {
            return Err(format!("an unexpected {what} ({n:#x})"));
        }
    }
    let count = c.u32().map_err(eof)?;
    let mut reader = Reader {
        pkg: &pkg,
        scripts,
        usmap,
        load,
    };
    let mut slot = 0u16;
    let mut members = Vec::new();
    for _ in 0..count {
        let mut p = reader.field(&mut c)?;
        p.schema_index = slot;
        slot = slot
            .checked_add(p.array_dim as u16)
            .ok_or("too many members")?;
        members.push(p);
    }
    if c.bytes(8).map_err(eof)? != [0; 8] {
        return Err("the struct carries a script".into());
    }
    c.u32().map_err(eof)?; // struct flags

    let key = &target.package;
    usmap.structs.insert(
        key.clone(),
        Schema {
            name: key.clone(),
            super_name: None,
            prop_count: slot,
            props: members,
        },
    );
    // The default instance has to end exactly where the export does.
    let checked = props::decode_prefix(usmap, key, &bytes[c.at..]).map_err(eof);
    let wrong = match checked {
        Ok((_, n)) if c.at + n == bytes.len() => return Ok(()),
        Ok((_, n)) => format!(
            "the default instance ends at {:#x} of {:#x}",
            c.at + n,
            bytes.len()
        ),
        Err(e) => format!("the default instance does not decode: {e}"),
    };
    usmap.structs.remove(key);
    Err(wrong)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::datatable;
    use crate::edit::ExportEdit;
    use crate::package::public_export_hash;
    use crate::props::{Block, Name};

    const STRUCT: &str = "/Game/Test/S_Row";
    const ENUM: &str = "/Game/Test/E_Kind";
    /// `/Script` object ids carry this tag in their top two bits.
    const SCRIPT: u64 = 1 << 62;
    const ROW_ENUM_IMPORT: i32 = -1;

    fn schema(name: &str, props: Vec<(&str, PropType)>) -> Schema {
        Schema {
            name: name.into(),
            super_name: None,
            prop_count: props.len() as u16,
            props: props
                .into_iter()
                .enumerate()
                .map(|(i, (name, ty))| Prop {
                    schema_index: i as u16,
                    array_dim: 1,
                    name: name.into(),
                    ty,
                })
                .collect(),
        }
    }

    fn native_usmap() -> Usmap {
        let mut usmap = Usmap::default();
        let display = PropType::Map(Box::new(PropType::Name), Box::new(PropType::Text));
        for s in [
            schema(
                "UserDefinedStruct",
                vec![("Guid", PropType::Struct("Guid".into()))],
            ),
            schema("UserDefinedEnum", vec![("DisplayNameMap", display)]),
            schema("GameplayTag", vec![("TagName", PropType::Name)]),
            schema("DataTable", vec![("RowStruct", PropType::Object)]),
        ] {
            usmap.structs.insert(s.name.clone(), s);
        }
        usmap
    }

    fn scripts() -> ScriptObjects {
        let mut s = ScriptObjects::default();
        for (i, path) in [
            "/Script/CoreUObject/UserDefinedStruct",
            "/Script/Engine/UserDefinedEnum",
            "/Script/GameplayTags/GameplayTag",
        ]
        .into_iter()
        .enumerate()
        {
            s.paths.insert(SCRIPT | i as u64, path.to_string());
        }
        s
    }

    fn package(path: &str, names: &[&str], class: u64, body: Vec<u8>) -> ZenPackage {
        let mut pkg = ZenPackage::bare_tag("effect", path, 0);
        for n in names {
            pkg.names.intern(n);
        }
        let leaf = path.rsplit('/').next().unwrap();
        pkg.export_map[0].class = SCRIPT | class;
        pkg.export_map[0].public_export_hash = public_export_hash(leaf);
        pkg.export_map[0].cooked_serial_size = body.len() as u64;
        pkg.export_data = body;
        pkg
    }

    fn name(pkg: &ZenPackage, s: &str) -> [u8; 8] {
        let index = pkg.names.names.iter().position(|n| n == s).unwrap() as u64;
        index.to_le_bytes()
    }

    /// A member record up to its type's own bytes.
    fn member(pkg: &ZenPackage, kind: &str, member: &str) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend(name(pkg, kind));
        out.extend(name(pkg, member));
        out.extend(0x0020_0001u32.to_le_bytes());
        out.extend(1u32.to_le_bytes());
        out.extend([0; 4 + 8 + 2]);
        out.extend(name(pkg, "None"));
        out.push(0);
        out
    }

    fn text(s: &str) -> Vec<u8> {
        let mut out = vec![0, 0, 0, 0, 0xff, 1, 0, 0, 0];
        out.extend((s.len() as u32 + 1).to_le_bytes());
        out.extend(s.as_bytes());
        out.push(0);
        out
    }

    fn enum_package() -> ZenPackage {
        let names = ["NewEnumerator0", "E_Kind::NewEnumerator0", "E_Kind::E_MAX"];
        let pkg = package(ENUM, &names, 1, Vec::new());
        let index = |s| Name {
            index: u64::from_le_bytes(name(&pkg, s)) as u32,
            number: 0,
        };
        let block = Block {
            values: vec![(
                0,
                Val::Map(vec![(
                    Val::Name(index("NewEnumerator0")),
                    Val::Text(text("Helmet")),
                )]),
            )],
        };
        let mut body = block.encode(&native_usmap(), "UserDefinedEnum").unwrap();
        body.extend([0; 4]);
        body.extend(2u32.to_le_bytes());
        for (n, v) in [(names[1], 0i64), (names[2], 1)] {
            body.extend(name(&pkg, n));
            body.extend(v.to_le_bytes());
        }
        body.push(1);
        package(ENUM, &names, 1, body)
    }

    /// `S_Row { FText Title; E_Kind Kind; TArray<FGameplayTag> Tags; }`, its
    /// default instance's title being `default`.
    fn struct_package(default: &str) -> ZenPackage {
        let names = [
            "None",
            "TextProperty",
            "ByteProperty",
            "ArrayProperty",
            "StructProperty",
            "Title_3_0123456789ABCDEF0123456789ABCDEF",
            "Kind",
            "Tags",
        ];
        let base = package(STRUCT, &names, 0, Vec::new());
        // The struct's own guid, then object guid flag, super, children.
        let mut body = vec![0x00, 0x03];
        body.extend([7; 16]);
        body.extend([0; 12]);
        body.extend(3u32.to_le_bytes());
        body.extend(member(&base, "TextProperty", names[5]));
        body.extend(member(&base, "ByteProperty", "Kind"));
        body.extend(ROW_ENUM_IMPORT.to_le_bytes());
        body.extend(member(&base, "ArrayProperty", "Tags"));
        body.extend(member(&base, "StructProperty", "Tags"));
        body.extend((-2i32).to_le_bytes());
        body.extend([0; 12]);
        // Default instance: all three members, the last two zeroed.
        body.extend([0x80, 0x07, 0b110]);
        body.extend(text(default));
        let mut pkg = package(STRUCT, &names, 0, body);
        pkg.import_map = vec![2 << 62, SCRIPT | 2];
        pkg.imported_public_export_hashes = vec![public_export_hash("E_Kind")];
        pkg.imported_package_names.intern(ENUM);
        pkg.imported_package_name_numbers = vec![0];
        pkg
    }

    fn load(path: &str) -> Result<Vec<u8>, String> {
        match path {
            STRUCT => Ok(struct_package("none").write()),
            ENUM => Ok(enum_package().write()),
            _ => Err(format!("no package {path}")),
        }
    }

    fn target(package: &str) -> ImportTarget {
        ImportTarget {
            package: package.into(),
            object_hash: public_export_hash(package.rsplit('/').next().unwrap()),
        }
    }

    #[test]
    fn a_user_struct_and_its_enum_are_read_from_their_packages() {
        let mut usmap = native_usmap();
        let key = register(&mut usmap, &scripts(), &target(STRUCT), &mut load).unwrap();
        assert_eq!(key, STRUCT);
        let types: Vec<_> = usmap.structs[STRUCT]
            .props
            .iter()
            .map(|p| (authored_name(&p.name), p.ty.clone()))
            .collect();
        let tag = PropType::Struct("GameplayTag".into());
        assert_eq!(
            types,
            [
                ("Title", PropType::Text),
                (
                    "Kind",
                    PropType::Enum(Box::new(PropType::Byte), ENUM.into())
                ),
                ("Tags", PropType::Array(Box::new(tag))),
            ]
        );
        assert_eq!(usmap.enums[ENUM][0], (0, "Helmet".to_string()));
        assert_eq!(usmap.enums[ENUM][1], (1, "E_MAX".to_string()));
    }

    #[test]
    fn a_struct_whose_default_instance_does_not_fit_is_refused() {
        let mut usmap = native_usmap();
        let mut longer = |path: &str| {
            let mut pkg = struct_package("none");
            if path != STRUCT {
                return load(path);
            }
            pkg.export_data.push(0);
            pkg.export_map[0].cooked_serial_size += 1;
            Ok(pkg.write())
        };
        let e = register(&mut usmap, &scripts(), &target(STRUCT), &mut longer).unwrap_err();
        assert!(e.contains("default instance ends"), "{e}");
        assert!(!usmap.structs.contains_key(STRUCT));
    }

    #[test]
    fn a_table_of_user_structs_decodes_and_encodes_exactly() {
        let mut usmap = native_usmap();
        let mut pkg = package("/Game/Test/DT_Rows", &["Row", "Blam.Tag"], 0, vec![0]);
        pkg.import_map = vec![2 << 62];
        pkg.imported_public_export_hashes = vec![public_export_hash("S_Row")];
        pkg.imported_package_names.intern(STRUCT);
        pkg.imported_package_name_numbers = vec![0];

        let mut tail = vec![0; 4];
        tail.extend(2u32.to_le_bytes());
        for number in [0u32, 2] {
            tail.extend(&name(&pkg, "Row")[..4]);
            tail.extend(number.to_le_bytes());
            // All three members present, `Kind` zeroed.
            tail.extend([0x80, 0x07, 0b010]);
            tail.extend(text("Helmet"));
            tail.extend(1u32.to_le_bytes());
            tail.extend([0x00, 0x03]);
            tail.extend(name(&pkg, "Blam.Tag"));
        }
        let table = ExportEdit {
            index: 0,
            class: "DataTable".into(),
            block: Block {
                values: vec![(0, Val::Object(-1))],
            },
            tail: tail.clone(),
        };
        let row_struct =
            datatable::row_struct(&pkg, &mut usmap, &scripts(), &table, &mut load).unwrap();
        assert_eq!(row_struct, STRUCT);
        let rows = datatable::decode_exact(&usmap, &row_struct, &tail).unwrap();
        let names: Vec<_> = rows
            .iter()
            .map(|r| crate::edit::name_text(&pkg.names.names, r.name))
            .collect();
        assert_eq!(names, ["Row", "Row_1"]);
        assert_eq!(rows[0].block.get(1), Some(&Val::Zeroed));

        tail.push(0);
        let e = datatable::decode_exact(&usmap, &row_struct, &tail).unwrap_err();
        assert!(e.contains("end at byte"), "{e}");
    }

    #[test]
    fn authored_names_lose_only_the_editor_suffix() {
        let guid = "0123456789ABCDEF0123456789ABCDEF";
        assert_eq!(authored_name(&format!("Left_Arm_12_{guid}")), "Left_Arm");
        assert_eq!(authored_name(&format!("Arm_{guid}")), format!("Arm_{guid}"));
        assert_eq!(authored_name("Left_Arm"), "Left_Arm");
    }
}
