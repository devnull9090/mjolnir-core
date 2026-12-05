//! List a map's tags whose path contains a part, with their groups:
//! `cargo run -p blam-cache --release --example h3_tag_names -- <map> <part>`.

use std::path::Path;

use blam_cache::h3::Cache;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (Some(path), Some(part)) = (args.first(), args.get(1)) else {
        eprintln!("usage: h3_tag_names <map> <part>");
        std::process::exit(2);
    };
    let cache = Cache::open(Path::new(path), None).expect("opening the map");
    let part = part.to_lowercase();
    for t in cache.map.tags.iter().filter(|t| t.name.to_lowercase().contains(&part)) {
        println!("{:08x} {:?} {}", t.datum, t.group, t.name);
    }
}
