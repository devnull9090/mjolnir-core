//! Cross-game MCC `.map` census and coverage auditor.
//!
//! Scans any directory tree of Halo cache files (`.map`) across Halo 1,
//! Halo 2, Halo 3, Halo: Reach, Halo 4, and Halo 2: Anniversary MP and
//! reports exact tag counts for bitmaps (format + unsupported + uninspected),
//! shader groups & options/templates, lights, skies/atmospheres, effects,
//! decals, animations (`jmad`/`antr`), devices, and sounds — directly from
//! shipped binary cache data without decompressing resource pixel pages.

use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::detect::{self, Build, Game, HEADER_PROBE};
use crate::{h1, h2, h3, h4, reach, Error};

/// Aggregate coverage report for one Halo engine family.
#[derive(Debug, Default, Serialize)]
pub struct GameCensus {
    pub maps_scanned: usize,
    pub maps_failed: Vec<String>,
    pub bitmap_tags: usize,
    pub bitmap_submaps: usize,
    pub bitmap_submaps_uninspected: usize,
    pub bitmap_formats: BTreeMap<String, usize>,
    pub unsupported_bitmap_formats: BTreeMap<String, usize>,
    pub bitmap_kinds: BTreeMap<String, usize>,
    pub shader_groups: BTreeMap<String, usize>,
    pub shader_details: BTreeMap<String, usize>,
    pub approximated_or_unhandled_shaders: BTreeMap<String, usize>,
    pub subsystem_tags: BTreeMap<String, usize>,
}

/// Top-level cross-game census output.
#[derive(Debug, Default, Serialize)]
pub struct CensusReport {
    pub root: String,
    pub total_files_seen: usize,
    pub skipped_resource_maps: usize,
    pub unreadable_files: Vec<String>,
    pub unidentified_maps: Vec<String>,
    pub games: BTreeMap<String, GameCensus>,
}

/// Trimmed 4CC tag groups tracked across all 6 Halo engines.
/// (`Group::name()` strips trailing spaces, so `"sky "`, `"fog "`, `"mat "`
/// normalize to `"sky"`, `"fog"`, `"mat"`.)
const SUBSYSTEM_GROUPS: &[&str] = &[
    "sbsp", "scnr", "sky", "skya", "atgf", "cfxs", "ligh", "effe", "ltvl", "prt3", "beam", "cntl",
    "lens", "deca", "decs", "dctr", "jmad", "antr", "mach", "ctrl", "lsnd", "snd!", "sbnk", "phmo",
    "fog", "fogg", "fpch", "weat", "wind", "rain",
];

fn map_stem_lower(path: &Path) -> String {
    path.file_stem()
        .and_then(|s| s.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default()
}

/// Resource-only companion containers that have no scenario cache header at all
/// (`bitmaps.map`, `sounds.map`, `loc.map`) or non-playable shared/menu maps
/// (`shared.map`, `single_player_shared.map`, `mainmenu.map`, `campaign.map`).
pub fn is_resource_only_map(path: &Path) -> bool {
    matches!(
        map_stem_lower(path).as_str(),
        "shared" | "single_player_shared" | "mainmenu" | "campaign" | "bitmaps" | "sounds" | "loc"
    )
}

fn is_headerless_resource_container(path: &Path) -> bool {
    matches!(map_stem_lower(path).as_str(), "bitmaps" | "sounds" | "loc")
}

fn is_skip_after_identify(path: &Path, game: Game) -> bool {
    let stem = map_stem_lower(path);
    match stem.as_str() {
        // Halo 2 `shared.map` and `single_player_shared.map` are full tag caches
        // holding shared weapons, vehicles, bipeds, bitmaps, and shaders — audit them!
        "shared" | "single_player_shared" => game != Game::Halo2,
        "mainmenu" | "campaign" => true,
        _ => false,
    }
}

fn collect_maps(root: &Path, out: &mut Vec<PathBuf>) {
    if root.is_file() {
        if root.extension().is_some_and(|e| e.eq_ignore_ascii_case("map")) {
            out.push(root.to_path_buf());
        }
        return;
    }
    let Ok(rd) = std::fs::read_dir(root) else {
        return;
    };
    let mut entries: Vec<PathBuf> = rd.filter_map(|e| e.ok().map(|e| e.path())).collect();
    entries.sort();
    for p in entries {
        if p.is_dir() {
            collect_maps(&p, out);
        } else if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("map")) {
            out.push(p);
        }
    }
}

fn inc(map: &mut BTreeMap<String, usize>, key: impl Into<String>) {
    *map.entry(key.into()).or_insert(0) += 1;
}

/// Record a tag group into `gc.subsystem_tags` if it is a tracked subsystem.
pub fn record_subsystem(gc: &mut GameCensus, group: &str) {
    let trimmed = group.trim();
    if SUBSYSTEM_GROUPS.contains(&trimmed) {
        inc(&mut gc.subsystem_tags, trimmed);
    }
}

fn kind_name(kind: u16) -> &'static str {
    match kind {
        0 => "2d",
        1 => "3d",
        2 => "cube",
        3 => "array",
        _ => "other",
    }
}

/// Returns `true` for Halo 4 / H2A MP actual shader/material groups (excluding
/// shader definition/template metadata like `rmdf`, `rmt2`, `rmop`, `rmbl`).
pub fn is_h4_shader_group(group: &str) -> bool {
    matches!(
        group.trim(),
        "mat" | "mats" | "rmla" | "rmsh" | "rmtr" | "rmhg" | "rmw" | "rmd" | "rmcs" | "rmfl" | "rmgl"
    )
}

/// Returns `true` when a Halo 3 `(category, option)` pair is still approximated
/// or unimplemented end-to-end across `h3::shader`, `ce_material_spec.py`, and
/// `build_ce_materials.py`.
///
/// End-to-end implemented & binary-proven in Batch 2:
/// - `albedo`: `rmsh` (`two_detail`, `detail_blend`, `three_detail_blend`,
///   `two_change_color`, `four_change_color`) and `rmd` (`change_color`)
/// - `parallax`: `simple`, `interpolated` (green channel `.g`, 1- & 2-step)
/// - `material_model`: `cook_torrance`, `cook_torrance_custom_cube`, `single_lobe_phong`
/// - `rmhg`: `overlay` (`additive`, `additive_detail`, `multiply`)
///
/// Honestly kept flagged:
/// - `cook_torrance_pbr_maps` (per-texel `material_texture`/`spec_tint_map` collapsed to scalar average)
/// - `cook_torrance_rim_fresnel` (rim Fresnel emitted as metadata, not yet evaluated in HLSL)
/// - `rmhg:soft_fade=on` (SceneDepth on translucent masters crashes the UE fork on load)
/// - `rmhg:albedo=detail_blend`, `rmhg:overlay=multiply_and_additive_detail`, `chameleon*`, `organism`, `hair`.
pub fn is_h3_option_approximated(group: &str, category: &str, option: &str) -> bool {
    match (group, category, option) {
        (
            _,
            "albedo",
            "chameleon" | "chameleon_masked" | "chameleon_albedo_masked",
        ) => true,
        ("rmhg", "albedo", "detail_blend") => true,
        (_, "parallax", o)
            if !matches!(o, "off" | "none" | "simple" | "interpolated" | "simple_detail") =>
        {
            true
        }
        (
            _,
            "material_model",
            "hair" | "organism",
        ) => true,
        ("rmhg", "overlay", o)
            if !matches!(o, "none" | "off" | "additive" | "additive_detail" | "multiply") =>
        {
            true
        }
        ("rmhg", "soft_fade", o) if o != "off" && o != "none" => true,
        (_, "wetness", o) if o != "default" && o != "simple" && o != "off" && o != "none" => true,
        _ => false,
    }
}

/// Returns `true` when a Halo 3 opaque scrolling texture track is wired through
/// `h3_scrolls` into the UE5 material masters.
fn is_h3_opaque_scroll_handled(group: &str, constant: &str) -> bool {
    match (group, constant) {
        (_, "base_map" | "self_illum_detail_map") => true,
        (
            "rmsh",
            "detail_map" | "detail_map2" | "bump_map" | "height_map" | "self_illum_map"
            | "alpha_map" | "change_color_map",
        ) => true,
        ("rmw", "wave_slope_array" | "foam_texture" | "foam_texture_detail") => true,
        _ => false,
    }
}

fn audit_h1(path: &Path, gc: &mut GameCensus) {
    let cache = match h1::Cache::open(path, None) {
        Ok(c) => c,
        Err(e) => {
            gc.maps_failed.push(format!("{}: {e}", path.display()));
            return;
        }
    };
    gc.maps_scanned += 1;
    for tag in &cache.map.tags {
        if tag.data_va == 0 {
            continue;
        }
        let g = tag.group.name();
        let gs = g.as_str();
        record_subsystem(gc, gs);
        if matches!(
            gs,
            "senv" | "soso" | "schi" | "scex" | "sotr" | "sgla" | "swat" | "smet" | "spla" | "sgen" | "shdr"
        ) {
            inc(&mut gc.shader_groups, gs);
        }
        if gs == "bitm" {
            gc.bitmap_tags += 1;
            for sub in h1::bitmap::submaps(&cache, tag.datum) {
                gc.bitmap_submaps += 1;
                inc(&mut gc.bitmap_kinds, kind_name(sub.kind));
                let fk = format!("{} ({})", h1::bitmap::format_name(sub.format), sub.format);
                inc(&mut gc.bitmap_formats, fk.clone());
                if !h1::bitmap::is_supported_format(sub.format) {
                    inc(&mut gc.unsupported_bitmap_formats, fk);
                }
            }
        }
    }
}

fn audit_h2(path: &Path, gc: &mut GameCensus) {
    // Open the standalone CacheFile directly (avoids redundantly re-inflating
    // `shared.map` 25 times; `shared.map` and `single_player_shared.map` are
    // audited once as first-class Halo 2 cache files).
    let file = match h2::CacheFile::open(path) {
        Ok(f) => f,
        Err(e) => {
            gc.maps_failed.push(format!("{}: {e}", path.display()));
            return;
        }
    };
    gc.maps_scanned += 1;
    for entry in &file.tags {
        if entry.datum == u32::MAX {
            continue;
        }
        let Some(at) = entry.address.and_then(|a| file.offset(a)) else {
            continue;
        };
        let g = entry.group.name();
        let gs = g.as_str();
        record_subsystem(gc, gs);
        if gs == "shad" || gs == "stem" {
            inc(&mut gc.shader_groups, gs);
        }
        let tag = h2::Tag {
            file: &file,
            entry,
            root: h2::Struct { file: &file, at },
        };
        if gs == "shad" {
            if at.checked_add(8).is_some_and(|end| end <= file.data.len()) {
                let tpl_name = if let Some(sr) = tag.root.tagref(0) {
                    file.entry(sr.datum)
                        .map(|e| e.name.rsplit('\\').next().unwrap_or(&e.name).to_string())
                        .unwrap_or_else(|| "missing_stem".into())
                } else {
                    "null_stem".into()
                };
                inc(&mut gc.shader_details, tpl_name.clone());
                let tpl = h2::render::template(&tpl_name);
                if tpl.fallback && tpl_name != "null_stem" && tpl_name != "missing_stem" {
                    inc(
                        &mut gc.approximated_or_unhandled_shaders,
                        format!("h2_fallback_template:{tpl_name}"),
                    );
                } else if tpl.approximated && tpl_name != "null_stem" && tpl_name != "missing_stem" {
                    inc(
                        &mut gc.approximated_or_unhandled_shaders,
                        format!("h2_approximated_template:{tpl_name}"),
                    );
                }
            }
        } else if gs == "bitm" {
            gc.bitmap_tags += 1;
            if at.checked_add(0x4C).is_some_and(|end| end <= file.data.len()) {
                for info in h2::bitmap::infos(&tag) {
                    gc.bitmap_submaps += 1;
                    inc(&mut gc.bitmap_kinds, kind_name(info.kind));
                    let fk = format!("{} ({})", h2::bitmap::format_name(info.format), info.format);
                    inc(&mut gc.bitmap_formats, fk.clone());
                    if !h2::bitmap::is_supported_format(info.format) {
                        inc(&mut gc.unsupported_bitmap_formats, fk);
                    }
                }
            }
        }
    }
}

fn audit_h3(path: &Path, gc: &mut GameCensus) {
    let cache = match h3::Cache::open(path, None) {
        Ok(c) => c,
        Err(e) => {
            gc.maps_failed.push(format!("{}: {e}", path.display()));
            return;
        }
    };
    gc.maps_scanned += 1;
    let entries: Vec<(u32, h3::Group)> = cache
        .map
        .tags
        .iter()
        .filter(|e| e.offset.is_some())
        .map(|e| (e.datum, e.group))
        .collect();
    for (datum, group) in entries {
        let g = group.name();
        let gs = g.as_str();
        record_subsystem(gc, gs);
        if h3::bitmap::is_render_method(group) {
            inc(&mut gc.shader_groups, gs);
            if let Some(tag) = cache.tag(datum) {
                if let Some(sh) = h3::bitmap::shader(&cache, &tag) {
                    inc(&mut gc.shader_details, format!("{gs}:blend_{}", sh.blend_mode));
                    for (cat, opt) in &sh.options {
                        let key = format!("{gs}:{cat}={opt}");
                        inc(&mut gc.shader_details, key.clone());
                        if is_h3_option_approximated(gs, cat, opt) {
                            inc(&mut gc.approximated_or_unhandled_shaders, key);
                        }
                    }
                    // Track remaining unhandled non-base scrolling UV animations on opaque shaders.
                    for anim in &sh.animations {
                        if matches!(anim.kind, 5 | 6)
                            && sh.blend_mode == 0
                            && !is_h3_opaque_scroll_handled(gs, &anim.constant)
                        {
                            inc(
                                &mut gc.approximated_or_unhandled_shaders,
                                format!("{gs}:opaque_scroll:{}", anim.constant),
                            );
                        }
                    }
                    if sh.blend_mode == 3
                        && gs == "rmsh"
                        && sh
                            .option("material_model")
                            .is_some_and(|m| m != "none" && m != "glass")
                    {
                        inc(&mut gc.approximated_or_unhandled_shaders, "rmsh:lit_alpha_blend_hard_cut");
                    }
                }
            }
        } else if gs == "bitm" {
            gc.bitmap_tags += 1;
            let count = cache.tag(datum).map(|t| h3::bitmap::infos(&t).len()).unwrap_or(0);
            for img in 0..count {
                gc.bitmap_submaps += 1;
                match h3::bitmap::describe_header(&cache, datum, img) {
                    Ok(desc) => {
                        inc(&mut gc.bitmap_kinds, kind_name(desc.kind as u16));
                        let fk = format!("{} (dxgi {})", h3::bitmap::dxgi_name(desc.dxgi), desc.dxgi);
                        inc(&mut gc.bitmap_formats, fk.clone());
                        if !h3::bitmap::is_supported_dxgi(desc.dxgi) {
                            inc(&mut gc.unsupported_bitmap_formats, fk);
                        }
                        if desc.kind == 1 {
                            inc(&mut gc.unsupported_bitmap_formats, "3d_texture (kind 1)");
                        }
                    }
                    Err(_) => {
                        gc.bitmap_submaps_uninspected += 1;
                    }
                }
            }
        }
    }
}

fn audit_reach(path: &Path, gc: &mut GameCensus) {
    let cache = match reach::Cache::open(path, None) {
        Ok(c) => c,
        Err(e) => {
            gc.maps_failed.push(format!("{}: {e}", path.display()));
            return;
        }
    };
    gc.maps_scanned += 1;
    let entries: Vec<(u32, reach::Group)> = cache
        .map
        .tags
        .iter()
        .filter(|e| e.offset.is_some())
        .map(|e| (e.datum, e.group))
        .collect();
    for (datum, group) in entries {
        let g = group.name();
        let gs = g.as_str();
        record_subsystem(gc, gs);
        if reach::shader::is_render_method(group) {
            inc(&mut gc.shader_groups, gs);
            if let Some(info) = reach::shader::read_shader(&cache.map, datum) {
                inc(&mut gc.shader_details, format!("{gs}:textures={}", info.textures.len()));
            }
        } else if gs == "bitm" {
            gc.bitmap_tags += 1;
            let subs = reach::bitmap::submaps(&cache.map, datum);
            for sub in subs {
                gc.bitmap_submaps += 1;
                inc(&mut gc.bitmap_kinds, kind_name(sub.kind));
                match sub.resource_index.map(|r| reach::bitmap::read_resource_descriptor(&cache, r)) {
                    Some(Ok(desc)) => {
                        let fk = format!("{} (dxgi {})", h3::bitmap::dxgi_name(desc.dxgi_format), desc.dxgi_format);
                        inc(&mut gc.bitmap_formats, fk.clone());
                        if !reach::bitmap::is_supported_dxgi(desc.dxgi_format) {
                            inc(&mut gc.unsupported_bitmap_formats, fk);
                        }
                    }
                    _ => {
                        gc.bitmap_submaps_uninspected += 1;
                    }
                }
            }
        }
    }
}

fn audit_h4(path: &Path, gc: &mut GameCensus) {
    let cache = match h4::Cache::open(path, None) {
        Ok(c) => c,
        Err(e) => {
            gc.maps_failed.push(format!("{}: {e}", path.display()));
            return;
        }
    };
    gc.maps_scanned += 1;
    let entries: Vec<(u32, h4::Group)> = cache
        .map
        .tags
        .iter()
        .filter(|e| e.offset.is_some())
        .map(|e| (e.datum, e.group))
        .collect();
    for (datum, group) in entries {
        let g = group.name();
        let gs = g.as_str();
        record_subsystem(gc, gs);
        if is_h4_shader_group(gs) {
            inc(&mut gc.shader_groups, gs);
        } else if gs == "bitm" {
            gc.bitmap_tags += 1;
            match h4::bitmap::submaps(&cache.map, datum) {
                Ok(subs) => {
                    for sub in subs {
                        gc.bitmap_submaps += 1;
                        match h4::bitmap::inspect_interop(&cache, datum, sub.index) {
                            Ok((_res_idx, interop)) => {
                                inc(&mut gc.bitmap_kinds, kind_name(interop.kind as u16));
                                let fk = format!(
                                    "{} (dxgi {})",
                                    h3::bitmap::dxgi_name(interop.dxgi_format),
                                    interop.dxgi_format
                                );
                                inc(&mut gc.bitmap_formats, fk.clone());
                                if !h4::bitmap::is_supported_dxgi(interop.dxgi_format) {
                                    inc(&mut gc.unsupported_bitmap_formats, fk);
                                }
                            }
                            Err(_) => {
                                gc.bitmap_submaps_uninspected += 1;
                            }
                        }
                    }
                }
                Err(_) => {
                    gc.bitmap_submaps_uninspected += 1;
                }
            }
        }
    }
}

/// Run a full cross-game census over all `.map` files under `root`.
///
/// If `game_filter` is `Some(slug)` (e.g. `"halo3"`), only maps matching that
/// game slug are deeply audited. Returns `Err` if `root` does not exist.
pub fn run_census(root: &Path, game_filter: Option<&str>) -> Result<CensusReport, Error> {
    if !root.exists() {
        return Err(Error::Io(
            root.to_path_buf(),
            std::io::Error::new(std::io::ErrorKind::NotFound, "census root does not exist"),
        ));
    }
    let mut report = CensusReport {
        root: root.display().to_string(),
        ..Default::default()
    };
    let mut files = Vec::new();
    collect_maps(root, &mut files);
    report.total_files_seen = files.len();

    for path in files {
        if is_headerless_resource_container(&path) {
            report.skipped_resource_maps += 1;
            continue;
        }
        let meta = match std::fs::metadata(&path) {
            Ok(m) => m,
            Err(e) => {
                report.unreadable_files.push(format!("{}: {e}", path.display()));
                continue;
            }
        };
        let mut head = Vec::with_capacity(HEADER_PROBE);
        let mut f = match std::fs::File::open(&path) {
            Ok(f) => f,
            Err(e) => {
                report.unreadable_files.push(format!("{}: {e}", path.display()));
                continue;
            }
        };
        if let Err(e) = f.by_ref().take(HEADER_PROBE as u64).read_to_end(&mut head) {
            report.unreadable_files.push(format!("{}: {e}", path.display()));
            continue;
        }
        let id = match detect::identify(&head, meta.len()) {
            Ok(id) => id,
            Err(_) => {
                report.unidentified_maps.push(path.display().to_string());
                continue;
            }
        };
        if is_skip_after_identify(&path, id.game) {
            report.skipped_resource_maps += 1;
            continue;
        }
        let slug = id.game.slug();
        if let Some(want) = game_filter {
            if !slug.eq_ignore_ascii_case(want) {
                continue;
            }
        }
        let gc = report.games.entry(slug.to_string()).or_default();
        match (id.game, id.build) {
            (Game::Halo1, _) => audit_h1(&path, gc),
            (Game::Halo2, Build::Mcc) => audit_h2(&path, gc),
            (Game::Halo3, Build::Mcc) => audit_h3(&path, gc),
            (Game::HaloReach, Build::Mcc) => audit_reach(&path, gc),
            (Game::Halo4 | Game::Halo2Anniversary, Build::Mcc) => audit_h4(&path, gc),
            _ => {
                gc.maps_failed.push(format!(
                    "{}: unsupported build {} {}",
                    path.display(),
                    id.game.slug(),
                    id.build.slug()
                ));
            }
        }
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn h3_approximated_option_classifier_flags_known_gaps_and_allows_supported() {
        // Still genuinely unimplemented / scalar-approximated / fork-unsafe:
        assert!(is_h3_option_approximated("rmsh", "albedo", "chameleon"));
        assert!(is_h3_option_approximated("rmsh", "albedo", "chameleon_masked"));
        assert!(is_h3_option_approximated("rmsh", "material_model", "organism"));
        assert!(is_h3_option_approximated("rmsh", "material_model", "hair"));
        assert!(!is_h3_option_approximated("rmsh", "material_model", "cook_torrance_pbr_maps"));
        assert!(!is_h3_option_approximated("rmsh", "material_model", "cook_torrance_rim_fresnel"));
        assert!(is_h3_option_approximated("rmhg", "soft_fade", "on"));
        assert!(is_h3_option_approximated("rmhg", "albedo", "detail_blend"));
        assert!(is_h3_option_approximated("rmhg", "overlay", "multiply_and_additive_detail"));
        // Binary-proven & wired end-to-end in Batch 1/2:
        assert!(!is_h3_option_approximated("rmsh", "albedo", "default"));
        assert!(!is_h3_option_approximated("rmsh", "albedo", "two_detail"));
        assert!(!is_h3_option_approximated("rmsh", "albedo", "detail_blend"));
        assert!(!is_h3_option_approximated("rmsh", "albedo", "three_detail_blend"));
        assert!(!is_h3_option_approximated("rmsh", "albedo", "four_change_color"));
        assert!(!is_h3_option_approximated("rmd", "albedo", "change_color"));
        assert!(!is_h3_option_approximated("rmsh", "parallax", "simple"));
        assert!(!is_h3_option_approximated("rmsh", "parallax", "interpolated"));
        assert!(!is_h3_option_approximated("rmsh", "material_model", "two_lobe_phong"));
        assert!(!is_h3_option_approximated("rmsh", "material_model", "cook_torrance"));
        assert!(!is_h3_option_approximated("rmsh", "material_model", "cook_torrance_custom_cube"));
        assert!(!is_h3_option_approximated("rmsh", "material_model", "single_lobe_phong"));
        assert!(!is_h3_option_approximated("rmhg", "overlay", "additive_detail"));
        assert!(!is_h3_option_approximated("rmhg", "overlay", "multiply"));
        assert!(is_h3_opaque_scroll_handled("rmsh", "detail_map"));
        assert!(is_h3_opaque_scroll_handled("rmsh", "bump_map"));
        assert!(is_h3_opaque_scroll_handled("rmw", "foam_texture"));
        assert!(!is_h3_opaque_scroll_handled("rmhg", "overlay_map"));
        assert!(!is_h3_opaque_scroll_handled("rmsh", "alpha_test_map"));
        assert!(!is_h3_opaque_scroll_handled("rmtr", "bump_map_m_2"));
    }

    #[test]
    fn resource_only_map_filter_skips_shared_containers_except_h2_shared() {
        assert!(is_resource_only_map(Path::new("halo3/maps/shared.map")));
        assert!(is_resource_only_map(Path::new("halo2/mainmenu.map")));
        assert!(!is_resource_only_map(Path::new("halo3/maps/riverworld.map")));
        assert!(!is_resource_only_map(Path::new("halo1/maps/bloodgulch.map")));
        assert!(!is_skip_after_identify(Path::new("halo2/shared.map"), Game::Halo2));
        assert!(!is_skip_after_identify(Path::new("halo2/single_player_shared.map"), Game::Halo2));
        assert!(is_skip_after_identify(Path::new("halo3/shared.map"), Game::Halo3));
        assert!(is_skip_after_identify(Path::new("halo2/mainmenu.map"), Game::Halo2));
    }

    #[test]
    fn subsystem_and_h4_shader_group_matching_handles_trimmed_fourccs() {
        let mut gc = GameCensus::default();
        for g in ["sky", "sky ", "fog", "fog ", "sbsp", "antr", "fogg", "atgf", "jmad", "ligh"] {
            record_subsystem(&mut gc, g);
        }
        assert_eq!(gc.subsystem_tags.get("sky"), Some(&2));
        assert_eq!(gc.subsystem_tags.get("fog"), Some(&2));
        assert_eq!(gc.subsystem_tags.get("sbsp"), Some(&1));
        assert_eq!(gc.subsystem_tags.get("antr"), Some(&1));
        assert_eq!(gc.subsystem_tags.get("fogg"), Some(&1));
        assert_eq!(gc.subsystem_tags.get("atgf"), Some(&1));

        assert!(is_h4_shader_group("mat"));
        assert!(is_h4_shader_group("mat "));
        assert!(is_h4_shader_group("mats"));
        assert!(is_h4_shader_group("rmla"));
        assert!(!is_h4_shader_group("rmdf"));
        assert!(!is_h4_shader_group("rmt2"));
        assert!(!is_h4_shader_group("rmop"));
        assert!(!is_h4_shader_group("rmbl"));
    }

    #[test]
    fn supported_bitmap_format_helpers_match_engine_decoders() {
        // Halo 1
        for f in [0u16, 1, 2, 3, 6, 8, 9, 10, 11, 14, 15, 16, 17] {
            assert!(h1::bitmap::is_supported_format(f), "h1 format {f} should be supported");
        }
        assert!(!h1::bitmap::is_supported_format(99));

        // Halo 2
        for f in [0u16, 1, 2, 3, 6, 8, 9, 10, 11, 14, 15, 16, 22, 23] {
            assert!(h2::bitmap::is_supported_format(f), "h2 format {f} should be supported");
        }
        assert!(!h2::bitmap::is_supported_format(17));
        assert!(!h2::bitmap::is_supported_format(99));

        // Halo 3 DXGI
        for d in [10u32, 28, 29, 49, 51, 56, 61, 65, 71, 72, 74, 75, 77, 78, 80, 81, 83, 84, 85, 86, 87, 88, 91, 93, 95, 96, 98, 99, 115] {
            assert!(h3::bitmap::is_supported_dxgi(d), "h3 dxgi {d} should be supported");
        }
        assert!(!h3::bitmap::is_supported_dxgi(2));

        // Reach & Gen 4 DXGI (all 36 supported MCC DXGI format IDs)
        for d in [
            2u32, 10, 11, 13, 24, 28, 29, 31, 35, 49, 51, 54, 56, 61, 65, 71, 72, 74, 75, 77, 78,
            80, 81, 83, 84, 85, 86, 87, 88, 91, 93, 95, 96, 98, 99, 115,
        ] {
            assert!(reach::bitmap::is_supported_dxgi(d), "reach dxgi {d} should be supported");
            assert!(h4::bitmap::is_supported_dxgi(d), "h4 dxgi {d} should be supported");
        }
        assert!(!reach::bitmap::is_supported_dxgi(999));
        assert!(!h4::bitmap::is_supported_dxgi(999));
    }

    #[test]
    fn run_census_rejects_missing_root_path() {
        let err = run_census(Path::new("nonexistent_mcc_root_dir_12345"), None);
        assert!(err.is_err());
    }
}
