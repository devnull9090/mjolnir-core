//! Print every shader map hash each shader library in a Paks folder holds,
//! one `<container> <hex>` line each: to check that the maps a cooked
//! package names are in the library it ships with.
//!
//!   cargo run -p ue-iostore --example shader_map_hashes -- <paks> [container substring]
fn main() {
    let mut args = std::env::args().skip(1);
    let paks = args.next().expect("usage: shader_map_hashes <paks> [container substring]");
    let want = args.next().unwrap_or_default();
    for c in ue_iostore::load_all(&paks).expect("load containers") {
        let name = c.utoc_path.file_stem().unwrap().to_string_lossy().to_string();
        if !name.contains(&want) {
            continue;
        }
        for ch in c.chunks.iter().filter(|ch| ch.type_name() == "ShaderCodeLibrary") {
            let Ok(d) = ue_iostore::read_chunk(&c, ch, None, &[]) else { continue };
            // u32 version, then ShaderMapHashes: i32 count + FSHAHash[count].
            let n = i32::from_le_bytes(d[4..8].try_into().unwrap()) as usize;
            for i in 0..n {
                let hex: String = d[8 + 20 * i..28 + 20 * i].iter().map(|b| format!("{b:02x}")).collect();
                println!("{name} {hex}");
            }
        }
    }
}
