// CPAL opens an input stream on a render endpoint to request WASAPI loopback.
// A missing or ambiguous named endpoint must never fall back to another device.
use crate::state::{AudioDeviceInfo, SystemAudioMode};
use cpal::traits::{DeviceTrait, HostTrait};

pub(crate) const WASAPI: bool = cfg!(windows);
pub(crate) const NATIVE_MODE: SystemAudioMode = if WASAPI {
    SystemAudioMode::Loopback
} else {
    SystemAudioMode::ScreenCaptureKit
};

// Only for a user-initiated note or dictation. Windows checks access when the
// input opens. Returning here neither reports a grant nor enables automatic retry.
pub(crate) fn check_interactive_microphone() -> Result<(), String> {
    if !WASAPI && !super::microphone_authorized() {
        return Err("permission".into());
    }
    Ok(())
}

fn named<T>(devices: impl Iterator<Item = (String, T)>, name: &str) -> Option<T> {
    let mut matches = devices.filter(|(label, _)| label == name);
    let (_, first) = matches.next()?;
    matches.next().is_none().then_some(first)
}

fn label(device: cpal::Device) -> Option<(String, cpal::Device)> {
    Some((device.name().ok()?, device))
}

pub(crate) fn devices() -> Vec<AudioDeviceInfo> {
    let host = cpal::default_host();
    let mut out = Vec::new();
    let mut add = |devices: cpal::InputDevices<cpal::Devices>,
                   default: Option<cpal::Device>,
                   output: bool| {
        let default = default.and_then(|d| d.name().ok());
        for (name, _) in devices.filter_map(label) {
            let lower = name.to_lowercase();
            let virtual_input = [
                "blackhole",
                "soundflower",
                "loopback",
                "virtual",
                "vb-cable",
            ]
            .iter()
            .any(|s| lower.contains(s));
            out.push(AudioDeviceInfo {
                is_default: default.as_ref() == Some(&name),
                name,
                looks_like_loopback: if WASAPI { output } else { virtual_input },
                output,
            });
        }
    };
    if let Ok(inputs) = host.input_devices() {
        add(inputs, host.default_input_device(), false);
    }
    if WASAPI {
        if let Ok(outputs) = host.output_devices() {
            add(outputs, host.default_output_device(), true);
        }
    }
    out
}

// The WASAPI device comparison uses native endpoint IDs. Display names can collide.
#[cfg(windows)]
pub(crate) fn default_changed(opened: &cpal::Device, system: bool) -> bool {
    use cpal::platform::DeviceInner::Wasapi;
    let host = cpal::default_host();
    let current = if system {
        host.default_output_device()
    } else {
        host.default_input_device()
    };
    let Some(current) = current else { return true };
    let (Wasapi(old), Wasapi(new)) = (opened.as_inner(), current.as_inner());
    old != new
}

#[cfg(not(windows))]
pub(crate) fn default_changed(opened: &cpal::Device, system: bool) -> bool {
    !system && super::default_input_changed(opened)
}

pub(crate) fn open(
    system: bool,
    preferred: Option<&str>,
) -> Result<(cpal::Device, cpal::SupportedStreamConfig), &'static str> {
    let host = cpal::default_host();
    let output = WASAPI && system;
    let device = match (output, preferred) {
        (true, None) => host.default_output_device(),
        (false, None) => host.default_input_device(),
        (true, Some(name)) => host
            .output_devices()
            .ok()
            .and_then(|d| named(d.filter_map(label), name)),
        (false, Some(name)) => host
            .input_devices()
            .ok()
            .and_then(|d| named(d.filter_map(label), name)),
    }
    .ok_or("device_disconnected")?;
    let supported = if output {
        device.default_output_config()
    } else {
        device.default_input_config()
    }
    .map_err(|_| "input_failed")?;
    Ok((device, supported))
}

#[test]
fn named_endpoints_must_be_unique_and_present() {
    let devices = [("Headphones".into(), 1), ("TV".into(), 2), ("TV".into(), 3)];
    assert_eq!(named(devices.clone().into_iter(), "Headphones"), Some(1));
    assert_eq!(named(devices.clone().into_iter(), "TV"), None);
    assert_eq!(named(devices.into_iter(), "Unavailable"), None);
}
