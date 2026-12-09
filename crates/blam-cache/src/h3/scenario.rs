//! Scenario placements.
//!
//! A Halo 3 multiplayer scenario has no netgame flag or netgame equipment
//! blocks. Everything a game type needs is an ordinary placed object:
//! spawn points and respawn zones are scenery, flag stands, bomb plants,
//! hills, territories, oddball spawns and teleporters are crates, and
//! pickups are placed weapons and equipment. What an object *is* comes from
//! the multiplayer block of its own tag, and each placement ends with a
//! small multiplayer record (team, spawn order, timers, teleporter channel,
//! area shape). [`placements`] reads both and writes the `placement.json`
//! vocabulary the Halo 2 stager writes, so the level tools read it unchanged.
//!
//! Measured on the installed MCC maps (guardian, zanzibar, sandbox, snowbound,
//! riverworld; all values little-endian, blocks 12 bytes, tag references 16):
//!
//! Scenario root: i16 map type at 0 (1 multiplayer); structure BSPs +0x18
//! (0x6C each: `sbsp` reference at 0, a design tag at 0x10, cubemap bitmaps
//! at 0x48, wind at 0x58); sky objects +0x34 (a `scen` reference at 0);
//! object names +0xA8 (0x24 each, a 32-byte name first); then per object
//! type a placement block and a palette block (16-byte references):
//!
//! | type | placements | size | palette | multiplayer record |
//! |---|---|---|---|---|
//! | scenery | +0xB4 | 0xB4 | +0xC0 | +0x80 |
//! | vehicles | +0xE4 | 0xA8 | +0xF0 | +0x74 |
//! | equipment | +0xFC | 0x8C | +0x108 | +0x58 |
//! | weapons | +0x114 | 0xA8 | +0x120 | +0x74 |
//! | machines | +0x138 | 0x88 | +0x144 | none |
//! | crates | +0x5BC | 0xB0 | +0x5C8 | +0x7C |
//!
//! Every placement opens the same way: i16 palette index, i16 object name
//! index, u32 flags, position at 0x08, rotation (yaw, pitch, roll, radians)
//! at 0x14, scale at 0x20 (0 means 1).
//!
//! The placement's multiplayer record (0x34): i32 symmetry (0 any game, 1
//! symmetric games only, 2 asymmetric only), u16 game flags at 0x04 (0 on
//! nearly every placement: the object's own apply), u16 team at 0x06 (0
//! defenders, 1 attackers, 8 neutral), i8 spawn order at 0x08, u8 minimum
//! and i8 maximum count at 0x09 and 0x0A, i16 spawn time at 0x0C (seconds),
//! u16 abandon time at 0x0E, i8 area shape at 0x11, u8 teleporter channel
//! at 0x12 (sandbox's linked pair share 25), area width, length, height and
//! depth at 0x20..0x30.
//!
//! An object tag (any type): model (`hlmt`) reference at +0x34, whose render
//! model, collision model and physics model references are at 0x00, 0x10
//! and 0x30; multiplayer block at +0xE0 (one element): u16 game flags (bit 0
//! CTF, 1 Slayer, 2 Oddball, 3 King, 4 Juggernaut, 5 Territories, 6 Assault,
//! 7 VIP, 8 Infection; 0 = every game: read off the per-game spawn points'
//! tags), i8 type at 0x02, i16 flags at 0x04 (bit 0 on every spawn point,
//! zone and goal marker, never on a pickup or teleporter: drawn in the
//! editor only; bit 1 on the initial spawn points and not the plain respawn
//! point), i8 area shape at 0x06, i16 spawn time at 0x08, u16 abandon time
//! at 0x0A, area width, length, height, depth from 0x0C. Types seen: 1
//! weapon, 4 powerup, 6 land vehicle, 8 flying vehicle, 9 two-way
//! teleporter, 10 sender, 11 receiver, 12 spawn point, 13 respawn zone, 15
//! flag (or bomb) spawn; the rest of the numbering (2 grenade, 5 equipment,
//! 7 heavy vehicle, 14 oddball spawn, 17 flag return or bomb goal, 18 hill,
//! 19 infection haven, 20 territory, 21 VIP boundary, 22 VIP destination,
//! 23 juggernaut destination) is from the engine's own enumeration, and the
//! tags on these maps agree with it wherever a tag's role is plain.
//!
//! Also in the root: starting profiles +0x240 (0x58 each: name, primary
//! weapon reference at 0x28 with rounds at 0x38, secondary at 0x3C, grenade
//! counts as bytes at 0x50), decals +0x348 (0x24 each) with their palette at
//! +0x354 (not staged yet), the atmosphere (`skya`) reference at +0x680 and
//! the lightmap (`sLdT`) reference at +0x6AC, whose block at +0x04 holds one
//! `Lbsp` reference per structure BSP. The Forge palettes at +0x1E0..+0x228
//! (0x1C each: reference, name, budget) are not read.

use std::collections::BTreeMap;

use serde_json::{json, Value};

use crate::h3::{Cache, Group, Struct, Tag};
use crate::mp_props::{
    decode_h3_game_modes, validate_teleporter_channels, TeleporterEndpoint,
    TeleporterPairDescriptor, TeleporterRole,
};
use crate::Error;

/// Each structure BSP's `sbsp` tag, with its `Lbsp` lightmap tag when the
/// scenario's lightmap names one for it.
pub fn structure_bsps(cache: &Cache) -> Vec<(Tag<'_>, Option<Tag<'_>>)> {
    let Some(scnr) = cache.first(Group::new(b"scnr")) else { return Vec::new() };
    let lightmaps = scnr.root.tagref(0x6AC).map(|l| l.root.block(0x04, 0x10));
    scnr.root
        .block(0x18, 0x6C)
        .iter()
        .enumerate()
        .filter_map(|(i, b)| {
            let sbsp = b.tagref(0x00)?;
            let lbsp = lightmaps.and_then(|l| l.get(i)).and_then(|r| r.tagref(0x00));
            Some((sbsp, lbsp))
        })
        .collect()
}

/// Decode Halo 3 `scnr + 0x00` `i16` map type into canonical manifest string.
pub fn map_type_name(cache: &Cache) -> &'static str {
    let raw = cache.first(Group::new(b"scnr")).map(|s| s.root.i16(0));
    match raw {
        Some(0) => "Campaign",
        Some(2) => "UI",
        _ => "Multiplayer",
    }
}

/// Build canonical `bsp/clusters_{bsp_idx}.json` for a Halo 3 `sbsp`.
/// Verified on live MCC `guardian.map`:
/// `sbsp + 0x07C` portals (stride `0x28`: `back @ 0`, `front @ 2`, `plane_idx @ 4`,
/// `centroid @ 8`, `bounding_radius @ 0x14`, `flags @ 0x18`, `vertices @ 0x1C` stride `12`),
/// `sbsp + 0xC4` clusters (stride `0x118`: bounds `0..0x18`, `sound_idx: i16 @ 0x1C`,
/// `portals @ 0x3C` stride `2`), `sbsp + 0x118` sound palette (`snde @ 4`, `lsnd @ 0x1C`).
pub fn extract_clusters_json(sbsp: &Tag<'_>, bsp_idx: usize) -> Value {
    let palette: Vec<(Option<String>, Option<String>)> = sbsp
        .root
        .block(0x118, 0x54)
        .iter()
        .map(|p| {
            let snde = p.tagref(0x04).filter(|t| t.group().name() == "snde").map(|t| t.name().to_string());
            let lsnd = p.tagref(0x1C).filter(|t| t.group().name() == "lsnd").map(|t| t.name().to_string());
            (lsnd, snde)
        })
        .collect();

    let portals: Vec<Value> = sbsp
        .root
        .block(0x07C, 0x28)
        .iter()
        .enumerate()
        .map(|(pi, pt)| {
            let back = pt.i16(0);
            let front = pt.i16(2);
            let centroid = pt.vec3(0x08);
            let rad = if pt.f32(0x14).is_finite() { pt.f32(0x14).max(0.0) } else { 0.0 };
            let mut pmin = [f32::INFINITY; 3];
            let mut pmax = [f32::NEG_INFINITY; 3];
            let mut any_v = false;
            for v in pt.block(0x1C, 12).iter() {
                let p = v.vec3(0);
                if p.iter().all(|c| c.is_finite()) {
                    any_v = true;
                    for k in 0..3 {
                        pmin[k] = pmin[k].min(p[k]);
                        pmax[k] = pmax[k].max(p[k]);
                    }
                }
            }
            if !any_v {
                pmin = [centroid[0] - rad, centroid[1] - rad, centroid[2] - rad];
                pmax = [centroid[0] + rad, centroid[1] + rad, centroid[2] + rad];
            }
            json!({
                "index": pi,
                "bsp_index": bsp_idx,
                "cluster_a": back,
                "cluster_b": front,
                "plane_index": pt.u32(0x04) as i32,
                "centroid": centroid,
                "bounding_radius": rad,
                "flags": pt.u32(0x18),
                "bounds_min": pmin,
                "bounds_max": pmax,
            })
        })
        .collect();

    let clusters: Vec<Value> = sbsp
        .root
        .block(0xC4, 0x118)
        .iter()
        .enumerate()
        .map(|(ci, c)| {
            let b: Vec<f32> = (0..6).map(|k| c.f32(4 * k)).collect();
            let valid_b = b.iter().all(|v| v.is_finite() && v.abs() < 1.0e6);
            let (bg, senv) = usize::try_from(c.i16(0x1C))
                .ok()
                .and_then(|u| palette.get(u).cloned())
                .unwrap_or((None, None));
            let c_portals: Vec<u16> = c.block(0x03C, 2).iter().map(|p| p.u16(0)).collect();
            let mut item = json!({
                "index": ci,
                "bsp_index": bsp_idx,
                "portals": c_portals,
                "background_sound": bg,
                "sound_environment": senv,
            });
            if valid_b {
                item["bounds_min"] = json!([b[0], b[2], b[4]]);
                item["bounds_max"] = json!([b[1], b[3], b[5]]);
            }
            item
        })
        .collect();

    json!({
        "bsp_index": bsp_idx,
        "bsp": format!("bsp_{bsp_idx}"),
        "cluster_count": clusters.len(),
        "clusters": clusters,
        "portals": portals,
    })
}

/// Extract Halo 3 scenario `zone_sets` (`scnr + 0x040`, stride `0x2C`:
/// `name_sid @ +0x00`, `design_mask: u32 @ +0x04`), defaulting `bsp_indices` to
/// all loaded BSPs when the map is single-BSP or no bitmask override is encoded.
pub fn extract_zone_sets(
    cache: &Cache,
    bsp_count: usize,
) -> Option<(Vec<Value>, usize, Vec<Value>)> {
    let scnr = cache.first(Group::new(b"scnr"))?;
    let blk = scnr.root.block(0x040, 0x2C);
    if blk.count == 0 || bsp_count == 0 {
        return None;
    }
    let all_mask: u64 = if bsp_count >= 64 { u64::MAX } else { (1u64 << bsp_count) - 1 };
    let sets: Vec<Value> = blk
        .iter()
        .enumerate()
        .map(|(i, e)| {
            let name = Some(e.sid(0x00))
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .unwrap_or_else(|| if i == 0 { "default".to_string() } else { format!("zone_set_{i}") });
            let bsp_mask = if i == 0 && bsp_count == 1 { 1u64 } else { all_mask };
            let bsp_indices = crate::ir::legacy::expand_bsp_indices(bsp_mask, bsp_count);
            let design_mask = u64::from(e.u32(0x04));
            json!({
                "index": i,
                "name": name,
                "bsp_mask": bsp_mask,
                "bsp_indices": bsp_indices,
                "design_mask": design_mask,
            })
        })
        .collect();
    Some((sets, 0, Vec::new()))
}

/// The scenario's atmosphere (`skya`) tag.
pub fn atmosphere(cache: &Cache) -> Option<Tag<'_>> {
    cache.first(Group::new(b"scnr"))?.root.tagref(0x680)
}

/// The atmosphere's first setting's fog as the sky entry's `outdoor_fog`
/// (the Halo 2 stager's vocabulary, read by tools/level/gen_ce_level.py and
/// ce_material_spec.py), and its fields as `h3_atmosphere`; the sun is
/// [`sun`]'s.
///
/// `skya`: settings block at 0x34 (0xA4 each): flags, name 0x04, sun pitch
/// 0x08 and yaw 0x0C (degrees), colour 0x10, intensity 0x1C, sea level
/// 0x20, Rayleigh and Mie height scales 0x24/0x28 and multipliers
/// 0x2C/0x30, sun phase 0x34, desaturation 0x38, distance bias 0x3C,
/// maximum fog thickness 0x40, Rayleigh and Mie coefficients 0x44/0x50
/// (per world unit), sheet density 0x74, wind 0x80, weather effect 0x8C.
///
/// The fog is the engine's scattering for a surface at the height players
/// stand at (`height`): the Rayleigh coefficient thins by e^(-h / its
/// height scale) and the Mie one by e^(-h / its own), h the height above
/// the sea level (never below it). The stored coefficients already carry
/// the multipliers: Zanzibar's three settings give one coefficient over
/// multiplier. The distance bias moves where the fog starts (Guardian's
/// -20 leaves the first 20 world units clear), and the fog is opaque (5%
/// left) 3 / the luminance of the summed coefficient further on. Its
/// colour is what the engine scatters in where the fog is whole, seen
/// across the sun (phase angle 90 degrees): the sun's colour (the tag's
/// colour brought to the tag's intensity as luminance) times the Rayleigh
/// and Mie colour terms (0x5C, 0x68) by their phases, over the summed
/// coefficients; linear, clamped to 1 and given in display (gamma 2.2)
/// terms as the Halo 2 fog colours are. Thin air (opaque past 2000 world
/// units) gives no fog. The maximum density stays below the
/// generator's full-density case so the sky dome is not painted over.
/// Halo 3 fogs its sky object as well (`fogs_sky`), at most the density of
/// the air column straight above the player (`sky_density`).
fn atmosphere_entry(cache: &Cache, height: f32, entry: &mut Value) {
    let Some(skya) = atmosphere(cache) else { return };
    let Some(s) = skya.root.block(0x34, 0xA4).get(0) else { return };
    let (pitch, yaw) = (s.f32(0x08), s.f32(0x0C));
    let color = s.vec3(0x10);
    let sea = s.f32(0x20);
    let h = (height - sea).max(0.0);
    let thin = |scale: f32| if scale > 0.0 { (-h / scale).exp() } else { 1.0 };
    let (rayleigh, mie) = (s.vec3(0x44), s.vec3(0x50));
    let (kr, km) = (thin(s.f32(0x24)), thin(s.f32(0x28)));
    let beta: [f32; 3] = std::array::from_fn(|k| rayleigh[k] * kr + mie[k] * km);
    let luma = 0.2126 * beta[0] + 0.7152 * beta[1] + 0.0722 * beta[2];
    let start = (-s.f32(0x3C)).max(0.0);
    let opaque = if luma > 0.0 { start + 3.0 / luma } else { f32::INFINITY };
    let y = 0.2126 * color[0] + 0.7152 * color[1] + 0.0722 * color[2];
    let sun = color.map(|c| if y > 0.0 { c * s.f32(0x1C) / y } else { 0.0 });
    let (rayleigh_colour, mie_colour) = (s.vec3(0x5C), s.vec3(0x68));
    let g = s.f32(0x34);
    let mie_phase = (1.0 - g * g) / (1.0 + g).max(1e-3).powf(1.5);
    let fog_colour: [f32; 3] = std::array::from_fn(|k| {
        let total = rayleigh[k] + mie[k];
        let lin = if total > 0.0 { sun[k] * (rayleigh_colour[k] + mie_colour[k] * mie_phase) / total } else { 0.0 };
        (lin.clamp(0.0, 1.0)).powf(1.0 / 2.2)
    });
    // The sky object is fogged too, but the air thins upward: what lies
    // between the player and the sky is the column above them, each
    // coefficient times its height scale. Straight up is the least of it,
    // and that is the sky's fog density.
    let column: [f32; 3] = std::array::from_fn(|k| rayleigh[k] * kr * s.f32(0x24).max(0.0) + mie[k] * km * s.f32(0x28).max(0.0));
    let column_luma = 0.2126 * column[0] + 0.7152 * column[1] + 0.0722 * column[2];
    let sky_density = (1.0 - (-column_luma).exp()).clamp(0.0, 0.95);
    if opaque < 2000.0 {
        entry["outdoor_fog"] = json!({
            "color": fog_colour, "max_density": 0.95, "start_distance": start, "opaque_distance": opaque,
            "fogs_sky": true, "sky_density": sky_density,
        });
    }
    entry["h3_atmosphere"] = json!({
        "tag": skya.name(), "setting": s.sid(0x04), "sun_pitch": pitch, "sun_yaw": yaw, "color": color,
        "intensity": s.f32(0x1C), "sea_level": sea, "rayleigh_height": s.f32(0x24), "mie_height": s.f32(0x28),
        "rayleigh_multiplier": s.f32(0x2C), "mie_multiplier": s.f32(0x30), "distance_bias": s.f32(0x3C),
        "rayleigh": rayleigh, "mie": mie, "rayleigh_colour": rayleigh_colour, "mie_colour": mie_colour,
        "sun_colour": sun, "height": height, "opaque_distance": opaque, "sun_phase": g,
        "weather": s.tagref(0x8C).map(|t| t.name().to_string()),
        "settings": skya.root.block(0x34, 0xA4).count,
    });
    entry["h3_atmospheres"] = json!(skya.root.block(0x34, 0xA4).iter().map(setting_constants).collect::<Vec<_>>());
}

/// One atmosphere setting as the engine hands it to its shaders, for the
/// surfaces that name a setting of their own (a render method's flags,
/// `bitmap::Shader::method_flags`; drawn by the masters' H3_ATMOSPHERE,
/// unreal/MJOLNIRMaterials/Scripts/build_ce_materials.py).
///
/// Flag bit 0 turns the setting on. With bit 1 the sun is the setting's
/// own: its colour brought to its intensity as luminance, shining from
/// (sin pitch cos yaw, sin pitch sin yaw, cos pitch); without it the sun is
/// the sky model's last light, which is not read here (`sun_colour` null).
/// The maximum fog thickness is never under 0.1.
fn setting_constants(s: Struct<'_>) -> Value {
    let flags = s.u16(0);
    let color = s.vec3(0x10);
    let y = 0.212656 * color[0] + 0.715158 * color[1] + 0.0721856 * color[2];
    let own_sun = flags & 2 != 0 && y > 0.0;
    let (pitch, yaw) = (s.f32(0x08).to_radians(), s.f32(0x0C).to_radians());
    json!({
        "name": s.sid(0x04), "flags": flags, "on": flags & 1 != 0,
        "sun_colour": own_sun.then(|| color.map(|c| c * s.f32(0x1C) / y)),
        "sun_direction": [pitch.sin() * yaw.cos(), pitch.sin() * yaw.sin(), pitch.cos()],
        "distance_bias": s.f32(0x3C), "max_thickness": s.f32(0x40).max(0.1), "sea_level": s.f32(0x20),
        "rayleigh_height": s.f32(0x24), "mie_height": s.f32(0x28),
        "rayleigh": s.vec3(0x44), "mie": s.vec3(0x50),
        "rayleigh_colour": s.vec3(0x5C), "mie_colour": s.vec3(0x68), "sun_phase": s.f32(0x34),
    })
}

/// The scenario's camera FX settings (`cfxs`, scenario +0x660) as the sky
/// entry's `h3_camera`: the exposure the engine adapts towards.
///
/// `cfxs` root, as read from the 27 MCC maps (not from a definition): u16
/// flags, two rates (0x08, 0x0C), the exposure's lower and upper bounds in
/// stops (0x10, 0x14: Sandbox 0 and 0.75, Guardian 1.25 and 2.5, Zanzibar
/// 0 and 3) and the screen brightness it aims for as log2 (0x18: Sandbox
/// -3.32, i.e. 0.1; Guardian and Zanzibar -4.47, 0.045; Chill Out -16.6).
/// tools/level/gen_ce_level.py turns the target into the masters'
/// `DisplayGain`. Then the bloom, three parameters of four (u16 flags,
/// value, then its blending) at 0x30, 0x40 and 0x50: the knee its bright
/// pass keeps the light above (times the exposure), the share of all light
/// it keeps besides, and the gain the blurred result is added at (Guardian
/// 1.5, 0.1, 0.1; Sandbox 1.5, 0.06, 1.0; Zanzibar 0.8, 0.1, 0.8).
fn camera_entry(cache: &Cache, entry: &mut Value) {
    let Some(cfxs) = cache.first(Group::new(b"scnr")).and_then(|s| s.root.tagref(0x660)) else { return };
    if cfxs.group() != Group::new(b"cfxs") {
        return;
    }
    let r = cfxs.root;
    entry["h3_camera"] = json!({
        "tag": cfxs.name(), "exposure_min": r.f32(0x10), "exposure_max": r.f32(0x14), "target_log2": r.f32(0x18),
        "bloom_knee": r.f32(0x34), "bloom_share": r.f32(0x44), "bloom_gain": r.f32(0x54),
        // How much of the exposure's stops the bloom's bright pass takes
        // (0x28: u16 flags, then the value): its knee is the bloom knee
        // times max(2^(stops x this), 1) in the exposed frame, where the
        // screen's white is 1. Guardian and Sandbox hold 0: the knee does
        // not move with the exposure.
        "bloom_stops_scale": r.f32(0x2C),
    });
    // The exposure a glow takes: (stops - offset) x scale + offset, the
    // offset at 0xC4 and the scale at 0xD4 (each a u16 of flags, then the
    // value). Flag bit 0 leaves a parameter to the game's own camera FX
    // (globals +0x4CC), which every map read so far does: 0 and 0.3 there.
    let globals = cache.first(Group::new(b"matg")).and_then(|g| g.root.tagref(0x4CC)).filter(|t| t.group() == Group::new(b"cfxs"));
    let pick = |at: usize| {
        let own = (r.u16(at) & 1 == 0).then(|| r.f32(at + 4));
        own.or_else(|| globals.as_ref().map(|g| g.root.f32(at + 4))).unwrap_or_else(|| r.f32(at + 4))
    };
    // Colour grading (0xF4: u16 flags, a blend time, then five blocks at
    // 0xFC, 0x108, 0x114, 0x120 and 0x138: curves, brightness and
    // contrast, hue and saturation, a tint, levels). MCC's Halo 3 builds
    // its 16-cubed grading table from these when flag bit 1 is set, and a
    // plain ramp otherwise (read from the running game on Guardian: both
    // tables it holds are the ramp). Flag bit 0 defers here too, and the
    // globals' camera FX does not grade. Of the 27 maps only Waterfall
    // sets bit 1 (with no block, so still the ramp) and only Edge fills a
    // block (with bit 1 clear). The table we draw is the ramp, so a map
    // that grades is named and its grade not drawn.
    let grades = |s: &Struct| s.u16(0xF4) & 2 != 0 && [0xFC, 0x108, 0x114, 0x120, 0x138].iter().any(|&at| s.block(at, 4).count > 0);
    entry["h3_camera"]["grading"] = json!(if r.u16(0xF4) & 1 == 0 { grades(&r) } else { globals.as_ref().map_or_else(|| grades(&r), |g| grades(&g.root)) });
    entry["h3_camera"]["illum_offset"] = json!(pick(0xC4));
    entry["h3_camera"]["illum_scale"] = json!(pick(0xD4));
}

/// The sun the atmosphere scatters, in the terms the Halo 2 stager gives
/// a sky's lights (yaw and pitch in radians towards the sun, colour,
/// power), so tools/level/gen_ce_level.py aims the level's sun by it.
///
/// Atmosphere tag (`skya`): settings block at +0x34, 0xA4 each: u16 flags,
/// string id name at +0x04, pitch and yaw in degrees at +0x08 and +0x0C,
/// colour at +0x10, intensity at +0x1C. A map can list several settings
/// (one per area); the first is taken. Its pitch and yaw are the sun the
/// sky's scattering is drawn for: on guardian 56 and 30 degrees, on
/// zanzibar 40 and 175 (every setting the same), on sandbox's first
/// (`exterior`) 0 and 320. The pitch is the sun's elevation: the sky
/// models' sun discs sit at 37 degrees on zanzibar and 3 on sandbox. The
/// lightmaps' dominant light (examples/h3_sun_check.rs) has the yaw's
/// azimuth on guardian, zanzibar, deadlock, riverworld, snowbound and
/// shrine; its elevation is an average with the sky's light and says
/// little.
fn sun(atmosphere: &Tag<'_>, entry: &mut Value) {
    let settings = atmosphere.root.block(0x34, 0xA4);
    let Some(s) = settings.get(0) else { return };
    let (pitch, yaw) = (s.f32(0x08), s.f32(0x0C));
    if !pitch.is_finite() || !yaw.is_finite() {
        return;
    }
    entry["lights"] = json!([{
        "yaw": yaw.to_radians(), "pitch": pitch.to_radians(),
        "color": s.vec3(0x10), "power": s.f32(0x1C), "diameter": 0.0,
        "affects_exteriors": true, "affects_interiors": false,
        "h3_atmosphere_setting": s.sid(0x04),
    }]);
    entry["h3_atmosphere_settings"] = json!(settings.count);
}

/// An object tag's multiplayer block.
#[derive(Debug, Clone, Copy, Default)]
struct Multiplayer {
    games: u16,
    kind: i8,
    flags: u16,
    shape: i8,
    spawn_time: i16,
    abandon_time: u16,
    size: [f32; 4],
}

fn multiplayer(object: &Tag<'_>) -> Option<Multiplayer> {
    let m = object.root.block(0xE0, 0xC4).get(0)?;
    Some(Multiplayer {
        games: m.u16(0x00),
        kind: m.u8(0x02) as i8,
        flags: m.u16(0x04),
        shape: m.u8(0x06) as i8,
        spawn_time: m.i16(0x08),
        abandon_time: m.u16(0x0A),
        size: [m.f32(0x0C), m.f32(0x10), m.f32(0x14), m.f32(0x18)],
    })
}

const GAMES: [&str; 9] = ["Ctf", "Slayer", "Oddball", "King", "Juggernaut", "Territories", "Assault", "Vip", "Infection"];

/// Game flags as the level tools' game type names: every game when no bit
/// is set, padded to the four slots a Halo 2 placement has.
fn game_types(flags: u16) -> Vec<String> {
    let mut out: Vec<String> = if flags & 0x3FF == 0 || flags & 0x1FF == 0x1FF {
        vec!["AllGames".into()]
    } else {
        (0..10).filter(|b| flags >> b & 1 != 0).map(|b| GAMES.get(b).map_or_else(|| format!("Unknown({b})"), |g| g.to_string())).collect()
    };
    while out.len() < 4 {
        out.push("None".into());
    }
    out
}

fn symmetry(v: u32) -> &'static str {
    match v {
        1 => "Symmetric",
        2 => "Asymmetric",
        _ => "Both",
    }
}

fn shape(v: i8) -> &'static str {
    match v {
        1 => "Sphere",
        2 => "Cylinder",
        3 => "Box",
        _ => "None",
    }
}

fn finite(v: [f32; 3]) -> bool {
    v.iter().all(|c| c.is_finite() && c.abs() < 1.0e5)
}

/// One placed object with what its tag and its placement say.
struct Placed<'a> {
    object: Tag<'a>,
    group: &'static str,
    name: String,
    unique_id: u32,
    flags: u32,
    pos: [f32; 3],
    rot: [f32; 3],
    scale: f32,
    def: Option<Multiplayer>,
    /// The placement's multiplayer record (absent on machines).
    record: Option<Struct<'a>>,
}

impl Placed<'_> {
    fn symmetry_code(&self) -> i32 {
        self.record.map_or(0, |r| r.u32(0x00) as i32)
    }
    fn games(&self) -> u16 {
        match self.record.map(|r| r.u16(0x04)) {
            Some(own) if own & 0x3FF != 0 => own,
            _ => self.def.map_or(0, |d| d.games),
        }
    }
    fn team(&self) -> u16 {
        self.record.map_or(8, |r| r.u16(0x06))
    }
    fn spawn_time(&self) -> i16 {
        match self.record.map(|r| r.i16(0x0C)) {
            Some(t) if t != 0 => t,
            _ => self.def.map_or(0, |d| d.spawn_time),
        }
    }
    fn abandon_time(&self) -> u16 {
        match self.record.map(|r| r.u16(0x0E)) {
            Some(t) if t != 0 => t,
            _ => self.def.map_or(0, |d| d.abandon_time),
        }
    }
    fn order(&self) -> i8 {
        self.record.map_or(0, |r| r.u8(0x08) as i8)
    }
    fn min_count(&self) -> u8 {
        self.record.map_or(0, |r| r.u8(0x09))
    }
    fn max_count(&self) -> i8 {
        self.record.map_or(0, |r| r.u8(0x0A) as i8)
    }
    fn teleporter_channel(&self) -> Option<u8> {
        let def = self.def?;
        matches!(def.kind, 9..=11).then(|| self.record.map_or(0, |r| r.u8(0x12)))
    }
    fn role(&self) -> &'static str {
        let def = self.def.unwrap_or_default();
        let games = self.games();
        let assault_only = games & 0x40 != 0 && games & 1 == 0;
        match def.kind {
            1 => "weapon",
            2 => "grenade",
            3 => "projectile",
            4 => "powerup",
            5 => "equipment",
            6 => "land_vehicle",
            7 => "heavy_vehicle",
            8 => "flying_vehicle",
            9 => "two_way",
            10 => "sender",
            11 => "receiver",
            12 => "spawn",
            13 => "respawn_zone",
            14 => "oddball",
            15 if assault_only => "bomb",
            15 => "flag",
            16 => "target",
            17 if assault_only => "bomb_goal",
            17 => "flag_return",
            18 => "hill",
            19 => "infection",
            20 => "territory",
            21 => "vip_boundary",
            22 => "vip",
            23 => "juggernaut",
            _ => match self.group {
                "bloc" => "crate",
                "mach" => "machine",
                "ctrl" => "control",
                "vehi" => "vehicle",
                "weap" => "weapon",
                "eqip" => "equipment",
                _ => "scenery",
            },
        }
    }
    fn area_parts(&self) -> (i8, [f32; 4]) {
        let def = self.def.unwrap_or_default();
        let (mut shp, mut size) = (def.shape, def.size);
        if let Some(r) = self.record {
            let own = [r.f32(0x20), r.f32(0x24), r.f32(0x28), r.f32(0x2C)];
            if r.u8(0x11) != 0 || own.iter().any(|v| *v != 0.0) {
                shp = r.u8(0x11) as i8;
                size = own;
            }
        }
        (shp, size)
    }
    /// The area: the placement's when it gives a shape or a size, else the
    /// tag's.
    fn area(&self) -> Value {
        let (shp, size) = self.area_parts();
        json!({"shape": shape(shp), "width": size[0], "length": size[1], "height": size[2], "depth": size[3]})
    }
    fn mp_filter(&self) -> Value {
        let games = self.games();
        let (shp, size) = self.area_parts();
        json!({
            "role": self.role(),
            "symmetry": self.symmetry_code(),
            "game_flags": games,
            "game_modes": decode_h3_game_modes(games),
            "team": self.team(),
            "teleporter_channel": self.teleporter_channel(),
            "spawn_order": self.order(),
            "min_count": self.min_count(),
            "max_count": self.max_count(),
            "spawn_time": self.spawn_time(),
            "abandon_time": self.abandon_time(),
            "area_shape": shape(shp),
            "area_extents": {
                "width": size[0],
                "length": size[1],
                "height": size[2],
                "depth": size[3],
            },
        })
    }
    /// The fields every staged thing carries.
    fn common(&self) -> Value {
        let mut v = json!({
            "asset": self.object.name(), "tag_class": self.group, "pos": self.pos, "rot": self.rot,
            "h3_team": self.team(), "h3_flags": self.flags,
            "symmetry": symmetry(self.record.map_or(0, |r| r.u32(0x00))),
            "game_types": game_types(self.games()),
            "mp_filter": self.mp_filter(),
        });
        if !self.name.is_empty() {
            v["name"] = json!(self.name);
        }
        v
    }
}

/// The render, collision and physics model paths of an object's model.
/// The render model (`mode`) of the scenario's first sky object.
pub fn sky_render_model<'a>(cache: &'a Cache) -> Option<Tag<'a>> {
    let scnr = cache.first(Group::new(b"scnr"))?;
    let sky = scnr.root.block(0x34, 0x14).get(0).and_then(|s| s.tagref(0x00))?;
    sky.root.tagref(0x34)?.root.tagref(0x00)
}

fn models(object: &Tag<'_>) -> (Option<String>, Option<String>, Option<String>) {
    let Some(hlmt) = object.root.tagref(0x34) else { return (None, None, None) };
    let path = |off: usize| hlmt.root.tagref(off).map(|t| t.name().to_string());
    (path(0x00), path(0x10), path(0x30))
}

fn placed<'a>(scnr: &Tag<'a>, notes: &mut Vec<String>) -> Vec<Placed<'a>> {
    let root = scnr.root;
    let names = root.block(0xA8, 0x24);
    let mut out = Vec::new();
    for (group, at, size, palette_at, record_at) in [
        ("scen", 0xB4usize, 0xB4usize, 0xC0usize, Some(0x80usize)),
        ("vehi", 0xE4, 0xA8, 0xF0, Some(0x74)),
        ("eqip", 0xFC, 0x8C, 0x108, Some(0x58)),
        ("weap", 0x114, 0xA8, 0x120, Some(0x74)),
        ("mach", 0x138, 0x88, 0x144, None),
        ("ctrl", 0x168, 0x78, 0x174, None),
        ("bloc", 0x5BC, 0xB0, 0x5C8, Some(0x7C)),
    ] {
        let palette = root.block(palette_at, 0x10);
        let mut missing = 0;
        for e in root.block(at, size).iter() {
            let index = e.i16(0x00);
            if index < 0 {
                continue;
            }
            let Some(object) = palette.get(index as usize).and_then(|p| p.tagref(0x00)) else {
                missing += 1;
                continue;
            };
            let (pos, rot) = (e.vec3(0x08), e.vec3(0x14));
            if !finite(pos) || !finite(rot) {
                missing += 1;
                continue;
            }
            let name = usize::try_from(e.i16(0x02))
                .ok()
                .and_then(|i| names.get(i))
                .map(|n| {
                    let b = n.bytes(0, 32);
                    String::from_utf8_lossy(&b[..b.iter().position(|&c| c == 0).unwrap_or(b.len())]).into_owned()
                })
                .unwrap_or_default();
            let scale = match e.f32(0x20) {
                s if !s.is_finite() || s <= 0.0 || (s - 1.0).abs() < 1e-4 => 1.0,
                s => s,
            };
            out.push(Placed {
                def: multiplayer(&object),
                object,
                group,
                name,
                unique_id: e.u32(0x38),
                flags: e.u32(0x04),
                pos,
                rot,
                scale,
                record: record_at.map(|o| e.at(o)),
            });
        }
        if missing > 0 {
            notes.push(format!("{missing} {group} placement(s) without a usable palette entry or position"));
        }
    }
    out
}

/// The scenario's starting profiles in the Halo 2 starting equipment shape:
/// each weapon stands as a one-item collection.
fn starting_equipment(root: Struct<'_>) -> Vec<Value> {
    root.block(0x240, 0x58)
        .iter()
        .map(|p| {
            let weapons: Vec<Value> = [0x28usize, 0x3C]
                .iter()
                .filter_map(|&off| {
                    let w = p.tagref(off)?;
                    Some(json!({
                        "item_collection": Value::Null,
                        "items": [{"asset": w.name(), "tag_class": w.group().name(), "weight": 1.0}],
                        "rounds_loaded": p.i16(off + 0x10), "rounds_total": p.i16(off + 0x12),
                    }))
                })
                .collect();
            let grenades: Vec<u8> = (0..4).map(|k| p.u8(0x50 + k)).collect();
            json!({
                "game_types": game_types(0),
                "flags": 0,
                "no_grenades": grenades.iter().all(|&g| g == 0),
                "plasma_grenades": grenades[0] == 0 && grenades[1] > 0,
                "h3_grenades": grenades,
                "item_collections": weapons,
            })
        })
        .collect()
}

/// Extract Halo 3 scenario `starting_profiles` (`scnr + 0x240`, stride `0x58`).
fn starting_profiles(root: Struct<'_>) -> Vec<Value> {
    root.block(0x240, 0x58)
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let b = p.bytes(0, 32);
            let name_raw = String::from_utf8_lossy(&b[..b.iter().position(|&c| c == 0).unwrap_or(b.len())]).into_owned();
            let name = if name_raw.is_empty() { format!("profile_{i}") } else { name_raw };
            let prim = p.tagref(0x28).map(|t| t.name().to_string());
            let sec = p.tagref(0x3C).map(|t| t.name().to_string());
            json!({
                "name": name,
                "starting_health_modifier": p.f32(0x20),
                "starting_shield_modifier": p.f32(0x24),
                "primary_weapon": prim,
                "primary_rounds_loaded": p.i16(0x38),
                "primary_rounds_total": p.i16(0x3A),
                "secondary_weapon": sec,
                "secondary_rounds_loaded": p.i16(0x4C),
                "secondary_rounds_total": p.i16(0x4E),
                "frag_grenades": p.u8(0x50),
                "plasma_grenades": p.u8(0x51),
            })
        })
        .collect()
}

fn collect_teleporter_endpoints(all: &[Placed<'_>]) -> Vec<TeleporterEndpoint> {
    all.iter()
        .filter_map(|p| {
            let kind = p.def?.kind;
            let role = match kind {
                9 => TeleporterRole::TwoWay,
                10 => TeleporterRole::Sender,
                11 => TeleporterRole::Receiver,
                _ => return None,
            };
            Some(TeleporterEndpoint {
                asset: p.object.name().to_string(),
                role,
                channel: p.teleporter_channel().unwrap_or(0),
                team: p.team(),
                pos: p.pos,
                rot: p.rot,
            })
        })
        .collect()
}

/// The scenario's placements as `placement.json`.
///
/// Props, pickups, vehicles and the sky go into `entries` with `model` null
/// and the paths of the object's render, collision and physics models
/// (`render_model`, `collision_model`, `physics_model`) for the stager to
/// fill in; a placement's scale is in `scale`.
pub fn placements(cache: &Cache) -> Result<Value, Error> {
    let scnr = cache.first(Group::new(b"scnr")).ok_or_else(|| Error::Format("no scenario tag in the map".into()))?;
    let root = scnr.root;
    let mut notes = Vec::new();
    let all = placed(&scnr, &mut notes);
    let probes = super::lighting::scenery_probes(cache);
    // Man cannons, lifts and the like push through their physics model's
    // phantoms (crate::h3::phantom); the level loader pushes the players.
    let lifts: Vec<Value> = all
        .iter()
        .filter(|p| matches!(p.group, "scen" | "bloc" | "mach" | "ctrl"))
        .filter_map(|p| {
            let pushes = super::phantom::lifts(&p.object);
            (!pushes.is_empty()).then(|| {
                json!({"asset": p.name, "tag_class": p.group, "pos": p.pos, "rot": p.rot, "scale": p.scale, "phantoms": pushes})
            })
        })
        .collect();
    if !lifts.is_empty() {
        notes.push(format!("{} lift(s)", lifts.len()));
    }
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();

    // Halo 3 spawns by influence too: most spawn points and every vehicle
    // are neutral. As the Halo 2 stager does, a neutral one takes the side
    // of the nearer CTF flag spawn when the map has one for each side.
    let ctf: Vec<(u16, [f32; 3])> = all
        .iter()
        .filter(|p| p.def.is_some_and(|d| d.kind == 15) && p.games() & 1 != 0 && p.team() < 2)
        .map(|p| (p.team(), p.pos))
        .collect();
    let both_sides = ctf.iter().any(|f| f.0 == 0) && ctf.iter().any(|f| f.0 == 1);
    let side = |pos: [f32; 3], own: u16| -> u16 {
        if own < 8 {
            return own;
        }
        if !both_sides {
            return 0;
        }
        let d = |q: [f32; 3]| (0..3).map(|k| (pos[k] - q[k]).powi(2)).sum::<f32>();
        ctf.iter().min_by(|a, b| d(a.1).total_cmp(&d(b.1))).map_or(0, |f| f.0)
    };

    let mut entries = Vec::new();
    let mut player_starts = Vec::new();
    let mut netgame_flags = Vec::new();
    let mut zones = Vec::new();
    let mut hills = 0;
    for p in &all {
        let def = p.def.unwrap_or_default();
        let mut count = |k: &'static str| *counts.entry(k).or_default() += 1;
        let prop = |kind: &str| {
            let (render, collision, physics) = models(&p.object);
            let mut v = p.common();
            v["kind"] = json!(kind);
            v["model"] = Value::Null;
            v["skeletal"] = json!(false);
            v["origin_offset"] = json!([0.0, 0.0, 0.0]);
            v["scale"] = json!(p.scale);
            v["render_model"] = json!(render);
            v["collision_model"] = json!(collision);
            v["physics_model"] = json!(physics);
            // The lights a piece of scenery, crate, or device carries
            // (crate::h3::dynamic_light; proven attachment block +0xBC stride
            // 0x20 in halo3.dll FUN_18034a0e4 / FUN_18034ad18).
            let (lights, _) = crate::h3::dynamic_light::attached(p.object.root);
            if kind == "scenery" && matches!(p.group, "scen" | "bloc" | "mach" | "ctrl") && !lights.is_empty() {
                v["lights"] = json!(lights.iter().map(|l| l.json()).collect::<Vec<_>>());
            }
            // Baked per-object spherical-harmonic lighting probe from `sLdT + 0x28`
            // matched by scenario placement `unique_id` (+0x38).
            if let Some(probe) = probes.get(&p.unique_id) {
                v["h3_probe"] = json!({
                    "unique_id": probe.unique_id,
                    "dominant_dir": probe.dominant_dir,
                    "dominant_intensity": probe.dominant_intensity,
                    "ambient_rgb": probe.ambient_rgb(),
                    "sh_r": probe.sh_r,
                    "sh_g": probe.sh_g,
                    "sh_b": probe.sh_b,
                });
            }
            // Persistent non-light attachments (`lens`, `beam`, `cntl`) on object +0xBC
            // (verified in halo3.dll FUN_18034a0e4 / FUN_18034ad18).
            if kind == "scenery" && matches!(p.group, "scen" | "bloc" | "mach" | "ctrl") {
                let mode = p.object.root.tagref(0x34).and_then(|h| h.root.tagref(0));
                let mut atts = Vec::new();
                for a in p.object.root.block(0xBC, 0x20).iter() {
                    let Some(t) = a.tagref(0) else { continue };
                    let g = t.group().name();
                    if !matches!(g.as_str(), "lens" | "beam" | "cntl") {
                        continue;
                    }
                    let marker = a.sid(0x10);
                    let frames = mode
                        .as_ref()
                        .map(|m| super::phantom::marker_frames(m, marker))
                        .unwrap_or_default();
                    if frames.is_empty() {
                        atts.push(json!({
                            "group": g,
                            "tag": t.name(),
                            "marker": marker,
                            "offset": [0.0, 0.0, 0.0],
                            "rotation": [0.0, 0.0, 0.0, 1.0],
                        }));
                    } else {
                        for (origin, q) in frames {
                            atts.push(json!({
                                "group": g,
                                "tag": t.name(),
                                "marker": marker,
                                "offset": origin,
                                "rotation": q,
                            }));
                        }
                    }
                }
                if !atts.is_empty() {
                    v["h3_attachments"] = json!(atts);
                }
            }
            v
        };
        match def.kind {
            // A spawn point. One whose tag marks it for initial spawns
            // (flag bit 1) is taken as serving those only.
            12 => {
                let mut v = p.common();
                v["facing"] = json!(p.rot[0]);
                v["team"] = json!(side(p.pos, p.team()));
                v["bsp_index"] = json!(0);
                let kind = if def.flags & 2 != 0 { "InitialOnly" } else { "Both" };
                v["spawn_types"] = json!(vec![kind; 4]);
                player_starts.push(v);
                count("player_start");
            }
            13 => {
                let mut v = p.common();
                v["team"] = json!(p.team());
                v["area"] = p.area();
                zones.push(v);
                count("respawn_zone");
            }
            9..=11 | 14..=23 => {
                let games = p.games();
                let assault_only = games & 0x40 != 0 && games & 1 == 0;
                let types: &[&str] = match def.kind {
                    9 => &["TeleportFrom", "TeleportTo"],
                    10 => &["TeleportFrom"],
                    11 => &["TeleportTo"],
                    14 => &["OddballSpawn"],
                    15 if assault_only => &["AssaultBombSpawn"],
                    15 => &["CtfFlag"],
                    17 if assault_only => &["AssaultBombReturn"],
                    17 => &["CtfFlagReturn"],
                    18 => &["HillFlag"],
                    20 => &["Territory"],
                    16 => &["TargetSpawn"],
                    19 => &["InfectionHaven"],
                    21 => &["VipBoundary"],
                    22 => &["VipDestination"],
                    _ => &["JuggernautDestination"],
                };
                for t in types {
                    let mut v = p.common();
                    v["facing"] = json!(p.rot[0]);
                    v["type"] = json!(t);
                    v["h3_type"] = json!(def.kind);
                    v["team"] = json!(p.team());
                    v["identifier"] = json!(p.order());
                    v["weapon_group"] = json!(0);
                    v["area"] = p.area();
                    match def.kind {
                        9..=11 => {
                            let channel = p.record.map_or(0, |r| r.u8(0x12));
                            v["channel"] = json!(channel);
                            v["identifier"] = json!(channel);
                            v["two_way"] = json!(def.kind == 9);
                        }
                        // The level tools read a hill's number from `team`.
                        18 => {
                            v["hill_index"] = json!(hills);
                            v["team"] = json!(hills);
                        }
                        _ => {}
                    }
                    netgame_flags.push(v);
                }
                if def.kind == 18 {
                    hills += 1;
                }
                count(types[0]);
                // A teleporter is drawn in the game (its tag's flag bit 0
                // is clear); the goal markers are editor-only.
                if def.flags & 1 == 0 {
                    entries.push(prop("scenery"));
                    count("scenery");
                }
            }
            1 | 2 | 4 | 5 => {
                let mut v = prop("netgame_equipment");
                v["item_collection"] = Value::Null;
                v["team"] = json!(p.team());
                v["levitate"] = json!(false);
                v["spawn_time"] = json!(p.spawn_time());
                v["collection_spawn_time"] = json!(def.spawn_time);
                v["respawn_timer_starts"] = json!("OnPickUp");
                v["destroy_existing"] = json!(false);
                // Halo 2's classes: 0 weapon, 8 grenade, 9 powerup.
                v["classification"] = json!(match def.kind { 1 => 0, 2 => 8, _ => 9 });
                v["h3_type"] = json!(def.kind);
                v["h3_count"] = json!([p.record.map_or(0, |r| r.u8(0x09)), p.record.map_or(0, |r| r.u8(0x0A))]);
                v["collection_permutations"] = json!([{"asset": p.object.name(), "tag_class": p.group, "weight": 1.0}]);
                entries.push(v);
                count("netgame_equipment");
            }
            6..=8 => {
                let games = p.games();
                // CE's vehicle spawn flags: bits 0-3 default in Slayer, CTF,
                // King and Oddball, bits 8-11 allowed there.
                let mask: u16 = if games & 0x3FF == 0 {
                    0x0F
                } else {
                    (games >> 1 & 1) | (games & 1) << 1 | (games >> 3 & 1) << 2 | (games >> 2 & 1) << 3
                };
                let mut v = prop("vehicle");
                v["vehicle_collection"] = Value::Null;
                v["team"] = json!(side(p.pos, p.team()));
                v["spawn_flags"] = json!(mask | mask << 8);
                v["spawn_time"] = json!(p.spawn_time());
                v["collection_spawn_time"] = json!(def.spawn_time);
                v["respawn_on_empty_time"] = json!(p.record.map_or(0, |r| r.u16(0x0E)).max(def.abandon_time));
                v["respawn_timer_starts"] = json!("OnBodyDepletion");
                v["destroy_existing"] = json!(false);
                v["classification"] = json!(def.kind - 5);
                v["h3_type"] = json!(def.kind);
                v["collection_permutations"] = json!([{"asset": p.object.name(), "tag_class": p.group, "weight": 1.0}]);
                entries.push(v);
                count("vehicle");
            }
            _ => {
                entries.push(prop("scenery"));
                count(match p.group {
                    "bloc" => "crate",
                    "mach" => "machine",
                    "ctrl" => "control",
                    "scen" => "scenery",
                    _ => "prop",
                });
            }
        }
    }

    // The first sky object, at the origin. It is modelled in the world, at
    // its scale: its near terrain, trees and water ring the map tens of
    // world units from the origin (`world_scale`, so it is not pushed out
    // like a backdrop at infinity).
    if let Some(sky) = root.block(0x34, 0x14).get(0).and_then(|s| s.tagref(0x00)) {
        let (render, _, _) = models(&sky);
        let mut entry = json!({
            "kind": "sky", "asset": sky.name(), "tag_class": sky.group().name(), "model": Value::Null,
            "world_scale": 1.0,
            "render_model": render, "skeletal": false, "origin_offset": [0.0, 0.0, 0.0],
            "pos": [0.0, 0.0, 0.0], "rot": [0.0, 0.0, 0.0],
            "atmosphere": atmosphere(cache).map(|t| t.name().to_string()),
        });
        if let Some(a) = atmosphere(cache) {
            sun(&a, &mut entry);
        }
        let starts: Vec<f32> = player_starts.iter().filter_map(|p| p["pos"][2].as_f64()).map(|z| z as f32).collect();
        let height = if starts.is_empty() { 0.0 } else { starts.iter().sum::<f32>() / starts.len() as f32 };
        atmosphere_entry(cache, height, &mut entry);
        camera_entry(cache, &mut entry);
        entries.push(entry);
        *counts.entry("sky").or_default() += 1;
    }

    let starting = starting_equipment(root);
    let profiles = starting_profiles(root);
    let tele_endpoints = collect_teleporter_endpoints(&all);
    let (tele_pairs, tele_warnings) = validate_teleporter_channels(&tele_endpoints);
    notes.extend(tele_warnings);
    if !tele_pairs.is_empty() {
        let valid_count = tele_pairs.iter().filter(|p| p.valid).count();
        notes.push(format!(
            "{} teleporter channel(s) validated ({valid_count} paired)",
            tele_pairs.len()
        ));
    }
    let forge: usize = (0..7).map(|k| root.block(0x1E0 + 12 * k, 0x1C).count).sum();
    if forge > 0 {
        notes.push(format!("{forge} Forge palette entr{} not read", if forge == 1 { "y" } else { "ies" }));
    }
    Ok(json!({
        "world_unit_meters": 3.048,
        "rotation_convention": "halo_yaw_pitch_roll_radians",
        "entries": entries,
        "player_starts": player_starts,
        "starting_equipment": starting,
        "starting_profiles": profiles,
        "netgame_flags": netgame_flags,
        "h3_respawn_zones": zones,
        "decals": [],
        "lifts": lifts,
        "counts": counts,
        "notes": notes,
    }))
}

/// Extract and validate paired two-way and sender->receiver teleporter channels from a Halo 3 cache.
pub fn teleporter_pairs(cache: &Cache) -> (Vec<TeleporterPairDescriptor>, Vec<String>) {
    let Some(scnr) = cache.first(Group::new(b"scnr")) else {
        return (Vec::new(), Vec::new());
    };
    let mut notes = Vec::new();
    let all = placed(&scnr, &mut notes);
    validate_teleporter_channels(&collect_teleporter_endpoints(&all))
}
