//! Read MCC scenario callouts. Keep them in source world units until the
//! level generator applies the same shift and reflection as player starts.
//! See docs/re/named_location_volumes.md for the measured formats.

use crate::{h2, h2::Group, h4, reach};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

type Result<T> = std::result::Result<T, String>;
type Labels = BTreeMap<String, BTreeMap<String, String>>;

/// The name list is an indexed table. It can contain duplicates and unused
/// slots. A map's localized text belongs to its own unic, never a global SID.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NamedLocations {
    pub names: Vec<String>,
    pub labels: Labels,
    pub volumes: Vec<Volume>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub territories: Vec<Territory>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Volume {
    pub key: String,
    pub height: f32,
    pub sink: f32,
    /// World position followed by the two normal angles.
    pub points: Vec<[f32; 5]>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Territory {
    pub id: i16,
    pub key: String,
    pub markers: Vec<[f32; 3]>,
    pub radius: f32,
    pub below: f32,
    pub above: f32,
}

/// A broken optional list must not prevent staging the rest of the map.
pub(crate) fn stage(placement: &mut serde_json::Value, result: Result<NamedLocations>, notes: &mut Vec<String>) {
    match result {
        Ok(set) if !set.volumes.is_empty() || !set.territories.is_empty() => {
            placement["named_locations"] = serde_json::json!(set);
        }
        Ok(_) => {}
        Err(e) => notes.push(format!("skipping named locations: {e}")),
    }
}

fn word(bytes: &[u8], at: usize) -> Result<u32> {
    Ok(u32::from_le_bytes(
        bytes.get(at..at + 4).ok_or("truncated field")?.try_into().unwrap(),
    ))
}

// A language pack covers many tags. Restrict it to the referenced unic range
// before resolving keys. H2 uses file offsets, later games use a section mask.
fn language(
    data: &[u8],
    descriptor: usize,
    range: usize,
    mask: u32,
    sid: impl Fn(u32) -> String,
) -> Result<BTreeMap<String, &str>> {
    let span = word(data, range)?;
    let first = (span & 0xffff) as usize;
    let end = first + (span >> 16) as usize;
    if end > word(data, descriptor)? as usize {
        return Err("unic range outside language pack".into());
    }
    let size = word(data, descriptor + 4)? as usize;
    let index = word(data, descriptor + 8)?.wrapping_add(mask) as usize;
    let text = word(data, descriptor + 12)?.wrapping_add(mask) as usize;
    let blob = data.get(text..text + size).ok_or("truncated language pack")?;
    let mut labels = BTreeMap::new();
    for i in first..end {
        let row = index + i * 8;
        let offset = word(data, row + 4)?;
        if offset == u32::MAX {
            continue;
        }
        let tail = blob.get(offset as usize..).ok_or("bad string offset")?;
        let n = tail.iter().position(|&b| b == 0).ok_or("unterminated string")?;
        let key = sid(word(data, row)?);
        let text = std::str::from_utf8(&tail[..n]).map_err(|e| e.to_string())?;
        if !key.is_empty() && !text.trim().is_empty() {
            labels.insert(key, text);
        }
    }
    Ok(labels)
}

// MCC H2 uses the first flag as the center and up to seven more for extent.
// Keep these objective cylinders distinct from the later HUD polygons.
fn territory_extents(center: [f32; 3], others: &[[f32; 3]]) -> (f32, f32, f32) {
    let (mut radius, mut below, mut above) = (1.0_f32, 0.1_f32, 0.9_f32);
    for p in others.iter().take(7) {
        let dx = p[0] - center[0];
        let dy = p[1] - center[1];
        radius = radius.max((dx * dx + dy * dy).sqrt());
        below = below.max(center[2] - p[2]);
        above = above.max(p[2] - center[2] + 0.8);
    }
    (radius, below, above)
}

// English plus the HUD's Latin American Spanish. H2 has one Spanish
// pack (4), Reach and Gen 4 also have a separate Latin American pack (5).
// Each has its *own* first/count in the unic, in particular on Gen 4.
fn localized(
    data: &[u8],
    descriptor: usize,
    range: usize,
    mask: u32,
    halo2: bool,
    sid: impl Fn(u32) -> String,
) -> Result<Labels> {
    let mut labels = Labels::new();
    let stride = if halo2 { 0x1c } else { 0x50 };
    let read = |n: usize| language(data, descriptor + n * stride, range + n * 4, mask, &sid);
    for (key, text) in read(0)? {
        labels.entry(key).or_default().insert("en".into(), text.into());
    }
    for index in 4..=if halo2 { 4 } else { 5 } {
        // A missing optional translation falls back to the English label.
        if let Ok(translated) = read(index) {
            for (key, text) in translated {
                if let Some(entry) = labels.get_mut(&key) {
                    entry.insert("es-419".into(), text.into());
                }
            }
        }
    }
    Ok(labels)
}

pub fn halo2(map: &h2::CacheFile) -> Result<NamedLocations> {
    halo2_with_hills(map).map(|(data, _)| data)
}

/// Hill markers are independent control points for checking the transform
/// of levels converted before the territory names were staged.
pub fn halo2_with_hills(map: &h2::CacheFile) -> Result<(NamedLocations, Vec<[f32; 3]>)> {
    let scenario = map
        .tags
        .iter()
        .find(|t| t.group == Group::new(b"scnr") && t.address.is_some())
        .and_then(|t| map.offset(t.address?))
        .ok_or("missing scnr")?;
    let data = &map.data;
    let mut labels = BTreeMap::new();
    let id = word(data, scenario + 0x3a4)?;
    if id != 0 && id != u32::MAX {
        if word(data, scenario + 0x3a0)? != Group::new(b"unic").0 {
            return Err("expected H2 location_names unic".into());
        }
        let unic = map
            .entry(id)
            .filter(|t| t.datum == id && t.group == Group::new(b"unic"))
            .and_then(|t| map.offset(t.address?))
            .ok_or("bad H2 location_names reference")?;
        let pack = word(data, 0x2e4)? as usize;
        labels = localized(data, pack + 8, unic + 0x10, 0, true, |k| map.string(k).into())?;
    }
    // Each id can have several flag placements. Their source order matters.
    let mut groups = BTreeMap::<i16, Vec<[f32; 3]>>::new();
    let root = h2::Struct {
        file: map,
        at: scenario,
    };
    word(data, scenario + 0x11c)?;
    let flags = root.block(0x118, 0x20);
    if flags.count > 0x10000
        || flags.count != root.u32(0x118) as usize
        || (flags.count > 0 && flags.get(flags.count - 1).is_none())
    {
        return Err("bad netgame flags block".into());
    }
    let mut hills = Vec::new();
    for f in flags.iter().filter(|f| (10..=18).contains(&f.i16(0x10))) {
        let position = f.vec3(0);
        if !position.iter().all(|x| x.is_finite()) {
            return Err("non-finite netgame flag".into());
        }
        if f.i16(0x10) == 10 {
            groups.entry(f.i16(0x14)).or_default().push(position);
        } else {
            hills.push(position);
        }
    }
    let mut set = NamedLocations::default();
    for (id, markers) in groups {
        let key = format!("ge_territories_territory_{id}");
        let (radius, below, above) = territory_extents(markers[0], &markers[1..]);
        if ![radius, below, above].iter().all(|n| n.is_finite()) {
            return Err("invalid H2 territory extents".into());
        }
        if let Some(text) = labels.remove(&key) {
            set.labels.insert(key.clone(), text);
        }
        set.names.push(key.clone());
        set.territories.push(Territory {
            id,
            key,
            markers,
            radius,
            below,
            above,
        });
    }
    Ok((set, hills))
}

pub fn reach(map: &reach::CacheFile) -> Result<NamedLocations> {
    Source::Reach(map).locations()
}

pub fn gen4(map: &h4::CacheFile) -> Result<NamedLocations> {
    Source::Gen4(map).locations()
}

// These two MCC formats share the volume and locs layouts. Leave pointer
// translation and string-id set arithmetic to each game's cache reader.
enum Source<'a> {
    Reach(&'a reach::CacheFile),
    Gen4(&'a h4::CacheFile),
}

impl Source<'_> {
    fn data(&self) -> &[u8] {
        match self {
            Self::Reach(m) => &m.data,
            Self::Gen4(m) => &m.data,
        }
    }

    fn first(&self, group: Group) -> Result<usize> {
        match self {
            Self::Reach(m) => m.first(group).and_then(|t| t.offset),
            Self::Gen4(m) => m.singleton(group).and_then(|t| t.offset),
        }
        .ok_or_else(|| format!("missing {}", group.name()))
    }

    fn follow(&self, field: usize, group: Group) -> Result<Option<usize>> {
        let id = word(self.data(), field + 12)?;
        if id == 0 || id == u32::MAX {
            return Ok(None);
        }
        let target = match self {
            Self::Reach(m) => m.entry(id).filter(|t| t.group == group).and_then(|t| t.offset),
            Self::Gen4(m) => m.entry(id).filter(|t| t.group == group).and_then(|t| t.offset),
        };
        if word(self.data(), field)? != group.0 || target.is_none() {
            return Err(format!("bad {} reference at {field:#x}", group.name()));
        }
        Ok(target)
    }

    fn sid(&self, id: u32) -> String {
        match self {
            Self::Reach(m) => m.string(id).into(),
            Self::Gen4(m) => m.string_id(id).unwrap_or_default(),
        }
    }

    fn rows(&self, field: usize, stride: usize, max: usize) -> Result<impl Iterator<Item = usize>> {
        let (count, at) = match self {
            Self::Reach(m) => m.block(field, stride),
            Self::Gen4(m) => m.block_checked(field, stride).ok_or("invalid Gen4 block")?,
        };
        if count > max || count != word(self.data(), field)? as usize {
            return Err(format!("invalid block at {field:#x}"));
        }
        Ok((0..count).map(move |i| at + i * stride))
    }

    fn locations(&self) -> Result<NamedLocations> {
        let (block, globals, mask) = match self {
            Self::Reach(_) => (0x2d4, 0x7f4, 0x4d8),
            Self::Gen4(_) => (0x37c, 0x844, 0x4d0),
        };
        let data = self.data();
        let scnr = self.first(Group::new(b"scnr"))?;
        let mut names = Vec::new();
        let mut labels = BTreeMap::new();
        if let Some(locs) = self.follow(scnr + globals, Group::new(b"locs"))? {
            for row in self.rows(locs, 4, 255)? {
                names.push(self.sid(word(data, row)?));
            }
            if let Some(unic) = self.follow(locs + 12, Group::new(b"unic"))? {
                let pack = self.first(Group::new(b"matg"))? + 0x18;
                labels = localized(data, pack, unic + 0x2c, word(data, mask)?, false, |id| self.sid(id))?;
            }
        }
        let real = |at| -> Result<f32> {
            let x = f32::from_bits(word(data, at)?);
            if !x.is_finite() {
                return Err(format!("non-finite value at {at:#x}"));
            }
            Ok(x)
        };
        let mut volumes = Vec::new();
        for v in self.rows(scnr + block, 24, 128)? {
            let key = self.sid(word(data, v + 20)?);
            let mut points = Vec::new();
            for p in self.rows(v, 20, 32)? {
                points.push([real(p)?, real(p + 4)?, real(p + 8)?, real(p + 12)?, real(p + 16)?]);
            }
            let (height, sink) = (real(v + 12)?, real(v + 16)?);
            volumes.push(Volume {
                key,
                height,
                sink,
                points,
            });
        }
        labels.retain(|key, _| volumes.iter().any(|v| v.key == *key));
        Ok(NamedLocations {
            names,
            labels,
            volumes,
            territories: Vec::new(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn localized_uses_each_languages_range_and_prefers_latin_american_spanish() {
        // Three distinct strings, each owned by just one of the three ranges.
        let mut data = vec![0u8; 640];
        let mut put = |offset: usize, n: u32| data[offset..offset + 4].copy_from_slice(&n.to_le_bytes());
        for (i, lang) in [0, 4, 5].into_iter().enumerate() {
            let d = lang * 0x50;
            put(d, 3);
            put(d + 4, 12);
            put(d + 8, 500);
            put(d + 12, 550);
            put(600 + 4 * lang, 0x10000 + i as u32);
            put(500 + i * 8, 7);
            put(504 + i * 8, (i * 4) as u32);
        }
        data[550..562].copy_from_slice(b"one\0two\0end\0");
        let read = |data: &[u8]| localized(data, 0, 600, 0, false, |id| id.to_string()).unwrap();
        assert_eq!(read(&data)["7"]["en"], "one");
        assert_eq!(read(&data)["7"]["es-419"], "end");
        data[620] = 3; // corrupt optional range
        assert_eq!(read(&data)["7"]["es-419"], "two");
        data[616] = 3;
        assert_eq!(read(&data)["7"].len(), 1);
    }

    #[test]
    fn missing_data_does_not_change_legacy_placements() {
        let mut placement = serde_json::json!({"trigger_volumes":[]});
        let before = placement.clone();
        let mut notes = Vec::new();
        stage(&mut placement, Ok(NamedLocations::default()), &mut notes);
        assert!(notes.is_empty());
        stage(&mut placement, Err("broken reference".into()), &mut notes);
        assert_eq!(notes.len(), 1);
        assert_eq!(placement, before);
    }

    #[test]
    fn one_flag_gets_minimum_extents() {
        assert_eq!(territory_extents([1.0; 3], &[]), (1.0, 0.1, 0.9));
    }

    #[test]
    fn horizontal_radius_and_vertical_limits_are_independent() {
        let points = [[7.0, 3.0, -3.0], [3.0, -1.0, 5.0]];
        assert_eq!(territory_extents([4.0, -1.0, 2.0], &points), (5.0, 5.0, 3.8));
    }

    #[test]
    fn english_uses_only_the_specified_unic_range_and_masks_both_pointers() {
        // 3 English entries. This list owns just the second row. Other
        // lists can reuse the same key, so scanning the whole pack is wrong.
        let mut bytes = vec![0; 64];
        let fields: [u32; 11] = [3, 12, 0xffff_fff4, 12, 0x0001_0001, 42, 0, 42, 4, 42, 8];
        for (i, n) in fields.iter().enumerate() {
            bytes[4 * i..4 * i + 4].copy_from_slice(&n.to_le_bytes());
        }
        bytes[44..56].copy_from_slice(b"one\0two\0end\0");
        let labels = language(&bytes, 0, 16, 32, |id| id.to_string()).unwrap();
        assert_eq!(labels.get("42"), Some(&"two"));
        bytes[16] = 3;
        assert!(language(&bytes, 0, 16, 32, |id| id.to_string()).is_err());
    }
}
