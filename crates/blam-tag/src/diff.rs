//! Comparing two tags field by field.
//!
//! Both payloads are decoded into `path -> rendered value` maps over every
//! materialised field, and the maps are compared. The result is narrative,
//! not ground truth: block elements past the materialisation cap are compared
//! only by count, and a payload that does not decode yields an explicit error.
//! The byte comparison is the truth; this is what makes it readable. Shared
//! by `mjolnir tagdiff` (two builds) and the tag editor (two tags, or a tag
//! against its own edits).

use std::collections::BTreeMap;

use crate::value::Scalar;
use crate::view::{Kind, Node};
use crate::TagFile;

/// One field-level difference.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldDiff {
    /// `unit/object/bounding radius`, `control points[3]/position`, or a
    /// block's `.../#count`.
    pub path: String,
    /// The value on the first side; `None` when only the second has it.
    pub before: Option<String>,
    /// The value on the second side; `None` when only the first has it.
    pub after: Option<String>,
}

/// Flattened field map together with whether any cap or node budget truncated it.
#[derive(Debug, Clone)]
pub struct FlattenResult {
    pub map: BTreeMap<String, String>,
    pub truncated: bool,
}

/// Decode a payload into `path -> rendered value` for every materialised
/// field, up to `elements` per block. `None` when it does not decode.
pub fn flatten(buf: &[u8], chunk_len: usize, elements: usize) -> Option<BTreeMap<String, String>> {
    flatten_with_meta(buf, chunk_len, elements, crate::view::DEFAULT_MAX_NODES)
        .ok()
        .map(|r| r.map)
}

/// Decode a payload with an explicit node budget and report truncation or parse error.
pub fn flatten_with_meta(
    buf: &[u8],
    chunk_len: usize,
    elements: usize,
    max_nodes: usize,
) -> Result<FlattenResult, String> {
    let tag = TagFile::parse(buf, Some(chunk_len)).map_err(|e| e.to_string())?;
    let layout = tag.layout().map_err(|e| e.to_string())?;
    let block = tag.read_data(&layout).map_err(|e| e.to_string())?;
    let (nodes, truncated) = crate::view::root_capped_budget(&layout, &block, elements, max_nodes);
    let mut map = BTreeMap::new();
    for n in &nodes {
        flatten_node(n, "", &mut map);
    }
    Ok(FlattenResult { map, truncated })
}

fn insert_unique(out: &mut BTreeMap<String, String>, key: String, val: String) {
    if !out.contains_key(&key) {
        out.insert(key, val);
        return;
    }
    for suffix in 2.. {
        let candidate = format!("{key}#{suffix}");
        if !out.contains_key(&candidate) {
            out.insert(candidate, val);
            return;
        }
    }
}

fn render_raw(b: &[u8]) -> String {
    if b.len() <= 16 {
        return b
            .iter()
            .map(|x| format!("{x:02x}"))
            .collect::<Vec<_>>()
            .join(" ");
    }
    let hash = &blake3::hash(b).to_hex()[..16];
    let end = b.iter().rposition(|&x| x != 0).map_or(0, |i| i + 1);
    let trimmed = &b[..end];
    if let Ok(s) = std::str::from_utf8(trimmed) {
        if !s.is_empty() {
            let total = s.chars().count();
            let printable = s
                .chars()
                .filter(|&c| !c.is_control() || matches!(c, '\n' | '\r' | '\t'))
                .count();
            if printable * 10 >= total * 9 {
                let lines = s.lines().count().max(1);
                let normalized = s
                    .replace("\r\n", "\\n")
                    .replace('\n', "\\n")
                    .replace('\t', "\\t");
                let preview: String = normalized.chars().take(96).collect();
                let ell = if normalized.chars().count() > 96 {
                    "..."
                } else {
                    ""
                };
                return format!("utf8({} B, {lines} lines, blake3={hash}): {preview}{ell}", b.len());
            }
        }
    }
    let head = b
        .iter()
        .take(16)
        .map(|x| format!("{x:02x}"))
        .collect::<Vec<_>>()
        .join(" ");
    format!("raw({} B, blake3={hash}, head={head})", b.len())
}

/// Flatten one node and everything under it into `out`.
pub fn flatten_node(node: &Node, prefix: &str, out: &mut BTreeMap<String, String>) {
    let path = if prefix.is_empty() {
        node.name.clone()
    } else if node.kind == Kind::Element {
        // Element names are already `[i]`; gluing them without a separator
        // reads as indexing: `control points[3]/position`.
        format!("{prefix}{}", node.name)
    } else {
        format!("{prefix}/{}", node.name)
    };
    match node.kind {
        Kind::Field => {
            let shown = match &node.value {
                Scalar::Raw(b) if !b.is_empty() => render_raw(b),
                other => other.display(),
            };
            if !shown.is_empty() {
                insert_unique(out, path, shown);
            }
        }
        Kind::Block | Kind::Array => {
            if let Some(count) = node.count {
                insert_unique(out, format!("{path}/#count"), count.to_string());
            }
            for child in &node.children {
                flatten_node(child, &path, out);
            }
        }
        Kind::Struct | Kind::Element => {
            for child in &node.children {
                flatten_node(child, &path, out);
            }
        }
    }
}

/// Differences between two flattened payloads, in path order.
pub fn diff_maps(a: &BTreeMap<String, String>, b: &BTreeMap<String, String>) -> Vec<FieldDiff> {
    let mut out = Vec::new();
    for (path, va) in a {
        match b.get(path) {
            Some(vb) if va == vb => {}
            Some(vb) => out.push(FieldDiff {
                path: path.clone(),
                before: Some(va.clone()),
                after: Some(vb.clone()),
            }),
            None => out.push(FieldDiff {
                path: path.clone(),
                before: Some(va.clone()),
                after: None,
            }),
        }
    }
    for (path, vb) in b {
        if !a.contains_key(path) {
            out.push(FieldDiff {
                path: path.clone(),
                before: None,
                after: Some(vb.clone()),
            });
        }
    }
    out.sort_by(|x, y| x.path.cmp(&y.path));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn map(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    fn leaf(name: &str, value: Scalar) -> Node {
        Node {
            kind: Kind::Field,
            name: name.to_string(),
            type_name: "data".to_string(),
            offset: 0,
            size: 0,
            value,
            options: Vec::new(),
            block_name: None,
            max_count: None,
            count: None,
            first: 0,
            index_target: None,
            children: Vec::new(),
        }
    }

    #[test]
    fn changed_added_and_removed_fields_are_reported_in_path_order() {
        let a = map(&[("z", "1"), ("a", "same"), ("m", "old")]);
        let b = map(&[("a", "same"), ("m", "new"), ("q", "added")]);
        let d = diff_maps(&a, &b);
        let paths: Vec<&str> = d.iter().map(|f| f.path.as_str()).collect();
        assert_eq!(paths, vec!["m", "q", "z"]);
        assert_eq!(d[0].before.as_deref(), Some("old"));
        assert_eq!(d[0].after.as_deref(), Some("new"));
        assert_eq!(d[1].before, None);
        assert_eq!(d[2].after, None);
        assert!(diff_maps(&a, &a).is_empty());
    }

    #[test]
    fn the_synthetic_block_flattens_with_counts_and_element_paths() {
        let file = crate::patch::tests::synth_block_file();
        let flat = flatten(&file, file.len(), 64).expect("decodes");
        assert_eq!(flat.get("items/#count").map(String::as_str), Some("2"));
        assert!(flat.keys().any(|k| k.starts_with("items[0]/")));
        assert!(flat.keys().any(|k| k.starts_with("items[1]/")));
    }

    #[test]
    fn raw_blobs_past_16_bytes_surface_utf8_preview_and_hash_sensitivity() {
        let mut out = BTreeMap::new();
        let text = b"Hello Firefight!\nWave 1 Incoming!\0";
        flatten_node(&leaf("strings", Scalar::Raw(text.to_vec())), "", &mut out);
        let rendered = out.get("strings").unwrap();
        assert!(rendered.starts_with("utf8("), "got {rendered}");
        assert!(rendered.contains("Hello Firefight!\\nWave 1 Incoming!"));
        assert!(rendered.contains("blake3="));

        let mut bin_a = vec![0xABu8; 32];
        let mut bin_b = vec![0xABu8; 32];
        bin_b[24] = 0xCD;
        assert_ne!(render_raw(&bin_a), render_raw(&bin_b));
        bin_a[24] = 0xCD;
        assert_eq!(render_raw(&bin_a), render_raw(&bin_b));
    }

    #[test]
    fn duplicate_sibling_keys_are_disambiguated() {
        let mut out = BTreeMap::new();
        flatten_node(&leaf("flag", Scalar::Int(1)), "", &mut out);
        flatten_node(&leaf("flag", Scalar::Int(2)), "", &mut out);
        assert_eq!(out.get("flag").map(String::as_str), Some("1"));
        assert_eq!(out.get("flag#2").map(String::as_str), Some("2"));
    }

    #[test]
    fn flatten_with_meta_reports_truncation_under_tight_budget() {
        let file = crate::patch::tests::synth_block_file();
        let full = flatten_with_meta(&file, file.len(), 64, 10_000).expect("decodes");
        assert!(!full.truncated);
        let tiny = flatten_with_meta(&file, file.len(), 64, 1).expect("decodes");
        assert!(tiny.truncated);
    }
}
