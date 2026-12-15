//! `mjolnir uediff` — what changed outside `/Tags/` between two builds.
//!
//! Covers everything `mjolnir tagdiff` intentionally skips:
//! 1. IoStore non-`/Tags/` cooked UE assets (maps, UI, animations, DataTables, prototypes)
//! 2. Legacy `.pak` archives (Wwise `.bnk` ID deltas, loose assets)
//! 3. `global.utoc` `ScriptObjects` (`/Script/...` native Unreal classes & structs)
//! 4. UE5 `.locres` localization string tables (new tooltips, map names, challenges, achievements)

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use anyhow::{Context, Result};
use clap::Args;
use serde::Serialize;
use ue_asset::zen::ScriptObjects;
use ue_iostore::{pak, Container};

/// `FTextLocalizationResource::LocResMagic`:
/// `FGuid(0x7574140E, 0xFC034A67, 0x9D90154A, 0x1B7F37C3)` serialized as four little-endian `u32`s.
const LOCRES_MAGIC: [u8; 16] = [
    0x0E, 0x14, 0x74, 0x75, 0x67, 0x4A, 0x03, 0xFC, 0x4A, 0x15, 0x90, 0x9D, 0xC3, 0x37, 0x7F, 0x1B,
];

#[derive(Args)]
pub struct UeDiffArgs {
    /// The older build's `Meteorite/Content/Paks` directory.
    #[arg(long)]
    paks_a: PathBuf,
    /// The newer build's `Meteorite/Content/Paks` directory.
    #[arg(long)]
    paks_b: PathBuf,
    /// Path to `oo2core_*_win64.dll`, or a directory containing one.
    #[arg(long, env = "OODLE")]
    oodle: Option<PathBuf>,
    /// Version label for the older build, recorded in the report.
    #[arg(long, default_value = "")]
    label_a: String,
    /// Version label for the newer build, recorded in the report.
    #[arg(long, default_value = "")]
    label_b: String,
    /// Write the full report as JSON here.
    #[arg(long)]
    json: Option<PathBuf>,
    /// Include mod override containers (`*_P`, `*mjolnir*`).
    #[arg(long)]
    include_overrides: bool,
    /// Skip `.locres` localization table extraction and diffing.
    #[arg(long)]
    skip_locres: bool,
    /// Diff all `.locres` locales rather than preferring English (`/en/`).
    #[arg(long)]
    all_locales: bool,
}

#[derive(Clone)]
struct IoAssetRef {
    path: String,
    category: &'static str,
    bytes: u64,
    container_idx: usize,
    chunk_index: usize,
}

#[derive(Clone)]
struct PakAssetRef {
    path: String,
    bytes: u64,
    pak_idx: usize,
    rel: String,
}

#[derive(Serialize)]
struct AssetDelta {
    category: String,
    path: String,
    bytes_before: Option<u64>,
    bytes_after: Option<u64>,
}

#[derive(Default, Serialize)]
struct LocresDelta {
    path: String,
    added: Vec<LocresEntry>,
    removed: Vec<LocresEntry>,
    changed: Vec<LocresChange>,
}

#[derive(Serialize)]
struct LocresEntry {
    key: String,
    value: String,
}

#[derive(Serialize)]
struct LocresChange {
    key: String,
    before: String,
    after: String,
}

/// Categorize a non-`/Tags/` Unreal asset path for reporting.
pub fn categorize_asset(path: &str) -> &'static str {
    let lower = path.to_ascii_lowercase();
    if lower.ends_with(".umap") {
        return "Maps";
    }
    if lower.ends_with(".locres") || lower.contains("/localization/") {
        return "Localization";
    }
    if lower.contains("/movies/") {
        return "Movies";
    }
    if lower.contains("/prototype")
        || lower.contains("/test/")
        || lower.contains("/dev/")
        || lower.contains("/debug")
    {
        return "Prototypes";
    }
    if lower.contains("/ui/")
        || lower.contains("/widget")
        || lower.contains("/hud")
        || lower.contains("/slate/")
    {
        return "UI";
    }
    if lower.contains("/datatables/") || lower.contains("/dt_") {
        return "DataTables";
    }
    if lower.contains("/characters/") || lower.contains("/ai/") {
        return "Characters";
    }
    if lower.contains("/weapons/") {
        return "Weapons";
    }
    if lower.contains("/audio/") || lower.contains("/wwise") {
        return "Audio";
    }
    "Other"
}

fn collect_iostore_assets(
    containers: &[Container],
) -> (BTreeMap<String, IoAssetRef>, usize) {
    let mut map = BTreeMap::new();
    let mut wp_cells = 0usize;
    for (ci, c) in containers.iter().enumerate() {
        for (rel, chunk_index) in &c.files {
            let full = c.full_path(rel);
            if full.contains("/Tags/") {
                continue;
            }
            if full.contains("/_Generated_/") {
                wp_cells += 1;
                continue;
            }
            let lower = full.to_ascii_lowercase();
            let category = categorize_asset(&full);
            let bytes = c.chunks[*chunk_index].length;
            map.insert(
                lower,
                IoAssetRef {
                    path: full,
                    category,
                    bytes,
                    container_idx: ci,
                    chunk_index: *chunk_index,
                },
            );
        }
    }
    (map, wp_cells)
}

fn collect_pak_assets(paks: &[pak::PakArchive]) -> (BTreeMap<String, PakAssetRef>, BTreeSet<u32>) {
    let mut map = BTreeMap::new();
    let mut banks = BTreeSet::new();
    for (pi, pak) in paks.iter().enumerate() {
        for (rel, entry) in &pak.files {
            let full = pak.full_path(rel);
            map.insert(
                full.to_ascii_lowercase(),
                PakAssetRef {
                    path: full,
                    bytes: entry.uncompressed_size,
                    pak_idx: pi,
                    rel: rel.clone(),
                },
            );
            let name = rel.rsplit('/').next().unwrap_or(rel);
            if let Some(stem) = name.strip_suffix(".bnk") {
                if let Ok(id) = stem.parse::<u32>() {
                    banks.insert(id);
                }
            }
        }
    }
    (map, banks)
}

fn read_script_objects(containers: &[Container], oodle: &[PathBuf]) -> Option<BTreeSet<String>> {
    let global = containers
        .iter()
        .find(|c| c.utoc_path.file_name().is_some_and(|n| n.eq_ignore_ascii_case("global.utoc")))?;
    let chunk = global
        .chunks
        .iter()
        .find(|ch| ch.type_name() == "ScriptObjects")?;
    let bytes = ue_iostore::read_chunk(global, chunk, None, oodle).ok()?;
    let parsed = ScriptObjects::parse(&bytes).ok()?;
    Some(parsed.paths.into_values().collect())
}

// ----------------------------------------------------------------- .locres reader

struct BytesCursor<'a> {
    buf: &'a [u8],
    pos: usize,
}

impl<'a> BytesCursor<'a> {
    fn take(&mut self, n: usize) -> std::result::Result<&'a [u8], String> {
        let end = self
            .pos
            .checked_add(n)
            .ok_or_else(|| format!("locres offset overflow at {}", self.pos))?;
        if end > self.buf.len() {
            return Err(format!(
                "locres truncated at {:#x}: wanted {n}, have {}",
                self.pos,
                self.buf.len() - self.pos
            ));
        }
        let s = &self.buf[self.pos..end];
        self.pos = end;
        Ok(s)
    }

    fn u32(&mut self) -> std::result::Result<u32, String> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }

    fn i32(&mut self) -> std::result::Result<i32, String> {
        Ok(i32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }

    fn i64(&mut self) -> std::result::Result<i64, String> {
        Ok(i64::from_le_bytes(self.take(8)?.try_into().unwrap()))
    }

    fn fstring(&mut self) -> std::result::Result<String, String> {
        let len = self.i32()?;
        if len == 0 {
            return Ok(String::new());
        }
        if len < 0 {
            let count = (-len) as usize;
            let raw = self.take(count * 2)?;
            let units: Vec<u16> = raw
                .chunks_exact(2)
                .map(|c| u16::from_le_bytes([c[0], c[1]]))
                .collect();
            Ok(String::from_utf16_lossy(&units)
                .trim_end_matches('\0')
                .to_string())
        } else {
            let raw = self.take(len as usize)?;
            Ok(String::from_utf8_lossy(raw)
                .trim_end_matches('\0')
                .to_string())
        }
    }
}

/// Parse a UE4/UE5 `.locres` binary into `namespace::key -> localized_string`.
pub fn parse_locres(bytes: &[u8]) -> std::result::Result<BTreeMap<String, String>, String> {
    if bytes.len() < 25 || bytes[..16] != LOCRES_MAGIC {
        return Err("not a versioned UE .locres (missing magic)".to_string());
    }
    let version = bytes[16];
    let mut c = BytesCursor { buf: bytes, pos: 17 };
    let str_offset = c.i64()?;
    if str_offset < 25 || (str_offset as usize) >= bytes.len() {
        return Err(format!("invalid locres string array offset {str_offset}"));
    }

    // 1. Read localized string array.
    let mut sc = BytesCursor {
        buf: bytes,
        pos: str_offset as usize,
    };
    let str_count = sc.u32()? as usize;
    let mut strings = Vec::with_capacity(str_count.min(1_000_000));
    for _ in 0..str_count {
        let s = sc.fstring()?;
        if version >= 2 {
            let _ref_count = sc.i32()?;
        }
        strings.push(s);
    }

    // 2. Read namespace/key hash table mapping to string indices.
    if version >= 2 {
        let _entries_count = c.u32()?;
    }
    let ns_count = c.u32()? as usize;
    let mut out = BTreeMap::new();
    for _ in 0..ns_count {
        if version >= 2 {
            let _ns_hash = c.u32()?;
        }
        let ns = c.fstring()?;
        let key_count = c.u32()? as usize;
        for _ in 0..key_count {
            if version >= 2 {
                let _key_hash = c.u32()?;
            }
            let key = c.fstring()?;
            let _source_hash = c.u32()?;
            let str_idx = c.u32()? as usize;
            let val = strings.get(str_idx).cloned().unwrap_or_default();
            let full_key = if ns.is_empty() {
                key
            } else {
                format!("{ns}::{key}")
            };
            out.insert(full_key, val);
        }
    }
    Ok(out)
}

fn select_locres_keys<'a>(keys: impl Iterator<Item = &'a String>, all_locales: bool) -> Vec<String> {
    let mut all: Vec<String> = keys
        .filter(|k| k.ends_with(".locres"))
        .cloned()
        .collect();
    all.sort();
    if all_locales {
        return all;
    }
    let english: Vec<String> = all
        .iter()
        .filter(|p| p.contains("/en/") || p.contains("/en-"))
        .cloned()
        .collect();
    if english.is_empty() {
        all
    } else {
        english
    }
}

pub fn run(a: UeDiffArgs) -> Result<()> {
    let oodle: Vec<PathBuf> = a.oodle.clone().into_iter().collect();

    let (io_a, pak_a) = if a.include_overrides {
        (
            ue_iostore::load_all(&a.paks_a).context("loading IoStore A")?,
            pak::load_all(&a.paks_a).context("loading paks A")?,
        )
    } else {
        (
            ue_iostore::load_shipped(&a.paks_a).context("loading shipped IoStore A")?,
            pak::load_shipped(&a.paks_a).context("loading shipped paks A")?,
        )
    };
    let (io_b, pak_b) = if a.include_overrides {
        (
            ue_iostore::load_all(&a.paks_b).context("loading IoStore B")?,
            pak::load_all(&a.paks_b).context("loading paks B")?,
        )
    } else {
        (
            ue_iostore::load_shipped(&a.paks_b).context("loading shipped IoStore B")?,
            pak::load_shipped(&a.paks_b).context("loading shipped paks B")?,
        )
    };

    // 1. IoStore non-/Tags/ asset diff
    let (io_map_a, wp_a) = collect_iostore_assets(&io_a);
    let (io_map_b, wp_b) = collect_iostore_assets(&io_b);
    let mut io_added = Vec::new();
    let mut io_removed = Vec::new();
    let mut io_changed = Vec::new();
    for (k, b_ref) in &io_map_b {
        match io_map_a.get(k) {
            None => io_added.push(AssetDelta {
                category: b_ref.category.to_string(),
                path: b_ref.path.clone(),
                bytes_before: None,
                bytes_after: Some(b_ref.bytes),
            }),
            Some(a_ref) if a_ref.bytes != b_ref.bytes => io_changed.push(AssetDelta {
                category: b_ref.category.to_string(),
                path: b_ref.path.clone(),
                bytes_before: Some(a_ref.bytes),
                bytes_after: Some(b_ref.bytes),
            }),
            _ => {}
        }
    }
    for (k, a_ref) in &io_map_a {
        if !io_map_b.contains_key(k) {
            io_removed.push(AssetDelta {
                category: a_ref.category.to_string(),
                path: a_ref.path.clone(),
                bytes_before: Some(a_ref.bytes),
                bytes_after: None,
            });
        }
    }

    // 2. Legacy .pak diff + Wwise .bnk ID delta
    let (pak_map_a, banks_a) = collect_pak_assets(&pak_a);
    let (pak_map_b, banks_b) = collect_pak_assets(&pak_b);
    let mut pak_added = Vec::new();
    let mut pak_removed = Vec::new();
    let mut pak_changed = Vec::new();
    for (k, b_ref) in &pak_map_b {
        match pak_map_a.get(k) {
            None => pak_added.push(AssetDelta {
                category: "Pak".to_string(),
                path: b_ref.path.clone(),
                bytes_before: None,
                bytes_after: Some(b_ref.bytes),
            }),
            Some(a_ref) if a_ref.bytes != b_ref.bytes => pak_changed.push(AssetDelta {
                category: "Pak".to_string(),
                path: b_ref.path.clone(),
                bytes_before: Some(a_ref.bytes),
                bytes_after: Some(b_ref.bytes),
            }),
            _ => {}
        }
    }
    for (k, a_ref) in &pak_map_a {
        if !pak_map_b.contains_key(k) {
            pak_removed.push(AssetDelta {
                category: "Pak".to_string(),
                path: a_ref.path.clone(),
                bytes_before: Some(a_ref.bytes),
                bytes_after: None,
            });
        }
    }
    let added_banks: Vec<u32> = banks_b.difference(&banks_a).copied().collect();
    let removed_banks: Vec<u32> = banks_a.difference(&banks_b).copied().collect();

    // 3. global.utoc ScriptObjects diff
    let scripts_a = read_script_objects(&io_a, &oodle).unwrap_or_default();
    let scripts_b = read_script_objects(&io_b, &oodle).unwrap_or_default();
    let script_added: Vec<String> = scripts_b.difference(&scripts_a).cloned().collect();
    let script_removed: Vec<String> = scripts_a.difference(&scripts_b).cloned().collect();

    // 4. .locres localization diff
    let mut locres_deltas = Vec::new();
    if !a.skip_locres {
        let mut keys_union = BTreeSet::new();
        for k in io_map_a.keys().chain(io_map_b.keys()).chain(pak_map_a.keys()).chain(pak_map_b.keys()) {
            if k.ends_with(".locres") {
                keys_union.insert(k.clone());
            }
        }
        let chosen = select_locres_keys(keys_union.iter(), a.all_locales);
        let read_locres = |io_refs: &BTreeMap<String, IoAssetRef>,
                           io_list: &[Container],
                           pak_refs: &BTreeMap<String, PakAssetRef>,
                           pak_list: &[pak::PakArchive],
                           key: &str|
         -> Option<(String, BTreeMap<String, String>)> {
            if let Some(ir) = io_refs.get(key) {
                let c = &io_list[ir.container_idx];
                match ue_iostore::read_chunk(c, &c.chunks[ir.chunk_index], None, &oodle) {
                    Ok(bytes) => match parse_locres(&bytes) {
                        Ok(map) => return Some((ir.path.clone(), map)),
                        Err(e) => eprintln!("warning: failed to parse {}: {e}", ir.path),
                    },
                    Err(e) => eprintln!("warning: failed to read {}: {e}", ir.path),
                }
            }
            if let Some(pr) = pak_refs.get(key) {
                let archive = &pak_list[pr.pak_idx];
                let entry = archive.files.get(&pr.rel)?;
                match pak::read_file(archive, entry, None, &oodle) {
                    Ok(bytes) => match parse_locres(&bytes) {
                        Ok(map) => return Some((pr.path.clone(), map)),
                        Err(e) => eprintln!("warning: failed to parse {}: {e}", pr.path),
                    },
                    Err(e) => eprintln!("warning: failed to read {}: {e}", pr.path),
                }
            }
            None
        };

        for key in chosen {
            let left = read_locres(&io_map_a, &io_a, &pak_map_a, &pak_a, &key);
            let right = read_locres(&io_map_b, &io_b, &pak_map_b, &pak_b, &key);
            match (left, right) {
                (Some((path, ma)), Some((_, mb))) => {
                    let mut delta = LocresDelta {
                        path,
                        ..Default::default()
                    };
                    for (k, vb) in &mb {
                        match ma.get(k) {
                            None => delta.added.push(LocresEntry {
                                key: k.clone(),
                                value: vb.clone(),
                            }),
                            Some(va) if va != vb => delta.changed.push(LocresChange {
                                key: k.clone(),
                                before: va.clone(),
                                after: vb.clone(),
                            }),
                            _ => {}
                        }
                    }
                    for (k, va) in &ma {
                        if !mb.contains_key(k) {
                            delta.removed.push(LocresEntry {
                                key: k.clone(),
                                value: va.clone(),
                            });
                        }
                    }
                    if !delta.added.is_empty() || !delta.removed.is_empty() || !delta.changed.is_empty() {
                        locres_deltas.push(delta);
                    }
                }
                (None, Some((path, mb))) => {
                    let added = mb
                        .into_iter()
                        .map(|(key, value)| LocresEntry { key, value })
                        .collect();
                    locres_deltas.push(LocresDelta {
                        path,
                        added,
                        ..Default::default()
                    });
                }
                (Some((path, ma)), None) => {
                    let removed = ma
                        .into_iter()
                        .map(|(key, value)| LocresEntry { key, value })
                        .collect();
                    locres_deltas.push(LocresDelta {
                        path,
                        removed,
                        ..Default::default()
                    });
                }
                (None, None) => {}
            }
        }
    }

    println!(
        "IoStore non-Tags assets: {} -> {} (+{} added, -{} removed, {} size-changed; WP cells {} -> {})",
        io_map_a.len(),
        io_map_b.len(),
        io_added.len(),
        io_removed.len(),
        io_changed.len(),
        wp_a,
        wp_b
    );
    for d in io_added.iter().take(40) {
        println!("  ADDED   [{:<12}] {}", d.category, d.path);
    }
    for d in io_removed.iter().take(20) {
        println!("  REMOVED [{:<12}] {}", d.category, d.path);
    }
    println!(
        "Legacy .pak assets: {} -> {} (+{} added, -{} removed, {} changed; Wwise banks +{} / -{})",
        pak_map_a.len(),
        pak_map_b.len(),
        pak_added.len(),
        pak_removed.len(),
        pak_changed.len(),
        added_banks.len(),
        removed_banks.len()
    );
    println!(
        "ScriptObjects: {} -> {} (+{} added, -{} removed)",
        scripts_a.len(),
        scripts_b.len(),
        script_added.len(),
        script_removed.len()
    );
    for s in script_added.iter().take(30) {
        println!("  +script {s}");
    }
    println!("Localization tables with changes: {}", locres_deltas.len());

    if let Some(out) = &a.json {
        let report = serde_json::json!({
            "generator": "mjolnir uediff",
            "from": a.label_a,
            "to": a.label_b,
            "iostore": {
                "count_before": io_map_a.len(),
                "count_after": io_map_b.len(),
                "world_partition_cells_before": wp_a,
                "world_partition_cells_after": wp_b,
                "added": io_added,
                "removed": io_removed,
                "size_changed": io_changed,
            },
            "pak": {
                "count_before": pak_map_a.len(),
                "count_after": pak_map_b.len(),
                "added": pak_added,
                "removed": pak_removed,
                "size_changed": pak_changed,
                "wwise_banks_added": added_banks,
                "wwise_banks_removed": removed_banks,
            },
            "script_objects": {
                "count_before": scripts_a.len(),
                "count_after": scripts_b.len(),
                "added": script_added,
                "removed": script_removed,
            },
            "locres": locres_deltas,
        });
        if let Some(parent) = out.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)?;
            }
        }
        std::fs::write(out, serde_json::to_string_pretty(&report)? + "\n")
            .with_context(|| format!("writing {}", out.display()))?;
        eprintln!("# wrote {}", out.display());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn push_fstring_ascii(out: &mut Vec<u8>, s: &str) {
        let len = (s.len() + 1) as i32;
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(s.as_bytes());
        out.push(0);
    }

    fn push_fstring_utf16(out: &mut Vec<u8>, s: &str) {
        let units: Vec<u16> = s.encode_utf16().chain(std::iter::once(0)).collect();
        let len = -(units.len() as i32);
        out.extend_from_slice(&len.to_le_bytes());
        for u in units {
            out.extend_from_slice(&u.to_le_bytes());
        }
    }

    #[test]
    fn categorize_asset_buckets_expected_paths() {
        assert_eq!(categorize_asset("/Game/Maps/FF_Ziggurat.umap"), "Maps");
        assert_eq!(categorize_asset("/Game/UI/Menus/WBP_Firefight.uasset"), "UI");
        assert_eq!(categorize_asset("/Game/Characters/Elite/SK_Elite.uasset"), "Characters");
        assert_eq!(categorize_asset("/Game/DataTables/DT_Firefight.uasset"), "DataTables");
        assert_eq!(categorize_asset("/Game/Prototypes/TestRoom.uasset"), "Prototypes");
        assert_eq!(categorize_asset("/Game/Localization/Game/en/Game.locres"), "Localization");
    }

    #[test]
    fn parse_locres_v2_reads_utf8_and_utf16_entries() {
        let mut body = Vec::new();
        body.extend_from_slice(&LOCRES_MAGIC);
        body.push(2); // Optimized v2
        let offset_pos = body.len();
        body.extend_from_slice(&0i64.to_le_bytes());

        body.extend_from_slice(&1u32.to_le_bytes()); // entries_count
        body.extend_from_slice(&1u32.to_le_bytes()); // ns_count
        body.extend_from_slice(&0x1111_2222u32.to_le_bytes()); // ns hash
        push_fstring_ascii(&mut body, "Firefight");
        body.extend_from_slice(&2u32.to_le_bytes()); // key_count

        body.extend_from_slice(&0x3333_4444u32.to_le_bytes()); // key0 hash
        push_fstring_ascii(&mut body, "Map_Ziggurat");
        body.extend_from_slice(&0u32.to_le_bytes()); // source hash
        body.extend_from_slice(&0u32.to_le_bytes()); // string index 0

        body.extend_from_slice(&0x5555_6666u32.to_le_bytes()); // key1 hash
        push_fstring_ascii(&mut body, "Greeting");
        body.extend_from_slice(&0u32.to_le_bytes()); // source hash
        body.extend_from_slice(&1u32.to_le_bytes()); // string index 1

        let str_array_off = body.len() as i64;
        body[offset_pos..offset_pos + 8].copy_from_slice(&str_array_off.to_le_bytes());
        body.extend_from_slice(&2u32.to_le_bytes()); // str_count
        push_fstring_ascii(&mut body, "Ziggurat");
        body.extend_from_slice(&1i32.to_le_bytes()); // ref_count
        push_fstring_utf16(&mut body, "Wave 1 — Fight!");
        body.extend_from_slice(&1i32.to_le_bytes()); // ref_count

        let parsed = parse_locres(&body).expect("parses");
        assert_eq!(parsed.get("Firefight::Map_Ziggurat").map(String::as_str), Some("Ziggurat"));
        assert_eq!(
            parsed.get("Firefight::Greeting").map(String::as_str),
            Some("Wave 1 — Fight!")
        );
    }

    #[test]
    fn parse_locres_v1_compact_reads_entries() {
        let mut body = Vec::new();
        body.extend_from_slice(&LOCRES_MAGIC);
        body.push(1); // Compact v1
        let offset_pos = body.len();
        body.extend_from_slice(&0i64.to_le_bytes());

        body.extend_from_slice(&1u32.to_le_bytes()); // ns_count
        push_fstring_ascii(&mut body, "NetworkErrors");
        body.extend_from_slice(&1u32.to_le_bytes()); // key_count
        push_fstring_ascii(&mut body, "HostClosedConnection");
        body.extend_from_slice(&0x7724_c5ccu32.to_le_bytes()); // source hash
        body.extend_from_slice(&0u32.to_le_bytes()); // string index 0

        let str_array_off = body.len() as i64;
        body[offset_pos..offset_pos + 8].copy_from_slice(&str_array_off.to_le_bytes());
        body.extend_from_slice(&1u32.to_le_bytes()); // str_count
        push_fstring_ascii(&mut body, "Host closed the connection.");

        let parsed = parse_locres(&body).expect("parses v1");
        assert_eq!(
            parsed.get("NetworkErrors::HostClosedConnection").map(String::as_str),
            Some("Host closed the connection.")
        );
    }

    #[test]
    fn parse_locres_v3_cityhash_reads_empty_and_named_namespaces() {
        let mut body = Vec::new();
        body.extend_from_slice(&LOCRES_MAGIC);
        body.push(3); // Optimized_CityHash64_UTF16 v3
        let offset_pos = body.len();
        body.extend_from_slice(&0i64.to_le_bytes());

        body.extend_from_slice(&2u32.to_le_bytes()); // entries_count
        body.extend_from_slice(&2u32.to_le_bytes()); // ns_count

        body.extend_from_slice(&0u32.to_le_bytes()); // empty ns hash
        push_fstring_ascii(&mut body, "");
        body.extend_from_slice(&1u32.to_le_bytes()); // key_count
        body.extend_from_slice(&0xab28_6d01u32.to_le_bytes());
        push_fstring_ascii(&mut body, "DCC8F6E44626E89227E3ACAC5C4CC0DA");
        body.extend_from_slice(&0x9285_791cu32.to_le_bytes());
        body.extend_from_slice(&0u32.to_le_bytes());

        body.extend_from_slice(&0x1234_5678u32.to_le_bytes()); // named ns hash
        push_fstring_ascii(&mut body, "Firefight");
        body.extend_from_slice(&1u32.to_le_bytes()); // key_count
        body.extend_from_slice(&0x9abc_def0u32.to_le_bytes());
        push_fstring_ascii(&mut body, "BonusRound");
        body.extend_from_slice(&0x1111_2222u32.to_le_bytes());
        body.extend_from_slice(&1u32.to_le_bytes());

        let str_array_off = body.len() as i64;
        body[offset_pos..offset_pos + 8].copy_from_slice(&str_array_off.to_le_bytes());
        body.extend_from_slice(&2u32.to_le_bytes()); // str_count
        push_fstring_ascii(&mut body, "L2 button");
        body.extend_from_slice(&1i32.to_le_bytes());
        push_fstring_utf16(&mut body, "Bonus Round — Survive!");
        body.extend_from_slice(&2i32.to_le_bytes());

        let parsed = parse_locres(&body).expect("parses v3");
        assert_eq!(
            parsed.get("DCC8F6E44626E89227E3ACAC5C4CC0DA").map(String::as_str),
            Some("L2 button")
        );
        assert_eq!(
            parsed.get("Firefight::BonusRound").map(String::as_str),
            Some("Bonus Round — Survive!")
        );
    }
}
