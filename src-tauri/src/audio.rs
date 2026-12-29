use crate::ai::{validate_endpoint, validate_local_endpoint};
use crate::credentials::load_api_key_internal;
use crate::state::{
    AppState, AudioDeviceInfo, AudioLevels, ChannelStatus, ModelMode, SessionPhase,
    SystemAudioMode, TranscriptSegment,
};
use chrono::Utc;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{SampleFormat, StreamConfig};
use reqwest::multipart::{Form, Part};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::sync_channel;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};
use uuid::Uuid;

const CHANNEL_CAPACITY: usize = 64;
const TARGET_SAMPLE_RATE: u32 = 16_000;
const VAD_RMS_THRESHOLD: f32 = 0.015;
const SILENCE_FLUSH_MS: u64 = 900;
const MIN_CHUNK_MS: u64 = 700;
const MAX_CHUNK_MS: u64 = 12_000;

pub fn list_input_devices() -> Vec<AudioDeviceInfo> {
    let host = cpal::default_host();
    let default_name = host.default_input_device().and_then(|d| d.name().ok());
    let Ok(devices) = host.input_devices() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for dev in devices {
        let Ok(name) = dev.name() else {
            continue;
        };
        let lower = name.to_lowercase();
        let looks_like_loopback = lower.contains("blackhole")
            || lower.contains("soundflower")
            || lower.contains("loopback")
            || lower.contains("virtual")
            || lower.contains("vb-cable");
        let is_default = default_name.as_deref() == Some(name.as_str());
        out.push(AudioDeviceInfo {
            name,
            is_default,
            looks_like_loopback,
        });
    }
    out
}

pub fn stop_all_capture(inner: &mut crate::state::RuntimeInner) {
    for (_, flag) in inner.mic_stop_flags.drain() {
        flag.store(true, Ordering::SeqCst);
    }
    inner.mic_status = ChannelStatus::Unavailable;
    inner.sys_status = ChannelStatus::Unavailable;
}

pub fn start_session_capture(app: AppHandle, state: Arc<AppState>, expected_session_id: String) {
    let rt = tokio::runtime::Handle::current();
    let state_clone = state.clone();
    tauri::async_runtime::spawn(async move {
        let mic_stop = Arc::new(AtomicBool::new(false));
        let sys_stop = Arc::new(AtomicBool::new(false));
        let (mic_device, sys_mode, loopback_device) = {
            let mut guard = state_clone.inner.lock().await;
            let matches_session = guard.session_phase == SessionPhase::Active
                && guard
                    .current_session
                    .as_ref()
                    .map(|s| s.session_id.as_str())
                    == Some(expected_session_id.as_str());
            if !matches_session {
                return;
            }
            stop_all_capture(&mut guard);
            guard.mic_status = ChannelStatus::Starting;
            let sys = match guard.settings.system_audio_mode {
                SystemAudioMode::Disabled => ChannelStatus::Unavailable,
                SystemAudioMode::Loopback => ChannelStatus::Starting,
                SystemAudioMode::ScreenCaptureKit => ChannelStatus::Unavailable,
            };
            guard.sys_status = sys;
            // Register stop tokens inside the same lock acquisition as the session check.
            guard.mic_stop_flags.insert("microphone".into(), mic_stop.clone());
            if matches!(guard.settings.system_audio_mode, SystemAudioMode::Loopback) {
                guard.mic_stop_flags.insert("system_audio".into(), sys_stop.clone());
            }
            (
                guard.settings.mic_device.clone(),
                guard.settings.system_audio_mode.clone(),
                guard.settings.loopback_device.clone(),
            )
        };

        let mic_app = app.clone();
        let mic_state = state_clone.clone();
        let mic_rt = rt.clone();
        let mic_session = expected_session_id.clone();
        std::thread::spawn(move || {
            run_cpal_worker(mic_app, mic_state, mic_rt, "microphone", mic_session, mic_device, mic_stop);
        });

        if matches!(sys_mode, SystemAudioMode::Loopback) {
            let sys_app = app.clone();
            let sys_state = state_clone.clone();
            let sys_rt = rt.clone();
            let sys_session = expected_session_id.clone();
            std::thread::spawn(move || {
                run_cpal_worker(
                    sys_app,
                    sys_state,
                    sys_rt,
                    "system_audio",
                    sys_session,
                    loopback_device,
                    sys_stop,
                );
            });
        } else if matches!(sys_mode, SystemAudioMode::ScreenCaptureKit) {
            let _ = app.emit(
                "audio-notice",
                serde_json::json!({
                    "channel": "system_audio",
                    "message": "Native ScreenCaptureKit audio stream is not wired in v0.1.0 yet. Select a virtual loopback device (e.g. BlackHole) or continue in microphone-only mode."
                }),
            );
        }
    });
}

fn find_device(preferred: &Option<String>) -> Option<cpal::Device> {
    let host = cpal::default_host();
    if let Some(target) = preferred {
        if let Ok(devices) = host.input_devices() {
            for dev in devices {
                if dev.name().ok().as_deref() == Some(target.as_str()) {
                    return Some(dev);
                }
            }
        }
        return None;
    }
    host.default_input_device()
}

fn emit_channel_state(
    app: &AppHandle,
    channel: &str,
    level: f32,
    status: ChannelStatus,
    drops: u64,
    error: Option<String>,
) {
    let payload = if channel == "microphone" {
        AudioLevels {
            mic_level: level,
            mic_status: status,
            mic_drops: drops,
            mic_error: error,
            sys_level: -1.0,
            sys_status: ChannelStatus::Unavailable,
            sys_drops: 0,
            sys_error: None,
        }
    } else {
        AudioLevels {
            mic_level: -1.0,
            mic_status: ChannelStatus::Unavailable,
            mic_drops: 0,
            mic_error: None,
            sys_level: level,
            sys_status: status,
            sys_drops: drops,
            sys_error: error,
        }
    };
    let _ = app.emit("audio-levels", payload);
}

fn update_status(
    rt: &tokio::runtime::Handle,
    state: &Arc<AppState>,
    channel: &str,
    expected_session_id: &str,
    stop_flag: &Arc<AtomicBool>,
    status: ChannelStatus,
) {
    let st = state.clone();
    let ch = channel.to_string();
    let sid = expected_session_id.to_string();
    let tok = stop_flag.clone();
    rt.spawn(async move {
        let mut guard = st.inner.lock().await;
        let still_current = guard.session_phase == SessionPhase::Active
            && guard.current_session.as_ref().is_some_and(|s| s.session_id == sid)
            && guard.mic_stop_flags.get(&ch).is_some_and(|f| Arc::ptr_eq(f, &tok));
        if !still_current {
            return;
        }
        if ch == "microphone" {
            guard.mic_status = status;
        } else {
            guard.sys_status = status;
        }
    });
}

fn run_cpal_worker(
    app: AppHandle,
    state: Arc<AppState>,
    rt: tokio::runtime::Handle,
    channel: &'static str,
    expected_session_id: String,
    preferred_device: Option<String>,
    stop_flag: Arc<AtomicBool>,
) {
    let Some(device) = find_device(&preferred_device) else {
        update_status(&rt, &state, channel, &expected_session_id, &stop_flag, ChannelStatus::Disconnected);
        if !stop_flag.load(Ordering::Relaxed) {
            emit_channel_state(
                &app,
                channel,
                0.0,
                ChannelStatus::Disconnected,
                0,
                Some("Selected input device not found.".into()),
            );
        }
        return;
    };

    let supported = match device.default_input_config() {
        Ok(cfg) => cfg,
        Err(err) => {
            update_status(&rt, &state, channel, &expected_session_id, &stop_flag, ChannelStatus::Failed);
            if !stop_flag.load(Ordering::Relaxed) {
                emit_channel_state(
                    &app,
                    channel,
                    0.0,
                    ChannelStatus::Failed,
                    0,
                    Some(format!("Unable to query input config: {err}")),
                );
            }
            return;
        }
    };

    let sample_format = supported.sample_format();
    let config: StreamConfig = supported.into();
    let input_rate = config.sample_rate.0;
    let channels = config.channels as usize;
    let (tx, rx) = sync_channel::<Vec<f32>>(CHANNEL_CAPACITY);
    let drops = Arc::new(AtomicU64::new(0));
    let stream_err_flag = Arc::new(AtomicBool::new(false));

    let err_app = app.clone();
    let err_flag_cb = stream_err_flag.clone();
    let err_stop_cb = stop_flag.clone();
    let err_fn = move |err| {
        err_flag_cb.store(true, Ordering::SeqCst);
        if err_stop_cb.load(Ordering::Relaxed) {
            return;
        }
        emit_channel_state(
            &err_app,
            channel,
            0.0,
            ChannelStatus::Failed,
            0,
            Some(format!("Audio stream error: {err}")),
        );
    };

    let drops_cb = drops.clone();
    let stream_res = match sample_format {
        SampleFormat::F32 => {
            let tx_cb = tx.clone();
            device.build_input_stream(
                &config,
                move |data: &[f32], _| {
                    let mono = to_mono_f32(data, channels);
                    if tx_cb.try_send(mono).is_err() {
                        drops_cb.fetch_add(1, Ordering::Relaxed);
                    }
                },
                err_fn,
                None,
            )
        }
        SampleFormat::I16 => {
            let tx_cb = tx.clone();
            device.build_input_stream(
                &config,
                move |data: &[i16], _| {
                    let mono = data
                        .chunks(channels.max(1))
                        .map(|frame| {
                            let sum: f32 = frame.iter().map(|s| *s as f32 / i16::MAX as f32).sum();
                            sum / frame.len().max(1) as f32
                        })
                        .collect();
                    if tx_cb.try_send(mono).is_err() {
                        drops_cb.fetch_add(1, Ordering::Relaxed);
                    }
                },
                err_fn,
                None,
            )
        }
        SampleFormat::U16 => {
            let tx_cb = tx.clone();
            device.build_input_stream(
                &config,
                move |data: &[u16], _| {
                    let mono = data
                        .chunks(channels.max(1))
                        .map(|frame| {
                            let sum: f32 = frame
                                .iter()
                                .map(|s| (*s as f32 - 32768.0) / 32768.0)
                                .sum();
                            sum / frame.len().max(1) as f32
                        })
                        .collect();
                    if tx_cb.try_send(mono).is_err() {
                        drops_cb.fetch_add(1, Ordering::Relaxed);
                    }
                },
                err_fn,
                None,
            )
        }
        other => {
            update_status(&rt, &state, channel, &expected_session_id, &stop_flag, ChannelStatus::Failed);
            if !stop_flag.load(Ordering::Relaxed) {
                emit_channel_state(
                    &app,
                    channel,
                    0.0,
                    ChannelStatus::Failed,
                    0,
                    Some(format!("Unsupported sample format: {other:?}")),
                );
            }
            return;
        }
    };

    let stream = match stream_res {
        Ok(s) => s,
        Err(err) => {
            update_status(&rt, &state, channel, &expected_session_id, &stop_flag, ChannelStatus::Failed);
            if !stop_flag.load(Ordering::Relaxed) {
                emit_channel_state(
                    &app,
                    channel,
                    0.0,
                    ChannelStatus::Failed,
                    0,
                    Some(format!("Failed to open audio stream: {err}")),
                );
            }
            return;
        }
    };

    if let Err(err) = stream.play() {
        update_status(&rt, &state, channel, &expected_session_id, &stop_flag, ChannelStatus::Failed);
        if !stop_flag.load(Ordering::Relaxed) {
            emit_channel_state(
                &app,
                channel,
                0.0,
                ChannelStatus::Failed,
                0,
                Some(format!("Failed to start audio stream: {err}")),
            );
        }
        return;
    }

    update_status(&rt, &state, channel, &expected_session_id, &stop_flag, ChannelStatus::Active);
    let mut last_emit = Instant::now();
    let mut peak_rms = 0.0_f32;
    let mut last_signal_at = Instant::now();
    let mut speech_buf: Vec<f32> = Vec::new();
    let mut speech_active = false;
    let mut last_voice_at = Instant::now();
    let mut speech_started_at = Instant::now();

    while !stop_flag.load(Ordering::Relaxed) && !stream_err_flag.load(Ordering::Relaxed) {
        match rx.recv_timeout(Duration::from_millis(80)) {
            Ok(mono) => {
                let rms = compute_rms(&mono);
                if rms > peak_rms {
                    peak_rms = rms;
                }
                if rms > 0.002 {
                    last_signal_at = Instant::now();
                }
                if rms >= VAD_RMS_THRESHOLD {
                    if !speech_active {
                        speech_active = true;
                        speech_started_at = Instant::now();
                    }
                    last_voice_at = Instant::now();
                }
                if speech_active {
                    speech_buf.extend_from_slice(&mono);
                    let chunk_ms = speech_started_at.elapsed().as_millis() as u64;
                    let silence_ms = last_voice_at.elapsed().as_millis() as u64;
                    if (silence_ms >= SILENCE_FLUSH_MS && chunk_ms >= MIN_CHUNK_MS)
                        || chunk_ms >= MAX_CHUNK_MS
                    {
                        let samples = std::mem::take(&mut speech_buf);
                        speech_active = false;
                        if !samples.is_empty() && !stop_flag.load(Ordering::Relaxed) {
                            let wav = encode_wav_16k_mono(&samples, input_rate);
                            let st = state.clone();
                            let ap = app.clone();
                            let sid = expected_session_id.clone();
                            let tok = stop_flag.clone();
                            rt.spawn(async move {
                                maybe_transcribe_chunk(ap, st, channel, sid, tok, wav).await;
                            });
                        }
                    }
                }
            }
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
        }

        if last_emit.elapsed() >= Duration::from_millis(120) && !stop_flag.load(Ordering::Relaxed) {
            let status = if last_signal_at.elapsed() > Duration::from_secs(6) {
                ChannelStatus::NoSignal
            } else {
                ChannelStatus::Active
            };
            let normalized = (peak_rms * 7.5).clamp(0.0, 1.0);
            emit_channel_state(
                &app,
                channel,
                normalized,
                status,
                drops.load(Ordering::Relaxed),
                None,
            );
            peak_rms = 0.0;
            last_emit = Instant::now();
        }
    }

    drop(stream);
    let still_current = rt.block_on(async {
        let mut guard = state.inner.lock().await;
        let matches = guard
            .mic_stop_flags
            .get(channel)
            .is_some_and(|f| Arc::ptr_eq(f, &stop_flag));
        if matches {
            guard.mic_stop_flags.remove(channel);
            if channel == "microphone" {
                guard.mic_status = ChannelStatus::Unavailable;
            } else {
                guard.sys_status = ChannelStatus::Unavailable;
            }
        }
        matches
    });
    if still_current {
        emit_channel_state(
            &app,
            channel,
            0.0,
            ChannelStatus::Unavailable,
            drops.load(Ordering::Relaxed),
            None,
        );
    }
}

fn to_mono_f32(data: &[f32], channels: usize) -> Vec<f32> {
    if channels <= 1 {
        return data.to_vec();
    }
    data.chunks(channels)
        .map(|frame| frame.iter().copied().sum::<f32>() / frame.len().max(1) as f32)
        .collect()
}

fn compute_rms(samples: &[f32]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    let sum_sq: f32 = samples.iter().map(|s| s * s).sum();
    (sum_sq / samples.len() as f32).sqrt()
}

fn encode_wav_16k_mono(samples: &[f32], input_rate: u32) -> Vec<u8> {
    let ratio = input_rate.max(1) as f64 / TARGET_SAMPLE_RATE as f64;
    let out_len = ((samples.len() as f64) / ratio).max(1.0) as usize;
    let mut pcm = Vec::with_capacity(out_len);
    for i in 0..out_len {
        let pos = i as f64 * ratio;
        let idx = pos.floor() as usize;
        let frac = (pos - idx as f64) as f32;
        let a = *samples.get(idx).unwrap_or(&0.0);
        let b = *samples.get(idx + 1).unwrap_or(&a);
        let v = (a + (b - a) * frac).clamp(-1.0, 1.0);
        pcm.push((v * i16::MAX as f32) as i16);
    }

    let data_bytes = (pcm.len() * 2) as u32;
    let mut wav = Vec::with_capacity(44 + data_bytes as usize);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + data_bytes).to_le_bytes());
    wav.extend_from_slice(b"WAVE");
    wav.extend_from_slice(b"fmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes()); // PCM
    wav.extend_from_slice(&1u16.to_le_bytes()); // Mono
    wav.extend_from_slice(&TARGET_SAMPLE_RATE.to_le_bytes());
    wav.extend_from_slice(&(TARGET_SAMPLE_RATE * 2).to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_bytes.to_le_bytes());
    for s in pcm {
        wav.extend_from_slice(&s.to_le_bytes());
    }
    wav
}

async fn maybe_transcribe_chunk(
    app: AppHandle,
    state: Arc<AppState>,
    channel: &str,
    expected_session_id: String,
    stop_flag: Arc<AtomicBool>,
    wav_bytes: Vec<u8>,
) {
    if stop_flag.load(Ordering::Relaxed) {
        return;
    }
    let (mode, cloud_ok, stt_url, stt_model, stt_lang, cloud_stt_provider) = {
        let guard = state.inner.lock().await;
        let still_current = guard.session_phase == SessionPhase::Active
            && guard
                .current_session
                .as_ref()
                .is_some_and(|s| s.session_id == expected_session_id)
            && guard
                .mic_stop_flags
                .get(channel)
                .is_some_and(|f| Arc::ptr_eq(f, &stop_flag));
        if !still_current {
            return;
        }
        let (url, model) = match guard.settings.model_mode {
            ModelMode::Cloud => (
                guard.settings.cloud_stt_url.clone(),
                guard.settings.cloud_stt_model.clone(),
            ),
            _ => (guard.settings.stt_url.clone(), guard.settings.stt_model.clone()),
        };
        (
            guard.settings.model_mode.clone(),
            guard.settings.cloud_disclosure_accepted,
            url,
            model,
            guard.settings.stt_language.clone(),
            guard.settings.cloud_stt_provider.clone(),
        )
    };

    if stt_url.trim().is_empty() || model_empty(&stt_model) {
        return;
    }
    if matches!(mode, ModelMode::Cloud) && !cloud_ok {
        return;
    }

    let base_url = if matches!(mode, ModelMode::Cloud) {
        let Ok((base, _)) = validate_endpoint(&stt_url, false) else {
            return;
        };
        base
    } else {
        let Ok(base) = validate_local_endpoint(&stt_url) else {
            return;
        };
        base
    };
    let endpoint = format!("{}/audio/transcriptions", base_url.trim_end_matches('/'));

    let part = Part::bytes(wav_bytes)
        .file_name("chunk.wav")
        .mime_str("audio/wav");
    let Ok(file_part) = part else {
        return;
    };
    let mut form = Form::new()
        .part("file", file_part)
        .text("model", stt_model);
    if stt_lang != "auto" && !stt_lang.trim().is_empty() {
        form = form.text("language", stt_lang);
    }

    let mut req = state.http.post(&endpoint).multipart(form);
    if matches!(mode, ModelMode::Cloud) {
        if let Ok(Some(key)) = load_api_key_internal(cloud_stt_provider.as_str(), &base_url) {
            req = req.bearer_auth(key);
        } else {
            return;
        }
    }

    match req.timeout(Duration::from_secs(20)).send().await {
        Ok(resp) if resp.status().is_success() => {
            if let Ok(json) = resp.json::<serde_json::Value>().await {
                let text = json
                    .get("text")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .trim()
                    .to_string();
                if !text.is_empty() {
                    let seg = TranscriptSegment {
                        segment_id: Uuid::new_v4().to_string(),
                        channel: channel.into(),
                        text,
                        timestamp: Utc::now(),
                    };
                    let committed = {
                        let mut guard = state.inner.lock().await;
                        let still_same = guard.session_phase == SessionPhase::Active
                            && guard
                                .current_session
                                .as_ref()
                                .is_some_and(|s| s.session_id == expected_session_id)
                            && guard
                                .mic_stop_flags
                                .get(channel)
                                .is_some_and(|f| Arc::ptr_eq(f, &stop_flag));
                        if still_same {
                            if let Some(session) = guard.current_session.as_mut() {
                                session.segments.push(seg.clone());
                            }
                            guard.stt_warned = false;
                        }
                        still_same
                    };
                    if committed {
                        let _ = app.emit("transcript-segment", seg.clone());
                        crate::ai::maybe_auto_answer(app, state, seg, expected_session_id, stop_flag).await;
                    }
                }
            }
        }
        _ => {
            let should_warn = {
                let mut guard = state.inner.lock().await;
                let still_same = guard.session_phase == SessionPhase::Active
                    && guard
                        .current_session
                        .as_ref()
                        .is_some_and(|s| s.session_id == expected_session_id)
                    && guard
                        .mic_stop_flags
                        .get(channel)
                        .is_some_and(|f| Arc::ptr_eq(f, &stop_flag));
                if !still_same || guard.stt_warned {
                    false
                } else {
                    guard.stt_warned = true;
                    true
                }
            };
            if should_warn {
                let _ = app.emit(
                    "audio-notice",
                    serde_json::json!({
                        "channel": channel,
                        "message": "STT endpoint is unreachable; audio levels remain active without live transcription."
                    }),
                );
            }
        }
    }
}

fn model_empty(model: &str) -> bool {
    model.trim().is_empty()
}

pub fn get_default_archive_dir(app: &AppHandle) -> String {
    app.path()
        .app_data_dir()
        .map(|p| p.join("sessions").to_string_lossy().to_string())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_valid_16k_mono_wav_header() {
        let samples = vec![0.0_f32; 4800];
        let wav = encode_wav_16k_mono(&samples, 48_000);
        assert_eq!(&wav[0..4], b"RIFF");
        assert_eq!(&wav[8..12], b"WAVE");
        assert_eq!(u32::from_le_bytes(wav[24..28].try_into().unwrap()), 16_000);
        assert_eq!(wav.len(), 44 + 1600 * 2);
    }
}
