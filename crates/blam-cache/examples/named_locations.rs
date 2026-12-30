//! Inspect MCC location data without staging, baking or installing a map.
//! cargo run -p blam-cache --example named_locations -- [--at X Y Z] <scenario.map> ...
//! One JSON record per map. Coordinates are in source world units.
//! See docs/re/named_location_volumes.md for the measured layouts and limits.

use blam_cache::{
    detect::{self, Build, Game},
    h1, h2,
    h2::Group,
    h3, h4, locations, reach,
};
use serde_json::{json, Value};
use std::{fs::File, io::Read, path::Path};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

// CU5 tests the vertical envelope and uses a nonzero XY winding number.
// Concave and even self-intersecting footprints occur in the source data.
fn contains(points: &[[f32; 5]], height: f32, sink: f32, [x, y, z]: [f32; 3]) -> bool {
    if points.len() < 3 {
        return false;
    }
    let mut prev = &points[points.len() - 1];
    let (mut low, mut high) = (prev[2], prev[2]);
    let mut winding = 0;
    for p in points {
        low = low.min(p[2]);
        high = high.max(p[2]);
        if (prev[1] > y) != (p[1] > y) {
            let cross = (p[0] - prev[0]).mul_add(y - prev[1], -(x - prev[0]) * (p[1] - prev[1]));
            if p[1] > y && cross > 0.0 {
                winding += 1;
            } else if p[1] <= y && cross < 0.0 {
                winding -= 1;
            }
        }
        prev = p;
    }
    winding != 0 && (low - sink..=high + height).contains(&z)
}

fn report(set: locations::NamedLocations, at: Option<[f32; 3]>, halo2: bool) -> Value {
    let text = |key: &str| set.labels.get(key).and_then(|row| row.get("en"));
    if halo2 {
        let territories: Vec<_> = set
            .territories
            .iter()
            .filter_map(|t| {
                if let Some([x, y, z]) = at {
                    let [cx, cy, cz] = t.markers[0];
                    if !(cz - t.below..=cz + t.above).contains(&z) || (x - cx).hypot(y - cy) > t.radius {
                        return None;
                    }
                }
                let mut row = json!(t);
                row["english"] = json!(text(&t.key));
                Some(row)
            })
            .collect();
        return json!({"territories":territories});
    }
    let mut volumes = Vec::new();
    for (i, v) in set.volumes.iter().enumerate() {
        if at.is_some_and(|p| !contains(&v.points, v.height, v.sink, p)) {
            continue;
        }
        let mut row = json!({
            "volume_number": i+1, "key": v.key, "english": text(&v.key),
            "name_index": set.names.iter().position(|s| s == &v.key),
            "height": v.height, "sink": v.sink,
        });
        if at.is_none() {
            row["points"] = json!(v.points);
        }
        volumes.push(row);
    }
    if at.is_some() {
        json!({"volumes":volumes})
    } else {
        json!({"location_names":set.names, "volumes":volumes})
    }
}

// CE and H3 controls. Report only what we actually checked. Ordinary trigger
// blocks and tag paths containing "location" are not HUD callouts.
fn inspect(path: &Path, at: Option<[f32; 3]>) -> Result<Value> {
    let file = File::open(path)?;
    let len = file.metadata()?.len();
    let mut header = Vec::new();
    file.take(detect::HEADER_PROBE as u64).read_to_end(&mut header)?;
    let id = detect::identify(&header, len)?;
    if id.build != Build::Mcc {
        return Err("expected an MCC map".into());
    }
    let mut result = match id.game {
        Game::Halo1 => {
            let m = h1::CacheFile::open(path)?;
            let (_, scnr) = m.scenario()?;
            let locs = m.tags.iter().filter(|t| t.group == h1::Group::new(b"locs")).count();
            json!({"locs_tags":locs, "ordinary_triggers":scnr.block(0x360, 96).count})
        }
        Game::Halo3 => {
            let m = h3::CacheFile::open(path)?;
            let scnr = m
                .first(Group::new(b"scnr"))
                .and_then(|t| t.offset)
                .ok_or("missing scnr")?;
            let locs = m.tags.iter().filter(|t| t.group == Group::new(b"locs")).count();
            let (n, at) = m.block(scnr + 0x258, 68);
            let mut triggers = Vec::new();
            for i in 0..n {
                triggers.push(m.string(u32::from_le_bytes(m.data[at + i * 68..at + i * 68 + 4].try_into()?)));
            }
            json!({"locs_tags":locs, "ordinary_triggers":n, "trigger_names":triggers})
        }
        Game::Halo2 => report(locations::halo2(&h2::CacheFile::open(path)?)?, at, true),
        Game::HaloReach => report(locations::reach(&reach::CacheFile::open(path)?)?, at, false),
        Game::Halo4 | Game::Halo2Anniversary => report(locations::gen4(&h4::CacheFile::open(path)?)?, at, false),
        Game::Halo3Odst => return Err("ODST layout not measured".into()),
    };
    result["map"] = json!(path.file_stem().unwrap_or_default().to_string_lossy());
    result["game"] = json!(id.game.slug());
    if let Some(p) = at {
        result["at"] = json!(p);
    }
    Ok(result)
}

fn main() -> Result<()> {
    let mut maps = std::env::args_os().skip(1).peekable();
    let mut at = None;
    if maps.peek().is_some_and(|arg| arg == "--at") {
        maps.next();
        let mut point = [0.0_f32; 3];
        for v in &mut point {
            *v = maps
                .next()
                .and_then(|s| s.to_str()?.parse::<f32>().ok())
                .filter(|n| n.is_finite())
                .ok_or("expected --at X Y Z in world units")?;
        }
        at = Some(point);
    }
    if maps.peek().is_none() {
        return Err("usage: named_locations [--at X Y Z] <scenario.map> ...".into());
    }
    for path in maps {
        let path = Path::new(&path);
        let record = inspect(path, at).map_err(|e| format!("{}: {e}", path.display()))?;
        println!("{record}");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn volume_uses_extreme_vertex_heights_and_signed_sink() {
        let pts = [
            [0.0, 0.0, 1.0, 0.0, 0.0],
            [4.0, 0.0, 0.0, 0.0, 0.0],
            [0.0, 4.0, 2.0, 0.0, 0.0],
        ];
        let hit = |z| contains(&pts, 2.0, -1.0, [1.0, 1.0, z]);
        assert!(!hit(0.99) && hit(1.0) && hit(4.0) && !hit(4.01));
        assert!(!contains(&pts, 2.0, -1.0, [3.0, 3.0, 2.0]));
        assert!(!contains(&[], 2.0, 1.0, [0.0; 3]));
    }

    #[test]
    fn winding_accepts_reversed_and_twice_traced_outlines() {
        let mut square = [[0.0, 0.0], [3.0, 0.0], [3.0, 3.0], [0.0, 3.0]].map(|[x, y]| [x, y, 0.0, 0.0, 0.0]);
        assert!(contains(&square, 1.0, 1.0, [1.0; 3]));
        square.reverse();
        assert!(contains(&[square, square].concat(), 1.0, 1.0, [1.0; 3]));
    }
}
