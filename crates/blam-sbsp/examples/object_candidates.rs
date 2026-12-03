//! How many collision surfaces each instanced-geometry definition hands the
//! narrow phase for an object-sized box at each given point, against how many
//! surfaces really overlap that box. Havok builds one collision agent per
//! candidate, so the first number is what an object resting there costs.
//!
//!   cargo run -p blam-sbsp --example object_candidates -- <payload> <half> <x y z>...
//!
//! Points are world positions; `half` is the box's half-size in world units.
use blam_sbsp::unpack16::{self, Tables};
use blam_sbsp::{convert, mopp, transplant};
use blam_tag::blockedit::find_block;

fn bytecode(v: &blam_tag::Value<'_>, out: &mut Vec<u8>) {
    match v {
        blam_tag::Value::Block(b) => {
            if b.elements.len() > out.len() {
                *out = b.elements.to_vec();
            }
            for kids in &b.children {
                for k in kids {
                    bytecode(k, out);
                }
            }
        }
        blam_tag::Value::Struct { children } | blam_tag::Value::Array { children } => {
            for k in children {
                bytecode(k, out);
            }
        }
        _ => {}
    }
}

fn f32_at(b: &[u8], o: usize) -> f32 {
    f32::from_le_bytes(b[o..o + 4].try_into().unwrap())
}

struct Def {
    d: usize,
    pos: [f32; 3],
    code: Vec<u8>,
    q: mopp::Quant,
    boxes: Vec<([f32; 3], [f32; 3])>,
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let file = std::fs::read(&a[0]).expect("read");
    let half: f32 = a[1].parse().unwrap();
    let pts: Vec<f32> = a[2..].iter().map(|s| s.parse().unwrap()).collect();
    let tag = blam_tag::TagFile::parse(&file, None).expect("parse");
    let layout = tag.layout().expect("layout");
    let root = tag.read_data(&layout).expect("data");
    let inst = find_block(&layout, &file, &root, convert::INSTANCES).expect("instances");

    let mut defs = Vec::new();
    for i in 0..inst.block.count as usize {
        let e = inst.block.element(i).unwrap();
        let d = i16::from_le_bytes([e[52], e[53]]);
        if d < 0 {
            continue;
        }
        let d = d as usize;
        // Instance transform: scale, forward, left, up, position.
        let pos = [f32_at(e, 40), f32_at(e, 44), f32_at(e, 48)];
        let coll = transplant::definition(d);
        let base = coll.trim_end_matches(".collision info").to_string();
        let get = |n: &str| -> &[u8] {
            find_block(&layout, &file, &root, &format!("{coll}.{n}"))
                .map(|f| f.block.elements)
                .unwrap_or(&[])
        };
        let t = Tables {
            bsp3d_nodes: get("bsp3d nodes"),
            planes: get("planes"),
            leaves: get("leaves"),
            bsp2d_references: get("bsp2d references"),
            bsp2d_nodes: get("bsp2d nodes"),
            surfaces: get("surfaces"),
            edges: get("edges"),
            vertices: get("vertices"),
        };
        let (c, _) = unpack16::unpack(&t).expect("unpack");
        let boxes = (0..c.surfaces.len())
            .map(|s| {
                let mut lo = [f32::MAX; 3];
                let mut hi = [f32::MIN; 3];
                for p in unpack16::polygon(&c, s) {
                    for k in 0..3 {
                        lo[k] = lo[k].min(p[k]);
                        hi[k] = hi[k].max(p[k]);
                    }
                }
                (lo, hi)
            })
            .collect::<Vec<_>>();
        let m = find_block(&layout, &file, &root, &format!("{base}.mopp codes")).expect("mopp");
        let mut code = Vec::new();
        for v in &m.block.children[0] {
            bytecode(v, &mut code);
        }
        let me = m.block.element(0).unwrap();
        let q = mopp::Quant {
            offset: [f32_at(me, 32), f32_at(me, 36), f32_at(me, 40)],
            scale: f32_at(me, 44),
        };
        let (mut depth, mut rescales) = (0u32, 0usize);
        mopp::walk(&code, 0, &mut |n, dd| {
            depth = depth.max(dd);
            if let mopp::Node::Rescale { .. } = n.node {
                rescales += 1;
            }
        })
        .expect("walk");
        println!(
            "def {d}: {} surfaces, mopp {} B, one byte = {:.2} wu, depth {depth}, {rescales} rescale(s)",
            boxes.len(),
            code.len(),
            65536.0 / q.scale,
        );
        defs.push(Def {
            d,
            pos,
            code,
            q,
            boxes,
        });
    }

    let (mut tot_cand, mut tot_real) = (0usize, 0usize);
    for p in pts.chunks(3) {
        let mut line = format!("({:7.2}, {:7.2}, {:6.2}):", p[0], p[1], p[2]);
        let (mut cand, mut real) = (0usize, 0usize);
        for df in &defs {
            // The instances carry no rotation or scale on the maps probed here.
            let l = [p[0] - df.pos[0], p[1] - df.pos[1], p[2] - df.pos[2]];
            let lo = [l[0] - half, l[1] - half, l[2] - half];
            let hi = [l[0] + half, l[1] + half, l[2] + half];
            let hits = mopp::query(&df.code, &df.q.query_box(lo, hi)).expect("query");
            let r = df
                .boxes
                .iter()
                .filter(|(bl, bh)| (0..3).all(|k| bl[k] <= hi[k] && lo[k] <= bh[k]))
                .count();
            if std::env::var_os("DETAIL").is_some() && df.d == 0 {
                // How far each candidate's box lies from the query box, and
                // how big it is: tells a coarse grid from oversized surfaces.
                let mut gaps: Vec<(f32, f32)> = hits
                    .iter()
                    .map(|&h| {
                        let (bl, bh) = df.boxes[h as usize];
                        let gap = (0..3)
                            .map(|k| (bl[k] - hi[k]).max(lo[k] - bh[k]).max(0.0))
                            .fold(0.0f32, f32::max);
                        let size = (0..3).map(|k| bh[k] - bl[k]).fold(0.0f32, f32::max);
                        (gap, size)
                    })
                    .collect();
                gaps.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
                let pick = |f: f32| gaps.get(((gaps.len() as f32 - 1.0) * f) as usize).copied();
                let big = gaps.iter().filter(|g| g.1 > 20.0).count();
                println!(
                    "   d0 gap/size p10 {:?} p50 {:?} p90 {:?} max {:?}; {big} candidate(s) over 20 wu",
                    pick(0.1), pick(0.5), pick(0.9), gaps.last()
                );
            }
            if !hits.is_empty() || r > 0 {
                line += &format!(" d{}={}/{}", df.d, hits.len(), r);
            }
            cand += hits.len();
            real += r;
        }
        println!("{line}  total {cand} candidates, {real} real");
        tot_cand += cand;
        tot_real += real;
    }
    println!(
        "{} points: {tot_cand} candidates, {tot_real} real",
        pts.len() / 3
    );
}
