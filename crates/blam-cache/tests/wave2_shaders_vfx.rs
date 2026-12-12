//! Wave 2 Track E verification tests (`G5.2`, `G5.3`, `G5.4`, `G6.2`):
//! Gen 4 typed material roles & lightmap UV transforms, Reach/Gen 4 atmosphere &
//! Dual-VMF metadata + HLSL include, remaining H2/H3 shader options, and Reach/H4
//! VFX descriptors (`effe`, `prt3`, `beam`, `cntl`, `ltvl`).

use std::path::PathBuf;

use blam_cache::h2;
use blam_cache::h3;
use blam_cache::h4::{self, atmosphere as h4_atmo, effect as h4_fx, material as h4_mat};
use blam_cache::reach::{self, atmosphere as reach_atmo, effect as reach_fx, shader as reach_shader};

fn write_u16(b: &mut [u8], o: usize, v: u16) {
    b[o..o + 2].copy_from_slice(&v.to_le_bytes());
}

fn write_u32(b: &mut [u8], o: usize, v: u32) {
    b[o..o + 4].copy_from_slice(&v.to_le_bytes());
}

fn write_u64(b: &mut [u8], o: usize, v: u64) {
    b[o..o + 8].copy_from_slice(&v.to_le_bytes());
}

fn write_f32(b: &mut [u8], o: usize, v: f32) {
    write_u32(b, o, v.to_bits());
}

fn write_group_le(b: &mut [u8], o: usize, grp: &[u8; 4]) {
    let raw = [grp[3], grp[2], grp[1], grp[0]];
    b[o..o + 4].copy_from_slice(&raw);
}

fn write_tagref(b: &mut [u8], o: usize, grp: &[u8; 4], datum: u32) {
    write_group_le(b, o, grp);
    write_u32(b, o + 12, datum);
}

struct SynthCacheBuilder {
    img: Vec<u8>,
    tag_off: usize,
    vbase: u64,
    pbase: u64,
    next_tag_data: usize,
    groups: Vec<[u8; 4]>,
    tags: Vec<(usize, u16, usize, String)>,
}

impl SynthCacheBuilder {
    fn new(header_size: usize, is_h4: bool) -> Self {
        let debug_off = header_size;
        let debug_sz = 0x2000usize;
        let res_off = debug_off + debug_sz;
        let res_sz = 0x1000usize;
        let tag_off = res_off + res_sz;
        let tag_sz = 0x1_0000usize;
        let total = tag_off + tag_sz;
        let mut img = vec![0u8; total];

        let vbase: u64 = 0x1_C000_0000;
        let pbase: u64 = 0x1_8000_0000 - (tag_sz as u64);

        img[0..4].copy_from_slice(b"daeh");
        write_u32(&mut img, 0x04, 13);
        write_u32(&mut img, 0x08, total as u32);
        img[0x0C] = if is_h4 { 3 } else { 6 };

        if is_h4 {
            write_u64(&mut img, 0x2D8, vbase);
            write_u64(&mut img, 0x2E0, vbase);
            write_u32(&mut img, 0x4D4, debug_off as u32);
            write_u32(&mut img, 0x4D8, debug_sz as u32);
            write_u32(&mut img, 0x4DC, res_off as u32);
            write_u32(&mut img, 0x4E0, res_sz as u32);
            write_u32(&mut img, 0x4E4, tag_off as u32);
            write_u32(&mut img, 0x4E8, tag_sz as u32);
        } else {
            write_u64(&mut img, 0x2E0, vbase);
            write_u64(&mut img, 0x2E8, vbase);
            write_u32(&mut img, 0x4DC, debug_off as u32);
            write_u32(&mut img, 0x4E0, debug_sz as u32);
            write_u32(&mut img, 0x4E4, res_off as u32);
            write_u32(&mut img, 0x4E8, res_sz as u32);
            write_u32(&mut img, 0x4EC, tag_off as u32);
            write_u32(&mut img, 0x4F0, tag_sz as u32);
        }

        Self {
            img,
            tag_off,
            vbase,
            pbase,
            next_tag_data: tag_off + 0x1400,
            groups: Vec::new(),
            tags: Vec::new(),
        }
    }

    fn ptr_for(&self, foff: usize) -> u32 {
        ((self.pbase + (foff - self.tag_off) as u64) >> 2) as u32
    }

    fn va_for(&self, foff: usize) -> u64 {
        self.vbase + (foff - self.tag_off) as u64
    }

    fn alloc(&mut self, bytes: usize) -> usize {
        let aligned = (self.next_tag_data + 15) & !15;
        assert!(aligned + bytes <= self.img.len(), "synthetic tag section full");
        self.next_tag_data = aligned + bytes;
        aligned
    }

    fn add_strings(&mut self, strings: &[&str]) {
        let debug_off = self.tag_off - 0x3000;
        let sid_buf_off = debug_off;
        let sid_idx_off = debug_off + 0x800;
        let sets_off = debug_off + 0xC00;
        let mut sc = 0usize;
        for (i, s) in strings.iter().enumerate() {
            write_u32(&mut self.img, sid_idx_off + i * 4, sc as u32);
            self.img[sid_buf_off + sc..sid_buf_off + sc + s.len()].copy_from_slice(s.as_bytes());
            sc += s.len() + 1;
        }
        write_u32(&mut self.img, sets_off, strings.len() as u32);
        write_u32(&mut self.img, 0x30, strings.len() as u32);
        write_u32(&mut self.img, 0x34, sid_buf_off as u32);
        write_u32(&mut self.img, 0x3C, sid_idx_off as u32);
        write_u32(&mut self.img, 0x40, 1);
        write_u32(&mut self.img, 0x44, sets_off as u32);
    }

    fn group_idx(&mut self, grp: &[u8; 4]) -> usize {
        if let Some(pos) = self.groups.iter().position(|g| g == grp) {
            return pos;
        }
        self.groups.push(*grp);
        self.groups.len() - 1
    }

    fn add_tag(&mut self, grp: &[u8; 4], name: &str, root_size: usize) -> (u32, usize) {
        let gi = self.group_idx(grp);
        let idx = self.tags.len();
        let stamp = (idx as u16).wrapping_add(1);
        let root = if root_size > 0 { self.alloc(root_size) } else { 0 };
        self.tags.push((gi, stamp, root, name.to_string()));
        let datum = ((stamp as u32) << 16) | (idx as u32);
        (datum, root)
    }

    fn write_block(&mut self, field_off: usize, count: u32, target_off: usize) {
        write_u32(&mut self.img, field_off, count);
        let p = if target_off > 0 { self.ptr_for(target_off) } else { 0 };
        write_u32(&mut self.img, field_off + 4, p);
    }

    fn finalize(mut self) -> Vec<u8> {
        let head = self.tag_off;
        let groups_at = head + 0x60;
        let inst_at = groups_at + self.groups.len() * 16 + 0x20;
        let debug_off = self.tag_off - 0x3000;
        let name_buf_off = debug_off + 0x1000;
        let name_idx_off = debug_off + 0x1C00;

        let groups_va = self.va_for(groups_at);
        let inst_va = self.va_for(inst_at);
        write_u32(&mut self.img, head, self.groups.len() as u32);
        write_u64(&mut self.img, head + 0x08, groups_va);
        write_u32(&mut self.img, head + 0x10, self.tags.len() as u32);
        write_u64(&mut self.img, head + 0x18, inst_va);
        self.img[head + 0x48..head + 0x4C].copy_from_slice(b"sgat");

        for (i, grp) in self.groups.iter().enumerate() {
            write_group_le(&mut self.img, groups_at + i * 16, grp);
        }

        let mut nc = 0usize;
        for (i, (gi, stamp, root, name)) in self.tags.iter().enumerate() {
            let e = inst_at + i * 8;
            write_u16(&mut self.img, e, *gi as u16);
            write_u16(&mut self.img, e + 2, *stamp);
            let p = if *root > 0 { self.ptr_for(*root) } else { 0 };
            write_u32(&mut self.img, e + 4, p);

            write_u32(&mut self.img, name_idx_off + i * 4, nc as u32);
            self.img[name_buf_off + nc..name_buf_off + nc + name.len()]
                .copy_from_slice(name.as_bytes());
            nc += name.len() + 1;
        }
        write_u32(&mut self.img, 0x20, self.tags.len() as u32);
        write_u32(&mut self.img, 0x24, name_buf_off as u32);
        write_u32(&mut self.img, 0x2C, name_idx_off as u32);

        self.img
    }
}

#[test]
fn g5_2_gen4_material_roles_uv_scroll_and_lightmap_xform() {
    let mut b = SynthCacheBuilder::new(h4::HEADER_SIZE, true);
    b.add_strings(&[
        "",
        "albedo_map",
        "normal_map",
        "control_map",
        "detail_map",
        "emissive_map",
    ]);

    let (d_alb, _) = b.add_tag(b"bitm", "environments\\forerunner_panel_diff", 0x10);
    let (d_nrm, _) = b.add_tag(b"bitm", "environments\\forerunner_panel_norm", 0x10);
    let (d_ctl, _) = b.add_tag(b"bitm", "environments\\forerunner_panel_ctrl", 0x10);
    let (d_det, _) = b.add_tag(b"bitm", "environments\\forerunner_panel_detail", 0x10);
    let (d_emi, _) = b.add_tag(b"bitm", "environments\\forerunner_panel_illum", 0x10);

    let (d_mats, mats_root) = b.add_tag(b"mats", "shaders\\material_shaders\\materials\\srf_pbr_forerunner", 0x60);
    let param_blk = b.alloc(5 * 0x34);
    for idx in 0..5usize {
        write_u32(&mut b.img, param_blk + idx * 0x34, (idx + 1) as u32);
    }
    b.write_block(mats_root + 0x34, 5, param_blk);

    let (d_mat, mat_root) = b.add_tag(b"mat ", "levels\\multi\\valhalla\\forerunner_trim", 0x40);
    write_tagref(&mut b.img, mat_root, b"mats", d_mats);

    let post = b.alloc(0x24);
    let tex_blk = b.alloc(5 * 0x18);
    let bitms = [d_alb, d_nrm, d_ctl, d_det, d_emi];
    for (idx, &bd) in bitms.iter().enumerate() {
        write_tagref(&mut b.img, tex_blk + idx * 0x18, b"bitm", bd);
        b.img[tex_blk + idx * 0x18 + 0x13] = idx as u8;
    }
    let f4_blk = b.alloc(5 * 0x10);
    for idx in 0..5 {
        let e = f4_blk + idx * 0x10;
        write_f32(&mut b.img, e, 2.0);
        write_f32(&mut b.img, e + 4, 2.0);
        write_f32(&mut b.img, e + 8, 0.25);
        write_f32(&mut b.img, e + 12, 0.0);
    }
    let sc_blk = b.alloc(2 * 4);
    write_f32(&mut b.img, sc_blk, 0.28); // roughness
    write_f32(&mut b.img, sc_blk + 4, 0.92); // metallic

    let anim_blk = b.alloc(0x0C);
    write_f32(&mut b.img, anim_blk, 0.15);
    write_f32(&mut b.img, anim_blk + 4, -0.05);

    b.write_block(post, 5, tex_blk);
    b.write_block(post + 0x0C, 5, f4_blk);
    b.write_block(post + 0x18, 2, sc_blk);
    b.write_block(post + 0x24, 1, anim_blk);
    b.write_block(mat_root + 0x1C, 1, post);

    // Lbsp with valid lightmap UV chart transform at +0xC8
    let (d_lbsp, lbsp_root) = b.add_tag(b"Lbsp", "levels\\multi\\valhalla\\valhalla_bsp01", 0xE0);
    let inst_blk = b.alloc(0x24);
    write_u16(&mut b.img, inst_blk, 0); // pixel map index 0
    write_u16(&mut b.img, inst_blk + 0x06, 16384); // ~0.25 scale u
    write_u16(&mut b.img, inst_blk + 0x08, 32768); // ~0.50 scale v
    write_u16(&mut b.img, inst_blk + 0x0A, 16384); // ~0.25 off u
    write_u16(&mut b.img, inst_blk + 0x0C, 0); // 0.0 off v
    b.write_block(lbsp_root + 0xC8, 1, inst_blk);

    let cache = h4::CacheFile::from_image(PathBuf::from("synth_h4.map"), b.finalize())
        .expect("load synth h4 cache");

    // Backwards-compatible parser still succeeds
    let info = h4_mat::parse_material(&cache, d_mat).expect("parse_material");
    assert_eq!(info.textures.len(), 5);
    let inv = h4_mat::inspect_materials(&cache);
    assert_eq!(inv.mat_count, 1);
    assert_eq!(inv.mats_count, 1);
    assert_eq!(inv.total_texture_bindings, 5);

    let lm_xf = h4_mat::extract_lightmap_uv_scale_offset(&cache, Some(d_lbsp), 0);
    assert!((lm_xf[0] - 0.25).abs() < 0.01);
    assert!((lm_xf[1] - 0.50).abs() < 0.01);
    assert!((lm_xf[2] - 0.25).abs() < 0.01);

    // Out-of-bounds instance falls back cleanly to identity
    assert_eq!(
        h4_mat::extract_lightmap_uv_scale_offset(&cache, Some(d_lbsp), 99),
        [1.0, 1.0, 0.0, 0.0]
    );

    let ir = h4_mat::parse_gen4_material_ir(&cache, d_mat, lm_xf).expect("parse_gen4_material_ir");
    assert_eq!(
        ir.albedo_map.as_deref(),
        Some("environments\\forerunner_panel_diff")
    );
    assert_eq!(
        ir.normal_map.as_deref(),
        Some("environments\\forerunner_panel_norm")
    );
    assert_eq!(
        ir.control_map.as_deref(),
        Some("environments\\forerunner_panel_ctrl")
    );
    assert_eq!(
        ir.detail_map.as_deref(),
        Some("environments\\forerunner_panel_detail")
    );
    assert_eq!(
        ir.emissive_map.as_deref(),
        Some("environments\\forerunner_panel_illum")
    );
    assert!((ir.roughness - 0.28).abs() < 1e-4);
    assert!((ir.metallic - 0.92).abs() < 1e-4);
    assert!(ir.emissive_intensity > 0.0);
    assert!((ir.uv_scroll[0] - 0.15).abs() < 1e-4);
    assert!((ir.uv_scroll[1] + 0.05).abs() < 1e-4);
    assert_eq!(ir.lightmap_uv_scale_offset, lm_xf);
}

#[test]
fn g5_3_dual_vmf_reach_flag_and_hlsl_include() {
    let mut b = SynthCacheBuilder::new(reach::cache::HEADER_SIZE, false);
    b.add_strings(&[""]);

    let (d_int, _) = b.add_tag(
        b"bitm",
        "levels\\test\\test_lightmap_dualvmf_pixel_intensity_dxt5",
        0x10,
    );
    let (d_dir, _) = b.add_tag(
        b"bitm",
        "levels\\test\\test_lightmap_dualvmf_pixel_direction_dxtn",
        0x10,
    );
    let (_, lbsp_root) = b.add_tag(b"Lbsp", "levels\\test\\test_lbsp", 0x40);
    write_tagref(&mut b.img, lbsp_root + 0x1C, b"bitm", d_dir);
    write_tagref(&mut b.img, lbsp_root + 0x2C, b"bitm", d_int);

    let (d_rmdf, _) = b.add_tag(b"rmdf", "shaders\\shader", 0x20);
    let (d_rmt2, _) = b.add_tag(b"rmt2", "shaders\\shader_templates\\_0", 0x80);

    let (d_surf, surf_root) = b.add_tag(b"rmsh", "levels\\test\\forerunner_floor", 0x50);
    write_tagref(&mut b.img, surf_root, b"rmdf", d_rmdf);
    let surf_post = b.alloc(0x84);
    write_tagref(&mut b.img, surf_post, b"rmt2", d_rmt2);
    b.write_block(surf_root + 0x38, 1, surf_post);

    let (d_sky, sky_root) = b.add_tag(b"rmsh", "levels\\test\\sky\\skydome", 0x50);
    write_tagref(&mut b.img, sky_root, b"rmdf", d_rmdf);

    let cache = reach::CacheFile::from_image(PathBuf::from("synth_reach.map"), b.finalize())
        .expect("load synth reach cache");

    let surf = reach_shader::read_shader(&cache, d_surf).expect("read surf rmsh");
    assert!(surf.dual_vmf);
    let meta = surf.dual_vmf_metadata.expect("dual_vmf_metadata");
    assert_eq!(meta.basis_count, 2);
    assert!(meta.intensity_bitmap.as_deref().unwrap().contains("intensity"));
    assert!(meta.direction_bitmap.as_deref().unwrap().contains("direction"));

    let sky = reach_shader::read_shader(&cache, d_sky).expect("read sky rmsh");
    assert!(!sky.dual_vmf);

    // Verify self-contained HLSL include exists and exposes required Dual-VMF entry points
    let ush_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../unreal/MJOLNIRMaterials/Scripts/dual_vmf_decode.ush");
    let ush = std::fs::read_to_string(&ush_path).expect("read dual_vmf_decode.ush");
    assert!(ush.contains("FDualVmfBasis"));
    assert!(ush.contains("DecodeDualVmfBasis("));
    assert!(ush.contains("EvaluateDualVmfLighting("));
    assert!(ush.contains("isfinite("));
}

#[test]
fn g5_3_reach_and_h4_atmosphere_ext_ir() {
    // Reach atmosphere
    let mut rb = SynthCacheBuilder::new(reach::cache::HEADER_SIZE, false);
    rb.add_strings(&[""]);
    let (d_patch, _) = rb.add_tag(b"bitm", "levels\\shared\\patchy_fog", 0x10);
    let (d_rain, _) = rb.add_tag(b"effe", "fx\\weather\\rain_light", 0x40);

    let (d_cfxs, cfxs_root) = rb.add_tag(b"cfxs", "levels\\test\\post_fx\\test", 0x80);
    write_f32(&mut rb.img, cfxs_root + 0x10, -1.25);
    write_f32(&mut rb.img, cfxs_root + 0x14, 0.75);
    write_f32(&mut rb.img, cfxs_root + 0x54, 0.45);

    let (d_atgf, atgf_root) = rb.add_tag(b"atgf", "levels\\test\\post_fx\\test", 0x30);
    write_tagref(&mut rb.img, atgf_root, b"bitm", d_patch);
    write_f32(&mut rb.img, atgf_root + 0x18, 0.02);

    let (_, fogg_root) = rb.add_tag(b"fogg", "levels\\test\\post_fx\\rain_fog", 0x90);
    write_f32(&mut rb.img, fogg_root + 0x0C, 12.0);
    write_f32(&mut rb.img, fogg_root + 0x10, 4200.0);
    write_f32(&mut rb.img, fogg_root + 0x14, 0.35);
    write_f32(&mut rb.img, fogg_root + 0x18, 420.0);
    write_f32(&mut rb.img, fogg_root + 0x1C, 0.2);
    write_f32(&mut rb.img, fogg_root + 0x20, 0.35);
    write_f32(&mut rb.img, fogg_root + 0x24, 0.4);
    write_f32(&mut rb.img, fogg_root + 0x3C, 0.25);
    write_f32(&mut rb.img, fogg_root + 0x40, 0.35);
    write_f32(&mut rb.img, fogg_root + 0x44, 0.45);
    write_f32(&mut rb.img, fogg_root + 0x58, 6.5);
    write_f32(&mut rb.img, fogg_root + 0x5C, 4.8);
    write_f32(&mut rb.img, fogg_root + 0x60, 3.0);

    let (d_skya, skya_root) = rb.add_tag(b"skya", "levels\\test\\post_fx\\sky_atmo", 0x40);
    let sky_set = rb.alloc(0xA4);
    write_f32(&mut rb.img, sky_set + 0x6C, -0.2);
    write_f32(&mut rb.img, sky_set + 0x70, -0.1);
    write_f32(&mut rb.img, sky_set + 0x74, 0.97);
    write_tagref(&mut rb.img, sky_set + 0x94, b"effe", d_rain);
    rb.write_block(skya_root + 0x2C, 1, sky_set);

    let (_, scnr_root) = rb.add_tag(b"scnr", "levels\\test\\test", 0x700);
    write_tagref(&mut rb.img, scnr_root + 0x6A8, b"cfxs", d_cfxs);
    write_tagref(&mut rb.img, scnr_root + 0x6D8, b"skya", d_skya);
    write_tagref(&mut rb.img, scnr_root + 0x6E8, b"atgf", d_atgf);

    let r_cache = reach::CacheFile::from_image(PathBuf::from("reach_atmo.map"), rb.finalize())
        .expect("reach atmo cache");
    let r_info = reach_atmo::extract_atmosphere(&r_cache).expect("reach atmosphere");
    assert_eq!(r_info.weather_effect.as_deref(), Some("fx\\weather\\rain_light"));
    assert_eq!(r_info.patchy_fog_bitmap.as_deref(), Some("levels\\shared\\patchy_fog"));
    assert!(r_info.sun_direction.is_some());
    let r_ir = r_info.to_ir();
    assert_eq!(r_ir.sky_fog_base_height_wu, Some(12.0));
    assert_eq!(r_ir.sky_fog_height_wu, Some(4200.0));
    assert_eq!(r_ir.sky_fog_thickness, Some(0.35));
    assert_eq!(r_ir.sky_fog_distance_wu, Some(420.0));
    assert!((r_info.fog_max_wu - 420.0).abs() < 1e-4);
    assert!((r_ir.fog_density - 0.35).abs() < 1e-4);
    assert!((r_ir.exposure_min + 1.25).abs() < 1e-4);
    assert!((r_ir.bloom_intensity - 0.45).abs() < 1e-4);
    assert!((r_ir.rayleigh_scatter[0] - 6.5).abs() < 1e-4);

    // Gen 4 atmosphere
    let mut hb = SynthCacheBuilder::new(h4::HEADER_SIZE, true);
    hb.add_strings(&[""]);
    let (h_lut, _) = hb.add_tag(b"bitm", "environments\\shared\\valhalla_lut", 0x10);
    let (h_cfxs, h_cfxs_root) = hb.add_tag(b"cfxs", "levels\\multi\\valhalla\\valhalla", 0x100);
    write_f32(&mut hb.img, h_cfxs_root + 0x10, -2.0);
    write_f32(&mut hb.img, h_cfxs_root + 0x14, 1.0);
    write_f32(&mut hb.img, h_cfxs_root + 0x44, 0.15);
    write_f32(&mut hb.img, h_cfxs_root + 0x54, 0.15);
    write_f32(&mut hb.img, h_cfxs_root + 0x5C, 1.25);
    write_tagref(&mut hb.img, h_cfxs_root + 0xF0, b"bitm", h_lut);

    let (h_atgf, h_atgf_root) = hb.add_tag(b"atgf", "levels\\multi\\valhalla\\valhalla", 0x30);
    write_f32(&mut hb.img, h_atgf_root + 0x1C, 20.0);

    let (_, h_fogg_root) = hb.add_tag(b"fogg", "levels\\multi\\valhalla\\valhalla_fog", 0xE0);
    write_f32(&mut hb.img, h_fogg_root + 0x0C, 3.0);
    write_f32(&mut hb.img, h_fogg_root + 0x14, 1.0);
    write_f32(&mut hb.img, h_fogg_root + 0x18, 0.52);
    write_f32(&mut hb.img, h_fogg_root + 0x1C, 0.66);
    write_f32(&mut hb.img, h_fogg_root + 0x20, 0.64);
    write_f32(&mut hb.img, h_fogg_root + 0x34, 8.0);
    write_f32(&mut hb.img, h_fogg_root + 0x38, 30.0);
    write_f32(&mut hb.img, h_fogg_root + 0x3C, 0.6);
    write_f32(&mut hb.img, h_fogg_root + 0x40, 120.0);
    write_f32(&mut hb.img, h_fogg_root + 0x44, 0.422);
    write_f32(&mut hb.img, h_fogg_root + 0x48, 0.919);
    write_f32(&mut hb.img, h_fogg_root + 0x4C, 1.854);
    write_f32(&mut hb.img, h_fogg_root + 0xB8, 3.8);
    write_f32(&mut hb.img, h_fogg_root + 0xBC, 4.1);
    write_f32(&mut hb.img, h_fogg_root + 0xC0, 2.2);

    let (_, h_scnr_root) = hb.add_tag(b"scnr", "levels\\multi\\valhalla\\z11_valhalla", 0x760);
    write_tagref(&mut hb.img, h_scnr_root + 0x70C, b"cfxs", h_cfxs);
    write_tagref(&mut hb.img, h_scnr_root + 0x73C, b"atgf", h_atgf);

    let h_cache = h4::CacheFile::from_image(PathBuf::from("h4_atmo.map"), hb.finalize())
        .expect("h4 atmo cache");
    let h_info = h4_atmo::extract_atmosphere(&h_cache).expect("h4 atmosphere");
    assert_eq!(
        h_info.color_grading_bitmap.as_deref(),
        Some("environments\\shared\\valhalla_lut")
    );
    let h_ir = h_info.to_ir();
    assert!((h_ir.fog_start_wu - 3.0).abs() < 1e-4);
    assert!((h_ir.fog_density - 1.0).abs() < 1e-4);
    assert!((h_ir.fog_color[1] - 0.66).abs() < 1e-4);
    assert!((h_ir.rayleigh_scatter[0] - 3.8).abs() < 1e-4);
    assert!((h_ir.sky_fog_color.unwrap()[2] - 1.854).abs() < 1e-3);
    assert!((h_ir.sky_fog_thickness.unwrap() - 0.6).abs() < 1e-4);
    assert!((h_ir.sky_fog_distance_wu.unwrap() - 120.0).abs() < 1e-4);
    assert!((h_ir.bloom_gain.unwrap() - 1.25).abs() < 1e-4);
    assert!((h_ir.bloom_inherent.unwrap() - 0.15).abs() < 1e-4);
}

#[test]
fn g5_4_h3_and_h2_specialized_shader_options() {
    // H2 specialized templates preserve template classification & slot tables
    for name in [
        "plasma_mask_offset",
        "plasma_shield",
        "plasma_shield_change_color",
        "overshield",
        "emblem_flag",
        "active_camo_opaque",
        "scope",
        "meter_active_camo",
        "waypoint_emblem",
    ] {
        let tpl = h2::render::template(name);
        assert!(!tpl.approximated && !tpl.fallback, "{name} should be wired without approximation");
        assert!(!tpl.slots.is_empty(), "{name} should expose slots");
    }

    // H3 Cook-Torrance & render method group helpers
    assert!(h3::shader::cook_torrance_phong_power(0.25) > 4.0);
    assert!(h3::bitmap::is_render_method(h2::Group::new(b"rmsh")));
    assert!(h3::bitmap::is_render_method(h2::Group::new(b"rmhg")));
}

#[test]
fn g6_2_reach_and_h4_effect_extractors_and_bounds() {
    // Reach VFX descriptors
    let mut rb = SynthCacheBuilder::new(reach::cache::HEADER_SIZE, false);
    rb.add_strings(&[""]);
    let (d_spr, _) = rb.add_tag(b"bitm", "fx\\bitmaps\\sparks", 0x10);
    let (d_rmdf, _) = rb.add_tag(b"rmdf", "shaders\\particle", 0x10);

    let (d_prt, prt_root) = rb.add_tag(b"prt3", "fx\\particles\\sparks\\spark_long", 0x80);
    write_tagref(&mut rb.img, prt_root + 0x40, b"rmdf", d_rmdf);
    write_f32(&mut rb.img, prt_root + 0x34, 1.5);
    write_tagref(&mut rb.img, prt_root + 0x50, b"bitm", d_spr);

    let (_, beam_root) = rb.add_tag(b"beam", "fx\\teleporter_beam", 0x60);
    write_tagref(&mut rb.img, beam_root + 0x10, b"rmdf", d_rmdf);

    let (_, cntl_root) = rb.add_tag(b"cntl", "fx\\energy_ribbon_contrail", 0x60);
    write_tagref(&mut rb.img, cntl_root + 0x10, b"rmdf", d_rmdf);

    let (_, ltvl_root) = rb.add_tag(b"ltvl", "fx\\lens_flare_sun", 0x60);
    write_tagref(&mut rb.img, ltvl_root + 0x20, b"bitm", d_spr);

    let (d_effe, effe_root) = rb.add_tag(b"effe", "fx\\waterfall\\cascade_splash", 0x50);
    let ev = rb.alloc(0x6C);
    let part = rb.alloc(0x70);
    write_tagref(&mut rb.img, part + 0x04, b"prt3", d_prt);
    rb.write_block(ev + 0x34, 1, part);
    rb.write_block(effe_root + 0x2C, 1, ev);

    // Crafted oversized block count must not panic or OOM
    let (d_bad_effe, bad_root) = rb.add_tag(b"effe", "fx\\crafted_oom", 0x50);
    rb.write_block(bad_root + 0x2C, u32::MAX, ev);

    let r_cache = reach::CacheFile::from_image(PathBuf::from("reach_vfx.map"), rb.finalize())
        .expect("reach vfx cache");
    let effe_desc = reach_fx::parse_effect(&r_cache, d_effe).expect("parse reach effe");
    assert_eq!(effe_desc.suggested_niagara, "NS_CE_Waterfall");
    assert_eq!(effe_desc.part_count, 1);
    assert_eq!(effe_desc.parts[0].group, "prt3");

    let bad_desc = reach_fx::parse_effect(&r_cache, d_bad_effe).expect("safe crafted effe");
    assert_eq!(bad_desc.part_count, 0);

    let r_hints = reach_fx::collect_vfx_hints(&r_cache);
    assert!(r_hints.iter().any(|h| h.suggested_niagara.as_deref() == Some("NS_CE_TeleporterBeam")));
    assert!(r_hints.iter().any(|h| h.suggested_niagara.as_deref() == Some("NS_CE_EnergyRibbon")));
    assert!(r_hints.iter().any(|h| h.suggested_niagara.as_deref() == Some("NS_CE_LensFlare")));
    assert!(r_hints.iter().any(|h| h.suggested_niagara.as_deref() == Some("NS_CE_Sparks")));

    // Gen 4 VFX descriptors
    let mut hb = SynthCacheBuilder::new(h4::HEADER_SIZE, true);
    hb.add_strings(&[""]);
    let (h_mats, _) = hb.add_tag(b"mats", "shaders\\material_shaders\\fx\\particle_plasma", 0x10);
    let (h_prt, h_prt_root) = hb.add_tag(b"prt3", "environments\\valhalla\\discharge_crackle", 0x80);
    write_tagref(&mut hb.img, h_prt_root + 0x40, b"mats", h_mats);
    let (h_effe, h_effe_root) = hb.add_tag(b"effe", "environments\\valhalla\\valhalla_tower_beam", 0x60);
    let h_ev = hb.alloc(0x44);
    let h_part = hb.alloc(0x7C);
    write_tagref(&mut hb.img, h_part + 0x04, b"prt3", h_prt);
    hb.write_block(h_ev + 0x38, 1, h_part);
    hb.write_block(h_effe_root + 0x34, 1, h_ev);

    let h_cache = h4::CacheFile::from_image(PathBuf::from("h4_vfx.map"), hb.finalize())
        .expect("h4 vfx cache");
    let h_desc = h4_fx::parse_effect(&h_cache, h_effe).expect("parse h4 effe");
    assert_eq!(h_desc.suggested_niagara, "NS_CE_TeleporterBeam");
    assert_eq!(h_desc.part_count, 1);
    let h_hints = h4_fx::collect_vfx_hints(&h_cache);
    assert!(h_hints.iter().any(|h| h.suggested_niagara.as_deref() == Some("NS_CE_Sparks")));
}
