//! Where an effect's parts and particle systems play: the frame of each
//! location an effect names, on the object that carries it.
//!
//! An effect location names a marker of the object's render model; every
//! instance of the marker plays the part. Two names are not markers but
//! vectors the engine makes at the effect's point: `up` (the world's up)
//! and `gravity` (down). Such a location's frame takes the vector as its
//! forward and, as its up, a fixed perpendicular of it: the axis-aligned
//! one that zeroes the vector's smallest component (for straight up, the
//! object's +y). Guardian's man cannon beam stands at `up` and pitches
//! 22.5 degrees towards that +y, which is the way the cannon launches.
//!
//! A part (or particle system) then turns off its location by its own yaw
//! and pitch (a part's at +0x50 and +0x54) and moves by its offset in the
//! location's frame.

use crate::h3::phantom::rotate;
use crate::h3::{Struct, Tag};

/// A frame in the object's space: origin and unit forward, left and up.
#[derive(Debug, Clone, Copy)]
pub struct Frame {
    pub origin: [f32; 3],
    pub forward: [f32; 3],
    pub left: [f32; 3],
    pub up: [f32; 3],
}

fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn unit(v: [f32; 3]) -> [f32; 3] {
    let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if l > 1e-6 { v.map(|c| c / l) } else { v }
}

/// The perpendicular the engine takes for a vector: the one in the plane
/// of the vector's two largest components.
fn perpendicular(v: [f32; 3]) -> [f32; 3] {
    let a = v.map(f32::abs);
    if a[0] <= a[1] && a[0] <= a[2] {
        [0.0, v[2], -v[1]]
    } else if a[1] <= a[2] {
        [-v[2], 0.0, v[0]]
    } else {
        [v[1], -v[0], 0.0]
    }
}

impl Frame {
    pub const IDENTITY: Frame = Frame { origin: [0.0; 3], forward: [1.0, 0.0, 0.0], left: [0.0, 1.0, 0.0], up: [0.0, 0.0, 1.0] };

    fn from_quaternion(origin: [f32; 3], q: [f32; 4]) -> Frame {
        Frame { origin, forward: rotate(q, [1.0, 0.0, 0.0]), left: rotate(q, [0.0, 1.0, 0.0]), up: rotate(q, [0.0, 0.0, 1.0]) }
    }

    /// A frame along `forward`, its up the engine's perpendicular of it.
    fn along(origin: [f32; 3], forward: [f32; 3]) -> Frame {
        let up = unit(perpendicular(forward));
        Frame { origin, forward, left: cross(up, forward), up }
    }

    /// A direction given in this frame, in the object's space.
    pub fn vector(&self, v: [f32; 3]) -> [f32; 3] {
        std::array::from_fn(|k| self.forward[k] * v[0] + self.left[k] * v[1] + self.up[k] * v[2])
    }

    /// A point given in this frame, in the object's space.
    pub fn point(&self, p: [f32; 3]) -> [f32; 3] {
        let v = self.vector(p);
        std::array::from_fn(|k| self.origin[k] + v[k])
    }

    /// The frame of a part turned off this one by its yaw and pitch and
    /// moved by its offset (both in this frame).
    pub fn part(&self, yaw: f32, pitch: f32, offset: [f32; 3]) -> Frame {
        let (sy, cy, sp, cp) = (yaw.sin(), yaw.cos(), pitch.sin(), pitch.cos());
        Frame {
            origin: self.point(offset),
            forward: self.vector([cp * cy, sy, sp * cy]),
            left: self.vector([-cp * sy, cy, -sp * sy]),
            up: self.vector([-sp, 0.0, cp]),
        }
    }
}

/// The frames a location plays at: every instance of the marker it names
/// (or `up` / `gravity`, at the attachment's marker), else the attachment's
/// marker, else the object's origin. Objects are taken as standing upright
/// (a yaw alone), so `up` is the object's +z.
pub fn location_frames(mode: Option<&Tag<'_>>, location: &str, attachment: &str) -> Vec<Frame> {
    let find = |name: &str| -> Vec<Frame> {
        mode.map(|m| crate::h3::phantom::marker_frames(m, name).into_iter().map(|(o, q)| Frame::from_quaternion(o, q)).collect())
            .unwrap_or_default()
    };
    let at = || find(attachment).first().map(|f| f.origin).unwrap_or([0.0; 3]);
    match location {
        "up" => return vec![Frame::along(at(), [0.0, 0.0, 1.0])],
        "gravity" => return vec![Frame::along(at(), [0.0, 0.0, -1.0])],
        _ => {}
    }
    let mut frames = if location.is_empty() { Vec::new() } else { find(location) };
    if frames.is_empty() {
        frames = find(attachment);
    }
    if frames.is_empty() {
        frames.push(Frame::IDENTITY);
    }
    frames
}

/// What a particle property comes to, as far as staging can bake it: a
/// constant, a value picked at random per particle between two ends, or a
/// curve over the particle's life (`AGE_SAMPLES` samples, birth to death).
#[derive(Debug, Clone, PartialEq)]
pub enum Prop {
    Const(f32),
    Random(f32, f32),
    Age(Vec<f32>),
}

pub const AGE_SAMPLES: usize = 32;

impl Prop {
    /// Its least and greatest values.
    pub fn range(&self) -> (f32, f32) {
        match self {
            Prop::Const(v) => (*v, *v),
            Prop::Random(a, b) => (a.min(*b), a.max(*b)),
            Prop::Age(s) => s.iter().fold((f32::MAX, f32::MIN), |(a, b), &v| (a.min(v), b.max(v))),
        }
    }

    /// Its value over the particle's life, `AGE_SAMPLES` samples (the
    /// middle of a random one).
    pub fn over_age(&self) -> Vec<f32> {
        match self {
            Prop::Age(s) => s.clone(),
            Prop::Const(v) => vec![*v; AGE_SAMPLES],
            Prop::Random(a, b) => vec![(a + b) / 2.0; AGE_SAMPLES],
        }
    }

    /// Its random ends (a constant's are both the constant; a curve's
    /// both 1, its shape going to the life curve).
    pub fn random(&self) -> (f32, f32) {
        match self {
            Prop::Const(v) => (*v, *v),
            Prop::Random(a, b) => (*a, *b),
            Prop::Age(_) => (1.0, 1.0),
        }
    }
}

/// What a particle state input is: the particle's age (0 at birth, 1 at
/// death), a random number fixed per particle, or a value staging takes
/// as fixed (the location's level of detail and the effect scales as 1,
/// the rest as 0).
enum StateKind {
    Age,
    Random,
    Fixed(f32),
}

fn state_kind(s: u8) -> StateKind {
    match s {
        0 => StateKind::Age,
        4..=10 | 16 | 21..=26 => StateKind::Random,
        11 | 13 | 14 | 19 => StateKind::Fixed(1.0),
        _ => StateKind::Fixed(0.0),
    }
}

fn by(state: u8, f: impl Fn(f32) -> f32) -> Prop {
    match state_kind(state) {
        StateKind::Age => Prop::Age((0..AGE_SAMPLES).map(|i| f(i as f32 / (AGE_SAMPLES - 1) as f32)).collect()),
        StateKind::Random => Prop::Random(f(0.0), f(1.0)),
        StateKind::Fixed(x) => Prop::Const(f(x)),
    }
}

/// A particle property at `o` (0x20 bytes: u8 input state, u8 range state,
/// u8 modifier, u8 modifier state, the function's data at +0x04, a
/// constant at +0x18, flags at +0x1C, bit 5 "take the constant"). A
/// function of type 1 picks between its two values by the range state;
/// a linear (0) or curve (8) one maps the input state between them. The
/// modifier (by the level of detail, 1 here) is left out.
fn prop(e: Struct<'_>, o: usize) -> Prop {
    if e.u8(o + 0x1C) & 0x20 != 0 {
        return Prop::Const(e.f32(o + 0x18));
    }
    let d = e.data(o + 4);
    let f = |k: usize| d.get(k..k + 4).map(|b| f32::from_le_bytes(b.try_into().unwrap())).unwrap_or(0.0);
    let (lo, hi) = (f(4), f(8));
    match d.first() {
        Some(1) => by(e.u8(o + 1), |x| lo + (hi - lo) * x),
        Some(0 | 8) => {
            let func = crate::h3::light_volume::Function::read(d, e.f32(o + 0x18));
            by(e.u8(o), |x| func.at(x))
        }
        _ => Prop::Const(e.f32(o + 0x18)),
    }
}

/// A colour property: its two colours (stored blue, green, red) and the
/// weight of the second, a property of the same kind.
fn colour(e: Struct<'_>, o: usize) -> ([f32; 3], [f32; 3], Prop) {
    let d = e.data(o + 4);
    let c = |k: usize| [2, 1, 0].map(|j| d.get(k + j).copied().unwrap_or(255) as f32 / 255.0);
    let weight = if e.u8(o + 0x1C) & 0x20 != 0 { Prop::Const(0.0) } else { prop(e, o) };
    (c(4), c(0x10), weight)
}

/// One emitter of a particle system, as staging bakes it.
#[derive(Debug, Clone)]
pub struct Emitter {
    /// Where it emits from and the way it emits along, in the object's
    /// space (world units).
    pub origin: [f32; 3],
    pub direction: [f32; 3],
    /// Particles a second.
    pub rate: f32,
    /// Seconds.
    pub life: (f32, f32),
    /// World units a second.
    pub speed: (f32, f32),
    /// Self-acceleration range in object space (world units / s^2, effe emitter +0x188).
    pub accel: ([f32; 3], [f32; 3]),
    /// World units.
    pub size: (f32, f32),
    /// The size over the particle's life (times `size`).
    pub size_over_age: Vec<f32>,
    /// How far from the emitter's axis particles start (world units).
    pub radius: (f32, f32),
    /// How far off the axis particles head (degrees).
    pub cone: (f32, f32),
    /// The particle's colour and alpha over its life.
    pub tint: Vec<[f32; 3]>,
    pub alpha_over_age: Vec<f32>,
    /// The alpha's random ends.
    pub alpha: (f32, f32),
}

/// A particle system an object's attached effect plays.
#[derive(Debug, Clone)]
pub struct Particles {
    /// The particle tag (`prt3`).
    pub tag: String,
    pub shader: Option<crate::h3::bitmap::Shader>,
    /// The particle's billboard style (prt3 +0x14): 0 facing the camera,
    /// 2 along its direction of travel, turned about it to the camera.
    pub billboard: u16,
    /// The particle tag's own colour and intensity.
    pub colour: [f32; 3],
    pub intensity: f32,
    /// Its width over its height (the particle tag's aspect ratio).
    pub aspect: f32,
    /// The sprite's rectangle in sizes (prt3 +0x17C, the first of its float4
    /// block): left, bottom, width, height. A card corner (cx, cy) in 0..1
    /// sits at (left + cx width) aspect sizes along the card's x and
    /// (bottom + cy height) along its y, so a size is a half-height:
    /// [-1, -1, 2, 2] is a square two sizes across, [-2, -1, 4, 2] a beam
    /// twice as long as it is wide, and [-0.6, -1, 4, 2] a streak that runs
    /// ahead of the particle.
    pub sprite: [f32; 4],
    /// The sprite's frame in the bitmap (prt3 +0x188, the second float4: u,
    /// v, width, height; the first holds the count).
    pub frame: [f32; 4],
    pub emitters: Vec<Emitter>,
}

/// An emitter (0x2F0 bytes). Its properties: emitter offset +0x18 and
/// direction +0x50 (0x38 each, a property and its start and end vectors),
/// then 0x20 each: emission radius +0x88, angle +0xA8, axis angle +0xC8,
/// starting count +0xE8, most +0x108, rate +0x128, lifespan +0x148; self
/// acceleration +0x188 (0x38); velocity +0x1C0, rotation +0x1E0, angular
/// velocity +0x200, size +0x220, scale +0x240, tint +0x260, alpha +0x280.
fn emitter(e: Struct<'_>, frame: &Frame) -> Option<Emitter> {
    let rate = prop(e, 0x128).range().1;
    if !(rate > 0.0) {
        return None;
    }
    let offset = e.vec3(0x18 + 0x20);
    let dir = e.vec3(0x50 + 0x20);
    let dir = if dir.iter().all(|v| *v == 0.0) { [1.0, 0.0, 0.0] } else { dir };
    let size = prop(e, 0x220);
    let scale = prop(e, 0x240);
    let (size_lo, size_hi) = size.random();
    // The size's and the scale's life curves together, as one curve.
    let shape: Vec<f32> = size.over_age().iter().zip(scale.over_age()).map(|(a, b)| a * b).collect();
    let peak = shape.iter().copied().fold(0.0f32, f32::max).max(1e-6);
    let mid = |p: &Prop| {
        let (a, b) = p.random();
        (a + b) / 2.0
    };
    let size_over_age: Vec<f32> = shape.iter().map(|v| v / peak).collect();
    let k = peak / mid(&size).max(1e-6) / mid(&scale).max(1e-6);
    let (c1, c2, w) = colour(e, 0x260);
    let alpha = prop(e, 0x280);
    let tint = w.over_age().iter().map(|&w| std::array::from_fn(|j| c1[j] + (c2[j] - c1[j]) * w.clamp(0.0, 1.0))).collect();
    // Self-acceleration (+0x188, 0x38 bytes: Prop weight + start/end vec3).
    let acc_lo_raw = e.vec3(0x188 + 0x20);
    let acc_hi_raw = e.vec3(0x188 + 0x2C);
    let acc_prop = prop(e, 0x188);
    let lerp3 = |a: [f32; 3], b: [f32; 3], t: f32| -> [f32; 3] {
        let t = t.clamp(0.0, 1.0);
        [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
    };
    let (acc_t0, acc_t1) = match &acc_prop {
        Prop::Const(t) => (*t, *t),
        Prop::Random(a, b) => (*a, *b),
        Prop::Age(s) => {
            let m = s.iter().sum::<f32>() / s.len().max(1) as f32;
            (0.0, m.clamp(0.0, 1.0))
        }
    };
    let acc_v0 = lerp3(acc_lo_raw, acc_hi_raw, acc_t0);
    let acc_v1 = lerp3(acc_lo_raw, acc_hi_raw, acc_t1);
    let accel = (frame.vector(acc_v0), frame.vector(acc_v1));
    Some(Emitter {
        origin: frame.point(offset),
        direction: unit(frame.vector(dir)),
        rate,
        life: prop(e, 0x148).random(),
        speed: prop(e, 0x1C0).random(),
        accel,
        size: (size_lo * mid(&scale) * k, size_hi * mid(&scale) * k),
        size_over_age,
        radius: prop(e, 0x88).random(),
        cone: prop(e, 0xC8).random(),
        tint,
        alpha_over_age: match &alpha {
            Prop::Age(s) => s.clone(),
            _ => vec![1.0; AGE_SAMPLES],
        },
        alpha: alpha.random(),
    })
}

/// Element `i` of a block of float4 at `off`, when it is there and has some
/// width and height.
fn rect(s: Struct<'_>, off: usize, i: usize) -> Option<[f32; 4]> {
    let e = s.block(off, 0x10).get(i)?;
    let r = [e.f32(0), e.f32(4), e.f32(8), e.f32(12)];
    (r.iter().all(|v| v.is_finite()) && r[2] > 0.0 && r[3] > 0.0).then_some(r)
}

/// The particle systems an object tag's attached effects play, each at
/// every frame of its location. A system (0x5C bytes): its particle tag
/// at +0x04, location index +0x14, emitters at +0x4C. Only emitters that
/// emit continuously (a rate above 0) are read: an effect scenery's or a
/// crate's effect loops.
pub fn attached_particles(object: Struct<'_>) -> Vec<Particles> {
    use crate::h3::Group;
    let mode = object.tagref(0x34).and_then(|h| h.root.tagref(0));
    let mut out = Vec::new();
    for a in object.block(0xBC, 0x20).iter() {
        let Some(effect) = a.tagref(0).filter(|t| t.group() == Group::new(b"effe")) else { continue };
        let locations = effect.root.block(0x20, 0x0C);
        for event in effect.root.block(0x2C, 0x44).iter() {
            for system in event.block(0x38, 0x5C).iter() {
                let Some(particle) = system.tagref(0x04).filter(|t| t.group() == Group::new(b"prt3")) else { continue };
                let p = particle.root;
                let named = usize::try_from(system.u32(0x14) as i32).ok().and_then(|i| locations.get(i)).map(|l| l.sid(0)).unwrap_or("");
                // The particle tag's colour (+0x9C), intensity (+0xBC) and
                // aspect ratio (+0x7C) as their middles.
                let (pc, _, _) = colour(p, 0x9C);
                // Over the life on average (a light beam's aspect runs 1 to
                // 2 as it ages).
                let mean = |v: Prop| {
                    let s = v.over_age();
                    let m = s.iter().sum::<f32>() / s.len().max(1) as f32;
                    (m, m)
                };
                let intensity = mean(prop(p, 0xBC));
                let aspect = mean(prop(p, 0x7C));
                for frame in location_frames(mode.as_ref(), named, a.sid(0x10)) {
                    let emitters: Vec<Emitter> = system.block(0x4C, 0x2F0).iter().filter_map(|e| emitter(e, &frame)).collect();
                    if emitters.is_empty() {
                        continue;
                    }
                    out.push(Particles {
                        tag: particle.name().to_string(),
                        shader: crate::h3::bitmap::render_method(p.at(0x3C), "prt3", particle.name()),
                        billboard: p.u16(0x14),
                        colour: pc,
                        intensity: (intensity.0 + intensity.1) / 2.0,
                        aspect: (aspect.0 + aspect.1) / 2.0,
                        sprite: rect(p, 0x17C, 0).unwrap_or([-1.0, -1.0, 2.0, 2.0]),
                        frame: rect(p, 0x188, 1)
                            .filter(|r| r[0] >= 0.0 && r[1] >= 0.0 && r[0] + r[2] <= 1.01 && r[1] + r[3] <= 1.01)
                            .unwrap_or([0.0, 0.0, 1.0, 1.0]),
                        emitters,
                    });
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Guardian's man cannon: `up`, pitched 22.5 degrees, leans along +y.
    #[test]
    fn up_pitches_towards_plus_y() {
        let f = location_frames(None, "up", "")[0].part(0.0, 22.5f32.to_radians(), [0.0; 3]);
        assert!((f.forward[1] - 22.5f32.to_radians().sin()).abs() < 1e-5, "{:?}", f.forward);
        assert!(f.forward[0].abs() < 1e-5 && f.forward[2] > 0.9);
    }
}
