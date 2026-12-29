//! One ephemeral question. Only the owning webview can stop or consume a take.
use crate::{
    audio,
    imports::speech::Request,
    platform,
    state::{AppState, CancelHandle, ChannelStatus, RuntimeInner, SessionPhase},
};
use cpal::traits::StreamTrait;
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use tauri::{Emitter, State, WebviewWindow};
use uuid::Uuid;

const LIMIT: u64 = 30;
struct Take {
    id: Uuid,
    owner: String,
    speech: Request,
    shared: bool,
    recording: bool,
    deadline: Instant,
    pcm: Vec<i16>,
    cancel: Arc<CancelHandle>,
}

#[derive(Default)]
pub struct Tap {
    slot: Mutex<Option<Take>>,
    // CPAL streams must be opened and dropped on the same thread.
    reader: AtomicBool,
    // A delayed start needs a still-valid reservation from the originating window.
    pending: Mutex<std::collections::HashMap<String, Uuid>>,
}

impl Tap {
    pub fn active(&self) -> bool {
        self.slot.lock().unwrap().is_some() || self.reader.load(Ordering::Acquire)
    }

    fn reserve(&self, owner: &str, id: Uuid) {
        self.pending.lock().unwrap().insert(owner.into(), id);
    }

    fn begin(&self, take: Take) -> Result<(), String> {
        let mut slot = self.slot.lock().unwrap();
        let mut pending = self.pending.lock().unwrap();
        if pending.get(&take.owner) != Some(&take.id) {
            return Err("cancelled".into());
        }
        pending.remove(&take.owner);
        if slot.is_some() || self.reader.load(Ordering::Acquire) {
            return Err("busy".into());
        }
        self.reader.store(!take.shared, Ordering::Release);
        *slot = Some(take);
        Ok(())
    }

    // A dedicated stream cannot feed a subsequent shared take, or vice versa.
    pub fn route(&self, reader: Option<Uuid>, samples: &[f32], rate: u32) -> bool {
        let mut slot = self.slot.lock().unwrap();
        let Some(take) = slot.as_mut() else {
            return false;
        };
        if !take.recording || reader != (!take.shared).then_some(take.id) {
            return false;
        }
        let remaining = (LIMIT as usize * 16000).saturating_sub(take.pcm.len());
        // Keep diverting the shared stream after the limit until the composer
        // leaves Listening. A suspended webview must not leak a question.
        if Instant::now() < take.deadline && remaining > 0 && !samples.is_empty() {
            take.pcm
                .extend(audio::resample(samples, rate).into_iter().take(remaining));
        }
        true
    }

    pub fn discard(&self, owner: Option<&str>, id: Option<Uuid>) -> bool {
        let mut slot = self.slot.lock().unwrap();
        self.pending
            .lock()
            .unwrap()
            .retain(|w, key| owner.is_some_and(|o| w != o) || id.is_some_and(|i| *key != i));
        if slot
            .as_ref()
            .is_some_and(|t| owner.is_none_or(|w| t.owner == w) && id.is_none_or(|key| t.id == key))
        {
            slot.take().unwrap().cancel.cancel();
            return true;
        }
        false
    }

    fn finish(
        &self,
        owner: &str,
        id: Uuid,
    ) -> Result<(Vec<i16>, Request, Arc<CancelHandle>), String> {
        let mut slot = self.slot.lock().unwrap();
        let t = slot
            .as_mut()
            .filter(|t| t.owner == owner && t.id == id && t.recording)
            .ok_or("cancelled")?;
        t.recording = false;
        Ok((
            std::mem::take(&mut t.pcm),
            Request {
                endpoint: t.speech.endpoint.clone(),
                model: t.speech.model.clone(),
                separate_speakers: false,
            },
            t.cancel.clone(),
        ))
    }

    fn recording(&self, id: Uuid) -> bool {
        self.slot
            .lock()
            .unwrap()
            .as_ref()
            .is_some_and(|t| t.id == id && t.recording)
    }
}

fn share_mic(inner: &RuntimeInner) -> Result<bool, String> {
    if matches!(
        inner.session_phase,
        SessionPhase::Starting | SessionPhase::Stopping
    ) {
        return Err("busy".into());
    }
    let shared = inner.session_phase == SessionPhase::Active
        && inner.template().is_none_or(|t| t.microphone());
    if shared
        && !matches!(
            inner.mic_status,
            ChannelStatus::Active | ChannelStatus::NoSignal
        )
    {
        return Err("unavailable".into());
    }
    Ok(shared)
}

#[tauri::command]
pub fn reserve_dictation(
    window: WebviewWindow,
    state: State<'_, Arc<AppState>>,
    id: Uuid,
) -> Result<(), String> {
    if !matches!(window.label(), "main" | "overlay") || !window.is_visible().unwrap_or(false) {
        return Err("unavailable".into());
    }
    state.dictation.reserve(window.label(), id);
    Ok(())
}

#[tauri::command]
pub async fn start_dictation(
    window: WebviewWindow,
    state: State<'_, Arc<AppState>>,
    id: Uuid,
) -> Result<bool, String> {
    let owner = window.label();
    if !matches!(owner, "main" | "overlay") || !window.is_visible().unwrap_or(false) {
        return Err("unavailable".into());
    }
    if !platform::microphone_authorized() {
        return Err("permission".into());
    }
    let tap = state.dictation.clone();
    let deadline = Instant::now() + Duration::from_secs(LIMIT);
    let (shared, device) = {
        // Never queue a microphone start behind a meeting transition.
        let _transition = state.archive_lock.try_lock().map_err(|_| "busy")?;
        let inner = state.inner.try_lock().map_err(|_| "busy")?;
        let shared = share_mic(&inner)?;
        let s = &inner.settings;
        // Dictation always uses local speech, independently of the answering model.
        let speech = Request {
            endpoint: s.stt_url.clone(),
            model: s.stt_model.clone(),
            separate_speakers: false,
        };
        speech.validate(&s.stt_url)?;
        tap.begin(Take {
            id,
            owner: owner.to_owned(),
            shared,
            speech,
            recording: true,
            deadline,
            pcm: Vec::with_capacity(LIMIT as usize * 16000),
            cancel: Arc::new(CancelHandle::new()),
        })?;
        (shared, inner.live().mic_device.clone())
    };
    if !window.is_visible().unwrap_or(false) {
        tap.discard(Some(owner), Some(id));
        if !shared {
            tap.reader.store(false, Ordering::Release);
        }
        return Err("cancelled".into());
    }
    if !shared {
        let (ready, started) = tokio::sync::oneshot::channel();
        let worker = tap.clone();
        std::thread::spawn(move || {
            let sink = worker.clone();
            let opened = audio::microphone_stream(&device, move |pcm, rate| {
                sink.route(Some(id), &pcm, rate);
            });
            let mut started = false;
            if let Ok((stream, _, _, failed)) = opened {
                if worker.recording(id)
                    && Instant::now() < deadline
                    && stream.play().is_ok()
                    && ready.send(()).is_ok()
                {
                    started = true;
                    while worker.recording(id)
                        && Instant::now() < deadline
                        && !failed.load(Ordering::Acquire)
                    {
                        std::thread::sleep(Duration::from_millis(20));
                    }
                }
            }
            if !started || Instant::now() < deadline {
                let mut slot = worker.slot.lock().unwrap();
                if slot.as_ref().is_some_and(|t| t.id == id && t.recording) {
                    slot.take().unwrap().cancel.cancel();
                }
            }
            worker.reader.store(false, Ordering::Release);
        });
        if started.await.is_err() {
            tap.discard(Some(owner), Some(id));
            return Err("unavailable".into());
        }
    }
    // The webview also times out locally. A native notification wakes a
    // throttled composer. Until it acknowledges Stop, shared frames stay private.
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep_until(deadline.into()).await;
        if tap.recording(id) {
            let _ = window.emit_to(window.label(), "dictation-limit", id);
        }
    });
    Ok(shared)
}

#[tauri::command]
pub async fn stop_dictation(
    window: WebviewWindow,
    state: State<'_, Arc<AppState>>,
    id: Uuid,
) -> Result<String, String> {
    recognize(&state, window.label(), id).await
}

async fn recognize(state: &AppState, owner: &str, id: Uuid) -> Result<String, String> {
    let (pcm, speech, cancel) = state.dictation.finish(owner, id)?;
    let result = async {
        if !pcm.iter().any(|v| v.unsigned_abs() >= 300) {
            return Err("empty".into());
        }
        if state.inner.lock().await.settings.stt_model != speech.model {
            return Err("destination".into());
        }
        let turns = speech.recognize(state, &pcm, &cancel, |_| {}).await?;
        Ok(turns
            .into_iter()
            .map(|t| t.text)
            .collect::<Vec<_>>()
            .join(" "))
    }
    .await;
    if !state.dictation.discard(Some(owner), Some(id)) {
        Err("cancelled".into())
    } else {
        result
    }
}

#[tauri::command]
pub fn cancel_dictation(window: WebviewWindow, state: State<'_, Arc<AppState>>, id: Uuid) {
    state.dictation.discard(Some(window.label()), Some(id));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{ModelMode, SessionRecord, Settings};
    use std::io::{BufRead, BufReader, Read, Write};

    fn take(id: Uuid, shared: bool, s: &Settings) -> Take {
        Take {
            id,
            owner: "overlay".into(),
            speech: Request {
                endpoint: s.stt_url.clone(),
                model: s.stt_model.clone(),
                separate_speakers: false,
            },
            shared,
            recording: true,
            deadline: Instant::now() + Duration::from_secs(LIMIT),
            pcm: vec![],
            cancel: Arc::new(CancelHandle::new()),
        }
    }

    #[tokio::test]
    async fn private_pcm_is_not_a_meeting_turn_and_only_returns_to_its_owner() {
        for (active, text) in [(true, "这次改了什么？"), (false, "What changed?")] {
            let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
            let s = Settings {
                stt_url: format!("http://{}/v1", listener.local_addr().unwrap()),
                ..Settings::default()
            };
            let state = AppState::new(s.clone());
            let mut inner = state.inner.lock().await;
            if active {
                inner.session_phase = SessionPhase::Active;
                inner.current_session = Some(SessionRecord::new(ModelMode::Local));
                inner.mic_status = ChannelStatus::Active;
            }
            let shared = share_mic(&inner).unwrap();
            assert_eq!(shared, active);
            drop(inner);
            let tap = &state.dictation;
            let id = Uuid::new_v4();
            tap.reserve("overlay", id);
            tap.begin(take(id, shared, &s)).unwrap();
            assert!(tap.begin(take(Uuid::new_v4(), false, &s)).is_err());
            tap.discard(Some("main"), Some(id));
            assert!(tap.finish("main", id).is_err());
            assert!(!tap.route(Some(Uuid::new_v4()), &[0.45; 320], 16000));
            assert!(tap.route((!shared).then_some(id), &[0.2; 4800], 48000));
            let server = std::thread::spawn(move || {
                let (mut socket, _) = listener.accept().unwrap();
                socket
                    .set_read_timeout(Some(Duration::from_secs(3)))
                    .unwrap();
                let mut input = BufReader::new(&socket);
                let mut length = 0;
                let mut first = String::new();
                input.read_line(&mut first).unwrap();
                assert!(first.starts_with("POST /v1/audio/transcriptions "));
                for line in (&mut input).lines() {
                    let h = line.unwrap().to_lowercase();
                    if h.is_empty() {
                        break;
                    }
                    if let Some(len) = h.strip_prefix("content-length: ") {
                        length = len.parse().unwrap();
                    }
                    assert!(!h.starts_with("authorization:"));
                }
                let mut bytes = vec![0; length];
                input.read_exact(&mut bytes).unwrap();
                assert!(bytes.windows(4).any(|w| w == b"RIFF"));
                let body = serde_json::json!({"text":text}).to_string();
                write!(socket,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()).unwrap();
            });
            assert_eq!(recognize(&state, "overlay", id).await.unwrap(), text);
            server.join().unwrap();
            assert!(!tap.route(None, &[0.2; 128], 16000));
            let inner = state.inner.lock().await;
            assert!(
                inner
                    .current_session
                    .as_ref()
                    .is_none_or(|s| s.segments.is_empty() && s.answers.is_empty())
            );
            assert!(inner.pending_auto.is_none());
        }
    }

    #[test]
    fn queued_cancel_and_delayed_timer_cannot_leak_speech() {
        let tap = Tap::default();
        let s = Settings::default();
        let early = Uuid::new_v4();
        tap.reserve("overlay", early);
        tap.discard(Some("overlay"), Some(early));
        let newer = Uuid::new_v4();
        tap.reserve("overlay", newer);
        tap.discard(Some("overlay"), Some(newer));
        assert_eq!(tap.begin(take(early, true, &s)).unwrap_err(), "cancelled");
        let id = Uuid::new_v4();
        let mut late = take(id, true, &s);
        late.deadline = Instant::now();
        tap.reserve("overlay", id);
        tap.begin(late).unwrap();
        assert!(tap.route(None, &[0.4; 160], 16000));
        let (pcm, _, cancel) = tap.finish("overlay", id).unwrap();
        assert!(pcm.is_empty());
        assert!(!tap.route(None, &[0.4; 160], 16000));
        tap.discard(Some("overlay"), Some(id));
        assert!(cancel.is_cancelled());
        assert!(!tap.discard(Some("overlay"), Some(id)));
    }

    #[tokio::test]
    async fn silence_cancellation_and_changed_destinations_do_not_send() {
        let s = Settings::default();
        let state = AppState::new(s.clone());
        let tap = &state.dictation;
        for err in ["empty", "cancelled", "destination"] {
            let id = Uuid::new_v4();
            tap.reserve("overlay", id);
            tap.begin(take(id, true, &s)).unwrap();
            tap.route(None, &[if err == "empty" { 0.0 } else { 0.3 }; 100], 16000);
            match err {
                "cancelled" => {
                    tap.discard(Some("overlay"), Some(id));
                }
                "destination" => {
                    state.inner.lock().await.settings.stt_url = "https://example.org".into()
                }
                _ => {}
            }
            assert_eq!(recognize(&state, "overlay", id).await.unwrap_err(), err);
            assert!(!tap.active());
        }
    }
}
