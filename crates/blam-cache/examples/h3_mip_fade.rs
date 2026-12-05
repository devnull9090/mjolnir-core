//! Print how a Halo 3 bitmap's stored levels differ from a plain box filter:
//! `cargo run -p blam-cache --release --example h3_mip_fade -- <map> <name part>`.
//!
//! For each bitmap whose path contains the name part: the tag's header words
//! (usage, flags, fade factor at +0x0C), then per stored level the mean and
//! the spread (standard deviation) of each channel, next to the spread of
//! the level made by box-filtering the largest one. Stored levels with less
//! spread than the box filter's were faded toward their average when the
//! bitmap was built.

use std::path::Path;

use blam_cache::h3::bitmap::{self, Image};
use blam_cache::h3::{Cache, Group};

fn stats(img: &Image) -> [(f32, f32); 3] {
    let n = (img.width * img.height) as f32;
    let mut out = [(0.0, 0.0); 3];
    for (c, o) in out.iter_mut().enumerate() {
        let m = img.rgba.chunks(4).map(|p| p[c] as f32).sum::<f32>() / n;
        let v = img.rgba.chunks(4).map(|p| (p[c] as f32 - m).powi(2)).sum::<f32>() / n;
        *o = (m, v.sqrt());
    }
    out
}

fn halve(img: &Image) -> Image {
    let (w, h) = ((img.width / 2).max(1), (img.height / 2).max(1));
    let mut rgba = vec![0u8; (w * h * 4) as usize];
    for y in 0..h {
        for x in 0..w {
            for c in 0..4 {
                let mut s = 0u32;
                for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                    let sx = (x * 2 + dx).min(img.width - 1);
                    let sy = (y * 2 + dy).min(img.height - 1);
                    s += img.rgba[((sy * img.width + sx) * 4 + c) as usize] as u32;
                }
                rgba[((y * w + x) * 4 + c) as usize] = (s / 4) as u8;
            }
        }
    }
    Image { width: w, height: h, rgba }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (Some(path), Some(part)) = (args.first(), args.get(1)) else {
        eprintln!("usage: h3_mip_fade <map> <name part>");
        std::process::exit(2);
    };
    let mut cache = Cache::open(Path::new(path), None).expect("opening the map");
    let tags: Vec<(u32, String)> = cache
        .map
        .tags
        .iter()
        .filter(|t| t.group == Group::new(b"bitm") && t.offset.is_some() && t.name.contains(part.as_str()))
        .map(|t| (t.datum, t.name.clone()))
        .collect();
    for (datum, name) in tags {
        let Some(tag) = cache.tag(datum) else { continue };
        let r = tag.root;
        println!(
            "{name}: usage {} flags {:#06x} bump height {} fade factor {} curve {} max level {}",
            r.u32(0),
            r.u16(4),
            r.f32(8),
            r.f32(0x0C),
            r.u8(0x10),
            r.u8(0x11)
        );
        let levels = match bitmap::decode_levels(&mut cache, datum, 0) {
            Ok(l) => l,
            Err(e) => {
                println!("  {e}");
                continue;
            }
        };
        let mut boxed = levels[0].clone();
        for (i, l) in levels.iter().enumerate() {
            if i > 0 {
                boxed = halve(&boxed);
            }
            let (s, b) = (stats(l), stats(&boxed));
            println!(
                "  level {i} {}x{}: stored mean/spread {:.0}/{:.1} {:.0}/{:.1} {:.0}/{:.1}  box spread {:.1} {:.1} {:.1}",
                l.width, l.height, s[0].0, s[0].1, s[1].0, s[1].1, s[2].0, s[2].1, b[0].1, b[1].1, b[2].1
            );
        }
    }
}
