#[cfg(not(windows))]
use crate::state::CancelHandle;
#[cfg(not(windows))]
use std::path::Path;

#[cfg(target_os = "macos")]
pub(crate) fn decode_audio(path: &Path, cancel: &CancelHandle) -> Result<Vec<i16>, String> {
    use std::{
        ffi::{CString, c_char, c_void},
        os::unix::ffi::OsStrExt,
    };
    struct Decoder<'a> {
        pcm: Vec<i16>,
        cancel: &'a CancelHandle,
        too_long: bool,
    }
    unsafe extern "C" {
        fn og_decode_audio(
            path: *const c_char,
            ctx: *mut c_void,
            receive: extern "C" fn(*mut c_void, *const i16, usize) -> bool,
        ) -> bool;
    }
    extern "C" fn collect(ctx: *mut c_void, data: *const i16, len: usize) -> bool {
        // The synchronous native call lends one buffer at a time until this callback returns.
        let d = unsafe { &mut *ctx.cast::<Decoder<'_>>() };
        d.too_long = d.pcm.len() + len > 16_000 * 60 * 120;
        if d.too_long || d.cancel.is_cancelled() {
            return false;
        }
        d.pcm
            .extend_from_slice(unsafe { std::slice::from_raw_parts(data, len) });
        true
    }
    let path = CString::new(path.as_os_str().as_bytes()).map_err(|_| "file")?;
    let mut d = Decoder {
        pcm: Vec::new(),
        cancel,
        too_long: false,
    };
    // The decoder borrows this stack frame and never keeps a reference after returning.
    let ok = unsafe { og_decode_audio(path.as_ptr(), (&raw mut d).cast(), collect) };
    if cancel.is_cancelled() {
        return Err("cancelled".into());
    }
    if d.too_long {
        return Err("large".into());
    }
    if !ok || d.pcm.is_empty() {
        return Err("decode".into());
    }
    Ok(d.pcm)
}

#[cfg(any(windows, test))]
#[path = "windows_import.rs"]
mod windows_import;

#[cfg(windows)]
pub(crate) use windows_import::decode_audio;

#[cfg(not(any(target_os = "macos", windows)))]
pub(crate) fn decode_audio(_: &Path, _: &CancelHandle) -> Result<Vec<i16>, String> {
    Err("unsupported".into())
}
