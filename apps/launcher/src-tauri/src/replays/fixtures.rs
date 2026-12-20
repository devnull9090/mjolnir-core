/// Synthetic PC film envelopes. Never read or share a player's recording.
pub(super) fn film(cu5: bool) -> Vec<u8> {
    let (flmh, ticks, options, map, data) = if cu5 {
        (0x210, 0x32c, 0x7b8, 0x7f8, 0x1f1f0)
    } else {
        (0x340, 0x45c, 0x8e8, 0x92c, 0x1f9a8)
    };
    let mut raw = vec![0; 0x20400];
    raw[0..4].copy_from_slice(b"_blf");
    raw[0x30..0x34].copy_from_slice(b"chdr");
    raw[flmh..flmh + 4].copy_from_slice(b"flmh");
    raw[ticks..ticks + 4].copy_from_slice(&5400_u32.to_le_bytes());
    raw[options + 6..options + 8].copy_from_slice(&60_u16.to_le_bytes());
    raw[options] = 3;
    raw[if cu5 { 0x1708 } else { 0x1ec8 }] = 2;
    let scenario = b"levels\\halo1\\solo\\bgl\\bgl";
    raw[map..map + scenario.len()].copy_from_slice(scenario);
    raw[data..data + 4].copy_from_slice(b"flmd");
    let end = raw.len() - 21;
    raw[data + 4..data + 8].copy_from_slice(&((end - data - 4) as u32).to_le_bytes());
    raw[end..end + 4].copy_from_slice(b"_eof");
    raw
}

/// Small CU5 archive fixture using Oodle's literal block encoding. Includes
/// non-game metadata so tests can prove it is not shared with a film.
pub(super) fn archive(raw: &[u8]) -> Vec<u8> {
    const CHUNK: usize = 128 * 1024;
    let mut out = b"HceSvFlm\x01\0\0\0".to_vec();
    out.extend((raw.len() as u64).to_le_bytes());
    out.extend(b"private-wrapper\0None\0");
    out.extend(b"\xc1\x83\x2a\x9e\x22\x22\x22\x22");
    out.extend((CHUNK as u64).to_le_bytes());
    out.push(2);
    out.extend(((raw.len() + 2 * raw.len().div_ceil(CHUNK)) as u64).to_le_bytes());
    out.extend((raw.len() as u64).to_le_bytes());
    for part in raw.chunks(CHUNK) {
        out.extend((part.len() as u64 + 2).to_le_bytes());
        out.extend((part.len() as u64).to_le_bytes());
    }
    for part in raw.chunks(CHUNK) {
        out.extend([0xcc, 6]);
        out.extend(part);
    }
    out
}
