//! List a map's scenario scripts and globals, or print one script as
//! source: `cargo run -p blam-cache --release --example h3_scripts --
//! <map> [script name]`.
//!
//! Scenario (MCC): script string data +0x3D8 (tag data), scripts +0x3EC
//! (0x34 each: name char[32], type u16 +0x20, return type i16 +0x22, root
//! expression +0x24, parameters block +0x28), globals +0x3F8 (0x28 each:
//! name char[32], type u16 +0x20, root expression +0x24), syntax nodes
//! +0x49C (0x18 each: salt u16, function or constant type i16 +0x02, value
//! type u16 +0x04, flags u16 +0x06, next node u32 +0x08, source offset
//! +0x0C into the string data, value u32 +0x10). A node whose flags have
//! bit 0 clear is a call: its value is the node of the function's name,
//! the arguments follow along `next`. A primitive's text is its token at
//! the source offset.

use std::path::Path;

use blam_cache::h3::{Cache, Group, Struct};

const SCRIPT_TYPES: [&str; 7] = ["startup", "dormant", "continuous", "static", "command_script", "stub", "unknown6"];

fn name(b: &[u8]) -> String {
    let end = b.iter().position(|&c| c == 0).unwrap_or(b.len());
    String::from_utf8_lossy(&b[..end]).into_owned()
}

struct Tree<'a> {
    nodes: Vec<Struct<'a>>,
    strings: &'a [u8],
}

impl Tree<'_> {
    fn token(&self, i: usize) -> String {
        let off = self.nodes[i].u32(0x0C) as usize;
        self.strings.get(off..).map(name).unwrap_or_else(|| format!("<str {off}>"))
    }

    fn write(&self, index: u32, depth: usize, out: &mut String) {
        let i = (index & 0xFFFF) as usize;
        let Some(n) = self.nodes.get(i) else {
            out.push_str("<bad node>");
            return;
        };
        if n.u16(0x06) & 1 != 0 {
            // A constant's value is its own (by its value type: 5 boolean,
            // 6 real, 7 short, 8 long); anything else (a function's or an
            // object's name) is its token in the string data.
            let v = n.u32(0x10);
            let text = match n.u16(0x04) {
                5 => (if v & 1 != 0 { "true" } else { "false" }).to_string(),
                6 => format!("{}", f32::from_bits(v)),
                7 => format!("{}", v as u16 as i16),
                8 => format!("{}", v as i32),
                _ if (n.u32(0x0C) as usize) < self.strings.len() => self.token(i),
                t => format!("<type {t} value {v:#x}>"),
            };
            out.push_str(&text);
            return;
        }
        out.push('(');
        let mut child = n.u32(0x10);
        let mut first = true;
        while child != u32::MAX && (child & 0xFFFF) as usize != 0xFFFF {
            if !first {
                out.push('\n');
                out.push_str(&"  ".repeat(depth + 1));
            }
            self.write(child, depth + 1, out);
            first = false;
            child = self.nodes.get((child & 0xFFFF) as usize).map_or(u32::MAX, |c| c.u32(0x08));
        }
        out.push(')');
    }
}

fn main() {
    let mut args = std::env::args().skip(1);
    let path = args.next().expect("map");
    let wanted = args.next();
    let cache = Cache::open(Path::new(&path), None).expect("open");
    let scnr = cache.first(Group::new(b"scnr")).expect("scenario");
    let r = scnr.root;
    let scripts = r.block(0x3EC, 0x34);
    let globals = r.block(0x3F8, 0x28);
    let tree = Tree { nodes: r.block(0x49C, 0x18).iter().collect(), strings: r.data(0x3D8) };
    if let Some(wanted) = wanted {
        for s in scripts.iter().filter(|s| name(s.bytes(0, 32)) == wanted) {
            let mut out = String::new();
            tree.write(s.u32(0x24), 1, &mut out);
            let t = SCRIPT_TYPES.get(s.u16(0x20) as usize).copied().unwrap_or("?");
            println!("(script {t} {wanted}\n  {out})");
        }
        return;
    }
    println!("{}: {} scripts, {} globals, {} syntax nodes", cache.map.name, scripts.count, globals.count, tree.nodes.len());
    for s in scripts.iter() {
        let t = s.u16(0x20) as usize;
        println!(
            "  script {:<32} {:<14} returns {} params {}",
            name(s.bytes(0, 32)),
            SCRIPT_TYPES.get(t).copied().unwrap_or("?"),
            s.i16(0x22),
            s.block(0x28, 0x24).count
        );
    }
    for g in globals.iter() {
        let mut out = String::new();
        tree.write(g.u32(0x24), 1, &mut out);
        println!("  global {:<32} type {} = {}", name(g.bytes(0, 32)), g.u16(0x20), out);
    }
}
