//! Read an MCC Halo 3 map and check its resource system end to end:
//! `cargo run -p blam-cache --example h3_info -- <map> [--pages]`.
//!
//! Prints the tag and resource census, and resolves the scenario's BSP
//! resources to their bytes. `--pages` inflates every page the map names
//! (the shared ones too) and reports any that fail.

use std::collections::BTreeMap;
use std::path::Path;

use blam_cache::h3::{Cache, Group, Location};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(path) = args.first() else {
        eprintln!("usage: h3_info <map> [--pages]");
        std::process::exit(2);
    };
    let mut cache = match Cache::open(Path::new(path), None) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1);
        }
    };
    let m = &cache.map;
    println!("{} ({}), built {}", m.name, m.scenario, m.build);
    println!("{} tags in {} groups, {} pages, {} segments, {} resources", m.tags.len(), m.groups.len(), m.pages.len(), m.segments.len(), m.resources.len());
    println!("shared files: {:?}", m.shared_files);

    let mut census: BTreeMap<(usize, String), usize> = BTreeMap::new();
    for r in &m.resources {
        if let (Some(k), Some(_)) = (r.kind, r.owner) {
            *census.entry((k, r.owner_group.name())).or_default() += 1;
        }
    }
    for (i, name) in m.resource_types.iter().enumerate() {
        let owners: Vec<String> = census.iter().filter(|((k, _), _)| *k == i).map(|((_, g), n)| format!("{g} {n}")).collect();
        println!("  type {i} {name}: {}", owners.join(", "));
    }

    let wanted = [Group::new(b"sbsp"), Group::new(b"Lbsp")];
    let owned: Vec<(String, String, usize)> = m
        .tags
        .iter()
        .filter(|t| wanted.contains(&t.group))
        .flat_map(|t| m.resources_of(t.datum).iter().map(move |&i| (t.group.name(), t.name.clone(), i)))
        .collect();
    for (group, name, i) in owned {
        let r = cache.map.resources[i].clone();
        let kind = r.kind.and_then(|k| cache.map.resource_types.get(k)).cloned().unwrap_or_default();
        match cache.resource(i) {
            Ok(data) => {
                let mut to = [0usize; 3];
                for (_, v) in &r.fixups {
                    match Location::decode(*v) {
                        Some(Location::Control(_)) => to[0] += 1,
                        Some(Location::Primary(_)) => to[1] += 1,
                        Some(Location::Secondary(_)) => to[2] += 1,
                        None => {}
                    }
                }
                println!(
                    "{group} {name}: {kind}, control {} bytes, {} fixups (control {}, primary {}, secondary {}), primary {} bytes, secondary {} bytes",
                    data.control.len(),
                    r.fixups.len(),
                    to[0],
                    to[1],
                    to[2],
                    data.area(blam_cache::h3::Area::Primary).len(),
                    data.area(blam_cache::h3::Area::Secondary).len(),
                );
            }
            Err(e) => println!("{group} {name}: {kind}: {e}"),
        }
    }

    if args.iter().any(|a| a == "--pages") {
        let (mut ok, mut bytes, mut failed) = (0usize, 0u64, Vec::new());
        for i in 0..cache.map.pages.len() {
            if cache.map.pages[i].uncompressed_size == 0 {
                continue;
            }
            match cache.page(i) {
                Ok(b) => {
                    ok += 1;
                    bytes += b.len() as u64;
                }
                Err(e) => failed.push(e.to_string()),
            }
        }
        println!("pages: {ok} read ({} MB), {} failed", bytes >> 20, failed.len());
        for f in failed.iter().take(10) {
            println!("  {f}");
        }
    }
}
