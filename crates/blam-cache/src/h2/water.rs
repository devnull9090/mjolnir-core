//! Open water belongs to a BSP. Keep the source projection and shoreline
//! inputs in the manifest, separate from the pools in its render geometry.

use super::{render, Cache, Group, Struct, Tag};
use serde_json::{json, Value};

fn shader_template<'a>(cache: &'a Cache, shader: Tag<'a>) -> Option<&'a str> {
    if shader.group() != Group::new(b"shad")
        || shader.entry.size < 8
        || shader.file.data.len().saturating_sub(shader.root.at) < 8
    {
        return None;
    }
    let reference = shader
        .root
        .tagref(0)
        .filter(|r| r.group == Group::new(b"stem"))?;
    let template = cache
        .follow(reference)
        .filter(|t| t.group() == Group::new(b"stem"))?;
    template.name().rsplit('\\').next()
}

/// Nonzero XY extents project the shader's base bitmap onto the sea.
/// Else the shoreline is a separate alpha-only pass in the BSP. Keep
/// the distinction even though neither mask is drawn by the converter.
fn shoreline(
    cache: &Cache,
    sbsp: &Tag<'_>,
    water: Struct<'_>,
    shader: &Tag<'_>,
    template: &str,
) -> Option<Value> {
    let center = [water.f32(0x90), water.f32(0x94)];
    let extents = [water.f32(0x98), water.f32(0x9C)];
    if extents != [0.0; 2] {
        if !center.iter().all(|v| v.is_finite())
            || !extents.iter().all(|v| v.is_finite() && *v > 0.0)
        {
            return None;
        }
        if shader.entry.size < 0x28 || shader.file.data.len().saturating_sub(shader.root.at) < 0x28
        {
            return None;
        }
        let slot = render::template(template)
            .slots
            .iter()
            .position(|&role| role == "base")?;
        let post = shader.root.block(0x20, 0x7C).get(0)?;
        let image = post.block(4, 12).get(slot)?;
        let bitmap = cache.tag(shader.file, image.u32(0))?;
        if bitmap.group() != Group::new(b"bitm")
            || bitmap.name().is_empty()
            || render::is_placeholder(bitmap.name())
        {
            return None;
        }
        return Some(json!({
            "kind": "projected_bitmap", "bitmap": bitmap.name(), "center": center, "extents": extents,
        }));
    }
    let edges: Vec<_> = sbsp
        .root
        .block(0xA4, 0x20)
        .iter()
        .filter_map(|m| {
            let s = cache.follow(m.tagref(8).or_else(|| m.tagref(0))?)?;
            (shader_template(cache, s)? == "water_edge_blend").then(|| s.name())
        })
        .collect();
    (!edges.is_empty()).then(|| json!({"kind": "water_edge_blend", "shaders": edges}))
}

/// Each 0xAC-byte entry at BSP +0x214 can carry a camera-relative
/// surface. An unused entry can retain its projection and even geometry
/// with a null shader. A pool can have a shader with no field of view.
pub(super) fn open_seas(cache: &Cache, sbsp: &Tag<'_>) -> Vec<Value> {
    let root = sbsp.root;
    if sbsp.entry.size < 0x21C || root.file.data.len().saturating_sub(root.at) < 0x21C {
        return Vec::new();
    }
    let records = root.block(0x214, 0xAC);
    if records.count == 0 || records.get(records.count - 1).is_none() {
        return Vec::new();
    }
    records
        .iter()
        .enumerate()
        .filter_map(|(index, water)| {
            let fov = water.f32(0x7C);
            let aspect = water.f32(0x80);
            let height = water.f32(0x84);
            let far = water.f32(0x88);
            if !(fov > 0.0 && fov < std::f32::consts::PI && aspect > 0.0 && far > 0.0)
                || !aspect.is_finite()
                || !height.is_finite()
                || !far.is_finite()
            {
                return None;
            }
            let shader =
                cache.follow(water.tagref(0).filter(|r| r.group == Group::new(b"shad"))?)?;
            let template = shader_template(cache, shader)?;
            if !matches!(
                template,
                "water_static" | "ocean_static" | "ocean_static_opaque_blend"
            ) {
                return None;
            }
            let mut sea = json!({
                "index": index, "units": "halo_wu", "height": height,
                "fov_radians": fov, "aspect": aspect, "far": far,
                "shader": shader.name(), "template": template,
            });
            if let Some(mask) = shoreline(cache, sbsp, water, &shader, template) {
                sea["shoreline"] = mask;
            }
            Some(sea)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::h2::testmap::TestMap;

    fn shader(map: &mut TestMap, name: &str, template: &str) -> (u32, usize) {
        let (stem, _) = map.tag(b"stem", template, 4);
        let (id, at) = map.tag(b"shad", name, 0x28);
        map.tagref(at, b"stem", stem);
        (id, at)
    }

    fn open(map: TestMap) -> Cache {
        let mut cache = map.open();
        for tag in &mut cache.map.tags {
            tag.size = if tag.group == Group::new(b"sbsp") {
                0x240
            } else {
                0x28
            };
        }
        cache
    }

    fn surface(map: &mut TestMap, at: usize, shader: u32, fov: f32, height: f32) {
        map.tagref(at, b"shad", shader);
        map.u32s(at + 0x7C, &[fov, 1.33, height, 512.0].map(f32::to_bits));
    }

    #[test]
    fn projection_and_shader_must_both_describe_open_water() {
        let mut map = TestMap::new();
        let (bsp, root) = map.tag(b"sbsp", "beach", 0x240);
        let (ocean, _) = shader(&mut map, "sea", "water_static");
        let (pool, _) = shader(&mut map, "pond", "water_pool");
        let (edge, _) = shader(&mut map, "shore", "water_edge_blend");
        let material = map.block(root + 0xA4, 1, 0x20);
        map.tagref(material + 8, b"shad", edge);
        let cases = [
            (u32::MAX, 1.1, 12.0),
            (ocean, 0.0, 1.0),
            (pool, 1.1, 3.0),
            (ocean, f32::NAN, -2.0),
            (ocean, 1.1, f32::INFINITY),
            (ocean, 1.1, 0.0),
        ];
        let records = map.block(root + 0x214, cases.len(), 0xAC);
        for (slot, (id, fov, height)) in cases.into_iter().enumerate() {
            surface(&mut map, records + slot * 0xAC, id, fov, height);
        }
        let mut cache = open(map);
        let seas = open_seas(&cache, &cache.tag(&cache.map, bsp).unwrap());
        assert_eq!(seas.len(), 1);
        assert_eq!(seas[0]["index"], 5);
        assert_eq!(seas[0]["height"], 0.0);
        assert_eq!(seas[0]["shader"], "sea");
        assert_eq!(
            seas[0]["shoreline"],
            json!({"kind":"water_edge_blend", "shaders":["shore"]})
        );
        cache.map.tags[0].size = 0x214;
        assert!(open_seas(&cache, &cache.tag(&cache.map, bsp).unwrap()).is_empty());
    }

    #[test]
    fn projected_clip_uses_the_base_bitmap_and_signed_center() {
        let mut map = TestMap::new();
        let (bsp, root) = map.tag(b"sbsp", "harbour", 0x240);
        let (ocean, shader) = shader(&mut map, "sea", "ocean_static");
        let (image, _) = map.tag(b"bitm", "clip", 4);
        let post = map.block(shader + 0x20, 1, 0x7C);
        let images = map.block(post + 4, 3, 12);
        map.u32s(images + 24, &[image]);
        let records = map.block(root + 0x214, 2, 0xAC);
        for i in 0..2 {
            let at = records + i * 0xAC;
            surface(&mut map, at, ocean, 1.1, -2.0);
            map.u32s(
                at + 0x90,
                &[-7.0f32, 4.0, 12.0, if i == 0 { 6.0 } else { 0.0 }].map(f32::to_bits),
            );
        }
        let cache = open(map);
        let seas = open_seas(&cache, &cache.tag(&cache.map, bsp).unwrap());
        assert_eq!(seas.len(), 2);
        assert_eq!(
            seas[0]["shoreline"],
            json!({
                "kind":"projected_bitmap", "bitmap":"clip", "center":[-7.0,4.0], "extents":[12.0,6.0]
            })
        );
        assert!(seas[1].get("shoreline").is_none());
    }

    #[test]
    fn optional_live_open_seas_and_inactive_records() {
        let Some(dir) = std::env::var_os("MCC_DIR") else {
            return;
        };
        let dir = std::path::Path::new(&dir).join("halo2/h2_maps_win64_dx11");
        for (name, expected) in [
            ("zanzibar", Some((-3.0, "water_edge_blend"))),
            ("dune", Some((-5.0, "water_edge_blend"))),
            ("needle", Some((-3.2, "water_edge_blend"))),
            ("headlong", Some((3.7, "projected_bitmap"))),
            ("gemini", None),
            ("beavercreek", None),
            ("waterworks", None),
        ] {
            let path = dir.join(format!("{name}.map"));
            if !path.is_file() {
                continue;
            }
            let cache = Cache::open(&path, None).unwrap();
            let scenario = cache.scenario().unwrap();
            let entry = scenario.root.block(0x210, 0x44).get(0).unwrap();
            let bsp = cache.follow(entry.tagref(0x10).unwrap()).unwrap();
            let seas = open_seas(&cache, &bsp);
            assert_eq!(seas.len(), usize::from(expected.is_some()), "{name}");
            if let Some((height, kind)) = expected {
                assert!(
                    (seas[0]["height"].as_f64().unwrap() - height).abs() < 1e-5,
                    "{name}"
                );
                assert_eq!(seas[0]["shoreline"]["kind"], kind, "{name}");
            }
        }
    }
}
