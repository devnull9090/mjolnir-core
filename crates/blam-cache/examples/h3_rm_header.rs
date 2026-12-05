//! Hex dump the start of render method tags whose name contains a filter:
//! `cargo run -p blam-cache --release --example h3_rm_header -- <map> <filter>...`.

use std::path::Path;

use blam_cache::h3::Cache;

fn main() {
    let mut args = std::env::args().skip(1);
    let cache = Cache::open(Path::new(&args.next().expect("map")), None).expect("open");
    let filters: Vec<String> = args.collect();
    for e in &cache.map.tags {
        let g = e.group.name();
        if !g.starts_with("rm") {
            continue;
        }
        let Some(t) = cache.tag(e.datum) else { continue };
        if !filters.iter().any(|f| t.name().contains(f.as_str())) {
            continue;
        }
        let b = t.root.bytes(0, 0x50);
        let hex: Vec<String> = b.chunks(4).map(|c| c.iter().map(|x| format!("{x:02x}")).collect()).collect();
        println!("{g} {:<60} {}", t.name(), hex.join(" "));
    }
}
