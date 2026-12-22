//! Finds a player's appearance block in a recording by gamertag, at any bit
//! offset, and prints it. The recording needs no readable header.
//!
//!   cargo run -p blam-sim --example find_appearance -- <file.film> <gamertag> [cu4]

use blam_sim::appearance::{AppearanceLayout, PlayerAppearance};
use blam_sim::bitstream::BitReader;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [film, name, ..] = &args[..] else {
        eprintln!("usage: find_appearance <file.film> <gamertag> [cu4]");
        std::process::exit(2);
    };
    let layout = match args.get(2).map(String::as_str) {
        Some("cu4") => AppearanceLayout::Cu4,
        _ => AppearanceLayout::Cu5,
    };
    let bytes = std::fs::read(film).expect("read the recording");
    let want: Vec<u8> = name
        .encode_utf16()
        .chain([0])
        .flat_map(u16::to_be_bytes)
        .collect();
    let mut found = 0;
    for shift in 0..8u32 {
        let shifted: Vec<u8> = bytes
            .windows(2)
            .map(|w| (u16::from_be_bytes([w[0], w[1]]) >> (8 - shift)) as u8)
            .collect();
        for (at, _) in shifted
            .windows(want.len())
            .enumerate()
            .filter(|(_, w)| *w == want)
        {
            // Optional XUID, then the optional appearance block.
            let mut r = BitReader::new(&shifted[at + want.len()..]);
            let block = (|| {
                if r.read_bool().ok()? {
                    r.skip_bits(64).ok()?;
                }
                if !r.read_bool().ok()? {
                    return None;
                }
                PlayerAppearance::read(&mut r, layout).ok()
            })();
            found += 1;
            println!("byte {at:#x} bit {shift}: {block:?}");
        }
    }
    println!("{found} match(es)");
}
