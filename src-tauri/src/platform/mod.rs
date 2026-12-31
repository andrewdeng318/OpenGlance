#[cfg(not(target_os = "macos"))]
use crate::state::{PermissionReport, ProtectionStatus};
#[cfg(not(target_os = "macos"))]
use tauri::WebviewWindow;

#[cfg(target_os = "macos")]
mod macos;

#[cfg(unix)]
pub(crate) mod agent;
#[cfg(windows)]
#[path = "windows_agent.rs"]
pub(crate) mod agent;
#[cfg(not(any(unix, windows)))]
pub(crate) mod agent {
    pub(crate) struct Endpoint;
    pub(crate) fn serve(_: impl Fn(bool) -> Option<String> + Send + 'static) -> std::io::Result<(Endpoint, String)> {
        Err(std::io::ErrorKind::Unsupported.into())
    }
    pub(crate) fn read(_: &str, _: bool) -> Option<String> { None }
}

pub(crate) mod calendar;
pub(crate) mod endpoints;
mod import;
pub(crate) use import::decode_audio;

#[cfg(windows)]
mod windows_note;

#[cfg(any(windows, target_os = "macos"))]
pub(crate) fn read_note(path: &std::path::Path, limit: usize) -> Result<String, String> {
    use std::io::Read;

    #[cfg(windows)]
    let file = windows_note::open(path).map_err(|_| "note")?;
    #[cfg(target_os = "macos")]
    let file = {
        use std::{fs::OpenOptions, os::unix::fs::OpenOptionsExt};
        // Darwin fcntl.h. Reject symlinks in every component, including on a later refresh.
        const O_NOFOLLOW_ANY: i32 = 0x20000000;
        const O_NONBLOCK: i32 = 0x00000004;
        OpenOptions::new().read(true).custom_flags(O_NOFOLLOW_ANY | O_NONBLOCK)
            .open(path).map_err(|_| "note")?
    };
    let meta = file.metadata().map_err(|_| "note")?;
    if !meta.is_file() || meta.len() > limit as u64 { return Err("note".into()); }
    let mut text = String::new();
    file.take(limit as u64 + 1).read_to_string(&mut text).map_err(|_| "note")?;
    if text.len() > limit || text.contains('\0') { return Err("note".into()); }
    Ok(text)
}

#[cfg(not(any(windows, target_os = "macos")))]
pub(crate) fn read_note(_: &std::path::Path, _: usize) -> Result<String, String> {
    Err("note".into())
}

#[cfg(target_os = "macos")]
pub(crate) mod system_audio;

#[cfg(target_os = "macos")]
pub use macos::*;

#[cfg(not(any(windows, target_os = "macos")))]
pub(crate) fn default_input_changed(_: &cpal::Device) -> bool {
    false
}

#[cfg(not(target_os = "macos"))]
pub(crate) fn microphone_authorized() -> bool {
    false
}

#[cfg(not(target_os = "macos"))]
pub fn layout_overlay(window: &WebviewWindow, collapsed: bool) -> Result<(), String> {
    let height = if collapsed { 56.0 } else { 320.0 };
    window.set_min_size(Some(tauri::LogicalSize::new(340.0, height))).map_err(|e| e.to_string())?;
    let (width, height) = if collapsed { (340.0, 56.0) } else { (520.0, 440.0) };
    window.set_size(tauri::LogicalSize::new(width, height)).map_err(|e| e.to_string())
}

#[cfg(not(target_os = "macos"))]
pub fn check_permissions() -> PermissionReport {
    PermissionReport {
        screen_recording: "unknown".into(),
        microphone: "unknown".into(),
        platform_note: "Permission probing is currently implemented for macOS only.".into(),
    }
}

#[cfg(not(target_os = "macos"))]
pub fn request_screen_recording() -> bool {
    false
}

#[cfg(not(target_os = "macos"))]
pub async fn request_microphone() -> bool {
    false
}

#[cfg(windows)]
pub fn open_system_settings(pane: &str) -> Result<(), String> {
    if pane != "microphone" {
        return Err("Unsupported settings pane".into());
    }
    std::process::Command::new("explorer.exe")
        .arg("ms-settings:privacy-microphone")
        .spawn()
        .map(|_| ())
        .map_err(|_| "Open Microphone privacy settings in Windows Settings.".into())
}

#[cfg(not(any(windows, target_os = "macos")))]
pub fn open_system_settings(_pane: &str) -> Result<(), String> {
    Err("System Settings deep links are supported on macOS only.".into())
}

#[cfg(not(target_os = "macos"))]
pub fn configure_overlay_window(window: &WebviewWindow, exclude_from_capture: bool) -> ProtectionStatus {
    let err = window.set_content_protected(exclude_from_capture).err().map(|e| e.to_string());
    ProtectionStatus {
        requested: exclude_from_capture,
        readback_sharing_none: None,
        error: err,
        caveat: "Window capture exclusion is best-effort and depends on the OS and capture client.".into(),
    }
}

#[derive(Debug, Clone)]
pub struct CapturedFrame {
    pub window_id: u32,
    pub app_name: String,
    pub window_title: String,
    pub width: u32,
    pub height: u32,
    pub png_bytes: Vec<u8>,
}

#[cfg(not(target_os = "macos"))]
pub fn capture_frontmost_window() -> Result<CapturedFrame, String> {
    Err("Single-window snapshot capture is currently implemented for macOS only.".into())
}

#[cfg(target_os = "macos")]
pub(crate) fn fold_chinese_script(text: &str) -> String {
    if text.is_ascii() {
        return text.to_owned();
    }
    unsafe extern "C" {
        fn og_traditional_to_simplified(input: *const std::os::raw::c_char) -> *mut std::os::raw::c_char;
        fn og_free_c_string(ptr: *mut std::os::raw::c_char);
    }
    let Ok(input) = std::ffi::CString::new(text) else {
        return text.to_owned();
    };
    unsafe {
        let ptr = og_traditional_to_simplified(input.as_ptr());
        if ptr.is_null() {
            return text.to_owned();
        }
        let out = std::ffi::CStr::from_ptr(ptr).to_string_lossy().into_owned();
        og_free_c_string(ptr);
        out
    }
}

#[cfg(not(target_os = "macos"))]
pub(crate) fn fold_chinese_script(text: &str) -> String {
    text.to_owned()
}

pub(crate) mod speakers;
