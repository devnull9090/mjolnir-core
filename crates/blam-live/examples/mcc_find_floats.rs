//! Find float triples near a point in a process's writable memory:
//! `cargo run -p blam-live --release --example mcc_find_floats -- <pid> x y z [radius]`.
//! Each hit prints its address and the twelve floats after it, so a camera
//! (position then forward and up vectors) can be told from a copy of a point.

use blam_live::Process;

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let pid: u32 = a[0].parse().expect("pid");
    let at: [f32; 3] = [a[1].parse().unwrap(), a[2].parse().unwrap(), a[3].parse().unwrap()];
    let radius: f32 = a.get(4).and_then(|r| r.parse().ok()).unwrap_or(1.0);
    let p = Process::open(pid).expect("open");
    let mut hits = 0;
    for r in p.writable_regions().expect("regions") {
        if r.size > 512 << 20 {
            continue;
        }
        let Ok(bytes) = p.read(r.base, r.size as usize) else { continue };
        let f = |o: usize| f32::from_le_bytes(bytes[o..o + 4].try_into().unwrap());
        let mut o = 0;
        while o + 60 <= bytes.len() {
            let (x, y, z) = (f(o), f(o + 4), f(o + 8));
            if (x - at[0]).abs() < radius && (y - at[1]).abs() < radius && (z - at[2]).abs() < radius && x != at[0] {
                let after: Vec<String> = (3..15).map(|k| format!("{:.3}", f(o + 4 * k))).collect();
                println!("{:#x} ({x:.3}, {y:.3}, {z:.3}) {}", r.base + o as u64, after.join(" "));
                hits += 1;
                if hits > 400 {
                    return;
                }
            }
            o += 4;
        }
    }
}
