#[cfg(not(target_os = "macos"))]
use crate::state::{PermissionReport, ProtectionStatus};
#[cfg(not(target_os = "macos"))]
use tauri::WebviewWindow;

#[cfg(target_os = "macos")]
mod macos;

#[cfg(target_os = "macos")]
pub use macos::*;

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

#[cfg(not(target_os = "macos"))]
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

#[cfg(not(target_os = "macos"))]
pub fn set_activation_policy_accessory() {}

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
