//! Halo 3 render methods as the CE shader classes a staging describes
//! (`materials.json`, the vocabulary `crate::h2::render` writes and
//! tools/level/ce_material_spec.py reads).
//!
//! What decides the class is the tag, never the map:
//!
//! - the compiled shader's blend mode (postprocess +0x68): opaque surfaces
//!   are `shad`, every other mode a `schi` (chicago) on the matching CE
//!   framebuffer blend, or `sgla` when the material model is glass;
//! - the group: `rmtr` terrain blends its four materials on the terrain
//!   master, `rmw` water is `swat`, `rmhg` halograms and `rmcs`
//!   waterfalls are chicagos, `rmd` decals are chicagos with the decal flag,
//!   `rmfl` foliage is an alpha-tested two-sided `shad`;
//! - the options: alpha test (on its own map, baked into the base where the
//!   two differ), self-illumination, specular mask and environment mapping;
//! - the animated parameters: a texture transform's translation that time
//!   drives as a slide becomes CE's `base_scroll` / chicago map animation.
//!
//! See docs/h3_map_conversion.md, "Shaders".

use serde_json::{json, Value};

use super::bitmap::{Shader, ShaderTexture};
use crate::h2::bitmap::Image;

/// What the conversion needs from the stager: textures written into the
/// staging's `textures/` folder, by PNG name. Every method returns `None`
/// when the bitmap could not be decoded.
pub trait Stager {
    /// The texture as stored (its first layer).
    fn texture(&mut self, t: &ShaderTexture) -> Option<String>;
    /// A copy of the texture changed by `f`, named by `suffix` (the same
    /// suffix on the same bitmap is the same file).
    fn mapped(&mut self, t: &ShaderTexture, suffix: &str, f: &mut dyn FnMut(&mut Image)) -> Option<String>;
    /// The texture's pixels.
    fn pixels(&mut self, t: &ShaderTexture) -> Option<Image>;
    /// A cube map's six faces in D3D order, each colour scaled by `gain`.
    fn cube(&mut self, t: &ShaderTexture, gain: [f32; 3]) -> Option<Vec<String>>;
    /// A cube map of the map's sky as seen from the level, each colour
    /// scaled by `gain`, in D3D face order; `None` without a sky light.
    fn sky_cube(&mut self, gain: [f32; 3]) -> Option<Vec<String>>;
    /// The level's own cubemaps as one cube, their radiance times `gain`
    /// (linear), in D3D face order, and the brightness it is drawn at (the
    /// faces are scaled down by it to keep their detail below white);
    /// `None` when the level has none.
    fn level_cube(&mut self, _gain: [f32; 3]) -> Option<(Vec<String>, f32)> {
        None
    }
    /// A small texture of one colour.
    fn solid(&mut self, rgba: [u8; 4]) -> Option<String>;
}

/// A render method as the staging describes it.
pub struct Converted {
    pub class: &'static str,
    pub alpha_mode: &'static str,
    pub double_sided: bool,
    pub base: Option<String>,
    /// The base map's tiling, which the stager bakes into UV0 (1 for the
    /// classes whose maps carry their own transforms).
    pub base_scale: [f32; 2],
    /// Whether the surface draws anything (an alpha test that cuts every
    /// texel does not).
    pub drawn: bool,
    pub summary: Value,
    pub notes: Vec<String>,
}

/// A slide: (period in seconds, repeats per period, phase in seconds), as
/// CE's animation function 6 takes it.
pub type Slide = (f32, f32, f32);

fn real(f: &[u8], at: usize) -> Option<f32> {
    f.get(at..at + 4).map(|b| f32::from_le_bytes(b.try_into().unwrap()))
}

/// A function's motion over time as a slide, or `None` when it does not
/// slide (or its layout was not measured).
///
/// Function data: byte 0 the type, byte 1 flags, the output range's lower
/// and upper values at +4 and +8 (output = lower + (upper - lower) f), the
/// compact data's size at +0x1C. The input is time / period, wrapped.
///
/// - Identity (0): f = x, a slide of (upper - lower) repeats a period.
/// - Periodic (3): from +0x20, the wave (u8), frequency, phase and the
///   wave's own lower and upper values (f32 at +0x24, +0x28, +0x2C, +0x30);
///   f = lower' + (upper' - lower') wave(frequency x + phase). Waves 6 and 7
///   (slide, slide with a variable period) are a slide. A ranged function
///   (flag bit 0, compact size 0x28) has a second wave block, which a range
///   input mixes in; without one (an animation with no input or range,
///   the only kind read here) the first block is the function.
///
/// Transition (2), multi-part (8) and exponent (9) curves are not read.
pub fn slide(period: f32, f: &[u8]) -> Option<Slide> {
    if !(period > 0.0) {
        return None;
    }
    let span = real(f, 8)? - real(f, 4)?;
    let (period, repeats, phase) = match *f.first()? {
        0 => (period, span, 0.0),
        3 => {
            let block = f.get(0x20..0x34)?;
            if !matches!(block[0], 6 | 7) {
                return None;
            }
            let (freq, phase, lower, upper) = (real(f, 0x24)?, real(f, 0x28)?, real(f, 0x2C)?, real(f, 0x30)?);
            if !(freq > 0.0) || !(0.0..=1.0).contains(&lower) || !(0.0..=1.0).contains(&upper) {
                return None;
            }
            (period / freq, span * (upper - lower), phase * period / freq)
        }
        _ => return None,
    };
    (repeats != 0.0 && repeats.is_finite() && period.is_finite()).then_some((period, repeats, phase))
}

/// A texture's scroll in u and v: the animated translations of its
/// transform (kinds 5 and 6, routed to the constant that shares the
/// texture's name) that time drives.
pub fn scroll(sh: &Shader, texture: &str) -> [Option<Slide>; 2] {
    let mut out = [None, None];
    for a in sh.animations.iter().filter(|a| a.constant == texture && !a.driven) {
        match a.kind {
            5 => out[0] = out[0].or(slide(a.period, &a.function)),
            6 => out[1] = out[1].or(slide(a.period, &a.function)),
            _ => {}
        }
    }
    out
}

/// A texture parameter that is set: a bitmap in the map that is not one of
/// the engine's stand-ins (flat grey, a flat normal), which stand for a
/// parameter left unset.
fn set<'a>(sh: &'a Shader, name: &str) -> Option<&'a ShaderTexture> {
    sh.texture(name).filter(|t| t.bitmap_datum.is_some() && !t.bitmap.contains("default_bitmaps"))
}

/// A texture parameter with a bitmap in the map, stand-ins included: a
/// glow map left at the stand-in (50% grey) glows evenly in its colour,
/// often at a high intensity (a light panel's whole face).
fn present<'a>(sh: &'a Shader, name: &str) -> Option<&'a ShaderTexture> {
    sh.texture(name).filter(|t| t.bitmap_datum.is_some())
}

fn rgb(c: Option<[f32; 4]>) -> [f32; 3] {
    c.map(|c| [c[0], c[1], c[2]]).unwrap_or([1.0; 3])
}

fn scaled(c: [f32; 3], k: f32) -> [f32; 3] {
    c.map(|v| v * k)
}

fn is_white(c: [f32; 3]) -> bool {
    c.iter().all(|v| (v - 1.0).abs() < 0.01)
}

/// A linear colour (Halo 3 multiplies its colours in linear space) in the
/// display terms an sRGB texture's bytes are in.
fn display(c: [f32; 3]) -> [f32; 3] {
    c.map(|v| v.max(0.0).powf(1.0 / 2.2))
}

/// The brightest a colour baked into a texture copy is taken (CE's maps
/// are 8-bit): HDR intensities above this saturate.
const MAX_GAIN: f32 = 4.0;

/// The brightest an additive glow's gain is taken (a material parameter):
/// a guard against stray tag values, far above any light panel's.
const MAX_GLOW: f32 = 256.0;

/// Halo 3's gain on a detail map's product (2^2.2: a doubling in display
/// terms, so a mid-grey detail leaves the map as it is).
const DETAIL_GAIN: f32 = 4.594_794;

/// Multiply `img` by `detail` tiled as the shader samples it: the map at
/// transform `xi`, the detail at `xd` (scale u, v, offset u, v), both over
/// the same texture coordinate. The result is drawn at the finer of the
/// two densities (at most 2048 on a side) so the detail keeps its texels.
fn multiply_tiled(img: &mut Image, detail: &Image, xi: [f32; 4], xd: [f32; 4]) {
    if detail.width == 0 || detail.height == 0 || img.width == 0 || img.height == 0 {
        return;
    }
    // Detail repeats per repeat of the map.
    let ratio = [xd[0] / xi[0], xd[1] / xi[1]];
    let size = |own: u32, d: u32, r: f32| ((d as f32 * r.abs()).ceil() as u32).max(own).min(2048);
    let (w, h) = (size(img.width, detail.width, ratio[0]), size(img.height, detail.height, ratio[1]));
    let bilinear = |im: &Image, u: f32, v: f32, k: usize| -> f32 {
        let (iw, ih) = (im.width as f32, im.height as f32);
        let (x, y) = (u.rem_euclid(1.0) * iw - 0.5, v.rem_euclid(1.0) * ih - 0.5);
        let (x0, y0) = (x.floor(), y.floor());
        let (fx, fy) = (x - x0, y - y0);
        let at = |xx: f32, yy: f32| {
            let xx = (xx as i64).rem_euclid(im.width as i64) as usize;
            let yy = (yy as i64).rem_euclid(im.height as i64) as usize;
            im.rgba[(yy * im.width as usize + xx) * 4 + k] as f32
        };
        let top = at(x0, y0) * (1.0 - fx) + at(x0 + 1.0, y0) * fx;
        let bottom = at(x0, y0 + 1.0) * (1.0 - fx) + at(x0 + 1.0, y0 + 1.0) * fx;
        top * (1.0 - fy) + bottom * fy
    };
    let mut out = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            let (u, v) = ((x as f32 + 0.5) / w as f32, (y as f32 + 0.5) / h as f32);
            // The texture coordinate at this texel of the map, then the
            // detail's position there.
            let (tu, tv) = ((u - xi[2]) / xi[0], (v - xi[3]) / xi[1]);
            let (du, dv) = (tu * xd[0] + xd[2], tv * xd[1] + xd[3]);
            for k in 0..4 {
                let m = bilinear(img, u, v, k);
                let d = if k < 3 { bilinear(detail, du, dv, k) / 255.0 } else { 1.0 };
                out.push((m * d).round().clamp(0.0, 255.0) as u8);
            }
        }
    }
    *img = Image { width: w, height: h, rgba: out };
}

fn tint_suffix(g: [f32; 3]) -> String {
    let q = g.map(|v| (v.clamp(0.0, MAX_GAIN) * 63.75).round() as u32);
    format!("__t{:03x}{:03x}{:03x}", q[0], q[1], q[2])
}

/// The texture with its colour multiplied by `gain` (a copy, unless the
/// gain is white).
fn tinted(st: &mut dyn Stager, t: &ShaderTexture, gain: [f32; 3]) -> Option<String> {
    if is_white(gain) {
        return st.texture(t);
    }
    let g = gain.map(|v| v.clamp(0.0, MAX_GAIN));
    st.mapped(t, &tint_suffix(g), &mut |img| {
        for p in img.rgba.chunks_exact_mut(4) {
            for k in 0..3 {
                p[k] = (p[k] as f32 * g[k]).round().min(255.0) as u8;
            }
        }
    })
}

/// A texture's transform, `[u scale, v scale, u offset, v offset]`.
fn xform(t: &ShaderTexture) -> [f32; 4] {
    let s = |v: f32| if v == 0.0 { 1.0 } else { v };
    [s(t.scale[0]), s(t.scale[1]), t.offset[0], t.offset[1]]
}

/// A map's v repeats over its u repeats, each relative to the base map's
/// (whose own transform the geometry's UVs already carry, per axis). A
/// detail scale is u alone, so a map tiled unevenly needs this too:
/// Guardian's tree bark is [8, 16] and its ivy [12, 24], and at u alone
/// both drew stretched to twice their height.
fn aspect(t: Option<&ShaderTexture>, base_scale: [f32; 2]) -> f32 {
    let Some(t) = t else { return 1.0 };
    let x = xform(t);
    let (u, v) = (x[0] / base_scale[0], x[1] / base_scale[1]);
    if u.abs() < 1e-6 { 1.0 } else { v / u }
}

/// A chicago map: its file, transform and scroll as CE's slide (function
/// 6), with its colour and alpha functions (CE's chain folds left: map i's
/// function combines the result so far with map i + 1). The transform holds
/// the translation at t = 0, which a phased slide also adds: the offset
/// gives that share back.
fn chicago_map(file: Option<String>, t: &ShaderTexture, sc: [Option<Slide>; 2], color: i64, alpha: i64) -> Value {
    let mut x = xform(t);
    let mut m = json!({"map": {"file": file}, "color_function": color, "alpha_function": alpha});
    for (k, (axis, motion)) in ["u", "v"].iter().zip(sc).enumerate() {
        if let Some((period, repeats, phase)) = motion {
            m[format!("{axis}_animation_function")] = json!(6);
            m[format!("{axis}_animation_period")] = json!(period);
            m[format!("{axis}_animation_phase")] = json!(phase);
            m[format!("{axis}_animation_scale")] = json!(repeats);
            x[2 + k] -= repeats * (phase / period).rem_euclid(1.0);
        }
    }
    m["map_u_scale"] = json!(x[0]);
    m["map_v_scale"] = json!(x[1]);
    m["map_u_offset"] = json!(x[2]);
    m["map_v_offset"] = json!(x[3]);
    m
}

/// CE's framebuffer blend for a compiled blend mode (0 opaque, 1 additive,
/// 2 multiply, 3 alpha blend, 4 double multiply, 5 premultiplied alpha):
/// CE's 0 alpha blend, 1 multiply, 2 double multiply, 3 add, 7 alpha-
/// multiply add.
fn ce_blend(mode: u32) -> i64 {
    match mode {
        1 => 3,
        2 => 1,
        4 => 2,
        5 => 7,
        _ => 0,
    }
}

/// The self-illumination colour: colour x intensity (`suffix` names a
/// terrain material's), bounded to what an 8-bit copy holds.
fn illum_gain(sh: &Shader, suffix: &str) -> [f32; 3] {
    let c = rgb(sh.constant(&format!("self_illum_color{suffix}")));
    let i = sh.constant(&format!("self_illum_intensity{suffix}")).map(|v| v[0]).unwrap_or(1.0);
    scaled(c, i).map(|v| v.clamp(0.0, MAX_GAIN))
}

/// An alpha-blended surface that the light falls on (a chain-link fence,
/// palm fronds, a sign): a lit material model and no self-illumination.
/// CE's chicago is unlit, which would draw it at full brightness; it is
/// drawn as an environment shader cut at half its base map's alpha instead.
/// Not when a map other than the base scrolls (a waterfall's colour running
/// down its mask): CE's environment shader scrolls only its base, and the
/// motion matters more than the light, so that stays a chicago.
fn lit_alpha_blend(sh: &Shader) -> bool {
    let other_scrolls = sh.textures.iter().any(|t| t.name != "base_map" && scroll(sh, &t.name).iter().any(Option::is_some));
    sh.blend_mode == 3
        && set(sh, "base_map").is_some()
        && !other_scrolls
        && !matches!(sh.option("material_model"), None | Some("none"))
        && matches!(sh.option("self_illumination"), None | Some("off"))
}

pub fn convert(sh: &Shader, st: &mut dyn Stager) -> Converted {
    convert_with_sky(sh, st, false)
}

/// Convert a Halo 3 render method, preserving smooth alpha blending on sky
/// models (`is_sky = true`). Sky models are never BSP-lightmapped — their
/// probe lighting is baked into `__sky_lit.png` by `sky_material` — so
/// `blend_mode == 3` sky cards (e.g. distant mist/mountain mattes) must stay
/// smooth `chicago` (`M_CE_TransparentAlphaTwoSided`) instead of being cut at
/// 0.5 alpha by `lit_alpha_blend`.
pub fn convert_with_sky(sh: &Shader, st: &mut dyn Stager, is_sky: bool) -> Converted {
    let mut out = match sh.group.as_str() {
        "rmtr" => terrain(sh, st),
        "rmw" => water(sh, st),
        "rmd" => decal(sh, st),
        "rmhg" | "rmcs" if sh.blend_mode != 0 => chicago(sh, st),
        _ if sh.blend_mode != 0 && sh.option("material_model") == Some("glass") => glass(sh, st),
        _ if !is_sky && lit_alpha_blend(sh) => surface(sh, st),
        _ if sh.blend_mode != 0 => chicago(sh, st),
        _ => surface(sh, st),
    };
    let s = &mut out.summary;
    s["tag_path"] = json!(sh.name);
    s["h3_group"] = json!(sh.group);
    s["h3_options"] = json!(sh.options.iter().map(|(c, o)| json!([c, o])).collect::<Vec<_>>());
    s["h3_blend_mode"] = json!(sh.blend_mode);
    // The atmosphere it is drawn through, when it does not take the
    // view's: its own setting (bit 1) or none (bit 0).
    if sh.method_flags & 2 != 0 {
        s["h3_atmosphere"] = json!({"setting": sh.atmosphere});
    } else if sh.method_flags & 1 != 0 {
        s["h3_atmosphere"] = json!({"off": true});
    }
    s["h2_material"] = json!(sh.material);
    // How much of the light a lit material model scatters diffusely (the
    // rest is its specular and reflection): what lights a sky surface's
    // base (crate::h3::stage, `sky_material`).
    if let Some(c) = sh.constant("diffuse_coefficient") {
        s["h3_diffuse_coefficient"] = json!(c[0]);
    }
    out
}

/// An opaque or alpha-tested surface (`rmsh`, `rmfl`, an opaque `rmcs`,
/// `rmhg`) as CE's environment shader.
fn surface(sh: &Shader, st: &mut dyn Stager) -> Converted {
    let mut notes = Vec::new();
    let option = |c: &str| sh.option(c).unwrap_or("");
    let albedo_tint = rgb(sh.constant("albedo_color"));
    // Halo 3 multiplies the albedo colour into the linear albedo (its 2^2.2
    // detail multiplier is the linear form of CE's doubling: 50% grey is
    // neutral in both, so the detail needs nothing). A copy of an sRGB
    // texture takes the colour in display terms: Guardian's metal floors'
    // 0.23 to 0.27 darken the base to about half, not a quarter.
    let base_gain = display(albedo_tint);
    // The base: the base map tinted by the albedo colour, or the colour
    // alone for a constant-colour albedo.
    let base_t = set(sh, "base_map");
    let base_scale = base_t.map(|t| [xform(t)[0], xform(t)[1]]).unwrap_or([1.0, 1.0]);
    let mut base = match base_t {
        Some(t) if option("albedo") != "constant_color" => tinted(st, t, base_gain),
        _ if option("albedo") == "constant_color" || base_t.is_none() => {
            let c = display(albedo_tint).map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8);
            (option("albedo") == "constant_color").then(|| st.solid([c[0], c[1], c[2], 255])).flatten()
        }
        _ => None,
    };
    let albedo_mode = option("albedo");
    let tested = sh.flags & 2 != 0 || !matches!(option("alpha_test"), "" | "none" | "off");
    let cut = sh.texture("alpha_test_map").filter(|t| tested && t.bitmap_datum.is_some());
    let mut alpha_mode = "OPAQUE";
    let mut drawn = true;
    // Pre-decode any separate `alpha_test_map` so it can be composed with
    // `three_detail_blend` or `change_color` in a single `st.mapped` pass
    // without overwriting baked RGB composites.
    let mut separate_cut: Option<(Image, [f32; 2], u32)> = None;
    if let Some(c) = cut {
        let on_base = base_t.is_some_and(|b| b.bitmap == c.bitmap && b.scale == c.scale);
        if on_base {
            alpha_mode = "MASK";
        } else if set(sh, "alpha_test_map").is_none() {
            let kept = st.pixels(c).map(|img| img.rgba.chunks_exact(4).filter(|p| p[3] >= 128).count() * 2 >= img.rgba.len() / 4);
            if kept == Some(false) {
                drawn = false;
            }
        } else {
            match (base_t, st.pixels(c)) {
                (Some(_), Some(cut_img)) => {
                    let ratio = [xform(c)[0] / base_scale[0], xform(c)[1] / base_scale[1]];
                    separate_cut = Some((cut_img, ratio, c.bitmap_datum.unwrap_or(0)));
                    alpha_mode = "MASK";
                }
                (None, _) => {
                    base = st.texture(c);
                    alpha_mode = "MASK";
                }
                _ => notes.push(format!("shader {}: alpha test map not decoded; drawn opaque", sh.name)),
            }
        }
    }
    // Exact DXBC `three_detail_blend` (`shaders\shader_templates\_5_1_0_0_0_0_0_0_0_0_0_0_0`):
    //   w1 = saturate(base.a * 2.0); d = lerp(detail_map, detail_map2, w1);
    //   w2 = saturate(base.a * 2.0 - 1.0); d = lerp(d, detail_map3, w2);
    //   albedo.rgb = base.rgb * d.rgb * 4.594790; albedo.a = d.a;
    // Composite directly into a copy of base when all three detail maps decode.
    let mut baked_three_detail = false;
    let mut baked_base_with_cut = false;
    if albedo_mode == "three_detail_blend" {
        if let (Some(bt), Some(d1t), Some(d2t), Some(d3t)) = (
            base_t,
            set(sh, "detail_map"),
            set(sh, "detail_map2"),
            set(sh, "detail_map3"),
        ) {
            if let (Some(d1), Some(d2), Some(d3)) = (st.pixels(d1t), st.pixels(d2t), st.pixels(d3t)) {
                let (xb, x1, x2, x3) = (xform(bt), xform(d1t), xform(d2t), xform(d3t));
                let cut_tag = separate_cut
                    .as_ref()
                    .map(|(_, _, d)| format!("_cut{:04x}", d & 0xFFFF))
                    .unwrap_or_default();
                let suffix = format!(
                    "__3db{:04x}{:04x}{:04x}{}{}",
                    d1t.bitmap_datum.unwrap_or(0) & 0xFFFF,
                    d2t.bitmap_datum.unwrap_or(0) & 0xFFFF,
                    d3t.bitmap_datum.unwrap_or(0) & 0xFFFF,
                    tint_suffix(albedo_tint),
                    cut_tag,
                );
                if let Some(comp) = st.mapped(bt, &suffix, &mut |img| {
                    bake_three_detail_blend(img, &d1, &d2, &d3, xb, x1, x2, x3, albedo_tint);
                    if let Some((ref cut_img, ratio, _)) = separate_cut {
                        bake_alpha_only(img, cut_img, ratio);
                    }
                }) {
                    base = Some(comp);
                    baked_three_detail = true;
                    baked_base_with_cut = separate_cut.is_some();
                }
            }
        }
    }
    // Exact DXBC `two_change_color` / `four_change_color`
    // (`shaders\shader_templates\_3_2_0_1_1_2_0_0_0_0_0_0_0` & `_4_1_0_1_1_0_0_0_0_1_0_0_0`):
    //   tint = prod_i lerp(1.0, change_color[i], cc_mask[i])
    let h3_change_color = build_change_color(sh, st, albedo_mode);
    let mut baked_change_color = false;
    if !baked_three_detail {
        if let (Some(bt), Some(mask_t)) = (base_t, set(sh, "change_color_map")) {
            if let Some(colors) = change_color_constants(sh, albedo_mode) {
                let non_white = colors.iter().any(|c| c.iter().any(|&v| (v - 1.0).abs() > 1e-3));
                if non_white {
                    if let Some(mask_img) = st.pixels(mask_t) {
                        let (xb, xm) = (xform(bt), xform(mask_t));
                        let cut_datum = separate_cut.as_ref().map(|(_, _, d)| *d).unwrap_or(0);
                        let suffix = format!(
                            "__cc{:016x}",
                            change_color_hash(mask_t.bitmap_datum.unwrap_or(0), &colors, albedo_tint, cut_datum)
                        );
                        if let Some(comp) = st.mapped(bt, &suffix, &mut |img| {
                            bake_change_color(img, &mask_img, xb, xm, &colors, albedo_tint);
                            if let Some((ref cut_img, ratio, _)) = separate_cut {
                                bake_alpha_only(img, cut_img, ratio);
                            }
                        }) {
                            base = Some(comp);
                            baked_base_with_cut = separate_cut.is_some();
                            baked_change_color = true;
                        }
                    }
                }
            }
        }
    }
    if let (Some(b), Some((cut_img, ratio, cut_datum))) = (base_t, separate_cut.as_ref()) {
        if !baked_base_with_cut {
            let suffix = format!("__cut{:04x}{}", cut_datum & 0xFFFF, tint_suffix(base_gain));
            let g = base_gain.map(|v| v.clamp(0.0, MAX_GAIN));
            base = st.mapped(b, &suffix, &mut |img| bake_alpha(img, cut_img, *ratio, g));
        }
    }
    if lit_alpha_blend(sh) && alpha_mode == "OPAQUE" {
        alpha_mode = "MASK";
        notes.push(format!("shader {}: lit and alpha blended; cut at half its base map's alpha", sh.name));
    }
    let rel = |t: Option<&ShaderTexture>| t.map(|t| xform(t)[0] / base_scale[0]).unwrap_or(1.0);
    let detail_t = set(sh, "detail_map");
    let detail2_t = set(sh, "detail_map2");
    let bump_t = set(sh, "bump_map");
    let is_detail_blend = albedo_mode == "detail_blend" && detail_t.is_some() && detail2_t.is_some();

    // Specular (CE's lightmap specular, masked by the base map's alpha):
    // only where the shader masks by the diffuse's alpha, the base has an
    // authored mask, and the tints are not black. CE's mask also takes the
    // bump's and primary detail's alpha, so those go in at alpha 1.
    let specular = specular(sh, base_t, alpha_mode, st);
    // Halo 3's lighting models (two_lobe_phong, cook_torrance family, and
    // single_lobe_phong), proven from compiled DXBC pixel shaders.
    let h3_lighting = h3_lighting(sh, alpha_mode, st);
    let opaque_alpha = |st: &mut dyn Stager, t: Option<&ShaderTexture>, keep: bool| -> Option<String> {
        let t = t?;
        if specular.is_some() && !keep {
            st.mapped(t, "__a255", &mut |img| img.rgba.chunks_exact_mut(4).for_each(|p| p[3] = 255))
        } else {
            st.texture(t)
        }
    };
    let bump = opaque_alpha(st, bump_t, false);
    // Exact DXBC detail mapping:
    // - `detail_blend`: lerp(detail_map, detail_map2, base.a) * base * 2^2.2 ->
    //   CE `shader_type = 1` blends `lerp(Secondary, Primary, Base.a)`, so
    //   `secondary = detail_map` (base.a == 0) and `primary = detail_map2` (base.a == 1)!
    // - `three_detail_blend` (when baked into `base`): no extra detail pass.
    // - `two_detail` / `default`: `primary = detail_map`, `micro = detail_map2`
    //   (two double-multiplies = 21.112095 = (2^2.2)^2, matching DXBC `_7_*`).
    let (shader_type, prim_t, sec_t, micro_t) = if baked_three_detail {
        (0u32, None, None, None)
    } else if is_detail_blend {
        (1u32, detail2_t, detail_t, None)
    } else {
        (0u32, detail_t, None, detail2_t)
    };
    let detail = opaque_alpha(st, prim_t, h3_lighting.is_some() || is_detail_blend);
    let secondary = opaque_alpha(st, sec_t, h3_lighting.is_some() || is_detail_blend);
    let micro = micro_t.and_then(|t| st.texture(t));
    let mut summary = json!({
        "shader_class": "shad",
        "shader_type": shader_type,
        "shader_flags": 0,
        "base_map": base,
        "base_map_has_alpha": alpha_mode == "MASK" || is_detail_blend,
        // The albedo colour (`albedo_color`), which the base carries baked
        // in; a constant-colour albedo is this colour alone.
        "albedo_color": albedo_tint,
        "detail": {
            "function": 0,
            "primary": detail, "primary_scale": rel(prim_t), "primary_aspect": aspect(prim_t, base_scale),
            "secondary": secondary, "secondary_scale": rel(sec_t), "secondary_aspect": aspect(sec_t, base_scale),
            "micro": micro, "micro_scale": rel(micro_t), "micro_aspect": aspect(micro_t, base_scale), "micro_function": 0,
        },
        "bump": {"map": bump, "scale": rel(bump_t)},
        "self_illum": {"map": Value::Null, "map_scale": 1.0, "on_color": [1.0, 1.0, 1.0], "channels": Value::Null},
        "specular": {"flags": 0, "brightness": 0.0},
    });
    if let Some(mut cc) = h3_change_color {
        if baked_change_color {
            cc["baked"] = json!(true);
        }
        summary["h3_change_color"] = cc;
    }
    if matches!(albedo_mode, "chameleon" | "chameleon_masked" | "chameleon_albedo_masked") {
        let c = |name: &str, def: [f32; 3]| sh.constant(name).map_or(def, |v| [v[0], v[1], v[2]]);
        let f = |name: &str, def: f32| sh.constant(name).map_or(def, |v| v[0]);
        summary["h3_chameleon"] = json!({
            "mode": albedo_mode,
            "color0": c("chameleon_color0", albedo_tint),
            "color1": c("chameleon_color1", [0.4, 0.7, 1.0]),
            "color2": c("chameleon_color2", [0.2, 0.4, 0.9]),
            "color3": c("chameleon_color3", [0.1, 0.2, 0.6]),
            "offset1": f("chameleon_color_offset1", 0.35),
            "offset2": f("chameleon_color_offset2", 0.7),
            "fresnel_power": f("chameleon_fresnel_power", 2.0),
        });
    }
    if option("material_model") == "organism" {
        let c = |name: &str, def: [f32; 3]| sh.constant(name).map_or(def, |v| [v[0], v[1], v[2]]);
        let coeff = sh
            .constant("subsurface_coefficient")
            .or_else(|| sh.constant("subsurface_coeff"))
            .map_or(0.35, |v| v[0]);
        summary["h3_organism"] = json!({
            "subsurface_tint": c("subsurface_tint", [0.85, 0.35, 0.25]),
            "subsurface_coeff": coeff,
            "ambient_tint": c("ambient_tint", [1.0, 0.9, 0.85]),
        });
    }
    // Exact DXBC opaque parallax (`simple` 1-step & `interpolated` 2-step, green
    // channel `.g`; `shaders\shader_templates\_0_2_0_1_1_2_0_0_1_0_0_0_0` &
    // `_0_1_1_1_1_2_0_0_2_0_0_0_0`). Vertex `UV0` already carries `base_scale`,
    // so normalize `height_map` xform relative to `base_scale`.
    let par_opt = option("parallax");
    if par_opt.starts_with("simple") || par_opt.starts_with("interpolated") {
        if let Some(h) = set(sh, "height_map") {
            if let Some(file) = st.texture(h) {
                let sc_h = scroll(sh, "height_map");
                let axis = |m: Option<Slide>| m.map(|(p, r, ph)| json!([p, r, ph]));
                let xh = xform(h);
                let rel_xform = [xh[0] / base_scale[0], xh[1] / base_scale[1], xh[2], xh[3]];
                summary["h3_parallax"] = json!({
                    "mode": if par_opt.starts_with("interpolated") { "interpolated" } else { "simple" },
                    "map": file, "xform": rel_xform,
                    "scale": sh.constant("height_scale").map_or(0.1, |c| c[0]),
                    "scroll": {"u": axis(sc_h[0]), "v": axis(sc_h[1])},
                });
            }
        }
    }
    if lit_alpha_blend(sh) {
        summary["h3_lit_alpha_blend"] = json!(true);
        summary["h3_lit_alpha_blend_hard_cut"] = json!({
            "cut_threshold": 0.5,
            "alpha_mode": alpha_mode,
        });
    }
    if option("soft_fade") == "on" {
        summary["h3_soft_fade"] = json!({
            "scale": sh.constant("soft_fade_scale").map_or(1.0, |c| c[0].max(0.01)),
        });
    }
    self_illum(sh, st, &mut summary, base_scale, &mut notes);
    if let Some((facing, glancing, brightness)) = specular {
        let flags = 4 | if extra_shiny(sh) { 2 } else { 0 };
        summary["specular"] = json!({"flags": flags, "brightness": brightness, "perpendicular_color": facing, "parallel_color": glancing});
    }
    if let Some(r) = reflection(sh, st) {
        summary["reflection"] = r;
    }
    if let Some(h) = h3_lighting {
        summary["h3_lighting"] = h;
    }
    let sc = scroll(sh, "base_map");
    if base_t.is_some() && (sc[0].is_some() || sc[1].is_some()) {
        let axis = |m: Option<Slide>| m.map(|(p, r, ph)| json!([p, r, ph]));
        summary["base_scroll"] = json!({"u": axis(sc[0]), "v": axis(sc[1])});
    }
    if let Some(scrolls) = collect_h3_scrolls(sh) {
        summary["h3_scrolls"] = scrolls;
    }
    let foliage = sh.group == "rmfl" || option("material_model") == "foliage";
    Converted {
        class: "shad",
        alpha_mode,
        double_sided: alpha_mode != "OPAQUE" || foliage,
        base,
        base_scale,
        drawn,
        summary,
        notes,
    }
}

/// Replace `img`'s alpha channel with `cut`'s alpha sampled nearest at `ratio`.
fn bake_alpha_only(img: &mut Image, cut: &Image, ratio: [f32; 2]) {
    if img.width == 0 || img.height == 0 || cut.width == 0 || cut.height == 0 {
        return;
    }
    let (w, h) = (img.width as usize, img.height as usize);
    let (cw, ch) = (cut.width as usize, cut.height as usize);
    for y in 0..h {
        for x in 0..w {
            let u = ((x as f32 + 0.5) / w as f32 * ratio[0]).rem_euclid(1.0);
            let v = ((y as f32 + 0.5) / h as f32 * ratio[1]).rem_euclid(1.0);
            let (cx, cy) = (((u * cw as f32) as usize).min(cw - 1), ((v * ch as f32) as usize).min(ch - 1));
            img.rgba[(y * w + x) * 4 + 3] = cut.rgba.get((cy * cw + cx) * 4 + 3).copied().unwrap_or(255);
        }
    }
}

/// `img`'s alpha replaced by `cut`'s, sampled nearest at `ratio` times
/// the base's coordinates, and its colour scaled by `gain`.
fn bake_alpha(img: &mut Image, cut: &Image, ratio: [f32; 2], gain: [f32; 3]) {
    if img.width == 0 || img.height == 0 || cut.width == 0 || cut.height == 0 {
        return;
    }
    let (w, h) = (img.width as usize, img.height as usize);
    let (cw, ch) = (cut.width as usize, cut.height as usize);
    for y in 0..h {
        for x in 0..w {
            let u = ((x as f32 + 0.5) / w as f32 * ratio[0]).rem_euclid(1.0);
            let v = ((y as f32 + 0.5) / h as f32 * ratio[1]).rem_euclid(1.0);
            let (cx, cy) = (((u * cw as f32) as usize).min(cw - 1), ((v * ch as f32) as usize).min(ch - 1));
            let p = &mut img.rgba[(y * w + x) * 4..(y * w + x) * 4 + 4];
            for k in 0..3 {
                p[k] = (p[k] as f32 * gain[k]).round().min(255.0) as u8;
            }
            p[3] = cut.rgba.get((cy * cw + cx) * 4 + 3).copied().unwrap_or(255);
        }
    }
}

/// The Phong power under which CE's lightmap specular takes its tight lobe
/// (extra shiny, power 32) rather than its broad one (power 8): halfway
/// between them, as a ratio.
const SHINY_POWER: f32 = 16.0;

/// Exact Halo 3 Cook-Torrance roughness-to-Phong-power conversion proven from
/// compiled DXBC pixel shaders (`shaders\shader_templates\_0_1_0_1_1_2_0_0_0_0_0_0_0`,
/// `log r, roughness; mul r, -2.1973; exp r; mul r, 0.27291`):
/// `power = 0.27291 * max(roughness, 0.05)^(-2.1973)`.
pub fn cook_torrance_phong_power(roughness: f32) -> f32 {
    if !(roughness > 0.0) || !roughness.is_finite() {
        return 0.0;
    }
    0.27291 * roughness.clamp(0.05, 1.0).powf(-2.1973)
}

/// Composite Halo 3's `three_detail_blend` albedo directly into `img` using the
/// exact DXBC piecewise-linear weights (`shaders\shader_templates\_5_1_0_0_0_0_0_0_0_0_0_0_0`):
/// `w1 = saturate(base.a * 2.0)`, `d = lerp(d1, d2, w1)` (in linear space),
/// `w2 = saturate(base.a * 2.0 - 1.0)`, `d = lerp(d, d3, w2)`,
/// `out.rgb = base.rgb * d.rgb * 4.594790 * albedo_tint`, `out.a = d.a`.
#[allow(clippy::too_many_arguments)]
fn bake_three_detail_blend(
    img: &mut Image,
    d1: &Image,
    d2: &Image,
    d3: &Image,
    xb: [f32; 4],
    x1: [f32; 4],
    x2: [f32; 4],
    x3: [f32; 4],
    albedo_tint: [f32; 3],
) {
    if img.width == 0
        || img.height == 0
        || d1.width == 0
        || d1.height == 0
        || d2.width == 0
        || d2.height == 0
        || d3.width == 0
        || d3.height == 0
    {
        return;
    }
    let sample = |im: &Image, u: f32, v: f32| -> [f32; 4] {
        let (iw, ih) = (im.width as f32, im.height as f32);
        let x = ((u.rem_euclid(1.0) * iw) as usize).min(im.width as usize - 1);
        let y = ((v.rem_euclid(1.0) * ih) as usize).min(im.height as usize - 1);
        let p = &im.rgba[(y * im.width as usize + x) * 4..(y * im.width as usize + x) * 4 + 4];
        [
            (p[0] as f32 / 255.0).powf(2.2),
            (p[1] as f32 / 255.0).powf(2.2),
            (p[2] as f32 / 255.0).powf(2.2),
            p[3] as f32 / 255.0,
        ]
    };
    let (w, h) = (img.width as usize, img.height as usize);
    for y in 0..h {
        for x in 0..w {
            let (u, v) = ((x as f32 + 0.5) / w as f32, (y as f32 + 0.5) / h as f32);
            let (tu, tv) = ((u - xb[2]) / xb[0], (v - xb[3]) / xb[1]);
            let c1 = sample(d1, tu * x1[0] + x1[2], tv * x1[1] + x1[3]);
            let c2 = sample(d2, tu * x2[0] + x2[2], tv * x2[1] + x2[3]);
            let c3 = sample(d3, tu * x3[0] + x3[2], tv * x3[1] + x3[3]);
            let p = &mut img.rgba[(y * w + x) * 4..(y * w + x) * 4 + 4];
            let ba = p[3] as f32 / 255.0;
            let w1 = (ba * 2.0).clamp(0.0, 1.0);
            let w2 = (ba * 2.0 - 1.0).clamp(0.0, 1.0);
            for k in 0..3 {
                let d12 = c1[k] * (1.0 - w1) + c2[k] * w1;
                let d123 = d12 * (1.0 - w2) + c3[k] * w2;
                let base_lin = (p[k] as f32 / 255.0).powf(2.2);
                let lin = (base_lin * d123 * DETAIL_GAIN * albedo_tint[k].max(0.0)).clamp(0.0, 1.0);
                p[k] = (lin.powf(1.0 / 2.2) * 255.0).round().clamp(0.0, 255.0) as u8;
            }
            let a12 = c1[3] * (1.0 - w1) + c2[3] * w1;
            let a123 = a12 * (1.0 - w2) + c3[3] * w2;
            p[3] = (a123 * 255.0).round().clamp(0.0, 255.0) as u8;
        }
    }
}

/// FNV-1a 64-bit hash over all change-color bake inputs so distinct channel
/// colors, albedo tints, masks, or alpha cuts never collide in `st.mapped`.
fn change_color_hash(mask_datum: u32, colors: &[[f32; 3]], albedo_tint: [f32; 3], cut_datum: u32) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    let mut feed = |bytes: &[u8]| {
        for &b in bytes {
            h ^= b as u64;
            h = h.wrapping_mul(0x100000001b3);
        }
    };
    feed(&mask_datum.to_le_bytes());
    feed(&cut_datum.to_le_bytes());
    feed(&(colors.len() as u32).to_le_bytes());
    for c in colors {
        for v in c {
            feed(&((v * 1000.0).round() as i32).to_le_bytes());
        }
    }
    for v in albedo_tint {
        feed(&((v * 1000.0).round() as i32).to_le_bytes());
    }
    h
}

/// Collect all non-base UV scrolling tracks (`u`/`v` slide animations) on `sh`.
fn collect_h3_scrolls(sh: &Shader) -> Option<Value> {
    let mut scrolls = serde_json::Map::new();
    for tex in &sh.textures {
        if tex.name == "base_map" {
            continue;
        }
        let s_uv = scroll(sh, &tex.name);
        if s_uv[0].is_some() || s_uv[1].is_some() {
            let axis = |m: Option<Slide>| m.map(|(p, r, ph)| json!([p, r, ph]));
            scrolls.insert(tex.name.clone(), json!({"u": axis(s_uv[0]), "v": axis(s_uv[1])}));
        }
    }
    (!scrolls.is_empty()).then_some(Value::Object(scrolls))
}

fn change_color_constants(sh: &Shader, albedo_mode: &str) -> Option<Vec<[f32; 3]>> {
    let channels = match albedo_mode {
        "change_color" => 1,
        "two_change_color" => 2,
        "four_change_color" => 4,
        _ => return None,
    };
    let names = [
        "primary_change_color",
        "secondary_change_color",
        "tertiary_change_color",
        "quaternary_change_color",
    ];
    Some(
        names[..channels]
            .iter()
            .map(|n| sh.constant(n).map_or([1.0, 1.0, 1.0], |c| [c[0], c[1], c[2]]))
            .collect(),
    )
}

/// Composite Halo 3's exact DXBC multiplicative change-color tint
/// (`tint = prod_i lerp(1.0, change_color[i], cc_mask[i])`) into `img`
/// together with linear `albedo_tint` before clamping and sRGB encoding.
fn bake_change_color(
    img: &mut Image,
    mask: &Image,
    xb: [f32; 4],
    xm: [f32; 4],
    colors: &[[f32; 3]],
    albedo_tint: [f32; 3],
) {
    if img.width == 0 || img.height == 0 || mask.width == 0 || mask.height == 0 {
        return;
    }
    let (w, h) = (img.width as usize, img.height as usize);
    let (mw, mh) = (mask.width as usize, mask.height as usize);
    for y in 0..h {
        for x in 0..w {
            let (u, v) = ((x as f32 + 0.5) / w as f32, (y as f32 + 0.5) / h as f32);
            let (tu, tv) = ((u - xb[2]) / xb[0], (v - xb[3]) / xb[1]);
            let mu = (tu * xm[0] + xm[2]).rem_euclid(1.0);
            let mv = (tv * xm[1] + xm[3]).rem_euclid(1.0);
            let mx = ((mu * mw as f32) as usize).min(mw - 1);
            let my = ((mv * mh as f32) as usize).min(mh - 1);
            let mp = &mask.rgba[(my * mw + mx) * 4..(my * mw + mx) * 4 + 4];
            let mut tint = [1.0f32; 3];
            for (ch, col) in colors.iter().enumerate().take(4) {
                let w_ch = mp[ch] as f32 / 255.0;
                for k in 0..3 {
                    tint[k] *= (1.0 - w_ch) + col[k] * w_ch;
                }
            }
            let p = &mut img.rgba[(y * w + x) * 4..(y * w + x) * 4 + 4];
            for k in 0..3 {
                let lin = ((p[k] as f32 / 255.0).powf(2.2) * tint[k].max(0.0) * albedo_tint[k].max(0.0)).clamp(0.0, 1.0);
                p[k] = (lin.powf(1.0 / 2.2) * 255.0).round().clamp(0.0, 255.0) as u8;
            }
        }
    }
}

/// Binary-proven change-color metadata for `two_change_color`, `four_change_color`,
/// and `rmd:change_color` (`shaders\shader_templates\_3_*`, `_4_*`).
fn build_change_color(sh: &Shader, st: &mut dyn Stager, albedo_mode: &str) -> Option<Value> {
    let colors = change_color_constants(sh, albedo_mode)?;
    let channels = colors.len();
    let mask_t = set(sh, "change_color_map");
    let mask_file = mask_t.and_then(|t| st.texture(t));
    let param_names: [&str; 4] = [
        "H3ChangeColor0",
        "H3ChangeColor1",
        "H3ChangeColor2",
        "H3ChangeColor3",
    ];
    Some(json!({
        "mode": albedo_mode,
        "channels": channels,
        "dynamic": true,
        "mask_map": mask_file,
        "mask_xform": mask_t.map(xform),
        "colors": colors,
        "parameter_names": &param_names[..channels.min(4)],
    }))
}

/// Whether the shader's head-on specular lobe is nearer CE's tight one:
/// two-lobe Phong's `normal_specular_power`, or a Cook-Torrance / single-lobe
/// Phong roughness converted via Halo 3's exact DXBC formula
/// `0.27291 * roughness^(-2.1973)`.
fn extra_shiny(sh: &Shader) -> bool {
    let power = match sh.constant("normal_specular_power") {
        Some(p) => p[0],
        None => match sh.constant("roughness").map(|r| r[0]) {
            Some(r) if r > 0.0 => cook_torrance_phong_power(r),
            _ => return false,
        },
    };
    power >= SHINY_POWER
}

/// The lightmap specular's (facing, glancing) colours and brightness, or
/// `None`. Halo 3 weighs its specular by the light it reflects: the sun
/// and point lights (`analytical_specular_contribution`) and the lightmap's
/// own light (`area_specular_contribution`); CE's comes from the lightmap
/// alone, so the brightness is their sum (0.55 at the defaults most
/// shaders keep), at most 1.
fn specular(sh: &Shader, base: Option<&ShaderTexture>, alpha_mode: &str, st: &mut dyn Stager) -> Option<([f32; 3], [f32; 3], f32)> {
    if sh.option("specular_mask") != Some("specular_mask_from_diffuse") || alpha_mode == "MASK" {
        return None;
    }
    let k = sh.constant("specular_coefficient").map(|c| c[0]).unwrap_or(0.0);
    let part = |n: &str| sh.constant(n).map(|c| c[0].max(0.0)).unwrap_or(0.0);
    let brightness = (part("analytical_specular_contribution") + part("area_specular_contribution")).min(1.0);
    if !(k > 0.0) || !(brightness > 0.0) {
        return None;
    }
    let (facing, glancing) = match sh.option("material_model").unwrap_or("") {
        "two_lobe_phong" | "two_lobe_phong_tint_map" => (rgb(sh.constant("normal_specular_tint")), rgb(sh.constant("glancing_specular_tint"))),
        m if m.starts_with("cook_torrance") || m == "single_lobe_phong" => {
            let tint = rgb(sh.constant("specular_tint"));
            (tint, sh.constant("fresnel_color").map(|c| rgb(Some(c))).unwrap_or(tint))
        }
        _ => return None,
    };
    let (facing, glancing) = (scaled(facing, k), scaled(glancing, k));
    if facing.iter().chain(glancing.iter()).all(|&v| v <= 0.0) {
        return None;
    }
    // A base map with no authored mask (alpha above 0.97 everywhere, the
    // Halo 2 staging's test) would shine all over.
    let img = st.pixels(base?)?;
    let authored = img.rgba.chunks_exact(4).any(|p| p[3] < 248);
    authored.then_some((facing, glancing, brightness))
}

/// Halo 3's lighting terms for `two_lobe_phong`, the `cook_torrance*` family
/// (`cook_torrance`, `cook_torrance_pbr_maps`, `cook_torrance_custom_cube`,
/// `cook_torrance_rim_fresnel`), and `single_lobe_phong`, proven from compiled
/// MCC DXBC pixel shaders.
fn h3_lighting(sh: &Shader, alpha_mode: &str, st: &mut dyn Stager) -> Option<Value> {
    if !matches!(alpha_mode, "OPAQUE" | "MASK") {
        return None;
    }
    let model = sh.option("material_model")?;
    let is_two_lobe = model == "two_lobe_phong";
    let is_cook = matches!(
        model,
        "cook_torrance"
            | "cook_torrance_pbr_maps"
            | "cook_torrance_custom_cube"
            | "cook_torrance_rim_fresnel"
    );
    let is_single_phong = model == "single_lobe_phong";
    if !is_two_lobe && !is_cook && !is_single_phong {
        return None;
    }
    let no_mask = match sh.option("specular_mask").unwrap_or("no_specular_mask") {
        "no_specular_mask" => true,
        "specular_mask_from_diffuse" => false,
        _ => return None,
    };
    let one = |n: &str, d: f32| sh.constant(n).map_or(d, |c| c[0]);
    let tint = |n: &str| sh.constant(n).map_or([1.0; 3], |c| [c[0], c[1], c[2]]);
    let default_coef = if model == "cook_torrance_pbr_maps" { 1.0 } else { 0.0 };
    let coefficient = one("specular_coefficient", default_coef);
    if !(coefficient > 0.0) {
        return None;
    }
    if is_two_lobe {
        return Some(json!({
            "model": model,
            "normal_power": one("normal_specular_power", 10.0),
            "glancing_power": one("glancing_specular_power", 10.0),
            "normal_tint": tint("normal_specular_tint"),
            "glancing_tint": tint("glancing_specular_tint"),
            "fresnel_steepness": one("fresnel_curve_steepness", 5.0),
            "tint_blend": one("albedo_specular_tint_blend", 0.0),
            "anti_shadow": one("analytical_anti_shadow_control", 0.0),
            "analytical": one("analytical_specular_contribution", 0.5).max(0.0),
            "area": one("area_specular_contribution", 0.05).max(0.0),
            "coefficient": coefficient,
            "no_mask": no_mask,
        }));
    }
    // Exact DXBC Cook-Torrance / Single-Lobe Phong parameters:
    // - roughness clamped to >= 0.05 (`shaders\shader_templates\_0_1_0_1_1_2_0_0_0_0_0_0_0`)
    // - equivalent Phong power = 0.27291 * roughness^(-2.1973)
    // - F0 = lerp(fresnel_color, albedo, albedo_blend), grazing Fresnel -> 1.0 * specular_tint
    // - `cook_torrance_pbr_maps` (`shaders\shader_templates\_0_2_0_1_10_2_0_0_1_0_0_0_0` shader[1]):
    //   samples `material_texture.g` as roughness, `material_texture.r` as specular
    //   coefficient (`diffuse = 1 - r` when `use_material_texture`), and `spec_tint_map.rgb`.
    let mut roughness = one("roughness", 0.5).clamp(0.05, 1.0);
    let mut eff_coefficient = coefficient;
    let mut spec_tint = tint("specular_tint");
    let mat_tex = is_cook.then(|| set(sh, "material_texture")).flatten();
    let spec_tint_tex = is_cook.then(|| set(sh, "spec_tint_map")).flatten();
    let mat_staged = mat_tex.and_then(|mt| st.texture(mt).map(|f| (f, xform(mt))));
    let spec_tint_staged = spec_tint_tex.and_then(|st_map| st.texture(st_map).map(|f| (f, xform(st_map))));
    if model == "cook_torrance_pbr_maps" {
        if mat_staged.is_some() {
            // Keep the tag constant roughness/coefficient unmodified when the
            // per-pixel `material_texture` is bound (`ENVIRONMENT_CODE` &
            // `LUMEN_PBR_CODE` read `H3MaterialTex.g`/`.r` directly when `H3PbrMaps > 0.5`).
        } else if let Some(mt_img) = mat_tex.and_then(|t| st.pixels(t)) {
            let n = (mt_img.rgba.len() / 4).max(1) as f64;
            let mean_r: f64 = mt_img.rgba.iter().step_by(4).map(|&v| v as f64 / 255.0).sum::<f64>() / n;
            let mean_g: f64 = mt_img.rgba.iter().skip(1).step_by(4).map(|&v| v as f64 / 255.0).sum::<f64>() / n;
            roughness = (mean_g as f32).clamp(0.05, 1.0);
            if mean_r > 1e-4 {
                eff_coefficient = (eff_coefficient * mean_r as f32).clamp(0.01, 2.0);
            }
        }
        if spec_tint_staged.is_some() {
            spec_tint = [1.0, 1.0, 1.0];
        } else if let Some(st_img) = spec_tint_tex.and_then(|t| st.pixels(t)) {
            let n = (st_img.rgba.len() / 4).max(1) as f64;
            let mut mean = [0.0f64; 3];
            for p in st_img.rgba.chunks_exact(4) {
                for k in 0..3 {
                    mean[k] += (p[k] as f64 / 255.0).powf(2.2);
                }
            }
            spec_tint = [0, 1, 2].map(|k| (mean[k] / n) as f32);
        }
    }
    let power = cook_torrance_phong_power(roughness);
    let fresnel_col = sh.constant("fresnel_color").map_or([0.5, 0.5, 0.5], |c| [c[0], c[1], c[2]]);
    // For Cook-Torrance (`cook_torrance: true`), `normal_tint` carries raw
    // `fresnel_color` and `glancing_tint` carries `spec_tint` so the master
    // computes DXBC `lerp(lerp(fresnel_color, albL, tint_blend), 1.0, fr) * spec_tint`.
    let normal_tint = if is_cook { fresnel_col } else { spec_tint };
    let mut obj = json!({
        "model": model,
        "cook_torrance": is_cook,
        "roughness": roughness,
        "normal_power": power,
        "glancing_power": power,
        "normal_tint": normal_tint,
        "glancing_tint": spec_tint,
        "fresnel_color": fresnel_col,
        "fresnel_steepness": if is_cook { one("fresnel_power", 5.0) } else { 1.0 },
        "tint_blend": if is_cook { one("albedo_blend", 0.0).clamp(0.0, 1.0) } else { 0.0 },
        "anti_shadow": if is_cook { one("analytical_anti_shadow_control", 0.0) } else { 0.0 },
        "analytical": one("analytical_specular_contribution", 0.5).max(0.0),
        "area": one("area_specular_contribution", 0.05).max(0.0),
        "coefficient": eff_coefficient,
        "no_mask": no_mask,
        "pbr_maps": model == "cook_torrance_pbr_maps" && mat_staged.is_some(),
    });
    if is_cook {
        if let Some((f, xf)) = mat_staged {
            obj["material_texture"] = json!({"file": f, "xform": xf});
        }
        if let Some((f, xf)) = spec_tint_staged {
            obj["spec_tint_map"] = json!({"file": f, "xform": xf});
        }
    }
    if model == "cook_torrance_rim_fresnel" {
        obj["rim_fresnel"] = json!({
            "coefficient": one("rim_fresnel_coefficient", 0.0),
            "color": tint("rim_fresnel_color"),
            "power": one("rim_fresnel_power", 1.0),
            "albedo_blend": one("rim_fresnel_albedo_blend", 0.0),
        });
    }
    Some(obj)
}

/// Self-illumination into the summary's `self_illum`.
///
/// - `3_channel_self_illum`: the map's red, green and blue are three
///   colours (`channel_a`, `_b`, `_c`), as CE's three self-illumination
///   channels.
/// - Every other mode with a self-illumination map: the map times the
///   colour and intensity, added over the lit surface (`additive`, as the
///   Halo 2 staging's glow pass).
/// - `from_diffuse` and `self_illum_times_diffuse`: the base map is the
///   glow, times the colour.
fn self_illum(sh: &Shader, st: &mut dyn Stager, s: &mut Value, base_scale: [f32; 2], notes: &mut Vec<String>) {
    let mode = sh.option("self_illumination").unwrap_or("off");
    if matches!(mode, "off" | "none" | "") {
        return;
    }
    let map_t = match mode {
        "from_diffuse" | "self_illum_times_diffuse" => set(sh, "base_map").or_else(|| present(sh, "self_illum_map")),
        _ => present(sh, "self_illum_map"),
    };
    let Some(t) = map_t else {
        if mode != "plasma" && mode != "meter" {
            notes.push(format!("shader {}: self-illumination {mode} without a map; not converted", sh.name));
        }
        return;
    };
    // `illum_detail` multiplies the map by a detail map at its own tiling,
    // with Halo 3's 2^2.2 detail gain. CE's environment glow has one map,
    // so the product is baked into a copy of the map and the gain goes to
    // the colour. Without the detail the whole map glows: Guardian's
    // brace bevels drew a cyan bar where MCC's detail leaves them dark.
    //
    // A detail that time scrolls cannot be baked (Guardian's man cannon
    // chevrons and centre-circle lights run along their strips): it is
    // staged as its own map, placed on the glow map's coordinates as the
    // bake places it, and the master multiplies it in, sliding as CE's
    // environment base map does.
    let detail = (mode == "illum_detail").then(|| present(sh, "self_illum_detail_map")).flatten();
    let detail_scroll = scroll(sh, "self_illum_detail_map");
    let moving = detail
        .filter(|_| detail_scroll.iter().any(Option::is_some))
        .and_then(|d| st.texture(d).map(|f| (d, f)));
    let baked = if moving.is_some() { None } else { detail };
    let (file, detail_gain) = match baked.and_then(|d| st.pixels(d).map(|p| (d, p))) {
        Some((d, dp)) => {
            let (xi, xd) = (xform(t), xform(d));
            let suffix = format!("__illum_x_{}", crate::h2::stage::sanitize(d.bitmap.rsplit('\\').next().unwrap_or(&d.bitmap)));
            (st.mapped(t, &suffix, &mut |img| multiply_tiled(img, &dp, xi, xd)), DETAIL_GAIN)
        }
        None if moving.is_some() => (st.texture(t), DETAIL_GAIN),
        None => (st.texture(t), 1.0),
    };
    let moving_detail = moving.map(|(d, f)| {
        let (xi, xd) = (xform(t), xform(d));
        let axis = |m: Option<Slide>| m.map(|(p, r, ph)| json!([p, r, ph]));
        json!({"map": f, "xform": [xd[0] / xi[0], xd[1] / xi[1], xd[2], xd[3]],
               "scroll": {"u": axis(detail_scroll[0]), "v": axis(detail_scroll[1])}})
    });
    let Some(file) = file else { return };
    let map_scale = xform(t)[0] / base_scale[0];
    let intensity = sh.constant("self_illum_intensity").map(|v| v[0]).unwrap_or(1.0) * detail_gain;
    if mode == "3_channel_self_illum" {
        let ch = |n: &str| scaled(rgb(sh.constant(n)), intensity).map(|v| v.clamp(0.0, MAX_GAIN));
        s["self_illum"] = json!({"map": file, "map_scale": map_scale, "on_color": [1.0, 1.0, 1.0],
            "channels": [{"on": ch("channel_a")}, {"on": ch("channel_b")}, {"on": ch("channel_c")}]});
        return;
    }
    // The gain is a material parameter, not baked into a texture, so it
    // keeps Halo 3's own intensity (linear, the masters' HDR glow): capped
    // at MAX_GAIN, Guardian's ceiling lights drew grey where MCC's shine
    // and bloom.
    let gain = scaled(rgb(sh.constant("self_illum_color")), intensity).map(|v| v.clamp(0.0, MAX_GLOW));
    s["self_illum"] = json!({"map": file, "map_scale": map_scale, "on_color": [1.0, 1.0, 1.0], "additive": true,
        "channels": [{"on": gain, "off": gain, "function": 0, "period": 1.0, "phase": 0.0}]});
    if let Some(d) = moving_detail {
        s["self_illum"]["detail"] = d;
    }
}

/// A per-pixel environment map as CE's reflection: the cube along the
/// reflected eye vector, tinted by `env_tint_color` (its hue baked into a
/// copy of the cube, its luminance the brightness), masked as the specular
/// is.
///
/// `dynamic` environment mapping has no cube in the tag: the engine hands
/// the shader the level's baked cubemaps nearest it. It takes the level's
/// cubemaps averaged into one cube, or the map's sky as a cube where the
/// level has none (`Stager::sky_cube`), at the
/// shader's `environment_map_specular_contribution` (Sandbox's copper trim:
/// 5, tinted orange; without it the trim drew dull brown where MCC's
/// glows).
fn reflection(sh: &Shader, st: &mut dyn Stager) -> Option<Value> {
    let mode = sh.option("environment_mapping").or(sh.option("environment_map"));
    let custom_cube = sh.option("material_model") == Some("cook_torrance_custom_cube")
        && set(sh, "environment_map").is_some();
    if !matches!(mode, Some("per_pixel" | "dynamic")) && !custom_cube {
        return None;
    }
    let tint = rgb(sh.constant("env_tint_color"));
    let lum = 0.2126 * tint[0] + 0.7152 * tint[1] + 0.0722 * tint[2];
    if lum <= 1e-3 {
        return None;
    }
    let hue = tint.map(|v| v / lum);
    let peak = hue.iter().fold(1.0f32, |a, &b| a.max(b));
    let contribution = sh.constant("environment_map_specular_contribution").map_or(1.0, |c| c[0].max(0.0));
    // The level's cubes at their decoded radiance, times what the game
    // multiplies the reflection by: the tint, the contribution and the
    // specular coefficient, all linear, so the cube carries them.
    let coefficient = sh.constant("specular_coefficient").map_or(1.0, |c| c[0].max(0.0));
    let level = if mode == Some("dynamic") { st.level_cube(tint.map(|v| v * contribution * coefficient)) } else { None };
    let from_level = level.is_some();
    let (faces, brightness) = if let Some(level) = level {
        level
    } else if mode == Some("dynamic") {
        (st.sky_cube(hue.map(|v| v / peak))?, (lum * peak * contribution).min(1.0))
    } else {
        (st.cube(set(sh, "environment_map")?, hue.map(|v| v / peak))?, (lum * peak).min(1.0))
    };
    if brightness <= 1e-3 {
        return None;
    }
    // What the two-lobe Phong branch (`h3_lighting`) multiplies the drawn
    // cube by to get Halo 3's reflection before its light term: a level
    // cube carries the tint, contribution and coefficient over its
    // radiance, so only the masters' light weight comes off; a tag or sky
    // cube carries the tint alone.
    let h3_scale = if from_level { 1.0 / super::stage::LEVEL_CUBE_LIGHT } else { contribution * coefficient };
    // Type 0: the cube is looked up along the eye reflected about the bump
    // normal, as Halo 3's environment mapping does (about the surface's
    // own normal, a bumped wall reflected one even tone).
    Some(json!({"cube_map": faces, "type": 0, "perp_brightness": brightness, "para_brightness": brightness,
                "lightmap_brightness_scale": 0.0, "h3_cube_scale": h3_scale, "lit": from_level}))
}

/// `multilayer_additive` self-illumination (Guardian's weapon-holder
/// holograms) as one chicago map. Halo 3 averages `4 x layers_of_4` samples
/// of the map stepped along the view direction (weighted by
/// `depth_darken^k`), raises the average to `layer_contrast` and adds it in
/// the glow's colour and intensity. Head-on the samples coincide, which is
/// what is baked: `(k x map)^contrast x colour x intensity` per texel in
/// linear terms, with `k` the weights' sum over the sample count. The power
/// leaves the map's dim fill all but black and its outlines bright; drawn
/// as a plain glow at the 8-bit gain, the fill saturated into a solid icon.
/// The off-axis layers are the hologram master's (`holo`): this map is
/// what a runtime pack without it draws.
fn multilayer(sh: &Shader, st: &mut dyn Stager) -> Option<Value> {
    let t = present(sh, "self_illum_map")?;
    let one = |n: &str, d: f32| sh.constant(n).map_or(d, |v| v[0]);
    let contrast = one("layer_contrast", 1.0).max(0.0);
    let samples = (4.0 * one("layers_of_4", 1.0).round().max(1.0)) as i32;
    let darken = one("depth_darken", 1.0);
    let k = if (darken - 1.0).abs() < 1e-4 { 1.0 } else { (1.0 - darken.powi(samples)) / (samples as f32 * (1.0 - darken)) };
    let gain = scaled(rgb(sh.constant("self_illum_color")), one("self_illum_intensity", 1.0));
    let suffix = format!("__holo{}", tint_suffix([contrast, k, 0.0]).trim_start_matches("__t"));
    let suffix = format!("{suffix}{}", tint_suffix(gain.map(|v| v / 16.0)));
    let file = st.mapped(t, &suffix, &mut |img| {
        for p in img.rgba.chunks_exact_mut(4) {
            for c in 0..3 {
                let lin = (p[c] as f32 / 255.0).powf(2.2);
                let v = ((k * lin).powf(contrast) * gain[c]).min(1.0);
                p[c] = (v.powf(1.0 / 2.2) * 255.0).round() as u8;
            }
        }
    })?;
    Some(chicago_map(Some(file), t, scroll(sh, "self_illum_map"), 0, 0))
}

/// A transparent render method (every blend mode but opaque) as CE's
/// chicago: the albedo (base, times the detail map doubled) and the
/// self-illumination (its map in its colour, or a plasma's two noises and
/// mask) on CE's framebuffer blend, each map with its transform and scroll.
fn chicago(sh: &Shader, st: &mut dyn Stager) -> Converted {
    let mut notes = Vec::new();
    let blend = ce_blend(sh.blend_mode);
    let option = |c: &str| sh.option(c).unwrap_or("");
    let map = |st: &mut dyn Stager, name: &str, gain: [f32; 3], color: i64, alpha: i64| -> Option<Value> {
        let t = if name == "self_illum_map" { present(sh, name) } else { set(sh, name) }?;
        let file = tinted(st, t, gain)?;
        Some(chicago_map(Some(file), t, scroll(sh, name), color, alpha))
    };
    let albedo_tint = rgb(sh.constant("albedo_color"));
    let mode = option("self_illumination");
    let mut maps: Vec<Value> = Vec::new();
    let mut base = None;
    // Whether all it draws is its glow (the exposure treats a glow apart).
    let mut glows = mode == "plasma";
    let mut holo_detail_blend = false;
    let mut holo_overlay_mode: Option<&str> = None;
    if sh.group == "rmcs" && option("albedo") == "waterfall" {
        // A waterfall: its three layers added, times the base mask.
        for l in ["waterfall_layer0", "waterfall_layer1", "waterfall_layer2"] {
            maps.extend(map(st, l, [1.0; 3], 4, 4));
        }
        maps.extend(map(st, "waterfall_base_mask", [1.0; 3], 2, 2));
        if let Some(last) = maps.last_mut() {
            last["color_function"] = json!(0);
            last["alpha_function"] = json!(0);
        }
        if maps.len() > 1 {
            let n = maps.len();
            maps[n - 2]["color_function"] = json!(2);
            maps[n - 2]["alpha_function"] = json!(2);
        }
    } else if mode == "plasma" {
        // Noise A x noise B x the mask, in the medium colour.
        let tint = scaled(rgb(sh.constant("color_medium")), sh.constant("self_illum_intensity").map(|v| v[0]).unwrap_or(1.0));
        maps.extend(map(st, "noise_map_a", tint.map(|v| v.clamp(0.0, MAX_GAIN)), 2, 2));
        maps.extend(map(st, "noise_map_b", [1.0; 3], 2, 2));
        maps.extend(map(st, "alpha_mask_map", [1.0; 3], 0, 0));
        if let Some(last) = maps.last_mut() {
            last["color_function"] = json!(0);
            last["alpha_function"] = json!(0);
        }
    } else {
        let illum_name = match mode {
            "off" | "none" | "" | "from_diffuse" | "self_illum_times_diffuse" => None,
            _ => Some("self_illum_map"),
        };
        let gain = illum_gain(sh, "");
        let layered = mode == "multilayer_additive";
        // The albedo colour in display terms, as in surface(). A layered
        // glow draws its glow alone.
        // A halogram draws its glow alone: MCC's compiled pixel shader for
        // it samples only the self-illumination map (times its colour and
        // intensity and the edge fade), never the albedo, unless the glow
        // is itself made from the albedo. Added on top, the albedo drew
        // Guardian's light cones (albedo 0.51, 0.83, 1.0 under a glow of
        // 0.3) as solid pale blocks under every lamp.
        let glow_only = layered || (sh.group == "rmhg" && !matches!(mode, "from_diffuse" | "self_illum_times_diffuse"));
        glows = glow_only;
        let base_map = if glow_only { None } else { map(st, "base_map", display(albedo_tint), 0, 0) };
        let illum = if layered { multilayer(sh, st) } else { illum_name.and_then(|n| map(st, n, gain, 0, 0)) };
        let illum_detail = (mode == "illum_detail").then(|| map(st, "self_illum_detail_map", [1.0; 3], 0, 0)).flatten();
        let detail = map(st, "detail_map", [1.0; 3], 0, 0);
        match (illum, illum_detail) {
            (Some(mut i), Some(mut d)) => {
                // illum x illum detail + base (the detail is dropped: CE's
                // chain folds left).
                i["color_function"] = json!(2);
                i["alpha_function"] = json!(1);
                maps.push(i);
                d["alpha_function"] = json!(1);
                if base_map.is_some() {
                    d["color_function"] = json!(4);
                }
                maps.push(d);
                maps.extend(base_map);
            }
            (illum, _) => {
                // base x 2 detail x 2 second detail (Halo 3's 2^2.2 detail
                // gain is CE's double multiply in linear terms), plus the
                // glow.
                if let Some(b) = base_map {
                    maps.push(b);
                    let detail2 = map(st, "detail_map2", [1.0; 3], 0, 0);
                    for d in [detail, detail2].into_iter().flatten() {
                        let last = maps.last_mut().unwrap();
                        last["color_function"] = json!(3);
                        last["alpha_function"] = json!(2);
                        maps.push(d);
                    }
                    if illum.is_some() {
                        maps.last_mut().unwrap()["color_function"] = json!(4);
                    }
                }
                maps.extend(illum);
            }
        }
        if mode == "from_diffuse" || mode == "self_illum_times_diffuse" {
            // The base is the glow: its colour times the self-illumination.
            if let Some(m) = maps.first_mut() {
                if let Some(t) = set(sh, "base_map") {
                    let g = [albedo_tint[0] * gain[0], albedo_tint[1] * gain[1], albedo_tint[2] * gain[2]];
                    m["map"]["file"] = json!(tinted(st, t, g));
                }
            }
        }
        // Exact DXBC `rmhg` overlays (`additive`, `additive_detail`, `multiply`,
        // `multiply_and_additive_detail`) and `detail_blend` folded into the chicago chain.
        if sh.group == "rmhg" {
            if !layered && option("albedo") == "detail_blend" {
                let d1 = map(st, "detail_map", [1.0; 3], 0, 0);
                let d2 = map(st, "detail_map2", [1.0; 3], 0, 0);
                for d in [d1, d2].into_iter().flatten() {
                    if maps.len() < 4 {
                        if let Some(last) = maps.last_mut() {
                            last["color_function"] = json!(3);
                            last["alpha_function"] = json!(2);
                        }
                        maps.push(d);
                    }
                }
                holo_detail_blend = true;
            }
            let ov_mode = option("overlay");
            if matches!(
                ov_mode,
                "additive" | "additive_detail" | "multiply" | "multiply_and_additive_detail"
            ) {
                holo_overlay_mode = Some(ov_mode);
                if let Some(ov_t) = present(sh, "overlay_map") {
                    let ov_lin = scaled(
                        rgb(sh.constant("overlay_tint")),
                        sh.constant("overlay_intensity").map_or(1.0, |c| c[0]),
                    )
                    .map(|v| v.clamp(0.0, MAX_GAIN));
                    let ov_disp = display(ov_lin);
                    let ov_file = if matches!(ov_mode, "additive_detail" | "multiply_and_additive_detail") {
                        match present(sh, "overlay_detail_map").and_then(|d| st.pixels(d).map(|p| (d, p))) {
                            Some((d, dp)) => {
                                let (xo, xd) = (xform(ov_t), xform(d));
                                let suffix = format!(
                                    "__ovd_{}{}",
                                    crate::h2::stage::sanitize(d.bitmap.rsplit('\\').next().unwrap_or(&d.bitmap)),
                                    tint_suffix(ov_lin)
                                );
                                st.mapped(ov_t, &suffix, &mut |img| {
                                    multiply_tiled(img, &dp, xo, xd);
                                    for p in img.rgba.chunks_exact_mut(4) {
                                        for k in 0..3 {
                                            let lin = ((p[k] as f32 / 255.0).powf(2.2) * DETAIL_GAIN * ov_lin[k]).clamp(0.0, 1.0);
                                            p[k] = (lin.powf(1.0 / 2.2) * 255.0).round().clamp(0.0, 255.0) as u8;
                                        }
                                    }
                                })
                            }
                            None => tinted(st, ov_t, ov_disp),
                        }
                    } else {
                        tinted(st, ov_t, ov_disp)
                    };
                    if let Some(file) = ov_file {
                        let fn_id = if ov_mode == "multiply" { 2 } else { 4 }; // 2 = multiply, 4 = add
                        if let Some(last) = maps.last_mut() {
                            last["color_function"] = json!(fn_id);
                        }
                        if maps.len() < 4 {
                            maps.push(chicago_map(Some(file), ov_t, scroll(sh, "overlay_map"), 0, 0));
                        }
                    }
                }
            }
        }
    }
    for m in &maps {
        if base.is_none() {
            base = m["map"]["file"].as_str().map(String::from);
        }
    }
    if maps.is_empty() {
        notes.push(format!("shader {} ({}, {mode}): no map to draw; drawn as nothing", sh.name, sh.group));
    }
    let mut flags = 4; // two-sided
    if sh.flags & 2 != 0 || !matches!(option("alpha_test"), "" | "none" | "off") {
        flags |= 1;
    }
    let mut s = json!({
        "shader_class": "schi", "shader_flags": flags, "framebuffer_blend_function": blend,
        "base_map": base, "fogged": blend == 0,
        "tag": {"flags": flags, "framebuffer_blend_function": blend, "maps": maps},
    });
    // A halogram's edge fade: CE fades a chicago where the surface turns
    // edge-on (fade mode 2).
    if option("edge_fade") == "simple" {
        s["tag"]["framebuffer_fade_mode"] = json!(2);
    }
    // Tag metadata for `rmhg` soft depth-fade (`shaders\halogram_templates\_1_4_1_0_0_0_0_0_1`).
    if option("soft_fade") == "on" {
        s["h3_soft_fade"] = json!({
            "scale": sh.constant("soft_fade_scale").map_or(1.0, |c| c[0].max(0.01)),
        });
    }
    // Parallax: every map's coordinates shifted along the eye by the height
    // map's height about its middle, times `height_scale`. A height map
    // that time scrolls makes the surface drift and churn (Guardian's sky
    // fog plane, whose mask alone is still).
    if option("parallax").starts_with("simple") || option("parallax").starts_with("interpolated") {
        if let Some(h) = set(sh, "height_map") {
            if let Some(file) = st.texture(h) {
                let sc = scroll(sh, "height_map");
                let axis = |m: Option<Slide>| m.map(|(p, r, ph)| json!([p, r, ph]));
                s["h3_parallax"] = json!({
                    "mode": if option("parallax").starts_with("interpolated") { "interpolated" } else { "simple" },
                    "map": file, "xform": xform(h),
                    "scale": sh.constant("height_scale").map_or(0.1, |c| c[0]),
                    "scroll": {"u": axis(sc[0]), "v": axis(sc[1])},
                });
            }
        }
    }
    if mode == "plasma" {
        if let Some(p) = plasma(sh, st) {
            s["h3_plasma"] = p;
        }
    }
    if mode == "multilayer_additive" {
        if let Some(h) = holo(sh, st) {
            s["h3_holo"] = h;
        }
    }
    // Halo 3 exposes a glow by fewer stops than a lit surface (the camera
    // FX tag's self-illumination offset and scale, scenario.rs): the
    // masters need to know the whole colour here is one.
    if glows {
        s["h3_glow"] = json!(true);
    }
    if holo_detail_blend {
        s["h3_holo_detail_blend"] = json!(true);
    }
    if let Some(ov_mode) = holo_overlay_mode {
        s["h3_holo_overlay"] = json!({"mode": ov_mode});
    }
    if let Some(scrolls) = collect_h3_scrolls(sh) {
        s["h3_scrolls"] = scrolls;
    }
    Converted { class: "schi", alpha_mode: "BLEND", double_sided: true, base, base_scale: [1.0, 1.0], drawn: true, summary: s, notes }
}

/// A layered hologram's parameters for its own master (ce_material_spec.py
/// `h3_holo`; the baked chicago map stays for a runtime pack without it).
///
/// As MCC's compiled pixel shader draws it: the coordinate is the mesh's,
/// plus the warp map's red and green times the warp amounts, through the
/// self-illumination map's transform. From there `4 x layers_of_4` samples
/// are taken, each one step further along the eye: the step is the eye's
/// direction along the surface's u and v, times the map's scale and
/// `layer_depth` (u also times `texcoord_aspect_ratio`), over the sample
/// count. Each sample weighs `depth_darken` times the one before. Their
/// sum over the sample count is raised to `layer_contrast`, then times the
/// colour, the intensity and the exposure's share for a glow. A line a
/// texel or two wide is spread thin by the steps wherever the surface is
/// not seen square on, and the contrast leaves little of it: Guardian's
/// weapon holders (depth 0.02, contrast 3, eight samples) show solid bars
/// bright and their outlines faint and doubled.
fn holo(sh: &Shader, st: &mut dyn Stager) -> Option<Value> {
    let t = present(sh, "self_illum_map")?;
    let file = st.texture(t)?;
    let k = |n: &str, d: f32| sh.constant(n).map_or(d, |c| c[0]);
    let speed = scroll(sh, "self_illum_map").map(|m| m.map(|(period, repeats, _)| repeats / period).unwrap_or(0.0));
    let amount = [k("warp_amount_x", 0.0), k("warp_amount_y", 0.0)];
    let warp = if amount.iter().any(|a| a.abs() > 1e-6) {
        present(sh, "warp_map").and_then(|w| Some(json!({"file": st.texture(w)?, "xform": xform(w)})))
    } else {
        None
    };
    let edge_fade = (sh.option("edge_fade") == Some("simple")).then(|| {
        json!({
            "centre": rgb(sh.constant("edge_fade_center_tint")),
            "edge": rgb(sh.constant("edge_fade_edge_tint")),
            "power": k("edge_fade_power", 1.0),
        })
    });
    let detail_blend = sh.group == "rmhg" && sh.option("albedo") == Some("detail_blend");
    let ov_mode = if sh.group == "rmhg" {
        sh.option("overlay")
            .filter(|m| matches!(*m, "additive" | "additive_detail" | "multiply" | "multiply_and_additive_detail"))
    } else {
        None
    };
    let overlay = ov_mode.and_then(|om| {
        let ot = present(sh, "overlay_map")?;
        let file = st.texture(ot)?;
        let osc = scroll(sh, "overlay_map").map(|m| m.map(|(p, r, _)| r / p).unwrap_or(0.0));
        Some(json!({
            "mode": om,
            "file": file,
            "xform": xform(ot),
            "scroll": osc,
        }))
    });
    let colour = scaled(rgb(sh.constant("self_illum_color")), k("self_illum_intensity", 1.0)).map(|v| v.clamp(0.0, MAX_GLOW));
    Some(json!({
        "map": {"file": file, "xform": xform(t), "scroll": speed},
        "warp": warp, "warp_amount": amount, "colour": colour, "edge_fade": edge_fade,
        "depth": k("layer_depth", 0.0), "contrast": k("layer_contrast", 1.0).max(0.0),
        "layers_of_4": k("layers_of_4", 1.0).round().clamp(1.0, 4.0),
        "darken": k("depth_darken", 1.0), "aspect": k("texcoord_aspect_ratio", 1.0),
        "detail_blend": detail_blend,
        "overlay": overlay,
    }))
}

/// A plasma glow's parameters for its own master (ce_material_spec.py
/// `h3_plasma`; the chicago maps stay for a runtime pack without it).
///
/// As MCC's compiled pixel shader draws it: d = 1 - |a - b| from the two
/// noise maps' red, each band d raised to its thinness, and the colour
/// sharp x d^sharp + medium x (d^medium - d^sharp) + wide x (d^wide -
/// d^medium), each band's colour times its own alpha; all times the mask's
/// alpha and the intensity, and the exposure. Guardian's lift rings leave
/// the medium colour black and glow only in the wide and sharp bands, which
/// the medium-only chicago cannot draw; Sandbox's grid floor is a halogram
/// plasma. The noise maps are often the engine's own
/// (`default_bitmaps\clouds_a`), so a stand-in counts here.
fn plasma(sh: &Shader, st: &mut dyn Stager) -> Option<Value> {
    let mut layer = |name: &str| -> Option<Value> {
        let t = present(sh, name)?;
        let file = st.texture(t)?;
        // The transform holds the offset at time 0; the slide adds its
        // repeats a second from there.
        let speed = scroll(sh, name).map(|m| m.map(|(period, repeats, _)| repeats / period).unwrap_or(0.0));
        Some(json!({"file": file, "xform": xform(t), "scroll": speed}))
    };
    let (a, b, mask) = (layer("noise_map_a")?, layer("noise_map_b")?, layer("alpha_mask_map")?);
    let colour = |n: &str| sh.constant(n).map(|c| [c[0] * c[3], c[1] * c[3], c[2] * c[3]]).unwrap_or([0.0; 3]);
    let k = |n: &str, d: f32| sh.constant(n).map(|c| c[0]).unwrap_or(d);
    // A halogram's overlay (`additive`, `additive_detail`, `multiply`) in its
    // tint times intensity; its edge fade tints the whole from edge tint to
    // centre tint by |N.V|^power.
    let ov_mode = sh.option("overlay").unwrap_or("none");
    let overlay = if matches!(ov_mode, "additive" | "additive_detail" | "multiply") {
        present(sh, "overlay_map").and_then(|ov_t| {
            let file = if ov_mode == "additive_detail" {
                match present(sh, "overlay_detail_map").and_then(|d| st.pixels(d).map(|p| (d, p))) {
                    Some((d, dp)) => {
                        let (xo, xd) = (xform(ov_t), xform(d));
                        let suffix = format!(
                            "__povd_{}",
                            crate::h2::stage::sanitize(d.bitmap.rsplit('\\').next().unwrap_or(&d.bitmap))
                        );
                        st.mapped(ov_t, &suffix, &mut |img| {
                            multiply_tiled(img, &dp, xo, xd);
                            for p in img.rgba.chunks_exact_mut(4) {
                                for k in 0..3 {
                                    let lin = (p[k] as f32 / 255.0).powf(2.2) * DETAIL_GAIN;
                                    p[k] = (lin.clamp(0.0, 1.0).powf(1.0 / 2.2) * 255.0).round() as u8;
                                }
                            }
                        })
                    }
                    None => st.texture(ov_t),
                }
            } else {
                st.texture(ov_t)
            }?;
            let speed = scroll(sh, "overlay_map")
                .map(|m| m.map(|(period, repeats, _)| repeats / period).unwrap_or(0.0));
            let t = rgb(sh.constant("overlay_tint"));
            let i = k("overlay_intensity", 1.0);
            Some(json!({
                "mode": ov_mode,
                "map": {"file": file, "xform": xform(ov_t), "scroll": speed},
                "colour": [t[0] * i, t[1] * i, t[2] * i],
            }))
        })
    } else {
        None
    };
    let soft_fade = (sh.option("soft_fade") == Some("on")).then(|| k("soft_fade_scale", 1.0).max(0.01));
    let edge_fade = (sh.option("edge_fade") == Some("simple")).then(|| {
        json!({
            "centre": rgb(sh.constant("edge_fade_center_tint")),
            "edge": rgb(sh.constant("edge_fade_edge_tint")),
            "power": k("edge_fade_power", 1.0),
        })
    });
    Some(json!({
        "overlay": overlay, "edge_fade": edge_fade, "soft_fade_scale": soft_fade,
        "noise_a": a, "noise_b": b, "mask": mask,
        "medium": colour("color_medium"), "sharp": colour("color_sharp"), "wide": colour("color_wide"),
        "thinness": [k("thinness_medium", 16.0), k("thinness_sharp", 32.0), k("thinness_wide", 4.0)],
        "intensity": k("self_illum_intensity", 1.0).clamp(0.0, MAX_GLOW),
    }))
}

/// A transparent surface whose material model is glass as CE's glass:
/// the base tinted by the albedo colour for the diffuse pass, the bump map,
/// and the per-pixel environment map in its tint as the reflection.
fn glass(sh: &Shader, st: &mut dyn Stager) -> Converted {
    let albedo = rgb(sh.constant("albedo_color"));
    let base_t = set(sh, "base_map");
    let base_scale = base_t.map(|t| [xform(t)[0], xform(t)[1]]).unwrap_or([1.0, 1.0]);
    let base = base_t.and_then(|t| tinted(st, t, display(albedo)));
    let detail_t = set(sh, "detail_map");
    let detail = detail_t.and_then(|t| st.texture(t));
    let detail_scale = detail_t.map(|t| xform(t)[0] / base_scale[0]).unwrap_or(1.0);
    let bump_t = set(sh, "bump_map");
    let bump = bump_t.and_then(|t| st.texture(t));
    let refl = reflection(sh, st);
    let faces = refl.as_ref().map(|r| r["cube_map"].clone());
    let brightness = refl.as_ref().and_then(|r| r["perp_brightness"].as_f64()).unwrap_or(0.0);
    // A level cube is the radiance Halo 3 weights by the baked light along
    // the reflection (LEVEL_CUBE_LIGHT): the glass master multiplies it by
    // the surface's light page, as the opaque masters weight their cubes.
    let lit = refl.as_ref().is_some_and(|r| r["lit"].as_bool() == Some(true));
    // The reflection already carries `env_tint_color` (a level cube over
    // its radiance, a tag or sky cube as its hue and the brightness), so
    // the tints stay white: passing it again tinted it twice, and Guardian's
    // lift room glass (tint 0.46) drew at under half MCC's reflection.
    let tint = [1.0f32; 3];
    // Flag bit 2 enables two-sided glass geometry (`M_CE_GlassReflectionTwoSided`);
    // bit 3 remains cleared because Halo 3's `specular_mask_from_texture` uses its own mask.
    // `diffuse_map` already carries the sRGB `display(albedo)` tint, so `background_tint_color`
    // stays zero to avoid a second gamma-darkened `M_CE_GlassTint` multiply pass.
    let s = json!({
        "shader_class": "sgla", "shader_flags": 4, "base_map": base,
        "tag": {
            "flags": 4,
            "diffuse_map": {"file": base}, "diffuse_map_scale": 1.0,
            "diffuse_detail_map": {"file": detail}, "diffuse_detail_map_scale": detail_scale,
            "bump_map": {"file": bump}, "bump_map_scale": bump_t.map(|t| xform(t)[0] / base_scale[0]).unwrap_or(1.0),
            "reflection_map": faces.map(|f| json!({"faces": f})),
            // Bumped (0) where there is a bump map: Halo 3 reflects along
            // the bumped normal.
            "reflection_type": if bump.is_some() { 0 } else { 1 }, "reflection_lit": lit,
            "perpendicular_brightness": brightness * 0.5, "parallel_brightness": brightness,
            "perpendicular_tint_color": tint, "parallel_tint_color": tint,
            "background_tint_color": [0.0, 0.0, 0.0],
        },
    });
    Converted { class: "sgla", alpha_mode: "BLEND", double_sided: true, base, base_scale, drawn: true, summary: s, notes: Vec::new() }
}

/// A decal as a chicago with CE's decal flag: the base tinted by its tint
/// colour and intensity where it is tinted, tiled by `u_tiles`/`v_tiles`.
fn decal(sh: &Shader, st: &mut dyn Stager) -> Converted {
    let blend = ce_blend(sh.blend_mode);
    let tint = match sh.option("tinting") {
        Some("none") | None => [1.0; 3],
        _ => scaled(rgb(sh.constant("tint_color")), sh.constant("intensity").map(|v| v[0]).unwrap_or(1.0)),
    };
    let albedo_mode = sh.option("albedo").unwrap_or("");
    let mut maps = Vec::new();
    let mut base = None;
    if let Some(t) = set(sh, "base_map") {
        let mut baked_cc = false;
        if let (Some(mask_t), Some(colors)) = (set(sh, "change_color_map"), change_color_constants(sh, albedo_mode)) {
            if colors.iter().any(|c| c.iter().any(|&v| (v - 1.0).abs() > 1e-3)) {
                if let Some(mask_img) = st.pixels(mask_t) {
                    let (xb, xm) = (xform(t), xform(mask_t));
                    let suffix = format!(
                        "__cc{:016x}",
                        change_color_hash(mask_t.bitmap_datum.unwrap_or(0), &colors, tint, 0)
                    );
                    if let Some(comp) = st.mapped(t, &suffix, &mut |img| {
                        bake_change_color(img, &mask_img, xb, xm, &colors, tint);
                    }) {
                        base = Some(comp);
                        baked_cc = true;
                    }
                }
            }
        }
        if !baked_cc {
            base = tinted(st, t, tint);
        }
        let mut m = chicago_map(base.clone(), t, scroll(sh, "base_map"), 0, 0);
        for (axis, n) in [("map_u_scale", "u_tiles"), ("map_v_scale", "v_tiles")] {
            if let Some(k) = sh.constant(n).map(|c| c[0]).filter(|&k| k > 0.0) {
                m[axis] = json!(m[axis].as_f64().unwrap_or(1.0) * k as f64);
            }
        }
        maps.push(m);
    }
    let flags = 2 | 4;
    let mut s = json!({
        "shader_class": "schi", "shader_flags": flags, "framebuffer_blend_function": blend, "base_map": base,
        "fogged": true, "tag": {"flags": flags, "framebuffer_blend_function": blend, "maps": maps},
    });
    if let Some(cc) = build_change_color(sh, st, albedo_mode) {
        s["h3_change_color"] = cc;
    }
    Converted { class: "schi", alpha_mode: "BLEND", double_sided: true, base, base_scale: [1.0, 1.0], drawn: true, summary: s, notes: Vec::new() }
}

/// Water (`rmw`): extracts both the backward-compatible CE `swat` summary
/// (for fallback runtimes) and the full Halo 3 `h3_water` payload driving
/// `M_CE_H3Water` and Fluid Flux sea parameters directly from the `rmw` tag's
/// real bitmaps and constants (`water_diffuse`, `watercolor_texture`,
/// `watercolor_coefficient`, `water_murkiness`, `bankalpha_infuence_depth`,
/// `fresnel_coefficient`, `sunspot_cut`, `foam_texture`, `foam_texture_detail`,
/// `foam_height`, `foam_pow`, `global_shape_texture`, `wave_slope_array`, and
/// slope/detail constants).
fn water(sh: &Shader, st: &mut dyn Stager) -> Converted {
    let mut notes = Vec::new();
    let faces = set(sh, "environment_map").and_then(|t| st.cube(t, [1.0; 3])).or_else(|| st.sky_cube([1.0; 3]));
    let one = |n: &str| sh.constant(n).map(|c| c[0]).unwrap_or(0.0);
    let one_d = |n: &str, default: f32| sh.constant(n).map(|c| c[0]).unwrap_or(default);
    let slope_range = [one_d("slope_range_x", 0.5), one_d("slope_range_y", 0.4)];
    let wave_slope_t = set(sh, "wave_slope_array");
    let ripple = wave_slope_t.and_then(|t| {
        st.mapped(t, "__ripple", &mut |img| {
            // Normalized unit-slope normal map from `wave_slope_array`
            // (`shaders\water_templates\_0_1_1_1_1_0_1_3`); `SlopeParams` in
            // `M_CE_H3Water` applies per-shader `slope_range_x/y` once so
            // shared slope bitmaps never collide across water shaders.
            let n = (img.rgba.len() / 4).max(1) as f32;
            let mean = |k: usize| img.rgba.iter().skip(k).step_by(4).map(|&v| v as f32).sum::<f32>() / n / 255.0;
            let (mx, my) = (mean(0), mean(1));
            for p in img.rgba.chunks_exact_mut(4) {
                let (sx, sy) = ((p[0] as f32 / 255.0 - mx) * 2.0, (p[1] as f32 / 255.0 - my) * 2.0);
                let n = [-sx, -sy, 1.0];
                let l = (n[0] * n[0] + n[1] * n[1] + 1.0).sqrt();
                for k in 0..3 {
                    p[k] = ((n[k] / l * 0.5 + 0.5) * 255.0).round() as u8;
                }
                p[3] = 255;
            }
        })
    });
    if ripple.is_none() {
        notes.push(format!("water {}: no ripple map (wave slope array not decoded)", sh.name));
    }
    let k = one_d("reflection_coefficient", 1.0).clamp(0.0, 1.0);
    let ripples = [(0.6, 0.0, 0.04, 4), (0.4, 1.2, 0.06, 7)].map(|(c, angle, v, repeats)| {
        json!({"contribution_factor": c, "animation_angle": angle, "animation_velocity": v,
               "map_repeats": repeats, "map_index": 0, "map_offset": [0.0, 0.0]})
    });
    // The most the surface rises above its lowest, in world units: MCC's
    // water vertex shader moves a vertex by each of the displacement
    // array's two layers, a sample taken about its middle times the
    // displacement range, one layer times the wave height and the other
    // the auxiliary's, over the root of the array's two tilings (and then
    // by a factor per vertex no greater than one, left out here).
    let tiling = sh.textures.iter().find(|t| t.name == "wave_displacement_array").map(|t| t.scale[0] * t.scale[1]).unwrap_or(1.0);
    let wave_height = if tiling > 0.0 { one("displacement_range_z") * (one("wave_height") + one("wave_height_aux")) / tiling.sqrt() } else { 0.0 };

    // Full Halo 3 `rmw` bitmaps & physical constants.
    let watercolor_t = set(sh, "watercolor_texture");
    let watercolor_tex = watercolor_t.and_then(|t| st.texture(t));
    let watercolor_mean = watercolor_t.and_then(|t| st.pixels(t)).map(|img| {
        let count = (img.rgba.len() / 4).max(1) as f64;
        let mut s = [0.0f64; 3];
        for p in img.rgba.chunks_exact(4) {
            for ch in 0..3 {
                s[ch] += (p[ch] as f64 / 255.0).powf(2.2);
            }
        }
        [0, 1, 2].map(|ch| (s[ch] / count) as f32)
    });
    let global_shape_t = set(sh, "global_shape_texture");
    let global_shape_tex = global_shape_t.and_then(|t| st.texture(t));
    let foam_t = set(sh, "foam_texture");
    let foam_tex = foam_t.and_then(|t| st.texture(t));
    let foam_detail_t = set(sh, "foam_texture_detail");
    let foam_detail_tex = foam_detail_t.and_then(|t| st.texture(t));
    let water_diffuse = sh.constant("water_diffuse").map(|c| [c[0], c[1], c[2]]).unwrap_or([0.06, 0.11, 0.14]);
    let bankalpha_depth = sh
        .constant("bankalpha_infuence_depth")
        .or_else(|| sh.constant("bankalpha_influence_depth"))
        .map(|c| c[0])
        .unwrap_or(0.22);
    let h3_water = json!({
        "water_diffuse": water_diffuse,
        "watercolor_coefficient": one_d("watercolor_coefficient", 1.0),
        "watercolor_texture": watercolor_tex,
        "watercolor_scale": watercolor_t.map(|t| t.scale).unwrap_or([1.0, 1.0]),
        "watercolor_mean": watercolor_mean,
        "global_shape_texture": global_shape_tex,
        "foam_texture": foam_tex,
        "foam_scale": foam_t.map(|t| t.scale).unwrap_or([2.0, 1.0]),
        "foam_texture_detail": foam_detail_tex,
        "foam_detail_scale": foam_detail_t.map(|t| t.scale).unwrap_or([3.0, 1.5]),
        "foam_height": one_d("foam_height", 0.5),
        "foam_pow": one_d("foam_pow", 2.0),
        "water_murkiness": one_d("water_murkiness", 1.5),
        "bankalpha_depth": bankalpha_depth,
        "fresnel_coefficient": one_d("fresnel_coefficient", 0.1),
        "fresnel_exponent": 2.5,
        "reflection_coefficient": one_d("reflection_coefficient", 1.0),
        "sunspot_cut": one_d("sunspot_cut", 0.01),
        "shadow_intensity_mark": one_d("shadow_intensity_mark", 0.0),
        "refraction_texcoord_shift": one_d("refraction_texcoord_shift", 0.05),
        "refraction_extinct_distance": sh.constant("refraction_extinct_distance").map(|c| c[0]),
        "refraction_depth_dominant_ratio": one_d("refraction_depth_dominant_ratio", 0.95),
        "slope_range": slope_range,
        "detail_slope_scale": [
            one_d("detail_slope_scale_x", 10.0),
            one_d("detail_slope_scale_y", 3.0),
            one_d("detail_slope_scale_z", 3.0),
        ],
        "detail_slope_steepness": one_d("detail_slope_steepness", 0.5),
        "wave_slope_scale": wave_slope_t.map(|t| t.scale).unwrap_or([2.0, 2.0]),
        "ripple_map": ripple,
        "options": {
            "waveshape": sh.option("waveshape"),
            "watercolor": sh.option("watercolor"),
            "reflection": sh.option("reflection"),
            "refraction": sh.option("refraction"),
            "bankalpha": sh.option("bankalpha"),
            "global_shape": sh.option("global_shape"),
            "foam": sh.option("foam"),
        },
    });
    let mut s = json!({
        "shader_class": "swat", "base_map": Value::Null, "fogged": true,
        "h3_wave_height": wave_height,
        "h3_water": h3_water,
        "tag": {
            "flags": 1,
            "reflection_map": faces.map(|f| json!({"faces": f})),
            "view_perpendicular_brightness": 0.0, "view_parallel_brightness": 0.72 * k,
            "view_perpendicular_tint_color": [1.0, 1.0, 1.0], "view_parallel_tint_color": [1.0, 1.0, 1.0],
            "ripple_animation_angle": 0.0, "ripple_animation_velocity": 0.0, "ripple_scale": 1.0,
            "ripple_mipmap_levels": 1, "ripples": ripples,
            "ripple_map_files": {"0": {"file": ripple}},
        },
    });
    if let Some(scrolls) = collect_h3_scrolls(sh) {
        s["h3_scrolls"] = scrolls;
    }
    Converted { class: "swat", alpha_mode: "BLEND", double_sided: true, base: None, base_scale: [1.0, 1.0], drawn: true, summary: s, notes }
}

/// A terrain, for the terrain master (M_CE_H3Terrain).
///
/// The blend map weighs the four materials by its red, green, blue and
/// alpha. Each active material is its base map times its detail map (the
/// detail doubled as Halo 3's is, `docs/h3_map_conversion.md`), each tiled
/// as the tag tiles it, and the terrain is their sum by weight times the
/// global albedo tint. A terrain with fewer than two materials that hold
/// a map is drawn with the one (`terrain_single`).
///
/// Before (2026-12-05) only the two weightiest materials were drawn, as
/// CE's blended environment shader's two details, and the others stood as
/// their mean colour: Valhalla's ground, whose grass is its second and
/// third materials by weight, drew as dirt.
fn terrain(sh: &Shader, st: &mut dyn Stager) -> Converted {
    let mut notes = Vec::new();
    let active: Vec<usize> = (0..4).filter(|i| !matches!(sh.option(&format!("material_{i}")), Some("off") | None)).collect();
    // A stand-in blend map (50% grey) weighs the materials evenly, as it
    // does in game: it is read like any other.
    let blend_t = sh.texture("blend_map").filter(|t| t.bitmap_datum.is_some());
    let blend_img = blend_t.and_then(|t| st.pixels(t));
    let layer = |i: usize| set(sh, &format!("base_map_m_{i}")).or_else(|| set(sh, &format!("detail_map_m_{i}")));
    let first_layer = active.iter().copied().find(|&i| layer(i).is_some());
    let (Some(bt), Some(img)) = (blend_t, blend_img) else {
        notes.push(format!("terrain shader {}: no blend map read; drawn with its first material only", sh.name));
        return terrain_single(sh, st, first_layer, notes);
    };
    // Weight of each channel over the map.
    let mut mean = [0f64; 4];
    for p in img.rgba.chunks_exact(4) {
        for k in 0..4 {
            mean[k] += p[k] as f64;
        }
    }
    let n = (img.rgba.len() / 4).max(1) as f64;
    let mean = mean.map(|v| v / n / 255.0);
    let mut ranked: Vec<usize> = active.iter().copied().filter(|&i| layer(i).is_some()).collect();
    ranked.sort_by(|a, b| mean[*b].total_cmp(&mean[*a]));
    notes.push(format!(
        "terrain shader {}: materials {:?} active, blend map channel means r {:.2} g {:.2} b {:.2} a {:.2}",
        sh.name, active, mean[0], mean[1], mean[2], mean[3]
    ));
    if ranked.len() < 2 {
        return terrain_single(sh, st, first_layer, notes);
    }
    // Every material is drawn (M_CE_H3Terrain): the blend map's four
    // channels weigh them, each its base map times its detail map, tiled
    // as the tag tiles them. The bump is the weightiest material's.
    let tint = rgb(sh.constant("global_albedo_tint"));
    let base = st.texture(bt);
    let base_scale = [xform(bt)[0], xform(bt)[1]];
    let rel = |t: &ShaderTexture| xform(t)[0] / base_scale[0];
    let mut layers = Vec::new();
    for i in 0..4 {
        let on = active.contains(&i);
        let base_t = set(sh, &format!("base_map_m_{i}")).filter(|_| on);
        let detail_t = set(sh, &format!("detail_map_m_{i}")).filter(|_| on);
        let bump_i = set(sh, &format!("bump_map_m_{i}")).filter(|_| on);
        let detail_bump_i = set(sh, &format!("bump_detail_map_m_{i}"))
            .or_else(|| set(sh, &format!("detail_bump_m_{i}")))
            .or_else(|| set(sh, &format!("detail_bump_map_m_{i}")))
            .filter(|_| on);
        let specular = sh.option(&format!("material_{i}")).is_some_and(|m| m.starts_with("diffuse_plus_specular"));
        layers.push(json!({
            "on": on && (base_t.is_some() || detail_t.is_some()),
            "base": base_t.and_then(|t| st.texture(t)), "base_scale": base_t.map(rel).unwrap_or(1.0),
            "base_aspect": aspect(base_t, base_scale),
            "detail": detail_t.and_then(|t| st.texture(t)), "detail_scale": detail_t.map(rel).unwrap_or(1.0),
            "detail_aspect": aspect(detail_t, base_scale),
            "bump": bump_i.and_then(|t| st.texture(t)), "bump_scale": bump_i.map(rel).unwrap_or(1.0),
            "bump_aspect": aspect(bump_i, base_scale),
            "detail_bump": detail_bump_i.and_then(|t| st.texture(t)),
            "detail_bump_scale": detail_bump_i.map(rel).unwrap_or(1.0),
            "mean_weight": mean[i],
            "specular": specular,
        }));
    }
    // The terrain's mean colour (what a placed object's bounce light reads
    // off the floor under it): each material's mean by its weight.
    let mut mean_colour = [0f64; 3];
    let total: f64 = ranked.iter().map(|&i| mean[i]).sum();
    for &i in &ranked {
        let mut c = [0.5f64; 3];
        if let Some(img) = layer(i).and_then(|t| st.pixels(t)) {
            let n = (img.rgba.len() / 4).max(1) as f64;
            c = [0.0; 3];
            for p in img.rgba.chunks_exact(4) {
                for k in 0..3 {
                    c[k] += p[k] as f64 / 255.0 / n;
                }
            }
        }
        for k in 0..3 {
            mean_colour[k] += c[k] * tint[k] as f64 * if total > 0.0 { mean[i] / total } else { 1.0 / ranked.len() as f64 };
        }
    }
    let a = ranked[0];
    let bump_t = ranked.iter().find_map(|&i| set(sh, &format!("bump_map_m_{i}")));
    let bump = bump_t.and_then(|t| st.texture(t));
    let mut summary = json!({
        "shader_class": "shad", "shader_type": 0, "shader_flags": 0,
        "base_map": base, "base_map_has_alpha": false,
        "detail": {
            "function": 0,
            "primary": Value::Null, "primary_scale": 1.0, "secondary": Value::Null, "secondary_scale": 1.0,
            "micro": Value::Null, "micro_scale": 1.0, "micro_function": 0,
        },
        "bump": {"map": bump, "scale": bump_t.map(rel).unwrap_or(1.0)},
        "self_illum": {"map": Value::Null, "map_scale": 1.0, "on_color": [1.0, 1.0, 1.0], "channels": Value::Null},
        "specular": {"flags": 0, "brightness": 0.0},
        "h3_terrain": {"layers": layers, "tint": tint, "weightiest": a, "mean_colour": mean_colour},
    });
    for i in 0..4 {
        if let Some(t) = set(sh, &format!("self_illum_map_m_{i}")) {
            if let Some(file) = st.texture(t) {
                let g = illum_gain(sh, &format!("_m_{i}"));
                summary["self_illum"] = json!({"map": file, "map_scale": rel(t), "on_color": [1.0, 1.0, 1.0], "additive": true,
                    "channels": [{"on": g, "off": g, "function": 0, "period": 1.0, "phase": 0.0}]});
                break;
            }
        }
    }
    // A terrain reflects only through its specular materials, each by its
    // own environment contribution: none of them reflecting (or all at 0)
    // means no reflection, whatever the env tint says.
    let env = active
        .iter()
        .filter(|&&i| sh.option(&format!("material_{i}")) == Some("diffuse_plus_specular"))
        .map(|&i| sh.constant(&format!("environment_specular_contribution_m_{i}")).map_or(0.0, |c| c[0].max(0.0)))
        .fold(0.0f32, f32::max);
    if env > 1e-3 {
        if let Some(mut r) = reflection(sh, st) {
            for k in ["perp_brightness", "para_brightness"] {
                let b = r[k].as_f64().unwrap_or(0.0) as f32;
                r[k] = json!((b * env).min(1.0));
            }
            summary["reflection"] = r;
        }
    }
    if let Some(scrolls) = collect_h3_scrolls(sh) {
        summary["h3_scrolls"] = scrolls;
    }
    Converted { class: "shad", alpha_mode: "OPAQUE", double_sided: false, base: base.clone(), base_scale, drawn: true, summary, notes }
}

/// A terrain drawn with one material: its base map with its detail map as
/// CE's detail, or whichever of the two is set as the colour.
fn terrain_single(sh: &Shader, st: &mut dyn Stager, layer: Option<usize>, notes: Vec<String>) -> Converted {
    let base_m = layer.and_then(|i| set(sh, &format!("base_map_m_{i}")));
    let detail_m = layer.and_then(|i| set(sh, &format!("detail_map_m_{i}")));
    let (t, detail_t) = match (base_m, detail_m) {
        (Some(b), d) => (Some(b), d),
        (None, d) => (d, None),
    };
    let base = t.and_then(|t| st.texture(t));
    let base_scale = t.map(|t| [xform(t)[0], xform(t)[1]]).unwrap_or([1.0, 1.0]);
    let detail = detail_t.and_then(|d| st.texture(d));
    let detail_scale = detail_t.map(|d| xform(d)[0] / base_scale[0]).unwrap_or(1.0);
    let bump_t = layer.and_then(|i| set(sh, &format!("bump_map_m_{i}")));
    let bump = bump_t.and_then(|b| st.texture(b));
    let mut summary = json!({
        "shader_class": "shad", "shader_type": 0, "shader_flags": 0,
        "base_map": base, "base_map_has_alpha": false,
        "detail": {"function": 0, "primary": detail, "primary_scale": detail_scale, "primary_aspect": aspect(detail_t, base_scale),
                   "secondary": Value::Null, "secondary_scale": 1.0,
                   "micro": Value::Null, "micro_scale": 1.0, "micro_function": 0},
        "bump": {"map": bump, "scale": bump_t.map(|b| xform(b)[0] / base_scale[0]).unwrap_or(1.0)},
        "self_illum": {"map": Value::Null, "map_scale": 1.0, "on_color": [1.0, 1.0, 1.0], "channels": Value::Null},
        "specular": {"flags": 0, "brightness": 0.0},
    });
    if let Some(scrolls) = collect_h3_scrolls(sh) {
        summary["h3_scrolls"] = scrolls;
    }
    Converted { class: "shad", alpha_mode: "OPAQUE", double_sided: false, base, base_scale, drawn: true, summary, notes }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(s: &str) -> Vec<u8> {
        (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect()
    }

    /// Guardian's fog plane: identity, 0 to 1, over 20 s.
    #[test]
    fn identity_is_a_slide() {
        let f = hex("00340000000000000000803f0000000000000000000000000000000000000000");
        assert_eq!(slide(20.0, &f), Some((20.0, 1.0, 0.0)));
    }

    /// A plasma gate in Descent's sky: a ranged periodic slide (its second
    /// block a constant) running 0 to -1 over 5 s.
    #[test]
    fn periodic_slide_backwards() {
        let f = hex("0331000000000000000080bf000000000000000000000000000000002800000006cdcdcd0000803f00000000000000000000803f00cdcdcd0000803f00000000000000000000803f");
        assert_eq!(slide(5.0, &f), Some((5.0, -1.0, 0.0)));
    }

    /// Construct's lift plasma: periodic slide, frequency 1, over 4 s.
    #[test]
    fn periodic_slide() {
        let f = hex("03300000000000000000803f000000000000000000000000000000001400000006cdcdcd0000803f00000000000000000000803f");
        assert_eq!(slide(4.0, &f), Some((4.0, 1.0, 0.0)));
    }

    /// A cosine wave (2) does not slide.
    #[test]
    fn cosine_is_not_a_slide() {
        let f = hex("0334000000000000000000400000000000000000000000000000000014000000020000000000803f00000000000000000000803f");
        assert_eq!(slide(10.0, &f), None);
    }

    struct MockStager;
    impl Stager for MockStager {
        fn texture(&mut self, t: &ShaderTexture) -> Option<String> {
            (!t.bitmap.is_empty()).then(|| format!("{}.png", t.bitmap))
        }
        fn mapped(&mut self, t: &ShaderTexture, suffix: &str, _f: &mut dyn FnMut(&mut Image)) -> Option<String> {
            (!t.bitmap.is_empty()).then(|| format!("{}{suffix}.png", t.bitmap))
        }
        fn pixels(&mut self, t: &ShaderTexture) -> Option<Image> {
            (!t.bitmap.is_empty()).then(|| Image { width: 2, height: 2, rgba: [40, 90, 140, 200].repeat(4) })
        }
        fn cube(&mut self, t: &ShaderTexture, _gain: [f32; 3]) -> Option<Vec<String>> {
            (!t.bitmap.is_empty()).then(|| (0..6).map(|i| format!("{}__face{i}.png", t.bitmap)).collect())
        }
        fn sky_cube(&mut self, _gain: [f32; 3]) -> Option<Vec<String>> {
            Some((0..6).map(|i| format!("sky__face{i}.png")).collect())
        }
        fn solid(&mut self, _rgba: [u8; 4]) -> Option<String> {
            Some("solid.png".to_string())
        }
    }

    fn tex(name: &str, bitmap: &str, scale: [f32; 2]) -> ShaderTexture {
        ShaderTexture {
            name: name.to_string(),
            bitmap: bitmap.to_string(),
            bitmap_datum: Some(1),
            image: 0,
            scale,
            offset: [0.0, 0.0],
        }
    }

    fn empty_shader(group: &str, name: &str, blend_mode: u32) -> Shader {
        Shader {
            group: group.to_string(),
            name: name.to_string(),
            definition: String::new(),
            template: String::new(),
            options: Vec::new(),
            textures: Vec::new(),
            constants: Vec::new(),
            material: String::new(),
            materials: Vec::new(),
            blend_mode,
            flags: 0,
            method_flags: 0,
            atmosphere: -1,
            animations: Vec::new(),
        }
    }

    /// Sky cards with `blend_mode == 3` (such as distant horizon matte cards)
    /// must keep smooth chicago alpha (`BLEND`), whereas world `blend_mode == 3`
    /// surfaces continue to use lit alpha-test (`MASK`).
    #[test]
    fn sky_blend_mode_3_keeps_smooth_alpha_chicago() {
        let mut sh = empty_shader("rmsh", "sky/matte_card", 3);
        sh.options.push(("albedo".into(), "default".into()));
        sh.options.push(("material_model".into(), "diffuse_only".into()));
        sh.options.push(("blend_mode".into(), "alpha_blend".into()));
        sh.textures.push(tex("base_map", "matte_card", [1.0, 1.0]));

        let mut st = MockStager;
        let sky_out = convert_with_sky(&sh, &mut st, true);
        assert_eq!(sky_out.class, "schi");
        assert_eq!(sky_out.alpha_mode, "BLEND");
        assert!(sky_out.double_sided);

        let world_out = convert_with_sky(&sh, &mut st, false);
        assert_eq!(world_out.class, "shad");
        assert_eq!(world_out.alpha_mode, "MASK");
    }

    /// Halo 3 `rmw` water emits full tag-driven `h3_water` parameters alongside
    /// the legacy `swat` tag fields so `M_CE_H3Water` can render depth
    /// absorption, bank feathering, dual ripples, Fresnel sky reflection, and foam.
    #[test]
    fn water_rmw_emits_h3_water_tag_parameters() {
        let mut sh = empty_shader("rmw", "levels/test/water_rough", 0);
        sh.options.push(("waveshape".into(), "default".into()));
        sh.options.push(("watercolor".into(), "texture".into()));
        sh.options.push(("foam".into(), "both".into()));
        sh.textures.push(tex("wave_slope_array", "wave_slope", [2.0, 2.0]));
        sh.textures.push(tex("watercolor_texture", "water_diff", [1.0, 1.0]));
        sh.textures.push(tex("foam_texture", "water_foam", [2.0, 1.0]));
        sh.textures.push(tex("foam_texture_detail", "water_foam", [3.0, 1.5]));
        sh.constants.push(("water_diffuse".into(), [0.0667, 0.1137, 0.1373, 1.0]));
        sh.constants.push(("water_murkiness".into(), [3.0, 0.0, 0.0, 0.0]));
        sh.constants.push(("bankalpha_infuence_depth".into(), [0.22, 0.0, 0.0, 0.0]));
        sh.constants.push(("fresnel_coefficient".into(), [0.1, 0.0, 0.0, 0.0]));
        sh.constants.push(("sunspot_cut".into(), [0.01, 0.0, 0.0, 0.0]));
        sh.constants.push(("foam_height".into(), [0.5, 0.0, 0.0, 0.0]));
        sh.constants.push(("foam_pow".into(), [2.0, 0.0, 0.0, 0.0]));
        sh.constants.push(("slope_range_x".into(), [0.5, 0.0, 0.0, 0.0]));
        sh.constants.push(("slope_range_y".into(), [0.4, 0.0, 0.0, 0.0]));
        sh.constants.push(("detail_slope_steepness".into(), [0.5, 0.0, 0.0, 0.0]));

        let mut st = MockStager;
        let out = convert_with_sky(&sh, &mut st, false);
        assert_eq!(out.class, "swat");
        let h3w = out.summary.get("h3_water").expect("h3_water payload missing");
        assert_eq!(h3w["watercolor_texture"].as_str(), Some("water_diff.png"));
        assert_eq!(h3w["foam_texture"].as_str(), Some("water_foam.png"));
        assert_eq!(h3w["foam_texture_detail"].as_str(), Some("water_foam.png"));
        assert_eq!(h3w["ripple_map"].as_str(), Some("wave_slope__ripple.png"));
        assert!((h3w["water_murkiness"].as_f64().unwrap() - 3.0).abs() < 1e-4);
        assert!((h3w["bankalpha_depth"].as_f64().unwrap() - 0.22).abs() < 1e-4);
        assert!((h3w["fresnel_coefficient"].as_f64().unwrap() - 0.1).abs() < 1e-4);
        assert!((h3w["fresnel_exponent"].as_f64().unwrap() - 2.5).abs() < 1e-4);
        assert!((h3w["sunspot_cut"].as_f64().unwrap() - 0.01).abs() < 1e-4);
    }

    #[test]
    fn cook_torrance_phong_power_matches_dxbc_formula() {
        // DXBC: 0.27291 * max(roughness, 0.05)^(-2.1973)
        let p_half = cook_torrance_phong_power(0.5);
        assert!((p_half - 0.27291 * 0.5f32.powf(-2.1973)).abs() < 1e-4);
        assert!((cook_torrance_phong_power(0.01) - cook_torrance_phong_power(0.05)).abs() < 1e-4);
        assert_eq!(cook_torrance_phong_power(0.0), 0.0);
        assert_eq!(cook_torrance_phong_power(f32::NAN), 0.0);
    }

    #[test]
    fn cook_torrance_and_single_lobe_phong_emit_h3_lighting() {
        let mut st = MockStager;
        for (model, has_rim, has_pbr_maps) in [
            ("cook_torrance", false, false),
            ("cook_torrance_pbr_maps", false, true),
            ("cook_torrance_custom_cube", false, false),
            ("cook_torrance_rim_fresnel", true, false),
            ("single_lobe_phong", false, false),
        ] {
            let mut sh = empty_shader("rmsh", &format!("test/{model}"), 0);
            sh.options.push(("albedo".into(), "default".into()));
            sh.options.push(("material_model".into(), model.into()));
            sh.options.push(("specular_mask".into(), "no_specular_mask".into()));
            sh.textures.push(tex("base_map", "albedo", [1.0, 1.0]));
            if has_pbr_maps {
                sh.textures.push(tex("material_texture", "mat_tex", [1.0, 1.0]));
                sh.textures.push(tex("spec_tint_map", "tint_tex", [1.0, 1.0]));
            }
            sh.constants.push(("specular_coefficient".into(), [0.8, 0.0, 0.0, 0.0]));
            sh.constants.push(("roughness".into(), [0.25, 0.0, 0.0, 0.0]));
            sh.constants.push(("fresnel_color".into(), [0.6, 0.6, 0.7, 1.0]));
            sh.constants.push(("rim_fresnel_coefficient".into(), [0.5, 0.0, 0.0, 0.0]));
            let out = convert(&sh, &mut st);
            let hl = out.summary.get("h3_lighting").unwrap_or_else(|| panic!("missing h3_lighting for {model}"));
            assert_eq!(hl["model"].as_str(), Some(model));
            assert!(hl["normal_power"].as_f64().unwrap() > 1.0);
            assert!(hl["roughness"].as_f64().unwrap() >= 0.05);
            assert_eq!(hl.get("rim_fresnel").is_some(), has_rim);
            assert_eq!(hl.get("material_texture").is_some(), has_pbr_maps);
            assert_eq!(hl.get("spec_tint_map").is_some(), has_pbr_maps);
        }
    }

    #[test]
    fn albedo_detail_blend_three_detail_and_change_color_match_dxbc() {
        let mut st = MockStager;
        // 1. detail_blend -> CE shader_type 1 with secondary=detail_map, primary=detail_map2
        let mut db = empty_shader("rmsh", "test/detail_blend", 0);
        db.options.push(("albedo".into(), "detail_blend".into()));
        db.textures.push(tex("base_map", "base", [1.0, 1.0]));
        db.textures.push(tex("detail_map", "det1", [4.0, 4.0]));
        db.textures.push(tex("detail_map2", "det2", [8.0, 8.0]));
        let db_out = convert(&db, &mut st);
        assert_eq!(db_out.summary["shader_type"].as_u64(), Some(1));
        assert_eq!(db_out.summary["base_map_has_alpha"].as_bool(), Some(true));
        assert_eq!(db_out.summary["detail"]["secondary"].as_str(), Some("det1.png"));
        assert_eq!(db_out.summary["detail"]["primary"].as_str(), Some("det2.png"));

        // 2. three_detail_blend -> baked composite base
        let mut tdb = empty_shader("rmsh", "test/three_detail_blend", 0);
        tdb.options.push(("albedo".into(), "three_detail_blend".into()));
        tdb.textures.push(tex("base_map", "base", [1.0, 1.0]));
        tdb.textures.push(tex("detail_map", "d1", [2.0, 2.0]));
        tdb.textures.push(tex("detail_map2", "d2", [4.0, 4.0]));
        tdb.textures.push(tex("detail_map3", "d3", [6.0, 6.0]));
        let tdb_out = convert(&tdb, &mut st);
        assert!(tdb_out.summary["base_map"].as_str().unwrap().contains("__3db"));
        assert!(tdb_out.summary["detail"]["primary"].is_null());

        // 3. four_change_color -> h3_change_color metadata + baked tint when non-white
        let mut cc = empty_shader("rmsh", "test/four_cc", 0);
        cc.options.push(("albedo".into(), "four_change_color".into()));
        cc.textures.push(tex("base_map", "armor", [1.0, 1.0]));
        cc.textures.push(tex("change_color_map", "armor_cc", [1.0, 1.0]));
        cc.constants.push(("primary_change_color".into(), [0.2, 0.5, 0.8, 1.0]));
        let cc_out = convert(&cc, &mut st);
        assert_eq!(cc_out.summary["h3_change_color"]["channels"].as_u64(), Some(4));
        assert!(cc_out.summary["base_map"].as_str().unwrap().contains("__cc"));
    }

    #[test]
    fn opaque_parallax_scrolls_and_rmhg_overlays_soft_fade() {
        let mut st = MockStager;
        // Opaque parallax + non-base detail scroll
        let mut sh = empty_shader("rmsh", "test/parallax_scroll", 0);
        sh.options.push(("albedo".into(), "default".into()));
        sh.options.push(("parallax".into(), "interpolated".into()));
        sh.textures.push(tex("base_map", "base", [1.0, 1.0]));
        sh.textures.push(tex("height_map", "height", [2.0, 2.0]));
        sh.textures.push(tex("detail_map", "det", [4.0, 4.0]));
        sh.constants.push(("height_scale".into(), [0.06, 0.0, 0.0, 0.0]));
        sh.animations.push(crate::h3::bitmap::Animation {
            constant: "detail_map".into(),
            kind: 5, // U translation
            driven: false,
            period: 10.0,
            function: hex("00340000000000000000803f0000000000000000000000000000000000000000"),
        });
        let out = convert(&sh, &mut st);
        assert_eq!(out.summary["h3_parallax"]["mode"].as_str(), Some("interpolated"));
        assert_eq!(out.summary["h3_parallax"]["map"].as_str(), Some("height.png"));
        assert!(out.summary["h3_scrolls"]["detail_map"]["u"].is_array());

        // rmhg overlay=additive_detail + soft_fade=on
        let mut hg = empty_shader("rmhg", "test/holo_overlay", 1);
        hg.options.push(("self_illumination".into(), "simple".into()));
        hg.options.push(("overlay".into(), "additive_detail".into()));
        hg.options.push(("soft_fade".into(), "on".into()));
        hg.textures.push(tex("self_illum_map", "glow", [1.0, 1.0]));
        hg.textures.push(tex("overlay_map", "ov", [1.0, 1.0]));
        hg.textures.push(tex("overlay_detail_map", "ovd", [2.0, 2.0]));
        hg.constants.push(("soft_fade_scale".into(), [2.5, 0.0, 0.0, 0.0]));
        let hg_out = convert(&hg, &mut st);
        assert_eq!(hg_out.summary["tag"]["maps"].as_array().unwrap().len(), 2);
        assert!((hg_out.summary["h3_soft_fade"]["scale"].as_f64().unwrap() - 2.5).abs() < 1e-4);
    }

    #[test]
    fn change_color_cache_hash_alpha_cut_decal_and_parallax_xform_normalization() {
        let mut st = MockStager;
        // Distinct secondary_change_color must produce distinct mapped cache suffixes.
        let mut cc1 = empty_shader("rmsh", "test/cc1", 0);
        cc1.options.push(("albedo".into(), "four_change_color".into()));
        cc1.textures.push(tex("base_map", "armor", [4.0, 2.0]));
        cc1.textures.push(tex("change_color_map", "armor_cc", [1.0, 1.0]));
        cc1.textures.push(tex("alpha_test_map", "armor_cut", [4.0, 2.0]));
        cc1.options.push(("alpha_test".into(), "simple".into()));
        cc1.constants.push(("primary_change_color".into(), [0.2, 0.4, 0.8, 1.0]));
        cc1.constants.push(("secondary_change_color".into(), [0.9, 0.1, 0.1, 1.0]));
        let mut cc2 = cc1.clone();
        cc2.constants[1] = ("secondary_change_color".into(), [0.1, 0.9, 0.1, 1.0]);
        let out1 = convert(&cc1, &mut st);
        let out2 = convert(&cc2, &mut st);
        let b1 = out1.summary["base_map"].as_str().unwrap();
        let b2 = out2.summary["base_map"].as_str().unwrap();
        assert!(b1.contains("__cc") && b2.contains("__cc"));
        assert_ne!(b1, b2, "distinct secondary change colors must not collide");
        assert_eq!(out1.alpha_mode, "MASK");

        // Opaque parallax xform is normalized by base_scale (8/4=2, 6/2=3).
        cc1.options.push(("parallax".into(), "simple".into()));
        cc1.textures.push(tex("height_map", "armor_h", [8.0, 6.0]));
        let pout = convert(&cc1, &mut st);
        let px = pout.summary["h3_parallax"]["xform"].as_array().unwrap();
        assert!((px[0].as_f64().unwrap() - 2.0).abs() < 1e-4);
        assert!((px[1].as_f64().unwrap() - 3.0).abs() < 1e-4);

        // Decal (`rmd`) with `albedo=change_color` bakes change_color_map into base.
        let mut rmd = empty_shader("rmd", "test/decal_cc", 3);
        rmd.options.push(("albedo".into(), "change_color".into()));
        rmd.textures.push(tex("base_map", "decal", [1.0, 1.0]));
        rmd.textures.push(tex("change_color_map", "decal_cc", [1.0, 1.0]));
        rmd.constants.push(("primary_change_color".into(), [0.2, 0.7, 0.3, 1.0]));
        let dout = convert(&rmd, &mut st);
        assert!(dout.summary["base_map"].as_str().unwrap().contains("__cc"));

        // Zero-height detail map must never panic in `bake_three_detail_blend`.
        let mut base_img = Image { width: 2, height: 2, rgba: vec![128; 16] };
        let empty_h = Image { width: 2, height: 0, rgba: Vec::new() };
        bake_three_detail_blend(&mut base_img, &empty_h, &empty_h, &empty_h, [1.0, 1.0, 0.0, 0.0], [1.0, 1.0, 0.0, 0.0], [1.0, 1.0, 0.0, 0.0], [1.0, 1.0, 0.0, 0.0], [1.0; 3]);
    }

    #[test]
    fn chameleon_organism_and_rmhg_detail_blend_scrolls() {
        let mut st = MockStager;
        let mut ch = empty_shader("rmsh", "test/chameleon", 0);
        ch.options.push(("albedo".into(), "chameleon_albedo_masked".into()));
        ch.options.push(("material_model".into(), "organism".into()));
        ch.textures.push(tex("base_map", "skin", [1.0, 1.0]));
        ch.constants.push(("chameleon_color0".into(), [0.9, 0.2, 0.1, 1.0]));
        ch.constants.push(("chameleon_color1".into(), [0.1, 0.4, 0.9, 1.0]));
        ch.constants.push(("chameleon_fresnel_power".into(), [3.0, 0.0, 0.0, 0.0]));
        ch.constants.push(("subsurface_tint".into(), [0.8, 0.3, 0.2, 1.0]));
        ch.constants.push(("subsurface_coefficient".into(), [0.6, 0.0, 0.0, 0.0]));
        let ch_out = convert(&ch, &mut st);
        assert_eq!(ch_out.summary["h3_chameleon"]["mode"].as_str(), Some("chameleon_albedo_masked"));
        assert!((ch_out.summary["h3_chameleon"]["fresnel_power"].as_f64().unwrap() - 3.0).abs() < 1e-4);
        assert!((ch_out.summary["h3_organism"]["subsurface_coeff"].as_f64().unwrap() - 0.6).abs() < 1e-4);

        let mut hg = empty_shader("rmhg", "test/hg_detail_blend", 1);
        hg.options.push(("albedo".into(), "detail_blend".into()));
        hg.options.push(("self_illumination".into(), "simple".into()));
        hg.options.push(("overlay".into(), "multiply_and_additive_detail".into()));
        hg.textures.push(tex("self_illum_map", "glow", [1.0, 1.0]));
        hg.textures.push(tex("detail_map", "d1", [1.0, 1.0]));
        hg.textures.push(tex("detail_map2", "d2", [2.0, 2.0]));
        hg.textures.push(tex("overlay_map", "ov", [1.0, 1.0]));
        hg.textures.push(tex("overlay_detail_map", "ovd", [2.0, 2.0]));
        hg.animations.push(crate::h3::bitmap::Animation {
            constant: "overlay_map".into(),
            kind: 5,
            driven: false,
            period: 5.0,
            function: hex("00340000000000000000803f0000000000000000000000000000000000000000"),
        });
        let hg_out = convert(&hg, &mut st);
        assert_eq!(hg_out.summary["h3_holo_detail_blend"].as_bool(), Some(true));
        assert_eq!(hg_out.summary["h3_holo_overlay"]["mode"].as_str(), Some("multiply_and_additive_detail"));
        assert!(hg_out.summary["h3_scrolls"]["overlay_map"]["u"].is_array());

        assert!(crate::h3::bitmap::is_render_method(crate::h2::cache::Group::new(b"rmgl")));

        let mut gl = empty_shader("rmgl", "test/mp_glass", 1);
        gl.options.push(("material_model".into(), "glass".into()));
        gl.textures.push(tex("base_map", "glass_diff", [1.0, 1.0]));
        gl.textures.push(tex("detail_map", "glass_det", [2.0, 2.0]));
        gl.constants.push(("albedo_color".into(), [0.25, 0.5, 0.75, 1.0]));
        let gl_out = convert(&gl, &mut st);
        assert_eq!(gl_out.class, "sgla");
        assert!(gl_out.double_sided);
        assert_eq!(gl_out.summary["shader_flags"], 4);
        assert_eq!(gl_out.summary["tag"]["diffuse_detail_map"]["file"], "glass_det.png");

        let mut mask_ct = empty_shader("rmsh", "test/mask_pbr", 0);
        mask_ct.options.push(("alpha_test".into(), "simple".into()));
        mask_ct.options.push(("material_model".into(), "cook_torrance_pbr_maps".into()));
        mask_ct.textures.push(tex("base_map", "grate", [1.0, 1.0]));
        mask_ct.textures.push(tex("alpha_test_map", "grate", [1.0, 1.0]));
        mask_ct.textures.push(tex("material_texture", "grate_mat", [1.0, 1.0]));
        mask_ct.textures.push(tex("spec_tint_map", "grate_tint", [1.0, 1.0]));
        let mask_out = convert(&mask_ct, &mut st);
        assert_eq!(mask_out.alpha_mode, "MASK");
        let h3l = &mask_out.summary["h3_lighting"];
        assert!(h3l.is_object(), "MASK surface must keep h3_lighting");
        assert!((h3l["roughness"].as_f64().unwrap() - 0.5).abs() < 1e-6);
        assert_eq!(h3l["glancing_tint"], json!([1.0, 1.0, 1.0]));
        assert_eq!(h3l["pbr_maps"], json!(true));

        let mut missing_pbr = empty_shader("rmsh", "test/missing_pbr_tex", 0);
        missing_pbr.options.push(("material_model".into(), "cook_torrance_pbr_maps".into()));
        let miss_out = convert(&missing_pbr, &mut st);
        assert_eq!(miss_out.summary["h3_lighting"]["pbr_maps"], json!(false));
    }
}
