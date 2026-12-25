//! Which version of itself a placed object wears.
//!
//! A Halo 2 model is cut into regions, and a region can come in several
//! permutations: a teleporter's rings as the sender (`base`) and as the
//! receiver, a gas container's gas or none. A variant of the model names a
//! permutation for each region it speaks for, or hides the region. The
//! object takes the variant its placement names, else the one its own tag
//! names, else the model's first (halo2.dll 0x8d2840 and 0x735ab0; a name
//! the model does not have gives no variant). A region the variant says
//! nothing about draws one of its permutations (0x735eb0).
//!
//! Layout (MCC Halo 2, read on all 25 multiplayer maps):
//! - object: default variant name 0x30, model 0x34. A scenery, biped or crate
//!   placement names its variant at +0x34; a machine's or a control's holds
//!   its device groups there, and has no variant of its own.
//! - `hlmt`: variants 0x50 (0x38: name; from 0x04 one i8 a region of the
//!   model, the entry of the variant's own regions for it or -1; those
//!   regions 0x14 (0x14: name, permutations 0x08 (0x20: name, i8
//!   permutation 0x04 with -1 for a hidden region, f32 weight 0x08))),
//!   regions 0x70 (0x10: name, i8 collision region 0x04, i8 physics region
//!   0x05, permutations 0x08 (8 bytes: name, u8 flags 0x04 with bit 0 for
//!   "never drawn at random", i8 collision permutation 0x05, i8 physics
//!   permutation 0x06)). The regions and their permutations run in the render model's
//!   order on every placed object's model.
//!
//! A variant's permutation can also list states (0x0C) with chances of their
//! own; every placed prop's are 0, so what stands at the start is the
//! permutation itself, and the states are what damage turns it into.

use super::{Cache, Struct, Tag};
use crate::h2::stage::sanitize;

/// A placed object's variant, as one permutation for every model region.
#[derive(Debug, Default)]
pub struct Look {
    /// The variant's name; empty without one.
    pub variant: String,
    /// Each region's permutation in the render model, `None` when hidden.
    render: Vec<Option<usize>>,
    /// Each region's collision region (`None`: it has no collision) and the
    /// permutation of it that goes with the one drawn.
    collision: Vec<(Option<usize>, Option<usize>)>,
    /// The regions Halo 2 picks at random for each placement: the region, the
    /// permutations it picks from, and the one that always stands here.
    pub random: Vec<(String, Vec<String>, String)>,
}

impl Look {
    /// The render model region's permutation, `None` when it is hidden (a
    /// region the model does not list keeps its first).
    pub fn render(&self, region: usize) -> Option<usize> {
        self.render.get(region).copied().unwrap_or(Some(0))
    }

    /// The collision model region's permutation, the same way.
    pub fn collision(&self, region: usize) -> Option<usize> {
        self.collision.iter().find(|c| c.0 == Some(region)).map_or(Some(0), |c| c.1)
    }

    /// What a staged model's file name says of the look: nothing while every
    /// region is its first permutation, else `__<variant>`, which no object's
    /// sanitized name can end in.
    pub fn render_suffix(&self) -> String {
        self.suffix(self.render.iter().all(|&p| p == Some(0)))
    }

    /// The same for its collision, whose permutations can stay the first ones
    /// when the drawn ones do not (a teleporter's rings have no collision).
    pub fn collision_suffix(&self) -> String {
        self.suffix(self.collision.iter().all(|c| c.0.is_none() || c.1 == Some(0)))
    }

    fn suffix(&self, plain: bool) -> String {
        match sanitize(&self.variant) {
            _ if plain => String::new(),
            name if name.is_empty() => "__other".into(),
            name => format!("__{name}"),
        }
    }
}

/// The look of `object` for a placement that names the variant `named`
/// (empty when it names none).
///
/// Where Halo 2 picks among several permutations, a new one every game, a
/// staged map has to settle on one: the heaviest, the first of equals.
/// Zanzibar's pillars pick their core from two of equal weight.
pub fn look(cache: &Cache, object: &Tag<'_>, named: &str) -> Look {
    let mut out = Look::default();
    let Some(model) = object.root.tagref(0x34).and_then(|r| cache.follow(r)) else { return out };
    let wanted = if named.is_empty() { object.root.sid(0x30) } else { named };
    let variant = model.root.block(0x50, 0x38).iter().find(|v| wanted.is_empty() || v.sid(0x00) == wanted);
    out.variant = variant.map_or("", |v| v.sid(0x00)).to_string();
    let index = |v: u8| usize::try_from(v as i8).ok();
    for (k, region) in model.root.block(0x70, 0x10).iter().enumerate() {
        let permutations: Vec<Struct<'_>> = region.block(0x08, 0x08).iter().collect();
        // (permutation, weight) of each choice: the variant's, else the
        // region's own.
        let mut choices: Vec<(Option<usize>, f32)> = variant
            .filter(|_| k < 16)
            .and_then(|v| v.block(0x14, 0x14).get(index(v.u8(0x04 + k))?))
            .map(|r| r.block(0x08, 0x20).iter().map(|p| (index(p.u8(0x04)), p.f32(0x08))).collect())
            .unwrap_or_default();
        if choices.is_empty() {
            choices = (0..permutations.len()).filter(|&p| permutations[p].u8(0x04) & 1 == 0).map(|p| (Some(p), 1.0)).collect();
        }
        let mut chosen = choices.first().copied().unwrap_or((Some(0), 0.0));
        for &c in &choices {
            if c.1 > chosen.1 {
                chosen = c;
            }
        }
        let name = |p: Option<usize>| p.and_then(|p| permutations.get(p)).map_or("nothing", |p| p.sid(0x00)).to_string();
        let drawn: Vec<String> = choices.iter().filter(|c| c.1 > 0.0).map(|c| name(c.0)).collect();
        if drawn.len() > 1 {
            out.random.push((region.sid(0x00).to_string(), drawn, name(chosen.0)));
        }
        out.render.push(chosen.0);
        let collision = chosen.0.and_then(|p| permutations.get(p)).and_then(|p| index(p.u8(0x05)));
        out.collision.push((index(region.u8(0x04)), collision));
    }
    out
}

/// A small cache file in memory, for tests that read tags with the values
/// MCC's have.
#[cfg(test)]
pub(crate) mod testing {
    use super::super::{Cache, CacheFile, Group, Struct, Tag};

    const META: usize = 0x1000;
    const INDEX: usize = 0x400;

    pub struct Image {
        meta: Vec<u8>,
        strings: Vec<String>,
        tags: Vec<([u8; 4], usize)>,
    }

    impl Image {
        pub fn new() -> Image {
            Image { meta: Vec::new(), strings: vec![String::new()], tags: Vec::new() }
        }
        /// `size` zero bytes of tag data; the place they start.
        pub fn alloc(&mut self, size: usize) -> usize {
            self.meta.resize(self.meta.len() + size, 0);
            self.meta.len() - size
        }
        pub fn put(&mut self, at: usize, bytes: &[u8]) {
            self.meta[at..at + bytes.len()].copy_from_slice(bytes);
        }
        pub fn sid(&mut self, at: usize, text: &str) {
            let id = self.strings.iter().position(|s| s == text).unwrap_or_else(|| {
                self.strings.push(text.into());
                self.strings.len() - 1
            });
            self.put(at, &(id as u32).to_le_bytes());
        }
        pub fn floats(&mut self, at: usize, values: &[f32]) {
            for (k, v) in values.iter().enumerate() {
                self.put(at + 4 * k, &v.to_le_bytes());
            }
        }
        /// A block of `count` zeroed elements at `at`; where they start.
        pub fn block(&mut self, at: usize, count: usize, size: usize) -> usize {
            let elements = self.alloc(count * size);
            self.put(at, &(count as u32).to_le_bytes());
            self.put(at + 4, &((META - INDEX + elements) as u32).to_le_bytes());
            elements
        }
        /// A tag of `size` bytes; its data's place.
        pub fn tag(&mut self, group: &[u8; 4], size: usize) -> usize {
            let at = self.alloc(size);
            self.tags.push((*group, at));
            at
        }
        /// Point a reference at the `n`th tag made.
        pub fn refer(&mut self, at: usize, n: usize) {
            let group = Group::new(&self.tags[n].0).0;
            self.put(at, &group.to_le_bytes());
            self.put(at + 4, &(n as u32).to_le_bytes());
        }
        pub fn cache(&self) -> Cache {
            let mut d = vec![0u8; META];
            let mut put = |at: usize, v: u32| d[at..at + 4].copy_from_slice(&v.to_le_bytes());
            put(0x10, INDEX as u32);
            put(0x20, self.tags.len() as u32);
            put(0x24, 0x780);
            put(0x2C, 0x700);
            put(0x30, self.strings.len() as u32);
            put(0x34, 0xA00);
            put(0x3C, 0x900);
            // Tag data at image offset META is address META - INDEX (base 0).
            put(0x2D4, (META - INDEX) as u32);
            put(0x2D8, self.meta.len() as u32);
            put(INDEX + 0x08, 0x20);
            put(INDEX + 0x18, self.tags.len() as u32);
            put(INDEX + 0x1C, u32::from_le_bytes(*b"sgat"));
            for (i, (group, at)) in self.tags.iter().enumerate() {
                let e = INDEX + 0x20 + 16 * i;
                put(e, Group::new(group).0);
                put(e + 4, i as u32);
                put(e + 8, (META - INDEX + at) as u32);
                put(0x700 + 4 * i, 2 * i as u32);
            }
            let mut at = 0;
            for (i, s) in self.strings.iter().enumerate() {
                put(0x900 + 4 * i, at as u32);
                at += s.len() + 1;
            }
            for i in 0..self.tags.len() {
                d[0x780 + 2 * i] = b'a' + i as u8;
            }
            let text: Vec<u8> = self.strings.iter().flat_map(|s| s.bytes().chain([0])).collect();
            assert!(self.strings.len() <= 0x40 && text.len() <= META - 0xA00);
            d[0xA00..0xA00 + text.len()].copy_from_slice(&text);
            d.extend_from_slice(&self.meta);
            let map = CacheFile::from_image("test".into(), d).expect("a readable image");
            Cache { map, shared: None, single_player_shared: None, mainmenu: None, textures: None }
        }
    }

    pub fn tag(cache: &Cache, n: u32) -> Tag<'_> {
        cache.tag(&cache.map, n).expect("the tag")
    }
    /// A struct that is no tag's root (a placement).
    pub fn at(cache: &Cache, place: usize) -> Struct<'_> {
        Struct { file: &cache.map, at: META + place }
    }
}

#[cfg(test)]
mod tests {
    use super::testing::{tag, Image};
    use super::*;

    /// A region: its name, its collision region, and each permutation's name,
    /// flags and collision permutation.
    type Region<'a> = (&'a str, i8, &'a [(&'a str, u8, i8)]);
    /// A variant: its name and, by region, the permutations and weights.
    type Variant<'a> = (&'a str, &'a [(&'a str, &'a [(i8, f32)])]);

    /// An object (tag 0) and its model (tag 1).
    fn object(default: &str, regions: &[Region<'_>], variants: &[Variant<'_>]) -> Cache {
        let mut m = Image::new();
        let obje = m.tag(b"scen", 0xC0);
        let hlmt = m.tag(b"hlmt", 0x100);
        m.sid(obje + 0x30, default);
        m.refer(obje + 0x34, 1);
        let r = m.block(hlmt + 0x70, regions.len(), 0x10);
        for (k, (name, collision, permutations)) in regions.iter().enumerate() {
            m.sid(r + 0x10 * k, name);
            m.put(r + 0x10 * k + 0x04, &[*collision as u8]);
            let p = m.block(r + 0x10 * k + 0x08, permutations.len(), 8);
            for (j, (name, flags, collision)) in permutations.iter().enumerate() {
                m.sid(p + 8 * j, name);
                m.put(p + 8 * j + 0x04, &[*flags, *collision as u8]);
            }
        }
        let v = m.block(hlmt + 0x50, variants.len(), 0x38);
        for (k, (name, own)) in variants.iter().enumerate() {
            let at = v + 0x38 * k;
            m.sid(at, name);
            m.put(at + 0x04, &[0xFF; 16]);
            let list = m.block(at + 0x14, own.len(), 0x14);
            for (j, (region, permutations)) in own.iter().enumerate() {
                let n = regions.iter().position(|r| r.0 == *region).unwrap();
                m.put(at + 0x04 + n, &[j as u8]);
                m.sid(list + 0x14 * j, region);
                let p = m.block(list + 0x14 * j + 0x08, permutations.len(), 0x20);
                for (i, (permutation, weight)) in permutations.iter().enumerate() {
                    m.put(p + 0x20 * i + 0x04, &[*permutation as u8]);
                    m.floats(p + 0x20 * i + 0x08, &[*weight]);
                }
            }
        }
        m.cache()
    }

    /// Ascension's `2way_teleporter`: the receiver is variant 0, but the
    /// object's own default is `base`, so only a placement that says
    /// `receiver` gets the receiver's rings and plasma.
    #[test]
    fn a_receiving_teleporter_wears_its_own_rings() {
        let two: &[(&str, u8, i8)] = &[("base", 0, -1), ("receiver", 0, -1)];
        let cache = object(
            "base",
            &[("emitters", -1, two), ("plasma", -1, two)],
            &[
                ("receiver", &[("emitters", &[(1, 1.0)]), ("plasma", &[(1, 1.0)])]),
                ("base", &[("emitters", &[(0, 1.0)]), ("plasma", &[(0, 1.0)])]),
            ],
        );
        let sender = look(&cache, &tag(&cache, 0), "");
        assert_eq!((sender.variant.as_str(), sender.render(0), sender.render(1)), ("base", Some(0), Some(0)));
        assert_eq!(sender.render_suffix(), "");
        let receiver = look(&cache, &tag(&cache, 0), "receiver");
        assert_eq!((receiver.render(0), receiver.render(1)), (Some(1), Some(1)));
        assert_eq!(receiver.render_suffix(), "__receiver");
        // It has no collision model, so nothing to name apart.
        assert_eq!(receiver.collision_suffix(), "");
    }

    /// Colossus's empty `gas_container`: neither the placement nor the object
    /// names a variant, so the model's first applies, which hides the gas.
    #[test]
    fn an_empty_gas_container_shows_no_gas() {
        let regions: &[Region<'_>] = &[("container", 0, &[("base", 0, 0)]), ("gas", -1, &[("base", 0, -1)])];
        let empty = object("", regions, &[("default", &[("gas", &[(-1, 1.0)])])]);
        let l = look(&empty, &tag(&empty, 0), "");
        assert_eq!((l.render(0), l.render(1)), (Some(0), None));
        assert_eq!((l.render_suffix().as_str(), l.collision(0), l.collision_suffix().as_str()), ("__default", Some(0), ""));
        let full = object("", regions, &[("default", &[("gas", &[(0, 1.0)]), ("container", &[(0, 1.0)])])]);
        let l = look(&full, &tag(&full, 0), "");
        assert_eq!((l.render(0), l.render(1), l.render_suffix().as_str()), (Some(0), Some(0), ""));
    }

    /// The panel truck: `white_panel_truck` (Turf's two) picks what the first
    /// permutation is, so its files keep their names; the wreck picks the
    /// second, drawn and solid. A name the model does not have is no variant,
    /// not the first one.
    #[test]
    fn collision_follows_the_permutation_drawn() {
        let cache = object(
            "",
            &[("truck", 0, &[("base", 0, 0), ("destroyed", 0, 1)])],
            &[
                ("red_panel_truck", &[("truck", &[(0, 1.0)])]),
                ("white_panel_truck", &[("truck", &[(0, 1.0)])]),
                ("panel_truck_destroyed", &[("truck", &[(1, 1.0)])]),
            ],
        );
        let truck = tag(&cache, 0);
        let white = look(&cache, &truck, "white_panel_truck");
        assert_eq!((white.render(0), white.collision(0), white.render_suffix().as_str()), (Some(0), Some(0), ""));
        let wreck = look(&cache, &truck, "panel_truck_destroyed");
        assert_eq!((wreck.render(0), wreck.collision(0)), (Some(1), Some(1)));
        assert_eq!((wreck.render_suffix(), wreck.collision_suffix()), ("__panel_truck_destroyed".into(), "__panel_truck_destroyed".into()));
        assert_eq!(look(&cache, &truck, "").variant, "red_panel_truck");
        assert_eq!(look(&cache, &truck, "green_panel_truck").variant, "");
    }

    /// Zanzibar's pillar: its variant says nothing about the core, which
    /// Halo 2 draws from two of equal weight; the first always stands here.
    /// The energy sword's `noblade` has weight 0 and is never drawn.
    #[test]
    fn a_random_choice_is_settled_once() {
        let half: &[(&str, u8, i8)] = &[("base", 0, 0), ("destroyed", 0, 1), ("major", 0, 0)];
        let pillar = object(
            "default",
            &[("pillar", -1, &[("base", 0, -1), ("destroyed", 0, -1)]), ("pillar_b", 0, half), ("pillar_t", 1, half)],
            &[("default", &[("pillar_t", &[(0, 1.0)]), ("pillar_b", &[(0, 1.0)])])],
        );
        let l = look(&pillar, &tag(&pillar, 0), "");
        assert_eq!((l.render(0), l.render_suffix().as_str()), (Some(0), ""));
        assert_eq!(l.random, [("pillar".to_string(), vec!["base".to_string(), "destroyed".into()], "base".to_string())]);
        let sword = object(
            "default",
            &[("blade", -1, &[("default", 0, -1), ("noblade", 0, -1)])],
            &[("default", &[("blade", &[(0, 1.0), (1, 0.0)])])],
        );
        let l = look(&sword, &tag(&sword, 0), "");
        assert_eq!((l.render(0), l.random.len()), (Some(0), 0));
        // Flag bit 0 keeps a permutation out of the draw, unless every one
        // of the region's has it. (No placed object of MCC's maps does.)
        let flagged = object("", &[("a", -1, &[("base", 1, -1), ("other", 0, -1)]), ("b", -1, &[("base", 1, -1), ("other", 1, -1)])], &[]);
        let l = look(&flagged, &tag(&flagged, 0), "");
        assert_eq!((l.render(0), l.render(1), l.random.len()), (Some(1), Some(0), 0));
    }
}
