//! Recompile every instanced-geometry definition's MOPP in a built BSP with
//! the current compiler, to compare trees before and after a compiler change.
//!
//!   cargo run -p blam-sbsp --example recompile_mopps -- <payload in> <payload out>
use blam_sbsp::convert;
use blam_tag::blockedit::find_block;

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let file = std::fs::read(&a[0]).expect("read");
    let defs = {
        let tag = blam_tag::TagFile::parse(&file, None).expect("parse");
        let layout = tag.layout().expect("layout");
        let root = tag.read_data(&layout).expect("data");
        let inst = find_block(&layout, &file, &root, convert::INSTANCES).expect("instances");
        let mut defs: Vec<usize> = (0..inst.block.count as usize)
            .filter_map(|i| {
                let e = inst.block.element(i).unwrap();
                let d = i16::from_le_bytes([e[52], e[53]]);
                (d >= 0).then_some(d as usize)
            })
            .collect();
        defs.sort_unstable();
        defs.dedup();
        defs
    };
    let (out, lens) = convert::compile_definition_mopps(&file, &defs).expect("compile");
    for (d, n) in defs.iter().zip(&lens) {
        println!("definition {d}: {n} B");
    }
    std::fs::write(&a[1], out).expect("write");
}
