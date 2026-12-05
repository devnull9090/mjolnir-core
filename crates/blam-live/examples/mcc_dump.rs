//! Print a span of another process's memory as floats:
//! `cargo run -p blam-live --release --example mcc_dump -- <pid> <address> [before] [after]`.

use blam_live::Process;

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let pid: u32 = a[0].parse().expect("pid");
    let at = u64::from_str_radix(a[1].trim_start_matches("0x"), 16).expect("address");
    let before: u64 = a.get(2).and_then(|v| v.parse().ok()).unwrap_or(0x80);
    let after: u64 = a.get(3).and_then(|v| v.parse().ok()).unwrap_or(0x80);
    let p = Process::open(pid).expect("open");
    let start = at - before;
    let bytes = p.read(start, (before + after) as usize).expect("read");
    for (k, w) in bytes.chunks_exact(4).enumerate() {
        let off = k as i64 * 4 - before as i64;
        let f = f32::from_le_bytes(w.try_into().unwrap());
        let u = u32::from_le_bytes(w.try_into().unwrap());
        print!("{off:+05x}:{f:>9.3}|{u:08x} ");
        if k % 4 == 3 {
            println!();
        }
    }
}
