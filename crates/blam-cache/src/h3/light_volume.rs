//! Light volumes: the glowing columns an effect draws (Guardian's lift
//! beams and mini lift glow, Sandbox's tower searchlights), read from the
//! objects a scenario places (effect scenery, scenery, crates) and
//! evaluated into fixed cards for staging.
//!
//! Measured on guardian, sandbox and bunkerworld (MCC). The scenario
//! places effect scenery at +0x1B0 (0x54 each, the common placement head:
//! i16 palette index, position 0x08, yaw/pitch/roll 0x14, scale 0x20) with
//! its palette at +0x1BC (16-byte references to `efsc` tags). An object
//! tag's attachments at +0xBC (0x20: reference, marker string id 0x10)
//! carry the effect; the marker is the object's render model marker
//! (Guardian's and Sandbox's are a null model's `marker`).
//!
//! An effect (`effe`): locations at +0x20 (0x0C each: the marker's string
//! id first), events at +0x2C (0x44 each), each event's parts at +0x20
//! (0x60 each: i16 location index 0x04, u16 flags 0x08, the part's tag
//! reference 0x10, offset from the location 0x44).
//!
//! A light volume system (`ltvl`): light volumes at +0x00, 0x17C each:
//!
//! | offset | field |
//! |---|---|
//! | 0x00 | string id name |
//! | 0x04 | render method (as a render method tag's root from 0) |
//! | 0x44 | u16 flags |
//! | 0x48 | f32 brightness ratio (2 on Guardian, 3 on Sandbox) |
//! | 0x4C | eight properties, 0x20 each |
//! | 0x154 | u32 most profiles |
//!
//! The properties are, in order: length, offset, profile density, profile
//! length, profile thickness, profile colour, profile alpha, profile
//! intensity (length x density is the stored most profiles on every
//! volume measured: 5 x 2 = 10, 1.5 x 5 = 7, 45 x 0.2 = 9), so the density
//! is profiles per world unit: profile i stands i / density along the
//! volume (after its offset), at the place i / (length x density). A property:
//! u8 input, u8 range input, 2 bytes, its function data reference at 0x04,
//! a constant 0x18, flags 0x1C. The profile properties take the profile's
//! place along the volume (0 at its start, 1 at its end) as input.
//!
//! A function's data: u8 type, u8 flags, u8 colour count, a byte; then for
//! a scalar its least and greatest values at 0x04 and 0x08, for a colour
//! its two colours at 0x04 and 0x10 (bytes blue, green, red: Guardian's man
//! cannon glow is MCC's blue, 82 163 255, stored ff a3 52); a curve's
//! size at 0x1C and the curve from 0x20. Types: 0 the input itself between
//! the two values, 1 a constant (the first), 8 a curve between them. A
//! curve: u32 segment count, then segments ending at an x (the last at the
//! largest float), each a cubic `a x^3 + b x^2 + c x + d`: a segment with
//! flag 7 (0x18 bytes: flag, end, a, b, c, d) in x itself; with flag 10
//! (0x24: then its start and span) in its own 0..1.
//!
//! The volume's render method is a `light_volume` template: its base map
//! times the profile's colour, added to the frame at the map's alpha times
//! the profile's. The pixel shader multiplies no exposure; the vertex
//! shader multiplies the colour by the exposure a glow takes (the camera
//! FX tag's, scenario.rs) unless the blend mode is `multiply`.
//!
//! Halo 3's light volume vertex shader (MCC's compiled one) draws each
//! profile as a card about its point facing the camera, its long side
//! along the axis as the camera sees it: `lerp(thickness, profile length,
//! s)` long, where s is the sine of the angle between the view and the
//! axis (seen down the axis a card is a square of the thickness), and the
//! thickness across. Its alpha is the profile's times `(brightness ratio +
//! s (1 - brightness ratio)) / min(card length / (s x profile distance),
//! profiles)`: divided by how many cards overlap along the axis there, and
//! brighter by the ratio seen down the axis.

use crate::h3::bitmap::{self, Shader};
use crate::h3::{Cache, Group, Struct};

/// A light volume function, evaluated at a profile's place along it.
#[derive(Debug, Clone)]
pub enum Function {
    Constant(f32),
    Linear(f32, f32),
    Curve(f32, f32, Vec<Segment>),
}

/// One cubic segment of a curve, up to `end`; `span` is `Some((start,
/// width))` when the cubic takes the segment's own 0..1.
#[derive(Debug, Clone, Copy)]
pub struct Segment {
    pub end: f32,
    pub cubic: [f32; 4],
    pub span: Option<(f32, f32)>,
}

fn curve(data: &[u8]) -> Vec<Segment> {
    let f = |o: usize| data.get(o..o + 4).map(|b| f32::from_le_bytes(b.try_into().unwrap())).unwrap_or(0.0);
    let u = |o: usize| data.get(o..o + 4).map(|b| u32::from_le_bytes(b.try_into().unwrap())).unwrap_or(0);
    let count = u(0x20) as usize;
    let mut out = Vec::new();
    let mut at = 0x24;
    for _ in 0..count.min(16) {
        match data.get(at).copied() {
            Some(7) => {
                out.push(Segment { end: f(at + 4), cubic: [f(at + 8), f(at + 12), f(at + 16), f(at + 20)], span: None });
                at += 0x18;
            }
            Some(10) => {
                let span = (f(at + 24), f(at + 28));
                out.push(Segment { end: f(at + 4), cubic: [f(at + 8), f(at + 12), f(at + 16), f(at + 20)], span: Some(span) });
                at += 0x24;
            }
            _ => break,
        }
    }
    out
}

impl Function {
    pub(crate) fn read(data: &[u8], constant: f32) -> Function {
        let f = |o: usize| data.get(o..o + 4).map(|b| f32::from_le_bytes(b.try_into().unwrap())).unwrap_or(0.0);
        match data.first() {
            Some(0) => Function::Linear(f(4), f(8)),
            Some(1) => Function::Constant(f(4)),
            Some(8) => match curve(data) {
                s if s.is_empty() => Function::Linear(f(4), f(8)),
                s => Function::Curve(f(4), f(8), s),
            },
            _ => Function::Constant(constant),
        }
    }

    /// The function's 0..1 shape at `t` (a constant's is 1).
    pub(crate) fn shape(&self, t: f32) -> f32 {
        match self {
            Function::Constant(_) => 1.0,
            Function::Linear(..) => t,
            Function::Curve(_, _, segments) => {
                let s = segments.iter().find(|s| t <= s.end).or(segments.last()).expect("a curve has a segment");
                let x = match s.span {
                    Some((start, width)) if width > 0.0 => (t - start) / width,
                    _ => t,
                };
                let [a, b, c, d] = s.cubic;
                ((a * x + b) * x + c) * x + d
            }
        }
    }

    pub fn at(&self, t: f32) -> f32 {
        match self {
            Function::Constant(v) => *v,
            Function::Linear(lo, hi) | Function::Curve(lo, hi, _) => lo + (hi - lo) * self.shape(t),
        }
    }
}

/// A colour property: two colours and the function that blends them.
#[derive(Debug, Clone)]
pub struct Colour {
    pub first: [f32; 3],
    pub second: [f32; 3],
    pub blend: Function,
}

impl Colour {
    fn read(data: &[u8]) -> Colour {
        let c = |o: usize| [2, 1, 0].map(|k| data.get(o + k).copied().unwrap_or(255) as f32 / 255.0);
        let blend = match data.first() {
            Some(1) => Function::Constant(0.0),
            _ => Function::read(data, 0.0),
        };
        Colour { first: c(4), second: c(0x10), blend }
    }

    pub fn at(&self, t: f32) -> [f32; 3] {
        let t = t.clamp(0.0, 1.0);
        let w = match self.blend {
            Function::Constant(_) => 0.0,
            ref f => f.shape(t).clamp(0.0, 1.0),
        };
        std::array::from_fn(|k| self.first[k] + (self.second[k] - self.first[k]) * w)
    }
}

/// One light volume of a system.
#[derive(Debug, Clone)]
pub struct LightVolume {
    pub name: String,
    pub shader: Option<Shader>,
    pub length: f32,
    pub offset: f32,
    /// Profiles per world unit along the volume.
    pub density: f32,
    pub profile_length: f32,
    pub thickness: Function,
    pub colour: Colour,
    pub alpha: Function,
    pub intensity: Function,
    pub profiles: usize,
    /// How much brighter the volume is seen down its axis than across it.
    pub brightness_ratio: f32,
}

const PROPERTIES: usize = 0x4C;

fn property(e: Struct<'_>, k: usize) -> (&[u8], f32) {
    let o = PROPERTIES + k * 0x20;
    (e.data(o + 4), e.f32(o + 0x18))
}

/// Every light volume of a light volume system tag.
pub fn volumes(ltvl: Struct<'_>, name: &str) -> Vec<LightVolume> {
    ltvl.block(0, 0x17C)
        .iter()
        .map(|e| {
            let scalar = |k: usize| {
                let (d, c) = property(e, k);
                Function::read(d, c)
            };
            let length = scalar(0).at(0.0);
            let density = scalar(2).at(0.0);
            let stored = e.u32(0x154) as usize;
            let profiles = if stored > 0 { stored } else { (length * density).floor().max(1.0) as usize };
            LightVolume {
                name: e.sid(0).to_string(),
                shader: bitmap::render_method(e.at(4), "ltvl", name),
                length,
                offset: scalar(1).at(0.0),
                density,
                profile_length: scalar(3).at(0.0),
                thickness: scalar(4),
                colour: Colour::read(property(e, 5).0),
                alpha: scalar(6),
                intensity: scalar(7),
                profiles: profiles.clamp(1, 64),
                brightness_ratio: Some(e.f32(0x48)).filter(|r| r.is_finite() && *r > 0.0).unwrap_or(1.0),
            }
        })
        .collect()
}

/// A light volume system an object carries: where it sits in the object
/// (the marker's origin and its forward, the volume's axis) and its volumes.
pub struct Attached {
    pub tag: String,
    pub origin: [f32; 3],
    pub forward: [f32; 3],
    pub volumes: Vec<LightVolume>,
}

/// The light volumes an object tag's attached effects draw.
pub fn attached(object: Struct<'_>) -> Vec<Attached> {
    let mode = object.tagref(0x34).and_then(|h| h.root.tagref(0));
    let mut out = Vec::new();
    for a in object.block(0xBC, 0x20).iter() {
        let Some(effect) = a.tagref(0).filter(|t| t.group() == Group::new(b"effe")) else { continue };
        // A part plays at every instance of the marker its effect location
        // names (Guardian's mini lift: `fx_minilift_pad`, one per pad), else
        // of the attachment's marker, else at the object's origin along its
        // forward axis.
        let locations = effect.root.block(0x20, 0x0C);
        for event in effect.root.block(0x2C, 0x44).iter() {
            for part in event.block(0x20, 0x60).iter() {
                let Some(def) = part.tagref(0x10).filter(|t| t.group() == Group::new(b"ltvl")) else { continue };
                let named = usize::try_from(part.i16(0x04)).ok().and_then(|i| locations.get(i)).map(|l| l.sid(0)).unwrap_or("");
                // The part turns off its location by its own yaw and pitch
                // (Guardian's man cannon beam leans 22.5 degrees along the
                // launch) and moves by its offset in the location's frame.
                for loc in crate::h3::effect::location_frames(mode.as_ref(), named, a.sid(0x10)) {
                    let f = loc.part(part.f32(0x50), part.f32(0x54), part.vec3(0x44));
                    out.push(Attached {
                        tag: def.name().to_string(),
                        origin: f.origin,
                        forward: f.forward,
                        volumes: volumes(def.root, def.name()),
                    });
                }
            }
        }
    }
    out
}

/// A placed piece of effect scenery.
pub struct Placed {
    pub object: String,
    pub pos: [f32; 3],
    pub rot: [f32; 3],
    pub scale: f32,
    pub systems: Vec<Attached>,
    /// The particle systems its attached effects play (`effect`).
    pub particles: Vec<crate::h3::effect::Particles>,
}

/// The scenario's placed objects whose attached effects carry light
/// volumes or particle systems: its effect scenery, and its scenery and crates (block, element
/// size, palette, as `scenario.rs` reads them), whose tags attach effects
/// the same way. Guardian's mini lifts are crates whose attached effect
/// draws their rising blue glow. Machines are left out: their volumes would
/// have to move with them.
pub fn placements(cache: &Cache) -> Vec<Placed> {
    let Some(s) = cache.first(Group::new(b"scnr")) else { return Vec::new() };
    let mut out = Vec::new();
    for (block, size, palette) in [(0x1B0, 0x54, 0x1BC), (0xB4, 0xB4, 0xC0), (0x5BC, 0xB0, 0x5C8)] {
        place(s.root, block, size, palette, &mut out);
    }
    out
}

fn place(root: Struct<'_>, block: usize, size: usize, palette: usize, out: &mut Vec<Placed>) {
    let palette = root.block(palette, 0x10);
    for p in root.block(block, size).iter() {
        let Some(object) = usize::try_from(p.i16(0)).ok().and_then(|i| palette.get(i)).and_then(|e| e.tagref(0)) else { continue };
        let systems = attached(object.root);
        let particles = crate::h3::effect::attached_particles(object.root);
        if systems.is_empty() && particles.is_empty() {
            continue;
        }
        let scale = p.f32(0x20);
        out.push(Placed {
            object: object.name().to_string(),
            pos: p.vec3(0x08),
            rot: p.vec3(0x14),
            scale: if scale > 0.0 { scale } else { 1.0 },
            systems,
            particles,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seg7(end: f32, c: [f32; 4]) -> Vec<u8> {
        let mut v = vec![7, 0, 0, 0];
        for x in [end, c[0], c[1], c[2], c[3]] {
            v.extend(x.to_le_bytes());
        }
        v
    }

    /// Guardian's lift beam alpha: 1 at the base, 0 at the top, the two
    /// cubics meeting at 0.43.
    #[test]
    fn curve_segments_join() {
        let mut d = vec![8, 0x34, 0, 0];
        d.extend(0.0f32.to_le_bytes());
        d.extend(0.75f32.to_le_bytes());
        d.resize(0x1C, 0);
        d.extend(0x34u32.to_le_bytes());
        d.extend(2u32.to_le_bytes());
        d.extend(seg7(0.43, [-2.055, -1.13, 0.0, 1.0]));
        d.extend(seg7(f32::MAX, [0.0747, 1.632, -3.556, 1.849]));
        let f = Function::read(&d, 0.0);
        assert!((f.at(0.0) - 0.75).abs() < 1e-3);
        assert!(f.at(1.0).abs() < 1e-2);
        let (a, b) = (f.at(0.4299), f.at(0.4301));
        assert!((a - b).abs() < 1e-2, "{a} {b}");
    }
}
