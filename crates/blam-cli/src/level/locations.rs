//! Two kinds of map-local text. Stock names can travel all the way through
//! scnr -> locs -> BlamStrings. Foreign names stay in the map's level data,
//! where the native roster reader can show them without a global override.
//! Decide for the entire table: splitting it would change overlap priority.

use super::{abs_pos, apply_set, block_count_at, read_many, ue_to_blam, WU_CM};
use crate::index;
use anyhow::{bail, Context, Result};
use blam_cache::locations::NamedLocations;
use blam_pack::newtag;
use blam_tag::{
    blockedit::{self, NestedReplace},
    write::raw_section,
    Scalar,
};
use serde::Deserialize;
use std::{collections::BTreeSet, path::PathBuf};

const GROUP: &str = "location_name_globals_definition";
const NAMES: &str = "location names";
const VOLUMES: &str = "named location volumes";
// Keep the absolute coordinate bounds in sync with spatial_core.h.
const MAX_CM: f64 = 1e8;

/// Remasters add fields such as landscape after baking. Only deserialize
/// the fields we own so older packs can also acquire or edit callouts.
pub(crate) fn validate_pack(level: &serde_json::Value) -> Result<()> {
    let Some(raw) = level.pointer("/blam/named_locations") else {
        return Ok(());
    };
    let set = NamedLocations::deserialize(raw).context("invalid blam.named_locations")?;
    let origin = level
        .pointer("/canvas/origin")
        .context("named_locations needs canvas.origin")?;
    validate(&set, <[f64; 3]>::deserialize(origin).context("invalid canvas.origin")?)
}

pub(super) fn validate(set: &NamedLocations, origin: [f64; 3]) -> Result<()> {
    let count = set.volumes.len() + set.territories.len();
    if !(1..=255).contains(&set.names.len()) || !(1..=128).contains(&count) {
        bail!("named_locations needs 1..255 names and 1..128 regions");
    }
    if set
        .names
        .iter()
        .any(|s| s.trim().is_empty() || s.chars().any(char::is_control))
    {
        bail!("named_locations: empty or invalid name slot");
    }
    for (key, labels) in &set.labels {
        if !labels.contains_key("en")
            || labels
                .values()
                .any(|s| s.trim().is_empty() || s.len() > 127 || s.chars().any(char::is_control))
        {
            bail!("named_locations: {key:?} needs English and single-line labels of 1..127 UTF-8 bytes");
        }
    }
    let check_key = |key: &str| -> Result<()> {
        if !set.names.iter().any(|name| name == key) {
            bail!("named_locations: {key:?} is missing from the name list");
        }
        if !set.labels.contains_key(key) {
            bail!("named_locations: no labels for {key:?}");
        }
        Ok(())
    };
    let valid = |p: &[f32]| {
        p.iter().all(|x| x.is_finite()) && p.iter().zip(origin).all(|(&x, o)| (x as f64 + o).abs() <= MAX_CM)
    };
    let valid_z = |min: f32, max: f32, below: f32, above: f32| {
        let lo = origin[2] + min as f64 - below as f64;
        let hi = origin[2] + max as f64 + above as f64;
        -MAX_CM <= lo && lo <= hi && hi <= MAX_CM
    };
    for v in &set.volumes {
        check_key(&v.key)?;
        if !(3..=32).contains(&v.points.len())
            || v.points.iter().any(|p| !valid(p))
            || !v.height.is_finite()
            || !v.sink.is_finite()
        {
            bail!(
                "named_locations: {:?} needs 3..32 finite points and finite height and sink",
                v.key
            );
        }
        let z = v.points.iter().map(|p| p[2]);
        let min = z.clone().reduce(f32::min).unwrap();
        let max = z.reduce(f32::max).unwrap();
        if !valid_z(min, max, v.sink, v.height) {
            bail!("named_locations: invalid vertical limits for {:?}", v.key);
        }
    }
    for t in &set.territories {
        check_key(&t.key)?;
        if t.markers.is_empty()
            || t.markers.iter().any(|p| !valid(p))
            || t.radius <= 0.0
            || t.radius as f64 > MAX_CM
            || [t.radius, t.above, t.below].iter().any(|x| !x.is_finite() || *x < 0.0)
            || !valid_z(t.markers[0][2], t.markers[0][2], t.below, t.above)
        {
            bail!("named_locations: invalid territory {:?}", t.key);
        }
    }
    Ok(())
}

/// Only trust a key if a shipped location tag uses it and the corresponding
/// host table resolves the same display text. Never infer registration from
/// the spelling of an MCC key or from an unrelated map's language pack.
fn matching_text(source: &ue_iostore::Container, set: &NamedLocations, oodle: &[PathBuf]) -> Result<bool> {
    use ue_iostore::pak::{load_pak, read_file};
    let pak = load_pak(source.utoc_path.with_extension("pak"))?;
    let read = |suffix: &str| -> Result<Vec<u8>> {
        let (_, entry) = pak
            .files
            .iter()
            .find(|(path, _)| path.ends_with(suffix))
            .context("no shipped localization")?;
        Ok(read_file(&pak, entry, None, oodle)?)
    };
    let csv = String::from_utf8(read("UI/Strings/BlamStrings.csv")?)?;
    let registered: BTreeSet<_> = csv
        .lines()
        .filter_map(|row| row.split_once(',').map(|(key, _)| key))
        .collect();
    if !set.names.iter().all(|k| registered.contains(k.as_str())) {
        return Ok(false);
    }
    for (lang, folder) in [("en", "en"), ("es-419", "es-MX")] {
        if !set.labels.values().any(|t| t.contains_key(lang)) {
            continue;
        }
        let bytes = read(&format!("Localization/Game/{folder}/Game.locres"))?;
        let strings = crate::uediff::parse_locres(&bytes).map_err(|e| anyhow::anyhow!(e))?;
        for (key, labels) in &set.labels {
            if let Some(label) = labels.get(lang) {
                if strings.get(&format!("BlamStrings::{key}")) != Some(label) {
                    return Ok(false);
                }
            }
        }
    }
    Ok(true)
}

/// A volume's children are a stride-20 point block followed by a string ID.
/// The tag editor reconstructs their wrappers. Only xyz and lengths change
/// units. The last two floats are the source's normal angles.
fn polygons(set: &NamedLocations, origin: [f64; 3]) -> NestedReplace {
    let mut elements = Vec::new();
    let mut wrappers = Vec::new();
    for v in &set.volumes {
        let n = (v.points.len() as u32).to_le_bytes();
        elements.extend(n);
        elements.extend([0; 8]);
        for length in [v.height, v.sink] {
            elements.extend((length / WU_CM as f32).to_le_bytes());
        }
        elements.extend([0; 4]);
        let mut points = n.to_vec();
        points.extend(1u32.to_le_bytes());
        for &[x, y, z, a, b] in &v.points {
            let (x, y, z) = ue_to_blam(abs_pos(origin, [x, y, z].map(f64::from)));
            for value in [x as f32, y as f32, z as f32, a, b] {
                points.extend(value.to_le_bytes());
            }
        }
        let mut w = raw_section("tgbl", 0, &points);
        w.extend(raw_section("tgsi", 0, v.key.as_bytes()));
        wrappers.push(w);
    }
    NestedReplace {
        path: VOLUMES.into(),
        count: set.volumes.len() as u32,
        elements,
        wrappers: Some(wrappers),
    }
}

pub(super) fn bake(
    set: &NamedLocations,
    code: &str,
    origin: [f64; 3],
    scenario: &mut Vec<u8>,
    idx: &index::Index,
    oodle: &[PathBuf],
) -> Result<Option<blam_pack::NewPackage>> {
    // A polygonal approximation would change coverage of the H2 cylinders.
    if !set.territories.is_empty() || set.volumes.is_empty() {
        return Ok(None);
    }
    let mut donors: Vec<_> = idx
        .tags
        .iter()
        .filter(|e| e.group == GROUP && !ue_iostore::is_mod_override_path(&idx.containers[e.container].utoc_path))
        .collect();
    donors.sort_by_key(|e| &e.path);
    let mut known = BTreeSet::new();
    let mut donor = None;
    for entry in donors {
        let body = idx.read(entry, None, oodle)?;
        let count = block_count_at(&body, NAMES)?;
        let fields = (0..count).map(|i| format!("{NAMES}[{i}].name")).collect::<Vec<_>>();
        for scalar in read_many(&body, &fields)?.into_iter().flatten() {
            if let Scalar::Text(key) = scalar {
                known.insert(key);
            }
        }
        // No dependency on a survival mission's own text resources.
        if donor.is_none() && blam_tag::refs::tgrf_refs(&body, |_| true).is_empty() {
            donor = Some((entry, body));
        }
    }
    let Some((entry, body)) = donor else { return Ok(None) };
    let source = &idx.containers[entry.container];
    if !set.names.iter().all(|k| known.contains(k)) || !matching_text(source, set, oodle).unwrap_or(false) {
        return Ok(None);
    }
    let names = NestedReplace {
        path: NAMES.into(),
        count: set.names.len() as u32,
        elements: vec![0; 4 * set.names.len()],
        wrappers: Some(set.names.iter().map(|k| raw_section("tgsi", 0, k.as_bytes())).collect()),
    };
    let body = blockedit::replace_nested(&body, &[names])?;
    let code = code.to_ascii_lowercase();
    let path = format!(r"levels\halo1\solo\{code}\{code}");
    let id = entry.chunk.chunk_id;
    let chunk = source
        .chunks
        .iter()
        .find(|c| c.chunk_id == id && c.chunk_type == 1)
        .context("missing locs wrapper")?;
    let donor_uasset = ue_iostore::read_chunk(source, chunk, None, oodle)?;
    let spec = newtag::NewTag {
        group: GROUP,
        path: &path,
        body: &body,
        donor_uasset: &donor_uasset,
        asset_reference: None,
    };
    let mut package = newtag::build(&spec, crate::embedded_usmap()?, |_, _| None)
        .map_err(|e| anyhow::anyhow!(e))?
        .package;
    (package.uasset_meta, package.ubulk_meta) = newtag::donor_chunk_meta(source, id).map_err(|e| anyhow::anyhow!(e))?;
    let mut edited = blockedit::replace_nested(scenario, &[polygons(set, origin)])?;
    apply_set(&mut edited, "location name globals", &format!("locs:{path}"))?;
    *scenario = edited;
    Ok(Some(package))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> NamedLocations {
        serde_json::from_value(serde_json::json!({
            "names": ["unused", "pad", "pad"],
            "labels": {"pad":{"en":"Pad"}},
            "volumes": [{"key":"pad","height":609.6,"sink":-152.4,
                "points":[[0,0,0,0,0],[304.8,0,0,0,0],[304.8,609.6,152.4,0.125,0.25]]}]
        }))
        .unwrap()
    }

    #[test]
    fn polygon_children_and_vertical_limits_use_blam_units() {
        let set = sample();
        let origin = [304.8, -609.6, 914.4];
        validate(&set, origin).unwrap();
        let block = polygons(&set, origin);
        assert_eq!(block.count, 1);
        assert_eq!(block.elements.len(), 24);
        assert_eq!(&block.elements[0..4], &3u32.to_le_bytes());
        assert_eq!(&block.elements[12..16], &2.0f32.to_le_bytes());
        assert_eq!(&block.elements[16..20], &(-0.5f32).to_le_bytes());
        let child = &block.wrappers.unwrap()[0];
        // Section header (12), count and version (8), then XYZ + two angles.
        let nums = child[20..80]
            .chunks_exact(4)
            .map(|b| f32::from_le_bytes(b.try_into().unwrap()));
        for (actual, expected) in nums.zip([1., 2., 3., 0., 0., 2., 2., 3., 0., 0., 2., 0., 3.5, 0.125, 0.25]) {
            assert!((actual - expected).abs() < 1e-6);
        }
        assert_eq!(child[80..], raw_section("tgsi", 0, b"pad"));
    }

    #[test]
    fn pack_checks_just_the_callouts_even_after_remastering() {
        let mut remaster = serde_json::json!({"landscape": {"mesh": "terrain"}, "blam": {}});
        validate_pack(&remaster).unwrap();
        remaster["blam"]["named_locations"] = serde_json::json!(sample());
        assert!(validate_pack(&remaster).is_err());
        remaster["canvas"] = serde_json::json!({"origin": [200, -400, 0]});
        validate_pack(&remaster).unwrap();
        remaster["blam"]["named_locations"]["volumes"][0]["key"] = "invalid".into();
        assert!(validate_pack(&remaster).is_err());
    }

    #[test]
    fn reject_inverted_or_out_of_range_regions_before_upload() {
        let mut set = sample();
        set.volumes[0].sink = -1000.;
        assert!(validate(&set, [0.; 3]).is_err());
        set.volumes[0].sink = -152.4;
        assert!(validate(&set, [0., 0., MAX_CM - 200.]).is_err());
        set.territories.push(
            serde_json::from_value(serde_json::json!({
                "id": 4, "key": "pad", "markers": [[0,0,0]], "above": 5., "below": 5., "radius": 200.
            }))
            .unwrap(),
        );
        assert!(validate(&set, [0.; 3]).is_ok());
        set.territories[0].above = 1e9;
        assert!(validate(&set, [0.; 3]).is_err());
    }

    #[test]
    fn never_alias_unknown_keys_or_truncate_an_overfull_list() {
        let mut set = sample();
        let check = |set: &NamedLocations| validate(set, [0.0; 3]);
        set.names.clear();
        set.names.push("other".into());
        assert!(check(&set).is_err());
        set.names.resize(255, "pad".into());
        assert!(check(&set).is_ok());
        set.names.push("pad".into());
        assert!(check(&set).is_err());
        set.names.pop();
        set.volumes[0].points.resize(33, [0.0; 5]);
        assert!(check(&set).is_err());
        set.volumes[0].points.truncate(3);
        set.volumes.resize(129, set.volumes[0].clone());
        assert!(check(&set).is_err());
        set.volumes.truncate(1);
        set.labels
            .get_mut("pad")
            .unwrap()
            .insert("en".into(), "Bad\nRow".into());
        assert!(check(&set).is_err());
        set.labels.clear();
        assert!(check(&set).is_err());
    }
}
