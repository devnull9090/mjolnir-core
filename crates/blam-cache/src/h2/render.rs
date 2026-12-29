//! The structure BSP's render geometry as the staging's `bsp/bsp_0.gltf`,
//! its shaders as `materials.json` summaries, and their bitmaps and the
//! lightmap pages as `textures/*.png` (+ `.dds` mip chains).
//!
//! The glTF follows halo2ue's contract (docs/ce_map_conversion.md; the
//! staging report in the Halo 2 work): metres, +Y up, Halo (x, y, z) as
//! (x, z, -y) * 3.048; one primitive per (shader, lightmap page), named
//! `<shader>__lm<page>`, every primitive with POSITION, NORMAL, TANGENT,
//! TEXCOORD_0 (the base map's coordinates), TEXCOORD_1 (the lightmap's) and
//! `_INCIDENT` (the incident light direction, zero where Halo 2 has none),
//! and `extras.halo` naming the shader and the page. Halo 2's triangles wind
//! counter-clockwise already, so their order is kept (CE's are flipped).
//!
//! Clusters take their lightmap page from the lightmap tag's cluster render
//! info, instanced geometry from its instance render info; an instance's
//! definition carries the lightmap coordinates, and the page is its own.
//! Vertex-lit definitions (no lightmap coordinates) get no page.
//!
//! Shaders: MCC's caches keep no parameter names, so each template's bitmap
//! slots and tiling constants are read in the template's own order
//! ([`template`], after TagTool's and Reclaimer's tables, checked on
//! Lockout). Opaque shaders become environment summaries
//! (`shader_class: "shad"`, which tools/level/ce_material_spec.py draws on
//! its environment masters, alpha tested on the base map when the template
//! is); transparent ones chicago summaries (`schi`, a single stage, alpha
//! blended or additive), so tools/level/merge_ce_scene.py puts them in the
//! translucent mesh.

use std::collections::BTreeMap;
use std::path::Path;

use serde_json::{json, Value};

use crate::h2::bitmap::{self, Image};
use crate::h2::geometry::{self, Compression, Section};
use crate::h2::stage::{sanitize, Summary};
use crate::h2::variant::Look;
use crate::h2::{Cache, CacheFile, Struct, Tag};
use crate::Error;

pub(crate) const WU_TO_M: f32 = 3.048;

/// Halo 2 stores its lightmaps at half their light and doubles them in the
/// shader (Lockout's pages average 20-45% where CE's sit near 70%; the
/// interiors came out nearly black on the CE masters, which take a lightmap
/// as it is, 2026-10-21). The pages are staged doubled, clamped at white.
const LIGHTMAP_GAIN: f32 = 2.0;

/// The vertex-lit page: one block per vertex-lit instance.
const TEXEL_BLOCK: usize = 4;
const TEXELS_PER_ROW: usize = 16;
const TEXEL_ROWS_MAX: usize = 16;

pub(crate) fn to_gltf(v: [f32; 3]) -> [f32; 3] {
    [v[0], v[2], -v[1]]
}

/// What a template's bitmap slots and vertex constants hold.
pub struct Template {
    /// Per bitmap slot: `base`, `detail`, `detail2`, `bump`, `self_illum`,
    /// `alpha_test`, or `""` for one the conversion does not draw.
    pub slots: &'static [&'static str],
    /// The vertex constant (u scale, v scale) index of each tiled role.
    pub tiling: &'static [(&'static str, usize)],
    /// 0 opaque; else the chicago framebuffer blend (0 alpha blend, 3 add)
    /// plus one.
    pub transparent: u8,
    pub alpha_tested: bool,
    /// The role whose alpha an alpha-tested template cuts out on.
    pub alpha_from: &'static str,
    /// With `alpha_from` not the base: the cut is the base's own alpha times
    /// that role's (both maps cut), not that role's alone.
    pub alpha_combined: bool,
    /// True only when `name` did not match any known Halo 2 template and hit
    /// the generic catch-all.
    pub fallback: bool,
    /// True when the template is explicitly mapped to its bitmaps/blend mode
    /// but depends on dynamic character/HUD/shield runtime state that is
    /// approximated statically in level conversion (tracked honestly in census).
    pub approximated: bool,
}

/// A shader template's slot layout, by its name (`tex_bump`, ...).
pub fn template(name: &str) -> Template {
    let t = |slots, tiling, transparent, alpha_tested| Template {
        slots,
        tiling,
        transparent,
        alpha_tested,
        alpha_from: "base",
        alpha_combined: false,
        fallback: false,
        approximated: false,
    };
    const BUMP_FIRST: &[(&str, usize)] = &[("bump", 0), ("base", 1), ("detail", 2), ("detail2", 3)];
    // tex_bump_detail_blend alone keeps its details' constants first (25
    // shaders on the 24 maps, base always constant 2 at (1, 1)); its
    // siblings (_keep, _overlay, _blend_detail, two and three detail) are
    // bump-first like tex_bump, base at constant 1 (Coagulation's ground
    // tiled 60 times when read the other way).
    const DETAIL_FIRST: &[(&str, usize)] = &[("detail", 0), ("detail2", 1), ("base", 2), ("bump", 3)];
    let mut tpl = match name {
        // The single-pass variants' compiled lightmap pass discards where
        // the bump map's alpha rounds to 0 (Zanzibar's palm fronds and
        // beach bushes: solid colour maps, the leaves' outline in the bump
        // map's alpha).
        n if n.starts_with("tex_bump_alpha_test") && n.contains("single_pass") => {
            Template { alpha_from: "bump", ..t(&["bump", "", "base", "detail"], BUMP_FIRST, 0, true) }
        }
        // The others cut where the base's alpha or the bump map's is low:
        // shaders keep the outline in either map (or both). Measured over
        // the 26 stagings' fourteen: Zanzibar's and Foundation's grates cut
        // in the base (bump solid); Sanctuary's and Warlock's temple vines,
        // Derelict's vines, Headlong's girders, Midship's torn pillars and
        // Terminal's generator cut in the bump map (base solid), and drew
        // as black quads cut on the base alone; Lockout's grate and
        // Derelict's woody vines carry the same cut in both. The product
        // cuts each as the other map's solid alpha leaves it.
        n if n.starts_with("tex_bump_alpha_test") => Template {
            alpha_from: "bump",
            alpha_combined: true,
            ..t(&["bump", "", "", "base", "detail"], &[("detail", 0), ("base", 1), ("bump", 2)], 0, true)
        },
        // Cuts out on the base map's alpha times bitmap 1's (an alpha map
        // of its own): Turf's damaged stucco has a solid door base and the
        // stairwell's opening in `base_stucco1_damaged_01_alpha`; the
        // chainlink fence keeps its holes in the base, alpha_white in slot
        // 1; the lilypads have the same map in both. Read with
        // tex_bump_env's slots, slot 1 was skipped and Turf's stairwell
        // was walled off by a door with no collision behind it.
        n if n.starts_with("tex_bump_env") && n.ends_with("alpha_test_combined") => {
            Template { alpha_from: "alpha", alpha_combined: true, ..t(&["bump", "alpha", "base", "detail"], BUMP_FIRST, 0, true) }
        }
        "tex_bump_detail_blend" => t(&["bump", "base", "detail", "detail2"], DETAIL_FIRST, 0, false),
        n if n.starts_with("tex_bump_detail_blend_detail") => {
            t(&["bump", "base", "detail", "detail2", ""], BUMP_FIRST, 0, false)
        }
        n if n.starts_with("tex_bump_detail") || n == "tex_bump_two_detail" || n == "tex_bump_three_detail_blend" => {
            t(&["bump", "base", "detail", "detail2"], BUMP_FIRST, 0, false)
        }
        // Lit base x detail, plus a glow the plasma pass draws from bitmap
        // 3's channels (`plasma_band`); Zanzibar's fusion coil cores.
        "tex_bump_plasma_one_channel_illum" => t(&["bump", "base", "detail", "plasma"], BUMP_FIRST, 0, false),
        // A neutral grey detail before the base, and a glow map whose three
        // channels its multichannel self-illumination pass tints by pixel
        // constants 4, 6 and 7 (Backwash's blue rectangle lights).
        "tex_bump_illum_3_channel" => t(&["bump", "detail", "base", "self_illum"], BUMP_FIRST, 0, false),
        // Water (Beaver Creek's creek, Coagulation's cave pool): the frame
        // behind (copied and rippled) and the reflection map mixed by a
        // fresnel term, drawn as the reflection blended over the scene,
        // more opaque towards grazing; `water_pool` has a 2D reflection map,
        // `water_pool_cube` a cube.
        n if n.starts_with("water_pool") => t(&["ripple", "env", "", "fresnel"], &[], 1, false),
        // Static ocean / water (`ocean_static`, `ocean_static_opaque_blend`,
        // `water_static`; verified from shipped `ps_5_0` DXBC):
        // t0 = wave_bump, t1 = reflection, t2 = ocean/water base, t3 = fresnel.
        "ocean_static" | "ocean_static_opaque_blend" | "water_static" => {
            t(&["ripple", "env", "base", "fresnel"], &[], 1, false)
        }
        // Alpha-only edge-blend plane (`water_edge_blend`; `drawn = false`).
        "water_edge_blend" => t(&["mask"], &[], 1, false),
        // Waterfalls (Sanctuary's): min(1, mask x A + mask x B) x C, alpha
        // (A.a + B.a) x mask.a, each map scrolling, alpha blended.
        "waves" => t(&["mask", "base", "base2", "base3"], &[], 1, false),
        // Opaque PRT / Scarab / lightmap-emissive templates (verified on Turf,
        // Zanzibar, Containment, Triplicate): slot 0 bump, 1 base, 2 detail,
        // 3 env (or self_illum + 4 env for `prt_simple_lm_emissive`).
        "prt_simple" | "prt_scarab" => {
            t(&["bump", "base", "detail", "env", ""], &[("bump", 0), ("base", 1), ("detail", 3)], 0, false)
        }
        "prt_simple_lm_emissive" => t(
            &["bump", "base", "detail", "self_illum", "env", "", ""],
            &[("bump", 0), ("base", 1), ("detail", 3), ("self_illum", 5)],
            0,
            false,
        ),
        // Env-mapped 3-channel self-illumination (`window_residential`,
        // verified on Triplicate stem remap table): 0 base, 1 detail, 2 env,
        // 3 self_illum; vc0 detail, vc1 base, vc7 self_illum; pc8/9/10 glow.
        "tex_env_3_channel_illum" => {
            t(&["base", "detail", "env", "self_illum"], &[("detail", 0), ("base", 1), ("self_illum", 7)], 0, false)
        }
        // Multiplayer CTF flag emblem (`lightmap_emblem_flag`): bump, background, foreground.
        "emblem_flag" => t(&["bump", "base", "detail"], BUMP_FIRST, 0, false),
        // Opaque active-camo character shader (`bloom_zero`, `active_camo_opaque`).
        "active_camo_opaque" => t(&["bump", "self_illum"], &[], 0, false),
        // Sniper rifle scope camera screen: slot 3 holds `sniper_rifle_scope_view`.
        "scope" => t(&["", "", "", "base"], &[], 0, false),
        // Alpha-tested debris/foliage particle models (`particle_alphatest` DXBC).
        "particle_alpha_test" => t(&["base"], &[], 0, true),
        // Disabled render-layer pass (`texaccum_disabled`; `drawn = false`).
        "render_layer_disabled" => t(&["bump", "", "base"], &[], 0, false),
        n if n.starts_with("tex_bump_illum") => t(&["bump", "base", "detail", "self_illum"], BUMP_FIRST, 0, false),
        n if n.starts_with("tex_bump_env_illum_3_channel") => {
            t(&["bump", "base", "detail", "", "self_illum"], BUMP_FIRST, 0, false)
        }
        n if n.starts_with("tex_bump_env_illum") => {
            t(&["bump", "", "base", "detail", "", "self_illum"], &[("detail", 0), ("base", 1), ("bump", 2)], 0, false)
        }
        n if n.starts_with("tex_bump_env_no_detail") => t(&["bump", "", "base"], BUMP_FIRST, 0, false),
        // Compiled (`lightmap_tex_one_change_color`): base x lerp(1, the
        // object's change colour, bitmap 2), lit; the panel trucks' tan,
        // red or off-white paint through `panel_truck_change_color`.
        n if n.starts_with("tex_bump_one_change_color") => t(&["bump", "base", "change"], BUMP_FIRST, 0, false),
        n if n.starts_with("tex_bump_env") || n.starts_with("tex_bump_dprs_env") => {
            t(&["bump", "", "base", "detail"], BUMP_FIRST, 0, false)
        }
        n if n.starts_with("tex_bump") => t(&["bump", "", "base", "detail"], BUMP_FIRST, 0, false),
        n if n.starts_with("tex_alpha_test") => t(&["", "base", "detail"], &[], 0, true),
        // Decorator models (grass, debris piles, cans): one base map, cut
        // out on its alpha (the `decorator` pass).
        "decorator_tex" => t(&["base"], &[], 0, true),
        "tex_env" => t(&["base", "detail"], &[], 0, false),
        n if n.starts_with("illum") => t(&["self_illum"], &[], 0, false),
        // A base, a detail and a glow map (Backwash's fungus: the weeds
        // detail tiled 6 x, vertex constant 2).
        "tex_illum" => t(&["base", "detail", "self_illum"], &[("base", 0), ("self_illum", 1), ("detail", 2)], 0, false),
        "tex_illum_bloom" => t(&["base", "detail", "self_illum"], &[], 0, false),
        // A base and two details blended by its alpha, the details' scales
        // in constants 2 and 3 (Sanctuary's ground: pebbles 24 x 36, weeds
        // 16 x 24).
        "tex_detail_blend" => t(&["base", "detail", "detail2"], &[("base", 0), ("detail", 2), ("detail2", 3)], 0, false),
        // Street Sweeper's road stripes, Headlong's signs: the map alpha
        // blended over the road.
        "decal_simple" => t(&["base"], &[], 1, false),
        // Glass: an environment cube through a specular mask, the base map
        // blended by its alpha, a self-illumination map (the sky dome's
        // layers use the same slots with a black cube).
        n if n.ends_with("one_alpha_env") || n.ends_with("one_alpha_env_clamped") => {
            t(&["env", "mask", "base", "", "self_illum"], &[], 1, false)
        }
        n if n.ends_with("one_alpha_env_illum") => t(&["env", "mask", "base", "self_illum"], &[], 1, false),
        // The two-layer glass (Turf's storefront and stairwell doors,
        // Triplicate's glass rails, the medical tent's panels): the same
        // slots and pixel constants as one_alpha_env (0 env tint, 1 albedo
        // tint). Turf's slot 4 repeats the base. The MCC remap binds
        // slots 0, 1, 3, 2 to default_transparent's t0-t3. `two_alpha_env_detail` is
        // the Forerunner "invisible" glass, placeholders but for its cube.
        // Through the alpha catch-all, the reflection cube in slot 0 was
        // drawn as a picture: a dark sheet filling Turf's stairwell door.
        "two_alpha_env_illum" | "two_alpha_env_detail" => t(&["env", "mask", "base", "self_illum", ""], &[], 1, false),
        // DXBC (`roadsign_glass_newmombasa_0.asm`): t0 = env cube, t1 = mask,
        // t2 = self_illum * cb0[3], t3 = base * cb0[2].
        "roadsign_glass_newmombasa" => t(&["env", "mask", "self_illum", "base", ""], &[], 1, false),
        // Plasma: two scrolling noise maps banded against each other, through
        // the mask's alpha, added to the frame.
        "plasma_alpha" | "plasma_light_gel" => t(&["noise_a", "noise_b", "mask"], &[], 4, false),
        "particle_plasma" => t(&["noise_a", "noise_b"], &[], 4, false),
        "plasma_mask_offset" => t(&["noise_a", "noise_b", "base", "mask"], &[], 4, false),
        "plasma_shield" | "plasma_shield_change_color" | "overshield" => {
            t(&["noise_a", "noise_b"], &[], 4, false)
        }
        // Weapon/HUD overlay meters and emblems (verified on shared.map DXBC).
        "meter_active_camo" => t(&["base", "mask"], &[], 1, false),
        "emblem_overlay_simple" => t(&["base"], &[], 1, false),
        "waypoint_emblem" => t(&["base", "detail"], &[], 1, false),
        // Constant-color 2D HUD widget / meter shaders (0 bitmaps; `drawn = false`).
        "ammo_meter"
        | "dashlight_generic"
        | "player_training"
        | "shield_test"
        | "text_flash"
        | "waypoint_arrow"
        | "waypoint_arrow_meter"
        | "waypoint_icon_meter"
        | "widget_gradient_flash"
        | "widget_legacy_meter"
        | "widget_meter_custom"
        | "widget_simple_custom"
        | "widget_simple_flash" => t(&[], &[], 1, false),
        // "two plus two": the mask and two tiled, scrolling layers multiplied
        // together and alpha blended (the sky's cloud banks, the containment
        // gas); the compiled shader is a product, whatever the name says. The
        // maps' transforms are 2 x 4 rows per map in the vertex constants,
        // read by [`two_plus_two_maps`].
        n if n.contains("two_plus_two") => t(&["mask", "base", "base2"], &[], 1, false),
        // Cloud layers (the sky's cloud cover, Ascension's cloud plane under
        // the island): two maps multiplied, colour and alpha, alpha blended
        // (`clouds_simple_transparent`), each tiled and scrolled as its
        // slot's rows and overlays say.
        n if n.ends_with("two_alpha_clouds") => t(&["base", "mask"], &[], 1, false),
        // The sky's sun shafts: a mask (rgb x its alpha) times a tiled,
        // scrolling detail, tinted, added.
        // The same outside the sky: Gemini's hologram halo (a ring map
        // through scanlines), the light volumes (`one_add_illum_detail`).
        "sky_one_add_illum_detail" | "one_add_illum_detail" | "add_illum_detail" => t(&["mask", "base"], &[], 4, false),
        // A self-illuminated map tinted by pixel constant 0 (the
        // teleporters' glow), added.
        "one_add_illum" => t(&["base"], &[], 4, false),
        // Compiled (`add_clouds_simple_transparent`): min(1, 2 x bitmap 0 x
        // bitmap 1) x the vertex colour x pixel constant 0's alpha, added;
        // bitmap 1 is often default_multiplicative, 50% grey (Tombstone's
        // sky dome, Gemini's sky, the recharge stations' glow).
        n if n.ends_with("two_add_clouds") || n.ends_with("two_add_clouds_clamped") => t(&["base", "mask"], &[], 4, false),
        // Covenant holo panels (Midship, Desolation, Gemini): compiled
        // (`add_detail_masked`) min(1, 2 x the panel map (bitmap 0) x the
        // static (bitmap 1)) + a readout (bitmap 2, 4 x) x the panel's
        // alpha, faded and added as the clouds are. The first term goes in
        // as the clouds' double multiply; the readout is left out.
        "two_add_detail_masked" => t(&["base", "mask"], &[], 4, false),
        // Compiled (`default_transparent_add`): cube(R) x pixel constant 1 x
        // bitmap 1 + bitmap 3 x pixel constant 3 + bitmap 2's, added; the
        // fusion coils' bloom (bitmap 3, a black cube).
        "two_add_env_illum" => t(&["env", "mask", "", "base"], &[], 4, false),
        n if n.contains("add") => t(&["", "base"], &[], 4, false),
        // Compiled: 2 x base x detail x tint (pixel constant 0), drawn
        // dest x src + src x dest (a double multiply, alpha unused) with a
        // depth bias; Zanzibar's Camp Froman sign, the military crates'
        // stencils. On Zanzibar the multiply master draws nothing (it does
        // on Chill Out), so it goes in alpha blended, the multiply baked
        // into the map (`overlay_texel`).
        "overlay" => t(&["base", "detail"], &[("base", 0), ("detail", 1)], 1, false),
        // Decorator decals (Turf's posters, rubble): the map blended by its
        // alpha; the multiply ones (stains, blast scorches) darken the frame
        // by the map where its alpha covers, baked into an alpha blend as
        // the overlay's is (`decal_multiply_texel`).
        "decorator_decal_paint" | "decorator_decal_paint_multiply" => t(&["base"], &[], 1, false),
        n if n.contains("alpha") && !n.contains("alpha_test") => t(&["base"], &[], 1, false),
        // Anything else: the runtime properties' diffuse map, opaque.
        _ => Template { fallback: true, ..t(&[], &[], 0, false) },
    };
    // Every opaque alpha-test variant (tex_bump_env_alpha_test, ...) cuts out
    // on the base map's alpha, whatever family its slots follow.
    if tpl.transparent == 0 && name.contains("alpha_test") {
        tpl.alpha_tested = true;
    }
    tpl
}

/// Placeholder bitmaps a template binds when a slot is unused. The default
/// cloud noises are content: the teleporters' plasma bands its offset map
/// against `clouds_256`.
pub(super) fn is_placeholder(path: &str) -> bool {
    let p = path.to_ascii_lowercase();
    if p.contains(r"default_bitmaps\bitmaps\clouds_") {
        return false;
    }
    p.contains("default_bitmaps") || p.starts_with("rasterizer\\") || p.ends_with("gray_50_percent") || p.ends_with("color_white")
}

/// Staged bitmaps: PNG (and DDS) per (bitm datum in its file, submap,
/// tint), cube maps as six face PNGs.
#[derive(Default)]
struct Textures {
    done: BTreeMap<(usize, u32, u32, String), Option<String>>,
    cubes: BTreeMap<(usize, u32, String), Option<Vec<String>>>,
    names: BTreeMap<String, usize>,
}

/// One submap of a bitmap tag decoded, its mips largest first.
fn decode_bitmap(cache: &Cache, tag: &Tag<'_>, index: u32) -> Result<Vec<Image>, Error> {
    let textures = cache.textures.as_ref().ok_or_else(|| Error::Unsupported("no textures.dat".into()))?;
    let infos = bitmap::infos(tag);
    let info = infos.get(index as usize).ok_or_else(|| Error::Format(format!("no bitmap {index}")))?;
    let data = bitmap::read_entry(textures, info.offset, info.size)?;
    bitmap::decode(info, &data)
}

/// An image's alpha at (u, v) in 0..1, bilinear, wrapping.
fn sample_alpha(img: &Image, u: f32, v: f32) -> u8 {
    let (w, h) = (img.width as i64, img.height as i64);
    let fx = u * w as f32 - 0.5;
    let fy = v * h as f32 - 0.5;
    let (x0, y0) = (fx.floor() as i64, fy.floor() as i64);
    let (tx, ty) = (fx - x0 as f32, fy - y0 as f32);
    let at = |x: i64, y: i64| img.rgba[((y.rem_euclid(h) * w + x.rem_euclid(w)) * 4 + 3) as usize] as f32;
    let top = at(x0, y0) * (1.0 - tx) + at(x0 + 1, y0) * tx;
    let bottom = at(x0, y0 + 1) * (1.0 - tx) + at(x0 + 1, y0 + 1) * tx;
    (top * (1.0 - ty) + bottom * ty).round().clamp(0.0, 255.0) as u8
}

/// Composite `alpha` (and optional second cutout `also`) into each mip's alpha channel.
fn composite_cutout(mips: &mut Vec<Image>, a: &Image, b: Option<&Image>, combine: bool) {
    if let Some(m0) = mips.first() {
        if (m0.width as u64) * (m0.height as u64) < (a.width as u64) * (a.height as u64) {
            let mut rgba = Vec::with_capacity((a.width * a.height * 4) as usize);
            for y in 0..a.height {
                for x in 0..a.width {
                    let (sx, sy) = (x * m0.width / a.width, y * m0.height / a.height);
                    let at = ((sy * m0.width + sx) * 4) as usize;
                    rgba.extend_from_slice(&m0.rgba[at..at + 4]);
                }
            }
            *mips = vec![Image { width: a.width, height: a.height, rgba }];
        }
    }
    for m in mips.iter_mut() {
        for y in 0..m.height {
            for x in 0..m.width {
                let u = (x as f32 + 0.5) / m.width as f32;
                let v = (y as f32 + 0.5) / m.height as f32;
                let at = ((y * m.width + x) * 4 + 3) as usize;
                let mut cut = sample_alpha(a, u, v);
                if let Some(b) = b {
                    cut = ((cut as u32 * sample_alpha(b, u, v) as u32 + 127) / 255) as u8;
                }
                m.rgba[at] = if combine { ((m.rgba[at] as u32 * cut as u32 + 127) / 255) as u8 } else { cut };
            }
        }
    }
}

/// The plasma_one_channel_self_illumination pass's band, as compiled: 1
/// where the map's alpha is at `level` (pixel constant 2's alpha), falling
/// to 0 a quarter away, sharpened twice by (2x - 1)^2. The pass adds red x
/// band x pixel constant 5 + green x 3 + blue x 4.
fn plasma_band(a: f32, level: f32) -> f32 {
    let above = a - level + 0.501961;
    let below = -a + level + 0.501961;
    let mut x = if below.round_ties_even() >= 1.0 { above * above } else { below * below } * 4.0;
    for _ in 0..2 {
        let s = x.clamp(0.0, 1.0);
        x = x.round_ties_even() * (2.0 * s - 1.0) * (2.0 * s - 1.0);
    }
    x.clamp(0.0, 1.0)
}

/// How many times to repeat a map across and down so a uniform scale tiles
/// it as (u, v) does: `None` when u and v agree. The smaller scale is the
/// one kept, the ratio rounded and held to 16 a side.
fn repeats(u: f32, v: f32) -> Option<(u32, u32)> {
    if u <= 0.0 || v <= 0.0 || (u - v).abs() <= 1e-3 * u.max(v) {
        return None;
    }
    let s = u.min(v);
    let (nu, nv) = ((u / s).round().clamp(1.0, 16.0) as u32, (v / s).round().clamp(1.0, 16.0) as u32);
    (nu * nv > 1).then_some((nu, nv))
}

/// An image repeated `nu` times across and `nv` times down.
fn tile_image(img: &Image, nu: u32, nv: u32) -> Image {
    let (w, h) = (img.width as usize, img.height as usize);
    let (tw, th) = (w * nu as usize, h * nv as usize);
    let mut rgba = vec![0u8; tw * th * 4];
    for y in 0..th {
        let src = &img.rgba[(y % h) * w * 4..(y % h + 1) * w * 4];
        for k in 0..nu as usize {
            let at = (y * tw + k * w) * 4;
            rgba[at..at + w * 4].copy_from_slice(src);
        }
    }
    Image { width: tw as u32, height: th as u32, rgba }
}

/// A chicago map's transform and slide as M_H2_PlasmaAlpha takes them: (u
/// scale, v scale, u offset, v offset) and (u, v) per second. A slide moves
/// `scale` repeats a `period` from `phase`; `chicago_map` gave the phase's
/// share back to the offset, which is added again here.
fn plasma_map(m: &Value) -> ([f32; 4], [f32; 2]) {
    let f = |k: &str| m.get(k).and_then(Value::as_f64).unwrap_or(0.0) as f32;
    let mut xform = [f("map_u_scale"), f("map_v_scale"), f("map_u_offset"), f("map_v_offset")];
    let mut scroll = [0.0; 2];
    for (k, axis) in ["u", "v"].iter().enumerate() {
        let period = f(&format!("{axis}_animation_period"));
        if m.get(format!("{axis}_animation_function")).and_then(Value::as_i64) == Some(6) && period > 0.0 {
            let repeats = f(&format!("{axis}_animation_scale"));
            scroll[k] = repeats / period;
            xform[2 + k] += repeats * (f(&format!("{axis}_animation_phase")) / period).rem_euclid(1.0);
        }
    }
    (xform, scroll)
}

/// An overlay texel (its colour, 0..1), whose double multiply scales the
/// frame by m = 2 x its luminance, as a colour and alpha to blend over it:
/// black at 1 - m where it darkens (exactly the frame x m), clear where it
/// leaves the frame as it is (0.5 grey) or brightens it. Brightening has no
/// blend that holds whatever the frame: drawn as the texel's hue at
/// (m - 1) / 2, a crack map's grey (m 1.01) laid a pale sheet over
/// Sanctuary's dark ceilings, a few percent of display white on a surface
/// a few percent bright.
fn overlay_texel(c: [f32; 3]) -> ([f32; 3], f32) {
    multiply_texel(c, 2.0)
}

/// A texel of a map that multiplies the frame by `gain` x its luminance
/// (a multiply decal 1, a double multiply 2), as a colour and alpha to
/// blend over it (`overlay_texel`).
fn multiply_texel(c: [f32; 3], gain: f32) -> ([f32; 3], f32) {
    let m = gain * (0.299 * c[0] + 0.587 * c[1] + 0.114 * c[2]);
    ([0.0; 3], (1.0 - m).max(0.0))
}

/// A coloured stencil carries its shape in alpha. Keep a strong tint
/// when the coverage-weighted mean colour spans more than half the RGB
/// range. Decide once at full resolution: per-pixel tests can turn small
/// compression differences in a grey scuff into coloured fringes.
fn coloured_stencil(image: &Image) -> bool {
    let mut ink = [0u64; 3];
    let mut weight = 0u64;
    let mut clear = false;
    for p in image.rgba.chunks_exact(4) {
        if p[3] == 0 {
            clear = true;
            continue;
        }
        let a = u64::from(p[3]);
        weight += a;
        for i in 0..3 {
            ink[i] += a * u64::from(p[i]);
        }
    }
    let [r, g, b] = ink;
    clear && 2 * (r.max(g).max(b) - r.min(g).min(b)) > weight * 255
}

/// Approximate a placed decal's per-channel multiply on the alpha master.
/// It cannot sample the background in the game's separate translucency pass.
/// Match the result over mid-grey, retaining the smallest opacity that puts
/// every channel in [0, 1]. Greys still darken any background exactly. Drop
/// only the brightening common to all three channels (a light grey border
/// must stay clear). A luminance-only mask erased green and yellow paint.
fn placed_multiply_texel(rgba: [u8; 4], gain: f32) -> [u8; 4] {
    let [r, g, b, coverage] = rgba;
    let factor = [r, g, b].map(|v| gain * v as f32 / 255.0);
    let excess = (factor[0].min(factor[1]).min(factor[2]) - 1.0).max(0.0);
    let delta = factor.map(|v| v - 1.0 - excess);
    let strength = delta[0].abs().max(delta[1].abs()).max(delta[2].abs());
    if strength == 0.0 {
        return [0; 4];
    }
    let [r, g, b] = delta.map(|d| (127.5 * (1.0 + d / strength)).round() as u8);
    [r, g, b, (coverage as f32 * strength).round() as u8]
}

fn decal_crop(image: &Image, [x0, y0, x1, y1]: [u32; 4]) -> Result<Image, Error> {
    if x0 >= x1 || y0 >= y1 || x1 > image.width || y1 > image.height {
        return Err(Error::Format("invalid decal rectangle".into()));
    }
    let (width, height) = (x1 - x0, y1 - y0);
    let mut rgba = Vec::with_capacity(width as usize * height as usize * 4);
    for y in y0..y1 {
        let start = (y as usize * image.width as usize + x0 as usize) * 4;
        rgba.extend_from_slice(&image.rgba[start..start + width as usize * 4]);
    }
    Ok(Image { width, height, rgba })
}

/// A texel of a multiply decal (`decorator_decal_paint_multiply`): the
/// frame times the map's colour where its alpha covers (white elsewhere),
/// as a colour and alpha to blend over it (`multiply_texel`).
fn decal_multiply_texel(c: [f32; 4]) -> ([f32; 3], f32) {
    let covered = [0, 1, 2].map(|k| 1.0 - c[3] * (1.0 - c[k]));
    multiply_texel(covered, 1.0)
}

/// Whether a role was staged.
fn role_is_set(roles: &BTreeMap<&str, Option<String>>, role: &str) -> bool {
    roles.get(role).is_some_and(|r| r.is_some())
}

/// A colour multiplier, as the suffix of a tinted copy's file name.
fn tint_suffix(gain: [f32; 3]) -> String {
    if gain == [1.0; 3] {
        String::new()
    } else {
        format!("__t{:02x}{:02x}{:02x}", (gain[0] * 100.0).round().min(255.0) as u8, (gain[1] * 100.0).round().min(255.0) as u8, (gain[2] * 100.0).round().min(255.0) as u8)
    }
}

impl Textures {
    /// Stage one submap of a bitmap tag; its PNG's file name, or `None`
    /// (with a note) when it cannot be decoded.
    fn stage(&mut self, cache: &Cache, tag: &Tag<'_>, index: u32, dir: &Path, notes: &mut Vec<String>) -> Option<String> {
        self.stage_with(cache, tag, index, dir, notes, [1.0; 3], "")
    }

    fn stage_overlay(
        &mut self, cache: &Cache, tag: &Tag<'_>, index: u32, dir: &Path, notes: &mut Vec<String>, tint: [f32; 3],
    ) -> Option<String> {
        let key = format!("__overlay{}", tint_suffix(tint));
        self.stage_mapped(cache, tag, index, dir, notes, "__overlay", &key, &mut |mips| {
            for m in mips.iter_mut() {
                for p in m.rgba.chunks_exact_mut(4) {
                    let texel = std::array::from_fn(|k| p[k] as f32 / 255.0 * tint[k]);
                    let (c, a) = overlay_texel(texel);
                    p.copy_from_slice(&[(c[0] * 255.0).round() as u8, (c[1] * 255.0).round() as u8,
                                        (c[2] * 255.0).round() as u8, (a * 255.0).round() as u8]);
                }
            }
            Ok(())
        })
    }

    /// As [`Textures::stage`], each channel scaled by `gain` (clamped), the
    /// file named with `suffix` (a tinted copy of a map is
    /// `<stem>__t<rrggbb>.png`, the tint in hundredths; the lightmap pages,
    /// doubled, keep their plain names, which the bake finds page N by). A
    /// suffix starting `__pm` also multiplies the colour by the map's own
    /// alpha (a shader that draws rgb x a, additive).
    fn stage_with(
        &mut self,
        cache: &Cache,
        tag: &Tag<'_>,
        index: u32,
        dir: &Path,
        notes: &mut Vec<String>,
        gain: [f32; 3],
        suffix: &str,
    ) -> Option<String> {
        let premultiply = suffix.starts_with("__pm");
        self.stage_mapped(cache, tag, index, dir, notes, suffix, suffix, &mut |mips| {
            if gain != [1.0; 3] || premultiply {
                for m in mips {
                    for p in m.rgba.chunks_exact_mut(4) {
                        let a = if premultiply { p[3] as f32 / 255.0 } else { 1.0 };
                        for (c, g) in p[..3].iter_mut().zip(gain) {
                            *c = (*c as f32 * g * a).round().min(255.0) as u8;
                        }
                    }
                }
            }
            Ok(())
        })
    }

    /// As [`Textures::stage`], the decoded mips (largest first) rewritten by
    /// `edit` and the file named with `suffix`; `key` tells apart copies
    /// whose edits differ under one name.
    #[allow(clippy::too_many_arguments)]
    fn stage_mapped(
        &mut self,
        cache: &Cache,
        tag: &Tag<'_>,
        index: u32,
        dir: &Path,
        notes: &mut Vec<String>,
        suffix: &str,
        key: &str,
        edit: &mut dyn FnMut(&mut Vec<Image>) -> Result<(), Error>,
    ) -> Option<String> {
        let key = (tag.file as *const CacheFile as usize, tag.entry.datum, index, key.to_string());
        if let Some(done) = self.done.get(&key) {
            return done.clone();
        }
        let result = (|| -> Result<String, Error> {
            let mut mips = decode_bitmap(cache, tag, index)?;
            edit(&mut mips)?;
            let mut stem = sanitize(tag.name());
            if index > 0 {
                stem = format!("{stem}_{index}");
            }
            stem.push_str(suffix);
            let n = self.names.entry(stem.clone()).or_default();
            *n += 1;
            if *n > 1 {
                stem = format!("{stem}_{}", *n - 1);
            }
            bitmap::write_png(&dir.join("textures").join(format!("{stem}.png")), &mips[0])?;
            if mips.len() > 1 {
                bitmap::write_dds(&dir.join("textures").join(format!("{stem}.dds")), &mips)?;
            }
            Ok(format!("{stem}.png"))
        })();
        let out = match result {
            Ok(png) => Some(png),
            Err(e) => {
                notes.push(format!("bitmap {}[{index}]: {e}", tag.name()));
                None
            }
        };
        self.done.insert(key, out.clone());
        out
    }

    /// Stage `base` with its alpha replaced by `alpha`'s (resampled to each
    /// mip), as `<stem>__cut.png`: the cut-out an alpha-tested template
    /// reads from another map.
    /// With `combine`, the base keeps its own alpha times the cut-out's
    /// (`tex_bump_env_alpha_test_combined`); otherwise the cut-out's alpha
    /// replaces it.
    fn stage_cutout(
        &mut self,
        cache: &Cache,
        base: &Tag<'_>,
        alpha: &Tag<'_>,
        also: Option<&Tag<'_>>,
        combine: bool,
        dir: &Path,
        notes: &mut Vec<String>,
    ) -> Option<String> {
        let mode = if combine { "x" } else { "" };
        let mut key = format!("__cut{mode}{:x}_{:x}", alpha.file as *const CacheFile as usize, alpha.entry.datum);
        if let Some(b) = also {
            key += &format!("_{:x}_{:x}", b.file as *const CacheFile as usize, b.entry.datum);
        }
        self.stage_mapped(cache, base, 0, dir, notes, "__cut", &key, &mut |mips| {
            let a = decode_bitmap(cache, alpha, 0)?.into_iter().next().ok_or_else(|| Error::Format("no image".into()))?;
            let b = match also {
                Some(t) => decode_bitmap(cache, t, 0)?.into_iter().next(),
                None => None,
            };
            composite_cutout(mips, &a, b.as_ref(), combine);
            Ok(())
        })
    }

    /// Stage a plasma map as a CE self-illumination map, `<stem>__glow.png`:
    /// the three channels CE tints by its primary, secondary and plasma
    /// colours hold Halo 2's green, blue and red x `plasma_band` at `level`.
    fn stage_glow(&mut self, cache: &Cache, tag: &Tag<'_>, dir: &Path, notes: &mut Vec<String>, level: f32) -> Option<String> {
        let key = format!("__glow{level}");
        self.stage_mapped(cache, tag, 0, dir, notes, "__glow", &key, &mut |mips| {
            for m in mips.iter_mut() {
                for p in m.rgba.chunks_exact_mut(4) {
                    let band = plasma_band(p[3] as f32 / 255.0, level);
                    p.copy_from_slice(&[p[1], p[2], (p[0] as f32 * band).round() as u8, 255]);
                }
            }
            Ok(())
        })
    }

    /// Stage a cube map's six faces as `<stem>__face<k>.png` in D3D order
    /// (what tools/level/ce_material_spec.py's `cube()` assembles into a
    /// TextureCube), each channel scaled by `gain` (a tinted copy is
    /// `<stem>__t<rrggbb>__face<k>.png`); the six names, or `None` with a
    /// note.
    fn stage_cube(&mut self, cache: &Cache, tag: &Tag<'_>, dir: &Path, notes: &mut Vec<String>, gain: [f32; 3]) -> Option<Vec<String>> {
        let suffix = tint_suffix(gain);
        let key = (tag.file as *const CacheFile as usize, tag.entry.datum, suffix.clone());
        if let Some(done) = self.cubes.get(&key) {
            return done.clone();
        }
        let result = (|| -> Result<Vec<String>, Error> {
            let textures = cache.textures.as_ref().ok_or_else(|| Error::Unsupported("no textures.dat".into()))?;
            let infos = bitmap::infos(tag);
            let info = infos.first().ok_or_else(|| Error::Format("no bitmap".into()))?;
            let data = bitmap::read_entry(textures, info.offset, info.size)?;
            let mut faces = bitmap::decode_cube(info, &data)?;
            for face in &mut faces {
                for px in face.rgba.chunks_exact_mut(4) {
                    for (c, g) in px[..3].iter_mut().zip(gain) {
                        *c = (*c as f32 * g).round().min(255.0) as u8;
                    }
                }
            }
            let stem = format!("{}{suffix}", sanitize(tag.name()));
            let mut names = Vec::new();
            for (k, face) in faces.iter().enumerate() {
                let name = format!("{stem}__face{k}.png");
                bitmap::write_png(&dir.join("textures").join(&name), face)?;
                names.push(name);
            }
            Ok(names)
        })();
        let out = match result {
            Ok(faces) => Some(faces),
            Err(e) => {
                notes.push(format!("cube map {}: {e}", tag.name()));
                None
            }
        };
        self.cubes.insert(key, out.clone());
        out
    }
}

/// A shader's staged summary and the glTF facts it implies.
struct Shader {
    key: String,
    class: &'static str,
    alpha_mode: &'static str,
    double_sided: bool,
    base: Option<String>,
    /// The base map's tiling, baked into TEXCOORD_0.
    base_scale: [f32; 2],
    /// Drawn without a lightmap (Halo 2's glass takes none).
    unlit: bool,
    /// False for a template that draws no colour (`water_edge_blend`
    /// writes only the frame's alpha, a mask the water fades by): its
    /// geometry is left out.
    drawn: bool,
    summary: Value,
}

fn shader_summary(cache: &Cache, shader: Option<Tag<'_>>, dir: &Path, tex: &mut Textures, notes: &mut Vec<String>) -> Shader {
    let Some(shader) = shader else {
        return Shader {
            key: "halo_shader_missing".into(),
            class: "shad",
            alpha_mode: "OPAQUE",
            double_sided: true,
            base: None,
            base_scale: [1.0, 1.0],
            unlit: false,
            drawn: true,
            summary: json!({"tag_path": "", "shader_class": "shad", "shader_type": 0, "shader_flags": 0,
                            "base_map": Value::Null, "detail": {}, "bump": {}, "self_illum": {}, "specular": {}}),
        };
    };
    let root = shader.root;
    let template_name = root
        .tagref(0x00)
        .map(|r| r.name().rsplit('\\').next().unwrap_or("").to_string())
        .unwrap_or_default();
    let tpl = template(&template_name);
    // Postprocess definition 0: bitmaps (12 bytes: datum, submap, log size)
    // and vertex constants (float4: per-map u and v scale first).
    let post = root.block(0x20, 0x7C).get(0);
    let mut roles: BTreeMap<&str, Option<String>> = BTreeMap::new();
    let mut tags: BTreeMap<&str, Tag<'_>> = BTreeMap::new();
    let mut cube_faces: Option<Vec<String>> = None;
    // A placeholder in the base slot of a template that cuts out on another
    // map's alpha, kept for when nothing better turns up (below).
    let mut placeholder_base: Option<Tag<'_>> = None;
    let mut constants: Vec<[f32; 4]> = Vec::new();
    // Pixel constants: D3DCOLOR (B, G, R, A) each, here as RGBA in 0..1.
    let mut pixel: Vec<[f32; 4]> = Vec::new();
    if let Some(p) = post {
        for (slot, b) in p.block(0x04, 0x0C).iter().enumerate() {
            let Some(&role) = tpl.slots.get(slot) else { break };
            if role.is_empty() || roles.contains_key(role) {
                continue;
            }
            let Some(t) = cache.tag(shader.file, b.u32(0)) else { continue };
            // A placeholder is left out. The base of a template that cuts out
            // on another map's alpha falls back to it when the runtime
            // properties name no diffuse map either: Backwash's canopy is
            // color_black with the leaves' outline in its bump map, while
            // Warlock's tower vines (default_detail in the slot) take their
            // colour from the runtime diffuse map, dt_vines_dif.
            if is_placeholder(t.name()) {
                if role == "base" && tpl.alpha_tested && tpl.alpha_from != "base" {
                    placeholder_base = Some(t);
                }
                continue;
            }
            if role == "env" {
                // A 2D reflection map (water_pool's) stands in on every face.
                cube_faces = if bitmap::infos(&t).first().map(|i| i.kind) == Some(2) {
                    tex.stage_cube(cache, &t, dir, notes, [1.0; 3])
                } else {
                    tex.stage(cache, &t, b.u32(4).max(0), dir, notes).map(|png| vec![png; 6])
                };
                continue;
            }
            if role == "plasma" {
                tags.insert(role, t);
                continue;
            }
            roles.insert(role, tex.stage(cache, &t, b.u32(4).max(0), dir, notes));
            tags.insert(role, t);
        }
        constants = p.block(0x14, 0x10).iter().map(|c| [c.f32(0), c.f32(4), c.f32(8), c.f32(12)]).collect();
        pixel = p
            .block(0x0C, 4)
            .iter()
            .map(|c| [c.u8(2) as f32 / 255.0, c.u8(1) as f32 / 255.0, c.u8(0) as f32 / 255.0, c.u8(3) as f32 / 255.0])
            .collect();
    }
    // The runtime properties' diffuse map when the template table found no base.
    if roles.get("base").cloned().flatten().is_none() {
        if let Some(t) = root.block(0x0C, 0x50).get(0).and_then(|rp| rp.tagref(0x00)).and_then(|r| cache.follow(r)) {
            if !is_placeholder(t.name()) {
                roles.insert("base", tex.stage(cache, &t, 0, dir, notes));
                // Only a cut needs its tag (below); tinting and tiling, which
                // also read `tags`, keep drawing this map as they did.
                if tpl.alpha_tested && tpl.alpha_from != "base" {
                    tags.insert("base", t);
                }
            }
        }
    }
    if roles.get("base").cloned().flatten().is_none() {
        if let Some(t) = placeholder_base {
            roles.insert("base", tex.stage(cache, &t, 0, dir, notes));
            tags.insert("base", t);
        }
    }
    if tpl.alpha_tested && tpl.alpha_from != "base" {
        // A combined template whose own alpha map is not the bump map cuts on
        // the bump map's alpha as well: Elongation's rebar keeps its outline
        // only there (solid base, alpha_white in its alpha slot, which is a
        // placeholder and so never staged); the chainlink fence has the same
        // holes in base and bump.
        let bump = if tpl.alpha_combined && tpl.alpha_from != "bump" { tags.get("bump") } else { None };
        let (alpha, also) = match tags.get(tpl.alpha_from) {
            Some(a) => (Some(a), bump),
            None => (bump, None),
        };
        if let (Some(b), Some(a)) = (tags.get("base"), alpha) {
            let cut = tex.stage_cutout(cache, b, a, also, tpl.alpha_combined, dir, notes);
            roles.insert("base", cut);
        }
    }
    // The plasma pass's colours as CE's three self-illumination channels
    // (`Textures::stage_glow`): pixel constants 3 and 4 always on, 5 the
    // band's, baked into the map, so CE's plasma ridge is left dark.
    let mut glow_channels = Value::Null;
    if template_name == "tex_bump_illum_3_channel" && role_is_set(&roles, "self_illum") {
        let c = |i: usize| pixel.get(i).map(|c| vec![c[0], c[1], c[2]]).unwrap_or(vec![0.0; 3]);
        glow_channels = json!([{"on": c(4)}, {"on": c(6)}, {"on": [0.0, 0.0, 0.0], "off": c(7)}]);
    } else if template_name == "tex_env_3_channel_illum" && role_is_set(&roles, "self_illum") {
        // Verified from `tex_env_3_channel_illum` stem remap table (Triplicate):
        // pass constants 0x83/0x84/0x85 map to shader pixel constants 8, 9, 10.
        let c = |i: usize| pixel.get(i).map(|c| vec![c[0], c[1], c[2]]).unwrap_or(vec![0.0; 3]);
        glow_channels = json!([{"on": c(8)}, {"on": c(9)}, {"on": [0.0, 0.0, 0.0], "off": c(10)}]);
    } else if template_name.starts_with("tex_bump_env_illum_3_channel")
        && role_is_set(&roles, "self_illum")
        && pixel.len() >= 11
    {
        let c = |i: usize| pixel.get(i).map(|c| vec![c[0], c[1], c[2]]).unwrap_or(vec![0.0; 3]);
        let (c8, c9, c10) = (c(8), c(9), c(10));
        if c8.iter().chain(&c9).chain(&c10).any(|&v| v > 1e-4) {
            glow_channels = json!([{"on": c8}, {"on": c9}, {"on": [0.0, 0.0, 0.0], "off": c10}]);
        }
    }
    if let Some(t) = tags.get("plasma") {
        let c = |i: usize| pixel.get(i).map(|c| vec![c[0], c[1], c[2]]).unwrap_or(vec![0.0; 3]);
        let glow = tex.stage_glow(cache, t, dir, notes, pixel.get(2).map(|c| c[3]).unwrap_or(0.0));
        roles.insert("self_illum", glow);
        glow_channels = json!([{"on": c(3)}, {"on": c(4)}, {"on": [0.0, 0.0, 0.0], "off": c(5)}]);
    }
    let role = |r: &str| roles.get(r).cloned().flatten();
    let rgb = |c: Option<&[f32; 4]>| -> [f32; 3] { c.map(|c| [c[0], c[1], c[2]]).unwrap_or([1.0; 3]) };
    let mul = |a: [f32; 3], b: [f32; 3]| [a[0] * b[0], a[1] * b[1], a[2] * b[2]];
    let scale = |r: &str| -> [f32; 2] {
        tpl.tiling
            .iter()
            .find(|(n, _)| *n == r)
            .and_then(|&(_, i)| constants.get(i))
            .map(|c| [if c[0] == 0.0 { 1.0 } else { c[0] }, if c[1] == 0.0 { 1.0 } else { c[1] }])
            .unwrap_or([1.0, 1.0])
    };
    let base_scale = scale("base");
    let key = sanitize(shader.name());
    let base = role("base");
    let mut unlit = false;
    let glass = template_name.contains("one_alpha_env")
        || template_name == "two_alpha_env_illum"
        || template_name == "two_alpha_env_detail"
        || template_name == "roadsign_glass_newmombasa";
    let (class, alpha_mode, double_sided, base, summary) = if glass && !template_name.starts_with("sky_") {
        // Glass (one_alpha_env, one_alpha_env_illum; the compiled MCC shader
        // read back): colour = base.rgb * albedo tint * base.a + cube(R) *
        // env tint * specular mask, both scaled by a tint between the facing
        // and glancing colours; unlit. As CE's shader_transparent_glass: the
        // diffuse pass draws the base copy tinted by the albedo and facing
        // tints (flag bit 3 makes the bump map the reflection's specular
        // mask), the reflection pass the cube, tinted by the environment and
        // facing/glancing tints. Pixel constants: 0 env tint, 1 albedo tint;
        // vertex constants: 0 facing tint, 1 glancing tint.
        unlit = true;
        let albedo_idx = if template_name == "roadsign_glass_newmombasa" { 2 } else { 1 };
        let albedo = rgb(pixel.get(albedo_idx));
        let facing = rgb(constants.get(0));
        let glancing = rgb(constants.get(1));
        let env = rgb(pixel.get(0));
        let tinted = tags.get("base").and_then(|t| tex.stage_with(cache, t, 0, dir, notes, mul(albedo, facing), &tint_suffix(mul(albedo, facing))));
        let reflects = cube_faces.is_some();
        let norm_refl = |c: [f32; 3]| -> (f32, [f32; 3]) {
            let lum = c[0].max(c[1]).max(c[2]).max(0.0);
            if !reflects {
                (0.0, [1.0, 1.0, 1.0])
            } else if lum > 1e-4 {
                (lum, [c[0] / lum, c[1] / lum, c[2] / lum])
            } else {
                (0.0, [1.0, 1.0, 1.0])
            }
        };
        let (perp_b, perp_t) = norm_refl(mul(env, facing));
        let (para_b, para_t) = norm_refl(mul(env, glancing));
        let mut s = json!({
            "tag_path": shader.name(), "shader_class": "sgla", "h2_template": template_name,
            "shader_flags": 12, "base_map": tinted,
            "tag": {
                "flags": 12,
                "diffuse_map": {"file": tinted}, "diffuse_map_scale": 1.0,
                "bump_map": {"file": role("mask")}, "bump_map_scale": 1.0,
                "reflection_map": cube_faces.as_ref().map(|f| json!({"faces": f})),
                "reflection_type": 1,
                "perpendicular_brightness": perp_b,
                "parallel_brightness": para_b,
                "perpendicular_tint_color": perp_t,
                "parallel_tint_color": para_t,
                "background_tint_color": [0.0, 0.0, 0.0],
            },
        });
        if let Some(si) = role("self_illum") {
            s["self_illum"] = json!({"map": si, "map_scale": 1.0, "additive": true});
        }
        ("sgla", "BLEND", true, tinted, s)
    } else if template_name.starts_with("water_pool")
        || matches!(template_name.as_str(), "ocean_static" | "ocean_static_opaque_blend" | "water_static")
    {
        // Water as CE's own (`shader_transparent_water`, `M_CE_Water` +
        // `M_CE_WaterBackground`): `flags & 1` enables base-alpha reflection
        // masking (`M_CE_Water`), `flags & 2` emits `M_CE_WaterBackground`
        // (`merge_ce_scene.py:1402`) so `ocean_static`'s `base_map` RGB draws
        // beneath the rippled Fresnel reflection even when no cubemap is bound.
        let ripples = [(0.6, 0.0, 0.04, 4), (0.4, 1.2, 0.06, 7)].map(|(c, angle, v, repeats)| {
            json!({"contribution_factor": c, "animation_angle": angle, "animation_velocity": v,
                   "map_repeats": repeats, "map_index": 0, "map_offset": [0.0, 0.0]})
        });
        let water_base = role("base");
        let water_flags = (if cube_faces.is_some() { 1 } else { 0 }) | (if water_base.is_some() { 2 } else { 0 });
        let w = json!({
            "tag_path": shader.name(), "shader_class": "swat", "h2_template": template_name,
            "base_map": water_base, "fogged": true,
            "tag": {
                "flags": water_flags,
                "base_map": {"file": water_base},
                "reflection_map": cube_faces.as_ref().map(|f| json!({"faces": f})),
                "view_perpendicular_brightness": 0.0, "view_parallel_brightness": 0.72,
                "view_perpendicular_tint_color": [1.0, 1.0, 1.0], "view_parallel_tint_color": [1.0, 1.0, 1.0],
                "ripple_animation_angle": 0.0, "ripple_animation_velocity": 0.0, "ripple_scale": 1.0,
                "ripple_mipmap_levels": 1, "ripples": ripples,
                "ripple_map_files": {"0": {"file": role("ripple")}},
            },
        });
        return Shader { key, class: "swat", alpha_mode: "BLEND", double_sided: true, base: water_base, base_scale,
                        unlit, drawn: true, summary: w };
    } else if tpl.transparent > 0 {
        let blend = (tpl.transparent - 1) as i64;
        let stem = root.tagref(0x00).and_then(|r| cache.follow(r));
        let slots = template_slots(stem.as_ref());
        let transforms = bitmap_transforms(&slots, &constants);
        let scroll = slot_scroll(post, &slots);
        let mut stencils: Option<Vec<Value>> = None;
        // A map by the shader bitmap its role is (the template's slot order).
        let bitmap_of = |r: &str| tpl.slots.iter().position(|s| *s == r).unwrap_or(0);
        let map = |file: Option<String>, b: usize, function: i64| {
            let mut m = chicago_map(file, b, function, &transforms, &scroll);
            if template_name.ends_with("_clamped") && m.get("rotation_animation_function").is_some() {
                m["flags"] = json!(12); // clamp U and V past the rotated corners
            }
            m
        };
        // plasma_alpha's own drawing (M_H2_PlasmaAlpha), beside the chicago
        // approximation the CE masters can draw.
        let mut plasma: Option<Value> = None;
        // The vertex colour's alpha runs from a glancing alpha to a facing
        // one by N.V (the sun shafts' constants 7.w and 6.w, the holo
        // template's 11.w and 10.w): where the facing one is higher, a
        // volume seen edge-on vanishes. CE's chicago fades the same way
        // (`framebuffer_fade_mode` 2, |N.V|). Desolation's light shafts
        // were solid white slabs without it.
        let fades = |facing: usize, glancing: usize| {
            let a = |i: usize| constants.get(i).map(|c| c[3]).unwrap_or(0.0);
            constants.len() > facing.max(glancing) && a(facing) > a(glancing)
        };
        let mut fade_mode = 0;
        let mut additive_fade = None;
        let (maps, base, two_sided) = if template_name.contains("two_plus_two") {
            // mask * A * B, alpha the product of theirs (the compiled shader
            // multiplies all three, whatever the name says), two-sided.
            let maps = vec![map(role("mask"), bitmap_of("mask"), 2), map(role("base"), bitmap_of("base"), 2),
                            map(role("base2"), bitmap_of("base2"), 0)];
            (maps, base, true)
        } else if template_name.ends_with("two_alpha_clouds") {
            // Compiled: bitmap 0 x bitmap 1, rgba; source alpha blend,
            // two-sided.
            let maps = vec![map(role("mask"), bitmap_of("mask"), 2), map(role("base"), bitmap_of("base"), 0)];
            (maps, role("base"), true)
        } else if template_name.ends_with("two_add_clouds")
            || template_name.ends_with("two_add_clouds_clamped")
            || template_name == "two_add_detail_masked"
        {
            // 2 x base x mask as CE's double multiply, or the base alone
            // where the mask is default_multiplicative (2 x 50% grey).
            // A black first frame needn't mean an empty layer. Keep the
            // textures and the dark resting state until the pulse is driven.
            if pixel.first().is_some_and(|c| c[3] == 0.0) {
                additive_fade = Some(0.0);
            }
            let maps = match (role("base"), role("mask")) {
                (Some(b), Some(m)) => vec![map(Some(b), bitmap_of("base"), 3), map(Some(m), bitmap_of("mask"), 0)],
                (b, _) => vec![map(b, bitmap_of("base"), 0)],
            };
            if template_name == "two_add_detail_masked" && fades(10, 11) {
                fade_mode = 2;
            }
            (maps, role("base"), true)
        } else if ["sky_one_add_illum_detail", "one_add_illum_detail", "add_illum_detail"].contains(&template_name.as_str()) {
            // Compiled: 2 x tint (pixel constant 0) x vertex colour x mask.rgb
            // x mask.a x detail.rgb, added. The vertex colour fades from the
            // facing colour (vertex constant 4, alpha 6.w) to the glancing
            // one (5, 7.w) as (N.V)^2 when the glancing alpha is 0: the
            // facing colour goes in, its alpha as the chicago fade (`fades`).
            // Mask: bitmap 0, rows 0-1; detail: bitmap 1, rows 2-3.
            let tint = rgb(pixel.get(0));
            // `add_illum_detail` has no view-dependent colour: its five
            // constants are the two maps' transforms.
            // The facing colour's alpha (6.w) scales it too: 1 on the sun
            // shafts, 0.15 on Gemini's white volumes.
            let (facing, alpha) = if constants.len() >= 8 {
                (rgb(constants.get(4)), constants.get(6).map(|c| c[3]).unwrap_or(1.0))
            } else {
                ([1.0; 3], 1.0)
            };
            let gain: [f32; 3] = std::array::from_fn(|k| 2.0 * tint[k] * facing[k] * alpha);
            let mask = tags
                .get("mask")
                .and_then(|t| tex.stage_with(cache, t, 0, dir, notes, gain, &format!("__pm{}", tint_suffix(gain))));
            let maps = vec![map(mask.clone(), bitmap_of("mask"), 2), map(role("base"), bitmap_of("base"), 0)];
            if fades(6, 7) {
                fade_mode = 2;
            }
            (maps, mask, true)
        } else if template_name == "waves" {
            // (A + B) x mask x C as CE's chain: each map's function folds
            // in the next; the last keeps the alpha.
            let mut mask = map(role("mask"), bitmap_of("mask"), 2);
            mask["alpha_function"] = json!(0);
            let maps = vec![map(role("base"), bitmap_of("base"), 4), map(role("base2"), bitmap_of("base2"), 2), mask,
                            map(role("base3"), bitmap_of("base3"), 0)];
            (maps, role("base"), true)
        } else if template_name == "plasma_alpha" || template_name == "particle_plasma" {
            // noise A * noise B (* mask.a for plasma_alpha), added to the frame,
            // in the colour the compiled shader's bands average to (`plasma_tint`),
            // baked into noise A. Both `plasma_alpha_1.asm` and `particle_plasma_1.asm`
            // sample noise A's blue and noise B's red with identical 3-band constants.
            let hist = |r: &str, channel: usize| tags.get(r).and_then(|t| histogram(cache, t, channel));
            let tint = plasma_tint(&pixel, hist("noise_a", 2).as_ref(), hist("noise_b", 0).as_ref());
            let a = tags.get("noise_a").and_then(|t| tex.stage_with(cache, t, 0, dir, notes, tint, &tint_suffix(tint)));
            let is_plasma_alpha = template_name == "plasma_alpha";
            let mut noise_b = map(role("noise_b"), bitmap_of("noise_b"), if is_plasma_alpha { 2 } else { 0 });
            if is_plasma_alpha {
                noise_b["flags"] = json!(2);
            }
            let mut maps = vec![map(a.clone(), bitmap_of("noise_a"), 2), noise_b];
            let pm = |r: &str| {
                let (xform, scroll) = plasma_map(&map(role(r), bitmap_of(r), 0));
                json!({"file": role(r), "xform": xform, "scroll": scroll})
            };
            let c = |i: usize| pixel.get(i).map(|c| [c[0], c[1], c[2]]).unwrap_or([0.0; 3]);
            if is_plasma_alpha {
                maps.push(map(role("mask"), bitmap_of("mask"), 0));
                plasma = Some(json!({
                    "noise_a": pm("noise_a"), "noise_b": pm("noise_b"), "mask": pm("mask"),
                    "color0": c(0), "color1": c(1), "color3": c(3), "fade": pixel.get(2).map(|c| c[3]).unwrap_or(0.0),
                }));
            } else {
                plasma = Some(json!({
                    "template": template_name,
                    "noise_a": pm("noise_a"), "noise_b": pm("noise_b"),
                    "color0": c(0), "color1": c(1), "color3": c(3), "fade": pixel.get(2).map(|c| c[3]).unwrap_or(0.0),
                }));
            }
            (maps, a.or(base), true)
        } else if matches!(
            template_name.as_str(),
            "plasma_light_gel" | "plasma_mask_offset" | "plasma_shield" | "plasma_shield_change_color" | "overshield"
        ) {
            // `plasma_light_gel_0.asm`: `t2.rgb * band(t0.b, t1.r)` (no cb0 tints).
            // `plasma_mask_offset` / `plasma_shield*` / `overshield`: wire all staged
            // roles into the chicago multiply chain without dropping any bitmaps.
            let role_order: &[&str] = match template_name.as_str() {
                "plasma_light_gel" => &["noise_a", "noise_b", "mask"],
                "plasma_mask_offset" => &["noise_a", "noise_b", "base", "mask"],
                _ => &["noise_a", "noise_b"],
            };
            let active: Vec<(&str, String)> = role_order
                .iter()
                .filter_map(|&r| role(r).map(|f| (r, f)))
                .collect();
            let n = active.len();
            let maps: Vec<Value> = active
                .iter()
                .enumerate()
                .map(|(idx, (r, f))| map(Some(f.clone()), bitmap_of(r), if idx + 1 < n { 2 } else { 0 }))
                .collect();
            let pm = |r: &str| {
                let (xform, scroll) = plasma_map(&map(role(r), bitmap_of(r), 0));
                json!({"file": role(r), "xform": xform, "scroll": scroll})
            };
            let c = |i: usize| pixel.get(i).map(|c| [c[0], c[1], c[2]]).unwrap_or([0.0; 3]);
            plasma = Some(json!({
                "template": template_name,
                "noise_a": pm("noise_a"),
                "noise_b": pm("noise_b"),
                "base": pm("base"),
                "mask": pm("mask"),
                "color0": c(0),
                "color1": c(1),
                "color3": c(3),
                "fade": pixel.get(2).map(|c| c[3]).unwrap_or(0.0),
                "change_color": template_name == "plasma_shield_change_color",
            }));
            let first_file = active.first().map(|(_, f)| f.clone()).or(base);
            (maps, first_file, true)
        } else if template_name == "meter_active_camo" || template_name == "waypoint_emblem" {
            let second_role = if template_name == "meter_active_camo" { "mask" } else { "detail" };
            let mut maps = Vec::new();
            if let Some(b) = role("base") {
                maps.push(map(Some(b), bitmap_of("base"), if role(second_role).is_some() { 2 } else { 0 }));
            }
            if let Some(s) = role(second_role) {
                maps.push(map(Some(s), bitmap_of(second_role), 0));
            }
            (maps, role("base"), true)
        } else {
            // The sky's layers: the base, tinted by the albedo tint (pixel
            // constant 1), blended by its alpha. one_add_illum's compiled
            // shader: base.rgb x pixel constant 0 x the vertex colour, added;
            // overlay's: the base x its tint (pixel constant 0), double
            // multiplied.
            let tint_at = match template_name.as_str() {
                "one_add_illum" | "overlay" => 0,
                "two_add_env_illum" => 3,
                _ => 1,
            };
            let tinted = match (tags.get("base"), pixel.get(tint_at)) {
                (Some(t), c) if template_name == "overlay" => {
                    let tint = c.map(|c| [c[0], c[1], c[2]]).unwrap_or([1.0; 3]);
                    let first = tex.stage_overlay(cache, t, 0, dir, notes, tint);
                    let count = bitmap::infos(t).len();
                    if count > 1 && post.is_some_and(|p| random_bitmap(p, &slots, bitmap_of("base"), count)) {
                        // The merged scene uses the tinted alpha blend. A moving
                        // prop uses the original image in a multiply material.
                        // A missing frame must never shift the remaining indices.
                        stencils = (0..count as u32).map(|i| {
                            let raw = tex.stage(cache, t, i, dir, notes)?;
                            let overlay = tex.stage_overlay(cache, t, i, dir, notes, tint)?;
                            Some(json!({"raw": raw, "overlay": overlay}))
                        }).collect();
                    }
                    first
                }
                (Some(t), _) if template_name == "decorator_decal_paint_multiply" => {
                    tex.stage_mapped(cache, t, 0, dir, notes, "__multiply", "__multiply", &mut |mips| {
                        for m in mips.iter_mut() {
                            for p in m.rgba.chunks_exact_mut(4) {
                                let (c, a) = decal_multiply_texel([p[0], p[1], p[2], p[3]].map(|v| v as f32 / 255.0));
                                p.copy_from_slice(&[(c[0] * 255.0).round() as u8, (c[1] * 255.0).round() as u8,
                                                    (c[2] * 255.0).round() as u8, (a * 255.0).round() as u8]);
                            }
                        }
                        Ok(())
                    })
                }
                (Some(t), Some(c)) if [c[0], c[1], c[2]] != [1.0; 3] => tex.stage_with(cache, t, 0, dir, notes, [c[0], c[1], c[2]], &tint_suffix([c[0], c[1], c[2]])),
                _ => base,
            };
            let b = bitmap_of("base");
            let function = if template_name == "overlay" && role("detail").is_some() { 2 } else { 0 };
            let mut stages = vec![if scroll.get(&b).is_some_and(|axes| axes.iter().any(Option::is_some)) {
                map(tinted.clone(), b, function)
            } else {
                json!({"map": {"file": tinted}, "color_function": function, "alpha_function": function,
                       "map_u_scale": base_scale[0], "map_v_scale": base_scale[1]})
            }];
            if template_name == "overlay" {
                if let Some(det) = role("detail") {
                    let ds = scale("detail");
                    stages.push(json!({
                        "map": {"file": det},
                        "color_function": 0,
                        "alpha_function": 0,
                        "map_u_scale": ds[0],
                        "map_v_scale": ds[1],
                    }));
                }
            }
            (stages, tinted, true)
        };
        let flags = if two_sided { 4 } else { 0 };
        // Unfogged: these templates' compiled shaders have no fog term and
        // their stems no fog pass (Ascension's cloud plane draws over the
        // planar fog, not in it); tools/level/ce_material_spec.py leaves
        // their fog out.
        let mut s = json!({
            "tag_path": shader.name(), "shader_class": "schi", "h2_template": template_name,
            "shader_flags": flags, "framebuffer_blend_function": blend, "base_map": base, "fogged": false,
            "tag": {"flags": flags, "framebuffer_blend_function": blend, "maps": maps},
        });
        if let Some(p) = plasma {
            s["h2_plasma"] = p;
        }
        if let Some(images) = stencils {
            s["h2_stencils"] = Value::Array(images);
        }
        if let Some(fade) = additive_fade {
            s["h2_additive_fade"] = json!(fade);
        }
        if fade_mode > 0 {
            s["tag"]["framebuffer_fade_mode"] = json!(fade_mode);
        }
        if matches!(template_name.as_str(), "meter_active_camo" | "waypoint_emblem") {
            let pc = |i: usize| pixel.get(i).copied().unwrap_or([1.0, 1.0, 1.0, 1.0]);
            s["h2_specialized"] = json!({
                "option": template_name,
                "base_map": role("base"),
                "mask_map": role("mask"),
                "detail_map": role("detail"),
                "pixel_color0": pc(0),
                "pixel_color1": pc(1),
            });
        }
        ("schi", "BLEND", two_sided, base, s)
    } else {
        let detail2 = role("detail2");
        // A second detail blends over the first by the base map's alpha,
        // CE's "blended" environment type, which draws its primary detail
        // where the alpha is high. Halo 2 draws its second detail there
        // (Lockout's snow is where composite_block_snow's alpha is high), so
        // the second detail goes in as the primary.
        // Each map at its tiling relative to the base, which is in UV0. CE
        // takes one scale per map, Halo 2 a u and a v scale (the palm bark's
        // detail and bump 2 x 12, the beach's detail 128 x 64): a map tiled
        // unevenly goes in as a copy repeated to the ratio (`repeats`), at
        // the smaller scale. Read as u alone, the palm's detail was
        // stretched six times along the trunk.
        // Specular (see `specular_constants`): CE's lightmap specular is
        // Halo 2's lobe, masked by the base map's alpha; Turf's door
        // frames and posts (`matte_grey`, brushed streaks in the alpha)
        // drew flat grey without it. A template that cuts out on another
        // map's alpha has that cut staged in the base's alpha, which would
        // make the whole surface shine; it is left without.
        let cut_elsewhere = tpl.alpha_tested && tpl.alpha_from != "base";
        // A base map with no authored mask (alpha 1 everywhere: DXT1 with
        // no transparent texels, Coagulation's cliffs, Turf's stucco garage
        // doors, Backwash's tree trunks) shone all over like plastic: Halo
        // 2's surfaces read flat there. Only an authored mask (Turf's
        // brushed door frames, alpha 0.42 on average) takes specular.
        let masked = base.as_deref().is_some_and(|b| !alpha_is_flat(&dir.join("textures").join(b)));
        let stem = root.tagref(0x00).and_then(|r| cache.follow(r));
        let specular = stem.as_ref().filter(|_| !cut_elsewhere && masked).and_then(specular_constants).and_then(|(a, b)| {
            let c = |i: usize| constants.get(i).map(|c| [c[0], c[1], c[2]]).unwrap_or([0.0; 3]);
            let (facing, glancing) = (c(a), c(b));
            facing.iter().chain(glancing.iter()).any(|&v| v > 0.0).then_some((facing, glancing))
        });
        // CE's mask is not the base's alpha alone: the masters multiply the
        // bump map's alpha in and, for the blended type, take the two
        // details' alphas blended by the base's (lerp(secondary, primary,
        // base)). With specular, the maps go in with the alpha that leaves
        // Halo 2's mask: the bump and primary detail at 1, a second detail
        // at 0. Coagulation's ground had details at alpha 1, so its mask
        // was 1 everywhere and the pebble bump glinted white over the grass
        // its base alpha leaves unmasked.
        let mut tiled = |r: &str, alpha: Option<u8>| -> (Option<String>, f32) {
            let s = scale(r);
            let (ru, rv) = (s[0] / base_scale[0], s[1] / base_scale[1]);
            let rep = repeats(ru, rv);
            match tags.get(r) {
                Some(t) if rep.is_some() || alpha.is_some() => {
                    let (nu, nv) = rep.unwrap_or((1, 1));
                    let mut suffix = if rep.is_some() { format!("__x{nu}y{nv}") } else { String::new() };
                    if let Some(a) = alpha {
                        suffix.push_str(&format!("__a{a}"));
                    }
                    let file = tex.stage_mapped(cache, t, 0, dir, notes, &suffix, &suffix, &mut |mips| {
                        for m in mips.iter_mut() {
                            if rep.is_some() {
                                *m = tile_image(m, nu, nv);
                            }
                            if let Some(a) = alpha {
                                for p in m.rgba.chunks_exact_mut(4) {
                                    p[3] = a;
                                }
                            }
                        }
                        Ok(())
                    });
                    (file, ru / nu as f32)
                }
                _ => (role(r), ru),
            }
        };
        let one = specular.map(|_| 255u8);
        let zero = specular.map(|_| 0u8);
        let (bump, bump_scale) = tiled("bump", one);
        let ((primary, primary_scale), (secondary, secondary_scale)) = match detail2 {
            Some(_) => (tiled("detail2", one), tiled("detail", zero)),
            None => (tiled("detail", one), (None, 1.0)),
        };
        let s = json!({
            "tag_path": shader.name(), "shader_class": "shad", "h2_template": template_name,
            "h2_material": root.sid(0x08),
            "shader_type": if secondary.is_some() { 1 } else { 0 },
            "shader_flags": 0,
            "base_map": base,
            "base_map_has_alpha": tpl.alpha_tested,
            "detail": {
                "function": 0,
                "primary": primary, "primary_scale": primary_scale,
                "secondary": secondary, "secondary_scale": secondary_scale,
                "micro": Value::Null, "micro_scale": 1.0, "micro_function": 0,
            },
            "bump": {"map": bump, "scale": bump_scale},
            "self_illum": {"map": role("self_illum"), "map_scale": self_illum_map_scale(&tpl, &constants, base_scale), "on_color": [1.0, 1.0, 1.0], "channels": glow_channels},
            "specular": {"flags": 0, "brightness": 0.0},
        });
        let mut s = s;
        // The base map's animated translation (an opaque shader's texture
        // transform overlays, as `slot_scroll` reads a transparent one's):
        // Zanzibar's rotating_metal scrolls in u once every 2 s, the drum
        // under the spindle grate turning.
        {
            let stem = root.tagref(0x00).and_then(|r| cache.follow(r));
            let slots = template_slots(stem.as_ref());
            let scroll = slot_scroll(post, &slots);
            let axis = |m: Option<(f32, f32, f32)>| m.map(|(p, r, ph)| json!([p, r, ph]));
            if let Some(b) = tpl.slots.iter().position(|r| *r == "base") {
                if let Some(sc) = scroll.get(&b) {
                    if sc[0].is_some() || sc[1].is_some() {
                        s["base_scroll"] = json!({"u": axis(sc[0]), "v": axis(sc[1])});
                    }
                }
            }
            let mut extra_scrolls = serde_json::Map::new();
            for (slot_idx, slot_name) in tpl.slots.iter().enumerate() {
                if slot_name.is_empty() || *slot_name == "base" {
                    continue;
                }
                if let Some(sc) = scroll.get(&slot_idx) {
                    if sc[0].is_some() || sc[1].is_some() {
                        extra_scrolls.insert(
                            (*slot_name).to_string(),
                            json!({"u": axis(sc[0]), "v": axis(sc[1])}),
                        );
                    }
                }
            }
            if !extra_scrolls.is_empty() {
                s["h2_scrolls"] = Value::Object(extra_scrolls);
            }
        }
        if matches!(
            template_name.as_str(),
            "emblem_flag" | "active_camo_opaque" | "scope"
        ) {
            let pc = |i: usize| pixel.get(i).copied().unwrap_or([1.0, 1.0, 1.0, 1.0]);
            s["h2_specialized"] = json!({
                "option": template_name,
                "bump_map": bump,
                "base_map": base,
                "detail_map": primary,
                "self_illum": role("self_illum"),
                "pixel_color0": pc(0),
                "pixel_color1": pc(1),
            });
        }
        if let Some((facing, glancing)) = specular {
            {
                s["specular"] = json!({
                    "flags": 4, "brightness": 1.0,
                    "perpendicular_color": facing, "parallel_color": glancing,
                });
            }
        }
        // The change colour as CE's shader_model takes it (MCC's
        // ShaderModel): the mask in the multipurpose map's alpha, the
        // object's colour A from its block of the object lighting page.
        // Only placed objects have one; tools/level/ce_material_spec.py
        // leaves the BSP's copies of the shader without it.
        if let Some(t) = tags.get("change") {
            let mp = tex.stage_mapped(cache, t, 0, dir, notes, "__mp", "__mp", &mut |mips| {
                for m in mips.iter_mut() {
                    for p in m.rgba.chunks_exact_mut(4) {
                        let mask = ((p[0] as u32 + p[1] as u32 + p[2] as u32) / 3) as u8;
                        p.copy_from_slice(&[0, 0, 255, mask]);
                    }
                }
                Ok(())
            });
            if mp.is_some() {
                s["model"] = json!({"multipurpose": mp, "change_color_source": 1, "detail_mask": 0});
            }
        }
        // Halo 2's self-illumination pass: the glow map times a tint (pass
        // constant 1, which the template takes from one of the shader's
        // pixel constants, or an animation drives), added over the lit
        // surface, not lit with it: the light fixtures' maps are black
        // where they glow.
        if role_is_set(&roles, "self_illum") && glow_channels.is_null() {
            let glow_slot = tpl.slots.iter().position(|r| *r == "self_illum");
            let stem = root.tagref(0x00).and_then(|r| cache.follow(r));
            if let Some(g) = glow_slot.and_then(|b| illum_tint(stem.as_ref(), b, post, &pixel)) {
                s["self_illum"]["additive"] = json!(true);
                s["self_illum"]["channels"] = json!([g]);
            }
        }
        if template_name.contains("env") || template_name.starts_with("prt_") {
            if let Some(r) = env_reflection(cache, &shader, post, &pixel, dir, tex, notes) {
                s["reflection"] = r;
            }
        }
        ("shad", if tpl.alpha_tested { "MASK" } else { "OPAQUE" }, false, base, s)
    };
    // water_edge_blend writes only alpha (D3DRS_COLORWRITEENABLE 0x8);
    // render_layer_disabled skips color output; 2D HUD widget templates have
    // no world-geometry color pass.
    let drawn = !matches!(
        template_name.as_str(),
        "water_edge_blend"
            | "render_layer_disabled"
            | "ammo_meter"
            | "dashlight_generic"
            | "player_training"
            | "shield_test"
            | "text_flash"
            | "waypoint_arrow"
            | "waypoint_arrow_meter"
            | "waypoint_icon_meter"
            | "widget_gradient_flash"
            | "widget_legacy_meter"
            | "widget_meter_custom"
            | "widget_simple_custom"
            | "widget_simple_flash"
    );
    Shader { key, class, alpha_mode, double_sided, base, base_scale, unlit, drawn, summary }
}

/// A template's passes, in order: its postprocess definition (stem +0x58,
/// 0x28) holds five {count, address} blocks; +0x10 the passes (10 bytes: the
/// `spas` reference, then a u16 range of implementations), +0x18 the
/// implementations (6 bytes: u16 ranges of remappings for the bitmaps, the
/// pixel constants and the vertex constants) and +0x20 the remappings (4
/// bytes: u16 descriptor, u8, u8 source). A range is its start in the low
/// 9 bits and its count above. Each pass comes with the shader vertex
/// constants it feeds vertex registers 10 and 11 (source slot 7), if any.
fn template_passes(stem: &Tag<'_>) -> Vec<(String, Option<(usize, usize)>)> {
    let Some(d) = stem.root.block(0x58, 0x28).get(0) else { return Vec::new() };
    let imps = d.block(0x18, 6);
    let remaps = d.block(0x20, 4);
    let range = |v: u16| ((v & 0x1FF) as usize, (v >> 9) as usize);
    let mut out = Vec::new();
    for pass in d.block(0x10, 10).iter() {
        let name = stem.file.entry(pass.u32(4)).map(|t| t.name.rsplit('\\').next().unwrap_or("").to_string()).unwrap_or_default();
        let (start, count) = range(pass.u16(8));
        let mut regs = [None, None];
        for im in (start..start + count).filter_map(|i| imps.get(i)) {
            let (s, n) = range(im.u16(4));
            for r in (s..s + n).filter_map(|r| remaps.get(r)) {
                let v = r.u16(0);
                if (v >> 10) & 7 == 7 && matches!(v & 31, 10 | 11) {
                    regs[(v & 31) as usize - 10] = Some(r.u8(3) as usize);
                }
            }
        }
        let vc = match regs {
            [Some(a), Some(b)] => Some((a, b)),
            _ => None,
        };
        out.push((name, vc));
    }
    out
}

/// Whether a template's lightmap passes leave a specular mask: Halo 2's
/// `default_light_combined_tangentspace_specular_sphere` adds its light
/// through the frame's alpha, which the lightmap pass writes. Nearly every
/// lightmap pass writes min(1, 2 x base alpha x the light) (tex_detail,
/// tex, the detail blends, two and three detail, illum, shiny, tiling,
/// change colour, honor guard); the env ones, `detail_overlay` and
/// `detail_no_specular` write 0, so those surfaces never shine; the
/// alpha-tested ones write the cut-out or other terms, of which only
/// `alpha_test_no_bump`'s (the cut-out, base alpha) is the staged alpha.
fn specular_mask(lightmaps: &[&str]) -> bool {
    !lightmaps.is_empty()
        && lightmaps.iter().all(|n| {
            !n.contains("env")
                && !n.ends_with("detail_overlay")
                && !n.ends_with("no_specular")
                && (!n.contains("alpha_test") || n.ends_with("alpha_test_no_bump"))
        })
}

/// The shader vertex constants holding a template's specular colours, when
/// it draws specular: the `specular_sphere` pass's vertex shader
/// (`stencil_light_specular_tangentspace_sphere`) passes registers 10 and
/// 11 through, and its pixel shader adds sat(R.L)^8 x the light x
/// lerp(register 11, register 10, sat(N.L)), R the view reflected about the
/// bumped normal. CE's lightmap specular is that lobe from the lightmap's
/// incident direction, its colour going from parallel to perpendicular by
/// N.V instead: perpendicular register 10, parallel 11 (metal_grey_dark's
/// vertex constants 7 and 8, 1.0 and 0.75 grey).
fn specular_constants(stem: &Tag<'_>) -> Option<(usize, usize)> {
    let passes = template_passes(stem);
    let vc = passes.iter().find(|(n, _)| n.ends_with("specular_sphere")).and_then(|(_, vc)| *vc)?;
    let lightmaps: Vec<&str> = passes.iter().map(|(n, _)| n.as_str()).filter(|n| n.starts_with("lightmap")).collect();
    specular_mask(&lightmaps).then_some(vc)
}

/// The tint of a template's self-illumination pass as a CE channel
/// (`{on, off, function, period}`): the pass samples the glow map
/// (`default_self_illumination`: saturate(map.rgb x cb0[1])), its pass
/// constant 1 (descriptor 0x81) taken from the shader pixel constant the
/// template's remapping table names in the run where texture 0 is the glow
/// map (tex_bump_illum: 2; tex_bump_illum_no_specular: 0). An animated
/// parameter on 0x81 drives it instead: a periodic colour function (byte 1
/// flags 0x30, wave at byte 2, colours as BGRA at 4..0x14, frequency at
/// 0x14) goes in as its wave between the darkest and brightest colour;
/// Turf's storefront signs jitter between 0.46 and 0.5 grey.
fn illum_tint(stem: Option<&Tag<'_>>, glow_bitmap: usize, post: Option<Struct<'_>>, pixel: &[[f32; 4]]) -> Option<Value> {
    let table: Vec<(u16, usize)> = stem?
        .root
        .block(0x58, 0x28)
        .get(0)?
        .block(0x20, 4)
        .iter()
        .map(|e| (e.u16(0), e.u8(3) as usize))
        .collect();
    let at = table.iter().position(|&(d, src)| d == 0 && src == glow_bitmap)?;
    let constant = table[at + 1..].iter().take(4).find(|&&(d, _)| d == 0x81).map(|&(_, src)| src)?;
    let rgb = |c: &[f32; 4]| [c[0], c[1], c[2]];
    let fixed = pixel.get(constant).map(rgb).unwrap_or([1.0; 3]);
    let mut out = json!({"on": fixed, "off": fixed, "function": 0, "period": 1.0, "phase": 0.0});
    if let Some(p) = post {
        let refs = p.block(0x54, 4);
        let params = p.block(0x4C, 2);
        let overlay_refs = p.block(0x44, 4);
        let overlays = p.block(0x3C, 0x14);
        for r in refs.iter().filter(|r| r.u16(0) == 0x81) {
            let Some(param) = params.get(r.u8(3) as usize) else { continue };
            let first = (param.u16(0) & 0x1FF) as usize;
            let Some(o) = overlay_refs.get(first).and_then(|or| overlays.get(or.i16(0).max(0) as usize)) else { continue };
            let Some(at) = p.file.offset(o.u32(0x10)) else { continue };
            let f = &p.file.data[at..(at + o.u32(0x0C) as usize).min(p.file.data.len())];
            if f.len() < 0x18 || f[0] != 3 || f[1] & 0x30 == 0 {
                continue;
            }
            // An all-zero entry is an unused slot: the signs' function holds
            // 0x80, 0x80, 0, 0x76 around their static 0x7B.
            let colours: Vec<[f32; 3]> = (0..4)
                .map(|k| [f[4 + 4 * k + 2], f[4 + 4 * k + 1], f[4 + 4 * k]].map(|c| c as f32 / 255.0))
                .filter(|c| c.iter().any(|&v| v > 0.0))
                .collect();
            let luma = |c: &[f32; 3]| c[0] + c[1] + c[2];
            let lo = colours.iter().copied().min_by(|a, b| luma(a).total_cmp(&luma(b)))?;
            let hi = colours.iter().copied().max_by(|a, b| luma(a).total_cmp(&luma(b)))?;
            let freq = f32::from_le_bytes(f[0x14..0x18].try_into().ok()?);
            let period = o.f32(8) / if freq > 0.0 { freq } else { 1.0 };
            out = json!({"on": hi, "off": lo, "function": f[2], "period": period, "phase": 0.0});
            // Keep the actual endpoints for a moving material. Black is
            // a real colour, including on the closed end of a gate.
            if let Some(curve) = prop_glow_curve(f, o.sid(0), o.f32(8)) {
                if !o.sid(0).is_empty() {
                    // Static consumers have no object state. Hold the
                    // initial colour instead of driving this from time.
                    out = json!({"on": curve["start"], "off": curve["start"], "function": 0, "period": 1.0, "phase": 0.0});
                }
                out["prop_curve"] = curve;
            }
            break;
        }
    }
    Some(out)
}

/// Periodic two-colour functions use the first and last colour slots.
fn prop_glow_curve(f: &[u8], input: &str, period: f32) -> Option<Value> {
    if f.len() < 0x24 || f[0] != 3 || f[1] != 0x20 || !matches!(f[2], 2 | 6) {
        return None;
    }
    let rgb = |i: usize| [f[i + 2], f[i + 1], f[i]].map(|x| x as f32 / 255.0);
    let value = |i: usize| f32::from_le_bytes(f[i..i + 4].try_into().unwrap());
    let (mut frequency, phase, low, high) = (value(20), value(24), value(28), value(32));
    if input.is_empty() {
        if period <= 0.0 || !period.is_finite() {
            return None;
        }
        frequency /= period;
    }
    if ![frequency, phase, low, high].iter().all(|x| x.is_finite()) {
        return None;
    }
    Some(json!({
        "start": rgb(4), "end": rgb(16), "input": input,
        "wave": [f[2] as f32, frequency, phase], "range": [low, high],
    }))
}

/// A bitmap's first image's values in one channel, as a histogram of 64
/// bins (each the share of its texels), or `None` when it cannot be read.
fn histogram(cache: &Cache, tag: &Tag<'_>, channel: usize) -> Option<[f32; 64]> {
    let info = bitmap::infos(tag).into_iter().next()?;
    let data = bitmap::read_entry(cache.textures.as_ref()?, info.offset, info.size).ok()?;
    let image = bitmap::decode(&info, &data).ok()?.into_iter().next()?;
    let mut h = [0f32; 64];
    for p in image.rgba.chunks_exact(4) {
        h[p[channel] as usize / 4] += 1.0;
    }
    let n: f32 = h.iter().sum();
    (n > 0.0).then(|| h.map(|x| x / n))
}

/// The colour plasma_alpha's compiled shader averages to, over the product
/// of its two noise samples that stands in for it here (CE's chicago masters
/// cannot band). The shader takes noise A's blue and noise B's red, and
/// from v = 4 (0.502 - |a - b|)^2 three nested bands: p1 = round(v)
/// (2v - 1)^2, p2 the same of p1, p3 of p2; colour = sat(lerp(pixel 1,
/// pixel 0, p1) x v + p3 x pixel 3) (pixel constants 0-3 sit in registers
/// 2-5 by the template's remapping table; pixel 2 holds only the facing
/// fade in its alpha). Averaged over the two maps' own values (`a`, `b`:
/// histograms; uniform without them), each sampled apart, and divided by
/// the product's mean: the teleporters' beam is green at its edges and cyan
/// where the noises meet, green on the whole, as MCC draws it.
fn plasma_tint(pixel: &[[f32; 4]], a: Option<&[f32; 64]>, b: Option<&[f32; 64]>) -> [f32; 3] {
    let colour = |k: usize| pixel.get(k).map(|c| [c[0], c[1], c[2]]).unwrap_or([0.0; 3]);
    let (hot, mid, outer) = (colour(3), colour(0), colour(1));
    let band = |x: f32| x.round() * (2.0 * x.clamp(0.0, 1.0) - 1.0).powi(2);
    const UNIFORM: [f32; 64] = [1.0 / 64.0; 64];
    let (a, b) = (a.unwrap_or(&UNIFORM), b.unwrap_or(&UNIFORM));
    let value = |i: usize| (i as f32 + 0.5) / 64.0;
    let (mut sum, mut product) = ([0.0f32; 3], 0.0f32);
    for (i, &wa) in a.iter().enumerate() {
        for (j, &wb) in b.iter().enumerate() {
            let w = wa * wb;
            if w == 0.0 {
                continue;
            }
            let d = 0.501_961 - (value(i) - value(j)).abs();
            let v = 4.0 * d * d;
            let p1 = band(v);
            let p3 = band(band(p1)).clamp(0.0, 1.0);
            let p1 = p1.clamp(0.0, 1.0);
            for c in 0..3 {
                let m = (outer[c] + (mid[c] - outer[c]) * p1).clamp(0.0, 1.0);
                sum[c] += w * (m * v.min(1.0) + p3 * hot[c]).clamp(0.0, 1.0);
            }
            product += w * value(i) * value(j);
        }
    }
    sum.map(|s| s / product.max(1e-3))
}

/// An opaque `env` template's reflection (the tex_bump_env family's
/// lightmap pass, read back from its compiled shader): the cube map along
/// the reflected eye vector, times a colour and a brightness each between
/// the glancing and the facing value by N.V, masked by the albedo's alpha
/// (base x detail) and the light level, added to the lit albedo. The cube is
/// whichever of the shader's bitmaps is one (its slot differs by template);
/// the colours and brightnesses are the two pixel constants before the
/// first pair holding only alpha (facing then glancing colour; facing then
/// glancing brightness in that pair's alpha), which every env template has.
///
/// As CE's environment reflection (tools/level/ce_material_spec.py): its
/// tint mixes the cube toward its own eighth power, so the colour goes into
/// a tinted copy of the cube (the mean of the two colours over its
/// luminance) and the brightnesses carry the luminance; the reflection
/// dims with the lightmap as Halo 2's does. `None` without a cube, or when
/// it is the template's black placeholder or both brightnesses are 0.
fn env_reflection(
    cache: &Cache,
    shader: &Tag<'_>,
    post: Option<Struct<'_>>,
    pixel: &[[f32; 4]],
    dir: &Path,
    tex: &mut Textures,
    notes: &mut Vec<String>,
) -> Option<Value> {
    let p = post?;
    let cube = p.block(0x04, 0x0C).iter().find_map(|b| {
        let t = cache.tag(shader.file, b.u32(0))?;
        let cube = bitmap::infos(&t).first().is_some_and(|i| i.kind == 2);
        (cube && !is_placeholder(t.name())).then_some(t)
    })?;
    let (facing, glancing, b_facing, b_glancing) = env_constants(pixel)?;
    let lum = |c: [f32; 4]| 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
    let mean = [(facing[0] + glancing[0]) / 2.0, (facing[1] + glancing[1]) / 2.0, (facing[2] + glancing[2]) / 2.0, 0.0];
    let hue = match lum(mean) {
        l if l > 1e-3 => [mean[0] / l, mean[1] / l, mean[2] / l],
        _ => return None,
    };
    let peak = hue.iter().fold(1.0f32, |a, &b| a.max(b));
    let gain = [hue[0] / peak, hue[1] / peak, hue[2] / peak];
    let faces = tex.stage_cube(cache, &cube, dir, notes, gain)?;
    let (perp, para) = (b_facing * lum(facing) * peak, b_glancing * lum(glancing) * peak);
    (perp > 0.0 || para > 0.0).then(|| {
        json!({
            "cube_map": faces, "type": 1,
            "perp_brightness": perp, "para_brightness": para,
            "lightmap_brightness_scale": 0.0,
            // DXBC-proven (`lightmap_tex_env`, lines 91-101): linear `N.V` blend and
            // `saturate(dot(lm_raw, 0.752941))` pre-double lightmap luma mask, applied as
            // `0.376471` (`0.752941 / 2.0`) on pre-doubled (`LIGHTMAP_GAIN = 2.0`) staged lightmaps.
            "h2_linear_refl": true,
        })
    })
}

/// Relative `SelfIllumScale` against `TEXCOORD_0` (which already bakes `base_scale`).
/// Only templates whose `tpl.tiling` explicitly names `"self_illum"` carry an
/// independent self-illum UV scale (`prt_simple_lm_emissive`, `tex_env_3_channel_illum`,
/// `tex_illum`); all other self-illum templates sample at `base_scale`, so their
/// relative scale is `1.0`.
fn self_illum_map_scale(tpl: &Template, constants: &[[f32; 4]], base_scale: [f32; 2]) -> f32 {
    if let Some(&(_, idx)) = tpl.tiling.iter().find(|(n, _)| *n == "self_illum") {
        if let Some(c) = constants.get(idx) {
            let s = if c[0].is_finite() && c[0] != 0.0 { c[0] } else { 1.0 };
            let b = if base_scale[0].is_finite() && base_scale[0] != 0.0 { base_scale[0] } else { 1.0 };
            let ratio = s / b;
            if ratio.is_finite() && ratio > 0.0 {
                return ratio;
            }
        }
    }
    1.0
}

/// An env template's reflection constants among its pixel constants:
/// (facing colour, glancing colour, facing brightness, glancing
/// brightness), the two colours before the first pair holding only alpha.
fn env_constants(pixel: &[[f32; 4]]) -> Option<([f32; 4], [f32; 4], f32, f32)> {
    let alpha_only = |c: &[f32; 4]| c[0] == 0.0 && c[1] == 0.0 && c[2] == 0.0 && c[3] > 0.0;
    let k = (2..pixel.len().saturating_sub(1)).find(|&k| alpha_only(&pixel[k]) && alpha_only(&pixel[k + 1]))?;
    Some((pixel[k - 2], pixel[k - 1], pixel[k][3], pixel[k + 1][3]))
}

/// U, V and rotation, each (seconds, repeats or turns per period, phase in seconds).
type Scroll = [Option<(f32, f32, f32)>; 3];

/// A shader overlay's motion as a slide: (period, repeats per period,
/// phase), or `None` for one that does not slide. The engine's evaluator
/// (halo2.dll 0x959cd0, 0x7774c0, 0x7787a0) takes x = time / period,
/// wrapped to 0..1 for every type but periodic, and a value lo + (hi - lo)
/// x clamp01(f), lo and hi the floats at +4 and +8, with f by the type at
/// byte 0: 0 identity, f = x; 1 constant, f = 0; 2 transition, f =
/// lerp(+0x14, +0x18, g(x)) with g the curve at byte 2 (0: g = x; the rest
/// tables); 3 periodic, f = lerp(+0x1C, +0x20, P(x +0x14 + +0x18)) with P
/// the wave at byte 2 (6, slide: frac; the rest tables); 4 linear, f = x
/// +0x24 + +0x28 (Ascension's sun shafts and grav beam run at slope -1).
fn overlay_motion(period: f32, f: &[u8]) -> Option<(f32, f32, f32)> {
    let v = |k: usize| f.get(k..k + 4).map(|b| f32::from_le_bytes(b.try_into().unwrap()));
    if !period.is_finite() || period <= 0.0 {
        return None;
    }
    let span = v(8)? - v(4)?;
    let (period, f0, f1, phase) = match (f.first()?, f.get(2).copied().unwrap_or(0)) {
        (0, _) => (period, 0.0, 1.0, 0.0),
        (2, 0) => (period, v(0x14)?, v(0x18)?, 0.0),
        (3, 6) => {
            let (freq, phase) = (v(0x14)?, v(0x18)?);
            if freq <= 0.0 {
                return None;
            }
            (period / freq, v(0x1C)?, v(0x20)?, phase * period / freq)
        }
        (4, _) => {
            let (slope, at0) = (v(0x24)?, v(0x28)?);
            (period, at0, at0 + slope, 0.0)
        }
        _ => return None,
    };
    // The evaluator clamps f to 0..1: a ramp that leaves it stops sliding.
    if !(0.0..=1.0).contains(&f0) || !(0.0..=1.0).contains(&f1) {
        return None;
    }
    let repeats = span * (f1 - f0);
    (repeats != 0.0 && repeats.is_finite() && period.is_finite() && period > 0.0 && phase.is_finite())
        .then_some((period, repeats, phase))
}

/// A template's texture slots: which shader bitmap each takes, and which
/// vertex constants hold its two affine rows. From its remapping table
/// (stem +0x58, +0x20; 4 bytes: u16 destination, u8, u8 source): a
/// destination below 8 is a texture slot taking source bitmap; any other is
/// a constant descriptor, whose bits 5-9 are its mask (14 the 2D affine row
/// 1, 15 row 2) and bits 10-12 its texture slot (halo2.dll's constant
/// writer, 0x959380). The first entry per slot and row is taken (the
/// table repeats them per implementation).
struct Slots {
    bitmap: BTreeMap<usize, usize>,
    rows: BTreeMap<(usize, u16), usize>,
}

fn template_slots(stem: Option<&Tag<'_>>) -> Slots {
    let mut out = Slots { bitmap: BTreeMap::new(), rows: BTreeMap::new() };
    let Some(table) = stem.and_then(|t| t.root.block(0x58, 0x28).get(0)).map(|d| d.block(0x20, 4)) else { return out };
    for e in table.iter() {
        let (d, source) = (e.u16(0), e.u8(3) as usize);
        if d < 8 {
            out.bitmap.entry(d as usize).or_insert(source);
        } else if matches!((d >> 5) & 0x1F, 14 | 15) {
            out.rows.entry((((d >> 10) & 7) as usize, (d >> 5) & 0x1F)).or_insert(source);
        }
    }
    out
}

/// Each shader bitmap's texture transform, `[u scale, v scale, u offset,
/// v offset]`, from its slot's rows (u' = a u + b v + d, row 1 for u,
/// row 2 for v; the engine writes the scale, rotation about (0.5, 0.5) and
/// translation there). The rows' cross terms (a rotation) are left out.
fn bitmap_transforms(slots: &Slots, constants: &[[f32; 4]]) -> BTreeMap<usize, [f32; 4]> {
    let mut out = BTreeMap::new();
    for (&slot, &bitmap) in &slots.bitmap {
        let row = |mask: u16, default: [f32; 4]| {
            slots.rows.get(&(slot, mask)).and_then(|&k| constants.get(k)).copied().unwrap_or(default)
        };
        let (u, v) = (row(14, [1.0, 0.0, 0.0, 0.0]), row(15, [0.0, 1.0, 0.0, 0.0]));
        out.insert(bitmap, [if u[0] == 0.0 { 1.0 } else { u[0] }, if v[1] == 0.0 { 1.0 } else { v[1] }, u[3], v[3]]);
    }
    out
}

/// The bitmap and range of overlay references for each bound texture
/// parameter. Image selection and UV animation follow the same remap.
fn bitmap_parameters<'a>(post: Struct<'a>, slots: &'a Slots) -> impl Iterator<Item = (usize, usize, usize)> + 'a {
    let params = post.block(0x4C, 2);
    post.block(0x54, 4).iter().filter_map(move |r| {
        let slot = r.u16(0) as usize;
        if slot >= 8 {
            return None;
        }
        let index = usize::try_from(r.u8(3) as i8).ok()?;
        let range = params.get(index)?.u16(0) as usize;
        Some((slots.bitmap.get(&slot).copied().unwrap_or(slot), range & 0x1FF, range >> 9))
    })
}

/// Transform 0 selects the image within a bitmap. Only the identity
/// function of an object's random constant across the full image range is
/// a stencil choice. The holiday sign and timed flipbooks use other inputs.
fn random_bitmap(post: Struct<'_>, slots: &Slots, bitmap: usize, count: usize) -> bool {
    let refs = post.block(0x44, 4);
    let overlays = post.block(0x3C, 0x14);
    let mut identity = [0u8; 20];
    identity[8..12].copy_from_slice(&(count as f32).to_le_bytes());
    let mut found = false;
    for (target, first, len) in bitmap_parameters(post, slots) {
        if target != bitmap {
            continue;
        }
        for i in first..first + len {
            let Some(reference) = refs.get(i) else { return false };
            if reference.i16(2) != 0 {
                continue;
            }
            let Some(o) = overlays.get(reference.u16(0) as usize) else { return false };
            if found || o.sid(0) != "random_constant" || !o.sid(4).is_empty() || o.u32(0x0C) != 20 {
                return false;
            }
            let Some(at) = o.file.offset(o.u32(0x10)) else { return false };
            if o.file.data.get(at..at + 20) != Some(&identity[..]) {
                return false;
            }
            found = true;
        }
    }
    found
}

/// A shader's animated texture transforms, by shader bitmap,
/// from its postprocess definition: animated parameter refs (+0x54, 4
/// bytes: u16 descriptor, u8, i8 parameter; a descriptor below 8 is a
/// texture slot), animated parameters (+0x4C, u16: count in the top 7
/// bits, first in the low 9, a range of overlay refs), overlay refs (+0x44:
/// i16 overlay, i16 transform type; 4 translation u, 5 translation v, 7 rotation) and
/// overlays (+0x3C, 0x14 bytes: f32 period at 8, the function at 0xC as
/// {size, address}; `overlay_motion`). The slot names its bitmap through
/// the template's remapping table (`template_slots`). The engine adds the
/// translation (d = +value: halo2.dll 0x959380), as CE's masters add their
/// animation.
fn slot_scroll(post: Option<Struct<'_>>, slots: &Slots) -> BTreeMap<usize, Scroll> {
    let mut out: BTreeMap<usize, Scroll> = BTreeMap::new();
    let Some(p) = post else { return out };
    let overlays: Vec<Option<(f32, f32, f32)>> = p
        .block(0x3C, 0x14)
        .iter()
        .map(|o| {
            // An object input or a range selector isn't the material clock.
            if !o.sid(0).is_empty() || !o.sid(4).is_empty() {
                return None;
            }
            let at = p.file.offset(o.u32(0x10))?;
            let f = p.file.data.get(at..at + (o.u32(0x0C) as usize).min(64))?;
            overlay_motion(o.f32(8), f)
        })
        .collect();
    let refs: Vec<(i16, i16)> = p.block(0x44, 4).iter().map(|r| (r.i16(0), r.i16(2))).collect();
    for (bitmap, first, count) in bitmap_parameters(p, slots) {
        let slot = out.entry(bitmap).or_default();
        for &(overlay, transform) in refs.iter().skip(first).take(count) {
            let Some(Some(motion)) = usize::try_from(overlay).ok().and_then(|i| overlays.get(i)) else { continue };
            match transform {
                4 => slot[0] = Some(*motion),
                5 => slot[1] = Some(*motion),
                7 if (motion.1 * 360.0).is_finite() => slot[2] = Some(*motion),
                _ => {}
            }
        }
    }
    out
}

/// A chicago map for shader bitmap `bitmap`: its file, its transform
/// (`bitmap_transforms`) and scroll as CE's slide (function 6: `scale`
/// repeats every `period` seconds from `phase`), with the colour and alpha
/// function. The tag's rows hold the translation at t = 0, which a phased
/// slide also adds at t = 0: the offset gives that share back.
fn chicago_map(
    file: Option<String>,
    bitmap: usize,
    function: i64,
    transforms: &BTreeMap<usize, [f32; 4]>,
    scroll: &BTreeMap<usize, Scroll>,
) -> Value {
    let mut x = transforms.get(&bitmap).copied().unwrap_or([1.0, 1.0, 0.0, 0.0]);
    let mut m = json!({"map": {"file": file}, "color_function": function, "alpha_function": function});
    if let Some(sc) = scroll.get(&bitmap) {
        for (k, (axis, motion)) in ["u", "v"].iter().zip(sc).enumerate() {
            if let Some((period, repeats, phase)) = motion {
                m[format!("{axis}_animation_function")] = json!(6);
                m[format!("{axis}_animation_period")] = json!(period);
                m[format!("{axis}_animation_phase")] = json!(phase);
                m[format!("{axis}_animation_scale")] = json!(repeats);
                x[2 + k] -= repeats * (phase / period).rem_euclid(1.0);
            }
        }
        // MCC rotates about the texture centre in turns. The transparent
        // master takes signed degrees and uses seconds for both time fields.
        if let Some((period, turns, phase)) = sc[2] {
            m["rotation_animation_function"] = json!(6);
            m["rotation_animation_period"] = json!(period);
            m["rotation_animation_phase"] = json!(phase);
            m["rotation_animation_scale"] = json!(turns * 360.0);
            m["rotation_animation_center"] = json!([0.5, 0.5]);
        }
    }
    m["map_u_scale"] = json!(x[0]);
    m["map_v_scale"] = json!(x[1]);
    m["map_u_offset"] = json!(x[2]);
    m["map_v_offset"] = json!(x[3]);
    m
}

/// One primitive under construction.
#[derive(Default)]
pub(crate) struct Prim {
    pub(crate) positions: Vec<[f32; 3]>,
    pub(crate) normals: Vec<[f32; 3]>,
    pub(crate) tangents: Vec<[f32; 4]>,
    pub(crate) uv0: Vec<[f32; 2]>,
    pub(crate) uv1: Vec<[f32; 2]>,
    pub(crate) incident: Vec<[f32; 3]>,
    /// A decorator's own light per vertex (`_LIGHT`, linear, 1 = unlit
    /// white), when it has one.
    pub(crate) light: Vec<[f32; 3]>,
    /// A camera-facing sprite's (`_BILLBOARD`, glTF metres): the vector from
    /// the vertex to its base point on the sprite's axis, and its offset
    /// across the axis. The vertex normal is then the axis.
    pub(crate) billboard: Vec<[f32; 4]>,
    /// Each vertex's index in the section it came from.
    pub(crate) order: Vec<u32>,
    /// Each vertex's model node (the section's node map applied), when the
    /// model has more than one node (`_NODE`: a door's moving parts).
    pub(crate) node: Vec<[f32; 1]>,
    /// Per-vertex glTF 2.0 skinning (`JOINTS_0` `UNSIGNED_BYTE VEC4` and
    /// `WEIGHTS_0` normalized `UNSIGNED_BYTE VEC4` summing to 255). Empty for
    /// unskinned meshes (BSP, sky, decorators).
    pub(crate) joints: Vec<[u8; 4]>,
    pub(crate) weights: Vec<[u8; 4]>,
    pub(crate) indices: Vec<u32>,
}

/// Normalize 4 uint8 skin weights so they sum to 255 (`1.0` in glTF 2.0
/// `WEIGHTS_0` normalized `UNSIGNED_BYTE`), clamping joint indices to
/// `< joint_count` (or 0 when `joint_count == 0`).
pub(crate) fn normalize_skin(joints: [u8; 4], weights: [u8; 4], joint_count: usize) -> ([u8; 4], [u8; 4]) {
    let max_j = joint_count.saturating_sub(1).min(255) as u8;
    let mut j = joints.map(|idx| idx.min(max_j));
    let sum: u32 = weights.iter().map(|&w| w as u32).sum();
    if sum == 0 {
        return ([j[0], 0, 0, 0], [255, 0, 0, 0]);
    }
    let mut w = [0u8; 4];
    let mut rem = 255i32;
    let mut best = 0usize;
    for k in 0..4 {
        if weights[k] == 0 {
            j[k] = 0;
            continue;
        }
        let scaled = ((weights[k] as u32 * 255 + sum / 2) / sum).min(255) as i32;
        w[k] = scaled as u8;
        rem -= scaled;
        if weights[k] >= weights[best] {
            best = k;
        }
    }
    w[best] = (w[best] as i32 + rem).clamp(0, 255) as u8;
    // glTF 2.0: any lane whose final quantized weight is 0 must carry joint index 0.
    for k in 0..4 {
        if w[k] == 0 {
            j[k] = 0;
        }
    }
    (j, w)
}

/// Convert a Halo Z-up unit quaternion `(x, y, z, w)` to glTF Y-up
/// `(x, z, -y, w)`. Because `P(x, y, z) = (x, z, -y)` is a proper rotation
/// (`det(P) = +1`), similarity conjugation `P * R(q) * P^-1` maps the axis
/// vector directly by `P`.
pub(crate) fn halo_to_gltf_quat(q: [f32; 4]) -> [f32; 4] {
    crate::h2::door::norm([q[0], q[2], -q[1], q[3]])
}

/// Skeleton joint node in Halo local coordinates (parent-relative translation
/// in Halo wu, unit rotation quaternion `(x, y, z, w)`).
#[derive(Debug, Clone)]
pub struct GltfJoint {
    pub name: String,
    pub parent: i16,
    pub t: [f32; 3],
    pub r: [f32; 4],
}

/// Decoded animation clip ready to embed into a glTF 2.0 `animations` array.
#[derive(Debug, Clone)]
pub(crate) struct GltfClip {
    pub(crate) name: String,
    pub(crate) fps: f32,
    pub(crate) frames: Vec<Vec<crate::h2::door::NodePose>>,
}

/// A frame placing definition-space geometry in the world.
#[derive(Clone, Copy)]
struct Frame {
    scale: f32,
    axes: [[f32; 3]; 3],
    origin: [f32; 3],
}

impl Frame {
    const IDENTITY: Frame = Frame { scale: 1.0, axes: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]], origin: [0.0; 3] };
    fn point(&self, v: [f32; 3]) -> [f32; 3] {
        std::array::from_fn(|k| self.origin[k] + self.scale * (v[0] * self.axes[0][k] + v[1] * self.axes[1][k] + v[2] * self.axes[2][k]))
    }
    fn dir(&self, v: [f32; 3]) -> [f32; 3] {
        std::array::from_fn(|k| v[0] * self.axes[0][k] + v[1] * self.axes[1][k] + v[2] * self.axes[2][k])
    }
}

fn normalize(v: [f32; 3]) -> [f32; 3] {
    let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if l < 1e-12 {
        [0.0, 1.0, 0.0]
    } else {
        [v[0] / l, v[1] / l, v[2] / l]
    }
}

fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

impl Prim {
    /// Add a part's triangles; `uv1` replaces every vertex's lightmap
    /// coordinate when given (a vertex-lit piece on its own texel), and
    /// `incident` gives each definition vertex's incident light direction in
    /// world space (an instance's, from its lightmap bucket) in place of the
    /// section's own.
    fn add(
        &mut self,
        section: &Section,
        part: &geometry::Part,
        frame: Frame,
        base_scale: [f32; 2],
        uv1: Option<[f32; 2]>,
        incident: Option<&[[f32; 3]]>,
        joint_count: usize,
    ) {
        let tris = section.triangles(part);
        let mut remap: BTreeMap<u32, u32> = BTreeMap::new();
        let map_node = |local: u8| -> u8 { section.node_map.get(local as usize).copied().unwrap_or(local) };
        for t in tris {
            for i in t {
                let next = self.positions.len() as u32;
                let out = *remap.entry(i).or_insert_with(|| {
                    let v = &section.vertices[i as usize];
                    let p = frame.point(v.position);
                    let n = normalize(frame.dir(v.normal));
                    let tg = normalize(frame.dir(v.tangent));
                    let b = frame.dir(v.binormal);
                    let w = if cross(n, tg).iter().zip(b).map(|(a, b)| a * b).sum::<f32>() < 0.0 { -1.0 } else { 1.0 };
                    let pg = to_gltf(p);
                    self.positions.push([pg[0] * WU_TO_M, pg[1] * WU_TO_M, pg[2] * WU_TO_M]);
                    self.normals.push(to_gltf(n));
                    let tg = to_gltf(tg);
                    self.tangents.push([tg[0], tg[1], tg[2], w]);
                    self.uv0.push([v.uv[0] * base_scale[0], v.uv[1] * base_scale[1]]);
                    self.uv1.push(uv1.unwrap_or(v.lightmap_uv));
                    self.order.push(i);
                    let local = section.vertex_nodes.get(i as usize).copied().unwrap_or(0);
                    let mapped = map_node(local);
                    self.node.push([mapped as f32]);
                    if joint_count > 0 {
                        let (raw_j, raw_w) = section
                            .skin
                            .get(i as usize)
                            .copied()
                            .map(|(jj, ww)| (jj.map(map_node), ww))
                            .unwrap_or(([mapped, 0, 0, 0], [255, 0, 0, 0]));
                        let (nj, nw) = normalize_skin(raw_j, raw_w, joint_count);
                        self.joints.push(nj);
                        self.weights.push(nw);
                    }
                    self.incident.push(match incident.and_then(|inc| inc.get(i as usize)) {
                        Some(&world) => to_gltf(world),
                        None if section.has_incident => to_gltf(frame.dir(v.incident)),
                        None => [0.0; 3],
                    });
                    next
                });
                self.indices.push(out);
            }
        }
    }
}

/// Whether a staged PNG's alpha is 1 (above 0.97) everywhere, or it can't
/// be read: no specular mask authored.
fn alpha_is_flat(path: &Path) -> bool {
    let read = || -> Option<bool> {
        let file = std::fs::File::open(path).ok()?;
        let mut reader = png::Decoder::new(std::io::BufReader::new(file)).read_info().ok()?;
        let mut buf = vec![0; reader.output_buffer_size()];
        let info = reader.next_frame(&mut buf).ok()?;
        if info.color_type != png::ColorType::Rgba || info.bit_depth != png::BitDepth::Eight {
            return Some(true);
        }
        Some(buf[..info.buffer_size()].chunks_exact(4).all(|p| p[3] >= 248))
    };
    read().unwrap_or(true)
}

/// The mean colour of the staged lightmap pages, as the flat page for
/// vertex-lit geometry.
fn average_light(dir: &Path, pages: &[String]) -> Option<[u8; 3]> {
    let (mut sum, mut n) = ([0f64; 3], 0f64);
    for page in pages.iter().filter(|p| !p.is_empty()) {
        let file = std::fs::File::open(dir.join(page)).ok()?;
        let mut reader = png::Decoder::new(std::io::BufReader::new(file)).read_info().ok()?;
        let mut buf = vec![0; reader.output_buffer_size()];
        let info = reader.next_frame(&mut buf).ok()?;
        for px in buf[..info.buffer_size()].chunks_exact(4) {
            for k in 0..3 {
                sum[k] += px[k] as f64;
            }
            n += 1.0;
        }
    }
    (n > 0.0).then(|| sum.map(|v| (v / n).round() as u8))
}

/// A BSP section's packing (section info: flags at +0x16, bounds at
/// +0x18). Lockout's clusters and instanced geometry carry no bounds: plain
/// world positions.
fn section_compression(s: Struct<'_>) -> Compression {
    Compression::from(s.u16(0x16), s.block(0x18, 0x38).get(0))
}

/// A lightmap vertex bucket: per vertex, the incident light direction in
/// world space (type 0x2F, 12 bytes) and, for vertex-lit geometry, the
/// light's colour (type 0x2E: u8 R, G, B, 0, in the lightmap pages' units).
#[derive(Default)]
struct Bucket {
    incident: Vec<[f32; 3]>,
    colour: Vec<[u8; 3]>,
}

/// The scenario BSP's lightmap: its bitmap group, each cluster's and
/// instance's submap, and the vertex buckets every instance's light comes
/// from (ltmp group +0x40; the instance bucket refs at +0x50 give the
/// bucket and the instance's first vertex in it, and definition vertex k is
/// bucket vertex offset + k; checked on the 24 maps' 2,341 instances).
struct Lightmap<'a> {
    bitmap: Option<Tag<'a>>,
    clusters: Vec<i16>,
    instances: Vec<i16>,
    buckets: Vec<Bucket>,
    /// Per instance: (bucket, first vertex), or `None` for an empty one.
    refs: Vec<Option<(usize, usize)>>,
}

impl<'a> Lightmap<'a> {
    /// Instance `i`'s vertices in its bucket: the incident directions and,
    /// when the bucket carries colour, the colours, for its definition's
    /// `n` vertices.
    fn instance_vertices(&self, i: usize, n: usize) -> (Option<&[[f32; 3]]>, Option<&[[u8; 3]]>) {
        let Some(Some((b, o))) = self.refs.get(i) else { return (None, None) };
        let Some(bucket) = self.buckets.get(*b) else { return (None, None) };
        let incident = bucket.incident.get(*o..(*o + n).min(bucket.incident.len())).filter(|s| !s.is_empty());
        let colour = bucket.colour.get(*o..(*o + n).min(bucket.colour.len())).filter(|s| !s.is_empty());
        (incident, colour)
    }
}

fn lightmap<'a>(cache: &'a Cache, bsp_entry: Struct<'a>) -> Lightmap<'a> {
    let mut lm = Lightmap { bitmap: None, clusters: vec![], instances: vec![], buckets: vec![], refs: vec![] };
    let Some(tag) = bsp_entry.tagref(0x18).and_then(|r| cache.follow(r)) else { return lm };
    let Some(g) = tag.root.block(0x80, 0x68).get(0) else { return lm };
    lm.bitmap = g.tagref(0x18).and_then(|r| cache.follow(r));
    lm.clusters = g.block(0x28, 4).iter().map(|e| e.i16(0)).collect();
    lm.instances = g.block(0x48, 4).iter().map(|e| e.i16(0)).collect();
    for b in g.block(0x40, 0x38).iter() {
        lm.buckets.push(read_bucket(cache, tag.file, b).unwrap_or_default());
    }
    lm.refs = g
        .block(0x50, 12)
        .iter()
        .map(|r| {
            let offset = r.block(4, 2).get(0).map(|o| o.i16(0)).unwrap_or(-1);
            let bucket = r.i16(2);
            (offset >= 0 && bucket >= 0).then(|| (bucket as usize, offset as usize))
        })
        .collect();
    lm
}

/// A bucket's raw block: like a geometry section's (`blkh`, an 8-byte
/// section struct, `rsrc`, the resources), with the vertex buffer
/// descriptors (type 0 at locator 0, 32 bytes each: type, stride) and the
/// buffers (type 2, by index).
fn read_bucket(cache: &Cache, owner: &CacheFile, b: Struct<'_>) -> Result<Bucket, Error> {
    let raw = b.u32(0x0C);
    if raw == u32::MAX {
        return Ok(Bucket::default());
    }
    let (file, at) = geometry::block(cache, owner, raw)?;
    let d = &file.data;
    let rsrc = at + 8 + b.u32(0x14) as usize;
    if d.get(at..at + 4) != Some(b"hklb") || d.get(rsrc..rsrc + 4) != Some(b"crsr") {
        return Err(Error::Format(format!("no bucket block at {at:#x}")));
    }
    let mut types: Vec<(u8, usize)> = Vec::new();
    let mut buffers: Vec<(usize, &[u8])> = Vec::new();
    for r in b.block(0x1C, 16).iter() {
        let (kind, locator, index) = (r.u8(0), r.u16(2), r.i16(6));
        let (size, off) = (r.u32(8) as usize, rsrc + r.u32(12) as usize);
        let bytes = d.get(off..off + size).ok_or_else(|| Error::Format(format!("bucket resource at {off:#x} runs past the file")))?;
        match (kind, locator) {
            (0, 0) => types = bytes.chunks_exact(32).map(|c| (c[0], c[1] as usize)).collect(),
            (2, _) if index >= 0 => buffers.push((index as usize, bytes)),
            _ => {}
        }
    }
    let mut out = Bucket::default();
    for (index, bytes) in buffers {
        match types.get(index) {
            Some(&(0x2F, 12)) => out.incident = bytes.chunks_exact(12).map(|c| f32s(c, 0)).collect(),
            Some(&(0x2E, 4)) => out.colour = bytes.chunks_exact(4).map(|c| [c[0], c[1], c[2]]).collect(),
            _ => {}
        }
    }
    Ok(out)
}

fn f32s<const N: usize>(b: &[u8], at: usize) -> [f32; N] {
    std::array::from_fn(|i| f32::from_le_bytes(b[at + i * 4..at + i * 4 + 4].try_into().unwrap()))
}

/// The staging's render side: one texture bank and one shader table for the
/// BSP and every model, written out as `materials.json` by [`Renderer::finish`].
pub struct Renderer<'c> {
    cache: &'c Cache,
    dir: std::path::PathBuf,
    tex: Textures,
    /// Shader summaries by the shader tag's (file, datum).
    shaders: Vec<Shader>,
    shader_index: BTreeMap<(usize, u32), usize>,
    models: BTreeMap<String, Option<Value>>,
    /// Only the stencil materials drawn by the chosen model permutation.
    model_stencils: BTreeMap<String, Vec<usize>>,
    pub notes: Vec<String>,
}

impl<'c> Renderer<'c> {
    pub fn new(cache: &'c Cache, dir: &Path) -> Renderer<'c> {
        Renderer {
            cache,
            dir: dir.to_path_buf(),
            tex: Textures::default(),
            shaders: Vec::new(),
            shader_index: BTreeMap::new(),
            models: BTreeMap::new(),
            model_stencils: BTreeMap::new(),
            notes: Vec::new(),
        }
    }

    /// The summary index of the shader a reference names (a missing
    /// shader's summary when it names none).
    fn shader(&mut self, tag: Option<Tag<'c>>) -> usize {
        let key = tag.map(|t| (t.file as *const CacheFile as usize, t.entry.datum)).unwrap_or((0, u32::MAX));
        if let Some(&i) = self.shader_index.get(&key) {
            return i;
        }
        let sh = shader_summary(self.cache, tag, &self.dir, &mut self.tex, &mut self.notes);
        self.shaders.push(sh);
        self.shader_index.insert(key, self.shaders.len() - 1);
        self.shaders.len() - 1
    }

    /// Stage BSP 0's render geometry; delegates to [`Self::bsp_indexed`].
    pub fn bsp(&mut self, sbsp: &Tag<'c>, bsp_entry: Struct<'c>) -> Result<Value, Error> {
        self.bsp_indexed(0, sbsp, bsp_entry)
    }

    /// Stage BSP `bsp_idx`'s render geometry (`bsp/bsp_{bsp_idx}.gltf`).
    pub fn bsp_indexed(&mut self, bsp_idx: usize, sbsp: &Tag<'c>, bsp_entry: Struct<'c>) -> Result<Value, Error> {
        let cache = self.cache;
        let lm = lightmap(cache, bsp_entry);
        // Every lightmap submap, as the manifest's page list (index = page).
        let mut pages: Vec<String> = Vec::new();
        if let Some(b) = &lm.bitmap {
            for k in 0..bitmap::infos(b).len() as u32 {
                pages.push(self.tex.stage_with(cache, b, k, &self.dir, &mut self.notes, [LIGHTMAP_GAIN; 3], "").unwrap_or_default());
            }
        }
        // sbsp materials (32 bytes: old shader ref, shader ref, ...).
        let materials: Vec<usize> = sbsp
            .root
            .block(0xA4, 0x20)
            .iter()
            .map(|m| m.tagref(0x08).or_else(|| m.tagref(0x00)).and_then(|r| cache.follow(r)))
            .collect::<Vec<_>>()
            .into_iter()
            .map(|t| self.shader(t))
            .collect();

        // Vertex-lit pieces (instanced geometry Halo 2 lights from per-vertex
        // buckets) draw on a page of their own, the one after the last, one
        // 4 x 4 block per instance holding that instance's light
        // (`instance_light`, else the level's average), rather than
        // fullbright. Clusters always carry lightmap coordinates.
        let flat_page = pages.len() as i16;
        let mut texels: Vec<usize> = Vec::new();
        let texel_uv = |k: usize| -> [f32; 2] {
            let (col, row) = (k % TEXELS_PER_ROW, k / TEXELS_PER_ROW);
            [(col as f32 + 0.5) / TEXELS_PER_ROW as f32, (row as f32 + 0.5) / TEXEL_ROWS_MAX as f32]
        };
        // (shader, page) -> primitive, in first-seen order.
        let mut order: Vec<(usize, Option<i16>)> = Vec::new();
        let mut prims: BTreeMap<(usize, Option<i16>), Prim> = BTreeMap::new();
        let shaders = &self.shaders;
        let mut texel_light: Vec<Option<[u8; 3]>> = Vec::new();
        let mut add_section = |section: &Section, frame: Frame, page: Option<i16>, instance: Option<usize>| {
            let (incident, colour) = match instance {
                Some(i) => lm.instance_vertices(i, section.vertices.len()),
                None => (None, None),
            };
            let (page, uv1) = match page.filter(|&p| p >= 0 && section.has_lightmap_uv) {
                Some(p) => (p, None),
                None => {
                    let k = texels.len();
                    texels.push(instance.unwrap_or(usize::MAX));
                    // The instance's light: its vertices' mean, in the pages'
                    // units, doubled as the pages are.
                    texel_light.push(colour.map(|c| {
                        let n = c.len() as f32;
                        std::array::from_fn(|k| (c.iter().map(|v| v[k] as f32).sum::<f32>() / n * LIGHTMAP_GAIN).round().min(255.0) as u8)
                    }));
                    (flat_page, Some(texel_uv(k)))
                }
            };
            for part in section.parts.iter().filter(|p| p.is_drawn()) {
                let Some(&s) = materials.get(part.material.max(0) as usize) else { continue };
                if !shaders[s].drawn {
                    continue;
                }
                let key = (s, Some(page));
                if !prims.contains_key(&key) {
                    order.push(key);
                }
                prims.entry(key).or_default().add(section, part, frame, shaders[s].base_scale, uv1, incident, 0);
            }
        };
        for (i, c) in sbsp.root.block(0x9C, 0xB0).iter().enumerate() {
            let section = geometry::read(cache, sbsp.file, c.at(0x28), c.u16(0) as usize, section_compression(c))?;
            add_section(&section, Frame::IDENTITY, lm.clusters.get(i).copied(), None);
        }
        let defs: Vec<Section> = sbsp
            .root
            .block(0x138, 0xC8)
            .iter()
            .map(|d| geometry::read(cache, sbsp.file, d.at(0x28), d.u16(0) as usize, section_compression(d)))
            .collect::<Result<_, _>>()?;
        // Each instance as placed (`bsp/instances.json`): its name, frame,
        // shaders and world bounds. Instanced geometry is drawn into the BSP
        // mesh above, so nothing downstream sees one piece of it otherwise;
        // the remaster's scenery swap reads this to stand a tree of the
        // game's where Halo 2 has one (tools/level/instance_scenery.py).
        let mut placed: Vec<Value> = Vec::new();
        for (i, inst) in sbsp.root.block(0x140, 0x58).iter().enumerate() {
            let Some(def) = defs.get(inst.i16(0x34).max(0) as usize) else { continue };
            let scale = if inst.f32(0) == 0.0 { 1.0 } else { inst.f32(0) };
            let frame = Frame { scale, axes: [inst.vec3(0x04), inst.vec3(0x10), inst.vec3(0x1C)], origin: inst.vec3(0x28) };
            let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
            for v in &def.vertices {
                let p = frame.point(v.position);
                for k in 0..3 {
                    lo[k] = lo[k].min(p[k]);
                    hi[k] = hi[k].max(p[k]);
                }
            }
            let mut names: Vec<&str> = def
                .parts
                .iter()
                .filter_map(|p| materials.get(p.material.max(0) as usize))
                .map(|&s| shaders[s].key.as_str())
                .collect();
            names.sort_unstable();
            names.dedup();
            if !def.vertices.is_empty() {
                placed.push(json!({
                    "index": i, "name": inst.sid(0x50), "definition": inst.i16(0x34),
                    "scale": scale, "forward": frame.axes[0], "left": frame.axes[1], "up": frame.axes[2],
                    "pos": frame.origin, "min": lo, "max": hi, "shaders": names,
                }));
            }
            add_section(def, frame, lm.instances.get(i).copied(), Some(i));
        }
        let inst_name = if bsp_idx == 0 {
            "instances.json".to_string()
        } else {
            format!("instances_{bsp_idx}.json")
        };
        let listing = self.dir.join("bsp").join(inst_name);
        std::fs::create_dir_all(self.dir.join("bsp")).map_err(|e| Error::Io(listing.clone(), e))?;
        let text = serde_json::to_string(&json!({"units": "halo_wu", "instances": placed})).unwrap_or_default();
        std::fs::write(&listing, text).map_err(|e| Error::Io(listing.clone(), e))?;

        if !texels.is_empty() {
            // Named as the pages after page 0 are (`<page 0 stem>_<N>`):
            // lightmap_bake finds page N by that name, not by the manifest.
            let png = match pages.first().and_then(|p| p.strip_suffix(".png")) {
                Some(stem) if !stem.is_empty() => format!("{stem}_{flat_page}.png"),
                _ => "h2_vertex_lit.png".to_string(),
            };
            let mean = average_light(&self.dir.join("textures"), &pages).unwrap_or([128, 128, 128]);
            let (w, h) = (TEXELS_PER_ROW * TEXEL_BLOCK, TEXEL_ROWS_MAX * TEXEL_BLOCK);
            let mut rgba = vec![0u8; w * h * 4];
            let mut lit = 0;
            for k in 0..texels.len().min(TEXELS_PER_ROW * TEXEL_ROWS_MAX) {
                let c = texel_light.get(k).copied().flatten().inspect(|_| lit += 1).unwrap_or(mean);
                let (x0, y0) = ((k % TEXELS_PER_ROW) * TEXEL_BLOCK, (k / TEXELS_PER_ROW) * TEXEL_BLOCK);
                for y in y0..y0 + TEXEL_BLOCK {
                    for x in x0..x0 + TEXEL_BLOCK {
                        rgba[(y * w + x) * 4..(y * w + x) * 4 + 4].copy_from_slice(&[c[0], c[1], c[2], 255]);
                    }
                }
            }
            let img = bitmap::Image { width: w as u32, height: h as u32, rgba };
            bitmap::write_png(&self.dir.join("textures").join(&png), &img)?;
            self.notes.push(format!(
                "{} vertex-lit piece(s) on a page of their own: {lit} from Halo 2's vertex light, the rest at the level's average {mean:?}",
                texels.len()
            ));
            pages.push(png);
        }

        // The glTF: one buffer, one mesh, a primitive per (shader, page).
        let mut gltf = Gltf::default();
        let mut primitives = Vec::new();
        let (mut vertices, mut triangles) = (0usize, 0usize);
        for key in &order {
            let p = &prims[key];
            let sh = &self.shaders[key.0];
            let page = key.1.and_then(|k| pages.get(k as usize).filter(|s| !s.is_empty()).cloned()).filter(|_| !sh.unlit);
            let name = match key.1 {
                Some(k) => format!("{}__lm{k}", sh.key),
                None => sh.key.clone(),
            };
            let extras = json!({"halo": {
                "tag_path": sh.summary["tag_path"], "shader_class": sh.class, "material": sh.key,
                "lightmap_index": key.1, "lightmap_texture": page,
            }});
            let material = gltf.material(&name, sh.base.as_deref(), sh.alpha_mode, sh.double_sided, extras);
            vertices += p.positions.len();
            triangles += p.indices.len() / 3;
            primitives.push(gltf.primitive(p, material));
        }
        let stem = format!("bsp_{bsp_idx}");
        gltf.write(&self.dir.join("bsp"), &stem, primitives)?;
        Ok(json!({
            "surfaces": order.len(),
            "vertices": vertices,
            "triangles": triangles,
            "lightmap_pages": pages,
        }))
    }

    /// Stage a render model (`mode`), every region its first permutation
    /// (the sky's; see [`Self::model_look`]).
    pub fn model(&mut self, mode: &Tag<'c>, jmad: Option<&Tag<'c>>, object: &str, class: &str, scale: f32) -> Result<Option<Value>, Error> {
        self.model_look(mode, jmad, object, class, scale, &Look::default())
    }

    /// Stage a render model (`mode`) as `models/<name>__<class>.gltf` (a
    /// scaled placement's copy as `<name>_x<scale>__<class>.gltf`), in
    /// object space (a section's vertices are stored posed, whatever node
    /// they belong to; the node transforms serve animation): every region's
    /// permutation in `look` at its most detailed level, one primitive per
    /// shader, named for the shader (the scene merge adds the object
    /// lighting suffix). A look other than every region's first permutation
    /// is a file of its own, `<name>__<variant>__<class>.gltf`. Returns the
    /// manifest's model record (`gltf` relative to the staging), or `None`
    /// when the model has no drawable geometry.
    pub fn model_look(
        &mut self,
        mode: &Tag<'c>,
        jmad: Option<&Tag<'c>>,
        object: &str,
        class: &str,
        scale: f32,
        look: &Look,
    ) -> Result<Option<Value>, Error> {
        let rel =
            format!("models/{}{}{}__{class}.gltf", sanitize(object), crate::h2::stage::scale_suffix(scale), look.render_suffix());
        if let Some(done) = self.models.get(&rel) {
            return Ok(done.clone());
        }
        let cache = self.cache;
        let root = mode.root;
        // MCC's mode: regions 0x1C (16 bytes: name, i16, i16, permutations
        // 0x08), sections 0x24 (0x5C: u32 classification, the section info
        // from 0x04, geometry block info at 0x38), nodes 0x48, materials
        // 0x60 (0x20: old shader ref, shader ref at 0x08).
        let joints: Vec<GltfJoint> = if class == "sky" {
            Vec::new()
        } else {
            root.block(0x48, 0x60)
                .iter()
                .map(|n| GltfJoint {
                    name: n.sid(0x00).to_string(),
                    parent: n.i16(0x04),
                    t: n.vec3(0x0C),
                    r: crate::h2::door::norm([n.f32(0x18), n.f32(0x1C), n.f32(0x20), n.f32(0x24)]),
                })
                .collect()
        };
        let materials: Vec<usize> = root
            .block(0x60, 0x20)
            .iter()
            .map(|m| m.tagref(0x08).or_else(|| m.tagref(0x00)).and_then(|r| cache.follow(r)))
            .collect::<Vec<_>>()
            .into_iter()
            .map(|t| self.shader(t))
            .collect();
        let sections = root.block(0x24, 0x5C);
        let mut wanted = Vec::new();
        for (r, region) in root.block(0x1C, 0x10).iter().enumerate() {
            let Some(perm) = look.render(r).and_then(|p| region.block(0x08, 0x10).get(p)) else { continue };
            // L1 (super low) .. L6 (super high): the last that is set.
            if let Some(s) = (0..6).rev().map(|k| perm.i16(0x04 + 2 * k)).find(|&s| s >= 0) {
                if !wanted.contains(&s) {
                    wanted.push(s);
                }
            }
        }
        let mut order: Vec<usize> = Vec::new();
        let mut prims: BTreeMap<usize, Prim> = BTreeMap::new();
        let mut has_skin_data = false;
        let mut used_rigid_node_skin = false;
        for s in wanted {
            let Some(sec) = sections.get(s as usize) else { continue };
            // The section info starts at +0x04 here: its compression flags
            // at +0x1A, its own bounds (rarely set) at +0x1C, else the
            // model's at the root's +0x14.
            let bounds = sec.block(0x1C, 0x38).get(0).or_else(|| root.block(0x14, 0x38).get(0));
            let compression = Compression::from(sec.u16(0x1A), bounds);
            let section = match geometry::read(cache, mode.file, sec.at(0x38), sec.u16(0x04) as usize, compression) {
                Ok(s) => s,
                Err(e) => {
                    self.notes.push(format!("{} section {s}: {e}; left out", mode.name()));
                    continue;
                }
            };
            let sec_cls = sec.u32(0x00);
            let has_rigid_node = !section.node_map.is_empty()
                || !section.vertex_nodes.is_empty()
                || sec_cls == 1;
            if section.skin.is_empty() && joints.len() > 1 && has_rigid_node {
                used_rigid_node_skin = true;
            }
            if !section.skin.is_empty() || (joints.len() > 1 && has_rigid_node) {
                has_skin_data = true;
            }
            for part in section.parts.iter().filter(|p| p.is_drawn()) {
                let Some(&m) = materials.get(part.material.max(0) as usize) else { continue };
                if !self.shaders[m].drawn {
                    continue;
                }
                if !prims.contains_key(&m) {
                    order.push(m);
                }
                let frame = Frame { scale, ..Frame::IDENTITY };
                prims
                    .entry(m)
                    .or_default()
                    .add(&section, part, frame, self.shaders[m].base_scale, Some([0.0, 0.0]), None, joints.len());
            }
        }
        if order.is_empty() {
            self.models.insert(rel, None);
            return Ok(None);
        }
        let emit_skin = !joints.is_empty() && (has_skin_data || jmad.is_some());
        let clips = if emit_skin {
            jmad.map(|g| crate::h2::animation::decode_graph_clips(g, &joints, 8)).unwrap_or_default()
        } else {
            Vec::new()
        };
        if !emit_skin {
            for p in prims.values_mut() {
                p.joints.clear();
                p.weights.clear();
            }
        }
        let mut gltf = Gltf::default();
        let mut primitives = Vec::new();
        let mut triangles = 0;
        for m in &order {
            let sh = &self.shaders[*m];
            let extras = json!({"halo": {"tag_path": sh.summary["tag_path"], "shader_class": sh.class, "material": sh.key}});
            let material = gltf.material(&sh.key, sh.base.as_deref(), sh.alpha_mode, sh.double_sided, extras);
            triangles += prims[m].indices.len() / 3;
            primitives.push(gltf.primitive(&prims[m], material));
        }
        let stem = rel.trim_start_matches("models/").trim_end_matches(".gltf").to_string();
        if emit_skin {
            gltf.write_skinned(&self.dir.join("models"), &stem, primitives, &joints, scale, &clips)?;
        } else {
            gltf.write(&self.dir.join("models"), &stem, primitives)?;
        }
        let record = json!({
            "tag_path": object, "tag_class": class, "gltf": rel,
            "skeletal": emit_skin, "has_rigid_node_skin": emit_skin && used_rigid_node_skin,
            "animations": clips.len(), "triangles": triangles
        });
        let slots: Vec<_> = order.into_iter().filter(|&m| self.shaders[m].summary.get("h2_stencils").is_some()).collect();
        if !slots.is_empty() {
            self.model_stencils.insert(rel.clone(), slots);
        }
        self.models.insert(rel, Some(record.clone()));
        Ok(Some(record))
    }

    /// The simulation assigns a new object index at run time. Use the
    /// placement's persistent identifier at build time, spreading neighboring
    /// IDs with a multiplicative hash. All the object's slots share one
    /// fraction, even when they have different numbers of images.
    pub(super) fn stencils(&self, model: &str, id: u32) -> Option<Value> {
        let slots = self.model_stencils.get(model)?;
        let fraction = id.wrapping_mul(0x9E37_79B9) as u64;
        let mut selected = serde_json::Map::new();
        for &m in slots {
            let sh = &self.shaders[m];
            let frames = sh.summary["h2_stencils"].as_array()?;
            let image = ((fraction * frames.len() as u64) >> 32) as usize;
            selected.insert(sh.key.clone(), json!({
                "image": image, "base": frames[0]["overlay"], "raw": frames[image]["raw"],
            }));
        }
        Some(Value::Object(selected))
    }

    /// A decorator set's model as a glTF of its own
    /// (`models/<set>__decorator<k>.gltf`, in the set's units, z up as the
    /// BSP's) drawn with `shader`: the model's run of the set's indices, a
    /// triangle list, double sided (decorator geometry is thin: leaves,
    /// paper, cans). Its relative path, or `None` when it has no triangles.
    pub fn decorator_model(
        &mut self,
        set_name: &str,
        set: &crate::h2::decorator::Set,
        model: usize,
        shader: Option<Tag<'c>>,
    ) -> Result<Option<String>, Error> {
        let sh = self.shader(shader);
        let (key, base) = (self.shaders[sh].key.clone(), self.shaders[sh].base.clone());
        let rel = format!("models/{}__decorator{model}.gltf", sanitize(set_name));
        if let Some(done) = self.models.get(&rel) {
            return Ok(done.as_ref().map(|_| rel.clone()));
        }
        let Some(m) = set.models.get(model) else { return Ok(None) };
        let section = Section {
            vertices: set
                .vertices
                .iter()
                .map(|v| geometry::Vertex { position: v.position, normal: v.normal, uv: v.uv, ..Default::default() })
                .collect(),
            parts: vec![geometry::Part { kind: 3, flags: 8, material: 0, first: m.first, count: m.count }],
            indices: set.indices.clone(),
            has_lightmap_uv: false,
            has_incident: false,
            vertex_nodes: Vec::new(),
            skin: Vec::new(),
            resources: Vec::new(),
            node_map: Vec::new(),
        };
        let mut prim = Prim::default();
        prim.add(&section, &section.parts[0], Frame::IDENTITY, self.shaders[sh].base_scale, Some([0.0, 0.0]), None, 0);
        if prim.indices.is_empty() || !self.shaders[sh].drawn {
            self.models.insert(rel, None);
            return Ok(None);
        }
        let mut gltf = Gltf::default();
        let s = &self.shaders[sh];
        let extras = json!({"halo": {"tag_path": s.summary["tag_path"], "shader_class": s.class, "material": key}});
        let material = gltf.material(&key, base.as_deref(), s.alpha_mode, true, extras);
        let triangles = prim.indices.len() / 3;
        let primitives = vec![gltf.primitive(&prim, material)];
        let stem = rel.trim_start_matches("models/").trim_end_matches(".gltf").to_string();
        gltf.write(&self.dir.join("models"), &stem, primitives)?;
        let record = json!({"tag_path": set_name, "tag_class": "DECR", "gltf": rel, "skeletal": false, "triangles": triangles});
        self.models.insert(rel.clone(), Some(record));
        Ok(Some(rel))
    }

    /// Decal decorators as a glTF of their own (`models/<name>.gltf`): their
    /// quads, moved by `-origin` (world units, Halo axes), drawn with
    /// `shader`, double sided, each vertex's stored colour (its placement's
    /// tint times its light, `decorator::Decal::colors`) doubled as the
    /// decorator shaders double it, as its light (`_LIGHT`). Its relative
    /// path, or `None` when nothing is drawn.
    pub fn decal_mesh(
        &mut self,
        name: &str,
        decals: &[&crate::h2::decorator::Decal],
        origin: [f32; 3],
        shader: Option<Tag<'c>>,
    ) -> Result<Option<String>, Error> {
        let rel = format!("models/{}.gltf", sanitize(name));
        let mut section = Section::default();
        let mut light = Vec::new();
        let mut billboard = Vec::new();
        for d in decals {
            let base = section.vertices.len() as u32;
            let p = &d.positions;
            // The quad's facing, for its normal.
            let n = if p.len() >= 3 {
                let (a, b) = ([0, 1, 2].map(|k| p[1][k] - p[0][k]), [0, 1, 2].map(|k| p[2][k] - p[0][k]));
                let c = [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
                let l = (c[0] * c[0] + c[1] * c[1] + c[2] * c[2]).sqrt().max(1e-9);
                c.map(|v| v / l)
            } else {
                [0.0, 0.0, 1.0]
            };
            for (k, pos) in p.iter().enumerate() {
                // A sprite's vertex: its normal is its axis, and it carries
                // the way to its base point and its offset across.
                let n = match (d.axis, d.billboard.get(k)) {
                    (Some(axis), Some(&(base, across))) => {
                        let to = to_gltf([base[0] - pos[0], base[1] - pos[1], base[2] - pos[2]]);
                        billboard.push([to[0] * WU_TO_M, to[1] * WU_TO_M, to[2] * WU_TO_M, across * WU_TO_M]);
                        axis
                    }
                    _ => {
                        billboard.push([0.0; 4]);
                        n
                    }
                };
                section.vertices.push(geometry::Vertex {
                    position: [pos[0] - origin[0], pos[1] - origin[1], pos[2] - origin[2]],
                    normal: n,
                    uv: d.uvs.get(k).copied().unwrap_or_default(),
                    ..Default::default()
                });
            }
            light.extend((0..p.len()).map(|k| {
                let c = d.colors.get(k).copied().unwrap_or([0.5; 4]);
                [c[0] * 2.0, c[1] * 2.0, c[2] * 2.0]
            }));
            for t in &d.triangles {
                // Wound to face the normal taken from corners 0, 1, 2.
                section.indices.extend(t.iter().map(|&i| (base + i) as u16));
            }
        }
        if section.indices.is_empty() || section.vertices.len() > u16::MAX as usize {
            return Ok(None);
        }
        section.parts.push(geometry::Part { kind: 4, flags: 8, material: 0, first: 0, count: section.indices.len() });
        let sh = self.shader(shader);
        if !self.shaders[sh].drawn {
            return Ok(None);
        }
        let (key, base) = (self.shaders[sh].key.clone(), self.shaders[sh].base.clone());
        let mut prim = Prim::default();
        prim.add(&section, &section.parts[0], Frame::IDENTITY, self.shaders[sh].base_scale, Some([0.0, 0.0]), None, 0);
        // Prim::add keeps the section's vertex order through its indices.
        prim.light = prim.order.iter().map(|&i| light[i as usize]).collect();
        let sprites = decals.iter().any(|d| d.axis.is_some());
        if sprites {
            prim.billboard = prim.order.iter().map(|&i| billboard[i as usize]).collect();
        }
        let mut gltf = Gltf::default();
        let s = &self.shaders[sh];
        // Sprites draw on a master that turns them (ce_material_spec.py
        // `billboard`): a material of their own.
        let extras = json!({"halo": {"tag_path": s.summary["tag_path"], "shader_class": s.class, "material": key, "billboard": sprites}});
        let name = if sprites { format!("{key}__billboard") } else { key.clone() };
        let material = gltf.material(&name, base.as_deref(), s.alpha_mode, true, extras);
        let triangles = prim.indices.len() / 3;
        let primitives = vec![gltf.primitive(&prim, material)];
        let stem = rel.trim_start_matches("models/").trim_end_matches(".gltf").to_string();
        gltf.write(&self.dir.join("models"), &stem, primitives)?;
        let record = json!({"tag_path": name, "tag_class": "DECR", "gltf": rel, "skeletal": false, "triangles": triangles});
        self.models.insert(rel.clone(), Some(record));
        Ok(Some(rel))
    }

    /// Write `materials.json` (every shader the BSP and models used, keyed by
    /// the glTF material name without its lightmap suffix); the model records.
    /// Stage a bitmap tag's first image for the placement (a decal's): its
    /// PNG's file name and size.
    pub fn stage_bitmap(&mut self, tag: &Tag<'c>) -> Option<(String, u32, u32)> {
        self.stage_decal(tag, 1)
    }

    /// Stage a decal's bitmap for its layer (`deca` +0x04): a multiply (3)
    /// or double multiply (2) decal with the multiply baked for alpha
    /// blending (including the bitmap's own alpha), as
    /// `<stem>__mul<gain>.png`, since multiply blends draw nothing on
    /// these maps; the rest as they are. Its PNG's name and size.
    pub fn stage_decal(&mut self, tag: &Tag<'c>, layer: u16) -> Option<(String, u32, u32)> {
        let info = bitmap::infos(tag).into_iter().next()?;
        Some((self.decal_picture(tag, layer, 0, None)?, info.width, info.height))
    }

    pub(super) fn decal_picture(
        &mut self, tag: &Tag<'c>, layer: u16, index: u32, crop: Option<[u32; 4]>,
    ) -> Option<String> {
        let gain = match layer {
            2 => 2.0,
            3 => 1.0,
            _ => 0.0,
        };
        let mut suffix = match crop {
            Some([x, y, x1, y1]) => format!("__piece_{x}_{y}_{x1}_{y1}"),
            None => String::new(),
        };
        if gain > 0.0 {
            suffix.push_str(&format!("__mul{gain:.0}"));
        }
        self.tex.stage_mapped(self.cache, tag, index, &self.dir, &mut self.notes, &suffix, &suffix, &mut |mips| {
            if let Some(rect) = crop {
                // Mips from the sheet would bleed adjacent pictures. Cook
                // the extracted PNG on its own, like a single-level source.
                let frame = decal_crop(&mips[0], rect)?;
                *mips = vec![frame];
            }
            if gain > 0.0 {
                let painted = coloured_stencil(&mips[0]);
                for m in mips.iter_mut() {
                    for p in m.rgba.chunks_exact_mut(4) {
                        if painted {
                            let texel = placed_multiply_texel([p[0], p[1], p[2], p[3]], gain);
                            p.copy_from_slice(&texel);
                        } else {
                            let (_, a) = multiply_texel([p[0], p[1], p[2]].map(|v| v as f32 / 255.0), gain);
                            let alpha = a * p[3] as f32 / 255.0;
                            p.copy_from_slice(&[0, 0, 0, (alpha * 255.0).round() as u8]);
                        }
                    }
                }
            }
            Ok(())
        })
    }

    pub(crate) fn stage_bitmap_submap(&mut self, tag: &Tag<'c>, submap: usize) -> Option<String> {
        self.tex.stage(self.cache, tag, submap as u32, &self.dir, &mut self.notes)
    }

    pub fn finish(self, summary: &mut Summary) -> Result<Vec<Value>, Error> {
        let mut materials = serde_json::Map::new();
        for sh in &self.shaders {
            materials.entry(sh.key.clone()).or_insert_with(|| {
                json!({"tag_path": sh.summary["tag_path"], "shader_class": sh.class, "alpha_mode": sh.alpha_mode,
                       "double_sided": sh.double_sided, "base_map": sh.base, "shader": sh.summary})
            });
        }
        let text = serde_json::to_string_pretty(&Value::Object(materials)).map_err(|e| Error::Format(e.to_string()))?;
        let path = self.dir.join("materials.json");
        std::fs::write(&path, text + "\n").map_err(|e| Error::Io(path, e))?;
        summary.notes.extend(self.notes);
        Ok(self.models.into_values().flatten().collect())
    }
}

/// A minimal glTF 2.0 writer for the staging's meshes.
#[derive(Default)]
pub(crate) struct Gltf {
    bin: Vec<u8>,
    views: Vec<Value>,
    accessors: Vec<Value>,
    materials: Vec<Value>,
    material_index: BTreeMap<String, usize>,
    images: Vec<Value>,
    image_index: BTreeMap<String, usize>,
}

impl Gltf {
    fn view(&mut self, bytes: &[u8], target: u32) -> usize {
        while self.bin.len() % 4 != 0 {
            self.bin.push(0);
        }
        let at = self.bin.len();
        self.bin.extend_from_slice(bytes);
        self.views.push(json!({"buffer": 0, "byteOffset": at, "byteLength": bytes.len(), "target": target}));
        self.views.len() - 1
    }

    /// Buffer view without `target` (required by glTF 2.0 for `inverseBindMatrices`
    /// and `animations` input/output accessors).
    fn view_raw(&mut self, bytes: &[u8]) -> usize {
        while self.bin.len() % 4 != 0 {
            self.bin.push(0);
        }
        let at = self.bin.len();
        self.bin.extend_from_slice(bytes);
        self.views.push(json!({"buffer": 0, "byteOffset": at, "byteLength": bytes.len()}));
        self.views.len() - 1
    }

    fn floats<const N: usize>(&mut self, data: &[[f32; N]], kind: &str, bounds: bool) -> usize {
        let mut bytes = Vec::with_capacity(data.len() * N * 4);
        for v in data {
            for x in v {
                bytes.extend_from_slice(&x.to_le_bytes());
            }
        }
        let view = self.view(&bytes, 34962);
        let mut a = json!({"bufferView": view, "componentType": 5126, "count": data.len(), "type": kind});
        if bounds && !data.is_empty() {
            let lo: Vec<f32> = (0..N).map(|k| data.iter().map(|v| v[k]).fold(f32::INFINITY, f32::min)).collect();
            let hi: Vec<f32> = (0..N).map(|k| data.iter().map(|v| v[k]).fold(f32::NEG_INFINITY, f32::max)).collect();
            a["min"] = json!(lo);
            a["max"] = json!(hi);
        }
        self.accessors.push(a);
        self.accessors.len() - 1
    }

    fn floats_raw<const N: usize>(&mut self, data: &[[f32; N]], kind: &str, bounds: bool) -> usize {
        let mut bytes = Vec::with_capacity(data.len() * N * 4);
        for v in data {
            for x in v {
                bytes.extend_from_slice(&x.to_le_bytes());
            }
        }
        let view = self.view_raw(&bytes);
        let mut a = json!({"bufferView": view, "componentType": 5126, "count": data.len(), "type": kind});
        if bounds && !data.is_empty() {
            let lo: Vec<f32> = (0..N).map(|k| data.iter().map(|v| v[k]).fold(f32::INFINITY, f32::min)).collect();
            let hi: Vec<f32> = (0..N).map(|k| data.iter().map(|v| v[k]).fold(f32::NEG_INFINITY, f32::max)).collect();
            a["min"] = json!(lo);
            a["max"] = json!(hi);
        }
        self.accessors.push(a);
        self.accessors.len() - 1
    }

    fn u8_vec4(&mut self, data: &[[u8; 4]], normalized: bool) -> usize {
        let mut bytes = Vec::with_capacity(data.len() * 4);
        for v in data {
            bytes.extend_from_slice(v);
        }
        let view = self.view(&bytes, 34962);
        let mut a = json!({"bufferView": view, "componentType": 5121, "count": data.len(), "type": "VEC4"});
        if normalized {
            a["normalized"] = json!(true);
        }
        self.accessors.push(a);
        self.accessors.len() - 1
    }

    pub(crate) fn primitive(&mut self, p: &Prim, material: usize) -> Value {
        let pos = self.floats(&p.positions, "VEC3", true);
        let nrm = self.floats(&p.normals, "VEC3", false);
        let tan = self.floats(&p.tangents, "VEC4", false);
        let uv0 = self.floats(&p.uv0, "VEC2", false);
        let uv1 = self.floats(&p.uv1, "VEC2", false);
        let inc = self.floats(&p.incident, "VEC3", false);
        let light = (!p.light.is_empty()).then(|| self.floats(&p.light, "VEC3", false));
        let billboard = (!p.billboard.is_empty()).then(|| self.floats(&p.billboard, "VEC4", false));
        let idx_bytes: Vec<u8> = p.indices.iter().flat_map(|i| i.to_le_bytes()).collect();
        let view = self.view(&idx_bytes, 34963);
        self.accessors.push(json!({"bufferView": view, "componentType": 5125, "count": p.indices.len(), "type": "SCALAR"}));
        let idx = self.accessors.len() - 1;
        let mut attributes = json!({"POSITION": pos, "NORMAL": nrm, "TANGENT": tan, "TEXCOORD_0": uv0, "TEXCOORD_1": uv1, "_INCIDENT": inc});
        if let Some(light) = light {
            attributes["_LIGHT"] = json!(light);
        }
        if let Some(billboard) = billboard {
            attributes["_BILLBOARD"] = json!(billboard);
        }
        if p.node.len() == p.positions.len() && p.node.iter().any(|n| n[0] != 0.0) {
            attributes["_NODE"] = json!(self.floats(&p.node, "SCALAR", false));
        }
        if p.joints.len() == p.positions.len() && p.weights.len() == p.positions.len() && !p.joints.is_empty() {
            attributes["JOINTS_0"] = json!(self.u8_vec4(&p.joints, false));
            attributes["WEIGHTS_0"] = json!(self.u8_vec4(&p.weights, true));
        }
        json!({"attributes": attributes, "indices": idx, "material": material, "mode": 4})
    }

    pub(crate) fn material(&mut self, name: &str, base: Option<&str>, alpha: &str, double_sided: bool, extras: Value) -> usize {
        if let Some(&i) = self.material_index.get(name) {
            return i;
        }
        let mut pbr = json!({"baseColorFactor": [1.0, 1.0, 1.0, 1.0], "metallicFactor": 0.0, "roughnessFactor": 1.0});
        if let Some(png) = base {
            let uri = format!("../textures/{png}");
            let image = match self.image_index.get(&uri) {
                Some(&i) => i,
                None => {
                    self.images.push(json!({"uri": uri}));
                    self.image_index.insert(uri.clone(), self.images.len() - 1);
                    self.images.len() - 1
                }
            };
            pbr["baseColorTexture"] = json!({"index": image, "texCoord": 0});
        }
        let mut m = json!({"name": name, "pbrMetallicRoughness": pbr, "extras": extras});
        match alpha {
            "MASK" => {
                m["alphaMode"] = json!("MASK");
                m["alphaCutoff"] = json!(0.5);
            }
            "BLEND" => m["alphaMode"] = json!("BLEND"),
            _ => {}
        }
        if double_sided {
            m["doubleSided"] = json!(true);
        }
        self.materials.push(m);
        self.material_index.insert(name.to_string(), self.materials.len() - 1);
        self.materials.len() - 1
    }

    pub(crate) fn write(self, dir: &Path, name: &str, primitives: Vec<Value>) -> Result<(), Error> {
        // Textures index images one to one, through one sampler.
        let textures: Vec<Value> = (0..self.images.len()).map(|i| json!({"source": i, "sampler": 0})).collect();
        let doc = json!({
            "asset": {"version": "2.0", "generator": "mjolnir cache stage"},
            "scene": 0,
            "scenes": [{"nodes": [0]}],
            "nodes": [{"name": name, "mesh": 0}],
            "meshes": [{"name": name, "primitives": primitives}],
            "buffers": [{"uri": format!("{name}.bin"), "byteLength": self.bin.len()}],
            "bufferViews": self.views,
            "accessors": self.accessors,
            "materials": self.materials,
            "images": self.images,
            "textures": textures,
            "samplers": [{"magFilter": 9729, "minFilter": 9987, "wrapS": 10497, "wrapT": 10497}],
        });
        std::fs::write(dir.join(format!("{name}.bin")), &self.bin).map_err(|e| Error::Io(dir.join(format!("{name}.bin")), e))?;
        let text = serde_json::to_string(&doc).map_err(|e| Error::Format(e.to_string()))?;
        std::fs::write(dir.join(format!("{name}.gltf")), text).map_err(|e| Error::Io(dir.join(format!("{name}.gltf")), e))
    }

    /// Write a standard glTF 2.0 skinned model (`nodes[0..N]` joint hierarchy
    /// with Halo node index == glTF node index, `nodes[N]` mesh node with
    /// `"mesh": 0, "skin": 0`, `skins[0]` with column-major `inverseBindMatrices`,
    /// and optional `animations` decoded from `jmad`).
    pub(crate) fn write_skinned(
        mut self,
        dir: &Path,
        name: &str,
        primitives: Vec<Value>,
        joints: &[GltfJoint],
        scale: f32,
        clips: &[GltfClip],
    ) -> Result<(), Error> {
        if joints.is_empty() {
            return self.write(dir, name, primitives);
        }
        let n = joints.len();
        let safe_scale = if scale.is_finite() && scale > 0.0 { scale } else { 1.0 };
        let s_m = WU_TO_M * safe_scale;
        let finite_vec3 = |v: [f32; 3]| v.map(|c| if c.is_finite() { c } else { 0.0 });
        let local_t: Vec<[f32; 3]> = joints.iter().map(|j| finite_vec3(to_gltf(j.t).map(|c| c * s_m))).collect();
        let local_r: Vec<[f32; 4]> = joints.iter().map(|j| halo_to_gltf_quat(j.r)).collect();

        // Build a guaranteed-acyclic forest for `nodes[].children`, `scenes[].nodes`,
        // and `inverseBindMatrices`: reject out-of-range, self-parented, or cyclic edges.
        let mut parent_of: Vec<Option<usize>> = vec![None; n];
        let mut children: Vec<Vec<usize>> = vec![Vec::new(); n];
        let mut roots: Vec<usize> = Vec::new();
        for (i, j) in joints.iter().enumerate() {
            let valid_parent = usize::try_from(j.parent).ok().filter(|&p| {
                if p >= n || p == i {
                    return false;
                }
                // Walk already-accepted ancestors of `p` to ensure adding `p -> i` creates no cycle.
                let mut cur = Some(p);
                for _ in 0..n {
                    match cur {
                        Some(a) if a == i => return false,
                        Some(a) => cur = parent_of[a],
                        None => return true,
                    }
                }
                false
            });
            if let Some(p) = valid_parent {
                parent_of[i] = Some(p);
                children[p].push(i);
            } else {
                roots.push(i);
            }
        }

        let all_skinned = !primitives.is_empty()
            && primitives
                .iter()
                .all(|p| p.get("attributes").and_then(|a| a.get("JOINTS_0")).is_some());

        // Only compute & write `inverseBindMatrices` when the mesh actually binds a skin
        // (avoids emitting an orphaned accessor + bufferView when unskinned).
        let ibm_acc = if all_skinned {
            fn quat_mat3([x, y, z, w]: [f32; 4]) -> [[f32; 3]; 3] {
                [
                    [1.0 - 2.0 * (y * y + z * z), 2.0 * (x * y - z * w), 2.0 * (x * z + y * w)],
                    [2.0 * (x * y + z * w), 1.0 - 2.0 * (x * x + z * z), 2.0 * (y * z - x * w)],
                    [2.0 * (x * z - y * w), 2.0 * (y * z + x * w), 1.0 - 2.0 * (x * x + y * y)],
                ]
            }
            fn world_of(
                i: usize,
                parent_of: &[Option<usize>],
                lt: &[[f32; 3]],
                lr: &[[f32; 4]],
                cache: &mut [Option<([[f32; 3]; 3], [f32; 3])>],
            ) -> ([[f32; 3]; 3], [f32; 3]) {
                if let Some(w) = cache[i] {
                    return w;
                }
                let r = quat_mat3(lr[i]);
                let t = lt[i];
                let res = match parent_of[i] {
                    Some(p) => {
                        let (pr, pt) = world_of(p, parent_of, lt, lr, cache);
                        let rr = std::array::from_fn(|row| std::array::from_fn(|col| (0..3).map(|k| pr[row][k] * r[k][col]).sum()));
                        let tt = std::array::from_fn(|row| pt[row] + (0..3).map(|k| pr[row][k] * t[k]).sum::<f32>());
                        (rr, tt)
                    }
                    None => (r, t),
                };
                cache[i] = Some(res);
                res
            }
            let mut world_cache = vec![None; n];
            let mut ibms: Vec<[f32; 16]> = Vec::with_capacity(n);
            for i in 0..n {
                let (r, t) = world_of(i, &parent_of, &local_t, &local_r, &mut world_cache);
                // Inverse of rigid [R | t; 0 1] is [R^T | -R^T t; 0 1], stored column-major.
                let ti: [f32; 3] = std::array::from_fn(|row| -(0..3).map(|k| r[k][row] * t[k]).sum::<f32>());
                ibms.push([
                    r[0][0], r[0][1], r[0][2], 0.0,
                    r[1][0], r[1][1], r[1][2], 0.0,
                    r[2][0], r[2][1], r[2][2], 0.0,
                    ti[0],   ti[1],   ti[2],   1.0,
                ]);
            }
            Some(self.floats_raw(&ibms, "MAT4", false))
        } else {
            None
        };

        // Joint nodes 0..n, then mesh node n.
        let mut nodes: Vec<Value> = Vec::with_capacity(n + 1);
        for i in 0..n {
            let mut node = json!({
                "name": joints[i].name,
                "translation": local_t[i],
                "rotation": local_r[i],
            });
            if !children[i].is_empty() {
                node["children"] = json!(children[i]);
            }
            nodes.push(node);
        }
        let mesh_node = if ibm_acc.is_some() {
            json!({"name": name, "mesh": 0, "skin": 0})
        } else {
            json!({"name": name, "mesh": 0})
        };
        nodes.push(mesh_node);
        roots.push(n);

        // Embed decoded jmad animations (`channels` + `samplers`).
        let mut gltf_anims: Vec<Value> = Vec::new();
        for clip in clips {
            if clip.frames.is_empty() {
                continue;
            }
            let fps = if clip.fps.is_finite() && clip.fps > 0.0 { clip.fps } else { 30.0 };
            let times: Vec<[f32; 1]> = (0..clip.frames.len()).map(|f| [f as f32 / fps]).collect();
            let mut channels: Vec<Value> = Vec::new();
            let mut samplers: Vec<Value> = Vec::new();
            let mut time_acc: Option<usize> = None;
            let mut get_time_acc = |this: &mut Self| -> usize {
                *time_acc.get_or_insert_with(|| this.floats_raw(&times, "SCALAR", true))
            };
            for j in 0..n {
                let mut ts: Vec<[f32; 3]> = Vec::with_capacity(clip.frames.len());
                let mut rs: Vec<[f32; 4]> = Vec::with_capacity(clip.frames.len());
                let mut ss: Vec<[f32; 3]> = Vec::with_capacity(clip.frames.len());
                let (mut t_moves, mut r_moves, mut s_moves) = (false, false, false);
                for frame in &clip.frames {
                    let Some(p) = frame.get(j) else { continue };
                    let tg = finite_vec3(to_gltf(p.t).map(|c| c * s_m));
                    if (0..3).any(|k| (tg[k] - local_t[j][k]).abs() > 1e-4) {
                        t_moves = true;
                    }
                    ts.push(tg);
                    let mut rg = halo_to_gltf_quat(p.r);
                    if let Some(&prev) = rs.last() {
                        let dot: f32 = prev.iter().zip(rg.iter()).map(|(a, b)| a * b).sum();
                        if dot < 0.0 {
                            rg = rg.map(|c| -c);
                        }
                    }
                    let rest_dot: f32 = rg.iter().zip(local_r[j].iter()).map(|(a, b)| a * b).sum::<f32>().abs();
                    if 1.0 - rest_dot > 1e-5 {
                        r_moves = true;
                    }
                    rs.push(rg);
                    let sc = if p.s.is_finite() && p.s > 0.0 { p.s } else { 1.0 };
                    if (sc - 1.0).abs() > 1e-4 {
                        s_moves = true;
                    }
                    ss.push([sc, sc, sc]);
                }
                if ts.len() != clip.frames.len() {
                    continue;
                }
                if t_moves {
                    let input = get_time_acc(&mut self);
                    let output = self.floats_raw(&ts, "VEC3", false);
                    let si = samplers.len();
                    samplers.push(json!({"input": input, "interpolation": "LINEAR", "output": output}));
                    channels.push(json!({"sampler": si, "target": {"node": j, "path": "translation"}}));
                }
                if r_moves {
                    let input = get_time_acc(&mut self);
                    let output = self.floats_raw(&rs, "VEC4", false);
                    let si = samplers.len();
                    samplers.push(json!({"input": input, "interpolation": "LINEAR", "output": output}));
                    channels.push(json!({"sampler": si, "target": {"node": j, "path": "rotation"}}));
                }
                if s_moves {
                    let input = get_time_acc(&mut self);
                    let output = self.floats_raw(&ss, "VEC3", false);
                    let si = samplers.len();
                    samplers.push(json!({"input": input, "interpolation": "LINEAR", "output": output}));
                    channels.push(json!({"sampler": si, "target": {"node": j, "path": "scale"}}));
                }
            }
            if !channels.is_empty() {
                gltf_anims.push(json!({"name": clip.name, "channels": channels, "samplers": samplers}));
            }
        }

        let textures: Vec<Value> = (0..self.images.len()).map(|i| json!({"source": i, "sampler": 0})).collect();
        let mut doc = json!({
            "asset": {"version": "2.0", "generator": "mjolnir cache stage"},
            "scene": 0,
            "scenes": [{"nodes": roots}],
            "nodes": nodes,
            "meshes": [{"name": name, "primitives": primitives}],
            "buffers": [{"uri": format!("{name}.bin"), "byteLength": self.bin.len()}],
            "bufferViews": self.views,
            "accessors": self.accessors,
            "materials": self.materials,
            "images": self.images,
            "textures": textures,
            "samplers": [{"magFilter": 9729, "minFilter": 9987, "wrapS": 10497, "wrapT": 10497}],
        });
        if let Some(ibm) = ibm_acc {
            let joint_indices: Vec<usize> = (0..n).collect();
            doc["skins"] = json!([{"joints": joint_indices, "inverseBindMatrices": ibm}]);
        }
        if !gltf_anims.is_empty() {
            doc["animations"] = json!(gltf_anims);
        }
        std::fs::write(dir.join(format!("{name}.bin")), &self.bin).map_err(|e| Error::Io(dir.join(format!("{name}.bin")), e))?;
        let text = serde_json::to_string(&doc).map_err(|e| Error::Format(e.to_string()))?;
        std::fs::write(dir.join(format!("{name}.gltf")), text).map_err(|e| Error::Io(dir.join(format!("{name}.gltf")), e))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_object_random_image_transform_over_the_full_bitmap_is_a_stencil() {
        use crate::h2::testmap::TestMap;
        let mut m = TestMap::new();
        let (datum, root) = m.tag(b"shad", "box", 0x28);
        let post = m.block(root + 0x20, 1, 0x7c);
        let overlay = m.block(post + 0x3c, 5, 0x14);
        for (i, input) in ["random_constant", "holiday", "", "random_constant", "random_constant"].iter().enumerate() {
            let at = overlay + i * 0x14;
            if !input.is_empty() {
                m.string_id(at, input);
            }
            if i == 3 {
                m.string_id(at + 4, "power");
            }
            let data = m.block(at + 0xc, 20, 1);
            m.u32s(data, &[u32::from(i == 4), 0, 4.0f32.to_bits()]);
        }
        // A scroll on the same parameter, an image, and several
        // lookalikes including a scroll alone and a bad reference.
        let refs = m.block(post + 0x44, 7, 4);
        m.u32s(refs, &[4 << 16, 0, 1, 2, 3, 4, 100]);
        let params = m.block(post + 0x4c, 7, 2);
        let desc = m.block(post + 0x54, 7, 4);
        for (slot, (first, len)) in [(0u16, 2u16), (2, 1), (3, 1), (4, 1), (5, 1), (0, 1), (6, 1)].into_iter().enumerate() {
            m.put(params + 2 * slot, &(first | len << 9).to_le_bytes());
            m.u32s(desc + 4 * slot, &[slot as u32 | (slot as u32) << 24]);
        }
        let cache = m.open();
        let shad = cache.tag(&cache.map, datum).unwrap();
        let p = shad.root.block(0x20, 0x7c).get(0).unwrap();
        let slots = Slots { bitmap: [(0, 7)].into(), rows: BTreeMap::new() };
        assert!(random_bitmap(p, &slots, 7, 4));
        assert!(!random_bitmap(p, &slots, 7, 6));
        for slot in 0..7 {
            assert!(!random_bitmap(p, &slots, slot, 4), "slot {slot}");
        }
    }

    #[test]
    fn a_shared_model_uses_one_stable_fraction_for_all_its_stencils() {
        use crate::h2::testmap::TestMap;
        let mut m = TestMap::new();
        m.tag(b"shad", "box", 0x28);
        let cache = m.open();
        let mut renderer = Renderer::new(&cache, Path::new("."));
        for (name, count) in [("left", 3), ("right", 6)] {
            let mut sh = shader_summary(&cache, None, Path::new("."), &mut renderer.tex, &mut renderer.notes);
            sh.key = name.into();
            sh.summary["h2_stencils"] = Value::Array((0..count).map(|i| json!({
                "raw": format!("{name}{i}.png"), "overlay": format!("{name}{i}__overlay.png"),
            })).collect());
            renderer.shaders.push(sh);
        }
        renderer.model_stencils.insert("box".into(), vec![0, 1]);
        assert!(renderer.stencils("other", 1).is_none());
        let first = renderer.stencils("box", 1).unwrap();
        assert_eq!(first["right"], json!({"image": 3, "base": "right0__overlay.png", "raw": "right3.png"}));
        let mut seen = [false; 6];
        for id in 0..32 {
            let images = renderer.stencils("box", id).unwrap();
            let i = images["right"]["image"].as_u64().unwrap();
            assert_eq!(images["left"]["image"], i / 2);
            seen[i as usize] = true;
        }
        assert!(seen.into_iter().all(|s| s));
        assert_eq!(renderer.stencils("box", 1).unwrap(), first);
    }

    #[test]
    fn a_turn_follows_the_remapped_bitmap_and_keeps_the_scroll() {
        use crate::h2::testmap::TestMap;
        let mut m = TestMap::new();
        let (datum, root) = m.tag(b"shad", "storm", 0x28);
        let post = m.block(root + 0x20, 1, 0x7c);
        let overlay = m.block(post + 0x3c, 3, 0x14);
        for (i, seconds, lo, hi) in [(0, 35.0f32, 1.0f32, 0.0f32), (1, 90., 0., 1.), (2, 1., 0., 1.)] {
            let at = overlay + i * 0x14;
            m.u32s(at + 8, &[seconds.to_bits()]);
            let data = m.block(at + 0xc, 20, 1);
            m.u32s(data + 4, &[lo.to_bits(), hi.to_bits()]);
        }
        m.string_id(overlay + 2 * 0x14, "power");
        let refs = m.block(post + 0x44, 3, 4);
        m.u32s(refs, &[7 << 16, (4 << 16) | 1, (5 << 16) | 2]);
        let param = m.block(post + 0x4c, 1, 2);
        m.put(param, &(3u16 << 9).to_le_bytes());
        let desc = m.block(post + 0x54, 2, 4);
        m.u32s(desc, &[3, 0xff000001]); // texture slot 3, then an unbound parameter
        let cache = m.open();
        let shad = cache.tag(&cache.map, datum).unwrap();
        let slots = Slots { bitmap: [(3, 2)].into(), rows: BTreeMap::new() };
        let scroll = slot_scroll(shad.root.block(0x20, 0x7c).get(0), &slots);
        let stage = |b| chicago_map(Some("cloud.png".into()), b, 0, &BTreeMap::new(), &scroll);
        let base = stage(2);
        assert_eq!(base["rotation_animation_center"], json!([0.5, 0.5]));
        assert_eq!(base["rotation_animation_function"], 6);
        assert_eq!(base["rotation_animation_period"], 35.);
        assert_eq!(base["rotation_animation_scale"], -360.);
        assert_eq!(base["u_animation_period"], 90.);
        assert_eq!(base["u_animation_scale"], 1.);
        assert!(base.get("v_animation_period").is_none());
        assert!(stage(1).get("rotation_animation_function").is_none());
        assert!(stage(3).get("rotation_animation_function").is_none());
    }

    #[test]
    fn two_colour_wave_keeps_black_phase_and_input() {
        let mut data = [0u8; 36];
        data[..3].copy_from_slice(&[3, 0x20, 2]);
        data[8..11].fill(255);
        data[16..19].copy_from_slice(&[0, 255, 0]);
        for (p, x) in data[20..].chunks_exact_mut(4).zip([5.5f32, 0.5, -12.0, 12.0]) {
            p.copy_from_slice(&x.to_le_bytes());
        }
        let v = prop_glow_curve(&data, "open", 2.0).unwrap();
        assert_eq!(v["input"], "open");
        assert_eq!(v["start"], json!([0.0, 0.0, 0.0]));
        assert_eq!(v["end"], json!([0.0, 1.0, 0.0]));
        assert_eq!(v["wave"], json!([2.0, 5.5, 0.5]));
        assert_eq!(v["range"], json!([-12.0, 12.0]));
        assert_eq!(prop_glow_curve(&data, "", 2.0).unwrap()["wave"][1], 2.75);
        assert!(prop_glow_curve(&data[..35], "", 1.0).is_none());
        assert!(prop_glow_curve(&data, "", 0.0).is_none());
        data[20..24].copy_from_slice(&f32::NAN.to_le_bytes());
        assert!(prop_glow_curve(&data, "open", 1.0).is_none());
    }

    #[test]
    fn decal_crop_excludes_other_pictures_and_keeps_alpha() {
        let img = Image { width: 3, height: 2, rgba: (0..24).collect() };
        let part = decal_crop(&img, [1, 0, 2, 2]).unwrap();
        assert_eq!((part.width, part.height), (1, 2));
        assert_eq!(part.rgba, [4, 5, 6, 7, 16, 17, 18, 19]);
        assert!(decal_crop(&img, [2, 0, 4, 1]).is_err());
        assert!(decal_crop(&img, [2, 0, 2, 1]).is_err());
    }

    /// Specular where the lightmap passes write the base alpha mask: not
    /// through the env, overlay, no-specular or alpha-tested ones.
    #[test]
    fn specular_masks() {
        for l in [
            &["lightmap_tex_detail"][..],
            &["lightmap_tex", "lightmap_tex_detail_blend_detail"],
            &["lightmap_tex_detail_alpha_test_no_bump"],
            &["lightmap_tex_one_change_color"],
        ] {
            assert!(specular_mask(l), "{l:?}");
        }
        for l in [
            &[][..],
            &["lightmap_tex_env", "lightmap_tex_env_detail"],
            &["lightmap_tex", "lightmap_tex_detail_overlay"],
            &["lightmap_tex_detail_no_specular"],
            &["lightmap_tex_detail_alpha_test"],
            &["lightmap_tex_env_detail_alpha_test"],
        ] {
            assert!(!specular_mask(l), "{l:?}");
        }
    }

    /// The slot tables put the base map where Lockout's shaders have it.
    #[test]
    fn templates_find_their_base_maps() {
        assert_eq!(template("tex_bump").slots[2], "base");
        assert_eq!(template("tex_bump_illum").slots[1], "base");
        assert_eq!(template("tex_bump_detail_blend").slots[1], "base");
        assert_eq!(template("tex_bump_alpha_test").slots[3], "base");
        assert!(template("tex_bump_alpha_test").alpha_tested);
        assert_eq!(template("one_alpha_env").transparent, 1);
        assert_eq!(template("two_alpha_env_illum").slots[..3], ["env", "mask", "base"]);
        assert_eq!(template("plasma_alpha").transparent, 4);
        assert_eq!(template("one_add_two_plus_two").transparent, 1, "a product of its maps, alpha blended");
        // Ascension's sky: the cloud cover's cloud map is bitmap 0 and its
        // mask bitmap 1; the sun shafts' mask is bitmap 0, added.
        assert_eq!(template("sky_two_alpha_clouds").slots, &["base", "mask"]);
        assert_eq!(template("sky_one_add_illum_detail").slots, &["mask", "base"]);
        assert_eq!(template("sky_one_add_illum_detail").transparent, 4);
        assert_eq!(template("add_illum_detail").slots, &["mask", "base"]);
        assert_eq!(template("sky_two_add_clouds").slots, &["base", "mask"]);
        assert_eq!(template("two_add_clouds").transparent, 4);
        assert_eq!(template("two_add_detail_masked").slots, &["base", "mask"]);
        assert_eq!(template("two_add_env_illum").slots[3], "base");
        assert_eq!(template("sky_one_alpha_env_clamped").slots[2], "base");
        assert_eq!(template("tex_bump_env_illum_combined").slots[5], "self_illum");
    }

    /// Only tex_bump_detail_blend keeps its details' tiling first; its
    /// siblings are bump-first (on the 24 maps their constant 1 is always
    /// (1, 1), the base). Every alpha-test variant cuts out.
    #[test]
    fn detail_templates_read_the_base_tiling_where_it_is() {
        let base = |n: &str| template(n).tiling.iter().find(|t| t.0 == "base").map(|t| t.1);
        assert_eq!(base("tex_bump_detail_blend"), Some(2));
        assert_eq!(base("tex_bump_detail_keep"), Some(1));
        assert_eq!(base("tex_bump_detail_blend_detail"), Some(1));
        assert_eq!(base("tex_bump_three_detail_blend"), Some(1));
        assert!(template("tex_bump_env_alpha_test").alpha_tested);
        assert_eq!(template("tex_bump_alpha_test_single_pass").slots[2], "base");
        assert_eq!(template("tex_bump_alpha_test_single_pass").transparent, 0);
        assert_eq!(template("tex_bump_alpha_test_single_pass").alpha_from, "bump");
        assert_eq!(template("tex_bump_alpha_test_clamped_single_pass").alpha_from, "bump");
        let grate = template("tex_bump_alpha_test");
        assert_eq!((grate.alpha_from, grate.alpha_combined), ("bump", true), "base alpha x bump alpha");
        assert_eq!(template("tex_bump_alpha_test_clamped").alpha_from, "bump");
        assert!(!template("tex_bump_alpha_test_single_pass").alpha_combined);
        let combined = template("tex_bump_env_alpha_test_combined");
        assert_eq!((combined.alpha_from, combined.slots[1], combined.alpha_tested), ("alpha", "alpha", true));
        assert_eq!(template("tex_bump_plasma_one_channel_illum").slots, &["bump", "base", "detail", "plasma"]);
        assert_eq!(template("overlay").transparent, 1, "a double multiply, baked for alpha blending");
    }

    /// The fusion coil core's band is dark at its level (alphas 0.43 to
    /// 0.5 against 0.302) and lit at it.
    #[test]
    fn the_plasma_band_reads_as_compiled() {
        assert_eq!(plasma_band(0.47, 0.302), 0.0);
        assert!((plasma_band(0.302, 0.302) - 1.0).abs() < 1e-3);
        assert!((plasma_band(0.31, 0.302) - 0.66).abs() < 0.01);
    }

    /// An overlay's neutral grey is clear, darker texels black over the
    /// frame by how much they darken it, brighter ones clear.
    #[test]
    fn overlays_bake_their_multiply_into_alpha() {
        assert!(overlay_texel([0.5; 3]).1.abs() < 1e-6);
        let (c, a) = overlay_texel([0.25; 3]);
        assert_eq!(c, [0.0; 3]);
        assert!((a - 0.5).abs() < 1e-6);
        assert_eq!(overlay_texel([0.506, 0.502, 0.506]).1, 0.0);
        assert_eq!(overlay_texel([1.0, 0.5, 0.5]).1, 0.0);
    }

    #[test]
    fn coloured_stencils_use_coverage_and_a_consistent_tint() {
        let stencil = |rgba: [[u8; 4]; 3]| coloured_stencil(&Image { width: 3, height: 1, rgba: rgba.concat() });
        assert!(stencil([[0; 4], [98, 255, 96, 255], [110, 162, 123, 42]]));
        assert!(stencil([[255, 255, 255, 0], [156, 0, 13, 128], [225, 105, 107, 255]]));
        assert!(!stencil([[0; 4]; 3]));
        assert!(!stencil([[60, 80, 200, 255]; 3]));
        assert!(!stencil([[0; 4], [57, 60, 57, 90], [140, 138, 140, 255]]));
        assert!(!stencil([[0; 4], [120, 90, 50, 255], [206, 162, 151, 210]]));
        assert!(!stencil([[0; 4], [173, 130, 82, 255], [253, 11, 0, 1]]));
        assert!(!stencil([[0; 4], [255, 0, 0, 128], [0, 255, 255, 128]]));
    }

    #[test]
    fn placed_multiply_preserves_masked_colours_over_mid_grey() {
        // Four team colours, in both multiply modes. The brightest two
        // formerly had zero opacity even at full coverage.
        for (rgb, gain) in [([98, 255, 96], 2.0), ([255, 213, 27], 2.0), ([0, 0, 219], 2.0), ([225, 0, 13], 1.0)] {
            for coverage in [0, 1, 63, 128, 255] {
                let out = placed_multiply_texel([rgb[0], rgb[1], rgb[2], coverage], gain);
                assert_eq!(out[3], coverage);
                for i in 0..3 {
                    let alpha = out[3] as f32 / 255.0;
                    let actual = 127.5 + alpha * (out[i] as f32 - 127.5);
                    let expected = 127.5 + coverage as f32 * 0.5 * (gain * rgb[i] as f32 / 255.0 - 1.0);
                    assert!((actual - expected).abs() <= 0.51, "{rgb:?} at {coverage}");
                }
            }
        }
    }

    #[test]
    fn placed_greys_keep_their_shadow_and_clear_borders() {
        for grey in 0..=255 {
            for gain in [1.0, 2.0] {
                for coverage in [0, 93, 255] {
                    let expected = (coverage as f32 * (1.0f32 - gain * grey as f32 / 255.0).max(0.0)).round() as u8;
                    assert_eq!(placed_multiply_texel([grey, grey, grey, coverage], gain), [0, 0, 0, expected]);
                }
            }
        }
        assert_eq!(placed_multiply_texel([64, 96, 128, 0], 1.0)[3], 0);
    }

    /// Uneven tiling becomes a repeated copy: the palm bark's 2 x 12 is six
    /// copies down at scale 2; the beach's 128 x 64 two across at 64.
    #[test]
    fn uneven_tiling_repeats_the_map() {
        assert_eq!(repeats(2.0, 12.0), Some((1, 6)));
        assert_eq!(repeats(128.0, 64.0), Some((2, 1)));
        assert_eq!(repeats(16.0, 16.0), None);
        let img = Image { width: 2, height: 1, rgba: vec![1, 1, 1, 1, 2, 2, 2, 2] };
        let t = tile_image(&img, 2, 3);
        assert_eq!((t.width, t.height), (4, 3));
        assert_eq!(&t.rgba[8 * 2..8 * 2 + 8], &[1, 1, 1, 1, 2, 2, 2, 2]);
        assert_eq!(&t.rgba[16 * 2 + 8..16 * 2 + 16], &[1, 1, 1, 1, 2, 2, 2, 2]);
    }

    /// A slide's repeats per period become a scroll speed, and its phase
    /// goes back into the offset `chicago_map` took it from.
    #[test]
    fn plasma_maps_scroll_per_second() {
        let m = json!({"map_u_scale": 2.0, "map_v_scale": 3.0, "map_u_offset": -0.25, "map_v_offset": 0.5,
                       "u_animation_function": 6, "u_animation_period": 4.0, "u_animation_scale": 1.0,
                       "u_animation_phase": 1.0});
        let (x, s) = plasma_map(&m);
        assert_eq!(x, [2.0, 3.0, 0.0, 0.5]);
        assert_eq!(s, [0.25, 0.0]);
    }

    /// The cut-out's alpha resamples a smaller map bilinearly.
    #[test]
    fn alpha_resamples_bilinearly() {
        let img = Image { width: 2, height: 1, rgba: vec![0, 0, 0, 0, 0, 0, 0, 255] };
        assert_eq!(sample_alpha(&img, 0.25, 0.5), 0);
        assert_eq!(sample_alpha(&img, 0.75, 0.5), 255);
        assert_eq!(sample_alpha(&img, 0.5, 0.5), 128);
    }

    /// A tinted copy is named by its tint in hundredths; a plain gain names
    /// nothing. The transparent templates' texture rows give scale and offset.
    #[test]
    fn tinted_copies_and_texture_rows_read_as_the_shaders_have_them() {
        assert_eq!(tint_suffix([1.0; 3]), "");
        assert_eq!(tint_suffix([0.47, 0.47, 0.6]), "__t2f2f3c");
        // A slot's rows by its descriptors: Ascension's cloud plane binds
        // bitmap 1 to slot 0 and puts slot 1's rows (descriptors 0x5d4,
        // 0x5f5: mask 14 and 15, slot 1) in constants 0 and 1.
        let slots = Slots {
            bitmap: [(0, 1), (1, 0)].into_iter().collect(),
            rows: [((1, 14), 0), ((1, 15), 1), ((0, 14), 2), ((0, 15), 3)].into_iter().collect(),
        };
        let consts = [[3.0, 0.0, 0.0, 0.0], [0.0, 3.0, 0.0, 0.0], [1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.5]];
        let x = bitmap_transforms(&slots, &consts);
        assert_eq!(x[&0], [3.0, 3.0, 0.0, 0.0], "bitmap 0 takes slot 1's rows");
        assert_eq!(x[&1], [1.0, 1.0, 0.0, 0.5]);
    }

    /// The env templates' constants: tex_bump_env (the Chief's visor) has an
    /// albedo tint first, the _combined ones (Lockout's generic_grey) do not;
    /// the colours always sit before the alpha-only brightness pair.
    #[test]
    fn env_constants_find_the_colours_before_the_brightnesses() {
        let c = |r: u8, g: u8, b: u8, a: u8| [r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, a as f32 / 255.0];
        let visor = [c(255, 255, 255, 0), c(255, 186, 89, 0), c(219, 219, 166, 0), c(0, 0, 0, 229), c(0, 0, 0, 255), c(255, 232, 186, 0)];
        let (f, g, bf, bg) = env_constants(&visor).unwrap();
        assert_eq!((f, g), (visor[1], visor[2]));
        assert_eq!((bf, bg), (229.0 / 255.0, 1.0));
        let grey = [c(255, 255, 255, 0), c(139, 139, 139, 0), c(0, 0, 0, 255), c(0, 0, 0, 255), c(255, 255, 255, 0)];
        assert_eq!(env_constants(&grey).unwrap().1, grey[1]);
        assert!(env_constants(&[c(255, 255, 255, 0), c(180, 179, 189, 0)]).is_none());
    }

    #[test]
    fn the_teleporter_plasma_averages_to_green() {
        // teleporter_plasma's pixel constants: cyan, green, -, yellow.
        let c = |r: u8, g: u8, b: u8| [r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, 0.0];
        let t = plasma_tint(&[c(100, 227, 255), c(109, 217, 104), c(0, 0, 0), c(249, 255, 15)], None, None);
        assert!(t[1] > t[0] && t[1] > t[2], "{t:?}");
        assert!((t[1] - 1.165).abs() < 0.03, "{t:?}");
        assert!(template("one_add_illum").slots == ["base"]);
        assert!(!is_placeholder(r"shaders\default_bitmaps\bitmaps\clouds_256"));
        assert!(is_placeholder(r"shaders\default_bitmaps\bitmaps\gray_50_percent"));
    }

    /// The engine's overlay functions as slides: identity runs lo to hi
    /// over the period, linear at slope -1 runs back, a periodic slide at
    /// frequency 2 repeats twice per period, a constant does not move.
    #[test]
    fn overlays_slide_as_the_engine_evaluates_them() {
        let blob = |kind: u8, sub: u8, floats: &[(usize, f32)]| {
            let mut b = vec![0u8; 0x2C];
            b[0] = kind;
            b[2] = sub;
            b[4..8].copy_from_slice(&0.0f32.to_le_bytes());
            b[8..12].copy_from_slice(&1.0f32.to_le_bytes());
            for &(at, v) in floats {
                b[at..at + 4].copy_from_slice(&v.to_le_bytes());
            }
            b
        };
        assert_eq!(overlay_motion(120.0, &blob(0, 0, &[])), Some((120.0, 1.0, 0.0)));
        assert_eq!(overlay_motion(45.0, &blob(4, 0, &[(0x24, -1.0), (0x28, 1.0)])), Some((45.0, -1.0, 0.0)));
        assert_eq!(overlay_motion(50.0, &blob(3, 6, &[(0x14, 2.0), (0x18, 0.0), (0x1C, 0.0), (0x20, 1.0)])), Some((25.0, 1.0, 0.0)));
        assert_eq!(overlay_motion(1.0, &blob(1, 0, &[])), None);
    }

    /// Halo (x, y, z) is glTF (x, z, -y): a rotation, so winding survives.
    #[test]
    fn the_axis_swap_is_a_rotation() {
        let (x, y, z) = (to_gltf([1.0, 0.0, 0.0]), to_gltf([0.0, 1.0, 0.0]), to_gltf([0.0, 0.0, 1.0]));
        assert_eq!(cross(x, y), z);
    }

    /// All 36 Halo 2 templates discovered across the 26 MCC maps (incl. `shared.map`)
    /// match explicitly (`fallback == false`) with DXBC-proven slot layouts, while
    /// unknown template names still flag `fallback == true`.
    #[test]
    fn all_36_batch3_h2_templates_match_explicitly() {
        let all_36 = [
            "active_camo_opaque",
            "ammo_meter",
            "dashlight_generic",
            "emblem_flag",
            "emblem_overlay_simple",
            "meter_active_camo",
            "ocean_static",
            "ocean_static_opaque_blend",
            "overshield",
            "particle_alpha_test",
            "particle_plasma",
            "plasma_light_gel",
            "plasma_mask_offset",
            "plasma_shield",
            "plasma_shield_change_color",
            "player_training",
            "prt_scarab",
            "prt_simple",
            "prt_simple_lm_emissive",
            "render_layer_disabled",
            "roadsign_glass_newmombasa",
            "scope",
            "shield_test",
            "tex_env_3_channel_illum",
            "text_flash",
            "water_edge_blend",
            "water_static",
            "waypoint_arrow",
            "waypoint_arrow_meter",
            "waypoint_emblem",
            "waypoint_icon_meter",
            "widget_gradient_flash",
            "widget_legacy_meter",
            "widget_meter_custom",
            "widget_simple_custom",
            "widget_simple_flash",
        ];
        for name in all_36 {
            assert!(!template(name).fallback, "template {name} unexpectedly fell back");
        }
        assert!(template("nonexistent_custom_template_xyz").fallback);
        assert_eq!(template("tex_env_3_channel_illum").slots, &["base", "detail", "env", "self_illum"]);
        assert_eq!(template("prt_simple_lm_emissive").slots[3], "self_illum");
        assert_eq!(template("ocean_static").slots, &["ripple", "env", "base", "fresnel"]);
        assert_eq!(template("roadsign_glass_newmombasa").slots, &["env", "mask", "self_illum", "base", ""]);
        assert!(template("particle_alpha_test").alpha_tested);
        assert_eq!(template("scope").slots[3], "base");
        assert_eq!(template("plasma_mask_offset").transparent, 4);
        for name in all_36 {
            assert!(!template(name).approximated, "template {name} should no longer be approximated");
        }
        assert!(!template("prt_simple").approximated);
        assert!(!template("tex_env_3_channel_illum").approximated);
        assert!(!template("ocean_static").approximated);
        assert!(!template("particle_plasma").approximated);
    }

    #[test]
    fn self_illum_map_scale_respects_explicit_tiling() {
        let mut vc = vec![[1.0f32, 1.0, 0.0, 0.0]; 10];
        vc[1] = [0.5, 0.5, 0.0, 0.0];
        vc[5] = [4.0, 4.0, 0.0, 0.0];
        vc[7] = [6.0, 6.0, 0.0, 0.0];
        // Templates without explicit `"self_illum"` tiling share `base_scale` -> ratio 1.0.
        assert_eq!(self_illum_map_scale(&template("tex_bump_illum"), &vc, [4.0, 4.0]), 1.0);
        assert_eq!(self_illum_map_scale(&template("tex_bump_env_illum"), &vc, [2.0, 2.0]), 1.0);
        // Templates with explicit `"self_illum"` tiling divide by `base_scale[0]`.
        assert_eq!(self_illum_map_scale(&template("tex_env_3_channel_illum"), &vc, [2.0, 2.0]), 3.0);
        assert_eq!(self_illum_map_scale(&template("prt_simple_lm_emissive"), &vc, [2.0, 2.0]), 2.0);
        assert_eq!(self_illum_map_scale(&template("tex_illum"), &vc, [2.0, 2.0]), 0.25);
        // Non-finite / non-positive inputs safely fall back to 1.0.
        vc[7] = [f32::NAN, 1.0, 0.0, 0.0];
        assert_eq!(self_illum_map_scale(&template("tex_env_3_channel_illum"), &vc, [2.0, 2.0]), 0.5);
        assert_eq!(self_illum_map_scale(&template("tex_env_3_channel_illum"), &vc, [f32::INFINITY, 1.0]), 1.0);
    }

    #[test]
    fn gltf_skin_and_animations_round_trip() {
        // Verify halo_to_gltf_quat: +90 deg around Halo +Z maps to +90 deg around glTF +Y.
        let s = std::f32::consts::FRAC_1_SQRT_2;
        let qg = halo_to_gltf_quat([0.0, 0.0, s, s]);
        assert!((qg[0]).abs() < 1e-6 && (qg[1] - s).abs() < 1e-6 && qg[2].abs() < 1e-6 && (qg[3] - s).abs() < 1e-6);

        // Verify skin weight normalization sums to 255 and clamps indices.
        let (nj, nw) = normalize_skin([0, 99, 1, 0], [100, 100, 0, 0], 3);
        assert_eq!(nj, [0, 2, 0, 0]);
        assert_eq!(nw.iter().map(|&w| w as u32).sum::<u32>(), 255);
        assert_eq!(normalize_skin([1, 2, 3, 4], [0, 0, 0, 0], 3), ([1, 0, 0, 0], [255, 0, 0, 0]));

        // Write a tiny 2-joint skinned & animated glTF to temp dir and validate IBM + JSON schema.
        let dir = std::env::temp_dir().join("mjolnir_test_gltf_skin");
        let _ = std::fs::create_dir_all(&dir);
        let joints = vec![
            GltfJoint { name: "root".into(), parent: -1, t: [1.0, 0.0, 0.0], r: [0.0, 0.0, s, s] },
            GltfJoint { name: "arm".into(), parent: 0, t: [2.0, 0.0, 0.0], r: [0.0, 0.0, 0.0, 1.0] },
        ];
        let mut p = Prim::default();
        for (pos, j) in [([0.0, 0.0, 0.0], 0u8), ([1.0, 0.0, 0.0], 1), ([0.0, 1.0, 0.0], 1)] {
            p.positions.push(pos);
            p.normals.push([0.0, 1.0, 0.0]);
            p.tangents.push([1.0, 0.0, 0.0, 1.0]);
            p.uv0.push([0.0, 0.0]);
            p.uv1.push([0.0, 0.0]);
            p.incident.push([0.0, 1.0, 0.0]);
            p.node.push([j as f32]);
            p.joints.push([j, 0, 0, 0]);
            p.weights.push([255, 0, 0, 0]);
        }
        p.indices = vec![0, 1, 2];
        let clip = GltfClip {
            name: "device:position".into(),
            fps: 30.0,
            frames: vec![
                vec![
                    crate::h2::door::NodePose::new([1.0, 0.0, 0.0], [0.0, 0.0, s, s]),
                    crate::h2::door::NodePose::new([2.0, 0.0, 0.0], [0.0, 0.0, 0.0, 1.0]),
                ],
                vec![
                    crate::h2::door::NodePose::new([1.0, 0.0, 0.0], [0.0, 0.0, s, s]),
                    crate::h2::door::NodePose { t: [3.0, 0.0, 0.0], r: [0.0, 0.0, s, s], s: 1.5 },
                ],
            ],
        };
        let mut g = Gltf::default();
        let m = g.material("mat0", None, "OPAQUE", false, json!({}));
        let prim = g.primitive(&p, m);
        g.write_skinned(&dir, "unit_skin", vec![prim], &joints, 1.0, &[clip]).unwrap();

        let doc: Value = serde_json::from_str(&std::fs::read_to_string(dir.join("unit_skin.gltf")).unwrap()).unwrap();
        let bin = std::fs::read(dir.join("unit_skin.bin")).unwrap();
        assert_eq!(doc["nodes"].as_array().unwrap().len(), 3);
        assert_eq!(doc["nodes"][0]["children"], json!([1]));
        assert_eq!(doc["nodes"][2]["mesh"], json!(0));
        assert_eq!(doc["nodes"][2]["skin"], json!(0));
        assert_eq!(doc["skins"][0]["joints"], json!([0, 1]));
        assert!(doc["meshes"][0]["primitives"][0]["attributes"]["JOINTS_0"].is_u64());
        assert!(doc["meshes"][0]["primitives"][0]["attributes"]["WEIGHTS_0"].is_u64());
        assert_eq!(doc["animations"].as_array().unwrap().len(), 1);
        assert_eq!(doc["animations"][0]["channels"].as_array().unwrap().len(), 3);

        let ibm_idx = doc["skins"][0]["inverseBindMatrices"].as_u64().unwrap() as usize;
        let bv_idx = doc["accessors"][ibm_idx]["bufferView"].as_u64().unwrap() as usize;
        assert!(doc["bufferViews"][bv_idx].get("target").is_none());
        let off = doc["bufferViews"][bv_idx]["byteOffset"].as_u64().unwrap() as usize + 64;
        let m1: Vec<f32> = (0..16).map(|k| f32::from_le_bytes(bin[off + k * 4..off + k * 4 + 4].try_into().unwrap())).collect();
        let wx = 1.0 * WU_TO_M;
        let wy = 0.0f32;
        let wz = -2.0 * WU_TO_M;
        let lx = m1[0] * wx + m1[4] * wy + m1[8] * wz + m1[12];
        let ly = m1[1] * wx + m1[5] * wy + m1[9] * wz + m1[13];
        let lz = m1[2] * wx + m1[6] * wy + m1[10] * wz + m1[14];
        assert!(lx.abs() < 1e-4 && ly.abs() < 1e-4 && lz.abs() < 1e-4, "IBM*world=({lx},{ly},{lz})");
        // Tiny weight lane that quantizes to 0 must zero its joint index too.
        let (tj, tw) = normalize_skin([3, 1, 2, 0], [1, 255, 255, 255], 4);
        assert_eq!(tw[0], 0);
        assert_eq!(tj[0], 0, "zero-weight lane must carry joint index 0");
        assert_eq!(tw.iter().map(|&w| w as u32).sum::<u32>(), 255);

        // Cyclic parent table is broken into an acyclic forest, and unskinned meshes omit orphan IBM accessors.
        let cyclic_joints = vec![
            GltfJoint { name: "a".into(), parent: 1, t: [f32::NAN, 0.0, 0.0], r: [0.0, 0.0, 0.0, 1.0] },
            GltfJoint { name: "b".into(), parent: 0, t: [1.0, 0.0, 0.0], r: [0.0, 0.0, 0.0, 1.0] },
        ];
        let mut p_unskinned = p;
        p_unskinned.joints.clear();
        p_unskinned.weights.clear();
        let mut g2 = Gltf::default();
        let m2 = g2.material("mat0", None, "OPAQUE", false, json!({}));
        let prim2 = g2.primitive(&p_unskinned, m2);
        g2.write_skinned(&dir, "unit_cyclic", vec![prim2], &cyclic_joints, f32::NAN, &[]).unwrap();
        let doc2: Value = serde_json::from_str(&std::fs::read_to_string(dir.join("unit_cyclic.gltf")).unwrap()).unwrap();
        assert!(doc2.get("skins").is_none());
        assert!(doc2["nodes"][2].get("skin").is_none());
        assert!(doc2["nodes"][0].get("children").is_none() || doc2["nodes"][1].get("children").is_none(), "cycle must be broken");
        assert_eq!(doc2["accessors"].as_array().unwrap().len(), 8, "no orphan IBM accessor when unskinned");

        // Rigid-only section (empty vertex weight & vertex_nodes streams, only section.node_map = [1])
        // must still emit JOINTS_0 = [1,0,0,0], WEIGHTS_0 = [255,0,0,0], skins, and inverseBindMatrices.
        let mut rigid_sec = geometry::Section {
            vertices: vec![
                geometry::Vertex { position: [0.0, 0.0, 0.0], normal: [0.0, 0.0, 1.0], tangent: [1.0, 0.0, 0.0], binormal: [0.0, 1.0, 0.0], ..Default::default() },
                geometry::Vertex { position: [1.0, 0.0, 0.0], normal: [0.0, 0.0, 1.0], tangent: [1.0, 0.0, 0.0], binormal: [0.0, 1.0, 0.0], ..Default::default() },
                geometry::Vertex { position: [0.0, 1.0, 0.0], normal: [0.0, 0.0, 1.0], tangent: [1.0, 0.0, 0.0], binormal: [0.0, 1.0, 0.0], ..Default::default() },
            ],
            parts: vec![geometry::Part { kind: 2, flags: 8, material: 0, first: 0, count: 3 }],
            indices: vec![0, 1, 2],
            node_map: vec![1],
            ..Default::default()
        };
        assert!(rigid_sec.skin.is_empty() && rigid_sec.vertex_nodes.is_empty());
        let mut rigid_prim = Prim::default();
        rigid_prim.add(&rigid_sec, &rigid_sec.parts[0], Frame::IDENTITY, [1.0, 1.0], Some([0.0, 0.0]), None, joints.len());
        assert_eq!(rigid_prim.joints, vec![[1, 0, 0, 0]; 3]);
        assert_eq!(rigid_prim.weights, vec![[255, 0, 0, 0]; 3]);
        rigid_sec.node_map.clear();
        let mut g3 = Gltf::default();
        let m3 = g3.material("mat0", None, "OPAQUE", false, json!({}));
        let prim3 = g3.primitive(&rigid_prim, m3);
        g3.write_skinned(&dir, "unit_rigid_only", vec![prim3], &joints, 1.0, &[]).unwrap();
        let doc3: Value = serde_json::from_str(&std::fs::read_to_string(dir.join("unit_rigid_only.gltf")).unwrap()).unwrap();
        assert_eq!(doc3["skins"][0]["joints"], json!([0, 1]));
        assert!(doc3["skins"][0]["inverseBindMatrices"].is_u64());
        assert!(doc3["meshes"][0]["primitives"][0]["attributes"]["JOINTS_0"].is_u64());
        assert!(doc3["meshes"][0]["primitives"][0]["attributes"]["WEIGHTS_0"].is_u64());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn roadsign_template_slot_order_puts_self_illum_before_base() {
        let tpl = template("roadsign_glass_newmombasa");
        assert_eq!(tpl.slots, ["env", "mask", "self_illum", "base", ""]);
        assert!(tpl.alpha_tested == false);
    }
}

// --- In-memory Halo 2 3D preview extraction for blam-viewport ----------------

#[derive(Debug, Clone)]
pub struct PreviewTexture {
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

#[derive(Debug, Clone)]
pub struct PreviewSubmesh {
    pub shader_name: String,
    pub texture_index: Option<usize>,
    pub base_color: [f32; 4],
    pub alpha_tested: bool,
    pub transparent: bool,
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub uvs: Vec<[f32; 2]>,
    pub indices: Vec<u32>,
}

#[derive(Debug, Clone)]
pub struct PreviewScene {
    pub name: String,
    pub textures: Vec<PreviewTexture>,
    pub submeshes: Vec<PreviewSubmesh>,
    pub spawns: Vec<[f32; 3]>,
}

struct PreviewShader {
    name: String,
    texture: Option<usize>,
    base_scale: [f32; 2],
    alpha_tested: bool,
    transparent: bool,
    drawn: bool,
}

struct PreviewCache<'c> {
    cache: &'c Cache,
    textures: Vec<PreviewTexture>,
    tex_map: BTreeMap<(usize, u32, u32), Option<usize>>,
    shaders: Vec<PreviewShader>,
    shader_map: BTreeMap<(usize, u32), usize>,
}

impl<'c> PreviewCache<'c> {
    fn new(cache: &'c Cache) -> Self {
        Self {
            cache,
            textures: Vec::new(),
            tex_map: BTreeMap::new(),
            shaders: Vec::new(),
            shader_map: BTreeMap::new(),
        }
    }

    fn decode_image(&self, tag: &Tag<'c>, submap: u32) -> Option<bitmap::Image> {
        let tex_path = self.cache.textures.as_ref()?;
        let infos = bitmap::infos(tag);
        let info = infos.get(submap as usize).or_else(|| infos.first())?;
        let raw = bitmap::read_entry(tex_path, info.offset, info.size).ok()?;
        let imgs = if info.kind == 2 {
            bitmap::decode_cube(info, &raw).ok()
        } else {
            bitmap::decode(info, &raw).ok()
        }?;
        imgs.into_iter().next()
    }

    fn decode_bitm(&mut self, tag: &Tag<'c>, submap: u32) -> Option<usize> {
        let key = (tag.file as *const CacheFile as usize, tag.entry.datum, submap);
        if let Some(hit) = self.tex_map.get(&key) {
            return *hit;
        }
        let top = self.decode_image(tag, submap)?;
        let idx = self.textures.len();
        self.textures.push(PreviewTexture {
            name: tag.name().to_string(),
            width: top.width,
            height: top.height,
            rgba: top.rgba,
        });
        self.tex_map.insert(key, Some(idx));
        Some(idx)
    }

    fn decode_bitm_cutout(
        &mut self,
        base: &Tag<'c>,
        submap: u32,
        alpha: &Tag<'c>,
        also: Option<&Tag<'c>>,
        combine: bool,
    ) -> Option<usize> {
        let key = (
            base.file as *const CacheFile as usize,
            base.entry.datum ^ alpha.entry.datum.rotate_left(13),
            submap,
        );
        if let Some(hit) = self.tex_map.get(&key) {
            return *hit;
        }
        let Some(base_img) = self.decode_image(base, submap) else {
            return None;
        };
        let mut mips = vec![base_img];
        if let Some(a_img) = self.decode_image(alpha, 0) {
            let b_img = also.and_then(|t| self.decode_image(t, 0));
            composite_cutout(&mut mips, &a_img, b_img.as_ref(), combine);
        }
        let top = mips.into_iter().next()?;
        let idx = self.textures.len();
        self.textures.push(PreviewTexture {
            name: base.name().to_string(),
            width: top.width,
            height: top.height,
            rgba: top.rgba,
        });
        self.tex_map.insert(key, Some(idx));
        Some(idx)
    }

    fn shader(&mut self, tag: Option<Tag<'c>>) -> usize {
        let key = tag
            .map(|t| (t.file as *const CacheFile as usize, t.entry.datum))
            .unwrap_or((0, u32::MAX));
        if let Some(&idx) = self.shader_map.get(&key) {
            return idx;
        }
        let sh = if let Some(sh_tag) = tag {
            let root = sh_tag.root;
            let tpl_name = root
                .tagref(0x00)
                .map(|r| r.name().rsplit('\\').next().unwrap_or("").to_string())
                .unwrap_or_default();
            let tpl = template(&tpl_name);
            let mut base_tag: Option<(Tag<'c>, u32)> = None;
            let mut placeholder_base: Option<(Tag<'c>, u32)> = None;
            let mut role_tags: BTreeMap<&str, Tag<'c>> = BTreeMap::new();
            let mut constants: Vec<[f32; 4]> = Vec::new();
            if let Some(p) = root.block(0x20, 0x7C).get(0) {
                for (slot, b) in p.block(0x04, 0x0C).iter().enumerate() {
                    let Some(&role) = tpl.slots.get(slot) else { break };
                    if role.is_empty() {
                        continue;
                    }
                    let Some(t) = self.cache.tag(sh_tag.file, b.u32(0)) else {
                        continue;
                    };
                    if is_placeholder(t.name()) {
                        if role == "base" && tpl.alpha_tested && tpl.alpha_from != "base" && placeholder_base.is_none() {
                            placeholder_base = Some((t, b.u32(4)));
                        }
                        continue;
                    }
                    role_tags.entry(role).or_insert(t);
                    if role == "base" && base_tag.is_none() {
                        base_tag = Some((t, b.u32(4)));
                    }
                }
                constants = p
                    .block(0x14, 0x10)
                    .iter()
                    .map(|c| [c.f32(0), c.f32(4), c.f32(8), c.f32(12)])
                    .collect();
            }
            if base_tag.is_none() {
                if let Some(t) = root
                    .block(0x0C, 0x50)
                    .get(0)
                    .and_then(|rp| rp.tagref(0x00))
                    .and_then(|r| self.cache.follow(r))
                {
                    if !is_placeholder(t.name()) {
                        base_tag = Some((t, 0));
                    }
                }
            }
            if base_tag.is_none() {
                base_tag = placeholder_base;
            }
            let base_scale = tpl
                .tiling
                .iter()
                .find(|(n, _)| *n == "base")
                .and_then(|&(_, i)| constants.get(i))
                .map(|c| {
                    [
                        if c[0] == 0.0 { 1.0 } else { c[0] },
                        if c[1] == 0.0 { 1.0 } else { c[1] },
                    ]
                })
                .unwrap_or([1.0, 1.0]);
            let texture = match base_tag {
                Some((bt, sub)) if tpl.alpha_tested && tpl.alpha_from != "base" => {
                    let bump = if tpl.alpha_combined && tpl.alpha_from != "bump" {
                        role_tags.get("bump").copied()
                    } else {
                        None
                    };
                    let (alpha, also) = match role_tags.get(tpl.alpha_from).copied() {
                        Some(a) => (Some(a), bump),
                        None => (bump, None),
                    };
                    if let Some(a) = alpha {
                        self.decode_bitm_cutout(&bt, sub, &a, also.as_ref(), tpl.alpha_combined)
                    } else {
                        self.decode_bitm(&bt, sub)
                    }
                }
                Some((bt, sub)) => self.decode_bitm(&bt, sub),
                None => None,
            };
            PreviewShader {
                name: sh_tag.name().to_string(),
                texture,
                base_scale,
                alpha_tested: tpl.alpha_tested,
                transparent: tpl.transparent != 0,
                drawn: tpl_name != "water_edge_blend",
            }
        } else {
            PreviewShader {
                name: "missing_shader".into(),
                texture: None,
                base_scale: [1.0, 1.0],
                alpha_tested: false,
                transparent: false,
                drawn: true,
            }
        };
        let idx = self.shaders.len();
        self.shaders.push(sh);
        self.shader_map.insert(key, idx);
        idx
    }
}

fn append_section_to_buckets(
    buckets: &mut BTreeMap<usize, Prim>,
    materials: &[usize],
    shaders: &[PreviewShader],
    section: &Section,
    frame: Frame,
) {
    for part in section.parts.iter().filter(|p| p.is_drawn()) {
        let Some(&sh_idx) = materials.get(part.material.max(0) as usize) else {
            continue;
        };
        let sh = &shaders[sh_idx];
        if !sh.drawn {
            continue;
        }
        buckets
            .entry(sh_idx)
            .or_default()
            .add(section, part, frame, sh.base_scale, None, None, 0);
    }
}

fn finalize_preview(name: String, cache: PreviewCache<'_>, buckets: BTreeMap<usize, Prim>, spawns: Vec<[f32; 3]>) -> PreviewScene {
    let mut submeshes = Vec::with_capacity(buckets.len());
    for (sh_idx, prim) in buckets {
        if prim.indices.is_empty() {
            continue;
        }
        let sh = &cache.shaders[sh_idx];
        let positions: Vec<[f32; 3]> = prim
            .positions
            .into_iter()
            .map(|p| [p[0] / WU_TO_M, -p[2] / WU_TO_M, p[1] / WU_TO_M])
            .collect();
        let normals: Vec<[f32; 3]> = prim
            .normals
            .into_iter()
            .map(|n| [n[0], -n[2], n[1]])
            .collect();
        submeshes.push(PreviewSubmesh {
            shader_name: sh.name.clone(),
            texture_index: sh.texture,
            base_color: [1.0, 1.0, 1.0, 1.0],
            alpha_tested: sh.alpha_tested,
            transparent: sh.transparent,
            positions,
            normals,
            uvs: prim.uv0,
            indices: prim.indices,
        });
    }
    PreviewScene {
        name,
        textures: cache.textures,
        submeshes,
        spawns,
    }
}

/// Extract textured 3D render geometry for a Halo 2 structure BSP (`sbsp`) or the scenario's first BSP.
pub fn extract_bsp_preview(cache: &Cache, bsp_tag: Option<Tag<'_>>) -> Result<PreviewScene, Error> {
    let scnr = cache.scenario().ok();
    let sbsp = match bsp_tag {
        Some(t) => t,
        None => {
            let s = scnr
                .as_ref()
                .ok_or_else(|| Error::Format("the map has no scenario tag".into()))?;
            let bsps = s.root.block(0x210, 0x44);
            let first = bsps
                .get(0)
                .ok_or_else(|| Error::Format("the scenario has no structure BSP".into()))?;
            first
                .tagref(0x10)
                .and_then(|r| cache.follow(r))
                .ok_or_else(|| Error::Format("structure BSP 0 has no sbsp data".into()))?
        }
    };

    let mut pcache = PreviewCache::new(cache);
    let materials: Vec<usize> = sbsp
        .root
        .block(0xA4, 0x20)
        .iter()
        .map(|m| m.tagref(0x08).or_else(|| m.tagref(0x00)).and_then(|r| cache.follow(r)))
        .collect::<Vec<_>>()
        .into_iter()
        .map(|t| pcache.shader(t))
        .collect();

    let mut buckets: BTreeMap<usize, Prim> = BTreeMap::new();
    for c in sbsp.root.block(0x9C, 0xB0).iter() {
        if let Ok(section) = geometry::read(cache, sbsp.file, c.at(0x28), c.u16(0) as usize, section_compression(c)) {
            append_section_to_buckets(&mut buckets, &materials, &pcache.shaders, &section, Frame::IDENTITY);
        }
    }

    let defs: Vec<Option<Section>> = sbsp
        .root
        .block(0x138, 0xC8)
        .iter()
        .map(|d| geometry::read(cache, sbsp.file, d.at(0x28), d.u16(0) as usize, section_compression(d)).ok())
        .collect();
    for inst in sbsp.root.block(0x140, 0x58).iter() {
        let Some(Some(def)) = defs.get(inst.i16(0x34).max(0) as usize) else {
            continue;
        };
        let scale = if inst.f32(0) == 0.0 { 1.0 } else { inst.f32(0) };
        let frame = Frame {
            scale,
            axes: [inst.vec3(0x04), inst.vec3(0x10), inst.vec3(0x1C)],
            origin: inst.vec3(0x28),
        };
        append_section_to_buckets(&mut buckets, &materials, &pcache.shaders, def, frame);
    }

    let spawns: Vec<[f32; 3]> = scnr
        .map(|s| s.root.block(0x100, 0x34).iter().map(|e| e.vec3(0x00)).collect())
        .unwrap_or_default();

    Ok(finalize_preview(sbsp.name().to_string(), pcache, buckets, spawns))
}

/// Extract textured 3D render geometry for a Halo 2 render model (`mode`).
pub fn extract_model_preview(cache: &Cache, mode_tag: &Tag<'_>) -> Result<PreviewScene, Error> {
    let mut pcache = PreviewCache::new(cache);
    let root = mode_tag.root;
    let materials: Vec<usize> = root
        .block(0x60, 0x20)
        .iter()
        .map(|m| m.tagref(0x08).or_else(|| m.tagref(0x00)).and_then(|r| cache.follow(r)))
        .collect::<Vec<_>>()
        .into_iter()
        .map(|t| pcache.shader(t))
        .collect();
    let sections = root.block(0x24, 0x5C);
    let mut wanted = Vec::new();
    for region in root.block(0x1C, 0x10).iter() {
        let Some(perm) = region.block(0x08, 0x10).get(0) else {
            continue;
        };
        if let Some(s) = (0..6).rev().map(|k| perm.i16(0x04 + 2 * k)).find(|&s| s >= 0) {
            if !wanted.contains(&s) {
                wanted.push(s);
            }
        }
    }
    let mut buckets: BTreeMap<usize, Prim> = BTreeMap::new();
    for s in wanted {
        let Some(sec) = sections.get(s as usize) else {
            continue;
        };
        let bounds = sec.block(0x1C, 0x38).get(0).or_else(|| root.block(0x14, 0x38).get(0));
        let compression = Compression::from(sec.u16(0x1A), bounds);
        if let Ok(section) = geometry::read(cache, mode_tag.file, sec.at(0x38), sec.u16(0x04) as usize, compression) {
            append_section_to_buckets(&mut buckets, &materials, &pcache.shaders, &section, Frame::IDENTITY);
        }
    }
    Ok(finalize_preview(mode_tag.name().to_string(), pcache, buckets, Vec::new()))
}
