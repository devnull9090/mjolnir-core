//! Find a Master Chief Collection game's simulation data arrays, the way
//! `gamestate` finds ours: `cargo run -p blam-live --release --example
//! mcc_probe -- <MCC pid> [module, default halo3.dll]`.
//!
//! MCC loads each game as a module (`halo3.dll`, `halo1.dll`, ...). If that
//! module keeps its game state in a static TLS block, as ours does, the
//! block holds pointers to self-naming `d@t@` headers.

use blam_live::gamestate::{GameState, TlsDirectory};
use blam_live::tagtable::Memory;
use blam_live::Process;

fn main() {
    let mut args = std::env::args().skip(1);
    let pid: u32 = args.next().and_then(|a| a.parse().ok()).expect("MCC pid");
    let module = args.next().unwrap_or_else(|| "halo3.dll".into());
    let p = Process::open(pid).expect("open");
    let m = p.module_info(&module).expect("module");
    println!("pid {pid} {module} at {:#x} ({:#x} bytes)", m.base, m.size);
    let tls = TlsDirectory::read(&p, m.base).expect("TLS directory");
    let index = p.u32(tls.index_address).expect("tls index");
    println!("tls index {index}, block {:#x} bytes", tls.block_size);
    match GameState::locate(&p, &p.threads().expect("threads"), index, tls.block_size) {
        Ok(gs) => {
            println!("thread {} block {:#x}: {} arrays", gs.tid, gs.block, gs.arrays.len());
            for (off, a) in &gs.arrays {
                println!("  +{off:#05x} {:<32} {:#x}", a.name, a.address);
            }
        }
        Err(e) => {
            println!("no game state in our layout: {e}");
            loose(&p, index, tls.block_size);
        }
    }
}

/// The `object` array of the simulation thread's block: its header and
/// each live element's type and data, the bipeds' first floats dumped.
fn objects(p: &Process, block: &[u8]) {
    let ptr = |off: usize| u64::from_le_bytes(block[off..off + 8].try_into().unwrap());
    let array = ptr(0x38);
    let h = p.read(array, 0x60).unwrap();
    let i32_at = |o: usize| i32::from_le_bytes(h[o..o + 4].try_into().unwrap());
    let u64_at = |o: usize| u64::from_le_bytes(h[o..o + 8].try_into().unwrap());
    let (max, size, first, count, data) = (i32_at(0x20), i32_at(0x24), i32_at(0x3C), i32_at(0x40), u64_at(0x48));
    println!("object array {array:#x}: max {max} size {size:#x} first_unallocated {first} count {count} data {data:#x}");
    for i in 0..first.max(0) as u64 {
        let Ok(e) = p.read(data + i * size as u64, size as usize) else { continue };
        let id = u16::from_le_bytes([e[0], e[1]]);
        if id == 0 {
            continue;
        }
        let words: Vec<String> = e.chunks_exact(4).map(|w| format!("{:08x}", u32::from_le_bytes(w.try_into().unwrap()))).collect();
        println!("  {i:4} {}", words.join(" "));
        if std::env::var("DUMP").ok().and_then(|d| d.parse::<u64>().ok()) == Some(i) {
            let obj = u64::from_le_bytes(e[16..24].try_into().unwrap());
            let o = p.read(obj, 0x100).unwrap();
            for (k, w) in o.chunks_exact(4).enumerate() {
                let f = f32::from_le_bytes(w.try_into().unwrap());
                print!("{:#05x}:{:>10.3} ", k * 4, f);
                if k % 6 == 5 {
                    println!();
                }
            }
            println!();
        }
    }
}

/// Any thread's block: every pointer to something that starts with a
/// printable name and carries `d@t@` within its first 0x80 bytes.
fn loose(p: &Process, index: u32, size: u64) {
    for t in p.threads().expect("threads") {
        let Ok(slots) = p.u64(t.teb + 0x58) else { continue };
        if slots == 0 {
            continue;
        }
        let Ok(block) = p.u64(slots + 8 * u64::from(index)) else { continue };
        if block == 0 {
            continue;
        }
        let Ok(bytes) = p.read(block, size as usize) else { continue };
        let mut hits = Vec::new();
        for (k, w) in bytes.chunks_exact(8).enumerate() {
            let ptr = u64::from_le_bytes(w.try_into().unwrap());
            if !(0x10000..=0x7fff_ffff_ffff).contains(&ptr) {
                continue;
            }
            let Ok(h) = p.read(ptr, 0x80) else { continue };
            let end = h.iter().position(|&c| c == 0).unwrap_or(0);
            if end < 3 || !h[..end].iter().all(|c| c.is_ascii_graphic() || *c == b' ') {
                continue;
            }
            let magic = h.windows(4).position(|w| w == b"@t@d" || w == b"d@t@");
            hits.push(format!("  +{:#05x} {:<32} {ptr:#x} magic at {magic:?}", k * 8, String::from_utf8_lossy(&h[..end])));
        }
        if hits.iter().any(|h| h.contains(" players ")) && hits.iter().any(|h| h.contains(" actor ")) {
            objects(p, &bytes);
        }
        if !hits.is_empty() && std::env::var("LIST").is_ok() {
            println!("thread {} block {block:#x}: {} named", t.tid, hits.len());
            for h in hits.iter().take(80) {
                println!("{h}");
            }
        }
    }
}
