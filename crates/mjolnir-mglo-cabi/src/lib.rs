//! C ABI over [`blam_megalo::Variant::validate`] for the native map-registry
//! DLL (`native/map_registry/mjolnir_map_registry.c`), so it can check a
//! staged `.mglo` against the simulation's grammar and store bounds before the
//! file loader decodes it (docs/re/variant_network_safety.md). This is the last
//! line of defense for a `.mglo` that reached disk past the launcher's
//! install-time check — a sideloaded map, say.

/// Validate a `.mglo` byte buffer. Returns `0` when the simulation can decode
/// it safely, `1` when it is malformed or past the simulation's store bounds,
/// and `-1` for a null pointer. The caller stages the file only on `0`.
///
/// # Safety
/// `data` must point to `len` readable bytes, or be null.
#[no_mangle]
pub unsafe extern "C" fn mjolnir_mglo_validate(data: *const u8, len: usize) -> i32 {
    if data.is_null() {
        return -1;
    }
    let bytes = std::slice::from_raw_parts(data, len);
    match blam_megalo::Variant::validate(bytes) {
        Ok(()) => 0,
        Err(_) => 1,
    }
}

/// Validate a CU4 `.mglo` byte buffer and transcode it to CU5 format in `out`.
/// Returns `0` on success, `1` when malformed or larger than `out_cap`, and
/// `-1` for a null pointer.
///
/// # Safety
/// `data` must point to `len` readable bytes, `out` to `out_cap` writable
/// bytes, and `out_len` must be writable, or null to receive `-1`.
#[no_mangle]
pub unsafe extern "C" fn mjolnir_mglo_to_cu5(
    data: *const u8,
    len: usize,
    out: *mut u8,
    out_cap: usize,
    out_len: *mut usize,
) -> i32 {
    if data.is_null() || out.is_null() || out_len.is_null() {
        return -1;
    }
    let bytes = std::slice::from_raw_parts(data, len);
    match blam_megalo::variant::transcode_cu4_to_cu5(bytes) {
        Ok(cu5) => {
            if cu5.len() > out_cap {
                *out_len = 0;
                return 1;
            }
            std::ptr::copy_nonoverlapping(cu5.as_ptr(), out, cu5.len());
            *out_len = cu5.len();
            0
        }
        Err(_) => {
            *out_len = 0;
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transcode_cabi_round_trips() {
        let cu4 = blam_megalo::Variant::slayer(25).write().unwrap();
        let mut buf = [0u8; blam_megalo::variant::MAX_BYTES];
        let mut out_len = 0usize;
        let rc = unsafe { mjolnir_mglo_to_cu5(cu4.as_ptr(), cu4.len(), buf.as_mut_ptr(), buf.len(), &mut out_len) };
        assert_eq!(rc, 0);
        assert!(out_len > 0 && out_len <= buf.len());

        let mut small = [0u8; 8];
        assert_eq!(
            unsafe { mjolnir_mglo_to_cu5(cu4.as_ptr(), cu4.len(), small.as_mut_ptr(), small.len(), &mut out_len) },
            1
        );
        assert_eq!(out_len, 0);
        assert_eq!(
            unsafe { mjolnir_mglo_to_cu5(std::ptr::null(), 0, buf.as_mut_ptr(), buf.len(), &mut out_len) },
            -1
        );
    }
}
