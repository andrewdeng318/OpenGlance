use crate::state::{PermissionReport, ProtectionStatus};
use super::CapturedFrame;
use block2::RcBlock;
use objc2::runtime::Bool;
use objc2_app_kit::{NSWindow, NSWindowCollectionBehavior, NSWindowSharingType};
use objc2_av_foundation::{AVAuthorizationStatus, AVCaptureDevice, AVMediaTypeAudio};
use std::ffi::CStr;
use std::process::Command;
use tauri::WebviewWindow;
use tokio::sync::oneshot;

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGPreflightScreenCaptureAccess() -> bool;
    fn CGRequestScreenCaptureAccess() -> bool;
    fn og_capture_frontmost_window(
        exclude_pid: u32,
        out_window_id: *mut u32,
        out_app_name: *mut std::ffi::c_char,
        app_cap: usize,
        out_window_title: *mut std::ffi::c_char,
        title_cap: usize,
        out_width: *mut u32,
        out_height: *mut u32,
        out_png: *mut *mut u8,
        out_png_len: *mut usize,
        out_err: *mut std::ffi::c_char,
        err_cap: usize,
    ) -> i32;
    fn og_free_buffer(ptr: *mut u8);
}

// CPAL binds an input stream to one HAL device even when opened from System Default.
// Compare native identities, since two inputs can have the same display name.
pub(crate) fn default_input_changed(opened: &cpal::Device) -> bool {
    use cpal::{platform::DeviceInner::CoreAudio, traits::HostTrait};
    let Some(current) = cpal::default_host().default_input_device() else { return true };
    let (CoreAudio(old), CoreAudio(new)) = (opened.as_inner(), current.as_inner());
    old != new
}

pub fn layout_overlay(window: &WebviewWindow, collapsed: bool) -> Result<(), String> {
    unsafe extern "C" {
        fn og_layout_overlay(window: *mut std::ffi::c_void, collapsed: Bool) -> Bool;
    }
    let parent = window.ns_window().map_err(|e| e.to_string())?;
    // The caller schedules all window geometry work on the AppKit main thread.
    let ok = unsafe { og_layout_overlay(parent, Bool::new(collapsed)) };
    ok.as_bool().then_some(()).ok_or_else(|| "Unable to resize the overlay.".into())
}

pub fn pointer_mode(
    window: &WebviewWindow,
    area: Option<[f64; 4]>,
    resume: impl Fn() + 'static,
) -> Result<(), String> {
    unsafe extern "C" {
        fn og_pointer_mode(
            parent: *mut std::ffi::c_void, enabled: Bool,
            right: f64, top: f64, width: f64, height: f64,
            callback: &block2::DynBlock<dyn Fn()>,
        ) -> Bool;
    }
    let parent = window.ns_window().map_err(|e| e.to_string())?;
    let [right, top, width, height] = area.unwrap_or_default();
    let callback = RcBlock::new(resume);
    // The child panel owns a copied block until the parent resumes interaction.
    let ok = unsafe {
        og_pointer_mode(parent, Bool::new(area.is_some()), right, top, width, height, &callback)
    };
    ok.as_bool().then_some(()).ok_or_else(|| "Unable to register the recovery button.".into())
}

pub fn install_quit_guard(app: tauri::AppHandle) -> Result<(), &'static str> {
    unsafe extern "C" {
        fn og_install_quit_guard(callback: &block2::DynBlock<dyn Fn() -> Bool>) -> Bool;
    }
    let callback = RcBlock::new(move || Bool::new(crate::guard_meeting_exit(&app)));
    // AppKit invokes the copied block on the main thread for the application lifetime.
    if unsafe { og_install_quit_guard(&callback) }.as_bool() {
        Ok(())
    } else {
        Err("Unable to install the macOS meeting quit guard.")
    }
}

pub fn capture_frontmost_window() -> Result<CapturedFrame, String> {
    let mut window_id: u32 = 0;
    let mut width: u32 = 0;
    let mut height: u32 = 0;
    let mut png_ptr: *mut u8 = std::ptr::null_mut();
    let mut png_len: usize = 0;
    let mut app_buf = [0 as std::ffi::c_char; 256];
    let mut title_buf = [0 as std::ffi::c_char; 512];
    let mut err_buf = [0 as std::ffi::c_char; 512];

    let rc = unsafe {
        og_capture_frontmost_window(
            std::process::id(),
            &mut window_id,
            app_buf.as_mut_ptr(),
            app_buf.len(),
            title_buf.as_mut_ptr(),
            title_buf.len(),
            &mut width,
            &mut height,
            &mut png_ptr,
            &mut png_len,
            err_buf.as_mut_ptr(),
            err_buf.len(),
        )
    };

    if rc != 0 {
        if !png_ptr.is_null() {
            unsafe { og_free_buffer(png_ptr) };
        }
        let msg = unsafe { CStr::from_ptr(err_buf.as_ptr()) }
            .to_string_lossy()
            .trim()
            .to_string();
        return Err(if msg.is_empty() {
            format!("Window capture failed (code {rc}).")
        } else {
            msg
        });
    }

    if png_ptr.is_null() || png_len == 0 {
        return Err("Window capture returned empty image data.".into());
    }

    let png_bytes = unsafe {
        let slice = std::slice::from_raw_parts(png_ptr, png_len);
        let owned = slice.to_vec();
        og_free_buffer(png_ptr);
        owned
    };

    let app_name = unsafe { CStr::from_ptr(app_buf.as_ptr()) }
        .to_string_lossy()
        .trim()
        .to_string();
    let window_title = unsafe { CStr::from_ptr(title_buf.as_ptr()) }
        .to_string_lossy()
        .trim()
        .to_string();

    Ok(CapturedFrame {
        window_id,
        app_name: if app_name.is_empty() {
            "Unknown App".into()
        } else {
            app_name
        },
        window_title: if window_title.is_empty() {
            "Untitled Window".into()
        } else {
            window_title
        },
        width,
        height,
        png_bytes,
    })
}

fn av_status_label(status: AVAuthorizationStatus) -> String {
    match status {
        AVAuthorizationStatus::Authorized => "granted",
        AVAuthorizationStatus::Denied => "denied",
        AVAuthorizationStatus::Restricted => "restricted",
        AVAuthorizationStatus::NotDetermined => "not_determined",
        _ => "unknown",
    }
    .into()
}

fn screen_recording_label(granted: bool) -> &'static str {
    if granted {
        "granted"
    } else {
        "not_granted"
    }
}

fn microphone_status() -> Option<AVAuthorizationStatus> {
    unsafe { AVMediaTypeAudio.map(|mt| AVCaptureDevice::authorizationStatusForMediaType(mt)) }
}

pub(crate) fn microphone_authorized() -> bool {
    matches!(microphone_status(), Some(AVAuthorizationStatus::Authorized))
}

pub fn check_permissions() -> PermissionReport {
    let screen_granted = unsafe { CGPreflightScreenCaptureAccess() };
    let mic_status = microphone_status().map(av_status_label).unwrap_or_else(|| "unknown".into());

    PermissionReport {
        screen_recording: screen_recording_label(screen_granted).into(),
        microphone: mic_status,
        platform_note: "Screen Recording covers snapshots. Native system audio uses separate access on macOS 14.2 and later.".into(),
    }
}

pub fn request_screen_recording() -> bool {
    unsafe { CGRequestScreenCaptureAccess() }
}

pub async fn request_microphone() -> bool {
    let (tx, rx) = oneshot::channel::<bool>();
    let started = request_microphone_inner(tx);
    if !started {
        return false;
    }
    rx.await.unwrap_or(false)
}

fn request_microphone_inner(tx: oneshot::Sender<bool>) -> bool {
    let tx_cell = std::sync::Mutex::new(Some(tx));
    let block = RcBlock::new(move |granted: Bool| {
        if let Ok(mut guard) = tx_cell.lock() {
            if let Some(sender) = guard.take() {
                let _ = sender.send(granted.as_bool());
            }
        }
    });
    unsafe {
        if let Some(mt) = AVMediaTypeAudio {
            AVCaptureDevice::requestAccessForMediaType_completionHandler(mt, &block);
            true
        } else {
            false
        }
    }
}

pub fn open_system_settings(pane: &str) -> Result<(), String> {
    let url = match pane {
        "screen_recording" => {
            "x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture"
        }
        "microphone" => "x-apple.systempreferences:com.apple.preference.security?Privacy_Microphone",
        _ => "x-apple.systempreferences:com.apple.preference.security?Privacy",
    };
    let status = Command::new("open")
        .arg(url)
        .status()
        .map_err(|err| format!("Failed to open System Settings: {err}"))?;
    if status.success() {
        Ok(())
    } else {
        Err("System Settings URL handler returned a non-zero status. Open System Settings -> Privacy & Security manually.".into())
    }
}

pub fn configure_overlay_window(
    window: &WebviewWindow,
    exclude_from_capture: bool,
) -> ProtectionStatus {
    let tauri_err = window
        .set_content_protected(exclude_from_capture)
        .err()
        .map(|err| err.to_string());

    let mut readback_none: Option<bool> = None;
    if let Ok(ns_ptr) = window.ns_window() {
        unsafe {
            let ns_window = &*(ns_ptr as *const NSWindow);
            let target_type = if exclude_from_capture {
                NSWindowSharingType::None
            } else {
                NSWindowSharingType::ReadOnly
            };
            ns_window.setSharingType(target_type);
            ns_window.setCollectionBehavior(
                NSWindowCollectionBehavior::CanJoinAllSpaces
                    | NSWindowCollectionBehavior::FullScreenAuxiliary
                    | NSWindowCollectionBehavior::IgnoresCycle,
            );
            // Note: keeping the window activatable when the user focuses the follow-up input.
            ns_window.setHidesOnDeactivate(false);
            let actual = ns_window.sharingType();
            readback_none = Some(actual == NSWindowSharingType::None);
        }
    }

    ProtectionStatus {
        requested: exclude_from_capture,
        readback_sharing_none: readback_none,
        error: tauri_err,
        caveat: "Best-effort exclusion only. On macOS 15.4+ and newer capture clients, windows may still appear in screen sharing.".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::screen_recording_label;

    #[test]
    fn maps_screen_capture_preflight_without_claiming_denied() {
        assert_eq!(screen_recording_label(true), "granted");
        assert_eq!(screen_recording_label(false), "not_granted");
    }
}

pub(crate) fn call_activity(allowed: u32) -> Option<(u32, u32)> {
    unsafe extern "C" {
        fn og_call_activity(allowed: u32, mic: *mut u32, playback: *mut u32) -> bool;
    }
    let (mut mic, mut playback) = (0, 0);
    // SAFETY: The synchronous probe writes only to the two provided integers.
    unsafe { og_call_activity(allowed, &mut mic, &mut playback) }.then_some((mic, playback))
}

pub(crate) fn call_panel(
    app: u32, zh: bool, theme: u32, live_only: bool, paused: bool, on_choice: impl Fn(bool) + 'static,
) {
    unsafe extern "C" {
        fn og_call_panel(
            app: u32, zh: bool, theme: u32, live_only: bool, paused: bool,
            callback: &block2::DynBlock<dyn Fn(Bool)>,
        );
    }
    let callback = RcBlock::new(move |accepted: Bool| on_choice(accepted.as_bool()));
    // SAFETY: AppKit copies the callback, invokes it on main and releases it on dismissal.
    unsafe { og_call_panel(app, zh, theme, live_only, paused, &callback) };
}

pub(crate) fn hide_call_panel() {
    unsafe extern "C" { fn og_hide_call_panel(); }
    // SAFETY: Called only on the AppKit main thread.
    unsafe { og_hide_call_panel() };
}
