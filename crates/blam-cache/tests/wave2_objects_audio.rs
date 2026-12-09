//! Wave 2 Track B (`G3.1`, `G3.2`, `G3.3`, `G3.5`, `G6.1`) integration tests.
//!
//! Includes self-contained synthetic binary tests for every new module plus
//! optional live MCC integration tests gated cleanly on `MCC_DIR` or default
//! Steam installation paths.

use std::path::PathBuf;

use blam_cache::detect::Game;
use blam_cache::{h1, h3, h4, reach};

fn put_u16(b: &mut [u8], o: usize, v: u16) {
    b[o..o + 2].copy_from_slice(&v.to_le_bytes());
}
fn put_i16(b: &mut [u8], o: usize, v: i16) {
    b[o..o + 2].copy_from_slice(&v.to_le_bytes());
}
fn put_u32(b: &mut [u8], o: usize, v: u32) {
    b[o..o + 4].copy_from_slice(&v.to_le_bytes());
}
fn put_u64(b: &mut [u8], o: usize, v: u64) {
    b[o..o + 8].copy_from_slice(&v.to_le_bytes());
}
fn put_f32(b: &mut [u8], o: usize, v: f32) {
    b[o..o + 4].copy_from_slice(&v.to_le_bytes());
}
fn put_str(b: &mut [u8], o: usize, s: &str) {
    b[o..o + s.len()].copy_from_slice(s.as_bytes());
    b[o + s.len()] = 0;
}

fn find_mcc_dir() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("MCC_DIR") {
        let p = PathBuf::from(dir);
        if p.is_dir() {
            return Some(p);
        }
    }
    #[cfg(windows)]
    {
        for candidate in [
            r"C:\Program Files (x86)\Steam\steamapps\common\Halo The Master Chief Collection",
            r"C:\Program Files\Steam\steamapps\common\Halo The Master Chief Collection",
        ] {
            let p = PathBuf::from(candidate);
            if p.is_dir() {
                return Some(p);
            }
        }
    }
    None
}

// ============================================================================
// Synthetic Cache Builders
// ============================================================================

struct SynthSpec<'a> {
    groups: &'a [&'a [u8; 4]],
    strings: &'a [&'a str],
    tag_defs: &'a [(u16, u16, &'a str, usize)],
    tag_sz: usize,
}

fn build_h3_image<F>(spec: SynthSpec<'_>, fill: F) -> Vec<u8>
where
    F: FnOnce(&mut [u8], &dyn Fn(usize) -> u32),
{
    let debug_off: usize = h3::cache::HEADER_SIZE;
    let debug_sz: usize = 0x1000;
    let res_off: usize = debug_off + debug_sz;
    let res_sz: usize = 0x400;
    let tag_off: usize = res_off + res_sz;
    let mut img = vec![0u8; tag_off + spec.tag_sz];
    let vbase: u64 = 0x1000_0000;
    let to_va = |off: usize| -> u64 { vbase + (off - tag_off) as u64 };
    let to_ptr = |off: usize| -> u32 { ((to_va(off) >> 2) & 0xFFFF_FFFF) as u32 };

    // Header
    img[0..4].copy_from_slice(b"daeh");
    put_u32(&mut img, 0x04, 13);
    img[0x0C] = 2; // Halo 3
    put_str(&mut img, 0xA0, "synth_h3");
    put_str(&mut img, 0xC0, "synth_map");
    put_str(&mut img, 0xE0, "levels\\synth\\synth");

    // String IDs + Tag Names in debug section
    let sidx = debug_off;
    let sbuf = debug_off + 0x200;
    let nidx = debug_off + 0x600;
    let nbuf = debug_off + 0x800;
    put_u32(&mut img, 0x20, spec.tag_defs.len() as u32);
    put_u32(&mut img, 0x24, nbuf as u32);
    put_u32(&mut img, 0x2C, nidx as u32);
    put_u32(&mut img, 0x30, spec.strings.len() as u32);
    put_u32(&mut img, 0x34, sbuf as u32);
    put_u32(&mut img, 0x3C, sidx as u32);
    put_u32(&mut img, 0x40, 1);
    put_u32(&mut img, 0x44, debug_off as u32 + 0xF00);
    put_u32(&mut img, debug_off + 0xF00, spec.strings.len() as u32);

    let mut cur = sbuf;
    for (i, s) in spec.strings.iter().enumerate() {
        put_u32(&mut img, sidx + i * 4, (cur - sbuf) as u32);
        put_str(&mut img, cur, s);
        cur += s.len() + 1;
    }
    let mut ncur = nbuf;
    for (i, (_, _, name, _)) in spec.tag_defs.iter().enumerate() {
        put_u32(&mut img, nidx + i * 4, (ncur - nbuf) as u32);
        put_str(&mut img, ncur, name);
        ncur += name.len() + 1;
    }

    // Section table (+0x4CC mask=0, +0x4DC 4*(off, sz))
    put_u32(&mut img, 0x4DC, debug_off as u32);
    put_u32(&mut img, 0x4DC + 4, debug_sz as u32);
    put_u32(&mut img, 0x4DC + 8, res_off as u32);
    put_u32(&mut img, 0x4DC + 12, res_sz as u32);
    put_u32(&mut img, 0x4DC + 16, tag_off as u32);
    put_u32(&mut img, 0x4DC + 20, spec.tag_sz as u32);

    let idx_hdr = tag_off;
    let groups_at = tag_off + 0x80;
    let inst_at = tag_off + 0x200;
    put_u64(&mut img, 0x2E0, vbase);
    put_u64(&mut img, 0x2E8, to_va(idx_hdr));

    put_u64(&mut img, idx_hdr, spec.groups.len() as u64);
    put_u64(&mut img, idx_hdr + 0x08, to_va(groups_at));
    put_u64(&mut img, idx_hdr + 0x10, spec.tag_defs.len() as u64);
    put_u64(&mut img, idx_hdr + 0x18, to_va(inst_at));
    img[idx_hdr + 0x44..idx_hdr + 0x48].copy_from_slice(b"sgat");

    for (gi, g) in spec.groups.iter().enumerate() {
        let fourcc = u32::from_be_bytes(**g);
        put_u32(&mut img, groups_at + gi * 16, fourcc);
    }
    for (ti, (gi, salt, _, rel)) in spec.tag_defs.iter().enumerate() {
        let off = inst_at + ti * 8;
        put_u16(&mut img, off, *gi);
        put_u16(&mut img, off + 2, *salt);
        put_u32(&mut img, off + 4, to_ptr(tag_off + *rel));
    }

    fill(&mut img[tag_off..], &|rel| to_ptr(tag_off + rel));
    img
}

fn build_reach_image<F>(spec: SynthSpec<'_>, fill: F) -> Vec<u8>
where
    F: FnOnce(&mut [u8], &dyn Fn(usize) -> u32),
{
    let debug_off: usize = reach::cache::HEADER_SIZE;
    let debug_sz: usize = 0x1000;
    let res_off: usize = debug_off + debug_sz;
    let res_sz: usize = 0x400;
    let tag_off: usize = res_off + res_sz;
    let mut img = vec![0u8; tag_off + spec.tag_sz];
    let pbase: u64 = 0x1_8000_0000 - spec.tag_sz as u64;
    let vbase: u64 = 0x2000_0000;
    let to_va = |off: usize| -> u64 { vbase + (off - tag_off) as u64 };
    let to_ptr = |off: usize| -> u32 { (((pbase + (off - tag_off) as u64) >> 2) & 0xFFFF_FFFF) as u32 };

    img[0..4].copy_from_slice(b"daeh");
    put_u32(&mut img, 0x04, 13);
    img[0x0C] = 6; // Halo: Reach
    put_str(&mut img, 0xA0, "synth_reach");
    put_str(&mut img, 0xC0, "synth_reach");
    put_str(&mut img, 0xE0, "levels\\synth\\reach");

    let sidx = debug_off;
    let sbuf = debug_off + 0x200;
    let nidx = debug_off + 0x600;
    let nbuf = debug_off + 0x800;
    put_u32(&mut img, 0x20, spec.tag_defs.len() as u32);
    put_u32(&mut img, 0x24, nbuf as u32);
    put_u32(&mut img, 0x2C, nidx as u32);
    put_u32(&mut img, 0x30, spec.strings.len() as u32);
    put_u32(&mut img, 0x34, sbuf as u32);
    put_u32(&mut img, 0x3C, sidx as u32);
    put_u32(&mut img, 0x40, 1);
    put_u32(&mut img, 0x44, debug_off as u32 + 0xF00);
    put_u32(&mut img, debug_off + 0xF00, spec.strings.len() as u32);

    let mut cur = sbuf;
    for (i, s) in spec.strings.iter().enumerate() {
        put_u32(&mut img, sidx + i * 4, (cur - sbuf) as u32);
        put_str(&mut img, cur, s);
        cur += s.len() + 1;
    }
    let mut ncur = nbuf;
    for (i, (_, _, name, _)) in spec.tag_defs.iter().enumerate() {
        put_u32(&mut img, nidx + i * 4, (ncur - nbuf) as u32);
        put_str(&mut img, ncur, name);
        ncur += name.len() + 1;
    }

    put_u32(&mut img, 0x4DC, debug_off as u32);
    put_u32(&mut img, 0x4DC + 4, debug_sz as u32);
    put_u32(&mut img, 0x4DC + 8, res_off as u32);
    put_u32(&mut img, 0x4DC + 12, res_sz as u32);
    put_u32(&mut img, 0x4DC + 16, tag_off as u32);
    put_u32(&mut img, 0x4DC + 20, spec.tag_sz as u32);

    let idx_hdr = tag_off;
    let groups_at = tag_off + 0x80;
    let inst_at = tag_off + 0x200;
    put_u64(&mut img, 0x2E0, vbase);
    put_u64(&mut img, 0x2E8, to_va(idx_hdr));

    put_u32(&mut img, idx_hdr, spec.groups.len() as u32);
    put_u64(&mut img, idx_hdr + 0x08, to_va(groups_at));
    put_u32(&mut img, idx_hdr + 0x10, spec.tag_defs.len() as u32);
    put_u64(&mut img, idx_hdr + 0x18, to_va(inst_at));
    img[idx_hdr + 0x48..idx_hdr + 0x4C].copy_from_slice(b"sgat");

    for (gi, g) in spec.groups.iter().enumerate() {
        let fourcc = u32::from_be_bytes(**g);
        put_u32(&mut img, groups_at + gi * 16, fourcc);
    }
    for (ti, (gi, salt, _, rel)) in spec.tag_defs.iter().enumerate() {
        let off = inst_at + ti * 8;
        put_u16(&mut img, off, *gi);
        put_u16(&mut img, off + 2, *salt);
        put_u32(&mut img, off + 4, to_ptr(tag_off + *rel));
    }

    fill(&mut img[tag_off..], &|rel| to_ptr(tag_off + rel));
    img
}

fn build_gen4_image<F>(game_byte: u8, spec: SynthSpec<'_>, fill: F) -> Vec<u8>
where
    F: FnOnce(&mut [u8], &dyn Fn(usize) -> u32),
{
    let debug_off: usize = h4::HEADER_SIZE;
    let debug_sz: usize = 0x1000;
    let res_off: usize = debug_off + debug_sz;
    let res_sz: usize = 0x400;
    let tag_off: usize = res_off + res_sz;
    let mut img = vec![0u8; tag_off + spec.tag_sz];
    let pbase: u64 = 0x1_8000_0000 - spec.tag_sz as u64;
    let vbase: u64 = 0x2000_0000;
    let to_va = |off: usize| -> u64 { vbase + (off - tag_off) as u64 };
    let to_ptr = |off: usize| -> u32 { (((pbase + (off - tag_off) as u64) >> 2) & 0xFFFF_FFFF) as u32 };

    let total = img.len() as u32;
    img[0..4].copy_from_slice(b"daeh");
    put_u32(&mut img, 0x04, 13);
    put_u32(&mut img, 0x08, total);
    img[0x0C] = game_byte;
    img[0x0D] = 0x02;
    put_str(&mut img, 0x98, "synth_gen4");
    put_str(&mut img, 0xB8, "synth_gen4");
    put_str(&mut img, 0xD8, "levels\\multi\\synth\\synth");

    let sidx = debug_off + 0x200;
    let sbuf = debug_off + 0x400;
    let nidx = debug_off + 0x800;
    let nbuf = debug_off + 0xA00;
    put_u32(&mut img, 0x20, spec.tag_defs.len() as u32);
    put_u32(&mut img, 0x24, nbuf as u32);
    put_u32(&mut img, 0x2C, nidx as u32);
    put_u32(&mut img, 0x30, spec.strings.len() as u32);
    put_u32(&mut img, 0x34, sbuf as u32);
    put_u32(&mut img, 0x3C, sidx as u32);
    put_u32(&mut img, 0x40, 1);
    put_u32(&mut img, 0x44, debug_off as u32 + 0xF00);
    put_u32(&mut img, debug_off + 0xF00, spec.strings.len() as u32);

    let mut cur = sbuf;
    for (i, s) in spec.strings.iter().enumerate() {
        put_u32(&mut img, sidx + i * 4, (cur - sbuf) as u32);
        put_str(&mut img, cur, s);
        cur += s.len() + 1;
    }
    let mut ncur = nbuf;
    for (i, (_, _, name, _)) in spec.tag_defs.iter().enumerate() {
        put_u32(&mut img, nidx + i * 4, (ncur - nbuf) as u32);
        put_str(&mut img, ncur, name);
        ncur += name.len() + 1;
    }

    put_u32(&mut img, 0x4D4, debug_off as u32);
    put_u32(&mut img, 0x4D8, debug_sz as u32);
    put_u32(&mut img, 0x4DC, res_off as u32);
    put_u32(&mut img, 0x4E0, res_sz as u32);
    put_u32(&mut img, 0x4E4, tag_off as u32);
    put_u32(&mut img, 0x4E8, spec.tag_sz as u32);
    img[h4::HEADER_SIZE - 4..h4::HEADER_SIZE].copy_from_slice(b"toof");

    let idx_hdr = tag_off;
    let groups_at = tag_off + 0x80;
    let inst_at = tag_off + 0x200;
    put_u64(&mut img, 0x2D8, vbase);
    put_u64(&mut img, 0x2E0, to_va(idx_hdr));

    put_u32(&mut img, idx_hdr, spec.groups.len() as u32);
    put_u64(&mut img, idx_hdr + 0x08, to_va(groups_at));
    put_u32(&mut img, idx_hdr + 0x10, spec.tag_defs.len() as u32);
    put_u64(&mut img, idx_hdr + 0x18, to_va(inst_at));
    img[idx_hdr + 0x48..idx_hdr + 0x4C].copy_from_slice(b"sgat");

    for (gi, g) in spec.groups.iter().enumerate() {
        let fourcc = u32::from_be_bytes(**g);
        put_u32(&mut img, groups_at + gi * 16, fourcc);
    }
    for (ti, (gi, salt, _, rel)) in spec.tag_defs.iter().enumerate() {
        let off = inst_at + ti * 8;
        put_u16(&mut img, off, *gi);
        put_u16(&mut img, off + 2, *salt);
        put_u32(&mut img, off + 4, to_ptr(tag_off + *rel));
    }

    fill(&mut img[tag_off..], &|rel| to_ptr(tag_off + rel));
    img
}

// ============================================================================
// Synthetic G3.1 Props Tests (H3, Reach, Gen4)
// ============================================================================

#[test]
fn h3_props_extracts_physics_damage_functions_and_h2_json() {
    let groups: &[&[u8; 4]] = &[b"bloc", b"hlmt", b"phmo", b"effe", b"jpt!", b"snd!", b"decs"];
    let strings = &["", "body", "core", "imp_fn", "exp_fn", "fx_att"];
    let defs = &[
        (0, 1, "objects\\gear\\coil", 0x400),
        (1, 2, "objects\\gear\\coil", 0x600),
        (2, 3, "objects\\gear\\coil", 0x800),
        (3, 4, "fx\\boom", 0xA00),
        (4, 5, "damage\\boom", 0xB00),
        (5, 6, "sound\\boom", 0xB40),
        (6, 7, "decal\\scorch", 0xB80),
    ];
    let datum = |i: usize| ((defs[i].1 as u32) << 16) | i as u32;
    let put_ref = |b: &mut [u8], o: usize, g: &[u8; 4], i: usize| {
        put_u32(b, o, u32::from_be_bytes(*g));
        put_u32(b, o + 12, datum(i));
    };

    let bytes = build_h3_image(
        SynthSpec {
            groups,
            strings,
            tag_defs: defs,
            tag_sz: 0x2000,
        },
        |tags, to_ptr| {
            // bloc
            put_ref(tags, 0x400 + 0x34, b"hlmt", 1);
            put_u32(tags, 0x400 + 0xAC, 1);
            put_u32(tags, 0x400 + 0xB0, to_ptr(0x1000));
            put_u32(tags, 0x1000 + 0x04, 3); // imp_fn
            put_u32(tags, 0x1000 + 0x08, 4); // exp_fn
            put_u32(tags, 0x400 + 0xBC, 1);
            put_u32(tags, 0x400 + 0xC0, to_ptr(0x1080));
            put_ref(tags, 0x1080, b"effe", 3);
            put_u32(tags, 0x1080 + 0x10, 5);

            // hlmt -> phmo + new_damage_info
            put_ref(tags, 0x600 + 0x30, b"phmo", 2);
            put_u32(tags, 0x600 + 0x88, 1);
            put_u32(tags, 0x600 + 0x8C, to_ptr(0x1100));
            put_f32(tags, 0x1100 + 0x0C, 35.0);
            put_u32(tags, 0x1100 + 0x68, 1);
            put_u32(tags, 0x1100 + 0x6C, to_ptr(0x1200));
            put_u32(tags, 0x1200, 1); // body
            put_u32(tags, 0x1200 + 0x0C, 1);
            put_u32(tags, 0x1200 + 0x10, to_ptr(0x1300));
            put_u32(tags, 0x1300 + 0x04, 0x10);
            put_f32(tags, 0x1300 + 0x08, 0.75);
            put_ref(tags, 0x1300 + 0x10, b"effe", 3);
            put_ref(tags, 0x1300 + 0x30, b"jpt!", 4);
            put_u32(tags, 0x1300 + 0x40, 2); // core
            put_f32(tags, 0x1300 + 0x64, 0.25);

            // phmo rigid body
            put_u32(tags, 0x800 + 0x58, 1);
            put_u32(tags, 0x800 + 0x5C, to_ptr(0x1400));
            put_f32(tags, 0x1400 + 0x14, 42.5);
            put_u16(tags, 0x1400 + 0x1A, 2);
            put_u32(tags, 0x800 + 0xE8, 1);
            put_u32(tags, 0x800 + 0xEC, to_ptr(0x1500));

            // effe tag referencing snd! + decs
            put_ref(tags, 0xA00 + 0x10, b"snd!", 5);
            put_ref(tags, 0xA00 + 0x20, b"decs", 6);
        },
    );

    let map = h3::CacheFile::from_image("synth_h3.map".into(), bytes).expect("h3 map");
    let bloc = map.first(h3::Group::new(b"bloc")).expect("bloc");
    let bloc_tag = h3::Tag {
        entry: bloc,
        root: h3::Struct {
            file: &map,
            at: bloc.offset.unwrap(),
        },
    };
    let phys = h3::props::physics(&bloc_tag).expect("physics");
    assert_eq!(phys.motion, 2);
    assert!((phys.mass - 42.5).abs() < 1e-4);
    assert_eq!(phys.constraints, 1);

    let dmg = h3::props::damage(&map, &bloc_tag).expect("damage");
    assert_eq!(dmg.vitality, 35.0);
    assert_eq!(dmg.responses.len(), 1);
    assert_eq!(dmg.responses[0].section, "body");
    assert_eq!(dmg.responses[0].sounds, vec!["sound\\boom"]);
    assert_eq!(dmg.responses[0].decals, vec!["decal\\scorch"]);

    let fns = h3::props::functions(&bloc_tag);
    assert_eq!(fns, vec![("imp_fn".into(), "exp_fn".into())]);
    let atts = h3::props::attachments(&bloc_tag);
    assert_eq!(atts.len(), 1);
    assert_eq!(atts[0].marker, "fx_att");

    let prop = h3::props::PropSummary {
        tag_path: bloc.name.clone(),
        physics: Some(phys),
        damage: Some(dmg),
        functions: fns,
        attachments: atts,
    };
    let json = prop.to_h2_prop_json();
    assert_eq!(json["h2_physics"]["motion"], 2);
    assert_eq!(json["h2_damage"]["vitality"], 35.0);
}

#[test]
fn reach_and_gen4_props_extract_physics_damage_and_h2_json() {
    let groups: &[&[u8; 4]] = &[b"bloc", b"hlmt", b"phmo", b"effe", b"jpt!", b"snd!"];
    let strings = &["", "body", "core", "imp_r", "exp_r", "fx_r"];
    let defs = &[
        (0, 1, "objects\\coil", 0x400),
        (1, 2, "objects\\coil", 0x700),
        (2, 3, "objects\\coil", 0x900),
        (3, 4, "fx\\boom", 0xB00),
        (4, 5, "damage\\boom", 0xC00),
        (5, 6, "sound\\boom", 0xC40),
    ];
    let datum = |i: usize| ((defs[i].1 as u32) << 16) | i as u32;
    let put_ref = |b: &mut [u8], o: usize, g: &[u8; 4], i: usize| {
        put_u32(b, o, u32::from_be_bytes(*g));
        put_u32(b, o + 12, datum(i));
    };

    // Reach props
    let reach_bytes = build_reach_image(
        SynthSpec {
            groups,
            strings,
            tag_defs: defs,
            tag_sz: 0x2000,
        },
        |tags, to_ptr| {
            put_ref(tags, 0x400 + 0x64, b"hlmt", 1);
            put_u32(tags, 0x400 + 0xEC, 1);
            put_u32(tags, 0x400 + 0xF0, to_ptr(0x1000));
            put_u32(tags, 0x1000 + 0x04, 3);
            put_u32(tags, 0x1000 + 0x08, 4);
            put_u32(tags, 0x400 + 0x104, 1);
            put_u32(tags, 0x400 + 0x108, to_ptr(0x1080));
            put_ref(tags, 0x1080, b"effe", 3);
            put_u32(tags, 0x1080 + 0x10, 5);

            put_ref(tags, 0x700 + 0x30, b"phmo", 2);
            put_f32(tags, 0x700 + 0xD0, 30.0);
            put_u32(tags, 0x700 + 0xE0, 1);
            put_u32(tags, 0x700 + 0xE4, to_ptr(0x1200));
            put_u32(tags, 0x1200, 1);
            put_u32(tags, 0x1200 + 0x84, 1);
            put_u32(tags, 0x1200 + 0x88, to_ptr(0x1300));
            put_f32(tags, 0x1300 + 0x08, 0.99);
            put_ref(tags, 0x1300 + 0x0C, b"effe", 3);
            put_ref(tags, 0x1300 + 0x34, b"jpt!", 4);
            put_u32(tags, 0x1300 + 0x1C, 2);

            put_u32(tags, 0x900 + 0x5C, 1);
            put_u32(tags, 0x900 + 0x60, to_ptr(0x1400));
            put_f32(tags, 0x1400 + 0x14, 15.0);
            put_u16(tags, 0x1400 + 0x1C, 2);

            put_ref(tags, 0xB00 + 0x10, b"snd!", 5);
        },
    );
    let rmap = reach::CacheFile::from_image("synth_reach.map".into(), reach_bytes).expect("reach map");
    let rbloc = rmap.first(reach::Group::new(b"bloc")).unwrap();
    let rphys = reach::props::physics(&rmap, rbloc).unwrap();
    assert_eq!(rphys.motion, 2);
    assert!((rphys.mass - 15.0).abs() < 1e-4);
    let rdmg = reach::props::damage(&rmap, rbloc).unwrap();
    assert_eq!(rdmg.vitality, 30.0);
    assert_eq!(rdmg.responses[0].sounds, vec!["sound\\boom"]);
    assert_eq!(reach::props::functions(&rmap, rbloc), vec![("imp_r".into(), "exp_r".into())]);
    assert_eq!(reach::props::attachments(&rmap, rbloc).len(), 1);

    // Gen4 props
    let h4_bytes = build_gen4_image(
        3,
        SynthSpec {
            groups,
            strings,
            tag_defs: defs,
            tag_sz: 0x2000,
        },
        |tags, to_ptr| {
            put_ref(tags, 0x400 + 0x64, b"hlmt", 1);
            put_u32(tags, 0x400 + 0xF0, 1);
            put_u32(tags, 0x400 + 0xF4, to_ptr(0x1000));
            put_u32(tags, 0x1000 + 0x04, 3);
            put_u32(tags, 0x1000 + 0x08, 4);
            put_u32(tags, 0x400 + 0x118, 1);
            put_u32(tags, 0x400 + 0x11C, to_ptr(0x1080));
            put_ref(tags, 0x1080, b"effe", 3);
            put_u32(tags, 0x1080 + 0x10, 5);

            put_ref(tags, 0x700 + 0x30, b"phmo", 2);
            put_f32(tags, 0x700 + 0x104, 600.0);
            put_u32(tags, 0x700 + 0x114, 1);
            put_u32(tags, 0x700 + 0x118, to_ptr(0x1200));
            put_u32(tags, 0x1200, 1);
            put_u32(tags, 0x1200 + 0x84, 1);
            put_u32(tags, 0x1200 + 0x88, to_ptr(0x1300));
            put_f32(tags, 0x1300 + 0x0C, 0.5);
            put_ref(tags, 0x1300 + 0x10, b"effe", 3);
            put_ref(tags, 0x1300 + 0x38, b"jpt!", 4);

            put_u32(tags, 0x900 + 0x5C, 1);
            put_u32(tags, 0x900 + 0x60, to_ptr(0x1400));
            put_f32(tags, 0x1400 + 0x14, 120.0);
            put_u16(tags, 0x1400 + 0x1C, 3);
            put_u32(tags, 0x900 + 0xE0, 2);
            put_u32(tags, 0x900 + 0xE4, to_ptr(0x1500));

            put_ref(tags, 0xB00 + 0x10, b"snd!", 5);
        },
    );
    let h4map = h4::CacheFile::from_image("synth_h4.map".into(), h4_bytes).expect("h4 map");
    let h4bloc = h4map.singleton(h4::Group::new(b"bloc")).unwrap();
    let h4phys = h4::props::physics(&h4map, h4bloc).unwrap();
    assert_eq!(h4phys.motion, 3);
    assert_eq!(h4phys.constraints, 2);
    let h4dmg = h4::props::damage(&h4map, h4bloc).unwrap();
    assert_eq!(h4dmg.vitality, 600.0);
    assert_eq!(h4dmg.responses[0].threshold, 0.5);
    assert_eq!(h4::props::functions(&h4map, h4bloc), vec![("imp_r".into(), "exp_r".into())]);
    assert_eq!(h4::props::attachments(&h4map, h4bloc).len(), 1);
}

// ============================================================================
// Synthetic G3.2 Devices, G3.3 Decorators, G3.5 Models & Sockets
// ============================================================================

#[test]
fn reach_and_gen4_devices_extract_groups_placements_and_h2_json() {
    let groups: &[&[u8; 4]] = &[b"scnr", b"mach", b"ctrl", b"snd!"];
    let defs = &[
        (0, 1, "levels\\synth\\scnr", 0x400),
        (1, 2, "objects\\door", 0xD00),
        (2, 3, "objects\\switch", 0x1000),
        (3, 4, "sound\\press", 0x1300),
    ];
    let datum = |i: usize| ((defs[i].1 as u32) << 16) | i as u32;
    let put_ref = |b: &mut [u8], o: usize, g: &[u8; 4], i: usize| {
        put_u32(b, o, u32::from_be_bytes(*g));
        put_u32(b, o + 12, datum(i));
    };

    // Reach devices
    let rbytes = build_reach_image(
        SynthSpec {
            groups,
            strings: &[""],
            tag_defs: defs,
            tag_sz: 0x3000,
        },
        |tags, to_ptr| {
            put_u32(tags, 0x400 + 0x174, 1);
            put_u32(tags, 0x400 + 0x178, to_ptr(0x1500));
            put_str(tags, 0x1500, "door_grp");
            put_f32(tags, 0x1500 + 0x20, 0.5);
            put_u16(tags, 0x1500 + 0x24, 1);

            put_u32(tags, 0x400 + 0x180, 1);
            put_u32(tags, 0x400 + 0x184, to_ptr(0x1600));
            put_u32(tags, 0x400 + 0x18C, 1);
            put_u32(tags, 0x400 + 0x190, to_ptr(0x1700));
            put_ref(tags, 0x1700, b"mach", 1);
            put_i16(tags, 0x1600, 0);
            put_f32(tags, 0x1600 + 0x08, 12.0);
            put_i16(tags, 0x1600 + 0x70, 0);
            put_i16(tags, 0x1600 + 0x72, 0);

            put_u32(tags, 0x400 + 0x1B0, 1);
            put_u32(tags, 0x400 + 0x1B4, to_ptr(0x1800));
            put_u32(tags, 0x400 + 0x1BC, 1);
            put_u32(tags, 0x400 + 0x1C0, to_ptr(0x1900));
            put_ref(tags, 0x1900, b"ctrl", 2);
            put_i16(tags, 0x1800, 0);
            put_f32(tags, 0x1800 + 0x08, 14.0);
            put_i16(tags, 0x1800 + 0x70, 0);
            put_u16(tags, 0x1800 + 0x7E, 2);

            put_f32(tags, 0xD00 + 0x174, 2.5);
            put_f32(tags, 0xD00 + 0x1FC, 3.0);
            put_f32(tags, 0xD00 + 0x204, 1.5);
            put_ref(tags, 0x1000 + 0x20C, b"snd!", 3);
        },
    );
    let rmap = reach::CacheFile::from_image("synth_r_dev.map".into(), rbytes).unwrap();
    let (rdevs, rgrps) = reach::device::devices(&rmap);
    assert_eq!(rgrps.len(), 1);
    assert_eq!(rgrps[0].name, "door_grp");
    assert_eq!(rdevs.len(), 2);
    let rjson = rdevs[0].to_h2_device_json(&rgrps);
    assert_eq!(rjson["h2_device"]["power_group"], 0);
    assert_eq!(rjson["device_groups"]["power"]["name"], "door_grp");
    let rspec = reach::device::inspect_device_tag(&rmap, datum(1)).unwrap();
    assert_eq!(rspec.position_transition_time, 2.5);
    assert_eq!(rspec.activation_radius, 3.0);
    let cspec = reach::device::inspect_device_tag(&rmap, datum(2)).unwrap();
    assert_eq!(cspec.press_sound.as_deref(), Some("sound\\press"));

    // Gen4 H2A MP (+4 placement delta)
    let hbytes = build_gen4_image(
        4, // Game::Halo2Anniversary
        SynthSpec {
            groups,
            strings: &[""],
            tag_defs: defs,
            tag_sz: 0x3000,
        },
        |tags, to_ptr| {
            put_u32(tags, 0x400 + 0x1C8, 1);
            put_u32(tags, 0x400 + 0x1CC, to_ptr(0x1500));
            put_str(tags, 0x1500, "lift_grp");

            put_u32(tags, 0x400 + 0x1D4, 1);
            put_u32(tags, 0x400 + 0x1D8, to_ptr(0x1600));
            put_u32(tags, 0x400 + 0x1E0, 1);
            put_u32(tags, 0x400 + 0x1E4, to_ptr(0x1700));
            put_ref(tags, 0x1700, b"mach", 1);
            put_i16(tags, 0x1600, 0);
            put_f32(tags, 0x1600 + 0x08, 7.0);
            put_i16(tags, 0x1600 + 0x7C, 0);
            put_u32(tags, 0x1600 + 0x84, 5);

            put_f32(tags, 0xD00 + 0x1E0, 4.0);
            put_u16(tags, 0xD00 + 0x284, 2);
            put_f32(tags, 0xD00 + 0x290, 1.25);
        },
    );
    let hmap = h4::CacheFile::from_image("synth_h2a_dev.map".into(), hbytes).unwrap();
    assert_eq!(hmap.game, Game::Halo2Anniversary);
    let (hdevs, hgrps) = h4::device::devices(&hmap);
    assert_eq!(hgrps[0].name, "lift_grp");
    assert_eq!(hdevs[0].pos[0], 7.0);
    let hspec = h4::device::inspect_device_tag(&hmap, datum(1)).unwrap();
    assert_eq!(hspec.machine_type, 2);
    assert_eq!(hspec.position_transition_time, 4.0);
}

#[test]
fn reach_and_gen4_decorators_and_models_decode_records_and_sockets() {
    let groups: &[&[u8; 4]] = &[b"sbsp", b"dctr", b"hlmt", b"mode", b"bloc", b"ligh"];
    let strings = &["", "body", "default", "fx_glow", "primary_scale"];
    let defs = &[
        (0, 1, "levels\\synth\\bsp", 0x400),
        (1, 2, "env\\grass", 0x800),
        (2, 3, "objects\\lamp_hlmt", 0x900),
        (3, 4, "objects\\lamp_mode", 0xB00),
        (4, 5, "objects\\lamp", 0xD00),
        (5, 6, "objects\\lamp_light", 0xF00),
    ];
    let datum = |i: usize| ((defs[i].1 as u32) << 16) | i as u32;
    let put_ref = |b: &mut [u8], o: usize, g: &[u8; 4], i: usize| {
        put_u32(b, o, u32::from_be_bytes(*g));
        put_u32(b, o + 12, datum(i));
    };

    // Gen 4 decorator + model test
    let hbytes = build_gen4_image(
        3,
        SynthSpec {
            groups,
            strings,
            tag_defs: defs,
            tag_sz: 0x3000,
        },
        |tags, to_ptr| {
            // sbsp dctr sets + cluster group
            put_u32(tags, 0x400 + 0x2AC, 1);
            put_u32(tags, 0x400 + 0x2B0, to_ptr(0x1100));
            put_ref(tags, 0x1100, b"dctr", 1);
            put_u32(tags, 0x400 + 0x154, 1);
            put_u32(tags, 0x400 + 0x158, to_ptr(0x1200));
            put_u32(tags, 0x1200 + 0x44, 1);
            put_u32(tags, 0x1200 + 0x48, to_ptr(0x1300));
            put_u16(tags, 0x1300, 2);
            put_f32(tags, 0x1300 + 0x18, 1.0);
            put_f32(tags, 0x1300 + 0x1C, 1.0);
            put_f32(tags, 0x1300 + 0x20, 1.0);

            // hlmt -> mode + variant + damage section
            put_ref(tags, 0x900, b"mode", 3);
            put_u32(tags, 0x900 + 0xC4, 1);
            put_u32(tags, 0x900 + 0xC8, to_ptr(0x1500));
            put_u32(tags, 0x1500, 2);
            put_u32(tags, 0x900 + 0x114, 1);
            put_u32(tags, 0x900 + 0x118, to_ptr(0x1600));
            put_u32(tags, 0x1600, 1);
            put_f32(tags, 0x1600 + 0x08, 0.5);

            // mode regions + marker_groups
            put_u32(tags, 0xB00 + 0x0C, 1);
            put_u32(tags, 0xB00 + 0x10, to_ptr(0x1700));
            put_u32(tags, 0x1700, 1); // body
            put_u32(tags, 0x1700 + 0x04, 1);
            put_u32(tags, 0x1700 + 0x08, to_ptr(0x1740));
            put_u32(tags, 0x1740, 2); // default
            put_i16(tags, 0x1740 + 0x04, 0);
            put_i16(tags, 0x1740 + 0x06, 1);

            put_u32(tags, 0xB00 + 0x3C, 1);
            put_u32(tags, 0xB00 + 0x40, to_ptr(0x1800));
            put_u32(tags, 0x1800, 3); // fx_glow
            put_u32(tags, 0x1800 + 0x04, 1);
            put_u32(tags, 0x1800 + 0x08, to_ptr(0x1840));
            put_f32(tags, 0x1840 + 0x04, 1.5);
            put_f32(tags, 0x1840 + 0x1C, 1.0);
            put_f32(tags, 0x1840 + 0x20, 1.0);

            // bloc -> ligh attachment (Gen 4 layout: type @ +0x08, rgb @ +0x0C..+0x18,
            // radius fn @ +0x28, intensity fn @ +0x54, inner/outer cones deg @ +0x70/+0x78)
            put_u32(tags, 0xD00 + 0x118, 1);
            put_u32(tags, 0xD00 + 0x11C, to_ptr(0x1900));
            put_ref(tags, 0x1900, b"ligh", 5);
            put_u32(tags, 0x1900 + 0x10, 3); // fx_glow
            put_u32(tags, 0xF00 + 0x08, 1); // spot/frustum
            put_f32(tags, 0xF00 + 0x0C, 0.8);
            put_f32(tags, 0xF00 + 0x10, 0.4);
            put_f32(tags, 0xF00 + 0x14, 0.2);
            put_u32(tags, 0xF00 + 0x28, 32);
            put_u32(tags, 0xF00 + 0x34, to_ptr(0x1A00));
            tags[0x1A00] = 1; // constant mapping fn
            put_f32(tags, 0x1A00 + 0x04, 9.0);
            put_u32(tags, 0xF00 + 0x54, 32);
            put_u32(tags, 0xF00 + 0x60, to_ptr(0x1A40));
            tags[0x1A40] = 1; // constant mapping fn
            put_f32(tags, 0x1A40 + 0x04, 3.5);
            put_f32(tags, 0xF00 + 0x70, 15.0);
            put_f32(tags, 0xF00 + 0x78, 30.0);
        },
    );
    let hmap = h4::CacheFile::from_image("synth_h4_dm.map".into(), hbytes).unwrap();
    let dsets = h4::decorator::sets(&hmap, datum(0));
    assert_eq!(dsets.len(), 1);
    assert_eq!(dsets[0].tag_path, "env\\grass");
    let dgrps = h4::decorator::groups(&hmap, datum(0));
    assert_eq!(dgrps.len(), 1);
    let mut rec = [0u8; 16];
    let packed: u32 = 2047 | (2047 << 11) | (1023 << 22);
    rec[0..4].copy_from_slice(&packed.to_le_bytes());
    rec[4] = 1;
    rec[7] = 2;
    rec[8..12].copy_from_slice(&[0u8, 127u8, 0u8, 0u8]);
    rec[12..16].copy_from_slice(&[255, 128, 64, 255]);
    let dec_r = reach::decorator::decode_record(
        &rec,
        &reach::decorator::DecoratorGroup {
            cluster: 0,
            set: 0,
            count: 1,
            buffer: 0,
            offset: 0,
            position_offset: [0.0; 3],
            radius: 1.0,
            position_scale: [10.0, 20.0, 30.0],
            centre: [0.0; 3],
            variant_ends: vec![],
        },
        "env\\grass".into(),
    );
    let dec_h = h4::decorator::decode_record(&rec, &dgrps[0], "env\\grass".into());
    assert_eq!(dec_r.pos, [10.0, 20.0, 30.0]);
    assert_eq!(dec_r.rot, dec_h.rot);
    assert_eq!(dec_r.scale, dec_h.scale);
    assert_eq!(dec_h.to_json()["asset"], "env\\grass");
    let hints = h4::decorator::to_pcg_scatter_hints(&[dec_h]);
    assert_eq!(hints[0].tag_class, "dctr");
    assert!(hints[0].provenance_locked);

    let msum = h4::model::inspect_model(&hmap, datum(2), Some(datum(4))).unwrap();
    assert_eq!(msum.regions[0].name, "body");
    assert_eq!(msum.regions[0].permutations[0].name, "default");
    assert_eq!(msum.attached_sockets.len(), 1);
    assert_eq!(msum.attached_sockets[0].sockets[0].pos[0], 1.5);
    let hl = msum.attached_sockets[0].light.as_ref().unwrap();
    assert_eq!(hl.light_type, 1);
    assert_eq!(hl.radius, 9.0);
    assert_eq!(hl.intensity, 3.5);
    assert!((hl.outer_cone - 30.0f32.to_radians()).abs() < 1e-4);
    assert!((hl.inner_cone - 15.0f32.to_radians()).abs() < 1e-4);
}

// ============================================================================
// Synthetic G6.1 Audio, Bank TOCs, ADPCM & WAV Export
// ============================================================================

#[test]
fn audio_wav_adpcm_lst_fsb5_fsb_info_and_akpk_parsers() {
    // 1. WAV PCM16 RIFF roundtrip
    let pcm = [0i16, 12000, -12000, 32767, -32768, 0];
    let wav = h1::sound::encode_wav_pcm16(44100, 2, &pcm).expect("wav");
    assert_eq!(&wav[0..4], b"RIFF");
    assert_eq!(&wav[8..12], b"WAVE");
    assert_eq!(wav.len(), 44 + pcm.len() * 2);

    // 2. Xbox ADPCM decode (1 mono 36-byte block -> 65 samples)
    let mut adpcm_blk = vec![0u8; 36];
    adpcm_blk[0..2].copy_from_slice(&500i16.to_le_bytes());
    adpcm_blk[4..].fill(0x21);
    let decoded = h1::sound::decode_xbox_adpcm(&adpcm_blk, 1);
    assert_eq!(decoded.len(), 65);
    assert_eq!(decoded[0], 500);

    // 3. H1 .lst.bin parser
    let mut lst = Vec::new();
    lst.extend_from_slice(&1u32.to_le_bytes());
    lst.extend_from_slice(&1u32.to_le_bytes());
    let name = b"sound\\sfx\\pistol";
    lst.extend_from_slice(&(name.len() as u32).to_le_bytes());
    lst.extend_from_slice(name);
    lst.extend_from_slice(&42u32.to_le_bytes());
    lst.extend_from_slice(&2u32.to_le_bytes());
    let parsed_lst = h1::sound::parse_lst_bin(&lst).expect("lst");
    assert_eq!(parsed_lst.len(), 1);
    assert_eq!(parsed_lst[0].tag_path, "sound\\sfx\\pistol");
    assert_eq!(parsed_lst[0].start_subsong, 42);

    // 4. H1 FSB5 header parser
    let mut fsb = vec![0u8; 32];
    fsb[0..4].copy_from_slice(b"FSB5");
    put_u32(&mut fsb, 4, 1);
    put_u32(&mut fsb, 8, 120);
    put_u32(&mut fsb, 24, 7);
    let fh = h1::sound::parse_fsb5_header(&fsb).expect("fsb5");
    assert_eq!(fh.num_samples, 120);
    assert_eq!(fh.codec_name(), "ima_adpcm");

    // 5. Reach .fsb.info parser (0x118 stride)
    let mut info = vec![0u8; 0x118];
    put_u32(&mut info, 0, 0xCAFE_BABE);
    put_str(&mut info, 0x18, "sound\\weapons\\ar\\fire");
    let idx = reach::sound::parse_fsb_info(&info);
    assert_eq!(
        idx.get(&0xCAFE_BABE).map(|(sub, p)| (*sub, p.as_str())),
        Some((1, "sound\\weapons\\ar\\fire"))
    );

    // 6. Gen4 AKPK .pck TOC parser
    let mut pck = vec![0u8; 0x1C + 4 + 24 + 24];
    pck[0..4].copy_from_slice(b"AKPK");
    put_u32(&mut pck, 4, 60);
    put_u32(&mut pck, 8, 1);
    put_u32(&mut pck, 12, 4);
    put_u32(&mut pck, 16, 24);
    put_u32(&mut pck, 20, 24);
    put_u32(&mut pck, 0x20, 1);
    put_u32(&mut pck, 0x24, 0x1122_3344);
    put_u32(&mut pck, 0x28, 2048);
    put_u32(&mut pck, 0x2C, 4096);
    put_u32(&mut pck, 0x30, 3);
    put_u32(&mut pck, 0x38, 1);
    put_u32(&mut pck, 0x3C, 0x5566_7788);
    let toc = h4::sound::parse_akpk_toc(&pck).expect("akpk");
    assert_eq!(toc.banks.len(), 1);
    assert_eq!(toc.banks[0].id, 0x1122_3344);
    assert_eq!(toc.banks[0].byte_offset(), Some(6144));
    assert_eq!(toc.streams.len(), 1);
    assert_eq!(toc.streams[0].id, 0x5566_7788);
}

#[test]
fn reach_and_gen4_sound_manifests_serialize_sounds_json() {
    let groups: &[&[u8; 4]] = &[b"snd!", b"sbnk", b"lsnd", b"snde"];
    let strings = &["", "main"];
    let defs = &[
        (0, 1, "sound\\event_fire", 0x400),
        (1, 2, "sound\\bank_main", 0x500),
        (2, 3, "sound\\wind_loop", 0x600),
        (3, 4, "sound\\cave_reverb", 0x700),
    ];
    let datum = |i: usize| ((defs[i].1 as u32) << 16) | i as u32;
    let put_ref = |b: &mut [u8], o: usize, g: &[u8; 4], i: usize| {
        put_u32(b, o, u32::from_be_bytes(*g));
        put_u32(b, o + 12, datum(i));
    };

    let hbytes = build_gen4_image(
        3,
        SynthSpec {
            groups,
            strings,
            tag_defs: defs,
            tag_sz: 0x2000,
        },
        |tags, to_ptr| {
            put_u32(tags, 0x400 + 0x0C, 0xABCD_1234);
            put_f32(tags, 0x400 + 0x18, 55.0);
            put_ref(tags, 0x400 + 0x28, b"sbnk", 1);

            put_u32(tags, 0x500 + 0x0C, 1);
            put_u32(tags, 0x500 + 0x10, to_ptr(0x900));
            put_u32(tags, 0x900, 0xDEAD_BEEF);

            put_f32(tags, 0x600 + 0x20, 30.0);
            put_u32(tags, 0x600 + 0x24, 1);
            put_u32(tags, 0x600 + 0x28, to_ptr(0x980));
            put_u32(tags, 0x980, 1);

            put_u32(tags, 0x700, 0x811c_9dc5);
            put_f32(tags, 0x700 + 0x04, 0.25);
            put_f32(tags, 0x700 + 0x08, 1.8);
        },
    );
    let hmap = h4::CacheFile::from_image("synth_h4_snd.map".into(), hbytes).unwrap();
    let manifest = h4::sound::extract_manifest(&hmap);
    assert_eq!(manifest.sounds.len(), 1);
    assert_eq!(manifest.sounds["sound\\event_fire"].wwise_short_id, 0xABCD_1234);
    assert_eq!(manifest.soundbanks["sound\\bank_main"].primary_ids, vec![0xDEAD_BEEF]);
    assert_eq!(manifest.loops["sound\\wind_loop"].tracks, vec!["main"]);
    let env = &manifest.sound_environments["sound\\cave_reverb"];
    assert_eq!(env.wwise_preset_hash, 0x811c_9dc5);
    assert!((env.decay_time - 1.8).abs() < 1e-4);
    assert!((env.reverb_intensity - (-12.0412)).abs() < 0.05);
    let doc = manifest.to_sounds_json();
    assert_eq!(doc["source"], "halo4_mcc");
}

// ============================================================================
// Optional Live MCC Integration Tests
// ============================================================================

#[test]
fn optional_live_mcc_h3_reach_gen4_and_h1_objects_and_audio() {
    let Some(mcc) = find_mcc_dir() else {
        return;
    };

    // 1. Halo 3 zanzibar props (`fusion_coil`)
    let zanzibar = mcc.join("halo3").join("maps").join("zanzibar.map");
    if zanzibar.is_file() {
        let cache = h3::Cache::open(&zanzibar, None).expect("open zanzibar");
        let coil = cache
            .map
            .tags
            .iter()
            .find(|t| t.group == h3::Group::new(b"bloc") && t.name.contains("fusion_coil") && t.offset.is_some())
            .expect("zanzibar fusion_coil");
        let tag = h3::Tag {
            entry: coil,
            root: h3::Struct {
                file: &cache.map,
                at: coil.offset.unwrap(),
            },
        };
        let prop = h3::props::extract_prop(&cache, &tag);
        assert!(prop.damage.as_ref().is_some_and(|d| d.vitality > 0.0));
        assert!(prop.physics.as_ref().is_some_and(|p| p.motion < 4));
    }

    // 2. Halo: Reach `20_sword_slayer.map` + `sfx.fsb.info`
    let sword = mcc.join("haloreach").join("maps").join("20_sword_slayer.map");
    if sword.is_file() {
        let mut rcache = reach::Cache::open(&sword, None).expect("open reach");
        let (rdevs, rgrps) = reach::device::devices(&rcache.map);
        assert!(!rdevs.is_empty());
        let _ = rgrps;

        let coil = rcache
            .map
            .tags
            .iter()
            .find(|t| t.group == reach::Group::new(b"bloc") && t.name.contains("fusion_coil") && t.offset.is_some())
            .expect("reach fusion_coil");
        let prop = reach::props::extract_prop(&rcache, coil);
        assert!(prop.damage.as_ref().is_some_and(|d| d.vitality > 0.0));
        assert!(prop.physics.is_some());

        let hlmt = rcache.map.first(reach::Group::new(b"hlmt")).unwrap();
        assert!(reach::model::inspect_model(&rcache.map, hlmt.datum, None).is_some());

        if let Some(sbsp) = rcache.map.first(reach::Group::new(b"sbsp")) {
            let sbsp_d = sbsp.datum;
            let _ = reach::decorator::placements(&mut rcache, sbsp_d);
        }

        let rmanifest = reach::sound::extract_manifest(&rcache.map);
        assert!(!rmanifest.sounds.is_empty());

        let fsb_info = mcc.join("haloreach").join("fmod").join("pc").join("sfx.fsb.info");
        if fsb_info.is_file() {
            let raw = std::fs::read(&fsb_info).unwrap();
            assert!(!reach::sound::parse_fsb_info(&raw).is_empty());
        }
    }

    // 3. Gen 4 (`z11_valhalla.map` + `ca_ascension.map` + `sfxbank.pck`)
    for rel in [r"halo4\maps\z11_valhalla.map", r"groundhog\maps\ca_ascension.map"] {
        let p = mcc.join(rel);
        if !p.is_file() {
            continue;
        }
        let mut hcache = h4::Cache::open(&p, None).expect("open gen4");
        let (hdevs, _) = h4::device::devices(&hcache.map);
        let _ = hdevs;
        if let Some(sbsp) = hcache.map.singleton(h4::Group::new(b"sbsp")).map(|t| t.datum) {
            let (_sets, decs) = h4::decorator::placements(&mut hcache, sbsp).unwrap();
            let _hints = h4::decorator::to_pcg_scatter_hints(&decs);
        }
        if let Some(hlmt) = hcache.map.singleton(h4::Group::new(b"hlmt")).map(|t| t.datum) {
            assert!(h4::model::inspect_model(&hcache.map, hlmt, None).is_some());
        }
        let hmanifest = h4::sound::extract_manifest(&hcache.map);
        assert!(!hmanifest.sounds.is_empty() || !hmanifest.soundbanks.is_empty());
    }

    let pck = mcc.join("halo4").join("sound").join("pc").join("sfxbank.pck");
    if pck.is_file() {
        let head = std::fs::read(&pck).unwrap();
        let toc = h4::sound::parse_akpk_toc(&head).expect("akpk");
        assert!(!toc.banks.is_empty());
    }

    // 4. Halo 1 (`beavercreek.map` + `sounds_adpcm.fsb`)
    let bc = mcc.join("halo1").join("maps").join("beavercreek.map");
    if bc.is_file() {
        let h1map = h1::CacheFile::open(&bc).expect("open h1");
        let manifest = h1::sound::extract_manifest(&h1map);
        assert!(!manifest.sounds.is_empty());
        let doc = manifest.to_sounds_json();
        assert_eq!(doc["source"], "halo1_mcc");
    }
    let fsb = mcc.join("halo1").join("sound").join("pc").join("sounds_adpcm.fsb");
    if fsb.is_file() {
        let mut f = std::fs::File::open(&fsb).unwrap();
        let mut hdr = [0u8; 64];
        use std::io::Read;
        f.read_exact(&mut hdr).unwrap();
        let parsed = h1::sound::parse_fsb5_header(&hdr).expect("fsb5");
        assert!(parsed.num_samples > 0);
    }
}
