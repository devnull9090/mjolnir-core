//! Unit, adversarial, and live MCC integration tests for the shared Gen 4
//! (`Halo 4` + `H2A MP`) cache reader in `blam_cache::h4`.

use std::io::Write;
use std::path::{Path, PathBuf};

use blam_cache::detect::Game;
use blam_cache::h4::{bitmap, material, scenario, Cache, CacheFile, Group, HEADER_SIZE};
use flate2::write::DeflateEncoder;
use flate2::Compression;

fn put_u16(buf: &mut [u8], o: usize, v: u16) {
    buf[o..o + 2].copy_from_slice(&v.to_le_bytes());
}
fn put_i16(buf: &mut [u8], o: usize, v: i16) {
    buf[o..o + 2].copy_from_slice(&v.to_le_bytes());
}
fn put_u32(buf: &mut [u8], o: usize, v: u32) {
    buf[o..o + 4].copy_from_slice(&v.to_le_bytes());
}
fn put_u64(buf: &mut [u8], o: usize, v: u64) {
    buf[o..o + 8].copy_from_slice(&v.to_le_bytes());
}
fn put_f32(buf: &mut [u8], o: usize, v: f32) {
    buf[o..o + 4].copy_from_slice(&v.to_le_bytes());
}
fn put_str(buf: &mut [u8], o: usize, s: &str) {
    buf[o..o + s.len()].copy_from_slice(s.as_bytes());
    buf[o + s.len()] = 0;
}

/// Build a self-contained synthetic Gen 4 MCC cache image (`game_byte` = `3` for
/// Halo 4 or `4` for H2A MP) containing `play`, `zone`, `bitm`, `mats`, `mat `,
/// `sbsp`, `scnr`, `sbnk`, `hsdt`, and `hscn` tags plus a DEFLATE-compressed
/// `Tertiary` 2x2 BGRA8 bitmap page (leaving `Primary` unpopulated to prove
/// lazy tier inflation).
fn build_synthetic_gen4(game_byte: u8, zip_bomb: bool, huge_uncompressed: bool, bad_tag_count: bool) -> Vec<u8> {
    let debug_off: usize = HEADER_SIZE;
    let debug_sz: usize = 0x1000;
    let res_off: usize = debug_off + debug_sz;
    let res_sz: usize = 0x2000;
    let tag_off: usize = res_off + res_sz;
    let tag_sz: usize = 0x8000;
    let total = tag_off + tag_sz;
    let mut img = vec![0u8; total];

    let vbase: u64 = 0x1_C000_0000;
    let pbase: u64 = 0x1_8000_0000 - (tag_sz as u64);
    let ptr_for = |foff: usize| -> u32 {
        let rel = (foff - tag_off) as u64;
        ((pbase + rel) >> 2) as u32
    };
    let va_for = |foff: usize| -> u64 { vbase + (foff - tag_off) as u64 };

    // Header
    img[0..4].copy_from_slice(b"daeh");
    put_u32(&mut img, 0x04, 13);
    put_u32(&mut img, 0x08, total as u32);
    img[0x0C] = game_byte;
    img[0x0D] = 0x02;
    put_str(&mut img, 0x98, "Synthetic Gen4 Build");
    put_str(&mut img, 0xB8, if game_byte == 4 { "synth_h2a" } else { "synth_h4" });
    put_str(&mut img, 0xD8, "levels\\multi\\synth\\synth");
    put_u64(&mut img, 0x2D8, vbase);
    put_u64(&mut img, 0x2E0, va_for(tag_off));
    // Section masks (all 0) & section table (debug, resource, tag, loc)
    put_u32(&mut img, 0x4D4, debug_off as u32);
    put_u32(&mut img, 0x4D8, debug_sz as u32);
    put_u32(&mut img, 0x4DC, res_off as u32);
    put_u32(&mut img, 0x4E0, res_sz as u32);
    put_u32(&mut img, 0x4E4, tag_off as u32);
    put_u32(&mut img, 0x4E8, tag_sz as u32);
    img[HEADER_SIZE - 4..HEADER_SIZE].copy_from_slice(b"toof");

    // 10 tag groups & 10 tags:
    // 0: play, 1: zone, 2: bitm, 3: mats, 4: mat , 5: sbsp, 6: scen, 7: scnr, 8: sbnk, 9: hsdt
    let groups: [&[u8; 4]; 10] = [
        b"play", b"zone", b"bitm", b"mats", b"mat ", b"sbsp", b"scen", b"scnr", b"sbnk", b"hsdt",
    ];
    let names = [
        "layout",
        "gestalt",
        "textures\\test_albedo",
        "shaders\\srf_test",
        "materials\\test_mat",
        "levels\\synth\\bsp01",
        "objects\\crate_test",
        "levels\\multi\\synth\\synth",
        "sound\\soundbanks\\test_bank",
        "globals\\script_data",
    ];

    // Debug section: tag names table (buf @ debug_off, index @ debug_off + 0x400)
    let name_buf_off = debug_off;
    let name_idx_off = debug_off + 0x400;
    let mut cursor = 0usize;
    for (i, n) in names.iter().enumerate() {
        put_u32(&mut img, name_idx_off + i * 4, cursor as u32);
        put_str(&mut img, name_buf_off + cursor, n);
        cursor += n.len() + 1;
    }
    put_u32(&mut img, 0x20, names.len() as u32);
    put_u32(&mut img, 0x24, name_buf_off as u32);
    put_u32(&mut img, 0x28, cursor as u32);
    put_u32(&mut img, 0x2C, name_idx_off as u32);

    // Resource page: 2x2 BGRA8 pixel data = 16 bytes
    let raw_pixels: [u8; 16] = [
        10, 20, 30, 255, // px0 -> RGBA (30,20,10,255)
        40, 50, 60, 128, // px1 -> RGBA (60,50,40,128)
        70, 80, 90, 200, // px2 -> RGBA (90,80,70,200)
        100, 110, 120, 255, // px3 -> RGBA (120,110,100,255)
    ];
    let payload: Vec<u8> = if zip_bomb { vec![0xAA; 1024] } else { raw_pixels.to_vec() };
    let mut enc = DeflateEncoder::new(Vec::new(), Compression::default());
    enc.write_all(&payload).unwrap();
    let comp = enc.finish().unwrap();
    img[res_off..res_off + comp.len()].copy_from_slice(&comp);

    // Tag section layout
    let ih_off = tag_off;
    let groups_off = tag_off + 0x100;
    let inst_off = tag_off + 0x200;
    let play_off = tag_off + 0x400;
    let pages_off = tag_off + 0x500;
    let segs_off = tag_off + 0x600;
    let zone_off = tag_off + 0x700;
    let zres_off = tag_off + 0x900;
    let fixups_off = tag_off + 0xA00;
    let ctrl_offs_off = tag_off + 0xA40;
    let ctrl_blob_off = tag_off + 0xB00;
    let bitm_off = tag_off + 0xD00;
    let bitm_sub_off = tag_off + 0xE00;
    let bitm_hw_off = tag_off + 0xE80;
    let mats_off = tag_off + 0xF00;
    let mat_off = tag_off + 0x1000;
    let mat_post_off = tag_off + 0x1100;
    let mat_tex_off = tag_off + 0x1200;
    let mat_fc_off = tag_off + 0x1280;
    let sbsp_off = tag_off + 0x1400;
    let scen_off = tag_off + 0x1600;
    let scnr_off = tag_off + 0x1800;
    let scnr_bsps_off = tag_off + 0x1C00;
    let scnr_pal_off = tag_off + 0x1E00;
    let scnr_place_off = tag_off + 0x2000;
    let sbnk_off = tag_off + 0x2600;
    let hsdt_off = tag_off + 0x2700;
    let hsdt_dummy_off = tag_off + 0x2800;

    // sgat index header
    put_u32(&mut img, ih_off, groups.len() as u32);
    put_u64(&mut img, ih_off + 0x08, va_for(groups_off));
    put_u32(
        &mut img,
        ih_off + 0x10,
        if bad_tag_count { 0x1_0001 } else { names.len() as u32 },
    );
    put_u64(&mut img, ih_off + 0x18, va_for(inst_off));
    img[ih_off + 0x48..ih_off + 0x4C].copy_from_slice(b"sgat");

    for (i, g) in groups.iter().enumerate() {
        put_u32(&mut img, groups_off + i * 16, Group::new(g).0);
    }
    let tag_offs = [
        play_off, zone_off, bitm_off, mats_off, mat_off, sbsp_off, scen_off, scnr_off, sbnk_off,
        hsdt_off,
    ];
    for (i, &fo) in tag_offs.iter().enumerate() {
        let e = inst_off + i * 8;
        put_u16(&mut img, e, i as u16);
        put_u16(&mut img, e + 2, (0xE100 + i) as u16);
        put_u32(&mut img, e + 4, ptr_for(fo));
    }
    let datum = |i: usize| -> u32 { ((0xE100 + i as u32) << 16) | (i as u32) };

    // Helper: write a 12-byte Gen 4 tag block with 0xCDCDCDCD pad
    let write_block = |buf: &mut [u8], at: usize, cnt: u32, target: usize| {
        put_u32(buf, at, cnt);
        put_u32(buf, at + 4, ptr_for(target));
        put_u32(buf, at + 8, 0xCDCD_CDCD);
    };
    let write_tagref = |buf: &mut [u8], at: usize, g: &[u8; 4], d: u32| {
        put_u32(buf, at, Group::new(g).0);
        put_u32(buf, at + 4, 0xCDCD_CDCD);
        put_u32(buf, at + 8, 0xCDCD_CDCD);
        put_u32(buf, at + 12, d);
    };

    // play: 1 page (embedded), 1 segment (only tier 2 = tertiary populated!)
    write_block(&mut img, play_off + 0x18, 1, pages_off);
    write_block(&mut img, play_off + 0x30, 1, segs_off);
    // Page 0: shared_file = -1, offset = 0, compressed = comp.len(), uncompressed = 16 (or huge)
    put_i16(&mut img, pages_off + 0x04, -1);
    put_u32(&mut img, pages_off + 0x08, 0);
    put_u32(&mut img, pages_off + 0x0C, comp.len() as u32);
    put_u32(
        &mut img,
        pages_off + 0x10,
        if huge_uncompressed { 1024 * 1024 * 1024 } else { 16 },
    );
    // Segment 0 (0x18 B): primary=None(-1), secondary=None(-1), tertiary=page 0 @ offset 0
    put_u32(&mut img, segs_off, u32::MAX);
    put_u32(&mut img, segs_off + 0x04, u32::MAX);
    put_u32(&mut img, segs_off + 0x08, 0);
    put_u16(&mut img, segs_off + 0x0C, u16::MAX);
    put_u16(&mut img, segs_off + 0x0E, u16::MAX);
    put_u16(&mut img, segs_off + 0x10, 0);

    // zone: 1 resource (index 0) owned by bitm (datum 2), control_size = 0x5C, seg = 0
    write_block(&mut img, zone_off + 0x58, 1, zres_off);
    // control data_ref @ zone + 0x154
    put_u32(&mut img, zone_off + 0x154, 0x5C);
    put_u32(&mut img, zone_off + 0x154 + 12, ptr_for(ctrl_blob_off));
    // Resource 0 entry (0x44 B)
    write_tagref(&mut img, zres_off, b"bitm", datum(2));
    img[zres_off + 0x12] = 0; // type 0
    put_u32(&mut img, zres_off + 0x14, 0x5C); // control_size
    put_u16(&mut img, zres_off + 0x18, 0x0007); // flags
    put_u16(&mut img, zres_off + 0x1A, 0); // segment 0
    put_u32(&mut img, zres_off + 0x1C, 0x2000_0050); // root
    write_block(&mut img, zres_off + 0x20, 1, fixups_off);
    write_block(&mut img, zres_off + 0x38, 1, ctrl_offs_off);
    // Fixup: control+0x34 (tertiary data ptr) -> Area::Tertiary (tier 3 = 0x6000_0000) + 0
    put_u32(&mut img, fixups_off, 0x34);
    put_u32(&mut img, fixups_off + 4, 0x6000_0000);
    // Control offset 0
    put_u32(&mut img, ctrl_offs_off, 0);
    // Control blob (0x5C B): primary=0, secondary=0, tertiary=16, 2x2 DXGI 87 (BGRA8)
    put_u32(&mut img, ctrl_blob_off + 0x28, 16);
    put_u16(&mut img, ctrl_blob_off + 0x3C, 2);
    put_u16(&mut img, ctrl_blob_off + 0x3E, 2);
    img[ctrl_blob_off + 0x40] = 1;
    img[ctrl_blob_off + 0x41] = 1;
    put_u32(&mut img, ctrl_blob_off + 0x4C, 87);

    // bitm: submap @ +0x7C, hw @ +0xA8
    write_block(&mut img, bitm_off + 0x7C, 1, bitm_sub_off);
    write_block(&mut img, bitm_off + 0xA8, 1, bitm_hw_off);
    put_u16(&mut img, bitm_sub_off, 2);
    put_u16(&mut img, bitm_sub_off + 2, 2);
    put_u16(&mut img, bitm_sub_off + 4, 1);
    img[bitm_sub_off + 0x10] = 1;
    put_u32(&mut img, bitm_hw_off, 0xE163_0000); // resource index 0

    // mat : mats ref @ +0x00, postprocess @ +0x1C -> 1 texture (bitm 2), 1 float4
    write_tagref(&mut img, mat_off, b"mats", datum(3));
    write_block(&mut img, mat_off + 0x1C, 1, mat_post_off);
    write_block(&mut img, mat_post_off, 1, mat_tex_off);
    write_block(&mut img, mat_post_off + 0x0C, 1, mat_fc_off);
    write_tagref(&mut img, mat_tex_off, b"bitm", datum(2));
    put_f32(&mut img, mat_fc_off, 1.0);
    put_f32(&mut img, mat_fc_off + 4, 0.5);
    put_f32(&mut img, mat_fc_off + 8, 0.25);
    put_f32(&mut img, mat_fc_off + 12, 1.0);

    // sbsp bounds @ +0x10C
    put_f32(&mut img, sbsp_off + 0x10C, -100.0);
    put_f32(&mut img, sbsp_off + 0x110, 100.0);
    put_f32(&mut img, sbsp_off + 0x114, -50.0);
    put_f32(&mut img, sbsp_off + 0x118, 50.0);
    put_f32(&mut img, sbsp_off + 0x11C, -10.0);
    put_f32(&mut img, sbsp_off + 0x120, 40.0);

    // scnr: 1 sbsp, 1 scenery palette entry, 2 scenery placements using game-specific stride
    write_block(&mut img, scnr_off + 0xA4, 1, scnr_bsps_off);
    write_tagref(&mut img, scnr_bsps_off, b"sbsp", datum(5));
    write_block(&mut img, scnr_off + 0x15C, 1, scnr_pal_off);
    write_tagref(&mut img, scnr_pal_off, b"scen", datum(6));
    let stride = if game_byte == 4 { 0x180 } else { 0x17C };
    write_block(&mut img, scnr_off + 0x150, 2, scnr_place_off);
    for (k, pos) in [[1.0f32, 2.0, 3.0], [4.0, 5.0, 6.0]].iter().enumerate() {
        let p = scnr_place_off + k * stride;
        put_i16(&mut img, p, 0);
        put_i16(&mut img, p + 2, -1);
        put_f32(&mut img, p + 0x08, pos[0]);
        put_f32(&mut img, p + 0x0C, pos[1]);
        put_f32(&mut img, p + 0x10, pos[2]);
    }

    // hsdt: 3 globals, 5 scripts, 42 expressions
    write_block(&mut img, hsdt_off + 0x0C, 3, hsdt_dummy_off);
    write_block(&mut img, hsdt_off + 0x18, 5, hsdt_dummy_off);
    write_block(&mut img, hsdt_off + 0x48, 42, hsdt_dummy_off);

    img
}

#[test]
fn synthetic_gen4_h4_and_h2a_container_lazy_tertiary_bitmap_material_and_scenario() {
    for (game_byte, expected_game) in [(3u8, Game::Halo4), (4u8, Game::Halo2Anniversary)] {
        let img = build_synthetic_gen4(game_byte, false, false, false);
        let cf = CacheFile::from_image(PathBuf::from("synthetic.map"), img).expect("parse gen4");
        assert_eq!(cf.game, expected_game);
        assert_eq!(cf.tags.len(), 10);
        assert_eq!(cf.pages.len(), 1);
        assert_eq!(cf.segments.len(), 1);
        assert_eq!(cf.resources.len(), 1);

        // Scenario + placement stride delta verified on both H4 (0x17C) and H2A (0x180)
        let summary = scenario::inspect_scenario(&cf);
        assert_eq!(summary.bsps.len(), 1);
        assert_eq!(summary.bsps[0].world_bounds, Some([-100.0, 100.0, -50.0, 50.0, -10.0, 40.0]));
        assert_eq!(summary.scenery_placements.len(), 2);
        assert_eq!(summary.scenery_placements[0].position, [1.0, 2.0, 3.0]);
        assert_eq!(summary.scenery_placements[1].position, [4.0, 5.0, 6.0]);
        assert_eq!(summary.scenery_placements[1].asset, "objects\\crate_test");
        assert_eq!(summary.materials.mat_count, 1);
        assert_eq!(summary.materials.mats_count, 1);
        assert_eq!(summary.materials.unique_shaders_referenced, 1);
        assert_eq!(summary.materials.total_texture_bindings, 1);
        assert_eq!(summary.soundbanks.sbnk_tag_count, 1);
        assert_eq!(summary.scripts.hsdt_tag_count, 1);
        assert_eq!(summary.scripts.total_globals, 3);
        assert_eq!(summary.scripts.total_scripts, 5);
        assert_eq!(summary.scripts.total_expressions, 42);

        // Unified `mat ` parser
        let mat_datum = cf.singleton(Group::new(b"mat ")).unwrap().datum;
        let mi = material::parse_material(&cf, mat_datum).unwrap();
        assert_eq!(mi.material_shader.as_deref(), Some("shaders\\srf_test"));
        assert_eq!(mi.textures.len(), 1);
        assert_eq!(mi.textures[0].bitmap_path, "textures\\test_albedo");
        assert_eq!(mi.float_constants, vec![[1.0, 0.5, 0.25, 1.0]]);

        // Lazy Tertiary DEFLATE + BGRA8 bitmap decode (Primary page is absent!)
        let bitm_datum = cf.singleton(Group::new(b"bitm")).unwrap().datum;
        let mut cache = Cache::from_cache_file(cf, PathBuf::new());
        let decoded = bitmap::decode_top_mip(&mut cache, bitm_datum, 0).expect("decode tertiary bgra8");
        assert_eq!((decoded.width, decoded.height), (2, 2));
        assert_eq!(
            &decoded.rgba[0..8],
            &[30, 20, 10, 255, 60, 50, 40, 128]
        );
    }
}

#[test]
fn gen4_extra_dxgi_decoders_r8g8_snorm_normal_z_and_rgba_snorm() {
    // DXGI 51 (R8G8_SNORM): (0, 0) -> flat normal (128, 128, 255, 255); (127, 0) -> (255, 128, 128, 255)
    let raw_rg_snorm: [u8; 4] = [0, 0, 127, 0];
    let img = bitmap::decode_dxgi(&raw_rg_snorm, 2, 1, 51).expect("decode R8G8_SNORM");
    assert_eq!(&img.rgba[0..4], &[128, 128, 255, 255]);
    assert_eq!(&img.rgba[4..8], &[255, 128, 128, 255]);

    // DXGI 49 (R8G8_UNORM -> Blam A8Y8 luminance-alpha `[y, y, y, a]`, matching h3 & Reach)
    let raw_rg_unorm: [u8; 2] = [64, 192];
    let img2 = bitmap::decode_dxgi(&raw_rg_unorm, 1, 1, 49).expect("decode R8G8_UNORM");
    assert_eq!(img2.rgba, vec![64, 64, 64, 192]);

    // DXGI 31 (R8G8B8A8_SNORM): (-128 -> -1.0 -> 0, 0 -> 128, 127 -> 255, 0 -> 128)
    let raw_rgba_snorm: [u8; 4] = [0x80, 0, 127, 0];
    let img3 = bitmap::decode_dxgi(&raw_rgba_snorm, 1, 1, 31).expect("decode RGBA8_SNORM");
    assert_eq!(img3.rgba, vec![0, 128, 255, 128]);
}

#[test]
fn gen4_rejects_zip_bomb_huge_pages_oversized_dims_non_bitm_and_overflow_counts() {
    // 1. Zip bomb (deflates to 1024 bytes when header declares 16)
    let bomb = build_synthetic_gen4(3, true, false, false);
    let cf = CacheFile::from_image(PathBuf::from("bomb.map"), bomb).unwrap();
    let bitm_datum = cf.singleton(Group::new(b"bitm")).unwrap().datum;
    let mut cache = Cache::from_cache_file(cf, PathBuf::new());
    assert!(bitmap::decode_top_mip(&mut cache, bitm_datum, 0).is_err());

    // 2. Oversized page (> 384 MiB) rejected before inflation
    let huge = build_synthetic_gen4(4, false, true, false);
    let cf_huge = CacheFile::from_image(PathBuf::from("huge.map"), huge).unwrap();
    let bitm_datum_huge = cf_huge.singleton(Group::new(b"bitm")).unwrap().datum;
    let mut cache_huge = Cache::from_cache_file(cf_huge, PathBuf::new());
    assert!(bitmap::decode_top_mip(&mut cache_huge, bitm_datum_huge, 0).is_err());

    // 3. Tag count > 0x10000 rejected cleanly
    let bad_cnt = build_synthetic_gen4(3, false, false, true);
    assert!(CacheFile::from_image(PathBuf::from("bad_cnt.map"), bad_cnt).is_err());

    // 4. Oversized bitmap dimensions & truncated buffers rejected before allocation
    assert!(bitmap::decode_dxgi(&[0; 16], 65_535, 65_535, 51).is_err());
    assert!(bitmap::decode_dxgi(&[0; 1], 2, 2, 49).is_err());
    assert!(bitmap::decode_dxgi(&[0; 2], 1, 1, 31).is_err());

    // 5. Non-bitm datum rejected by bitmap::submaps
    let ok_img = build_synthetic_gen4(3, false, false, false);
    let cf_ok = CacheFile::from_image(PathBuf::from("ok.map"), ok_img).unwrap();
    let scnr_datum = cf_ok.singleton(Group::new(b"scnr")).unwrap().datum;
    assert!(bitmap::submaps(&cf_ok, scnr_datum).is_err());
}

fn find_mcc_dir() -> Option<PathBuf> {
    if let Some(env_dir) = std::env::var_os("MCC_DIR") {
        let p = PathBuf::from(env_dir);
        if p.is_dir() {
            return Some(p);
        }
    }
    let candidates = [
        r"C:\Program Files (x86)\Steam\steamapps\common\Halo The Master Chief Collection",
        r"D:\SteamLibrary\steamapps\common\Halo The Master Chief Collection",
        r"E:\SteamLibrary\steamapps\common\Halo The Master Chief Collection",
    ];
    candidates.iter().map(Path::new).find(|p| p.is_dir()).map(Path::to_path_buf)
}

#[test]
fn gen4_rejects_zero_tagref_checks_string_id_sets_and_blocks_path_traversal_and_aliased_mats() {
    // 1. Zeroed TagRef, datum 0, wrong stamp, and stride == 0
    let mut img = build_synthetic_gen4(3, false, false, false);
    let debug_off = HEADER_SIZE;
    // Populate string_id table with 2 sets:
    //   set 0 built-ins (count=2): ["", "builtin_a"]
    //   set 1           (count=2): ["set1_a", "set1_b"]
    //   set 0 map-local (index>=2): ["map_local_0", "map_local_1"]
    let strings = ["", "builtin_a", "set1_a", "set1_b", "map_local_0", "map_local_1"];
    let sid_buf_off = debug_off + 0x600;
    let sid_idx_off = debug_off + 0x800;
    let sid_sets_off = debug_off + 0x900;
    let mut cur = 0usize;
    for (i, s) in strings.iter().enumerate() {
        put_u32(&mut img, sid_idx_off + i * 4, cur as u32);
        put_str(&mut img, sid_buf_off + cur, s);
        cur += s.len() + 1;
    }
    put_u32(&mut img, sid_sets_off, 2); // set 0 built-in count
    put_u32(&mut img, sid_sets_off + 4, 2); // set 1 count
    put_u32(&mut img, 0x30, strings.len() as u32);
    put_u32(&mut img, 0x34, sid_buf_off as u32);
    put_u32(&mut img, 0x38, cur as u32);
    put_u32(&mut img, 0x3C, sid_idx_off as u32);
    put_u32(&mut img, 0x40, 2); // 2 sets
    put_u32(&mut img, 0x44, sid_sets_off as u32);

    let cf = CacheFile::from_image(PathBuf::from("sid.map"), img).unwrap();
    assert!(cf.entry(0).is_none(), "datum 0 must never resolve to tags[0]");
    assert!(cf.entry(2).is_none(), "missing stamp must be rejected");
    assert!(cf.tag_name(0).is_empty());
    // Zeroed bytes inside the header / empty region must produce None from tagref()
    assert!(cf.tagref(0x500).is_none());
    // block_checked with stride == 0 must return None
    let mat_off = cf.singleton(Group::new(b"mat ")).unwrap().offset.unwrap();
    assert!(cf.block_checked(mat_off + 0x1C, 0).is_none());

    // String ID set table verification
    assert_eq!(cf.string_id(0x0000_0001).as_deref(), Some("builtin_a"));
    assert_eq!(cf.string_id(0x0001_0000).as_deref(), Some("set1_a"));
    assert_eq!(cf.string_id(0x0001_0001).as_deref(), Some("set1_b"));
    assert_eq!(cf.string_id(0x0001_0002), None, "out-of-range index in set 1 must not spill");
    assert_eq!(cf.string_id(0x0002_0000), None, "out-of-range set must return None");
    assert_eq!(
        cf.string_id(0x0000_0002).as_deref(),
        Some("map_local_0"),
        "map-local set 0 index must skip set 1..N"
    );
    assert_eq!(cf.string_id(0x0000_0003).as_deref(), Some("map_local_1"));
    assert_eq!(cf.string_id(0x0000_0004), None);

    // 2. Shared-file path traversal & drive-prefix rejection + truncated shared file EOF check
    let tmp = std::env::temp_dir().join(format!(
        "mjolnir_gen4_shared_test_{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();

    for bad_shared in ["../escape.map", "C:escape.map", "C:\\Windows\\win.ini", "/etc/passwd", ""] {
        let mut img_sf = build_synthetic_gen4(3, false, false, false);
        let tag_off = HEADER_SIZE + 0x1000 + 0x2000;
        let tag_sz = 0x8000usize;
        let pbase: u64 = 0x1_8000_0000 - (tag_sz as u64);
        let ptr_for = |foff: usize| -> u32 { ((pbase + (foff - tag_off) as u64) >> 2) as u32 };
        let play_off = tag_off + 0x400;
        let pages_off = tag_off + 0x500;
        let sf_off = tag_off + 0x3000;
        put_u32(&mut img_sf, play_off + 0x0C, 1);
        put_u32(&mut img_sf, play_off + 0x10, ptr_for(sf_off));
        put_u32(&mut img_sf, play_off + 0x14, 0xCDCD_CDCD);
        put_str(&mut img_sf, sf_off, bad_shared);
        // Point page 0 at shared_file 0
        put_i16(&mut img_sf, pages_off + 0x04, 0);

        let cf_sf = CacheFile::from_image(PathBuf::from("traversal.map"), img_sf).unwrap();
        let bitm_datum = cf_sf.singleton(Group::new(b"bitm")).unwrap().datum;
        let mut cache_sf = Cache::from_cache_file(cf_sf, tmp.clone());
        let err = bitmap::decode_top_mip(&mut cache_sf, bitm_datum, 0).unwrap_err();
        let msg = format!("{err}");
        assert!(
            msg.contains("unsafe")
                || msg.contains("traversal")
                || msg.contains("absolute")
                || msg.contains("empty")
                || msg.contains("invalid"),
            "expected path validation rejection for {bad_shared:?}, got: {msg}"
        );
    }

    // Truncated shared file EOF guard before allocation
    let shared_path = tmp.join("shared.map");
    let mut shared_head = vec![0u8; HEADER_SIZE];
    shared_head[0..4].copy_from_slice(b"daeh");
    put_u32(&mut shared_head, 0x04, 13);
    shared_head[0x0C] = 3;
    put_u32(&mut shared_head, 0x4DC, HEADER_SIZE as u32); // resource section right at EOF
    std::fs::write(&shared_path, &shared_head).unwrap();
    {
        let mut img_eof = build_synthetic_gen4(3, false, false, false);
        let tag_off = HEADER_SIZE + 0x1000 + 0x2000;
        let tag_sz = 0x8000usize;
        let pbase: u64 = 0x1_8000_0000 - (tag_sz as u64);
        let ptr_for = |foff: usize| -> u32 { ((pbase + (foff - tag_off) as u64) >> 2) as u32 };
        let play_off = tag_off + 0x400;
        let pages_off = tag_off + 0x500;
        let sf_off = tag_off + 0x3000;
        put_u32(&mut img_eof, play_off + 0x0C, 1);
        put_u32(&mut img_eof, play_off + 0x10, ptr_for(sf_off));
        put_u32(&mut img_eof, play_off + 0x14, 0xCDCD_CDCD);
        put_str(&mut img_eof, sf_off, "maps\\shared.map");
        put_i16(&mut img_eof, pages_off + 0x04, 0);
        put_u32(&mut img_eof, pages_off + 0x0C, 100 * 1024 * 1024); // past shared EOF

        let cf_eof = CacheFile::from_image(PathBuf::from("eof.map"), img_eof).unwrap();
        let bitm_datum = cf_eof.singleton(Group::new(b"bitm")).unwrap().datum;
        let mut cache_eof = Cache::from_cache_file(cf_eof, tmp.clone());
        let err = bitmap::decode_top_mip(&mut cache_eof, bitm_datum, 0).unwrap_err();
        assert!(format!("{err}").contains("past shared map EOF"), "got: {err}");
    }
    let _ = std::fs::remove_dir_all(&tmp);

    // 3. Aliased `mat ` DoS resistance: 1,000 `mat ` tags aliasing one root + postprocess
    {
        let mut img_alias = build_synthetic_gen4(3, false, false, false);
        let tag_off = HEADER_SIZE + 0x1000 + 0x2000;
        let tag_sz = 0x8000usize;
        let pbase: u64 = 0x1_8000_0000 - (tag_sz as u64);
        let ptr_for = |foff: usize| -> u32 { ((pbase + (foff - tag_off) as u64) >> 2) as u32 };
        let vbase: u64 = 0x1_C000_0000;
        let va_for = |foff: usize| -> u64 { vbase + (foff - tag_off) as u64 };
        // Relocate instance table to tag_off + 0x4000 with 1,010 tags (1,000 aliased `mat `)
        let new_inst = tag_off + 0x4000;
        let old_inst = tag_off + 0x200;
        let orig_bytes: Vec<u8> = img_alias[old_inst..old_inst + 10 * 8].to_vec();
        img_alias[new_inst..new_inst + 10 * 8].copy_from_slice(&orig_bytes);
        let mat_off = tag_off + 0x1000;
        for i in 10..1010usize {
            let e = new_inst + i * 8;
            put_u16(&mut img_alias, e, 4); // group 4 = `mat `
            put_u16(&mut img_alias, e + 2, (0xE200 + (i as u16)) as u16);
            put_u32(&mut img_alias, e + 4, ptr_for(mat_off));
        }
        put_u32(&mut img_alias, tag_off + 0x10, 1010);
        put_u64(&mut img_alias, tag_off + 0x18, va_for(new_inst));
        let cf_alias = CacheFile::from_image(PathBuf::from("alias.map"), img_alias).unwrap();
        let inv = material::inspect_materials(&cf_alias);
        assert_eq!(inv.mat_count, 1001);
        // Deduplicated by root/postprocess so aliased blocks do not amplify count or CPU
        assert_eq!(inv.total_texture_bindings, 1);
    }

    // 4. Primary, Secondary, and Control area resolution in `read_resource_data`
    for (area_word, seg_page_off, seg_data_off) in [
        (0x4000_0000u32, Some(0x0Cusize), Some(0x00usize)), // Primary (tier 2 -> page[0])
        (0x8000_0000u32, Some(0x0Eusize), Some(0x04usize)), // Secondary (tier 4 -> page[1])
        (0x2000_0000u32, None, None),                        // Control (tier 1 -> inline control)
    ] {
        let mut img_a = build_synthetic_gen4(3, false, false, false);
        let tag_off = HEADER_SIZE + 0x1000 + 0x2000;
        let segs_off = tag_off + 0x600;
        let fixups_off = tag_off + 0xA00;
        let ctrl_blob_off = tag_off + 0xB00;
        // Write 16-byte BGRA8 into control[0x00..0x10] for Control test and point data_ref @+0x28 there
        let ctrl_px: [u8; 16] = [
            10, 20, 30, 255, 40, 50, 60, 128, 70, 80, 90, 200, 100, 110, 120, 255,
        ];
        if seg_page_off.is_none() {
            img_a[ctrl_blob_off..ctrl_blob_off + 16].copy_from_slice(&ctrl_px);
            put_u32(&mut img_a, fixups_off, 0x34);
            put_u32(&mut img_a, fixups_off + 4, area_word); // Control + 0
        } else {
            // Clear tertiary slot and assign page 0 to the requested tier
            put_u16(&mut img_a, segs_off + 0x10, u16::MAX);
            put_u32(&mut img_a, segs_off + 0x08, u32::MAX);
            put_u16(&mut img_a, segs_off + seg_page_off.unwrap(), 0);
            put_u32(&mut img_a, segs_off + seg_data_off.unwrap(), 0);
            put_u32(&mut img_a, fixups_off, 0x34);
            put_u32(&mut img_a, fixups_off + 4, area_word);
        }
        let cf_a = CacheFile::from_image(PathBuf::from("area.map"), img_a).unwrap();
        let bitm_datum = cf_a.singleton(Group::new(b"bitm")).unwrap().datum;
        let mut cache_a = Cache::from_cache_file(cf_a, PathBuf::new());
        let dec = bitmap::decode_top_mip(&mut cache_a, bitm_datum, 0).expect("decode area");
        assert_eq!(&dec.rgba[0..4], &[30, 20, 10, 255]);
    }
}

#[test]
fn live_mcc_halo4_and_h2a_mp_maps_parse_and_decode_tertiary_bitmaps() {
    let Some(mcc) = find_mcc_dir() else {
        return;
    };
    let targets = [
        (Game::Halo4, mcc.join("halo4").join("maps").join("z11_valhalla.map")),
        (
            Game::Halo2Anniversary,
            mcc.join("groundhog").join("maps").join("ca_ascension.map"),
        ),
    ];
    for (expected_game, map_path) in targets {
        if !map_path.is_file() {
            continue;
        }
        let mut cache = Cache::open(&map_path, None).expect("open Gen 4 MCC map");
        assert_eq!(cache.map.game, expected_game);
        let summary = scenario::inspect_scenario(&cache.map);
        assert!(summary.loaded_tag_count > 10_000);
        assert!(!summary.bsps.is_empty());
        assert!(summary.bsps[0].world_bounds.is_some());
        assert!(!summary.scenery_placements.is_empty());
        assert!(summary.scenery_placements.iter().all(|p| !p.asset.is_empty()));
        assert!(summary.materials.mat_count > 500);
        assert!(summary.materials.mats_count > 200);
        assert!(summary.materials.total_texture_bindings > 500);
        assert!(summary.soundbanks.sbnk_tag_count > 100);
        assert!(summary.scripts.hsdt_tag_count >= 1);
        assert!(summary.scripts.total_expressions > 1000);

        // Decode a live Gen 4 bitmap whose top mip resides in a compact Tertiary or Secondary page
        let mut decoded_count = 0usize;
        let bitm_datums: Vec<u32> = cache
            .map
            .tags_of(Group::new(b"bitm"))
            .map(|t| t.datum)
            .collect();
        for datum in bitm_datums {
            if let Ok((_, interop)) = bitmap::inspect_interop(&cache, datum, 0) {
                if interop.tertiary_size > 0
                    && matches!(interop.dxgi_format, 71 | 72 | 77 | 78 | 84 | 87 | 91)
                {
                    let img = bitmap::decode_top_mip(&mut cache, datum, 0)
                        .expect("decode live Gen 4 tertiary bitmap");
                    assert_eq!(img.width, u32::from(interop.width));
                    assert_eq!(img.height, u32::from(interop.height));
                    assert_eq!(img.rgba.len(), (img.width * img.height * 4) as usize);
                    decoded_count += 1;
                    if decoded_count >= 3 {
                        break;
                    }
                }
            }
        }
        assert!(
            decoded_count >= 3,
            "expected to decode at least 3 live tertiary bitmaps from {}",
            map_path.display()
        );
    }
}

/// Optional live MCC test: verifies Halo 4 and H2A MP pushing phantoms (`lifts`,
/// including `bloc` crates), trigger volumes (`is_kill`/`is_safe`), soft ceilings
/// (`sddt`), and full staging (`placement.json` + `stage_ir.json`).
#[test]
fn optional_live_gen4_mcc_extracts_lifts_trigger_volumes_and_soft_ceilings() {
    let Some(mcc) = find_mcc_dir() else {
        return;
    };
    let targets = [
        (
            Game::Halo4,
            mcc.join("halo4").join("maps").join("z11_valhalla.map"),
            true,
        ),
        (
            Game::Halo2Anniversary,
            mcc.join("groundhog").join("maps").join("ca_ascension.map"),
            false,
        ),
        (
            Game::Halo2Anniversary,
            mcc.join("groundhog").join("maps").join("ca_lockout.map"),
            true,
        ),
    ];

    for (expected_game, map_path, stage_check) in targets {
        if !map_path.is_file() {
            continue;
        }
        let mut cache = Cache::open(&map_path, None).expect("open Gen 4 MCC map");
        assert_eq!(cache.map.game, expected_game);

        let tvs = scenario::extract_trigger_volumes(&cache.map);
        assert!(
            !tvs.is_empty(),
            "{}: expected trigger volumes",
            map_path.display()
        );
        for tv in &tvs {
            assert!(!tv.name.is_empty());
            assert!(
                tv.position.iter().all(|v| v.is_finite())
                    && tv.extents.iter().all(|v| v.is_finite())
                    && tv.forward.iter().all(|v| v.is_finite())
                    && tv.up.iter().all(|v| v.is_finite())
            );
        }

        let scs = scenario::extract_soft_ceilings(&cache.map);
        assert!(
            !scs.is_empty(),
            "{}: expected soft ceilings",
            map_path.display()
        );
        for sc in &scs {
            assert!(sc.plane_count > 0 && sc.plane_count == sc.planes.len());
        }

        let lift_count: usize = cache
            .map
            .tags
            .iter()
            .filter(|t| {
                matches!(t.group.name().as_str(), "scen" | "bloc" | "eqip" | "mach")
                    && t.offset.is_some()
            })
            .map(|t| blam_cache::h4::phantom::lifts(&cache.map, t.datum).len())
            .sum();
        assert!(
            lift_count > 0,
            "{}: expected pushing physics phantoms",
            map_path.display()
        );

        if stage_check {
            let slug = map_path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("gen4");
            let out_dir = std::env::temp_dir().join(format!("blam_cache_live_gen4_{slug}_lifts"));
            let _ = std::fs::remove_dir_all(&out_dir);
            blam_cache::h4::stage::stage(&mut cache, &out_dir).expect("stage Gen 4 map");

            let placement_text = std::fs::read_to_string(out_dir.join("placement.json")).unwrap();
            let placement: serde_json::Value = serde_json::from_str(&placement_text).unwrap();
            let lifts = placement["lifts"].as_array().expect("lifts array");
            assert!(
                !lifts.is_empty(),
                "{slug}: expected staged lifts (including bloc crates)"
            );
            for l in lifts {
                assert!(!l["asset"].as_str().unwrap_or("").is_empty());
                for ph in l["phantoms"].as_array().unwrap() {
                    let f = &ph["forward"];
                    let len = (f[0].as_f64().unwrap().powi(2)
                        + f[1].as_f64().unwrap().powi(2)
                        + f[2].as_f64().unwrap().powi(2))
                    .sqrt();
                    assert!(
                        (0.99..=1.01).contains(&len),
                        "{slug}: phantom forward must be unit length, got {len}"
                    );
                }
            }
            assert!(!placement["trigger_volumes"].as_array().unwrap().is_empty());
            assert!(!placement["soft_ceilings"].as_array().unwrap().is_empty());

            let ir = blam_cache::ir::from_legacy_staging(&out_dir).unwrap();
            assert!(ir.placements.lifts_count > 0);
            assert!(!ir.trigger_volumes.is_empty());
            assert!(!ir.soft_ceilings.is_empty());
            let _ = std::fs::remove_dir_all(&out_dir);
        }
    }
}
