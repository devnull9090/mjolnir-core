//! Unit and guarded live-MCC integration tests for `blam_cache::mp_props`
//! and Halo 3 `h3::scenario` full `0x34` multiplayer metadata export.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use blam_cache::h3;
use blam_cache::h4;
use blam_cache::mp_props::{
    decode_h3_game_modes, encode_h3_game_modes, extract_gen4_mp_filters, extract_reach_mp_filters,
    gen4_mp_summary, megalo_labels_game_flags, reach_mp_summary, validate_teleporter_channels,
    TeleporterEndpoint, TeleporterRole,
};
use blam_cache::reach;

fn put_u16(buf: &mut [u8], off: usize, v: u16) {
    buf[off..off + 2].copy_from_slice(&v.to_le_bytes());
}
fn put_i16(buf: &mut [u8], off: usize, v: i16) {
    buf[off..off + 2].copy_from_slice(&v.to_le_bytes());
}
fn put_u32(buf: &mut [u8], off: usize, v: u32) {
    buf[off..off + 4].copy_from_slice(&v.to_le_bytes());
}
fn put_i32(buf: &mut [u8], off: usize, v: i32) {
    buf[off..off + 4].copy_from_slice(&v.to_le_bytes());
}
fn put_u64(buf: &mut [u8], off: usize, v: u64) {
    buf[off..off + 8].copy_from_slice(&v.to_le_bytes());
}
fn put_f32(buf: &mut [u8], off: usize, v: f32) {
    buf[off..off + 4].copy_from_slice(&v.to_le_bytes());
}
fn put_cstr(buf: &mut [u8], off: usize, s: &str) {
    buf[off..off + s.len()].copy_from_slice(s.as_bytes());
    buf[off + s.len()] = 0;
}

fn mcc_root() -> Option<PathBuf> {
    std::env::var_os("MCC_DIR")
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("ProgramFiles(x86)").map(|pf| {
                PathBuf::from(pf)
                    .join("Steam")
                    .join("steamapps")
                    .join("common")
                    .join("Halo The Master Chief Collection")
            })
        })
        .filter(|p| p.is_dir())
}

/// Build a synthetic Halo 3 MCC `.map` with `scnr` placements covering spawns,
/// respawn zones, flags/bombs, hills, weapons, vehicles, and teleporters (paired + unpaired).
fn build_synthetic_h3_map(include_broken_teleporter: bool) -> Vec<u8> {
    let debug_off: usize = 0x4000;
    let debug_sz: usize = 0x1000;
    let res_off: usize = debug_off + debug_sz;
    let res_sz: usize = 0x1000;
    let tag_off: usize = res_off + res_sz;
    let tag_sz: usize = 0x8000;
    let total = tag_off + tag_sz;
    let mut img = vec![0u8; total];

    let vbase: u64 = 0x1_0000_0000;
    let va_for = |foff: usize| -> u64 { vbase + (foff - tag_off) as u64 };
    let ptr_for = |foff: usize| -> u32 { (va_for(foff) >> 2) as u32 };

    // Header (`0x4000` bytes)
    img[0..4].copy_from_slice(b"daeh");
    put_u32(&mut img, 0x04, 13);
    put_u32(&mut img, 0x08, total as u32);
    img[0x0C] = 2; // Halo 3
    img[0x0D] = 2;
    put_cstr(&mut img, 0xA0, "synth_h3_build");
    put_cstr(&mut img, 0xC0, "synth_h3");
    put_cstr(&mut img, 0xE0, "levels\\multi\\synth_h3\\synth_h3");
    put_u64(&mut img, 0x2E0, vbase);
    put_u64(&mut img, 0x2E8, va_for(tag_off));
    put_u32(&mut img, 0x4DC, debug_off as u32);
    put_u32(&mut img, 0x4E0, debug_sz as u32);
    put_u32(&mut img, 0x4E4, res_off as u32);
    put_u32(&mut img, 0x4E8, res_sz as u32);
    put_u32(&mut img, 0x4EC, tag_off as u32);
    put_u32(&mut img, 0x4F0, tag_sz as u32);
    img[0x3FFC..0x4000].copy_from_slice(b"toof");

    // Tag names for 7 tags:
    // 0: scnr, 1: scen(spawn), 2: scen(zone), 3: weap(br), 4: bloc(tele_2way), 5: bloc(tele_sender), 6: bloc(tele_recv)
    let names = [
        "levels\\multi\\synth_h3\\synth_h3",
        "objects\\multi\\spawning\\slayer_initial_spawn_point",
        "objects\\multi\\ctf\\ctf_respawn_zone",
        "objects\\weapons\\rifle\\battle_rifle\\battle_rifle",
        "objects\\multi\\teleporters\\teleporter_2way",
        "objects\\multi\\teleporters\\teleporter_sender",
        "objects\\multi\\teleporters\\teleporter_receiver",
    ];
    let tn_buf = debug_off;
    let tn_idx = debug_off + 0x400;
    let mut cur = 0usize;
    for (i, n) in names.iter().enumerate() {
        put_u32(&mut img, tn_idx + i * 4, cur as u32);
        put_cstr(&mut img, tn_buf + cur, n);
        cur += n.len() + 1;
    }
    put_u32(&mut img, 0x20, names.len() as u32);
    put_u32(&mut img, 0x24, tn_buf as u32);
    put_u32(&mut img, 0x28, cur as u32);
    put_u32(&mut img, 0x2C, tn_idx as u32);

    // String IDs: 1 empty string
    put_u32(&mut img, 0x30, 1);
    put_u32(&mut img, 0x34, (debug_off + 0x800) as u32);
    put_u32(&mut img, 0x38, 1);
    put_u32(&mut img, 0x3C, (debug_off + 0x820) as u32);
    put_u32(&mut img, 0x40, 1);
    put_u32(&mut img, 0x44, (debug_off + 0x840) as u32);
    put_u32(&mut img, debug_off + 0x840, 1);

    // Tag index (`0x48` bytes, `sgat` at `+0x44`)
    let ih_off = tag_off;
    let groups_off = tag_off + 0x100;
    let inst_off = tag_off + 0x200;
    let scnr_off = tag_off + 0x400;
    let scen_pal_off = tag_off + 0x1000;
    let scen_place_off = tag_off + 0x1100;
    let weap_pal_off = tag_off + 0x1400;
    let weap_place_off = tag_off + 0x1500;
    let bloc_pal_off = tag_off + 0x1700;
    let bloc_place_off = tag_off + 0x1800;
    let obj_base_off = tag_off + 0x2000;

    let groups: [&[u8; 4]; 4] = [b"scnr", b"scen", b"weap", b"bloc"];
    put_u64(&mut img, ih_off, groups.len() as u64);
    put_u64(&mut img, ih_off + 0x08, va_for(groups_off));
    put_u64(&mut img, ih_off + 0x10, names.len() as u64);
    put_u64(&mut img, ih_off + 0x18, va_for(inst_off));
    img[ih_off + 0x44..ih_off + 0x48].copy_from_slice(b"sgat");
    for (i, g) in groups.iter().enumerate() {
        let mut le = **g;
        le.reverse();
        img[groups_off + i * 16..groups_off + i * 16 + 4].copy_from_slice(&le);
    }

    let tag_specs: [(usize, u16, u16, usize); 7] = [
        (0, 0, 0x1000, scnr_off),
        (1, 1, 0x1001, obj_base_off),
        (2, 1, 0x1002, obj_base_off + 0x200),
        (3, 2, 0x1003, obj_base_off + 0x400),
        (4, 3, 0x1004, obj_base_off + 0x600),
        (5, 3, 0x1005, obj_base_off + 0x800),
        (6, 3, 0x1006, obj_base_off + 0xA00),
    ];
    let datums: Vec<u32> = tag_specs
        .iter()
        .map(|&(i, _, salt, _)| (u32::from(salt) << 16) | (i as u32))
        .collect();
    for &(i, gi, salt, off) in &tag_specs {
        let e = inst_off + i * 8;
        put_u16(&mut img, e, gi);
        put_u16(&mut img, e + 2, salt);
        put_u32(&mut img, e + 4, ptr_for(off));
    }

    // Populate each object tag's `+0xE0` multiplayer block (`0xC4` bytes at obj + 0x100)
    let write_obj_mp = |buf: &mut [u8], obj_off: usize, games: u16, kind: i8, flags: u16, shape: i8, st: i16, at: u16, sz: [f32; 4]| {
        let mp_off = obj_off + 0x100;
        put_u32(buf, obj_off + 0xE0, 1);
        put_u32(buf, obj_off + 0xE4, ptr_for(mp_off));
        put_u16(buf, mp_off, games);
        buf[mp_off + 2] = kind as u8;
        put_u16(buf, mp_off + 4, flags);
        buf[mp_off + 6] = shape as u8;
        put_i16(buf, mp_off + 8, st);
        put_u16(buf, mp_off + 10, at);
        for k in 0..4 {
            put_f32(buf, mp_off + 12 + k * 4, sz[k]);
        }
    };
    write_obj_mp(&mut img, obj_base_off, 0x02, 12, 0x0B, 0, 0, 0, [0.0; 4]); // slayer initial spawn
    write_obj_mp(&mut img, obj_base_off + 0x200, 0x01, 13, 0x0D, 2, 0, 0, [3.0, 0.0, 5.0, -5.0]); // ctf respawn zone
    write_obj_mp(&mut img, obj_base_off + 0x400, 0x00, 1, 0x00, 0, 30, 30, [0.0; 4]); // battle rifle weapon
    write_obj_mp(&mut img, obj_base_off + 0x600, 0x00, 9, 0x00, 2, 0, 0, [0.4, 0.0, 1.0, 0.25]); // 2-way teleporter (drawn)
    write_obj_mp(&mut img, obj_base_off + 0x800, 0x00, 10, 0x00, 2, 0, 0, [0.4, 0.0, 1.0, 0.25]); // sender
    write_obj_mp(&mut img, obj_base_off + 0xA00, 0x00, 11, 0x00, 2, 0, 0, [0.25, 0.0, 1.0, 0.0]); // receiver

    let write_tagref = |buf: &mut [u8], off: usize, grp: &[u8; 4], datum: u32| {
        let mut le = *grp;
        le.reverse();
        buf[off..off + 4].copy_from_slice(&le);
        put_u32(buf, off + 12, datum);
    };

    // Palettes
    write_tagref(&mut img, scen_pal_off, b"scen", datums[1]);
    write_tagref(&mut img, scen_pal_off + 16, b"scen", datums[2]);
    write_tagref(&mut img, weap_pal_off, b"weap", datums[3]);
    write_tagref(&mut img, bloc_pal_off, b"bloc", datums[4]);
    write_tagref(&mut img, bloc_pal_off + 16, b"bloc", datums[5]);
    write_tagref(&mut img, bloc_pal_off + 32, b"bloc", datums[6]);

    // `scnr` blocks
    put_i16(&mut img, scnr_off, 1); // multiplayer
    put_u32(&mut img, scnr_off + 0xB4, 2);
    put_u32(&mut img, scnr_off + 0xB8, ptr_for(scen_place_off));
    put_u32(&mut img, scnr_off + 0xC0, 2);
    put_u32(&mut img, scnr_off + 0xC4, ptr_for(scen_pal_off));

    put_u32(&mut img, scnr_off + 0x114, 1);
    put_u32(&mut img, scnr_off + 0x118, ptr_for(weap_place_off));
    put_u32(&mut img, scnr_off + 0x120, 1);
    put_u32(&mut img, scnr_off + 0x124, ptr_for(weap_pal_off));

    let bloc_cnt = if include_broken_teleporter { 5 } else { 4 };
    put_u32(&mut img, scnr_off + 0x5BC, bloc_cnt);
    put_u32(&mut img, scnr_off + 0x5C0, ptr_for(bloc_place_off));
    put_u32(&mut img, scnr_off + 0x5C8, 3);
    put_u32(&mut img, scnr_off + 0x5CC, ptr_for(bloc_pal_off));

    let write_h3_mp_rec = |buf: &mut [u8], rec: usize, sym: i32, games: u16, team: u16, ord: i8, min_c: u8, max_c: i8, st: i16, at: u16, shp: i8, ch: u8, sz: [f32; 4]| {
        put_i32(buf, rec, sym);
        put_u16(buf, rec + 0x04, games);
        put_u16(buf, rec + 0x06, team);
        buf[rec + 0x08] = ord as u8;
        buf[rec + 0x09] = min_c;
        buf[rec + 0x0A] = max_c as u8;
        put_i16(buf, rec + 0x0C, st);
        put_u16(buf, rec + 0x0E, at);
        buf[rec + 0x11] = shp as u8;
        buf[rec + 0x12] = ch;
        for k in 0..4 {
            put_f32(buf, rec + 0x20 + k * 4, sz[k]);
        }
    };

    // scen[0]: slayer initial spawn (team=0, sym=1)
    put_i16(&mut img, scen_place_off, 0);
    put_i16(&mut img, scen_place_off + 2, -1);
    put_f32(&mut img, scen_place_off + 0x08, 1.0);
    write_h3_mp_rec(&mut img, scen_place_off + 0x80, 1, 0, 0, 2, 0, 0, 0, 0, 0, 0, [0.0; 4]);

    // scen[1]: ctf respawn zone (team=1, cylinder override)
    let s1 = scen_place_off + 0xB4;
    put_i16(&mut img, s1, 1);
    put_i16(&mut img, s1 + 2, -1);
    put_f32(&mut img, s1 + 0x08, -2.0);
    write_h3_mp_rec(&mut img, s1 + 0x80, 0, 0x01, 1, 0, 0, 0, 0, 0, 2, 0, [4.5, 0.0, 6.0, -2.0]);

    // weap[0]: battle rifle (games=0x03 CTF|Slayer, min=1, max=2, spawn_time=45, abandon_time=15)
    put_i16(&mut img, weap_place_off, 0);
    put_i16(&mut img, weap_place_off + 2, -1);
    put_f32(&mut img, weap_place_off + 0x08, 3.0);
    write_h3_mp_rec(&mut img, weap_place_off + 0x74, 2, 0x03, 8, 1, 1, 2, 45, 15, 0, 0, [0.0; 4]);

    // bloc[0..2]: paired 2-way on channel 25
    for k in 0..2 {
        let b = bloc_place_off + k * 0xB0;
        put_i16(&mut img, b, 0);
        put_i16(&mut img, b + 2, -1);
        put_f32(&mut img, b + 0x08, 10.0 * (k as f32 + 1.0));
        write_h3_mp_rec(&mut img, b + 0x7C, 0, 0, 8, 0, 0, 0, 0, 0, 0, 25, [0.0; 4]);
    }
    // bloc[2]: sender on channel 3
    let b2 = bloc_place_off + 2 * 0xB0;
    put_i16(&mut img, b2, 1);
    put_i16(&mut img, b2 + 2, -1);
    put_f32(&mut img, b2 + 0x08, 30.0);
    write_h3_mp_rec(&mut img, b2 + 0x7C, 0, 0, 8, 0, 0, 0, 0, 0, 0, 3, [0.0; 4]);
    // bloc[3]: receiver on channel 3
    let b3 = bloc_place_off + 3 * 0xB0;
    put_i16(&mut img, b3, 2);
    put_i16(&mut img, b3 + 2, -1);
    put_f32(&mut img, b3 + 0x08, 40.0);
    write_h3_mp_rec(&mut img, b3 + 0x7C, 0, 0, 8, 0, 0, 0, 0, 0, 0, 3, [0.0; 4]);

    if include_broken_teleporter {
        // bloc[4]: unpaired sender on channel 7
        let b4 = bloc_place_off + 4 * 0xB0;
        put_i16(&mut img, b4, 1);
        put_i16(&mut img, b4 + 2, -1);
        put_f32(&mut img, b4 + 0x08, 50.0);
        write_h3_mp_rec(&mut img, b4 + 0x7C, 0, 0, 8, 0, 0, 0, 0, 0, 0, 7, [0.0; 4]);
    }

    img
}

/// Build a synthetic MCC Halo: Reach `.map` with `scnr` (`scen` + `bloc` placements) and
/// `+0x140` `multiplayer_object_block` tags.
fn build_synthetic_reach_map() -> Vec<u8> {
    let debug_off: usize = 0xA000;
    let debug_sz: usize = 0x1000;
    let res_off: usize = debug_off + debug_sz;
    let res_sz: usize = 0x1000;
    let tag_off: usize = res_off + res_sz;
    let tag_sz: usize = 0x6000;
    let total = tag_off + tag_sz;
    let mut img = vec![0u8; total];

    let vbase: u64 = 0x1_C000_0000;
    let pbase: u64 = 0x1_8000_0000 - (tag_sz as u64);
    let va_for = |foff: usize| -> u64 { vbase + (foff - tag_off) as u64 };
    let ptr_for = |foff: usize| -> u32 { (((foff - tag_off) as u64 + pbase) >> 2) as u32 };

    img[0..4].copy_from_slice(b"daeh");
    put_u32(&mut img, 0x04, 13);
    put_u32(&mut img, 0x08, total as u32);
    img[0x0C] = 6;
    img[0x0D] = 2;
    put_cstr(&mut img, 0xA0, "synth_reach_build");
    put_cstr(&mut img, 0xC0, "synth_reach");
    put_cstr(&mut img, 0xE0, "levels\\multi\\synth_reach\\synth_reach");
    put_u64(&mut img, 0x2E0, vbase);
    put_u64(&mut img, 0x2E8, va_for(tag_off));
    put_u32(&mut img, 0x4DC, debug_off as u32);
    put_u32(&mut img, 0x4E0, debug_sz as u32);
    put_u32(&mut img, 0x4E4, res_off as u32);
    put_u32(&mut img, 0x4E8, res_sz as u32);
    put_u32(&mut img, 0x4EC, tag_off as u32);
    put_u32(&mut img, 0x4F0, tag_sz as u32);

    let names = [
        "levels\\multi\\synth_reach\\synth_reach",
        "objects\\multi\\spawning\\initial_spawn_point",
        "objects\\multi\\teleporters\\teleporter_sender",
        "objects\\multi\\teleporters\\teleporter_receiver",
    ];
    let tn_buf = debug_off;
    let tn_idx = debug_off + 0x400;
    let mut cur = 0usize;
    for (i, n) in names.iter().enumerate() {
        put_u32(&mut img, tn_idx + i * 4, cur as u32);
        put_cstr(&mut img, tn_buf + cur, n);
        cur += n.len() + 1;
    }
    put_u32(&mut img, 0x20, names.len() as u32);
    put_u32(&mut img, 0x24, tn_buf as u32);
    put_u32(&mut img, 0x28, cur as u32);
    put_u32(&mut img, 0x2C, tn_idx as u32);

    // String IDs: 0="", 1="loc_alpha"
    let sid_buf = debug_off + 0x800;
    let sid_idx = debug_off + 0x900;
    let sid_sets = debug_off + 0x980;
    put_cstr(&mut img, sid_buf, "");
    put_cstr(&mut img, sid_buf + 1, "loc_alpha");
    put_u32(&mut img, sid_idx, 0);
    put_u32(&mut img, sid_idx + 4, 1);
    put_u32(&mut img, sid_sets, 2);
    put_u32(&mut img, 0x30, 2);
    put_u32(&mut img, 0x34, sid_buf as u32);
    put_u32(&mut img, 0x38, 11);
    put_u32(&mut img, 0x3C, sid_idx as u32);
    put_u32(&mut img, 0x40, 1);
    put_u32(&mut img, 0x44, sid_sets as u32);

    let ih_off = tag_off;
    let groups_off = tag_off + 0x100;
    let inst_off = tag_off + 0x200;
    let scnr_off = tag_off + 0x400;
    let scen_pal_off = tag_off + 0x1000;
    let scen_place_off = tag_off + 0x1100;
    let bloc_pal_off = tag_off + 0x1400;
    let bloc_place_off = tag_off + 0x1500;
    let obj_base_off = tag_off + 0x2000;

    let groups: [&[u8; 4]; 3] = [b"scnr", b"scen", b"bloc"];
    put_u32(&mut img, ih_off, groups.len() as u32);
    put_u64(&mut img, ih_off + 0x08, va_for(groups_off));
    put_u32(&mut img, ih_off + 0x10, names.len() as u32);
    put_u64(&mut img, ih_off + 0x18, va_for(inst_off));
    img[ih_off + 0x48..ih_off + 0x4C].copy_from_slice(b"sgat");
    for (i, g) in groups.iter().enumerate() {
        let mut le = **g;
        le.reverse();
        img[groups_off + i * 16..groups_off + i * 16 + 4].copy_from_slice(&le);
    }

    let specs = [
        (0, 0u16, 0x2000u16, scnr_off),
        (1, 1, 0x2001, obj_base_off),
        (2, 2, 0x2002, obj_base_off + 0x300),
        (3, 2, 0x2003, obj_base_off + 0x600),
    ];
    let datums: Vec<u32> = specs
        .iter()
        .map(|&(i, _, s, _)| (u32::from(s) << 16) | (i as u32))
        .collect();
    for &(i, gi, salt, off) in &specs {
        let e = inst_off + i * 8;
        put_u16(&mut img, e, gi);
        put_u16(&mut img, e + 2, salt);
        put_u32(&mut img, e + 4, ptr_for(off));
    }

    let write_tagref = |buf: &mut [u8], off: usize, grp: &[u8; 4], datum: u32| {
        let mut le = *grp;
        le.reverse();
        buf[off..off + 4].copy_from_slice(&le);
        put_u32(buf, off + 12, datum);
    };
    write_tagref(&mut img, scen_pal_off, b"scen", datums[1]);
    write_tagref(&mut img, bloc_pal_off, b"bloc", datums[2]);
    write_tagref(&mut img, bloc_pal_off + 0x20, b"bloc", datums[3]);

    // Object `+0x140` multiplayer_object_block (`0x3C` bytes)
    let write_reach_obj = |buf: &mut [u8], off: usize, kind: u8, shape: u8, radius: f32| {
        let mp = off + 0x180;
        put_u32(buf, off + 0x140, 1);
        put_u32(buf, off + 0x144, ptr_for(mp));
        buf[mp + 1] = kind;
        put_f32(buf, mp + 4, radius);
        buf[mp + 20] = shape;
    };
    write_reach_obj(&mut img, obj_base_off, 15, 0, 0.0); // player spawn location
    write_reach_obj(&mut img, obj_base_off + 0x300, 13, 2, 0.4); // teleporter sender
    write_reach_obj(&mut img, obj_base_off + 0x600, 14, 2, 0.25); // teleporter receiver

    // Scenario blocks
    put_u32(&mut img, scnr_off + 0x0FC, 1);
    put_u32(&mut img, scnr_off + 0x100, ptr_for(scen_place_off));
    put_u32(&mut img, scnr_off + 0x108, 1);
    put_u32(&mut img, scnr_off + 0x10C, ptr_for(scen_pal_off));

    put_u32(&mut img, scnr_off + 0x600, 2);
    put_u32(&mut img, scnr_off + 0x604, ptr_for(bloc_place_off));
    put_u32(&mut img, scnr_off + 0x60C, 2);
    put_u32(&mut img, scnr_off + 0x610, ptr_for(bloc_pal_off));

    // scen[0] (stride 0xDC, mp at 0xDC - 0x58 = 0x84)
    put_i16(&mut img, scen_place_off, 0);
    put_f32(&mut img, scen_place_off + 0x08, 5.0);
    let smp = scen_place_off + (0xDC - 0x58);
    put_cstr(&mut img, smp, "ctf");
    put_i32(&mut img, smp + 0x20, 1);
    img[smp + 0x24] = 0x02;
    img[smp + 0x25] = 0x01; // attacker
    img[smp + 0x28] = 3; // spawn_order
    put_u32(&mut img, smp + 0x44, 1); // "loc_alpha"

    // bloc[0] sender (stride 0xD8, mp at 0xD8 - 0x58 = 0x80), ch 4
    put_i16(&mut img, bloc_place_off, 0);
    put_f32(&mut img, bloc_place_off + 0x08, 10.0);
    let b0mp = bloc_place_off + (0xD8 - 0x58);
    img[b0mp + 0x25] = 8;
    img[b0mp + 0x42] = 4;
    img[b0mp + 0x43] = 0x06;

    // bloc[1] receiver, ch 4
    let b1 = bloc_place_off + 0xD8;
    put_i16(&mut img, b1, 1);
    put_f32(&mut img, b1 + 0x08, 20.0);
    let b1mp = b1 + (0xD8 - 0x58);
    img[b1mp + 0x25] = 8;
    img[b1mp + 0x42] = 4;

    img
}

/// Build a synthetic Gen 4 (`Halo 4` if `game_byte == 3`, `H2A MP` if `4`) cache.
fn build_synthetic_gen4_map(game_byte: u8) -> Vec<u8> {
    let debug_off: usize = h4::HEADER_SIZE;
    let debug_sz: usize = 0x1000;
    let res_off: usize = debug_off + debug_sz;
    let res_sz: usize = 0x1000;
    let tag_off: usize = res_off + res_sz;
    let tag_sz: usize = 0x6000;
    let total = tag_off + tag_sz;
    let mut img = vec![0u8; total];

    let vbase: u64 = 0x1_C000_0000;
    let pbase: u64 = 0x1_8000_0000 - (tag_sz as u64);
    let va_for = |foff: usize| -> u64 { vbase + (foff - tag_off) as u64 };
    let ptr_for = |foff: usize| -> u32 { (((foff - tag_off) as u64 + pbase) >> 2) as u32 };

    img[0..4].copy_from_slice(b"daeh");
    put_u32(&mut img, 0x04, 13);
    put_u32(&mut img, 0x08, total as u32);
    img[0x0C] = game_byte;
    img[0x0D] = 2;
    put_cstr(&mut img, 0x98, "synth_gen4_build");
    put_cstr(&mut img, 0xB8, if game_byte == 4 { "synth_h2a" } else { "synth_h4" });
    put_cstr(&mut img, 0xD8, "levels\\multi\\synth_gen4\\synth_gen4");
    put_u64(&mut img, 0x2D8, vbase);
    put_u64(&mut img, 0x2E0, va_for(tag_off));
    put_u32(&mut img, 0x4D4, debug_off as u32);
    put_u32(&mut img, 0x4D8, debug_sz as u32);
    put_u32(&mut img, 0x4DC, res_off as u32);
    put_u32(&mut img, 0x4E0, res_sz as u32);
    put_u32(&mut img, 0x4E4, tag_off as u32);
    put_u32(&mut img, 0x4E8, tag_sz as u32);
    img[h4::HEADER_SIZE - 4..h4::HEADER_SIZE].copy_from_slice(b"toof");

    let names = [
        "levels\\multi\\synth_gen4\\synth_gen4",
        "objects\\multi\\spawning\\initial_spawn_point",
        "objects\\levels\\forge\\fw_gadgets\\fw_teleporter_2_way",
        "objects\\multi\\models\\mp_hill_beacon\\h2a_koth_hill",
    ];
    let tn_buf = debug_off;
    let tn_idx = debug_off + 0x400;
    let mut cur = 0usize;
    for (i, n) in names.iter().enumerate() {
        put_u32(&mut img, tn_idx + i * 4, cur as u32);
        put_cstr(&mut img, tn_buf + cur, n);
        cur += n.len() + 1;
    }
    put_u32(&mut img, 0x20, names.len() as u32);
    put_u32(&mut img, 0x24, tn_buf as u32);
    put_u32(&mut img, 0x28, cur as u32);
    put_u32(&mut img, 0x2C, tn_idx as u32);

    let ih_off = tag_off;
    let groups_off = tag_off + 0x100;
    let inst_off = tag_off + 0x200;
    let scnr_off = tag_off + 0x400;
    let scen_pal_off = tag_off + 0x1000;
    let scen_place_off = tag_off + 0x1100;
    let bloc_pal_off = tag_off + 0x1600;
    let bloc_place_off = tag_off + 0x1700;
    let obj_base_off = tag_off + 0x2400;

    let groups: [&[u8; 4]; 3] = [b"scnr", b"scen", b"bloc"];
    put_u32(&mut img, ih_off, groups.len() as u32);
    put_u64(&mut img, ih_off + 0x08, va_for(groups_off));
    put_u32(&mut img, ih_off + 0x10, names.len() as u32);
    put_u64(&mut img, ih_off + 0x18, va_for(inst_off));
    img[ih_off + 0x48..ih_off + 0x4C].copy_from_slice(b"sgat");
    for (i, g) in groups.iter().enumerate() {
        let mut le = **g;
        le.reverse();
        img[groups_off + i * 16..groups_off + i * 16 + 4].copy_from_slice(&le);
    }

    let specs = [
        (0, 0u16, 0x3000u16, scnr_off),
        (1, 1, 0x3001, obj_base_off),
        (2, 2, 0x3002, obj_base_off + 0x300),
        (3, 2, 0x3003, obj_base_off + 0x600),
    ];
    let datums: Vec<u32> = specs
        .iter()
        .map(|&(i, _, s, _)| (u32::from(s) << 16) | (i as u32))
        .collect();
    for &(i, gi, salt, off) in &specs {
        let e = inst_off + i * 8;
        put_u16(&mut img, e, gi);
        put_u16(&mut img, e + 2, salt);
        put_u32(&mut img, e + 4, ptr_for(off));
    }

    let write_tagref = |buf: &mut [u8], off: usize, grp: &[u8; 4], datum: u32| {
        let mut le = *grp;
        le.reverse();
        buf[off..off + 4].copy_from_slice(&le);
        put_u32(buf, off + 12, datum);
    };
    write_tagref(&mut img, scen_pal_off, b"scen", datums[1]);
    write_tagref(&mut img, bloc_pal_off, b"bloc", datums[2]);
    write_tagref(&mut img, bloc_pal_off + 0x10, b"bloc", datums[3]);

    // Object `+0x154` (`0x48` bytes)
    let write_g4_obj = |buf: &mut [u8], off: usize, kind: u8, shape: u8, dims: [f32; 4], st: i16| {
        let mp = off + 0x180;
        put_u32(buf, off + 0x154, 1);
        put_u32(buf, off + 0x158, ptr_for(mp));
        buf[mp + 1] = kind;
        for k in 0..4 {
            put_f32(buf, mp + 4 + k * 4, dims[k]);
        }
        buf[mp + 0x14] = shape;
        put_i16(buf, mp + 0x18, st);
    };
    write_g4_obj(&mut img, obj_base_off, 16, 0, [0.0; 4], 0); // initial_spawn_point
    write_g4_obj(&mut img, obj_base_off + 0x300, 13, 2, [0.4, 0.0, 1.0, 0.0], 0); // two-way teleporter
    write_g4_obj(&mut img, obj_base_off + 0x600, 19, 3, [2.0, 3.0, 1.5, 0.5], 0); // hill goal

    let d = if game_byte == 4 { 4 } else { 0 };
    let scen_stride = 0x17C + d;
    let bloc_stride = 0x178 + d;

    put_u32(&mut img, scnr_off + 0x150, 1);
    put_u32(&mut img, scnr_off + 0x154, ptr_for(scen_place_off));
    put_u32(&mut img, scnr_off + 0x15C, 1);
    put_u32(&mut img, scnr_off + 0x160, ptr_for(scen_pal_off));

    put_u32(&mut img, scnr_off + 0x638, 3);
    put_u32(&mut img, scnr_off + 0x63C, ptr_for(bloc_place_off));
    put_u32(&mut img, scnr_off + 0x644, 2);
    put_u32(&mut img, scnr_off + 0x648, ptr_for(bloc_pal_off));

    // scen[0]: mp_off = 0xC8
    put_i16(&mut img, scen_place_off, 0);
    put_f32(&mut img, scen_place_off + 0x08, 1.0);
    let smp = scen_place_off + 0xC8;
    put_cstr(&mut img, smp, "team_spawn");
    put_cstr(&mut img, smp + 0x20, "race_delete");
    img[smp + 0x80] = 1; // symmetric
    img[smp + 0x82] = 0; // defender
    img[smp + 0x89] = 4; // spawn_order

    // bloc[0..2]: paired two-way on channel 13 (mp_off = 0xC4)
    for k in 0..2 {
        let b = bloc_place_off + k * bloc_stride;
        put_i16(&mut img, b, 0);
        put_f32(&mut img, b + 0x08, 15.0 * (k as f32 + 1.0));
        let bmp = b + 0xC4;
        img[bmp + 0x82] = 8;
        img[bmp + 0x87] = 13;
    }

    // bloc[2]: koth_hill (mp_off = 0xC4)
    let b2 = bloc_place_off + 2 * bloc_stride;
    put_i16(&mut img, b2, 1);
    put_f32(&mut img, b2 + 0x08, 0.0);
    let b2mp = b2 + 0xC4;
    put_cstr(&mut img, b2mp, "koth_hill");
    img[b2mp + 0x82] = 8;
    img[b2mp + 0x89] = 2;
    put_f32(&mut img, b2mp + 0x8C, 3.5);
    put_f32(&mut img, b2mp + 0x90, 4.5);
    put_f32(&mut img, b2mp + 0x94, 2.0);
    put_f32(&mut img, b2mp + 0x98, 0.5);
    img[b2mp + 0x9C] = 3; // Box
    put_i16(&mut img, b2mp + 0xA0, 30);
    put_u16(&mut img, b2mp + 0xA2, 60);

    let _ = scen_stride;
    img
}

static TEMP_ID: AtomicU64 = AtomicU64::new(0);

struct TempMap(PathBuf);

impl TempMap {
    fn open_h3(label: &str, bytes: &[u8]) -> (Self, h3::Cache) {
        let id = TEMP_ID.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "blam_cache_mp_props_{label}_{}_{id}.map",
            std::process::id()
        ));
        std::fs::write(&path, bytes).expect("write synthetic h3 map");
        let cache = h3::Cache::open(&path, None).expect("open synthetic h3 map");
        (Self(path), cache)
    }
}

impl Drop for TempMap {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

#[test]
fn h3_placements_export_full_mp_filter_and_validate_teleporters() {
    let raw_ok = build_synthetic_h3_map(false);
    let (_tmp_ok, cache_ok) = TempMap::open_h3("ok", &raw_ok);
    let placement = h3::scenario::placements(&cache_ok).unwrap();

    // Check legacy fields + mp_filter on player_starts
    let ps = &placement["player_starts"][0];
    assert_eq!(ps["h3_team"], 0);
    assert_eq!(ps["symmetry"], "Symmetric");
    assert_eq!(ps["mp_filter"]["role"], "spawn");
    assert_eq!(ps["mp_filter"]["symmetry"], 1);
    assert_eq!(ps["mp_filter"]["game_flags"], 2);
    assert_eq!(ps["mp_filter"]["game_modes"][0], "Slayer");
    assert_eq!(ps["mp_filter"]["team"], 0);
    assert_eq!(ps["mp_filter"]["spawn_order"], 2);
    assert!(ps["mp_filter"]["teleporter_channel"].is_null());

    // Check h3_respawn_zones mp_filter
    let rz = &placement["h3_respawn_zones"][0];
    assert_eq!(rz["mp_filter"]["role"], "respawn_zone");
    assert_eq!(rz["mp_filter"]["area_shape"], "Cylinder");
    assert_eq!(rz["mp_filter"]["area_extents"]["width"], 4.5);
    assert_eq!(rz["mp_filter"]["area_extents"]["depth"], -2.0);

    // Check entries weapon mp_filter
    let weap = placement["entries"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["kind"] == "netgame_equipment")
        .unwrap();
    assert_eq!(weap["mp_filter"]["role"], "weapon");
    assert_eq!(weap["mp_filter"]["symmetry"], 2);
    assert_eq!(weap["mp_filter"]["game_flags"], 3);
    assert_eq!(weap["mp_filter"]["game_modes"], serde_json::json!(["Ctf", "Slayer"]));
    assert_eq!(weap["mp_filter"]["min_count"], 1);
    assert_eq!(weap["mp_filter"]["max_count"], 2);
    assert_eq!(weap["mp_filter"]["spawn_time"], 45);
    assert_eq!(weap["mp_filter"]["abandon_time"], 15);

    // Check paired teleporters (channel 25 two_way, channel 3 sender->receiver)
    let (pairs, warnings) = h3::scenario::teleporter_pairs(&cache_ok);
    assert!(warnings.is_empty(), "unexpected warnings: {warnings:?}");
    assert_eq!(pairs.len(), 2);
    assert!(pairs.iter().all(|p| p.valid));
    let notes = placement["notes"].as_array().unwrap();
    assert!(notes
        .iter()
        .any(|n| n.as_str().unwrap_or("").contains("2 teleporter channel(s) validated (2 paired)")));

    // Broken unpaired sender on channel 7 must surface a validation warning
    let raw_bad = build_synthetic_h3_map(true);
    let (_tmp_bad, cache_bad) = TempMap::open_h3("bad", &raw_bad);
    let bad_placement = h3::scenario::placements(&cache_bad).unwrap();
    let (_, bad_warnings) = h3::scenario::teleporter_pairs(&cache_bad);
    assert_eq!(bad_warnings.len(), 1);
    assert!(bad_warnings[0].contains("channel 7"));
    assert!(bad_placement["notes"]
        .as_array()
        .unwrap()
        .iter()
        .any(|n| n.as_str().unwrap_or("").contains("channel 7")));
}

#[test]
fn reach_and_gen4_mp_props_decode_synthetic_caches() {
    let reach_file =
        reach::CacheFile::from_image(PathBuf::from("synth_reach.map"), build_synthetic_reach_map())
            .unwrap();
    let reach_sum = reach_mp_summary(&reach_file);
    assert_eq!(reach_sum.placements.len(), 3);
    assert_eq!(reach_sum.placements[0].role, "spawn");
    assert_eq!(reach_sum.placements[0].symmetry, 1);
    assert_eq!(reach_sum.placements[0].game_flags, 1); // "ctf"
    assert_eq!(reach_sum.placements[0].team, 1);
    assert_eq!(reach_sum.placements[0].spawn_order, 3);
    assert_eq!(reach_sum.placements[0].location_name.as_deref(), Some("loc_alpha"));
    assert_eq!(reach_sum.teleporter_pairs.len(), 1);
    assert!(reach_sum.teleporter_pairs[0].valid);
    assert_eq!(reach_sum.teleporter_pairs[0].channel, 4);
    assert!(reach_sum.warnings.is_empty());
    assert_eq!(extract_reach_mp_filters(&reach_file).len(), 3);

    for game_byte in [3u8, 4u8] {
        let g4_file =
            h4::CacheFile::from_image(PathBuf::from("synth_gen4.map"), build_synthetic_gen4_map(game_byte))
                .unwrap();
        let sum = gen4_mp_summary(&g4_file);
        assert_eq!(sum.placements.len(), 4);
        assert_eq!(sum.placements[0].role, "spawn");
        assert_eq!(sum.placements[0].symmetry, 1);
        assert_eq!(sum.placements[0].spawn_order, 4);
        assert_eq!(sum.placements[0].megalo_labels, vec!["team_spawn", "race_delete"]);
        assert_eq!(sum.placements[1].role, "two_way");
        assert_eq!(sum.placements[1].teleporter_channel, Some(13));
        assert_eq!(sum.placements[3].role, "hill");
        assert_eq!(sum.placements[3].game_flags, 1 << 3); // koth_hill
        assert_eq!(sum.placements[3].area_shape, "Box");
        assert_eq!(sum.placements[3].area_extents, [3.5, 4.5, 2.0, 0.5]);
        assert_eq!(sum.placements[3].spawn_time, 30);
        assert_eq!(sum.placements[3].abandon_time, 60);
        assert_eq!(sum.teleporter_pairs.len(), 1);
        assert!(sum.teleporter_pairs[0].valid);
        assert!(sum.warnings.is_empty());
        assert_eq!(extract_gen4_mp_filters(&g4_file).len(), 4);
    }
}

#[test]
fn mp_helpers_cover_mode_and_channel_edge_cases() {
    assert_eq!(decode_h3_game_modes(0x1FF), vec!["AllGames"]);
    assert_eq!(encode_h3_game_modes(&["King", "Assault"]), (1 << 3) | (1 << 6));
    assert_eq!(
        megalo_labels_game_flags(&["as_bomb".into(), "inf_haven".into(), "ctf_delete".into()]),
        (1 << 6) | (1 << 8)
    );
    let (pairs, warns) = validate_teleporter_channels(&[TeleporterEndpoint {
        asset: "lone_receiver".into(),
        role: TeleporterRole::Receiver,
        channel: 9,
        team: 8,
        pos: [0.0; 3],
        rot: [0.0; 3],
    }]);
    assert_eq!(pairs.len(), 1);
    assert!(!pairs[0].valid);
    assert_eq!(pairs[0].channel_name, "juliet");
    assert_eq!(warns.len(), 1);
}

#[test]
fn optional_live_mcc_h3_mp_props_and_teleporters() {
    let Some(root) = mcc_root() else { return };
    for (map_name, expected_channels) in [
        ("guardian.map", 0usize),
        ("sandbox.map", 1),
        ("chillout.map", 3),
        ("sidewinder.map", 2),
    ] {
        let p = root.join("halo3/maps").join(map_name);
        if !p.is_file() {
            continue;
        }
        let cache = h3::Cache::open(&p, None).unwrap();
        let placement = h3::scenario::placements(&cache).unwrap();
        assert!(!placement["player_starts"].as_array().unwrap().is_empty());
        for ps in placement["player_starts"].as_array().unwrap() {
            assert_eq!(ps["mp_filter"]["role"], "spawn");
            assert!(ps["mp_filter"]["area_extents"]["width"].is_number());
        }
        for nf in placement["netgame_flags"].as_array().unwrap() {
            assert!(nf["mp_filter"]["role"].is_string());
            assert!(nf["mp_filter"]["game_flags"].is_u64());
        }
        let (pairs, warns) = h3::scenario::teleporter_pairs(&cache);
        assert_eq!(pairs.len(), expected_channels, "{map_name} teleporter channel count");
        assert!(warns.is_empty(), "{map_name} warnings: {warns:?}");
        assert!(pairs.iter().all(|pair| pair.valid));
    }
}

#[test]
fn optional_live_mcc_reach_and_gen4_mp_props() {
    let Some(root) = mcc_root() else { return };

    for name in ["20_sword_slayer.map", "forge_halo.map", "cex_beaver_creek.map"] {
        let p = root.join("haloreach/maps").join(name);
        if !p.is_file() {
            continue;
        }
        let file = reach::CacheFile::open(&p).unwrap();
        let sum = reach_mp_summary(&file);
        assert!(!sum.placements.is_empty(), "Reach {name} should have placements");
        assert!(
            sum.placements.iter().any(|x| x.role == "spawn"),
            "Reach {name} should have spawn placements"
        );
        assert_eq!(sum.filters.len(), sum.placements.len());
    }

    for (rel, min_tele_channels) in [
        ("halo4/maps/z11_valhalla.map", 0usize),
        ("halo4/maps/ca_canyon.map", 3),
        ("groundhog/maps/ca_lockout.map", 0),
        ("groundhog/maps/ca_warlock.map", 2),
    ] {
        let p = root.join(rel);
        if !p.is_file() {
            continue;
        }
        let file = h4::CacheFile::open(&p).unwrap();
        let sum = gen4_mp_summary(&file);
        assert!(!sum.placements.is_empty(), "Gen 4 {rel} should have placements");
        assert!(
            sum.placements.iter().any(|x| x.role == "spawn"),
            "Gen 4 {rel} should have spawn placements"
        );
        assert!(
            sum.teleporter_pairs.len() >= min_tele_channels,
            "Gen 4 {rel} teleporter channel count"
        );
        assert!(sum.warnings.is_empty(), "Gen 4 {rel} warnings: {:?}", sum.warnings);
    }
}
