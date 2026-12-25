//! CU5 keeps finished films under PersistentDownloadDir/SavedFilms in
//! HceSvFlm envelopes. The inner stream is the same BLF Theater plays.
//! Read a single block to index a film and expand the rest only on demand.
use std::{
    fs::File,
    io::{Read, Seek, SeekFrom, Write},
};

pub mod stamp;

pub const MAX_DECOMPRESSED_REPLAY_BYTES: u64 = 256 * 1024 * 1024;

const MAGIC: &[u8] = b"HceSvFlm\x01\0\0\0";
const PACKAGE: &[u8] = b"\xc1\x83\x2a\x9e\x22\x22\x22\x22";
const BLOCK: usize = 128 * 1024;
const DIRECTORY_LIMIT: u64 = 64 * 1024;
const BAD: &str = "This CU5 recording is incomplete or uses an unsupported format.";

pub fn packed(name: &str) -> bool {
    name.len() > 8 && name.as_bytes()[name.len() - 8..].eq_ignore_ascii_case(b".filmhce")
}

fn size(buf: &[u8], i: usize) -> Result<usize, String> {
    let value = u64::from_le_bytes(buf.get(i..i + 8).ok_or(BAD)?.try_into().unwrap());
    value.try_into().map_err(|_| BAD.to_owned())
}

struct Table {
    start: u64,
    blocks: Vec<(usize, usize)>,
    length: u64,
}

fn table(buf: &[u8], file_size: u64) -> Result<Table, String> {
    if !buf.starts_with(MAGIC) {
        return Err(BAD.into());
    }
    let length = size(buf, 12)?;
    if length == 0 || length as u64 > MAX_DECOMPRESSED_REPLAY_BYTES {
        return Err("This CU5 recording has an invalid size or exceeds 256 MiB.".into());
    }
    // The UE tagged-property metadata varies with the recorded map.
    let header = buf
        .windows(PACKAGE.len())
        .position(|w| w == PACKAGE)
        .ok_or(BAD)?;
    if header < 20
        || size(buf, header + 8)? != BLOCK
        || buf.get(header + 16) != Some(&2)
        || size(buf, header + 25)? != length
    {
        return Err(BAD.into());
    }
    let count = length.div_ceil(BLOCK);
    let first = header + 33;
    let start = first + count * 16;
    let payload = size(buf, header + 17)?;
    if start > buf.len() || payload.checked_add(start).map(|v| v as u64) != Some(file_size) {
        return Err(BAD.into());
    }
    let mut blocks = Vec::with_capacity(count);
    let mut remaining = payload;
    for idx in 0..count {
        let offset = first + idx * 16;
        let input = size(buf, offset)?;
        let output = size(buf, offset + 8)?;
        if !(1..=BLOCK * 2).contains(&input) || output != (length - idx * BLOCK).min(BLOCK) {
            return Err(BAD.into());
        }
        remaining = remaining.checked_sub(input).ok_or(BAD)?;
        blocks.push((input, output));
    }
    if remaining != 0 {
        return Err(BAD.into());
    }
    Ok(Table {
        start: start as u64,
        blocks,
        length: length as u64,
    })
}

pub fn unpack(file: &mut File, target: &mut impl Write, first_only: bool) -> Result<u64, String> {
    let mut buf = Vec::new();
    file.rewind().map_err(|e| e.to_string())?;
    file.take(DIRECTORY_LIMIT)
        .read_to_end(&mut buf)
        .map_err(|e| e.to_string())?;
    let info = table(&buf, file.metadata().map_err(|e| e.to_string())?.len())?;
    file.seek(SeekFrom::Start(info.start))
        .map_err(|e| e.to_string())?;
    for (index, (input, output)) in info.blocks.iter().enumerate() {
        buf.resize(*input, 0);
        file.read_exact(&mut buf).map_err(|_| BAD)?;
        // Empty search roots select the bundled Rust decoder.
        let decoded =
            std::panic::catch_unwind(|| ue_iostore::oodle::decompress(&buf, *output, &[]))
                .map_err(|_| BAD)?
                .map_err(|_| BAD)?;
        if decoded.len() != *output || (index == 0 && !decoded.starts_with(b"_blf")) {
            return Err(BAD.into());
        }
        target
            .write_all(&decoded)
            .map_err(|e| format!("Could not unpack this recording. {e}"))?;
        if first_only {
            break;
        }
    }
    Ok(info.length)
}

pub fn header(file: &mut File) -> Result<(Vec<u8>, u64), String> {
    let mut data = Vec::new();
    let len = unpack(file, &mut data, true)?;
    Ok((data, len))
}

/// Clear the recorder's workstation stamp in an upload copy. CU4 and CU5
/// both place it 0x94 bytes into flmh. Never search and replace text in
/// simulation data, change the file length or edit the local recording.
pub fn scrub_share_header(prefix: &mut [u8]) -> Result<(), String> {
    let (header, data) = if prefix.get(0x210..0x214) == Some(b"flmh") {
        (0x210, 0x1f1f0)
    } else if prefix.get(0x340..0x344) == Some(b"flmh") {
        (0x340, 0x1f9a8)
    } else {
        return Err(BAD.into());
    };
    if !prefix.starts_with(b"_blf")
        || prefix.get(0x30..0x34) != Some(b"chdr")
        || prefix.get(data..data + 4) != Some(b"flmd")
        || prefix[data - 44..data].iter().any(|&b| b != 0)
    {
        return Err("Cannot prepare this film format for sharing.".into());
    }
    let stamp = &mut prefix[header + 0x94..header + 0xd4];
    if stamp.last() != Some(&0) {
        return Err("Unsupported recorder metadata. Keep this recording local.".into());
    }
    stamp.fill(0);
    Ok(())
}

/// Validate the complete buffer before preparing the public copy.
pub fn prepare_share(bytes: &mut [u8]) -> Result<(), String> {
    if bytes.len() as u64 > MAX_DECOMPRESSED_REPLAY_BYTES {
        return Err(BAD.into());
    }
    check_complete(
        &mut std::io::Cursor::new(&*bytes),
        bytes,
        bytes.len() as u64,
    )?;
    scrub_share_header(bytes)
}

pub fn check_complete(
    file: &mut (impl Read + Seek),
    prefix: &[u8],
    raw_bytes: u64,
) -> Result<(), String> {
    // PC saved films end in an _eof chunk. A growing autosave can already
    // have a plausible header even when its stream is not complete.
    let data = if prefix.get(0x210..0x214) == Some(b"flmh") {
        0x1f1f0
    } else if prefix.get(0x340..0x344) == Some(b"flmh") {
        0x1f9a8
    } else {
        return Err("Unrecognized film header.".into());
    };
    // The flmd length (little-endian) includes 12 of its 16 header bytes.
    let stream_len = prefix
        .get(data + 4..data + 8)
        .map(|v| u32::from_le_bytes(v.try_into().unwrap()))
        .unwrap_or_default();
    let eof = data as u64 + u64::from(stream_len) + 4;
    let mut tag = [0u8; 4];
    if prefix.get(0x30..0x34) != Some(b"chdr")
        || prefix.get(data..data + 4) != Some(b"flmd")
        || stream_len <= 12
        || eof + 17 > raw_bytes
        || file.seek(SeekFrom::Start(eof)).is_err()
        || file.read_exact(&mut tag).is_err()
        || &tag != b"_eof"
    {
        return Err("This recording is incomplete or damaged.".into());
    }
    Ok(())
}

#[cfg(all(feature = "native", windows))]
mod native {
    use super::*;
    use std::os::windows::{
        ffi::OsStringExt,
        io::{BorrowedHandle, RawHandle},
    };
    use std::path::PathBuf;

    /// # Safety
    /// The caller owns a writable upload buffer of length `length`.
    #[no_mangle]
    pub unsafe extern "C" fn mjolnir_film_prepare_share(dest: *mut u8, length: usize) -> i32 {
        if dest.is_null() || length as u64 > MAX_DECOMPRESSED_REPLAY_BYTES {
            return 0;
        }
        let bytes = unsafe { std::slice::from_raw_parts_mut(dest, length) };
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            prepare_share(bytes).is_ok()
        }))
        .unwrap_or(false) as i32
    }

    /// # Safety
    /// `ptr` is null or a NUL-terminated string.
    unsafe fn text<'a>(ptr: *const std::ffi::c_char) -> Option<&'a str> {
        (!ptr.is_null())
            .then(|| unsafe { std::ffi::CStr::from_ptr(ptr) })?
            .to_str()
            .ok()
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn MultiByteToWideChar(
            page: u32,
            flags: u32,
            from: *const u8,
            from_len: i32,
            to: *mut u16,
            to_len: i32,
        ) -> i32;
    }

    /// A path as the DLL holds it: in the system's ANSI code page, so a
    /// Windows user name like José is not UTF-8.
    ///
    /// # Safety
    /// `ptr` is null or a NUL-terminated string.
    unsafe fn path(ptr: *const std::ffi::c_char) -> Option<PathBuf> {
        const CP_ACP: u32 = 0;
        if ptr.is_null() {
            return None;
        }
        let bytes = unsafe { std::ffi::CStr::from_ptr(ptr) }.to_bytes();
        let len = i32::try_from(bytes.len()).ok().filter(|n| *n > 0)?;
        // One byte never becomes more than one UTF-16 unit.
        let mut wide = vec![0u16; bytes.len()];
        let n =
            unsafe { MultiByteToWideChar(CP_ACP, 0, bytes.as_ptr(), len, wide.as_mut_ptr(), len) };
        (n > 0).then(|| std::ffi::OsString::from_wide(&wide[..n as usize]).into())
    }

    /// Write the stamp beside a film just recorded. `line` is what
    /// MJOLNIRLevelLoader noted as the match started. 1 when it is written.
    ///
    /// # Safety
    /// Both arguments are null or NUL-terminated strings.
    #[no_mangle]
    pub unsafe extern "C" fn mjolnir_film_write_stamp(
        film: *const std::ffi::c_char,
        line: *const std::ffi::c_char,
    ) -> i32 {
        let (Some(film), Some(line)) = (unsafe { path(film) }, unsafe { text(line) }) else {
            return 0;
        };
        std::panic::catch_unwind(|| {
            stamp::Stamp::from_line(line, stamp::installed_runtime())
                .is_some_and(|s| s.save(&film).is_ok())
        })
        .unwrap_or(false) as i32
    }

    /// The runtime version a film was recorded with, or with a null `film`
    /// the installed one. Empty when unknown. Returns 1 when there is one.
    ///
    /// # Safety
    /// `film` is null or a NUL-terminated string, `out` is `cap` writable bytes.
    #[no_mangle]
    pub unsafe extern "C" fn mjolnir_film_runtime(
        film: *const std::ffi::c_char,
        out: *mut u8,
        cap: usize,
    ) -> i32 {
        if out.is_null() || cap == 0 {
            return 0;
        }
        let installed = film.is_null();
        let film = unsafe { path(film) };
        let version = std::panic::catch_unwind(|| {
            if installed {
                stamp::installed_runtime()
            } else {
                stamp::load(&film?)?.runtime
            }
        })
        .ok()
        .flatten()
        .unwrap_or_default();
        let bytes = version.as_bytes();
        let n = if bytes.len() < cap { bytes.len() } else { 0 };
        unsafe {
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), out, n);
            *out.add(n) = 0;
        }
        (n > 0) as i32
    }

    /// The film's stamp as a trailer for its shared copy. Returns its length,
    /// or zero without a stamp or with too little room.
    ///
    /// # Safety
    /// `film` is null or a NUL-terminated string, `out` is `cap` writable bytes.
    #[no_mangle]
    pub unsafe extern "C" fn mjolnir_film_stamp_trailer(
        film: *const std::ffi::c_char,
        out: *mut u8,
        cap: usize,
    ) -> usize {
        let Some(film) = (unsafe { path(film) }) else {
            return 0;
        };
        let trailer = std::panic::catch_unwind(|| stamp::trailer(&film)).unwrap_or_default();
        if out.is_null() || trailer.len() > cap {
            return 0;
        }
        unsafe { std::ptr::copy_nonoverlapping(trailer.as_ptr(), out, trailer.len()) };
        trailer.len()
    }

    /// Returns the total BLF size, or zero for an invalid recording. The
    /// browser only asks for the first block. Play and Share need a complete
    /// stream with a valid end marker and an exact-sized destination.
    ///
    /// # Safety
    /// The caller owns a readable file handle, used exclusively for this
    /// call, and a writable buffer of capacity bytes. The file offset changes.
    #[no_mangle]
    pub unsafe extern "C" fn mjolnir_film_decode(
        handle: RawHandle,
        dest: *mut u8,
        capacity: usize,
        first_only: i32,
    ) -> usize {
        if handle.is_null()
            || dest.is_null()
            || capacity == 0
            || capacity as u64 > MAX_DECOMPRESSED_REPLAY_BYTES
        {
            return 0;
        }
        std::panic::catch_unwind(|| -> Option<usize> {
            let handle = unsafe { BorrowedHandle::borrow_raw(handle) };
            let mut file = File::from(handle.try_clone_to_owned().ok()?);
            let output = unsafe { std::slice::from_raw_parts_mut(dest, capacity) };
            if first_only != 0 {
                let (prefix, total) = header(&mut file).ok()?;
                let n = prefix.len().min(capacity);
                output[..n].copy_from_slice(&prefix[..n]);
                return Some(total as usize);
            }
            let total = unpack(&mut file, &mut &mut output[..], false).ok()?;
            if total as usize != capacity {
                return None;
            }
            check_complete(&mut std::io::Cursor::new(&output[..]), output, total).ok()?;
            Some(capacity)
        })
        .ok()
        .flatten()
        .unwrap_or(0)
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use std::ffi::CString;

        #[test]
        fn a_film_under_an_accented_user_name_is_stamped() {
            let dir = std::env::temp_dir().join(format!("mjolnir-ansi-{}", std::process::id()));
            std::fs::create_dir_all(&dir).unwrap();
            let mut film = dir.to_str().unwrap().as_bytes().to_vec();
            film.extend(b"\\Jos\xe9.filmhce"); // not UTF-8
            let film = CString::new(film).unwrap();
            let line = c"BGL\tslayer\tbots=0\n";
            let mut out = [0u8; 2200];
            unsafe {
                assert_eq!(
                    mjolnir_film_stamp_trailer(film.as_ptr(), out.as_mut_ptr(), 2200),
                    0
                );
                assert_eq!(mjolnir_film_runtime(film.as_ptr(), out.as_mut_ptr(), 40), 0);
                assert_eq!(mjolnir_film_write_stamp(film.as_ptr(), line.as_ptr()), 1);
                assert!(mjolnir_film_stamp_trailer(film.as_ptr(), out.as_mut_ptr(), 2200) > 0);
            }
            std::fs::remove_dir_all(dir).unwrap();
        }
    }
}
