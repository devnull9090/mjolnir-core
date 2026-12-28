//! Halo 2 MCC VFX tag extraction (`effe`, `prt3`, `pctl`, `cont`, `tdtl`, `MGS2`)
//! and object attachment sockets (`obje + 0x94`, stride `0x18`).
//!
//! The light volume's group is spelled in capitals in the maps (0x4D475332),
//! unlike Halo 1's `mgs2`.

use std::collections::{BTreeMap, HashSet};

use serde::Serialize;

use crate::h2::props::references;
use crate::h2::{Cache, Group, Struct, Tag};
use crate::ir::VfxEmitterHintIr;

const MAX_EFFECT_LOCATIONS: usize = 32;
const MAX_EFFECT_EVENTS: usize = 64;
const MAX_VFX_TAGS: usize = 512;

/// One referenced particle/emitter/lens/decal part inside a Halo 2 `effe` tag.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct H2EffectPart {
    pub group: String,
    pub tag_path: String,
    pub datum: u32,
}

/// Extracted summary of a Halo 2 `effe`, `prt3`, `pctl`, `cont`, `tdtl`, or `MGS2` tag.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct H2VfxDescriptor {
    pub datum: u32,
    pub group: String,
    pub tag_path: String,
    pub locations: Vec<String>,
    pub event_count: usize,
    pub part_count: usize,
    pub parts: Vec<H2EffectPart>,
    pub bitmaps: Vec<String>,
    /// The Unreal particle system that comes near its sprites
    /// ([`choose_system`]); null when none does, and it is then not drawn.
    pub suggested_niagara: Option<&'static str>,
    /// The chosen system's sprite colour, linear.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<[f32; 3]>,
    pub scale_hint: f32,
}

/// A particle system names a location in its effect. Its emitter adds a
/// translation and a direction in that location's coordinates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Emission<'a> {
    pub marker: &'a str,
    pub offset: [f32; 3],
    pub direction: [f32; 3],
}

fn emission<'a>(effect: Struct<'a>, system: Struct<'_>, emitter: Struct<'_>) -> Option<Emission<'a>> {
    // Index the original block. The catalogue skips empty names, which
    // must not shift a later system to the wrong marker.
    let index = system.u32(0x08) as usize;
    if index >= MAX_EFFECT_LOCATIONS {
        return None;
    }
    let marker = effect.block(0x0C, 4).get(index)?.sid(0);
    let offset = emitter.vec3(0x9C);
    let (yaw, pitch) = (emitter.f32(0xA8), emitter.f32(0xAC));
    if marker.is_empty() || !offset.iter().all(|v| v.is_finite()) || !yaw.is_finite() || !pitch.is_finite() {
        return None;
    }
    let (sy, cy) = yaw.sin_cos();
    let (sp, cp) = pitch.sin_cos();
    Some(Emission { marker, offset, direction: [cp * cy, cp * sy, sp] })
}

/// What one emitter throws out and where it starts.
#[derive(Debug, Clone, PartialEq)]
struct Sprites<'a> {
    emission: Option<Emission<'a>>,
    /// The last name of the particle's shader template, which is how it
    /// blends.
    template: String,
    /// The fastest one leaves the emitter, world units a second.
    speed: f32,
    /// The least and the most gravity it takes, 1 being the world's; below
    /// 0 it rises.
    gravity: [f32; 2],
    /// Its size as it appears and as it goes, world units.
    size: [f32; 2],
    /// The colour its texture is multiplied by, as stored (gamma).
    tint: [f32; 3],
}

/// The function data (bytes) of the 0x10-byte particle property at `at`: its
/// type at +0, and the two ends of its value at +4 and +8.
fn function<'a>(e: Struct<'a>, at: usize) -> &'a [u8] {
    let data = e.block(at + 8, 1);
    data.get(0).filter(|_| data.get(data.count - 1).is_some()).map(|d| d.bytes(0, data.count)).unwrap_or_default()
}

fn float(data: &[u8], at: usize) -> Option<f32> {
    Some(f32::from_le_bytes(data.get(at..at + 4)?.try_into().ok()?))
}

/// A property's least and most value; 0 when it has no function.
fn ends(data: &[u8]) -> [f32; 2] {
    let (a, b) = (float(data, 4).unwrap_or(0.0), float(data, 8).unwrap_or(0.0));
    [a.min(b), a.max(b)]
}

/// A size over the particle's life. Property input 0 (+0x00) is the
/// particle's age. Type 0 goes straight from one end to the other with it; a
/// line (4) or a curve (5, 7) says how far between the two it is by points
/// (x, y) from +0x14, the last at age 1. Any other input or type is taken for
/// one size a particle, the most, which holds on every placed effect.
fn size_over_life(e: Struct<'_>, at: usize) -> [f32; 2] {
    let data = function(e, at);
    let last = match data.first() {
        Some(0) if e.i16(at) == 0 => {
            return [float(data, 4), float(data, 8)].map(|v| v.unwrap_or(0.0));
        }
        Some(4) if e.i16(at) == 0 => 0x20,
        Some(5 | 7) if e.i16(at) == 0 => 0x30,
        _ => return [ends(data)[1]; 2],
    };
    let (Some(a), Some(b), Some(y0), Some(y1)) = (float(data, 4), float(data, 8), float(data, 0x18), float(data, last)) else {
        return [ends(data)[1]; 2];
    };
    [a + (b - a) * y0, a + (b - a) * y1]
}

/// A tint's colour, blue first in the bytes: the one at +4, or with flag
/// 0x20 the middle of that and the one at +0x10.
fn tint(data: &[u8]) -> [f32; 3] {
    let at = |o: usize| data.get(o..o + 3).map(|c| [c[2], c[1], c[0]].map(|v| v as f32 / 255.0));
    let first = at(4).unwrap_or([1.0; 3]);
    match at(0x10) {
        Some(second) if data[1] & 0x20 != 0 => [0, 1, 2].map(|i| (first[i] + second[i]) / 2.0),
        _ => first,
    }
}

/// Every emitter of an effect's particle systems (event +0x30, 0x38: the
/// particle at +0x00, emitters at +0x30, 0xB8). A particle that is a model
/// (`PRTM`, Turf's bins) is left out: no sprite can stand for it.
fn sprites<'a>(cache: &Cache, effect: Struct<'a>) -> Vec<Sprites<'a>> {
    let mut out = Vec::new();
    for event in effect.block(0x14, 0x38).iter().take(MAX_EFFECT_EVENTS) {
        for system in event.block(0x30, 0x38).iter() {
            let particle = system.tagref(0x00).filter(|r| r.group == Group::new(b"prt3")).and_then(|r| cache.follow(r));
            let template = particle.and_then(|p| p.root.tagref(0x0C)).and_then(|r| cache.follow(r));
            let Some(template) = template.map(|t| t.name().rsplit('\\').next().unwrap_or_default().to_string()) else {
                continue;
            };
            for e in system.block(0x30, 0xB8).iter() {
                // Its movement (`pmov`, movements +0x0C, 0x14): type 0 is
                // physics, whose parameter 0 (+0x04, 0x14: id, property) is
                // the gravity. Without one it takes none.
                let movement = e.tagref(0x00).and_then(|r| cache.follow(r));
                let gravity = movement
                    .and_then(|m| m.root.block(0x0C, 0x14).iter().find(|b| b.u16(0) == 0))
                    .and_then(|b| b.block(0x04, 0x14).iter().find(|p| p.u32(0) == 0))
                    .map_or([0.0; 2], |p| ends(function(p, 0x04)));
                out.push(Sprites {
                    emission: emission(effect, system, e),
                    template: template.clone(),
                    speed: ends(function(e, 0x28))[1],
                    gravity,
                    size: size_over_life(e, 0x48),
                    tint: tint(function(e, 0x58)),
                });
            }
        }
    }
    out
}

/// The Unreal particle system for an effect that stands in the world, from
/// what its emitters throw out, and that emitter's colour. There are three,
/// each a finished effect of the game's own, so an effect that is near none
/// of them gets none: a wrong one is worse than a gap. The two-way
/// teleporters' motes (`plasma_drift`) hang in the air, a drip falls one drop
/// a second and Warlock's falling streams start from rest; none is a splash,
/// though a word in each one's path says water.
///
/// - A splash (Sanctuary's `waterfall_hit`, Ivory Tower's fountains): pale
///   blended sprites thrown out, growing as they age and falling back.
/// - Steam (`hvac_steam`, `air_jet`): the same, but gravity does not pull
///   them down. A dark one is smoke (Relic's `smoke_thin_large`), which the
///   steam system cannot be tinted to.
/// - Sparks (`spark_iceblue_large`): small sprites that add their light,
///   thrown fast and falling.
fn choose_system<'s, 'a>(sprites: &'s [Sprites<'a>]) -> Option<(&'static str, &'s Sprites<'a>)> {
    let pale = |s: &Sprites| {
        let (least, most) = (s.tint[0].min(s.tint[1]).min(s.tint[2]), s.tint[0].max(s.tint[1]).max(s.tint[2]));
        most >= 0.3 && most - least <= 0.2 * most
    };
    let falls = |s: &Sprites| s.gravity[0] > 0.5;
    let vapour = |s: &Sprites| s.template == "particle_alpha_blend" && s.speed > 0.1 && s.size[1] > s.size[0] && pale(s);
    let splash = |s: &&Sprites| vapour(s) && falls(s);
    let steam = |s: &&Sprites| vapour(s) && s.gravity[1] <= 0.0;
    let sparks = |s: &&Sprites| {
        s.template.starts_with("particle_additive") && s.speed >= 1.0 && falls(s) && s.size[0].max(s.size[1]) <= 0.1
    };
    sprites.iter().find(splash).map(|s| ("NS_CE_Waterfall", s))
        .or_else(|| sprites.iter().find(steam).map(|s| ("NS_CE_Steam", s)))
        .or_else(|| sprites.iter().find(sparks).map(|s| ("NS_CE_Sparks", s)))
}

fn linear(srgb: f32) -> f32 {
    if srgb <= 0.04045 { srgb / 12.92 } else { ((srgb + 0.055) / 1.055).powf(2.4) }
}

fn collect_refs(
    cache: &Cache,
    tag: &Tag<'_>,
    parts: &mut Vec<H2EffectPart>,
    seen_datums: &mut HashSet<u32>,
    bitmaps: &mut Vec<String>,
    seen_bitm: &mut HashSet<String>,
) {
    for b in references(cache, tag, b"bitm") {
        let name = b.name().to_string();
        if !name.is_empty() && seen_bitm.insert(name.clone()) {
            bitmaps.push(name);
        }
    }
    for grp in [b"prt3", b"pctl", b"cont", b"tdtl", b"MGS2", b"lens", b"jpt!"] {
        let g = Group::new(grp);
        for sub in references(cache, tag, grp) {
            if seen_datums.insert(sub.entry.datum) {
                parts.push(H2EffectPart {
                    group: g.name(),
                    tag_path: sub.name().to_string(),
                    datum: sub.entry.datum,
                });
                for b in references(cache, &sub, b"bitm") {
                    let name = b.name().to_string();
                    if !name.is_empty() && seen_bitm.insert(name.clone()) {
                        bitmaps.push(name);
                    }
                }
            }
        }
    }
}

/// Parse one Halo 2 `effe` tag descriptor with bounds-checked block and ref
/// scans. Its locations are the block at +0x0C (4: a marker name) and its
/// events the one at +0x14 (0x38).
pub fn parse_effect(cache: &Cache, tag: &Tag<'_>) -> Option<H2VfxDescriptor> {
    parse_effect_with_emission(cache, tag).map(|(descriptor, _)| descriptor)
}

/// Keep the source transform of the same emitter that supplied the template
/// and tint. A catalogue entry can be classified without a usable location.
pub(super) fn parse_effect_with_emission<'a>(
    cache: &Cache,
    tag: &Tag<'a>,
) -> Option<(H2VfxDescriptor, Option<Emission<'a>>)> {
    if tag.entry.group != Group::new(b"effe") {
        return None;
    }
    let locations: Vec<String> = tag
        .root
        .block(0x0C, 0x04)
        .iter()
        .take(MAX_EFFECT_LOCATIONS)
        .map(|l| l.sid(0x00).to_string())
        .filter(|s| !s.is_empty())
        .collect();
    let events = tag.root.block(0x14, 0x38);
    let mut parts = Vec::new();
    let mut seen_datums = HashSet::new();
    let mut bitmaps = Vec::new();
    let mut seen_bitm = HashSet::new();
    collect_refs(cache, tag, &mut parts, &mut seen_datums, &mut bitmaps, &mut seen_bitm);

    let tag_path = tag.name().to_string();
    let particles = sprites(cache, tag.root);
    let chosen = choose_system(&particles);
    let descriptor = H2VfxDescriptor {
        datum: tag.entry.datum,
        group: "effe".into(),
        tag_path,
        locations,
        event_count: events.count.min(MAX_EFFECT_EVENTS),
        part_count: parts.len(),
        parts,
        bitmaps,
        suggested_niagara: chosen.map(|(system, _)| system),
        color: chosen.map(|(_, s)| s.tint.map(linear)),
        scale_hint: 1.0,
    };
    Some((descriptor, chosen.and_then(|(_, s)| s.emission)))
}

/// Parse one Halo 2 standalone `prt3`, `pctl`, `cont`, `tdtl`, or `MGS2` tag
/// descriptor. None gets an Unreal system: an object wears only light volumes
/// (Terminal's headlights), and there is no system that is a beam of light.
pub fn parse_emitter(cache: &Cache, tag: &Tag<'_>) -> Option<H2VfxDescriptor> {
    let gs = tag.entry.group.name();
    if !matches!(gs.as_str(), "prt3" | "pctl" | "cont" | "tdtl" | "MGS2") {
        return None;
    }
    let mut bitmaps = Vec::new();
    let mut seen_bitm = HashSet::new();
    for b in references(cache, tag, b"bitm") {
        let name = b.name().to_string();
        if !name.is_empty() && seen_bitm.insert(name.clone()) {
            bitmaps.push(name);
        }
    }
    let tag_path = tag.name().to_string();
    Some(H2VfxDescriptor {
        datum: tag.entry.datum,
        group: gs,
        tag_path,
        locations: Vec::new(),
        event_count: 1,
        part_count: 1,
        parts: Vec::new(),
        bitmaps,
        suggested_niagara: None,
        color: None,
        scale_hint: 1.0,
    })
}

/// Collect all Halo 2 VFX descriptors across scenario-local `effe`, `prt3`, `pctl`, `cont`, `tdtl`, `MGS2` tags.
pub fn collect_vfx_descriptors(cache: &Cache) -> Vec<H2VfxDescriptor> {
    let mut out = Vec::new();
    let map = &cache.map;
    for entry in map.tags.iter().filter(|t| t.group == Group::new(b"effe")).take(MAX_VFX_TAGS) {
        if let Some(tag) = cache.tag(map, entry.datum) {
            if let Some(d) = parse_effect(cache, &tag) {
                out.push(d);
            }
        }
    }
    for grp in [b"prt3", b"pctl", b"cont", b"tdtl", b"MGS2"] {
        let g = Group::new(grp);
        for entry in map.tags.iter().filter(|t| t.group == g).take(MAX_VFX_TAGS) {
            if let Some(tag) = cache.tag(map, entry.datum) {
                if let Some(d) = parse_emitter(cache, &tag) {
                    out.push(d);
                }
            }
        }
    }
    out
}

/// Build [`VfxEmitterHintIr`] summaries from Halo 2 VFX tags.
pub fn collect_vfx_hints(cache: &Cache) -> Vec<VfxEmitterHintIr> {
    let mut counts: BTreeMap<(String, String), (usize, Option<&'static str>)> = BTreeMap::new();
    for desc in collect_vfx_descriptors(cache) {
        let key = (desc.group, desc.tag_path);
        let entry = counts.entry(key).or_insert((0, desc.suggested_niagara));
        entry.0 += desc.part_count.max(1);
    }
    counts
        .into_iter()
        .map(|((tag_class, source_name), (instance_count, suggested))| VfxEmitterHintIr {
            source_name,
            tag_class,
            instance_count,
            suggested_niagara: suggested.map(str::to_string),
        })
        .collect()
}

/// Extract static VFX attachment descriptor records on an H2 `obje` (`+0x94`, stride `0x18`).
pub fn object_vfx_refs<'c>(cache: &'c Cache, object: &Tag<'c>) -> Vec<(String, &'c str, Tag<'c>)> {
    let mut out = Vec::new();
    for a in object.root.block(0x94, 0x18).iter() {
        let Some(r) = a.tagref(0x00) else { continue };
        let gname = r.group.name();
        if !matches!(gname.as_str(), "effe" | "prt3" | "pctl" | "cont" | "tdtl" | "MGS2") {
            continue;
        }
        let Some(tag) = cache.follow(r) else { continue };
        out.push((gname, a.sid(0x08), tag));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::h2::testmap::TestMap;
    use std::path::Path;

    /// Warlock's `water_stream_2`: one location, `up`, and one event.
    #[test]
    fn an_effects_locations_and_events() {
        let mut m = TestMap::new();
        let (datum, effe) = m.tag(b"effe", r"effects\scenarios\multi\warlock\water_stream_2", 0x30);
        m.u32s(effe, &[2, 0xFFFF]);
        let location = m.block(effe + 0x0C, 1, 4);
        m.string_id(location, "up");
        let event = m.block(effe + 0x14, 1, 0x38);
        m.u32s(event + 0x10, &[0x3D08_8889, 0x3D08_8889]);
        let cache = m.open();
        let d = parse_effect(&cache, &cache.tag(&cache.map, datum).unwrap()).unwrap();
        assert_eq!((d.locations, d.event_count), (vec!["up".to_string()], 1));
    }

    /// Terminal's train wears a light volume at its `headlight` marker, its
    /// group in capitals as the map spells it.
    #[test]
    fn a_light_volume_attachment() {
        let mut m = TestMap::new();
        let (volume, _) = m.tag(b"MGS2", r"scenarios\objects\multi\triplicate\ze_train\headlight", 0x20);
        let (train, mach) = m.tag(b"mach", r"scenarios\objects\multi\triplicate\ze_train\ze_train", 0xC0);
        let attachment = m.block(mach + 0x94, 1, 0x18);
        m.tagref(attachment, b"MGS2", volume);
        m.string_id(attachment + 8, "headlight");
        let cache = m.open();
        let refs = object_vfx_refs(&cache, &cache.tag(&cache.map, train).unwrap());
        assert_eq!(refs.len(), 1);
        let (group, marker, tag) = &refs[0];
        assert_eq!((group.as_str(), *marker), ("MGS2", "headlight"));
        assert_eq!(parse_emitter(&cache, tag).unwrap().group, "MGS2");
        assert_eq!(collect_vfx_descriptors(&cache).len(), 1);
    }

    /// A particle property: its input, and the head of its function data.
    fn property(m: &mut TestMap, at: usize, (input, hex): (u16, &str)) {
        let data: Vec<u8> = (0..hex.len()).step_by(2).map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap()).collect();
        m.put(at, &input.to_le_bytes());
        let to = m.block(at + 8, data.len(), 1);
        m.put(to, &data);
    }

    #[test]
    fn the_matching_emitter_supplies_its_own_location_and_transform() {
        let mut m = TestMap::new();
        let (stem, _) = m.tag(b"stem", "particle_alpha_blend", 0x10);
        let (prt3, particle) = m.tag(b"prt3", "particle", 0x40);
        m.tagref(particle + 0x0C, b"stem", stem);
        let (effe, root) = m.tag(b"effe", "effect", 0x30);
        let locations = m.block(root + 0x0C, 3, 4);
        m.string_id(locations, "other");
        // An empty entry between the two names still occupies a slot.
        m.string_id(locations + 8, "vent");
        let event = m.block(root + 0x14, 1, 0x38);
        let first = m.block(event + 0x30, 2, 0x38);
        m.tagref(first, b"prt3", prt3);
        m.block(first + 0x30, 1, 0xB8);
        let second = first + 0x38;
        m.tagref(second, b"prt3", prt3);
        m.u32s(second + 8, &[2]);
        let emitter = m.block(second + 0x30, 2, 0xB8) + 0xB8;
        property(&mut m, emitter + 0x28, (2, "010000000000803f0000803f"));
        property(&mut m, emitter + 0x48, (0, "000000000000003f0000803f"));
        m.u32s(emitter + 0x9C, &[0.5_f32, -0.1, 0.0, 90_f32.to_radians(), 30_f32.to_radians()].map(f32::to_bits));
        let cache = m.open();
        let tag = cache.tag(&cache.map, effe).unwrap();
        let (d, source) = parse_effect_with_emission(&cache, &tag).unwrap();
        assert_eq!(d.suggested_niagara, Some("NS_CE_Steam"));
        assert_eq!(d.locations, ["other", "vent"]);
        let source = source.unwrap();
        assert_eq!(source.marker, "vent");
        assert_eq!(source.offset, [0.5, -0.1, 0.0]);
        let [x, y, z] = source.direction;
        assert!(x.abs() < 1e-6 && (y - 0.8660254).abs() < 1e-6 && (z - 0.5).abs() < 1e-6);
    }

    #[test]
    fn a_bad_location_or_transform_has_no_emission() {
        for (index, offset, pitch) in [
            (0, 0.0, 0.0),
            (2, 0.0, 0.0),
            (u32::MAX, 0.0, 0.0),
            (1, f32::NAN, 0.0),
            (1, 0.0, f32::INFINITY),
        ] {
            let mut m = TestMap::new();
            let (effe, root) = m.tag(b"effe", "effect", 0x30);
            let locations = m.block(root + 0x0C, 2, 4);
            m.string_id(locations + 4, "vent");
            let system = m.block(root + 0x14, 1, 0x38);
            m.u32s(system + 8, &[index]);
            let emitter = m.block(system + 0x30, 1, 0xB8);
            m.u32s(emitter + 0x9C, &[offset.to_bits()]);
            m.u32s(emitter + 0xAC, &[pitch.to_bits()]);
            let cache = m.open();
            let root = cache.tag(&cache.map, effe).unwrap().root;
            let system = root.block(0x14, 0x38).get(0).unwrap();
            let emitter = system.block(0x30, 0xB8).get(0).unwrap();
            assert!(emission(root, system, emitter).is_none());
        }
    }

    /// An effect of one emitter: its particle's shader template, and its
    /// speed, size, tint and gravity as a map has them.
    fn effect(name: &str, template: &str, properties: [(u16, &str); 4]) -> H2VfxDescriptor {
        let mut m = TestMap::new();
        let (stem, _) = m.tag(b"stem", &format!(r"shaders\shader_templates\transparent\{template}"), 0x10);
        let (prt3, particle) = m.tag(b"prt3", r"effects\generic\particle", 0x40);
        m.tagref(particle + 0x0C, b"stem", stem);
        let (pmov, movement) = m.tag(b"pmov", r"effects\generic\movement", 0x20);
        let physics = m.block(movement + 0x0C, 1, 0x14);
        let gravity = m.block(physics + 0x04, 1, 0x14);
        property(&mut m, gravity + 0x04, properties[3]);
        let (effe, root) = m.tag(b"effe", name, 0x30);
        let event = m.block(root + 0x14, 1, 0x38);
        let system = m.block(event + 0x30, 1, 0x38);
        m.tagref(system, b"prt3", prt3);
        let emitter = m.block(system + 0x30, 1, 0xB8);
        m.tagref(emitter, b"pmov", pmov);
        for (at, p) in [0x28, 0x48, 0x58].into_iter().zip(properties) {
            property(&mut m, emitter + at, p);
        }
        let cache = m.open();
        let tag = cache.tag(&cache.map, effe).unwrap();
        parse_effect(&cache, &tag).unwrap()
    }

    /// The sizes at birth and at death. A plain line (type 0) runs between its
    /// two numbers with the particle's age; driven by anything else than the
    /// age, or held (type 1), a size stays as it is.
    #[test]
    fn a_particles_size_over_its_life() {
        let size = |input, hex| {
            let mut m = TestMap::new();
            let (effe, root) = m.tag(b"effe", r"effects\generic\size", 0x60);
            property(&mut m, root, (input, hex));
            let cache = m.open();
            size_over_life(cache.tag(&cache.map, effe).unwrap().root, 0)
        };
        let line = "000000000000003f000000400000000000000000";
        assert_eq!(size(0, line), [0.5, 2.0]);
        assert_eq!(size(2, line), [2.0; 2]);
        assert_eq!(size(0, "010000000000803f0000803f00000000000000000000803f0000803f"), [1.0; 2]);
    }

    /// Real emitters of the maps, by what they throw out. The first three are
    /// near one of our systems; the rest are not, whatever their paths say.
    #[test]
    fn an_effects_emitters_choose_its_system() {
        // Sanctuary's waterfall foot.
        let splash = effect(
            r"effects\scenarios\multi\deltatap\waterfall_hit",
            "particle_alpha_blend",
            [
                (2, "000000000000003f0000803f0000000000000000"),
                (0, "04010404000000003333b33e000000000000000000000000eb388e3e0000803f0000803f8ae3383feb388e3e"),
                (14, "00200404e8e6e3000000800000000000cecbc600"),
                (0, "010000009a99993f9a99993f00000000000000000000803f0000803f"),
            ],
        );
        assert_eq!(splash.suggested_niagara, Some("NS_CE_Waterfall"));
        // Ivory Tower's air vents.
        let steam = effect(
            r"effects\scenarios\multi\cyclotron\hvac_steam",
            "particle_alpha_blend",
            [
                (2, "00000000000000410000c0400000000000000000"),
                (0, "070104049a99193ecdcc4c3f000000000000000000000000bcbbbb3e295ccf3e721cc73eec51683ff5495f3f0000803f0000803f"),
                (2, "00200000bbaaab000000803f00000000d9d5d500"),
                (0, "070004049a9999be666626c000000000000000000000000000000000abaaaa3e00000000abaa2a3f000000000000803f0000803f"),
            ],
        );
        assert_eq!(steam.suggested_niagara, Some("NS_CE_Steam"));
        // Elongation's sparks, blue.
        let sparks = effect(
            r"effects\scenery\sparks\spark_iceblue_large",
            "particle_additive_tint",
            [
                (3, "00000000000020400000003f0000000000000000"),
                (0, "05000000cdcccc3c9a99993d0000000000000000000000000000803fabaaaa3e0000803fae47313f0000803f0000803f00000000"),
                (0, "01100000f27931000000803f00000000ffffffff0000803f0000803f"),
                (0, "01000000f4c37f3ff4c37f3f00000000000000000000803f0000803f"),
            ],
        );
        assert_eq!(sparks.suggested_niagara, Some("NS_CE_Sparks"));
        let [r, g, b] = sparks.color.unwrap();
        assert!((r - 0.031).abs() < 1e-3 && (g - 0.191).abs() < 1e-3 && (b - 0.888).abs() < 1e-3, "{:?}", sparks.color);
        // The two-way teleporter's motes, in a folder named waterworks.
        let motes = effect(
            r"effects\scenarios\objects\multi\waterworks\2way_teleporter\plasma_drift",
            "particle_additive_tint",
            [
                (5, "00000000cdcc4c3dcdcc4c3e0000000000000000"),
                (0, "070104040ad7233ccdcc4c3d0000000000000000000000000000000048e17a3e0000803fb81e553f0000803f0000803f00000000"),
                (9, "0531000036281f0046ff090000000000abec3e00"),
                (0, "01000000000000000000000000000000000000000000803f0000803f"),
            ],
        );
        // Desolation's drips: one drop at a time, let go from rest.
        let drips = effect(
            r"effects\scenarios\multi\derelict\der_water_drips",
            "particle_alpha_blend",
            [
                (2, "01000000000000000000000000000000000000000000803f0000803f"),
                (0, "010000008fc2753c8fc2753c00000000000000000000803f0000803f"),
                (3, "002000007c7976000000803f00000000a39f9a00"),
                (0, "0100000024107f3f24107f3f00000000000000000000803f0000803f"),
            ],
        );
        // Relic's smoke: it moves and rises as steam does, but dark.
        let smoke = effect(
            r"effects\scenery\smoke\smoke_thin_large",
            "particle_alpha_blend",
            [
                (3, "000004040000003f0000803e0000000000000000"),
                (0, "070104040000803e0000a03f000000000000000000000000000000005c8f423e9a99193fa4703d3fe9937e3f0000803fe9937e3f"),
                (0, "07210404292d32000000803f0000000016181d00"),
                (2, "000000009a9999becdcc4cbe0000000000000000"),
            ],
        );
        for d in [&motes, &drips, &smoke] {
            assert_eq!((d.suggested_niagara, d.color), (None, None), "{}", d.tag_path);
            assert!(serde_json::to_value(d).unwrap()["suggested_niagara"].is_null());
        }
    }

    #[test]
    fn optional_live_h2_zanzibar_vfx_decode() {
        let p = Path::new(
            r"C:\Program Files (x86)\Steam\steamapps\common\Halo The Master Chief Collection\halo2\h2_maps_win64_dx11\zanzibar.map",
        );
        if !p.is_file() {
            return;
        }
        let cache = Cache::open(p, None).expect("open zanzibar.map");
        let descs = collect_vfx_descriptors(&cache);
        assert!(descs.iter().any(|d| d.group == "effe"), "expected H2 effe descriptors");
        assert!(descs.iter().any(|d| d.group == "prt3"), "expected H2 prt3 descriptors");
        let hints = collect_vfx_hints(&cache);
        assert!(!hints.is_empty());
    }
}
