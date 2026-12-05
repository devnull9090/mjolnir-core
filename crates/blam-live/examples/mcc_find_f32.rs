//! Find a float in MCC Halo 3's per-game state:
//! `cargo run -p blam-live --release --example mcc_find_f32 -- <value> [tolerance]`.

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let value: f32 = a.first().and_then(|s| s.parse().ok()).expect("usage: mcc_find_f32 <value> [tolerance]");
    let tol: f32 = a.get(1).and_then(|s| s.parse().ok()).unwrap_or(1e-4);
    let p = blam_live::mcc::attach().expect("attach to MCC");
    for (slot, ptr, at) in blam_live::mcc::find_f32(&p, value, tol).expect("scan") {
        println!("slot {slot:4} ptr {ptr:#x} +{:#x} at {at:#x}", at - ptr);
    }
}
