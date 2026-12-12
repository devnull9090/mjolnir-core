//! The lights placed objects carry: a `ligh` tag among an object tag's
//! attachments, shining from the attachment's marker. Sandbox's two base
//! lights are crates with a null model whose one attachment is a light,
//! red at one base and blue at the other; nothing else on that map lights
//! the faces of the Forge blocks turned towards them.
//!
//! Measured on sandbox, guardian and bunkerworld (MCC). An object tag's
//! attachments are at +0xBC (0x20 each: the reference, the marker's string
//! id at 0x10, the string ids of the object functions that scale it at 0x18
//! and 0x1C). A light (`ligh`):
//!
//! | offset | field |
//! |---|---|
//! | 0x00 | u32 flags |
//! | 0x04 | i16 type (0 a sphere, 1 a frustum) |
//! | 0x08 | f32 radius (world units) |
//! | 0x0C | f32 near distance |
//! | 0x10 | f32 far distance |
//! | 0x14 | f32 field of view (radians) |
//! | 0x18 | colour: 0x24 (an input's string id first, function data at 0x10) |
//! | 0x3C | intensity: the same |
//! | 0x60 | gel bitmap reference |
//! | 0x70 | f32 simple light intensity, exponent 0x74, diffuse 0x78 |
//! | 0x7C | f32 duration (seconds; 0 for a light that stays) |
//!
//! A light whose flags leave bit 0 clear is one of the engine's simple
//! lights, drawn in the surface's own pass (MCC's compiled pixel shaders
//! loop over them) and added to the lightmap's light over pi before the
//! albedo: with C the colour times the intensity, s the simple light
//! intensity, R the radius and d the distance (nothing at R or beyond),
//!
//! `C (R^2 - d^2) / (R^2 (s + d^2)) max(N.L, 0.05)`
//!
//! and for a sphere no cone. It casts no shadow. Sandbox's red light gives
//! 25 at one world unit, 5 at three and a half at ten.
//!
//! Function data as `light_volume` reads it: u8 type (1 a constant), then a
//! scalar's value at 0x04, or a colour's bytes blue, green, red at 0x04.
//! Sandbox's red light: flags 0, a sphere of radius 100, colour 255 39 11,
//! intensity 50, no gel.

use serde_json::{json, Value};

use crate::h3::{Group, Struct};

/// One light an object tag attaches, in the object's own space.
#[derive(Debug, Clone)]
pub struct Light {
    pub tag: String,
    pub marker: String,
    pub origin: [f32; 3],
    pub forward: [f32; 3],
    pub flags: u32,
    /// 0 a sphere, 1 a frustum.
    pub kind: i16,
    pub radius: f32,
    pub near: f32,
    pub far: f32,
    pub field_of_view: f32,
    /// As the tag stores it, 0 to 1 a channel.
    pub colour: [f32; 3],
    pub intensity: f32,
    /// The simple light intensity: the distance squared at which the light
    /// has halved.
    pub simple: f32,
}

/// A simple light where it stands in the world.
#[derive(Debug, Clone, Copy)]
pub struct Simple {
    pub pos: [f32; 3],
    /// Colour times intensity.
    pub colour: [f32; 3],
    pub radius: f32,
    pub simple: f32,
}

impl Simple {
    /// The light a surface at `p` facing `n` takes from it, on the scale
    /// of the lightmap's irradiance (the engine adds it to that over pi).
    pub fn irradiance(&self, p: [f32; 3], n: [f32; 3]) -> [f32; 3] {
        let to = [self.pos[0] - p[0], self.pos[1] - p[1], self.pos[2] - p[2]];
        let d2 = to[0] * to[0] + to[1] * to[1] + to[2] * to[2];
        let r2 = self.radius * self.radius;
        if d2 >= r2 || r2 <= 0.0 {
            return [0.0; 3];
        }
        let d = d2.sqrt().max(1e-6);
        let facing = ((to[0] * n[0] + to[1] * n[1] + to[2] * n[2]) / d).max(0.05);
        let reach = ((r2 - d2) / (r2 * (self.simple + d2))).min(1.0 / self.simple.max(1e-6));
        self.colour.map(|c| std::f32::consts::PI * c * reach * facing)
    }
}

/// The simple sphere lights the scenario's scenery and crates carry, in
/// the world. A simple frustum light's cone is not staged. Machines are left out: theirs would have to move with them.
pub fn placed(cache: &crate::h3::Cache) -> Vec<Simple> {
    let Some(s) = cache.first(Group::new(b"scnr")) else { return Vec::new() };
    let mut out = Vec::new();
    for (block, size, palette) in [(0xB4usize, 0xB4usize, 0xC0usize), (0x5BC, 0xB0, 0x5C8)] {
        let palette = s.root.block(palette, 0x10);
        for p in s.root.block(block, size).iter() {
            let Some(object) = usize::try_from(p.i16(0)).ok().and_then(|i| palette.get(i)).and_then(|e| e.tagref(0)) else { continue };
            let (pos, rot) = (p.vec3(0x08), p.vec3(0x14));
            for l in attached(object.root).0.iter().filter(|l| l.is_simple() && l.kind == 0) {
                let o = turn(rot, l.origin);
                out.push(Simple {
                    pos: [pos[0] + o[0], pos[1] + o[1], pos[2] + o[2]],
                    colour: l.colour.map(|c| c * l.intensity),
                    radius: l.radius,
                    simple: l.simple,
                });
            }
        }
    }
    out
}

/// A vector in a placement's frame, in the world's: its yaw about z, then
/// its pitch and roll about the world's y and x (as
/// tools/level/merge_ce_scene.py `ce_rotation` turns the placed models).
fn turn(rot: [f32; 3], v: [f32; 3]) -> [f32; 3] {
    let (sy, cy) = rot[0].sin_cos();
    let (sp, cp) = rot[1].sin_cos();
    let (sr, cr) = rot[2].sin_cos();
    let a = [cy * v[0] - sy * v[1], sy * v[0] + cy * v[1], v[2]];
    let b = [cp * a[0] - sp * a[2], a[1], sp * a[0] + cp * a[2]];
    [b[0], cr * b[1] - sr * b[2], sr * b[1] + cr * b[2]]
}

impl Light {
    /// One of the engine's simple lights: flag bit 0 (a light with a pass
    /// of its own) clear. A sphere with the bit set is drawn by neither.
    pub fn is_simple(&self) -> bool {
        self.flags & 1 == 0
    }

    /// The placement vocabulary's light (tools/level/merge_ce_scene.py
    /// `write_lights`), with Halo 3's own fields under `h3`.
    pub fn json(&self) -> Value {
        json!({
            "tag_path": self.tag, "marker": self.marker, "offset": self.origin, "direction": self.forward,
            "color_rgb": self.colour, "intensity": self.intensity, "radius": self.radius,
            "falloff_angle": self.field_of_view, "cutoff_angle": self.field_of_view,
            "h3": {"type": self.kind, "flags": self.flags, "near": self.near, "far": self.far, "simple": self.simple},
        })
    }
}

/// A light property's value when nothing drives it: its function a
/// constant, or any function with no input named.
fn constant(l: Struct<'_>, at: usize) -> Option<&[u8]> {
    let data = l.data(at + 0x10);
    (data.len() >= 8 && (data[0] == 1 || l.u32(at) == 0)).then_some(data)
}

/// The lights an object tag attaches that shine for as long as the object
/// stands: a light with a duration is an effect's flash, and one whose
/// colour or intensity follows an object function (a vehicle's engine
/// glow) has no one value to stage. The second count is of those left out.
pub fn attached(object: Struct<'_>) -> (Vec<Light>, usize) {
    let mode = object.tagref(0x34).and_then(|h| h.root.tagref(0));
    let (mut out, mut left) = (Vec::new(), 0);
    for a in object.block(0xBC, 0x20).iter() {
        let Some(light) = a.tagref(0).filter(|t| t.group() == Group::new(b"ligh")) else { continue };
        let l = light.root;
        // The attachment names the object functions that scale it (0x18 and
        // 0x1C): a headlight's "headlights", a muzzle's "illumination".
        if a.u32(0x18) != 0 || a.u32(0x1C) != 0 {
            left += 1;
            continue;
        }
        let (Some(colour), Some(intensity)) = (constant(l, 0x18), constant(l, 0x3C)) else {
            left += 1;
            continue;
        };
        if l.f32(0x7C) > 0.0 {
            left += 1;
            continue;
        }
        let marker = a.sid(0x10);
        let mut frames = mode.as_ref().map(|m| crate::h3::phantom::marker_frames(m, marker)).unwrap_or_default();
        if frames.is_empty() {
            frames.push(([0.0; 3], [0.0, 0.0, 0.0, 1.0]));
        }
        for (origin, q) in frames {
            out.push(Light {
                tag: light.name().to_string(),
                marker: marker.to_string(),
                origin,
                forward: crate::h3::phantom::rotate(q, [1.0, 0.0, 0.0]),
                flags: l.u32(0x00),
                kind: l.i16(0x04),
                radius: l.f32(0x08),
                near: l.f32(0x0C),
                far: l.f32(0x10),
                field_of_view: l.f32(0x14),
                colour: [colour[6], colour[5], colour[4]].map(|b| b as f32 / 255.0),
                intensity: f32::from_le_bytes(intensity[4..8].try_into().unwrap()),
                simple: l.f32(0x70),
            });
        }
    }
    (out, left)
}
