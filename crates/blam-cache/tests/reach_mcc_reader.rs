//! Unit and live-MCC integration tests for the native Halo: Reach MCC reader
//! (`blam_cache::reach`: container, compressed 64-bit pointers, string IDs,
//! `play`/`zone` DEFLATE resource engine, DXGI bitmaps, `rmsh`/`rmtr` shaders,
//! and multi-BSP scenario inspection).

use std::io::Write;
use std::path::PathBuf;

use blam_cache::ir::{EngineProfile, StagingStatus};
use blam_cache::reach::bitmap::{decode_dxgi, decode_top_mip, submaps};
use blam_cache::reach::scenario::inspect_scenario;
use blam_cache::reach::shader::read_shader;
use blam_cache::reach::{Cache, CacheFile, Group};

/// Build a minimal synthetic MCC Halo: Reach `.map` containing:
/// - `0xA000` header (`daeh`, v13, game index `6`)
/// - debug section with 2 tag names (`play`, `zone`) + string ID table
/// - resource section with 1 raw-DEFLATE compressed `play` page
/// - tag section with `0x4C` `sgat` header, `play`, `zone` (`bitmap_texture_interop_resource`),
///   and 1 `bitm` tag referencing the deflated 2x2 BGRA8 resource!
fn synthetic_reach_map() -> Vec<u8> {
    let debug_off: usize = 0xA000;
    let debug_sz: usize = 0x1000;
    let res_off: usize = debug_off + debug_sz;
    let res_sz: usize = 0x1000;
    let tag_off: usize = res_off + res_sz;
    let tag_sz: usize = 0x4000;
    let total_len: usize = tag_off + tag_sz;

    let mut buf = vec![0u8; total_len];
    let vbase: u64 = 0x1_C000_0000;
    let pbase: u64 = 0x1_8000_0000 - (tag_sz as u64);

    let to_va = |off: usize| -> u64 { vbase + (off - tag_off) as u64 };
    let to_ptr = |off: usize| -> u32 { (((off - tag_off) as u64 + pbase) >> 2) as u32 };

    // Header
    buf[0..4].copy_from_slice(b"daeh");
    buf[4..8].copy_from_slice(&13u32.to_le_bytes());
    buf[0x0C] = 6; // Halo: Reach MCC
    buf[0xA0..0xAE].copy_from_slice(b"11860.10.07.24");
    buf[0xC0..0xCB].copy_from_slice(b"synth_reach");
    let scen_path = b"levels\\multi\\synth\\synth_reach";
    buf[0xE0..0xE0 + scen_path.len()].copy_from_slice(scen_path);
    buf[0x2E0..0x2E8].copy_from_slice(&vbase.to_le_bytes());

    // Section masks = 0 so raw_off == file_off directly.
    // Section table @ 0x4DC: 0=debug, 1=resource, 2=tags, 3=locale.
    for (i, &(off, sz)) in [
        (debug_off, debug_sz),
        (res_off, res_sz),
        (tag_off, tag_sz),
        (0usize, 0usize),
    ]
    .iter()
    .enumerate()
    {
        buf[0x4DC + i * 8..0x4E0 + i * 8].copy_from_slice(&(off as u32).to_le_bytes());
        buf[0x4E0 + i * 8..0x4E4 + i * 8].copy_from_slice(&(sz as u32).to_le_bytes());
    }

    // Debug section: tag names (3 tags) + string IDs (2 strings, 1 set).
    let tn_buf_off = debug_off;
    let tn_idx_off = debug_off + 0x100;
    let names = [b"cache\\play\0".as_slice(), b"cache\\zone\0", b"tex\\synth_2x2\0"];
    let mut cur = 0usize;
    for (i, n) in names.iter().enumerate() {
        buf[tn_buf_off + cur..tn_buf_off + cur + n.len()].copy_from_slice(n);
        buf[tn_idx_off + i * 4..tn_idx_off + i * 4 + 4].copy_from_slice(&(cur as u32).to_le_bytes());
        cur += n.len();
    }
    buf[0x20..0x24].copy_from_slice(&3u32.to_le_bytes());
    buf[0x24..0x28].copy_from_slice(&(tn_buf_off as u32).to_le_bytes());
    buf[0x28..0x2C].copy_from_slice(&(cur as u32).to_le_bytes());
    buf[0x2C..0x30].copy_from_slice(&(tn_idx_off as u32).to_le_bytes());

    let sid_buf_off = debug_off + 0x200;
    let sid_idx_off = debug_off + 0x300;
    let sid_sets_off = debug_off + 0x380;
    let sids = [b"\0".as_slice(), b"bitmap_texture_interop_resource\0"];
    let mut scur = 0usize;
    for (i, s) in sids.iter().enumerate() {
        buf[sid_buf_off + scur..sid_buf_off + scur + s.len()].copy_from_slice(s);
        buf[sid_idx_off + i * 4..sid_idx_off + i * 4 + 4].copy_from_slice(&(scur as u32).to_le_bytes());
        scur += s.len();
    }
    buf[sid_sets_off..sid_sets_off + 4].copy_from_slice(&2u32.to_le_bytes());
    buf[0x30..0x34].copy_from_slice(&2u32.to_le_bytes());
    buf[0x34..0x38].copy_from_slice(&(sid_buf_off as u32).to_le_bytes());
    buf[0x38..0x3C].copy_from_slice(&(scur as u32).to_le_bytes());
    buf[0x3C..0x40].copy_from_slice(&(sid_idx_off as u32).to_le_bytes());
    buf[0x40..0x44].copy_from_slice(&1u32.to_le_bytes());
    buf[0x44..0x48].copy_from_slice(&(sid_sets_off as u32).to_le_bytes());

    // Resource section: 2x2 BGRA8 pixels (red, green, blue, white) raw-DEFLATE compressed.
    let pixels_bgra: [u8; 16] = [
        0, 0, 255, 255, // red
        0, 255, 0, 255, // green
        255, 0, 0, 255, // blue
        255, 255, 255, 255, // white
    ];
    let mut enc = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::default());
    enc.write_all(&pixels_bgra).unwrap();
    let deflated = enc.finish().unwrap();
    buf[res_off..res_off + deflated.len()].copy_from_slice(&deflated);

    // Tag section layout (all 4-byte aligned for compressed `>> 2` pointers!):
    let ih_off = tag_off;
    let groups_off = tag_off + 0x100;
    let insts_off = tag_off + 0x200;
    let play_off = tag_off + 0x300;
    let pages_off = tag_off + 0x380;
    let segs_off = tag_off + 0x400;
    let zone_off = tag_off + 0x500;
    let rtypes_off = tag_off + 0x700;
    let res_arr_off = tag_off + 0x780;
    let fixups_off = tag_off + 0x800;
    let ctrl_off = tag_off + 0x900;
    let bitm_off = tag_off + 0xA00;
    let submap_off = tag_off + 0xB00;
    let hwtex_off = tag_off + 0xB80;

    buf[0x2E8..0x2F0].copy_from_slice(&to_va(ih_off).to_le_bytes());

    // 0x4C index header
    buf[ih_off..ih_off + 4].copy_from_slice(&3u32.to_le_bytes());
    buf[ih_off + 0x08..ih_off + 0x10].copy_from_slice(&to_va(groups_off).to_le_bytes());
    buf[ih_off + 0x10..ih_off + 0x14].copy_from_slice(&3u32.to_le_bytes());
    buf[ih_off + 0x18..ih_off + 0x20].copy_from_slice(&to_va(insts_off).to_le_bytes());
    buf[ih_off + 0x48..ih_off + 0x4C].copy_from_slice(b"sgat");

    // 3 groups: play, zone, bitm
    for (i, g) in [Group::new(b"play"), Group::new(b"zone"), Group::new(b"bitm")].iter().enumerate() {
        buf[groups_off + i * 16..groups_off + i * 16 + 4].copy_from_slice(&g.0.to_le_bytes());
    }

    // 3 tag instances: 0=play, 1=zone, 2=bitm (datum 0xE181_0002)
    let write_inst = |buf: &mut [u8], i: usize, gidx: u16, stamp: u16, off: usize| {
        let e = insts_off + i * 8;
        buf[e..e + 2].copy_from_slice(&gidx.to_le_bytes());
        buf[e + 2..e + 4].copy_from_slice(&stamp.to_le_bytes());
        buf[e + 4..e + 8].copy_from_slice(&to_ptr(off).to_le_bytes());
    };
    write_inst(&mut buf, 0, 0, 0xE177, play_off);
    write_inst(&mut buf, 1, 1, 0xE179, zone_off);
    write_inst(&mut buf, 2, 2, 0xE181, bitm_off);

    // play: 1 page @ +0x18, 1 segment @ +0x3C
    buf[play_off + 0x18..play_off + 0x1C].copy_from_slice(&1u32.to_le_bytes());
    buf[play_off + 0x1C..play_off + 0x20].copy_from_slice(&to_ptr(pages_off).to_le_bytes());
    buf[play_off + 0x3C..play_off + 0x40].copy_from_slice(&1u32.to_le_bytes());
    buf[play_off + 0x40..play_off + 0x44].copy_from_slice(&to_ptr(segs_off).to_le_bytes());

    // Page 0: local (0xFFFF), offset 0, comp=deflated.len(), uncomp=16
    buf[pages_off + 4..pages_off + 6].copy_from_slice(&u16::MAX.to_le_bytes());
    buf[pages_off + 8..pages_off + 12].copy_from_slice(&0u32.to_le_bytes());
    buf[pages_off + 0x0C..pages_off + 0x10].copy_from_slice(&(deflated.len() as u32).to_le_bytes());
    buf[pages_off + 0x10..pages_off + 0x14].copy_from_slice(&16u32.to_le_bytes());

    // Segment 0: primary page 0, secondary none (0xFFFF), primary_offset 0
    buf[segs_off..segs_off + 2].copy_from_slice(&0u16.to_le_bytes());
    buf[segs_off + 2..segs_off + 4].copy_from_slice(&u16::MAX.to_le_bytes());

    // zone: 1 resource type @ +0x04, 1 resource @ +0x64, control blob @ +0x148/+0x154
    buf[zone_off + 0x04..zone_off + 0x08].copy_from_slice(&1u32.to_le_bytes());
    buf[zone_off + 0x08..zone_off + 0x0C].copy_from_slice(&to_ptr(rtypes_off).to_le_bytes());
    buf[rtypes_off + 0x18..rtypes_off + 0x1C].copy_from_slice(&1u32.to_le_bytes()); // sid 1

    buf[zone_off + 0x64..zone_off + 0x68].copy_from_slice(&1u32.to_le_bytes());
    buf[zone_off + 0x68..zone_off + 0x6C].copy_from_slice(&to_ptr(res_arr_off).to_le_bytes());
    buf[zone_off + 0x148..zone_off + 0x14C].copy_from_slice(&0x48u32.to_le_bytes());
    buf[zone_off + 0x154..zone_off + 0x158].copy_from_slice(&to_ptr(ctrl_off).to_le_bytes());

    // Resource 0: owned by bitm 0xE181_0002, kind 0, ctrl (0, 0x48), seg 0, root Control(0x3C)
    buf[res_arr_off..res_arr_off + 4].copy_from_slice(&Group::new(b"bitm").0.to_le_bytes());
    buf[res_arr_off + 0x0C..res_arr_off + 0x10].copy_from_slice(&0xE181_0002u32.to_le_bytes());
    buf[res_arr_off + 0x12] = 0; // kind 0
    buf[res_arr_off + 0x14..res_arr_off + 0x18].copy_from_slice(&0u32.to_le_bytes());
    buf[res_arr_off + 0x18..res_arr_off + 0x1C].copy_from_slice(&0x48u32.to_le_bytes());
    buf[res_arr_off + 0x22..res_arr_off + 0x24].copy_from_slice(&0u16.to_le_bytes()); // segment 0
    buf[res_arr_off + 0x24..res_arr_off + 0x28].copy_from_slice(&((1u32 << 29) | 0x3C).to_le_bytes());
    buf[res_arr_off + 0x28..res_arr_off + 0x2C].copy_from_slice(&2u32.to_le_bytes());
    buf[res_arr_off + 0x2C..res_arr_off + 0x30].copy_from_slice(&to_ptr(fixups_off).to_le_bytes());

    // Fixups: (0x3C -> Control(0x00)), (0x0C -> Primary(0x00))
    buf[fixups_off..fixups_off + 4].copy_from_slice(&0x3Cu32.to_le_bytes());
    buf[fixups_off + 4..fixups_off + 8].copy_from_slice(&(1u32 << 29).to_le_bytes());
    buf[fixups_off + 8..fixups_off + 12].copy_from_slice(&0x0Cu32.to_le_bytes());
    buf[fixups_off + 12..fixups_off + 16].copy_from_slice(&(2u32 << 29).to_le_bytes());

    // Control data (0x48 B): primary data len=16 @ 0x00 (ptr fixup @ 0x0C),
    // w=2 @ 0x28, h=2 @ 0x2A, depth=1 @ 0x2C, levels=1 @ 0x2D, kind=0 @ 0x2E, dxgi=87 (BGRA8) @ 0x34.
    buf[ctrl_off..ctrl_off + 4].copy_from_slice(&16u32.to_le_bytes());
    buf[ctrl_off + 0x28..ctrl_off + 0x2A].copy_from_slice(&2u16.to_le_bytes());
    buf[ctrl_off + 0x2A..ctrl_off + 0x2C].copy_from_slice(&2u16.to_le_bytes());
    buf[ctrl_off + 0x2C] = 1;
    buf[ctrl_off + 0x2D] = 1;
    buf[ctrl_off + 0x34..ctrl_off + 0x38].copy_from_slice(&87u32.to_le_bytes());

    // bitm tag: submaps @ +0x7C (cnt 1), hardware_textures @ +0xA8 (cnt 1 -> handle 0)
    buf[bitm_off + 0x7C..bitm_off + 0x80].copy_from_slice(&1u32.to_le_bytes());
    buf[bitm_off + 0x80..bitm_off + 0x84].copy_from_slice(&to_ptr(submap_off).to_le_bytes());
    buf[bitm_off + 0xA8..bitm_off + 0xAC].copy_from_slice(&1u32.to_le_bytes());
    buf[bitm_off + 0xAC..bitm_off + 0xB0].copy_from_slice(&to_ptr(hwtex_off).to_le_bytes());

    buf[submap_off..submap_off + 2].copy_from_slice(&2u16.to_le_bytes());
    buf[submap_off + 2..submap_off + 4].copy_from_slice(&2u16.to_le_bytes());
    buf[submap_off + 4] = 1;
    buf[submap_off + 8..submap_off + 10].copy_from_slice(&11u16.to_le_bytes());
    buf[hwtex_off..hwtex_off + 4].copy_from_slice(&0xE163_0000u32.to_le_bytes());

    buf
}

#[test]
fn reach_reader_decodes_synthetic_container_deflate_page_and_dxgi_bitmap() {
    let map = CacheFile::from_image(PathBuf::from("synth_reach.map"), synthetic_reach_map()).unwrap();
    assert_eq!(map.name, "synth_reach");
    assert_eq!(map.groups.len(), 3);
    assert_eq!(map.tags.len(), 3);
    assert_eq!(map.string(1), "bitmap_texture_interop_resource");
    assert_eq!(map.resource_types, vec!["bitmap_texture_interop_resource".to_string()]);
    assert_eq!(map.pages.len(), 1);
    assert_eq!(map.resources.len(), 1);
    assert_eq!(
        EngineProfile::HaloReachMcc.capabilities().staging_status,
        StagingStatus::NativeBlamCache
    );

    let subs = submaps(&map, 0xE181_0002);
    assert_eq!(subs.len(), 1);
    assert_eq!((subs[0].width, subs[0].height, subs[0].resource_index), (2, 2, Some(0)));

    let mut cache = Cache::from_map(map);
    let (desc, img) = decode_top_mip(&mut cache, 0xE181_0002, 0).unwrap();
    assert_eq!((desc.width, desc.height, desc.dxgi_format), (2, 2, 87));
    // Verify BGRA -> RGBA channel swap across all 4 pixels!
    assert_eq!(&img.rgba[0..4], &[255, 0, 0, 255]);
    assert_eq!(&img.rgba[4..8], &[0, 255, 0, 255]);
    assert_eq!(&img.rgba[8..12], &[0, 0, 255, 255]);
    assert_eq!(&img.rgba[12..16], &[255, 255, 255, 255]);
}

#[test]
fn reach_reader_rejects_corrupt_and_overflowing_headers_without_panicking() {
    let mut bad_magic = synthetic_reach_map();
    bad_magic[0xC000 + 0x48..0xC000 + 0x4C].copy_from_slice(b"NOPE");
    assert!(CacheFile::from_image(PathBuf::from("bad_magic.map"), bad_magic).is_err());

    let mut bad_cnt = synthetic_reach_map();
    bad_cnt[0xC000 + 0x10..0xC000 + 0x14].copy_from_slice(&0x1_0001u32.to_le_bytes());
    assert!(CacheFile::from_image(PathBuf::from("bad_cnt.map"), bad_cnt).is_err());

    assert!(CacheFile::from_image(PathBuf::from("short.map"), vec![0u8; 64]).is_err());

    // Non-bitm datum returns empty submaps (group check).
    let map = CacheFile::from_image(PathBuf::from("ok.map"), synthetic_reach_map()).unwrap();
    assert!(submaps(&map, 0xE177_0000).is_empty());

    // Huge uncompressed_size rejected without OOM.
    let mut huge_page = synthetic_reach_map();
    let pages_off = 0xC000 + 0x380;
    huge_page[pages_off + 0x10..pages_off + 0x14].copy_from_slice(&u32::MAX.to_le_bytes());
    let mut c_huge = Cache::from_map(CacheFile::from_image(PathBuf::from("huge.map"), huge_page).unwrap());
    assert!(c_huge.page(0).is_err());

    // DEFLATE zip-bomb (inflates past declared uncompressed_size) rejected cleanly.
    let mut bomb_map = synthetic_reach_map();
    let mut enc = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::best());
    enc.write_all(&vec![0xAAu8; 2048]).unwrap();
    let bomb = enc.finish().unwrap();
    bomb_map[0xB000..0xB000 + bomb.len()].copy_from_slice(&bomb);
    bomb_map[pages_off + 0x0C..pages_off + 0x10].copy_from_slice(&(bomb.len() as u32).to_le_bytes());
    bomb_map[pages_off + 0x10..pages_off + 0x14].copy_from_slice(&16u32.to_le_bytes());
    let mut c_bomb = Cache::from_map(CacheFile::from_image(PathBuf::from("bomb.map"), bomb_map).unwrap());
    assert!(c_bomb.page(0).is_err());

    // Invalid/oversized texture dimensions rejected BEFORE allocating output buffer.
    assert!(decode_dxgi(&[0u8; 16], 0, 4, 87).is_err());
    assert!(decode_dxgi(&[0u8; 16], 65535, 65535, 87).is_err());
}

#[test]
fn reach_dxgi_decodes_signed_bc4_bc5_normal_z_four_colour_bc3_and_non_pow2_crop() {
    // 1. DXGI 81 (BC4_SNORM): signed endpoints e0=-127 (-1.0), e1=+127 (+1.0), indices all 0 -> -1.0 -> 0.
    // Note: signed (-127i8) < (+127i8) takes 6-value branch where idx 0 = e0 = -1.0, idx 1 = e1 = +1.0, idx 6 = -1.0, idx 7 = +1.0.
    let bc4_neg = [0x81u8, 0x7Fu8, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00]; // -127, +127, all idx 0 -> 0
    let img4 = decode_dxgi(&bc4_neg, 4, 4, 81).unwrap();
    assert_eq!(&img4.rgba[0..4], &[0, 0, 0, 255], "BC4_SNORM must replicate grayscale across RGB");

    // 2. DXGI 84 (BC5_SNORM): flat normal (x=0, y=0) -> R=128, G=128, B=255, A=255!
    let bc5_flat = [
        0x00u8, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, // X = 0.0
        0x00u8, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, // Y = 0.0
    ];
    let img5_flat = decode_dxgi(&bc5_flat, 4, 4, 84).unwrap();
    assert_eq!(&img5_flat.rgba[0..4], &[128, 128, 255, 255]);

    // Tilted BC5_SNORM with negative endpoint: x = -64/127 (~ -0.504), y = 0 -> z = sqrt(1 - x^2) ~ 0.864 -> B ~ 238!
    let bc5_neg = [
        (-64i8) as u8, 64u8, 0, 0, 0, 0, 0, 0,
        0u8, 0, 0, 0, 0, 0, 0, 0,
    ];
    let img5_neg = decode_dxgi(&bc5_neg, 4, 4, 84).unwrap();
    assert!(img5_neg.rgba[0] < 70, "expected negative X < 70, got {}", img5_neg.rgba[0]);
    assert_eq!(img5_neg.rgba[1], 128);
    assert!(img5_neg.rgba[2] > 230, "expected reconstructed normal Z > 230, got {}", img5_neg.rgba[2]);
    assert_eq!(img5_neg.rgba[3], 255);

    // 3. DXGI 77 (BC3) with c0 <= c1: four_colour prevents blackening index 3!
    // Alpha block = 255, color block c0 = 0x001F (blue), c1 = 0xF800 (red), all indices = 3 (1/3 c0 + 2/3 c1 -> NOT black!).
    let mut bc3_block = [0u8; 16];
    bc3_block[0] = 255;
    bc3_block[1] = 255;
    bc3_block[8..10].copy_from_slice(&0x001Fu16.to_le_bytes()); // c0 < c1
    bc3_block[10..12].copy_from_slice(&0xF800u16.to_le_bytes());
    bc3_block[12..16].copy_from_slice(&[0xFF; 4]); // all index 3
    let img3 = decode_dxgi(&bc3_block, 4, 4, 77).unwrap();
    assert!(img3.rgba[0] > 100 || img3.rgba[2] > 50, "BC3 with c0 <= c1 must not blacken index 3: {:?}", &img3.rgba[0..4]);

    // 4. Non-4x4-aligned BC5 crop (5x3 -> 2x1 blocks = 32 bytes, output 5*3*4 = 60 bytes).
    let mut bc5_5x3 = [0u8; 32];
    bc5_5x3[..16].copy_from_slice(&bc5_flat);
    bc5_5x3[16..32].copy_from_slice(&bc5_flat);
    let img_crop = decode_dxgi(&bc5_5x3, 5, 3, 84).unwrap();
    assert_eq!((img_crop.width, img_crop.height, img_crop.rgba.len()), (5, 3, 60));
    assert_eq!(&img_crop.rgba[56..60], &[128, 128, 255, 255]);
}

/// Optional live MCC test: opens real retail Halo: Reach MCC maps
/// (`20_sword_slayer.map` and `forge_halo.map`), verifies multi-BSP inspection,
/// `rmsh`/`rmtr` 4-layer terrain shader parsing, `atgf`/`fogg` atmosphere tags,
/// and live DEFLATE decompression + DXGI decoding of a real Reach bitmap!
#[test]
fn optional_live_reach_mcc_maps_read_resources_shaders_and_bitmaps() {
    let mcc_root = std::env::var_os("MCC_DIR")
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("ProgramFiles(x86)").map(|pf| {
                PathBuf::from(pf)
                    .join("Steam")
                    .join("steamapps")
                    .join("common")
                    .join("Halo The Master Chief Collection")
            })
        });
    let Some(reach_dir) = mcc_root.map(|r| r.join("haloreach").join("maps")).filter(|p| p.is_dir()) else {
        return;
    };

    for &(fname, min_bsps) in &[("20_sword_slayer.map", 2usize), ("forge_halo.map", 1usize)] {
        let path = reach_dir.join(fname);
        if !path.is_file() {
            continue;
        }
        let mut cache = Cache::open(&path, None).unwrap();
        let summary = inspect_scenario(&cache.map);
        assert!(summary.loaded_tag_count > 1000, "{fname}: expected >1000 loaded tags");
        assert!(summary.bsps.len() >= min_bsps, "{fname}: expected >= {min_bsps} BSP(s)");
        assert!(
            summary.bsps.iter().any(|b| b.world_bounds.is_some()),
            "{fname}: expected at least one BSP with valid world_bounds"
        );
        assert!(!summary.atmosphere_globals.is_empty(), "{fname}: expected atgf tag");
        assert!(!summary.scenery_placements.is_empty(), "{fname}: expected scenery placements");
        assert!(
            summary.scenery_placements.iter().all(|s| !s.asset.is_empty()),
            "{fname}: all scenery placements must resolve non-empty asset names"
        );
        assert!(
            summary.shader_counts_by_group.get("rmsh").copied().unwrap_or(0) > 50,
            "{fname}: expected >50 rmsh shaders"
        );

        // Verify a real `rmtr` terrain shader extracts named per-layer texture bindings.
        if let Some(rmtr) = cache.map.first(Group::new(b"rmtr")) {
            let sh = read_shader(&cache.map, rmtr.datum).expect("parse rmtr");
            assert!(!sh.textures.is_empty(), "{fname}: rmtr had 0 textures");
            assert!(!sh.terrain_layers.is_empty(), "{fname}: rmtr had 0 terrain layers");
        }

        // Live DEFLATE + DXGI decode of the first decodable `bitm` tag in the map.
        let bitm_datums: Vec<u32> = cache
            .map
            .tags
            .iter()
            .filter(|t| t.group == Group::new(b"bitm") && t.offset.is_some())
            .take(32)
            .map(|t| t.datum)
            .collect();
        let decoded = bitm_datums
            .into_iter()
            .find_map(|d| decode_top_mip(&mut cache, d, 0).ok());
        let (desc, img) = decoded.unwrap_or_else(|| panic!("{fname}: failed to decode any Reach bitm resource"));
        assert!(desc.width > 0 && desc.height > 0);
        assert_eq!(img.rgba.len(), (img.width * img.height * 4) as usize);
    }
}

/// Optional live MCC test: verifies Halo: Reach pushing phantoms (`lifts`),
/// trigger volumes (`is_kill`/`is_safe`), soft ceilings (`sddt`), and full
/// staging (`placement.json` + `stage_ir.json`) on retail Reach maps.
#[test]
fn optional_live_reach_mcc_extracts_lifts_trigger_volumes_and_soft_ceilings() {
    let mcc_root = std::env::var_os("MCC_DIR")
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("ProgramFiles(x86)").map(|pf| {
                PathBuf::from(pf)
                    .join("Steam")
                    .join("steamapps")
                    .join("common")
                    .join("Halo The Master Chief Collection")
            })
        });
    let Some(reach_dir) = mcc_root
        .map(|r| r.join("haloreach").join("maps"))
        .filter(|p| p.is_dir())
    else {
        return;
    };

    for fname in [
        "20_sword_slayer.map",
        "35_island.map",
        "cex_beaver_creek.map",
        "forge_halo.map",
    ] {
        let path = reach_dir.join(fname);
        if !path.is_file() {
            continue;
        }
        let cache = Cache::open(&path, None).unwrap();
        let tvs = blam_cache::reach::scenario::extract_trigger_volumes(&cache.map);
        assert!(!tvs.is_empty(), "{fname}: expected trigger volumes");
        for tv in &tvs {
            assert!(!tv.name.is_empty(), "{fname}: empty trigger volume name");
            assert!(
                tv.position.iter().all(|v| v.is_finite())
                    && tv.extents.iter().all(|v| v.is_finite())
                    && tv.forward.iter().all(|v| v.is_finite())
                    && tv.up.iter().all(|v| v.is_finite()),
                "{fname}: non-finite trigger volume fields on {}",
                tv.name
            );
        }
        if fname == "20_sword_slayer.map" {
            assert!(
                tvs.iter().any(|v| v.is_kill),
                "{fname}: expected kill trigger volumes"
            );
        }

        let scs = blam_cache::reach::scenario::extract_soft_ceilings(&cache.map);
        assert!(!scs.is_empty(), "{fname}: expected soft ceilings");
        for sc in &scs {
            assert!(sc.plane_count > 0 && sc.plane_count == sc.planes.len());
            assert!(matches!(
                sc.kind.as_str(),
                "soft_ceiling" | "slip_surface" | "soft_kill"
            ));
        }

        // Verify pushing phantoms resolve on placed object definitions in maps with lifts.
        if matches!(fname, "20_sword_slayer.map" | "forge_halo.map") {
            let lift_count: usize = cache
                .map
                .tags
                .iter()
                .filter(|t| {
                    matches!(t.group.name().as_str(), "scen" | "bloc" | "eqip" | "mach")
                        && t.offset.is_some()
                })
                .map(|t| blam_cache::reach::phantom::lifts(&cache.map, t.datum).len())
                .sum();
            assert!(lift_count > 0, "{fname}: expected pushing physics phantoms");
        }
    }

    // End-to-end staging check on `20_sword_slayer.map` -> `placement.json` + `stage_ir.json`.
    let sword = reach_dir.join("20_sword_slayer.map");
    if sword.is_file() {
        let mut cache = Cache::open(&sword, None).unwrap();
        let out_dir = std::env::temp_dir().join("blam_cache_live_reach_sword_lifts_test");
        let _ = std::fs::remove_dir_all(&out_dir);
        blam_cache::reach::stage::stage(&mut cache, &out_dir).expect("stage 20_sword_slayer");

        let placement_text = std::fs::read_to_string(out_dir.join("placement.json")).unwrap();
        let placement: serde_json::Value = serde_json::from_str(&placement_text).unwrap();
        let lifts = placement["lifts"].as_array().expect("lifts array");
        assert!(!lifts.is_empty(), "20_sword_slayer must stage lifts");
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
                    "phantom forward must be unit length, got {len}"
                );
                assert!(
                    ph["shape"]["planes"].is_array() || ph["shape"]["pill"].is_array(),
                    "phantom shape must be planes or pill"
                );
            }
        }
        assert!(!placement["trigger_volumes"].as_array().unwrap().is_empty());
        assert!(placement["soft_ceilings"].as_array().unwrap().len() >= 2);

        let ir = blam_cache::ir::from_legacy_staging(&out_dir).unwrap();
        assert_eq!(ir.profile, EngineProfile::HaloReachMcc);
        assert!(ir.placements.lifts_count > 0);
        assert!(!ir.trigger_volumes.is_empty());
        assert!(ir.trigger_volumes.iter().any(|v| v.is_kill));
        assert!(ir.soft_ceilings.len() >= 2);
        let _ = std::fs::remove_dir_all(&out_dir);
    }
}
