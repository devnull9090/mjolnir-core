//! Panic-safe C11 ABI shims over [`blam_sim`] so MJOLNIR's native DLLs
//! (`mjolnir_blam_console`, `mjolnir_forge`, `mjolnir_map_registry`,
//! `mjolnir_theater`) can fall back to clean-room Rust implementations if a
//! game update strips or alters functions in `HaloSimulation_tag_release.dll`.

use std::panic::{catch_unwind, AssertUnwindSafe};

use blam_sim::chud::orthonormalize_basis;
use blam_sim::haloscript::eval::{HsStepOutcome, HsValue, HsVm, NullHsHost};
use blam_sim::megalo::vm::MegaloButtonIndex;
use blam_sim::sandbox::properties::ForgeObjectProperties;
use blam_sim::theater::{inspect_saved_film_header, SavedFilmMode};

pub const MJOLNIR_SIM_CABI_VERSION: u32 = 1;

/// C-ABI mirror of [`blam_sim::theater::SavedFilmHeaderSummary`].
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MjolnirFilmHeaderSummaryC {
    pub magic_found: u8,
    /// `0=None`, `1=LocalPlayback`, `2=NetworkPlayback`, `3=Recording`, `255=Unknown`.
    pub film_mode: u8,
    pub tick_rate: u16,
    pub header_bytes: u32,
    pub total_bytes: u64,
}

fn format_hs_value(v: &HsValue) -> String {
    match v {
        HsValue::Void => "void".to_string(),
        HsValue::Bool(b) => b.to_string(),
        HsValue::Short(i) => i.to_string(),
        HsValue::Long(i) => i.to_string(),
        HsValue::Real(r) => format!("{r}"),
        HsValue::String(s) => s.clone(),
        HsValue::Handle(h) => format!("0x{h:08x}"),
    }
}

/// Returns the C-ABI version (`MJOLNIR_SIM_CABI_VERSION`).
#[no_mangle]
pub extern "C" fn mjolnir_sim_cabi_version() -> u32 {
    MJOLNIR_SIM_CABI_VERSION
}

/// Evaluate a HaloScript expression cleanly in [`HsVm`] without touching the
/// simulation DLL.
///
/// Returns:
/// - `0` on success (writes UTF-8 string without NUL into `out_buf` and byte
///   count to `out_written`)
/// - `1` on parse/eval error (writes error message if space permits)
/// - `2` if `out_buf` is too small (`out_written` receives needed length)
/// - `-1` on null pointers or invalid UTF-8
///
/// # Safety
/// `expr_utf8` must be readable for `expr_len` bytes and `out_buf` writable for
/// `out_cap` bytes (when `out_cap > 0`).
#[no_mangle]
pub unsafe extern "C" fn mjolnir_sim_hs_eval(
    expr_utf8: *const u8,
    expr_len: usize,
    out_buf: *mut u8,
    out_cap: usize,
    out_written: *mut usize,
) -> i32 {
    if expr_utf8.is_null() || (out_cap > 0 && out_buf.is_null()) {
        return -1;
    }
    let res = catch_unwind(AssertUnwindSafe(|| {
        let slice = std::slice::from_raw_parts(expr_utf8, expr_len);
        let Ok(cmd) = std::str::from_utf8(slice) else {
            return -1;
        };
        let mut vm = HsVm::default();
        let mut host = NullHsHost;
        let (code, text) = match vm.eval_command(cmd, 0, &mut host) {
            HsStepOutcome::Value(v) => (0, format_hs_value(&v)),
            HsStepOutcome::Error(err) => (1, err),
            HsStepOutcome::SleepTicks(_) | HsStepOutcome::SleepUntil { .. } => {
                (0, "yield".to_string())
            }
        };
        let bytes = text.as_bytes();
        if !out_written.is_null() {
            *out_written = bytes.len();
        }
        if bytes.len() > out_cap {
            return 2;
        }
        if !out_buf.is_null() && !bytes.is_empty() {
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), out_buf, bytes.len());
        }
        code
    }));
    res.unwrap_or(-1)
}

/// Validate a 28-byte (`0x1c` B) CU4 [`ForgeObjectProperties`] block.
///
/// Returns `0` when valid, `1` when enum/field bounds are invalid, `-1` on null.
///
/// # Safety
/// `props_28b` must point to at least 28 readable bytes.
#[no_mangle]
pub unsafe extern "C" fn mjolnir_sim_forge_validate_properties(props_28b: *const u8) -> i32 {
    if props_28b.is_null() {
        return -1;
    }
    let res = catch_unwind(AssertUnwindSafe(|| {
        let bytes = std::slice::from_raw_parts(props_28b, ForgeObjectProperties::SIZE);
        let props: ForgeObjectProperties =
            std::ptr::read_unaligned(bytes.as_ptr() as *const ForgeObjectProperties);
        let ok = props.object_type_enum().is_ok()
            && props.team_enum().is_ok()
            && props.color_typed().is_ok()
            && props.shape().is_ok();
        if ok {
            0
        } else {
            1
        }
    }));
    res.unwrap_or(-1)
}

/// Orthonormalize a `(forward[3], up[3])` basis in place using
/// [`blam_sim::chud::orthonormalize_basis`].
///
/// Returns `0` on success, `-1` on null pointers or non-finite inputs.
///
/// # Safety
/// `fwd` and `up` must each point to 3 readable/writable `f32` elements.
#[no_mangle]
pub unsafe extern "C" fn mjolnir_sim_forge_snap_basis(fwd: *mut f32, up: *mut f32) -> i32 {
    if fwd.is_null() || up.is_null() {
        return -1;
    }
    let res = catch_unwind(AssertUnwindSafe(|| {
        let f = [
            *fwd.add(0),
            *fwd.add(1),
            *fwd.add(2),
        ];
        let u = [
            *up.add(0),
            *up.add(1),
            *up.add(2),
        ];
        if !f.iter().all(|v| v.is_finite()) || !u.iter().all(|v| v.is_finite()) {
            return -1;
        }
        let (nf, _nl, nu) = orthonormalize_basis(f, u);
        for i in 0..3 {
            *fwd.add(i) = nf[i];
            *up.add(i) = nu[i];
        }
        0
    }));
    res.unwrap_or(-1)
}

/// Guard Megalo Action 101 button slot indices (`0..=13`, skipping NULL slot 10).
/// Returns `1` when safe, `0` when unsafe/out-of-bounds.
#[no_mangle]
pub extern "C" fn mjolnir_sim_megalo_action101_safe(slot: u8) -> i32 {
    if MegaloButtonIndex::from_raw(slot).is_some() {
        1
    } else {
        0
    }
}

/// Clean-room `.film` BLF header inspector over [`inspect_saved_film_header`].
/// Returns `0` on success (`magic_found == 1`), `1` if header magic not found,
/// `-1` on null pointers.
///
/// # Safety
/// `data` must be readable for `len` bytes and `out_summary` writable.
#[no_mangle]
pub unsafe extern "C" fn mjolnir_sim_film_inspect_header(
    data: *const u8,
    len: usize,
    out_summary: *mut MjolnirFilmHeaderSummaryC,
) -> i32 {
    if data.is_null() || out_summary.is_null() {
        return -1;
    }
    let res = catch_unwind(AssertUnwindSafe(|| {
        let bytes = std::slice::from_raw_parts(data, len);
        let sum = inspect_saved_film_header(bytes);
        let mode = match sum.film_mode {
            Some(SavedFilmMode::None) => 0,
            Some(SavedFilmMode::LocalPlayback) => 1,
            Some(SavedFilmMode::NetworkPlayback) => 2,
            Some(SavedFilmMode::Recording) => 3,
            None => 255,
        };
        *out_summary = MjolnirFilmHeaderSummaryC {
            magic_found: u8::from(sum.magic_found),
            film_mode: mode,
            tick_rate: sum.tick_rate,
            header_bytes: sum.header_bytes as u32,
            total_bytes: sum.total_bytes,
        };
        if sum.magic_found {
            0
        } else {
            1
        }
    }));
    res.unwrap_or(-1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_and_action101_guard_work() {
        assert_eq!(mjolnir_sim_cabi_version(), 1);
        assert_eq!(mjolnir_sim_megalo_action101_safe(0), 1);
        assert_eq!(mjolnir_sim_megalo_action101_safe(10), 0);
        assert_eq!(mjolnir_sim_megalo_action101_safe(14), 0);
    }

    #[test]
    fn hs_eval_handles_valid_error_null_and_small_buffer() {
        unsafe {
            assert_eq!(
                mjolnir_sim_hs_eval(std::ptr::null(), 0, std::ptr::null_mut(), 0, std::ptr::null_mut()),
                -1
            );
            let expr = b"(+ 1 2 3)";
            let mut out = [0u8; 64];
            let mut written = 0usize;
            let rc = mjolnir_sim_hs_eval(expr.as_ptr(), expr.len(), out.as_mut_ptr(), out.len(), &mut written);
            assert_eq!(rc, 0);
            assert_eq!(std::str::from_utf8(&out[..written]).unwrap(), "6");

            let mut tiny = [0u8; 2];
            let big = b"\"hello world\"";
            let rc2 = mjolnir_sim_hs_eval(big.as_ptr(), big.len(), tiny.as_mut_ptr(), tiny.len(), &mut written);
            assert_eq!(rc2, 2);
            assert!(written > 2);
        }
    }

    #[test]
    fn forge_props_and_basis_work() {
        let mut props = ForgeObjectProperties::new_entry_default();
        unsafe {
            assert_eq!(
                mjolnir_sim_forge_validate_properties(&props as *const _ as *const u8),
                0
            );
            props.object_type = 250;
            assert_eq!(
                mjolnir_sim_forge_validate_properties(&props as *const _ as *const u8),
                1
            );
            assert_eq!(mjolnir_sim_forge_validate_properties(std::ptr::null()), -1);

            let mut fwd = [2.0f32, 0.0, 0.0];
            let mut up = [0.0f32, 0.0, 3.0];
            assert_eq!(mjolnir_sim_forge_snap_basis(fwd.as_mut_ptr(), up.as_mut_ptr()), 0);
            assert!((fwd[0] - 1.0).abs() < 1e-5);
            assert!((up[2] - 1.0).abs() < 1e-5);
        }
    }

    #[test]
    fn film_inspect_header_detects_magic_and_rejects_junk() {
        let mut summary = MjolnirFilmHeaderSummaryC::default();
        unsafe {
            assert_eq!(
                mjolnir_sim_film_inspect_header(std::ptr::null(), 0, &mut summary),
                -1
            );
            let junk = b"not a film";
            assert_eq!(
                mjolnir_sim_film_inspect_header(junk.as_ptr(), junk.len(), &mut summary),
                1
            );
            assert_eq!(summary.magic_found, 0);

            let mut buf = vec![0u8; 0x1f9b8];
            buf[..4].copy_from_slice(b"_blf");
            let magic = b"reach saved film";
            buf[0x40..0x40 + magic.len()].copy_from_slice(magic);
            buf[0x08e8 + 0x1da] = 1; // LocalPlayback
            assert_eq!(
                mjolnir_sim_film_inspect_header(buf.as_ptr(), buf.len(), &mut summary),
                0
            );
            assert_eq!(summary.magic_found, 1);
            assert_eq!(summary.film_mode, 1);
        }
    }
}
