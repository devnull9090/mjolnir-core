//! Read, or write, floats at an address in MCC:
//! `cargo run -p blam-live --release --example mcc_poke_f32 -- <hex address> [value]`.
//! Prints the eight floats from the address (after any write).

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let at = u64::from_str_radix(a[0].trim_start_matches("0x"), 16).expect("hex address");
    let p = blam_live::mcc::attach().expect("attach to MCC");
    if let Some(v) = a.get(1).and_then(|s| s.parse::<f32>().ok()) {
        p.write(at, &v.to_le_bytes()).expect("write");
        std::thread::sleep(std::time::Duration::from_millis(300));
    }
    let b = p.read(at, 32).expect("read");
    let f: Vec<f32> = b.chunks_exact(4).map(|w| f32::from_le_bytes(w.try_into().unwrap())).collect();
    println!("{at:#x}: {f:?}");
}
