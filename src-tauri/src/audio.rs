use crate::ai::{validate_endpoint, validate_local_endpoint};
use crate::credentials::load_api_key_internal;
use crate::state::{
    AppState, AudioDeviceInfo, AudioLevels, AutoAnswerSource, ChannelStatus, ModelMode,
    SessionPhase, SystemAudioMode, TranscriptSegment,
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
use tokio::sync::watch;
use uuid::Uuid;
use crate::state::{RuntimeInner, TranscriptionIssue};

const CHANNEL_CAPACITY: usize = 64;
const TARGET_SAMPLE_RATE: u32 = 16_000;
const VAD_RMS_THRESHOLD: f32 = 0.015;
const SILENCE_FLUSH_MS: u64 = 900;
const AUTO_TURN_GAP_MS: u64 = 550;
const MIN_CHUNK_MS: u64 = 700;
const MAX_CHUNK_MS: u64 = 12_000;
const MAX_RECENT_TURNS: usize = 256;
const RECENT_TURN_RETENTION_SECS: i64 = 60;
const ECHO_START_WINDOW_MS: i64 = 1_200;
const SHORT_ECHO_START_WINDOW_MS: i64 = 600;
const FUZZY_ECHO_MIN_CHARS: usize = 8;

#[derive(Debug, PartialEq, Eq)]
enum DedupOutcome {
    Keep,
    Suppress,
    SuppressKeepAutoAnswer,
}

#[derive(Debug, Clone)]
pub struct RecentTurn {
    session_id: String,
    channel: String,
    key: String,
    short: bool,
    start: chrono::DateTime<Utc>,
    end: chrono::DateTime<Utc>,
    auto_eligible: bool,
    paired: bool,
}

fn normalize_transcript_key(text: &str) -> (String, bool) {
    let folded = crate::platform::fold_chinese_script(text);
    let mut out = String::new();
    let mut pending_space = false;
    let mut prev_ascii = false;
    let mut char_count = 0usize;
    let mut has_non_ascii = false;
    for ch in folded.chars() {
        if ch.is_alphanumeric() {
            let is_ascii = ch.is_ascii_alphanumeric();
            if pending_space && !out.is_empty() && prev_ascii && is_ascii {
                out.push(' ');
            }
            for lower in ch.to_lowercase() {
                out.push(lower);
                char_count += 1;
                has_non_ascii |= !lower.is_ascii();
            }
            prev_ascii = is_ascii;
            pending_space = false;
        } else {
            pending_space = true;
        }
    }
    let words = out.split_whitespace().count();
    let short = if has_non_ascii {
        char_count <= 4
    } else {
        words <= 1 || char_count <= 8
    };
    (out, short)
}

fn cjk_numeral(c: char) -> bool {
    matches!(
        c,
        '零' | '〇' | '一' | '二' | '两' | '三' | '四' | '五' | '六' | '七' | '八' | '九'
            | '十' | '百' | '千' | '万' | '亿'
    )
}

fn number_mark(text: &str) -> String {
    text.chars()
        .filter(|c| c.is_ascii_digit() || cjk_numeral(*c))
        .collect()
}

fn edit_distance(left: &str, right: &str) -> usize {
    let a: Vec<char> = left.chars().collect();
    let b: Vec<char> = right.chars().collect();
    if a.is_empty() {
        return b.len();
    }
    let mut prev: Vec<usize> = (0..=a.len()).collect();
    for (j, cb) in b.iter().enumerate() {
        let mut cur = vec![j + 1];
        for (i, ca) in a.iter().enumerate() {
            let cost = usize::from(ca != cb);
            cur.push((cur[i] + 1).min(prev[i + 1] + 1).min(prev[i] + cost));
        }
        prev = cur;
    }
    prev[a.len()]
}

// shortcut: rejects a one-word meaning change once it exceeds 14% of the longer line; upgrade if real echoes fall below 0.86
fn fuzzy_cjk_echo(left: &str, right: &str) -> bool {
    if left.len() > 720 || right.len() > 720 {
        return false;
    }
    let left_len = left.chars().count();
    let right_len = right.chars().count();
    let (short_len, long_len) = if left_len <= right_len {
        (left_len, right_len)
    } else {
        (right_len, left_len)
    };
    if short_len < FUZZY_ECHO_MIN_CHARS || short_len * 100 < long_len * 88 {
        return false;
    }
    if !left.chars().any(|c| !c.is_ascii()) || !right.chars().any(|c| !c.is_ascii()) {
        return false;
    }
    if number_mark(left) != number_mark(right) {
        return false;
    }
    edit_distance(left, right) * 100 <= long_len * 14
}

fn opposite_channel(a: &str, b: &str) -> bool {
    matches!(
        (a, b),
        ("microphone", "system_audio") | ("system_audio", "microphone")
    )
}

fn auto_source_matches(source: &AutoAnswerSource, channel: &str) -> bool {
    match source {
        AutoAnswerSource::All => true,
        AutoAnswerSource::SystemAudio => channel == "system_audio",
        AutoAnswerSource::Microphone => channel == "microphone",
    }
}

fn captured_utc(captured: Instant) -> chrono::DateTime<Utc> {
    let lag = chrono::Duration::from_std(captured.elapsed()).unwrap_or_default();
    Utc::now() - lag
}

fn record_cross_source_duplicate(
    inner: &mut RuntimeInner,
    session_id: &str,
    channel: &str,
    text: &str,
    start: chrono::DateTime<Utc>,
    end: chrono::DateTime<Utc>,
) -> DedupOutcome {
    let (key, short) = normalize_transcript_key(text);
    if key.is_empty() || !matches!(channel, "microphone" | "system_audio") {
        return DedupOutcome::Keep;
    }
    let current_eligible =
        inner.automatic_answers_enabled() && auto_source_matches(&inner.live().auto_answer_source, channel);
    let latest_end = inner
        .recent_turns
        .iter()
        .filter(|entry| entry.session_id == session_id)
        .map(|entry| entry.end)
        .fold(end, std::cmp::max);
    let cutoff = latest_end - chrono::Duration::seconds(RECENT_TURN_RETENTION_SECS);
    inner
        .recent_turns
        .retain(|entry| entry.session_id == session_id && entry.end >= cutoff);

    let match_idx = inner
        .recent_turns
        .iter()
        .enumerate()
        .filter(|(_, entry)| !entry.paired && opposite_channel(&entry.channel, channel))
        .filter_map(|(idx, entry)| {
            let start_diff_ms = (entry.start - start).num_milliseconds().abs();
            let gap_ms = (start - entry.end)
                .num_milliseconds()
                .max((entry.start - end).num_milliseconds())
                .max(0);
            let pair_short = short || entry.short;
            let max_start_diff = if pair_short {
                SHORT_ECHO_START_WINDOW_MS
            } else {
                ECHO_START_WINDOW_MS
            };
            let matched = entry.key == key || (!pair_short && fuzzy_cjk_echo(&entry.key, &key));
            (matched && start_diff_ms <= max_start_diff && gap_ms == 0).then_some((start_diff_ms, idx))
        })
        .min_by_key(|(start_diff_ms, _)| *start_diff_ms)
        .map(|(_, idx)| idx);

    if let Some(idx) = match_idx {
        let entry = &mut inner.recent_turns[idx];
        entry.paired = true;
        return if !entry.auto_eligible && current_eligible {
            DedupOutcome::SuppressKeepAutoAnswer
        } else {
            DedupOutcome::Suppress
        };
    }

    while inner.recent_turns.len() >= MAX_RECENT_TURNS {
        inner.recent_turns.pop_front();
    }
    inner.recent_turns.push_back(RecentTurn {
        session_id: session_id.to_owned(),
        channel: channel.to_owned(),
        key,
        short,
        start,
        end,
        auto_eligible: current_eligible,
        paired: false,
    });
    DedupOutcome::Keep
}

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

pub const FINISH_LIMIT: Duration = Duration::from_secs(8);

fn stop_readers(inner: &mut RuntimeInner) {
    for flag in inner.mic_stop_flags.values() {
        flag.store(true, Ordering::Release);
    }
    inner.mic_status = ChannelStatus::Unavailable;
    inner.sys_status = ChannelStatus::Unavailable;
}

pub fn stop_all_capture(inner: &mut RuntimeInner) {
    stop_readers(inner);
    inner.mic_stop_flags.clear();
    inner.capture_tasks = None;
    inner.pending_captures.clear();
    inner.recent_turns.clear();
}

// Each reader and transcription holds one receiver. Pausing stops the devices
// immediately but lets already buffered speech finish under its own stop tokens.
pub fn pause_capture(inner: &mut RuntimeInner) {
    if !inner.live().save_transcripts {
        stop_all_capture(inner);
        return;
    }
    stop_readers(inner);
    let flags = std::mem::take(&mut inner.mic_stop_flags);
    inner.pending_captures.retain(|batch| batch.tasks.receiver_count() > 0);
    if let Some(tasks) = inner.capture_tasks.take().filter(|t| t.receiver_count() > 0) {
        inner.pending_captures.push(crate::state::PendingCapture { flags, tasks });
    }
}

pub fn pending_speech(inner: &RuntimeInner) -> Vec<watch::Sender<()>> {
    inner.pending_captures.iter()
        .filter(|batch| batch.tasks.receiver_count() > 0)
        .map(|batch| batch.tasks.clone())
        .collect()
}

pub fn finish_capture(inner: &mut RuntimeInner, save: bool) -> Vec<watch::Sender<()>> {
    if !save {
        stop_all_capture(inner);
        return Vec::new();
    }
    pause_capture(inner);
    pending_speech(inner)
}

pub async fn finish_pending(tasks: Vec<watch::Sender<()>>, limit: Duration) -> bool {
    // One deadline for the whole meeting, even after several quick pauses.
    tokio::time::timeout(limit, async {
        for batch in tasks {
            batch.closed().await;
        }
    }).await.is_ok()
}

fn accepts_transcript(inner: &RuntimeInner, session: &str, channel: &str, token: &Arc<AtomicBool>) -> bool {
    let same = |flag: &Arc<AtomicBool>| Arc::ptr_eq(flag, token);
    matches!(inner.session_phase, SessionPhase::Active | SessionPhase::Paused | SessionPhase::Stopping)
        && inner.current_session.as_ref().is_some_and(|s| s.session_id == session)
        && (inner.mic_stop_flags.get(channel).is_some_and(same)
            || inner.pending_captures.iter().any(|batch| {
                batch.tasks.receiver_count() > 0 && batch.flags.get(channel).is_some_and(same)
            }))
}

pub fn start_session_capture(app: AppHandle, state: Arc<AppState>, expected_session_id: String) {
    let rt = tokio::runtime::Handle::current();
    let state_clone = state.clone();
    tauri::async_runtime::spawn(async move {
        let mic_stop = Arc::new(AtomicBool::new(false));
        let sys_stop = Arc::new(AtomicBool::new(false));
        let (mic_enabled, mic_device, sys_mode, loopback_device, exclude_process, reader) = {
            // Registration and session transitions share one lock order. A delayed
            // startup cannot slip between cancellation and the paused snapshot.
            let _transition = state_clone.archive_lock.lock().await;
            let mut guard = state_clone.inner.lock().await;
            let matches_session = guard.session_phase == SessionPhase::Active
                && guard
                    .current_session
                    .as_ref()
                    .map(|s| s.session_id.as_str())
                    == Some(expected_session_id.as_str());
            // A delayed start must not replace a reader started by a faster resume.
            if !matches_session || guard.capture_tasks.is_some() || guard.device_readers.is_some() {
                return;
            }
            if guard.template().is_some_and(|t| t.manual) { return; }
            let mic_enabled = guard.template().is_none_or(|t| t.microphone());
            guard.capture_tasks = Some(watch::channel(()).0);
            // Register before spawning. Even a worker inside AudioDeviceStart must
            // release its device before pause can complete or resume can start.
            let (devices, reader) = watch::channel(());
            guard.device_readers = Some(devices);
            guard.mic_status = if mic_enabled { ChannelStatus::Starting } else { ChannelStatus::Unavailable };
            let sys = match guard.live().system_audio_mode {
                SystemAudioMode::Disabled => ChannelStatus::Unavailable,
                SystemAudioMode::Loopback | SystemAudioMode::ScreenCaptureKit => ChannelStatus::Starting,
            };
            guard.sys_status = sys;
            // Register stop tokens inside the same lock acquisition as the session check.
            if mic_enabled { guard.mic_stop_flags.insert("microphone".into(), mic_stop.clone()); }
            if !matches!(guard.live().system_audio_mode, SystemAudioMode::Disabled) {
                guard.mic_stop_flags.insert("system_audio".into(), sys_stop.clone());
            }
            (
                mic_enabled, guard.live().mic_device.clone(),
                guard.live().system_audio_mode.clone(),
                guard.live().loopback_device.clone(),
                guard.live().exclude_current_process_audio,
                reader,
            )
        };

        let echo_ref = (mic_enabled && !matches!(sys_mode, SystemAudioMode::Disabled))
            .then(|| Arc::new(std::sync::Mutex::new(crate::echo::EchoRef::default())));

        if mic_enabled {
            let mic_app = app.clone();
            let mic_state = state_clone.clone();
            let mic_rt = rt.clone();
            let mic_session = expected_session_id.clone();
            let mic_reader = reader.clone();
            let mic_echo_ref = echo_ref.clone();
            std::thread::spawn(move || {
                let _device = mic_reader;
                run_cpal_worker(mic_app, mic_state, mic_rt, "microphone", mic_session, mic_device, mic_stop, mic_echo_ref);
            });
        }

        if matches!(sys_mode, SystemAudioMode::Loopback) {
            let sys_app = app.clone();
            let sys_state = state_clone.clone();
            let sys_rt = rt.clone();
            let sys_session = expected_session_id.clone();
            std::thread::spawn(move || {
                let _device = reader;
                run_cpal_worker(
                    sys_app,
                    sys_state,
                    sys_rt,
                    "system_audio",
                    sys_session,
                    loopback_device,
                    sys_stop,
                    echo_ref,
                );
            });
        } else if matches!(sys_mode, SystemAudioMode::ScreenCaptureKit) {
            std::thread::spawn(move || {
                let _device = reader;
                let channel = "system_audio";
                #[cfg(target_os = "macos")]
                let result = follow_stream(&sys_stop, "tap_unavailable", |_| {
                    use crate::platform::system_audio::Stream;
                    let mut stream = Stream::open(exclude_process, &sys_stop)?;
                    let drops = Arc::new(AtomicU64::new(0));
                    let count = drops.clone();
                    Ok(process_pcm(app.clone(), state_clone.clone(), rt.clone(), channel,
                        expected_session_id.clone(), sys_stop.clone(), stream.rate, drops, echo_ref.clone(),
                        move |drain| stream.next(&count, drain)))
                });
                #[cfg(not(target_os = "macos"))]
                let result: Result<(), _> = { let _ = (exclude_process, echo_ref); Err("sck_failed") };
                if let Err(error) = result {
                    input_failure(&app, &state_clone, channel, &expected_session_id, &sys_stop, error);
                }
            });
        }
    });
}

// Each attempt owns its stream and releases it before the next open.
fn follow_stream(
    stop: &AtomicBool,
    unstable: &'static str,
    mut read: impl FnMut(bool) -> Result<bool, &'static str>,
) -> Result<(), &'static str> {
    let mut changes = 0;
    while !stop.load(Ordering::Acquire) {
        let since = Instant::now();
        match read(changes > 0) {
            Ok(false) => break,
            Ok(true) => {
                if since.elapsed() > Duration::from_secs(5) { changes = 0; }
            }
            Err("tap_changed") => {}
            // HAL can announce a new default before its input is ready to open.
            Err("device_disconnected" | "input_failed") if changes > 0 => {}
            Err(code) => return Err(code),
        }
        if stop.load(Ordering::Acquire) { break; }
        changes += 1;
        if changes > 3 { return Err(unstable); }
        std::thread::sleep(Duration::from_millis(100));
    }
    Ok(())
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

// These transitions run on the input worker, never on the real-time callback.
// Commit a failure before notifying the UI or allowing a save to see the change.
fn set_input_status(
    inner: &mut RuntimeInner,
    channel: &str,
    session: &str,
    token: &Arc<AtomicBool>,
    status: ChannelStatus,
) -> bool {
    if inner.session_phase != SessionPhase::Active
        || token.load(Ordering::Acquire)
        || !inner.mic_stop_flags.get(channel).is_some_and(|current| Arc::ptr_eq(current, token))
    {
        return false;
    }
    let Some(record) = inner.current_session.as_mut().filter(|s| s.session_id == session) else {
        return false;
    };
    if matches!(status, ChannelStatus::Failed | ChannelStatus::Disconnected) {
        // A stopped input can finish transcription, but cannot trigger auto-answer.
        token.store(true, Ordering::Release);
        record.transcription_issue.get_or_insert(TranscriptionIssue::Interrupted);
    }
    if channel == "microphone" {
        inner.mic_status = status;
    } else {
        inner.sys_status = status;
    }
    true
}

fn input_failure(
    app: &AppHandle, state: &AppState, channel: &str, session: &str,
    token: &Arc<AtomicBool>, code: &str,
) {
    let status = if code == "device_disconnected" {
        ChannelStatus::Disconnected
    } else {
        ChannelStatus::Failed
    };
    let applied = set_input_status(&mut state.inner.blocking_lock(), channel, session, token, status.clone());
    if applied {
        emit_channel_state(app, channel, 0.0, status, 0, Some(code.into()));
    }
}

fn run_cpal_worker(
    app: AppHandle,
    state: Arc<AppState>,
    rt: tokio::runtime::Handle,
    channel: &'static str,
    expected_session_id: String,
    preferred_device: Option<String>,
    stop_flag: Arc<AtomicBool>,
    echo_ref: Option<Arc<std::sync::Mutex<crate::echo::EchoRef>>>,
) {
    let result = follow_stream(&stop_flag, "device_disconnected", |reopening| {
        // Only the default microphone can request a CPAL reopen. Never prompt on retry.
        if reopening && !crate::platform::microphone_authorized() {
            return Err("mic_permission");
        }
        read_cpal_input(
            app.clone(), state.clone(), rt.clone(), channel, expected_session_id.clone(),
            &preferred_device, stop_flag.clone(), echo_ref.clone(),
        )
    });
    if let Err(error) = result {
        input_failure(&app, &state, channel, &expected_session_id, &stop_flag, error);
    }
}

fn mic_route_changed(
    channel: &str, preferred: Option<&str>, elapsed: Duration, failed: bool,
    changed: impl FnOnce() -> bool,
) -> bool {
    channel == "microphone" && preferred.is_none()
        && (failed || (elapsed >= Duration::from_millis(250) && changed()))
}

pub(crate) fn microphone_stream(
    preferred_device: &Option<String>,
    tap: Arc<crate::dictation::Tap>,
    deliver: impl Fn(u64, Vec<f32>, u32) + Send + 'static,
) -> Result<(cpal::Stream, cpal::Device, u32, Arc<AtomicBool>), &'static str> {
    let device = find_device(preferred_device).ok_or("device_disconnected")?;
    let supported = device.default_input_config().map_err(|_| "input_failed")?;

    let sample_format = supported.sample_format();
    let config: StreamConfig = supported.into();
    let input_rate = config.sample_rate.0;
    let channels = config.channels as usize;
    let stream_err_flag = Arc::new(AtomicBool::new(false));

    let err_flag_cb = stream_err_flag.clone();
    let err_fn = move |_| err_flag_cb.store(true, Ordering::Release);

    let stream_res = match sample_format {
        SampleFormat::F32 => {
            device.build_input_stream(
                &config,
                move |data: &[f32], _| {
                    let epoch = tap.epoch();
                    let mono = to_mono_f32(data, channels);
                    deliver(epoch, mono, input_rate);
                },
                err_fn,
                None,
            )
        }
        SampleFormat::I16 => {
            device.build_input_stream(
                &config,
                move |data: &[i16], _| {
                    let epoch = tap.epoch();
                    let mono = data
                        .chunks(channels.max(1))
                        .map(|frame| {
                            let sum: f32 = frame.iter().map(|s| *s as f32 / i16::MAX as f32).sum();
                            sum / frame.len().max(1) as f32
                        })
                        .collect();
                    deliver(epoch, mono, input_rate);
                },
                err_fn,
                None,
            )
        }
        SampleFormat::U16 => {
            device.build_input_stream(
                &config,
                move |data: &[u16], _| {
                    let epoch = tap.epoch();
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
                    deliver(epoch, mono, input_rate);
                },
                err_fn,
                None,
            )
        }
        _ => return Err("input_format"),
    };

    let stream = stream_res.map_err(|_| "input_failed")?;
    Ok((stream, device, input_rate, stream_err_flag))
}

fn read_cpal_input(
    app: AppHandle, state: Arc<AppState>, rt: tokio::runtime::Handle, channel: &'static str,
    expected_session_id: String, preferred_device: &Option<String>, stop_flag: Arc<AtomicBool>,
    echo_ref: Option<Arc<std::sync::Mutex<crate::echo::EchoRef>>>,
) -> Result<bool, &'static str> {
    if stop_flag.load(Ordering::Acquire) { return Ok(false); }
    let (tx, rx) = sync_channel::<(Instant, Vec<f32>)>(CHANNEL_CAPACITY);
    let drops = Arc::new(AtomicU64::new(0));
    let drops_cb = drops.clone();
    let tap = state.dictation.clone();
    let stopped = stop_flag.clone();
    let (stream, device, input_rate, stream_err_flag) = microphone_stream(preferred_device, tap.clone(), move |epoch, mono, rate| {
        // Split at the device callback, before queued samples can become meeting turns.
        if channel == "microphone" && tap.route(epoch, None, &mono, rate) { return; }
        if stopped.load(Ordering::Acquire) { return; }
        if tx.try_send((Instant::now(), mono)).is_err() { drops_cb.fetch_add(1, Ordering::Relaxed); }
    })?;
    if stop_flag.load(Ordering::Acquire) { return Ok(false); }
    stream.play().map_err(|_| "input_failed")?;

    let mut last_check = Instant::now();
    let mut stream = Some(stream);
    Ok(process_pcm(app, state, rt, channel, expected_session_id, stop_flag, input_rate, drops, echo_ref, move |drain| {
        if drain {
            drop(stream.take());
            return Ok(rx.try_recv().ok());
        }
        let failed = stream_err_flag.load(Ordering::Acquire);
        // Check on the worker even when the old device has stopped producing buffers.
        if mic_route_changed(channel, preferred_device.as_deref(), last_check.elapsed(), failed, || {
            last_check = Instant::now();
            crate::platform::default_input_changed(&device)
        }) {
            return Err("input_changed");
        }
        if failed {
            return rx.try_recv().map(Some).map_err(|_| "device_disconnected");
        }
        match rx.recv_timeout(Duration::from_millis(80)) {
            Ok(mono) => Ok(Some(mono)),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => Ok(None),
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => Err("device_disconnected"),
        }
    }))
}

fn should_flush_speech(chunk_ms: u64, silence_ms: u64, local_auto: bool) -> bool {
    // Give the next speaker a fresh language decision after a natural pause.
    // Keep short replies intact and avoid extra cloud transcription requests.
    let pause = if local_auto && chunk_ms.saturating_sub(silence_ms) >= 1_500 {
        AUTO_TURN_GAP_MS
    } else {
        SILENCE_FLUSH_MS
    };
    chunk_ms >= MAX_CHUNK_MS || (chunk_ms >= MIN_CHUNK_MS && silence_ms >= pause)
}

fn signal_status(elapsed: Duration, heard_audio: bool) -> ChannelStatus {
    if elapsed > Duration::from_secs(6) {
        ChannelStatus::NoSignal
    } else if heard_audio {
        ChannelStatus::Active
    } else {
        ChannelStatus::Starting
    }
}

// True requests a fresh stream after flushing the last utterance at its original rate.
fn process_pcm(
    app: AppHandle, state: Arc<AppState>, rt: tokio::runtime::Handle, channel: &'static str,
    expected_session_id: String, stop_flag: Arc<AtomicBool>, input_rate: u32, drops: Arc<AtomicU64>,
    echo_ref: Option<Arc<std::sync::Mutex<crate::echo::EchoRef>>>,
    mut next: impl FnMut(bool) -> Result<Option<(Instant, Vec<f32>)>, &'static str>,
) -> bool {
    let mut reopen = false;
    let Some((tasks, local_auto, recording, clock)) = rt.block_on(async {
        let inner = state.inner.lock().await;
        if stop_flag.load(Ordering::Acquire)
            || !accepts_transcript(&inner, &expected_session_id, channel, &stop_flag)
        {
            return None;
        }
        let local_auto = speech_language(&inner.live().model_mode, &inner.live().stt_language)
            == Some("auto");
        Some((
            inner.capture_tasks.as_ref()?.subscribe(),
            local_auto,
            inner.playback.clone(),
            inner.recording_clock.clone(),
        ))
    }) else {
        return false;
    };
    let mut echo_canceller = crate::echo::EchoCanceller::default();
    let is_mic = channel == "microphone";
    let is_sys = channel == "system_audio";
    let mut submit = |samples: &[f32], started_at: Instant, discontinuous: bool, timestamp: chrono::DateTime<Utc>, audio_ms: Option<u64>| {
        if samples.is_empty() || tasks.has_changed().is_err() {
            return;
        }
        let wav = if is_mic && !discontinuous {
            if let Some(echo_ref) = &echo_ref {
                let far_window = echo_ref
                    .lock()
                    .unwrap()
                    .extract_window(started_at, samples.len(), input_rate);
                match echo_canceller.process(far_window.as_ref(), samples, input_rate, VAD_RMS_THRESHOLD) {
                    crate::echo::EchoResult::Suppress => return,
                    crate::echo::EchoResult::Keep(clean_16k) => pcm_wav(&crate::echo::f32_to_i16(&clean_16k)),
                    crate::echo::EchoResult::Passthrough => encode_wav_16k_mono(samples, input_rate),
                }
            } else {
                encode_wav_16k_mono(samples, input_rate)
            }
        } else {
            encode_wav_16k_mono(samples, input_rate)
        };
        let mut pending = tasks.clone();
        // Submit in capture order before async STT tasks can reorder chunks.
        let local_diarizer = {
            let guard = state.inner.blocking_lock();
            guard
                .current_session
                .as_ref()
                .filter(|s| {
                    s.session_id == expected_session_id
                        && s.live_speakers.enabled
                        && guard.live().model_mode != ModelMode::Cloud
                })
                .and_then(|s| {
                    let worker = s.live_speakers.worker.as_ref()?;
                    let rx = worker.submit(channel, wav.get(44..)?)?;
                    Some((s.live_speakers.epoch, rx))
                })
        };
        let st = state.clone();
        let ap = app.clone();
        let sid = expected_session_id.clone();
        let tok = stop_flag.clone();
        rt.spawn(async move {
            tokio::select! {
                biased;
                _ = pending.changed() => {}
                _ = maybe_transcribe_chunk(ap, st, channel, sid, tok, wav, timestamp, audio_ms, local_diarizer) => {}
            }
        });
    };
    // A new stream must report its own signal, including after a route change.
    let mut heard_audio = false;
    let mut reported = signal_status(Duration::ZERO, heard_audio);
    if !set_input_status(&mut state.inner.blocking_lock(), channel, &expected_session_id, &stop_flag, reported.clone()) {
        return false;
    }
    emit_channel_state(&app, channel, 0.0, reported.clone(), 0, None);
    let mut last_emit = Instant::now();
    let mut peak_rms = 0.0_f32;
    let mut last_signal_at = Instant::now();
    let mut speech_buf: Vec<f32> = Vec::new();
    let mut speech_active = false;
    let mut last_voice_at = Instant::now();
    let mut speech_started_at = Instant::now();
    let mut speech_buf_start = Instant::now();
    let mut speech_discontinuous = false;
    let mut last_drops = drops.load(Ordering::Relaxed);
    let mut last_frame_end: Option<Instant> = None;
    let mut timestamp = Utc::now();
    let mut audio_ms = None;

    while !stop_flag.load(Ordering::Acquire) {
        match next(false) {
            // A queued frame belongs to the previous capture, never a new STT request.
            Ok(Some((captured, mono))) if stop_flag.load(Ordering::Acquire) => {
                if is_sys && let Some(ref_buf) = &echo_ref {
                    let mut guard = ref_buf.lock().unwrap();
                    if drops.load(Ordering::Relaxed) > last_drops {
                        guard.break_continuity();
                    }
                    guard.push(captured, &mono, input_rate);
                }
                if let Some(capture) = &recording && tasks.has_changed().is_ok() {
                    capture.lock().unwrap().append(channel, clock.elapsed_at(captured), &mono, input_rate);
                }
                break;
            }
            _ if stop_flag.load(Ordering::Acquire) => break,
            Ok(Some((captured, mono))) => {
                let cur_drops = drops.load(Ordering::Relaxed);
                let dropped = cur_drops > last_drops;
                last_drops = cur_drops;
                let frame_dur = Duration::from_secs_f64(mono.len() as f64 / input_rate.max(1) as f64);
                let frame_start = captured.checked_sub(frame_dur).unwrap_or(captured);
                let frame_gap = last_frame_end.is_some_and(|prev| {
                    let gap = if frame_start >= prev {
                        frame_start.duration_since(prev)
                    } else {
                        prev.duration_since(frame_start)
                    };
                    gap > crate::echo::MAX_CONTIGUOUS_GAP
                });
                last_frame_end = Some(captured);
                if is_sys && let Some(ref_buf) = &echo_ref {
                    let mut guard = ref_buf.lock().unwrap();
                    if dropped {
                        guard.break_continuity();
                    }
                    guard.push(captured, &mono, input_rate);
                }
                let offset = recording.as_ref().and_then(|capture| {
                    capture.lock().unwrap().append(channel, clock.elapsed_at(captured), &mono, input_rate)
                });
                let rms = compute_rms(&mono);
                if rms > peak_rms {
                    peak_rms = rms;
                }
                if rms > 0.002 {
                    heard_audio = true;
                    last_signal_at = Instant::now();
                }
                if rms >= VAD_RMS_THRESHOLD {
                    if !speech_active {
                        speech_active = true;
                        speech_started_at = Instant::now();
                        speech_buf_start = frame_start;
                        speech_discontinuous = false;
                        timestamp = captured_utc(captured);
                        audio_ms = offset;
                    } else if is_mic && (dropped || frame_gap) {
                        speech_discontinuous = true;
                    }
                    last_voice_at = Instant::now();
                } else if is_mic && speech_active && (dropped || frame_gap) {
                    speech_discontinuous = true;
                }
                if speech_active {
                    speech_buf.extend_from_slice(&mono);
                }
            }
            Ok(None) => {}
            Err("tap_changed" | "input_changed") => {
                reopen = true;
                break;
            }
            Err(code) => {
                input_failure(&app, &state, channel, &expected_session_id, &stop_flag, code);
                // Release the device and flush the last utterance just as on pause.
                break;
            }
        }

        // System audio can stop delivering buffers entirely when playback goes quiet.
        if speech_active {
            let chunk_ms = speech_started_at.elapsed().as_millis() as u64;
            let silence_ms = last_voice_at.elapsed().as_millis() as u64;
            if should_flush_speech(chunk_ms, silence_ms, local_auto) {
                submit(&speech_buf, speech_buf_start, speech_discontinuous, timestamp, audio_ms);
                speech_buf.clear();
                speech_active = false;
                speech_discontinuous = false;
            }
        }

        if last_emit.elapsed() >= Duration::from_millis(120) && !stop_flag.load(Ordering::Relaxed) {
            let status = signal_status(last_signal_at.elapsed(), heard_audio);
            if status != reported {
                if !set_input_status(&mut state.inner.blocking_lock(), channel, &expected_session_id, &stop_flag, status.clone()) {
                    break;
                }
                reported = status.clone();
            }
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

    // Pause and Save keep only the bounded backlog from before the stop signal.
    // Discard closes the task channel and drops the anonymous recording.
    if stop_flag.load(Ordering::Acquire) && tasks.has_changed().is_ok()
    {
        while let Ok(Some((captured, mono))) = next(true) {
            if is_sys && let Some(ref_buf) = &echo_ref {
                let mut guard = ref_buf.lock().unwrap();
                if drops.load(Ordering::Relaxed) > last_drops {
                    guard.break_continuity();
                    last_drops = drops.load(Ordering::Relaxed);
                }
                guard.push(captured, &mono, input_rate);
            }
            if let Some(capture) = &recording {
                capture.lock().unwrap().append(channel, clock.elapsed_at(captured), &mono, input_rate);
            }
        }
    }
    // Release the input before encoding the final sentence on pause or save.
    drop(next);
    if reopen && set_input_status(&mut state.inner.blocking_lock(), channel, &expected_session_id,
        &stop_flag, ChannelStatus::Starting) {
        emit_channel_state(&app, channel, 0.0, ChannelStatus::Starting, 0, None);
    }
    if speech_active {
        submit(&speech_buf, speech_buf_start, speech_discontinuous, timestamp, audio_ms);
    }
    if reopen && is_sys && let Some(ref_buf) = &echo_ref {
        ref_buf.lock().unwrap().break_continuity();
    }
    reopen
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
    pcm_wav(&resample(samples, input_rate))
}

pub(crate) fn resample(samples: &[f32], input_rate: u32) -> Vec<i16> {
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

    pcm
}

pub(crate) fn pcm_wav(pcm: &[i16]) -> Vec<u8> {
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

fn speech_language<'a>(mode: &ModelMode, language: &'a str) -> Option<&'a str> {
    match language.trim() {
        // whisper.cpp uses its startup language when this field is absent.
        "" | "auto" if *mode == ModelMode::Cloud => None,
        "" | "auto" => Some("auto"),
        language => Some(language),
    }
}

pub(crate) fn speech_form(wav: Vec<u8>, model: &str, language: Option<&str>) -> Option<Form> {
    let file = Part::bytes(wav).file_name("chunk.wav").mime_str("audio/wav").ok()?;
    let mut form = Form::new().part("file", file).text("model", model.to_owned());
    if let Some(language) = language {
        form = form.text("language", language.to_owned());
    }
    Some(form)
}

async fn maybe_transcribe_chunk(
    app: AppHandle,
    state: Arc<AppState>,
    channel: &str,
    expected_session_id: String,
    stop_flag: Arc<AtomicBool>,
    wav_bytes: Vec<u8>,
    timestamp: chrono::DateTime<Utc>,
    audio_ms: Option<u64>,
    mut local_diarizer: Option<(u32, tokio::sync::oneshot::Receiver<Vec<u8>>)>,
) {
    let (mode, cloud_ok, stt_url, stt_model, stt_lang, cloud_stt_provider) = {
        let guard = state.inner.lock().await;
        if !accepts_transcript(&guard, &expected_session_id, channel, &stop_flag) {
            return;
        }
        let (url, model) = match guard.live().model_mode {
            ModelMode::Cloud => (
                guard.live().cloud_stt_url.clone(),
                guard.live().cloud_stt_model.clone(),
            ),
            _ => (guard.live().stt_url.clone(), guard.live().stt_model.clone()),
        };
        (
            guard.live().model_mode.clone(),
            guard.live().cloud_disclosure_accepted,
            url,
            model,
            guard.live().stt_language.clone(),
            guard.live().cloud_stt_provider.clone(),
        )
    };

    let chunk_duration_ms = wav_bytes.len().saturating_sub(44) as i64 * 1000 / (2 * TARGET_SAMPLE_RATE as i64);
    let result = async {
        if stt_url.trim().is_empty() || model_empty(&stt_model) {
            return None;
        }
        if matches!(mode, ModelMode::Cloud) && !cloud_ok {
            return None;
        }

        let base_url = if matches!(mode, ModelMode::Cloud) {
            let Ok((base, _)) = validate_endpoint(&stt_url, false) else {
                return None;
            };
            base
        } else {
            let Ok(base) = validate_local_endpoint(&stt_url) else {
                return None;
            };
            base
        };
        let endpoint = format!("{}/audio/transcriptions", base_url.trim_end_matches('/'));

        let language = speech_language(&mode, &stt_lang);
        let duration = chunk_duration_ms;
        // Never fall back to clip-local STT speaker IDs as meeting-scoped suggestions.
        let separate = false;
        // Retry unsupported options only at the original local endpoint.
        let fallback = ((separate || language == Some("auto")) && mode != ModelMode::Cloud)
            .then(|| wav_bytes.clone());
        let mut form = speech_form(wav_bytes, &stt_model, language)?;
        if separate {
            form = form.text("response_format", "diarized_json").text("chunking_strategy", "auto");
        }
        let http = state.http.for_endpoint(&base_url);
        let mut req = http.post(&endpoint).multipart(form);
        if matches!(mode, ModelMode::Cloud) {
            if let Ok(Some(key)) = load_api_key_internal(cloud_stt_provider.as_str(), &base_url) {
                req = req.bearer_auth(key);
            } else {
                return None;
            }
        }
        let deadline = Instant::now() + Duration::from_secs(20);
        let mut response = req.timeout(Duration::from_secs(20)).send().await.ok()?;
        if let Some(wav) = fallback
            && matches!(response.status().as_u16(), 400 | 422)
        {
            let error = response.text().await.ok()?.to_ascii_lowercase();
            if (!separate && !error.contains("language")) || !accepts_transcript(
                &*state.inner.lock().await, &expected_session_id, channel, &stop_flag,
            ) {
                return None;
            }
            response = http.post(&endpoint)
                .multipart(speech_form(wav, &stt_model, language.filter(|l|*l!="auto"))?)
                .timeout(deadline.checked_duration_since(Instant::now())?)
                .send().await.ok()?;
        }
        let json = response.error_for_status().ok()?.json::<serde_json::Value>().await.ok()?;
        crate::speakers::parse(&json, separate, duration)
    }.await;
    let mut pending_diarizer = None;
    let (diarizer_epoch, diarizer_frames) = if let Some((epoch, mut rx)) = local_diarizer.take() {
        match tokio::time::timeout(Duration::from_millis(800), &mut rx).await {
            Ok(Ok(frames)) => (Some(epoch), Some(frames)),
            Ok(Err(_)) => (None, None),
            // Do not stall transcription during first-chunk CoreML warm-up.
            Err(_) => {
                pending_diarizer = Some((epoch, rx));
                (None, None)
            }
        }
    } else {
        (None, None)
    };
    let mut guard = state.inner.lock().await;
    if !accepts_transcript(&guard, &expected_session_id, channel, &stop_flag) {
        return;
    }
    let Some(turns) = result else {
        if let Some(session) = &mut guard.current_session {
            session.transcription_issue.get_or_insert(TranscriptionIssue::Failed);
        }
        if guard.session_phase == SessionPhase::Active && !guard.stt_warned {
            guard.stt_warned = true;
            drop(guard);
            let _ = app.emit("audio-notice", serde_json::json!({
                "channel": channel,
                "message": "Transcription failed. Check your speech service and model."
            }));
        }
        return;
    };
    let mut start_answer = false;
    let mut ready = Vec::new();
    let mut deferred_turns: Vec<(String, i64, i64)> = Vec::new();
    let split = turns.len() > 1;
    let src_slot = crate::speakers::source_slot(channel);
    guard.stt_warned = false;
    for turn in turns {
        if turn.text.is_empty() { continue; }
        let end_ms = turn.end_offset.unwrap_or(chunk_duration_ms).max(turn.offset + 80);
        let turn_start = timestamp + chrono::Duration::milliseconds(turn.offset);
        let turn_end = timestamp + chrono::Duration::milliseconds(end_ms);
        // Suppress acoustic/loopback echoes before overlay, archive, captions, speakers, or auto-answer see them.
        let dedup = record_cross_source_duplicate(
            &mut guard,
            &expected_session_id,
            channel,
            &turn.text,
            turn_start,
            turn_end,
        );
        let mut seg = TranscriptSegment {
            segment_id: Uuid::new_v4().to_string(),
            channel: channel.into(),
            text: turn.text,
            timestamp: turn_start,
        };
        match dedup {
            DedupOutcome::Suppress => continue,
            DedupOutcome::SuppressKeepAutoAnswer => {
                start_answer |=
                    crate::ai::queue_auto_answer(&mut guard, &seg, &expected_session_id, stop_flag.clone());
                continue;
            }
            DedupOutcome::Keep => {}
        }
        if let (Some(capture), Some(start)) = (&guard.playback, audio_ms) {
            capture.lock().unwrap().mark(&seg.segment_id, start.saturating_add_signed(turn.offset));
        }
        // Do not join unfinished questions across different speaker turns.
        if split { guard.partial_turn = None; }
        start_answer |= crate::ai::queue_auto_answer(&mut guard, &seg, &expected_session_id, stop_flag.clone());
        let corrected = guard.vocabulary.correct(seg.text.clone());
        let Some(session) = guard.current_session.as_mut() else { return };
        if corrected != seg.text {
            session.original_speech.insert(seg.segment_id.clone(), std::mem::replace(&mut seg.text, corrected));
        }
        let (hint, overlap) = if let (Some(frames), Some(slot)) = (&diarizer_frames, src_slot)
            && session.live_speakers.enabled
            && diarizer_epoch == Some(session.live_speakers.epoch)
        {
            crate::speakers::apply_frame_match(session, &seg.segment_id, slot, turn.offset, end_ms, frames)
        } else {
            (None, false)
        };
        if pending_diarizer.is_some() {
            deferred_turns.push((seg.segment_id.clone(), turn.offset, end_ms));
        }
        let index = session.segments.partition_point(|s| s.timestamp <= seg.timestamp);
        session.segments.insert(index, seg.clone());
        if let Some(stream) = &guard.captions { stream.offer(&seg); }
        ready.push((seg, hint, overlap));
    }
    if split && !ready.is_empty() { guard.partial_turn = None; }
    drop(guard);
    for (seg, hint, overlap) in ready {
        let _ = app.emit("transcript-segment", serde_json::json!({
            "sessionId": expected_session_id, "segment": seg, "speakerHint": hint, "speakerOverlap": overlap,
        }));
    }
    if let (Some((epoch, rx)), Some(slot)) = (pending_diarizer, src_slot)
        && !deferred_turns.is_empty()
    {
        let app_bg = app.clone();
        let state_bg = state.clone();
        let sid_bg = expected_session_id.clone();
        tauri::async_runtime::spawn(async move {
            let Ok(Ok(frames)) = tokio::time::timeout(Duration::from_secs(20), rx).await else { return };
            let mut guard = state_bg.inner.lock().await;
            if !matches!(guard.session_phase, SessionPhase::Active | SessionPhase::Paused | SessionPhase::Stopping) {
                return;
            }
            let Some(session) = guard.current_session.as_mut().filter(|s| s.session_id == sid_bg) else { return };
            if !session.live_speakers.enabled || session.live_speakers.epoch != epoch {
                return;
            }
            let mut updated = false;
            for (seg_id, start_ms, end_ms) in deferred_turns {
                if session.segments.iter().any(|s| s.segment_id == seg_id)
                    && !session.speaker_names.contains_key(&seg_id)
                    && !session.live_speakers.manual.contains(&seg_id)
                {
                    let (h, o) = crate::speakers::apply_frame_match(session, &seg_id, slot, start_ms, end_ms, &frames);
                    updated |= h.is_some() || o;
                }
            }
            drop(guard);
            if updated {
                crate::broadcast_snapshot(&app_bg, &state_bg);
            }
        });
    }
    if start_answer {
        // An answer may take much longer than STT. Never include it in the save barrier.
        tauri::async_runtime::spawn(crate::ai::run_auto_answers(app, state));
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
    fn natural_turn_breaks_only_shorten_long_local_auto_segments() {
        assert!(!should_flush_speech(3_500, 340, true));
        assert!(!should_flush_speech(1_000, 550, true));
        assert!(should_flush_speech(3_500, 550, true));
        assert!(!should_flush_speech(3_500, 550, false));
        for auto in [false, true] {
            assert!(should_flush_speech(1_000, 900, auto));
            assert!(should_flush_speech(MAX_CHUNK_MS, 0, auto));
        }
    }

    #[test]
    fn only_default_mic_follows_switches_and_pause_stops_reopening() {
        let poll = Duration::from_millis(250);
        assert!(!mic_route_changed("microphone", Some("Chosen input"), poll, true, || true));
        assert!(!mic_route_changed("system_audio", None, poll, false, || true));
        assert!(!mic_route_changed("microphone", None, poll, false, || false));
        assert!(!mic_route_changed("microphone", None, Duration::ZERO, false, || panic!("early poll")));
        assert!(mic_route_changed("microphone", None, Duration::ZERO, true, || false));
        let stop = AtomicBool::new(false);
        let mut current = "headset";
        let mut opened = Vec::new();
        let result = follow_stream(&stop, "device_disconnected", |_| {
            let device = current;
            opened.push(device);
            current = if device == "headset" { "built-in" } else { "headset" };
            if opened.len() == 3 { stop.store(true, Ordering::Release); }
            Ok(mic_route_changed("microphone", None, poll, false, || device != current))
        });
        assert_eq!(opened, ["headset", "built-in", "headset"]);
        assert_eq!(result, Ok(()));
        follow_stream(&stop, "device_disconnected", |_| panic!("reopened after pause")).unwrap();
    }

    #[test]
    fn only_retry_transient_open_failures_during_a_switch() {
        let stop = AtomicBool::new(false);
        let run = |steps: &mut std::vec::IntoIter<_>| {
            follow_stream(&stop, "device_disconnected", |reopening| {
                let (expected, result) = steps.next().expect("unexpected retry");
                assert_eq!(reopening, expected);
                result
            })
        };
        let mut switch = vec![
            (false, Ok(true)), (true, Err("device_disconnected")),
            (true, Err("input_failed")), (true, Ok(false)),
        ].into_iter();
        assert_eq!(run(&mut switch), Ok(()));
        assert_eq!(switch.len(), 0);
        assert_eq!(run(&mut vec![(false, Err("input_failed"))].into_iter()), Err("input_failed"));
        let mut revoked = vec![(false, Ok(true)), (true, Err("mic_permission"))].into_iter();
        assert_eq!(run(&mut revoked), Err("mic_permission"));
    }

    #[test]
    fn unstable_routes_stop_and_permission_errors_are_not_retried() {
        let stop = AtomicBool::new(false);
        let mut opened = 0;
        let result = follow_stream(&stop, "tap_unavailable", |_| {
            opened += 1;
            Err("tap_changed")
        });
        assert_eq!(opened, 4);
        assert_eq!(result, Err("tap_unavailable"));
        let result = follow_stream(&stop, "tap_unavailable", |_| {
            opened += 1;
            Err("sck_permission")
        });
        assert_eq!(opened, 5);
        assert_eq!(result, Err("sck_permission"));
    }

    #[test]
    fn silent_start_never_claims_an_active_tap_and_playback_recovers() {
        assert_eq!(signal_status(Duration::ZERO, false), ChannelStatus::Starting);
        assert_eq!(signal_status(Duration::from_secs(7), false), ChannelStatus::NoSignal);
        assert_eq!(signal_status(Duration::ZERO, true), ChannelStatus::Active);
        assert_eq!(signal_status(Duration::from_secs(7), true), ChannelStatus::NoSignal);
        for rate in [44_100, 48_000] {
            let wav = encode_wav_16k_mono(&vec![0.25; rate as usize], rate);
            assert_eq!(wav.len(), 44 + 2 * 16_000);
        }
    }

    #[test]
    fn local_detection_overrides_server_defaults_without_forcing_cloud_language() {
        for mode in [ModelMode::Local, ModelMode::Hybrid, ModelMode::Cloud] {
            let auto = (mode != ModelMode::Cloud).then_some("auto");
            assert_eq!(speech_language(&mode, "auto"), auto);
            assert_eq!(speech_language(&mode, "  "), auto);
            assert_eq!(speech_language(&mode, "en"), Some("en"));
            assert_eq!(speech_language(&mode, "zh"), Some("zh"));
        }
    }

    #[tokio::test]
    async fn save_waits_for_pending_speech_and_rejects_late_or_unrelated_segments() {
        use crate::state::{SessionRecord, Settings};
        let state = Arc::new(AppState::new(Settings::default()));
        let flag = Arc::new(AtomicBool::new(false));
        let session = SessionRecord::new(ModelMode::Local);
        let sid = session.session_id.clone();
        let (tasks, reader) = watch::channel(());
        let mut inner = state.inner.lock().await;
        inner.settings.save_transcripts = true;
        inner.mic_stop_flags.insert("microphone".into(), flag.clone());
        inner.session_phase = SessionPhase::Stopping;
        inner.current_session = Some(session);
        inner.capture_tasks = Some(tasks);
        let tasks = finish_capture(&mut inner, true);
        assert!(flag.load(Ordering::Acquire));
        assert!(accepts_transcript(&inner, &sid, "microphone", &flag));
        assert!(!accepts_transcript(&inner, "other", "microphone", &flag));
        assert!(!accepts_transcript(&inner, &sid, "system_audio", &flag));
        assert!(!accepts_transcript(&inner, &sid, "microphone", &Arc::new(AtomicBool::new(false))));
        drop(inner);

        let worker = state.clone();
        let pending = reader.clone();
        drop(reader);
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(15)).await;
            let mut guard = worker.inner.lock().await;
            guard.current_session.as_mut().unwrap().segments.push(TranscriptSegment {
                segment_id: "last".into(), channel: "microphone".into(),
                text: "Final sentence".into(), timestamp: Utc::now(),
            });
            drop(pending);
        });
        assert!(finish_pending(tasks, Duration::from_secs(2)).await);
        let mut inner = state.inner.lock().await;
        assert_eq!(inner.current_session.as_ref().unwrap().segments[0].text, "Final sentence");
        stop_all_capture(&mut inner);
        assert!(!accepts_transcript(&inner, &sid, "microphone", &flag));
    }

    #[tokio::test]
    async fn timeout_discard_and_disabled_transcripts_close_the_pending_queue() {
        let (tasks, mut reader) = watch::channel(());
        assert!(!finish_pending(vec![tasks], Duration::from_millis(5)).await);
        assert!(reader.changed().await.is_err());
        let state = AppState::new(crate::state::Settings::default());
        let mut inner = state.inner.lock().await;
        for (save, enabled) in [(false, true), (true, false)] {
            let (tasks, reader) = watch::channel(());
            inner.capture_tasks = Some(tasks);
            inner.settings.save_transcripts = enabled;
            assert!(finish_capture(&mut inner, save).is_empty());
            assert!(reader.has_changed().is_err());
        }
    }

    fn open_reader(inner: &mut RuntimeInner) -> (Arc<AtomicBool>, watch::Receiver<()>) {
        let (tasks, reader) = watch::channel(());
        let token = Arc::new(AtomicBool::new(false));
        inner.mic_stop_flags.insert("system_audio".into(), token.clone());
        inner.capture_tasks = Some(tasks);
        inner.sys_status = ChannelStatus::Active;
        inner.session_phase = SessionPhase::Active;
        (token, reader)
    }

    #[tokio::test]
    async fn failure_stops_only_the_matching_input_and_preserves_its_pending_speech() {
        let state = AppState::new(crate::state::Settings::default());
        let mut inner = state.inner.lock().await;
        let session = crate::state::SessionRecord::new(ModelMode::Local);
        let id = session.session_id.clone();
        inner.current_session = Some(session);
        let (token, _reader) = open_reader(&mut inner);
        let mic = Arc::new(AtomicBool::new(false));
        inner.mic_stop_flags.insert("microphone".into(), mic.clone());
        assert!(set_input_status(&mut inner, "system_audio", &id, &token, ChannelStatus::NoSignal));
        assert!(set_input_status(&mut inner, "system_audio", &id, &token, ChannelStatus::Active));
        assert!(!set_input_status(&mut inner, "system_audio", "wrong", &token, ChannelStatus::Failed));
        assert!(!set_input_status(&mut inner, "system_audio", &id, &mic, ChannelStatus::Failed));
        assert!(inner.current_session.as_ref().unwrap().transcription_issue.is_none());
        assert!(set_input_status(&mut inner, "system_audio", &id, &token, ChannelStatus::Disconnected));
        assert!(!set_input_status(&mut inner, "system_audio", &id, &token, ChannelStatus::Active));
        assert_eq!(inner.sys_status, ChannelStatus::Disconnected);
        assert!(token.load(Ordering::Acquire));
        assert!(!mic.load(Ordering::Acquire));
        assert!(accepts_transcript(&inner, &id, "system_audio", &token));
        assert_eq!(inner.current_session.as_ref().unwrap().transcription_issue, Some(TranscriptionIssue::Interrupted));
        stop_all_capture(&mut inner);
        assert!(!accepts_transcript(&inner, &id, "system_audio", &token));
    }

    #[tokio::test]
    async fn paused_speech_survives_resume_without_authorizing_another_reader() {
        let state = AppState::new(crate::state::Settings::default());
        let mut inner = state.inner.lock().await;
        inner.settings.save_transcripts = true;
        let session = crate::state::SessionRecord::new(ModelMode::Local);
        let id = session.session_id.clone();
        inner.current_session = Some(session);
        let (first, first_job) = open_reader(&mut inner);
        pause_capture(&mut inner);
        inner.session_phase = SessionPhase::Paused;
        assert!(first.load(Ordering::Acquire));
        assert!(matches!(inner.sys_status, ChannelStatus::Unavailable));
        assert!(inner.mic_stop_flags.is_empty());
        assert!(accepts_transcript(&inner, &id, "system_audio", &first));
        assert!(!accepts_transcript(&inner, "different", "system_audio", &first));
        assert!(!accepts_transcript(&inner, &id, "microphone", &first));
        let paused_save = pending_speech(&inner);
        let (second, second_job) = open_reader(&mut inner);
        assert!(accepts_transcript(&inner, &id, "system_audio", &first));
        assert!(accepts_transcript(&inner, &id, "system_audio", &second));
        assert!(!second.load(Ordering::Acquire));
        assert!(!finish_pending(pending_speech(&inner), Duration::ZERO).await);
        assert!(first_job.has_changed().is_ok());
        drop(first_job);
        assert!(finish_pending(paused_save, Duration::from_secs(1)).await);
        assert!(!accepts_transcript(&inner, &id, "system_audio", &first));
        assert!(!second.load(Ordering::Acquire));
        pause_capture(&mut inner);
        assert_eq!(inner.pending_captures.len(), 1);
        let (third, third_job) = open_reader(&mut inner);
        inner.session_phase = SessionPhase::Stopping;
        let all = finish_capture(&mut inner, true);
        assert_eq!(all.len(), 2);
        assert!(third.load(Ordering::Acquire));
        drop(third_job);
        assert!(!finish_pending(all.clone(), Duration::ZERO).await);
        drop(second_job);
        assert!(finish_pending(all, Duration::from_secs(1)).await);
        stop_all_capture(&mut inner);
        assert!(inner.pending_captures.is_empty());
    }

    #[tokio::test]
    async fn discard_and_private_pause_cancel_every_capture() {
        let state = AppState::new(crate::state::Settings::default());
        let mut inner = state.inner.lock().await;
        for discard in [true, false] {
            inner.settings.save_transcripts = true;
            let (_, old) = open_reader(&mut inner);
            pause_capture(&mut inner);
            let (_, new) = open_reader(&mut inner);
            if discard {
                assert!(finish_capture(&mut inner, false).is_empty());
            } else {
                inner.settings.save_transcripts = false;
                pause_capture(&mut inner);
            }
            assert!(old.has_changed().is_err());
            assert!(new.has_changed().is_err());
            assert!(pending_speech(&inner).is_empty());
        }
    }

    #[test]
    fn encodes_valid_16k_mono_wav_header() {
        let samples = vec![0.0_f32; 4800];
        let wav = encode_wav_16k_mono(&samples, 48_000);
        assert_eq!(&wav[0..4], b"RIFF");
        assert_eq!(&wav[8..12], b"WAVE");
        assert_eq!(u32::from_le_bytes(wav[24..28].try_into().unwrap()), 16_000);
        assert_eq!(wav.len(), 44 + 1600 * 2);
    }

    fn at(base: chrono::DateTime<Utc>, ms: i64) -> chrono::DateTime<Utc> {
        base + chrono::Duration::milliseconds(ms)
    }

    #[test]
    fn cross_source_dedup_suppresses_echo_in_either_arrival_order() {
        let base = Utc::now();
        let state = AppState::new(crate::state::Settings::default());
        let mut inner = state.inner.blocking_lock();
        // System audio finishes before microphone echo.
        assert_eq!(record_cross_source_duplicate(
            &mut inner, "s1", "system_audio", "Hello, can you share the roadmap?", at(base, 0), at(base, 3_000)
        ), DedupOutcome::Keep);
        assert_eq!(record_cross_source_duplicate(
            &mut inner, "s1", "microphone", "hello can you share the roadmap", at(base, 250), at(base, 3_200)
        ), DedupOutcome::Suppress);
        // Microphone finishes before system audio (out-of-order STT completion, CJK text).
        assert_eq!(record_cross_source_duplicate(
            &mut inner, "s1", "microphone", "明天上午十点我们同步一下进度", at(base, 10_200), at(base, 13_400)
        ), DedupOutcome::Keep);
        assert_eq!(record_cross_source_duplicate(
            &mut inner, "s1", "system_audio", "明天上午十点，我们同步一下进度。", at(base, 10_000), at(base, 13_100)
        ), DedupOutcome::Suppress);
    }

    #[test]
    fn cross_source_dedup_suppresses_near_cjk_echoes_but_keeps_number_changes() {
        let base = Utc::now();
        let state = AppState::new(crate::state::Settings::default());
        let mut inner = state.inner.blocking_lock();
        assert_eq!(
            record_cross_source_duplicate(
                &mut inner,
                "s1",
                "system_audio",
                "明天传教士从上海到天津查看当地情况",
                at(base, 0),
                at(base, 4_000),
            ),
            DedupOutcome::Keep
        );
        assert_eq!(
            record_cross_source_duplicate(
                &mut inner,
                "s1",
                "microphone",
                "明天传教士由上海到天津查看当地情形",
                at(base, 30),
                at(base, 4_030),
            ),
            DedupOutcome::Suppress
        );
        assert_eq!(
            record_cross_source_duplicate(
                &mut inner,
                "s1",
                "system_audio",
                "预算是十万，请下周一前确认合同文本",
                at(base, 10_000),
                at(base, 14_000),
            ),
            DedupOutcome::Keep
        );
        assert_eq!(
            record_cross_source_duplicate(
                &mut inner,
                "s1",
                "microphone",
                "预算是二十万，请下周一前确认合同文本",
                at(base, 10_040),
                at(base, 14_040),
            ),
            DedupOutcome::Keep
        );
        assert_eq!(
            record_cross_source_duplicate(
                &mut inner,
                "s1",
                "microphone",
                "我们下周一开始讨论迁移方案",
                at(base, 20_000),
                at(base, 23_000),
            ),
            DedupOutcome::Keep
        );
        assert_eq!(
            record_cross_source_duplicate(
                &mut inner,
                "s1",
                "system_audio",
                "我们下周结束讨论迁移方案",
                at(base, 20_080),
                at(base, 23_080),
            ),
            DedupOutcome::Keep
        );
    }

    #[test]
    #[cfg(target_os = "macos")]
    fn cross_source_dedup_matches_traditional_and_simplified_chinese() {
        let base = Utc::now();
        let state = AppState::new(crate::state::Settings::default());
        let mut inner = state.inner.blocking_lock();
        // System audio emits Traditional Chinese while microphone echo emits Simplified Chinese.
        assert_eq!(record_cross_source_duplicate(
            &mut inner,
            "s1",
            "system_audio",
            "明天上午十點，我們同步一下進度。",
            at(base, 0),
            at(base, 3_000),
        ), DedupOutcome::Keep);
        assert_eq!(record_cross_source_duplicate(
            &mut inner,
            "s1",
            "microphone",
            "明天上午十点我们同步一下进度",
            at(base, 250),
            at(base, 3_200),
        ), DedupOutcome::Suppress);
        // Reverse direction and mixed English/Chinese text.
        assert_eq!(record_cross_source_duplicate(
            &mut inner,
            "s1",
            "microphone",
            "请问 OpenGlance 这个方案怎么设置？",
            at(base, 10_000),
            at(base, 13_000),
        ), DedupOutcome::Keep);
        assert_eq!(record_cross_source_duplicate(
            &mut inner,
            "s1",
            "system_audio",
            "請問 OpenGlance 這個方案怎麼設置？",
            at(base, 10_200),
            at(base, 13_100),
        ), DedupOutcome::Suppress);
        // Different wording across scripts stays distinct.
        assert_eq!(record_cross_source_duplicate(
            &mut inner,
            "s1",
            "system_audio",
            "預算十萬",
            at(base, 20_000),
            at(base, 22_000),
        ), DedupOutcome::Keep);
        assert_eq!(record_cross_source_duplicate(
            &mut inner,
            "s1",
            "microphone",
            "预算二十万",
            at(base, 20_100),
            at(base, 22_100),
        ), DedupOutcome::Keep);
    }

    #[test]
    fn cross_source_dedup_keeps_different_later_same_channel_and_punctuation() {
        let base = Utc::now();
        let state = AppState::new(crate::state::Settings::default());
        let mut inner = state.inner.blocking_lock();
        assert_eq!(record_cross_source_duplicate(
            &mut inner, "s1", "system_audio", "Let's deploy on Tuesday.", at(base, 0), at(base, 2_500)
        ), DedupOutcome::Keep);
        // Near-miss wording and numbers stay distinct.
        assert_eq!(record_cross_source_duplicate(
            &mut inner, "s1", "microphone", "Let's deploy on Thursday.", at(base, 100), at(base, 2_600)
        ), DedupOutcome::Keep);
        assert_eq!(record_cross_source_duplicate(
            &mut inner, "s1", "microphone", "Budget is 10 percent.", at(base, 5_000), at(base, 7_000)
        ), DedupOutcome::Keep);
        assert_eq!(record_cross_source_duplicate(
            &mut inner, "s1", "system_audio", "Budget is 20 percent.", at(base, 5_100), at(base, 7_100)
        ), DedupOutcome::Keep);
        // Same-channel repeat is never suppressed.
        assert_eq!(record_cross_source_duplicate(
            &mut inner, "s1", "system_audio", "Let's deploy on Tuesday.", at(base, 400), at(base, 2_900)
        ), DedupOutcome::Keep);
        // Same phrase spoken again after the echo window is kept.
        assert_eq!(record_cross_source_duplicate(
            &mut inner, "s1", "microphone", "Let's deploy on Tuesday.", at(base, 5_000), at(base, 7_500)
        ), DedupOutcome::Keep);
        // Punctuation-only turns never match each other.
        assert_eq!(record_cross_source_duplicate(
            &mut inner, "s1", "system_audio", "...", at(base, 8_000), at(base, 8_200)
        ), DedupOutcome::Keep);
        assert_eq!(record_cross_source_duplicate(
            &mut inner, "s1", "microphone", "。", at(base, 8_050), at(base, 8_250)
        ), DedupOutcome::Keep);
    }

    #[test]
    fn cross_source_dedup_requires_overlap_and_tight_start_for_long_turns() {
        let base = Utc::now();
        let state = AppState::new(crate::state::Settings::default());
        let mut inner = state.inner.blocking_lock();
        // Non-overlapping immediate repeat stays separate.
        assert_eq!(record_cross_source_duplicate(
            &mut inner, "s1", "system_audio", "Let's review the migration timeline.", at(base, 0), at(base, 1_000)
        ), DedupOutcome::Keep);
        assert_eq!(record_cross_source_duplicate(
            &mut inner, "s1", "microphone", "Let's review the migration timeline.", at(base, 1_100), at(base, 2_100)
        ), DedupOutcome::Keep);
        // Overlapping echo within 1.2s start difference is suppressed.
        assert_eq!(record_cross_source_duplicate(
            &mut inner, "s1", "system_audio", "Please send the updated deck tomorrow.", at(base, 10_000), at(base, 13_000)
        ), DedupOutcome::Keep);
        assert_eq!(record_cross_source_duplicate(
            &mut inner, "s1", "microphone", "Please send the updated deck tomorrow.", at(base, 11_100), at(base, 14_100)
        ), DedupOutcome::Suppress);
        // Overlapping turn starting beyond 1.2s stays separate.
        assert_eq!(record_cross_source_duplicate(
            &mut inner, "s1", "system_audio", "We should confirm the launch checklist.", at(base, 20_000), at(base, 24_000)
        ), DedupOutcome::Keep);
        assert_eq!(record_cross_source_duplicate(
            &mut inner, "s1", "microphone", "We should confirm the launch checklist.", at(base, 21_500), at(base, 25_500)
        ), DedupOutcome::Keep);
    }

    #[test]
    fn cross_source_dedup_preserves_auto_answer_for_preferred_source() {
        let base = Utc::now();
        let mut settings = crate::state::Settings::default();
        settings.auto_answer = true;
        settings.auto_answer_source = AutoAnswerSource::SystemAudio;
        let state = AppState::new(settings);
        let mut inner = state.inner.blocking_lock();
        let mic_stop = Arc::new(AtomicBool::new(false));
        let sys_stop = Arc::new(AtomicBool::new(false));
        let session = crate::state::SessionRecord::new(ModelMode::Local);
        let sid = session.session_id.clone();
        inner.session_phase = SessionPhase::Active;
        inner.current_session = Some(session);
        inner.mic_stop_flags.insert("microphone".into(), mic_stop.clone());
        inner.mic_stop_flags.insert("system_audio".into(), sys_stop.clone());

        // Microphone echo finishes first: kept on transcript, excluded from auto-answer.
        let q_text = "What is the difference between TCP and UDP?";
        let mic_outcome = record_cross_source_duplicate(
            &mut inner, &sid, "microphone", q_text, at(base, 200), at(base, 2_700)
        );
        assert_eq!(mic_outcome, DedupOutcome::Keep);
        let mic_seg = TranscriptSegment {
            segment_id: "m1".into(),
            channel: "microphone".into(),
            text: q_text.into(),
            timestamp: at(base, 200),
        };
        assert!(!crate::ai::queue_auto_answer(&mut inner, &mic_seg, &sid, mic_stop));

        // System audio arrives second: suppressed from transcript, still offered to auto-answer.
        let sys_outcome = record_cross_source_duplicate(
            &mut inner, &sid, "system_audio", q_text, at(base, 0), at(base, 2_500)
        );
        assert_eq!(sys_outcome, DedupOutcome::SuppressKeepAutoAnswer);
        let sys_seg = TranscriptSegment {
            segment_id: "sys1".into(),
            channel: "system_audio".into(),
            text: q_text.into(),
            timestamp: at(base, 0),
        };
        assert!(crate::ai::queue_auto_answer(&mut inner, &sys_seg, &sid, sys_stop));

        // Reverse order (system audio first): microphone echo does not re-queue.
        assert_eq!(record_cross_source_duplicate(
            &mut inner, &sid, "system_audio", "How does caching work?", at(base, 10_000), at(base, 12_000)
        ), DedupOutcome::Keep);
        assert_eq!(record_cross_source_duplicate(
            &mut inner, &sid, "microphone", "How does caching work?", at(base, 10_150), at(base, 12_150)
        ), DedupOutcome::Suppress);
    }

    #[test]
    fn cross_source_dedup_honors_mid_meeting_automatic_answer_override() {
        let base = Utc::now();
        let mut settings = crate::state::Settings::default();
        settings.auto_answer = false;
        settings.auto_answer_source = AutoAnswerSource::SystemAudio;
        let state = AppState::new(settings);
        let mut inner = state.inner.blocking_lock();
        let session = crate::state::SessionRecord::new(ModelMode::Local);
        let sid = session.session_id.clone();
        inner.session_phase = SessionPhase::Active;
        inner.current_session = Some(session);
        inner
            .set_meeting_automatic_answers(&sid, true, false)
            .unwrap();

        let q_text = "How should we roll out this release?";
        assert_eq!(
            record_cross_source_duplicate(&mut inner, &sid, "microphone", q_text, at(base, 100), at(base, 2_100)),
            DedupOutcome::Keep
        );
        assert_eq!(
            record_cross_source_duplicate(&mut inner, &sid, "system_audio", q_text, at(base, 0), at(base, 2_000)),
            DedupOutcome::SuppressKeepAutoAnswer
        );
    }

    #[test]
    fn captured_utc_subtracts_instant_elapsed_age() {
        let captured = Instant::now() - Duration::from_secs(2);
        let before = Utc::now();
        let ts = captured_utc(captured);
        let age_ms = (before - ts).num_milliseconds();
        assert!((1_800..=2_500).contains(&age_ms), "unexpected capture age {age_ms}ms");
    }

    #[test]
    fn cross_source_dedup_uses_tight_window_for_short_replies() {
        let base = Utc::now();
        let state = AppState::new(crate::state::Settings::default());
        let mut inner = state.inner.blocking_lock();
        // Tight acoustic echo of a short turn is suppressed.
        assert_eq!(record_cross_source_duplicate(
            &mut inner, "s1", "system_audio", "好的", at(base, 0), at(base, 1_300)
        ), DedupOutcome::Keep);
        assert_eq!(record_cross_source_duplicate(
            &mut inner, "s1", "microphone", "好的。", at(base, 200), at(base, 1_500)
        ), DedupOutcome::Suppress);
        // Human back-and-forth reply 900 ms later stays separate even with tail silence overlap.
        assert_eq!(record_cross_source_duplicate(
            &mut inner, "s1", "system_audio", "Okay", at(base, 5_000), at(base, 6_300)
        ), DedupOutcome::Keep);
        assert_eq!(record_cross_source_duplicate(
            &mut inner, "s1", "microphone", "okay", at(base, 5_900), at(base, 7_200)
        ), DedupOutcome::Keep);
        // Short two-word agreement reply stays distinct when spoken back after the window.
        assert_eq!(record_cross_source_duplicate(
            &mut inner, "s1", "system_audio", "I agree", at(base, 10_000), at(base, 11_400)
        ), DedupOutcome::Keep);
        assert_eq!(record_cross_source_duplicate(
            &mut inner, "s1", "microphone", "I agree", at(base, 10_900), at(base, 12_300)
        ), DedupOutcome::Keep);
    }

    #[test]
    fn cross_source_dedup_pairs_one_to_one_and_clears_on_stop() {
        let base = Utc::now();
        let state = AppState::new(crate::state::Settings::default());
        let mut inner = state.inner.blocking_lock();
        inner.settings.save_transcripts = true;
        // First echo pair leaves a later genuine repeat intact.
        assert_eq!(record_cross_source_duplicate(
            &mut inner, "s1", "system_audio", "Can you repeat that?", at(base, 0), at(base, 1_800)
        ), DedupOutcome::Keep);
        assert_eq!(record_cross_source_duplicate(
            &mut inner, "s1", "microphone", "Can you repeat that?", at(base, 200), at(base, 2_000)
        ), DedupOutcome::Suppress);
        assert_eq!(record_cross_source_duplicate(
            &mut inner, "s1", "microphone", "Can you repeat that?", at(base, 2_000), at(base, 3_800)
        ), DedupOutcome::Keep);
        // Pause keeps in-flight dedup state.
        let (_, _reader) = open_reader(&mut inner);
        pause_capture(&mut inner);
        assert_eq!(record_cross_source_duplicate(
            &mut inner, "s1", "system_audio", "Can you repeat that?", at(base, 2_150), at(base, 3_950)
        ), DedupOutcome::Suppress);
        // Different session never collides.
        assert_eq!(record_cross_source_duplicate(
            &mut inner, "s2", "system_audio", "Can you repeat that?", at(base, 2_150), at(base, 3_950)
        ), DedupOutcome::Keep);
        // Stop/reset clears dedup state.
        stop_all_capture(&mut inner);
        assert!(inner.recent_turns.is_empty());
        assert_eq!(record_cross_source_duplicate(
            &mut inner, "s2", "microphone", "Can you repeat that?", at(base, 2_150), at(base, 3_950)
        ), DedupOutcome::Keep);
    }
}
