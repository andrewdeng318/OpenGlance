//! Microphone notes kept outside meetings. Audio stays in app data and is never mirrored.

use crate::{
    ai, audio,
    context::{self, linked},
    imports::speech::Request,
    platform,
    series,
    state::{AppState, CancelHandle, SessionPhase, Settings},
};
use chrono::{DateTime, Utc};
use cpal::traits::StreamTrait;
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File},
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use tauri::{AppHandle, Emitter, Manager, State, WebviewWindow};
use uuid::Uuid;

const RATE: usize = 16_000;
const LIMIT_MS: u64 = 10 * 60 * 1000;
const MAX_SAMPLES: usize = LIMIT_MS as usize * RATE / 1000;
const CLIP_MS: u64 = 15_000;
const LIBRARY: &str = "library.json";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    Recording,
    Paused,
    Transcribing,
    Review,
}

impl Phase {
    fn holds_mic(self) -> bool {
        matches!(self, Self::Recording | Self::Paused)
    }

    fn label(self) -> &'static str {
        match self {
            Self::Recording => "recording",
            Self::Paused => "paused",
            Self::Transcribing => "transcribing",
            Self::Review => "review",
        }
    }
}

struct Take {
    id: Uuid,
    created: DateTime<Utc>,
    pcm: Vec<i16>,
    speech: Request,
    label: String,
    phase: Phase,
    transcript: Option<String>,
    error: Option<String>,
    cancel: Arc<CancelHandle>,
    epoch: u64,
    limited: bool,
}

#[derive(Default)]
pub struct Desk {
    slot: Mutex<Option<Take>>,
    reader: AtomicBool,
    files: Mutex<()>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Destination {
    pub model: String,
    pub endpoint: String,
    pub label: String,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VoiceStatus {
    pub phase: String,
    pub id: Option<Uuid>,
    pub elapsed_ms: u64,
    pub created_at: Option<DateTime<Utc>>,
    pub destination: String,
    pub transcript: Option<String>,
    pub error: Option<String>,
    pub limited: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Note {
    id: Uuid,
    title: String,
    created_at: DateTime<Utc>,
    duration_ms: u64,
    transcript: String,
    project: Option<Uuid>,
    audio: bool,
}

#[derive(Serialize, Deserialize)]
struct Catalog {
    version: u32,
    notes: Vec<Note>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NoteHit {
    pub id: Uuid,
    pub title: String,
    pub created_at: DateTime<Utc>,
    pub duration_ms: u64,
    pub project: Option<Uuid>,
    pub audio: bool,
    pub attached: bool,
    pub excerpt: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NoteDetail {
    pub id: Uuid,
    pub title: String,
    pub created_at: DateTime<Utc>,
    pub duration_ms: u64,
    pub transcript: String,
    pub project: Option<Uuid>,
    pub audio: bool,
    pub attached: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveInput {
    pub title: String,
    pub created_at: DateTime<Utc>,
    pub duration_ms: u64,
    pub transcript: String,
    pub keep_audio: bool,
    pub project: Option<Uuid>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateInput {
    pub id: Uuid,
    pub title: String,
    pub created_at: DateTime<Utc>,
    pub duration_ms: u64,
    pub transcript: String,
    pub project: Option<Uuid>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchInput {
    #[serde(default)]
    pub query: String,
    pub project: Option<Uuid>,
}

fn destination_changed(settings: &Settings, speech: &Request) -> bool {
    settings.stt_url != speech.endpoint
        || settings.stt_model.trim() != speech.model
        || settings.stt_language != speech.language
}

fn local_speech(settings: &Settings) -> Result<(Request, Destination), String> {
    // Voice notes never read the cloud speech URL, even when meetings use it.
    let endpoint = ai::validate_local_endpoint(&settings.stt_url).map_err(|_| "destination")?;
    let model = settings.stt_model.trim();
    if model.is_empty() || model.len() > 180 || model.chars().any(char::is_control) {
        return Err("destination".into());
    }
    let speech = Request {
        endpoint: settings.stt_url.clone(),
        model: model.to_owned(),
        separate_speakers: false,
        language: settings.stt_language.clone(),
    };
    speech.validate(&settings.stt_url)?;
    Ok((
        speech,
        Destination {
            model: model.to_owned(),
            endpoint: endpoint.clone(),
            label: format!("{model} · {endpoint}"),
        },
    ))
}

fn storage_ready(settings: &Settings) -> Result<(), String> {
    if settings.save_transcripts { Ok(()) } else { Err("disabled".into()) }
}

fn capture_blocked(phase: SessionPhase, dictation: bool, held: bool) -> bool {
    held || dictation || !matches!(phase, SessionPhase::Idle | SessionPhase::Ended)
}

fn elapsed_ms(pcm: &[i16]) -> u64 {
    if pcm.is_empty() {
        0
    } else {
        (pcm.len() as u64 * 1000 / RATE as u64).max(1)
    }
}

fn clean_title(text: &str) -> Result<String, String> {
    let title = text.trim();
    if title.is_empty() || title.chars().count() > 120 || title.chars().any(char::is_control) {
        return Err("title".into());
    }
    Ok(title.to_owned())
}

fn clean_body(text: &str) -> Result<String, String> {
    let body = text.trim();
    if body.is_empty()
        || body.len() > 100_000
        || body.chars().any(|c| c.is_control() && c != '\n' && c != '\t')
    {
        return Err("transcript".into());
    }
    Ok(body.to_owned())
}

fn matches_query(note: &Note, query: &str) -> bool {
    let query = query.trim().to_lowercase();
    query.is_empty()
        || note.title.to_lowercase().contains(&query)
        || note.transcript.to_lowercase().contains(&query)
}

fn excerpt(transcript: &str) -> String {
    transcript.chars().take(80).collect()
}

fn require_main(window: &WebviewWindow) -> Result<(), String> {
    crate::require_main_window(window)?;
    if !window.is_visible().unwrap_or(false) {
        return Err("unavailable".into());
    }
    Ok(())
}

fn notes_dir(app: &AppHandle) -> Result<PathBuf, String> {
    let base = app.path().app_data_dir().map_err(|_| "storage")?;
    let dir = base.join("voice-notes");
    fs::create_dir_all(&dir).map_err(|_| "storage")?;
    Ok(dir)
}

fn audio_path(dir: &Path, id: Uuid) -> PathBuf {
    dir.join("audio").join(format!("{id}.wav"))
}

fn load_catalog(dir: &Path) -> Result<Catalog, String> {
    let path = dir.join(LIBRARY);
    match fs::symlink_metadata(&path) {
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            return Ok(Catalog { version: 1, notes: Vec::new() });
        }
        Ok(meta) if meta.is_file() && meta.len() <= 8_000_000 => {}
        _ => return Err("storage".into()),
    }
    let bytes = fs::read(&path).map_err(|_| "storage")?;
    let catalog: Catalog = serde_json::from_slice(&bytes).map_err(|_| "corrupt")?;
    if catalog.version != 1 {
        return Err("corrupt".into());
    }
    Ok(catalog)
}

fn store_catalog(dir: &Path, catalog: &Catalog) -> Result<(), String> {
    let bytes = serde_json::to_vec_pretty(catalog).map_err(|_| "storage")?;
    context::atomic_write_private(&dir.join(LIBRARY), &bytes)
}

fn open_wav(path: &Path) -> Result<(u64, File), String> {
    let meta = fs::symlink_metadata(path).map_err(|_| "audio")?;
    if !meta.is_file() || meta.len() < 44 {
        return Err("audio".into());
    }
    let mut file = File::open(path).map_err(|_| "audio")?;
    let mut header = [0u8; 44];
    file.read_exact(&mut header).map_err(|_| "audio")?;
    if &header[0..4] != b"RIFF"
        || &header[8..12] != b"WAVE"
        || u16::from_le_bytes([header[22], header[23]]) != 1
        || u32::from_le_bytes(header[24..28].try_into().unwrap()) != RATE as u32
        || &header[36..40] != b"data"
    {
        return Err("audio".into());
    }
    let data = u32::from_le_bytes(header[40..44].try_into().unwrap()) as u64;
    if data % 2 != 0 || 44 + data != meta.len() {
        return Err("audio".into());
    }
    let samples = data / 2;
    let duration = if samples == 0 { 0 } else { (samples * 1000 / RATE as u64).max(1) };
    Ok((duration, file))
}

fn write_wav(path: &Path, pcm: &[i16]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|_| "storage")?;
    }
    context::atomic_write_private(path, &audio::pcm_wav(pcm))
}

fn remove_audio_file(dir: &Path, id: Uuid) -> Result<(), String> {
    let path = audio_path(dir, id);
    match fs::symlink_metadata(&path) {
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Ok(meta) if meta.is_file() => fs::remove_file(path).map_err(|_| "audio".into()),
        _ => Err("audio".into()),
    }
}

fn project_ok(app: &AppHandle, project: Option<Uuid>) -> Result<(), String> {
    if let Some(id) = project {
        series::require_series(app, id).map_err(|err| {
            if err == "stale" { "project".into() } else { err }
        })?;
    }
    Ok(())
}

fn detail(note: &Note, attached: bool) -> NoteDetail {
    NoteDetail {
        id: note.id,
        title: note.title.clone(),
        created_at: note.created_at,
        duration_ms: note.duration_ms,
        transcript: note.transcript.clone(),
        project: note.project,
        audio: note.audio,
        attached,
    }
}

fn attached_to(links: &[(Uuid, Uuid, String)], note: &Note) -> bool {
    links.iter().any(|(id, series, _)| *id == note.id && note.project == Some(*series))
}

impl Desk {
    pub fn mic_held(&self) -> bool {
        self.reader.load(Ordering::Acquire)
            || self
                .slot
                .lock()
                .unwrap()
                .as_ref()
                .is_some_and(|take| take.phase.holds_mic())
    }

    fn status(&self) -> VoiceStatus {
        let slot = self.slot.lock().unwrap();
        let Some(take) = slot.as_ref() else {
            return VoiceStatus {
                phase: "idle".into(),
                id: None,
                elapsed_ms: 0,
                created_at: None,
                destination: String::new(),
                transcript: None,
                error: None,
                limited: false,
            };
        };
        VoiceStatus {
            phase: take.phase.label().into(),
            id: Some(take.id),
            elapsed_ms: elapsed_ms(&take.pcm),
            created_at: Some(take.created),
            destination: take.label.clone(),
            transcript: take.transcript.clone(),
            error: take.error.clone(),
            limited: take.limited,
        }
    }

    fn begin(&self, id: Uuid, speech: Request, label: String, epoch: u64) -> Result<(), String> {
        let mut slot = self.slot.lock().unwrap();
        if slot.is_some() || self.reader.load(Ordering::Acquire) {
            return Err("busy".into());
        }
        self.reader.store(true, Ordering::Release);
        *slot = Some(Take {
            id,
            created: Utc::now(),
            pcm: Vec::new(),
            speech,
            label,
            phase: Phase::Recording,
            transcript: None,
            error: None,
            cancel: Arc::new(CancelHandle::new()),
            epoch,
            limited: false,
        });
        Ok(())
    }

    fn live(&self, id: Uuid) -> bool {
        self.slot
            .lock()
            .unwrap()
            .as_ref()
            .is_some_and(|take| take.id == id && take.phase.holds_mic())
    }

    fn append(&self, id: Uuid, epoch: u64, samples: &[f32], rate: u32) {
        if samples.is_empty() {
            return;
        }
        let mut slot = self.slot.lock().unwrap();
        let Some(take) = slot.as_mut() else { return };
        if take.id != id || take.epoch != epoch || take.phase != Phase::Recording {
            return;
        }
        let room = MAX_SAMPLES.saturating_sub(take.pcm.len());
        if room == 0 {
            take.limited = true;
            return;
        }
        let pcm = audio::resample(samples, rate);
        let count = pcm.len().min(room);
        take.pcm.extend_from_slice(&pcm[..count]);
        if take.pcm.len() == MAX_SAMPLES {
            take.limited = true;
        }
    }

    fn set_phase(&self, id: Uuid, from: &[Phase], to: Phase) -> Result<(), String> {
        let mut slot = self.slot.lock().unwrap();
        let take = slot.as_mut().filter(|take| take.id == id).ok_or("cancelled")?;
        if !from.contains(&take.phase) {
            return Err("cancelled".into());
        }
        take.phase = to;
        if to == Phase::Transcribing {
            take.error = None;
        }
        Ok(())
    }

    fn review(&self, id: Uuid, result: Result<String, String>) -> bool {
        let mut slot = self.slot.lock().unwrap();
        let Some(take) = slot.as_mut().filter(|take| take.id == id) else {
            return false;
        };
        take.phase = Phase::Review;
        match result {
            Ok(text) => {
                take.transcript = Some(text);
                take.error = None;
            }
            Err(err) => {
                take.transcript = None;
                take.error = Some(err);
            }
        }
        true
    }

    fn discard(&self, id: Uuid) -> bool {
        let mut slot = self.slot.lock().unwrap();
        if slot.as_ref().is_some_and(|take| take.id == id) {
            slot.take().unwrap().cancel.cancel();
            return true;
        }
        false
    }

    fn fault(&self, id: Uuid) {
        let mut slot = self.slot.lock().unwrap();
        let Some(take) = slot.as_mut().filter(|take| take.id == id && take.phase.holds_mic()) else {
            return;
        };
        if take.pcm.is_empty() {
            slot.take().unwrap().cancel.cancel();
            return;
        }
        take.phase = Phase::Review;
        take.transcript = None;
        take.error = Some("unavailable".into());
    }

    fn release_reader(&self) {
        self.reader.store(false, Ordering::Release);
    }

    fn speech_for(&self, id: Uuid) -> Result<(Vec<i16>, Request, Arc<CancelHandle>), String> {
        let slot = self.slot.lock().unwrap();
        let take = slot
            .as_ref()
            .filter(|take| take.id == id && take.phase == Phase::Transcribing)
            .ok_or("cancelled")?;
        Ok((take.pcm.clone(), take.speech.clone(), take.cancel.clone()))
    }
}

async fn wait_for_reader(desk: &Desk) {
    for _ in 0..150 {
        if !desk.reader.load(Ordering::Acquire) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

async fn transcribe(state: &AppState, id: Uuid) -> Result<VoiceStatus, String> {
    let (pcm, speech, cancel) = state.notes.speech_for(id)?;
    let settings = state.inner.lock().await.settings.clone();
    let result = if destination_changed(&settings, &speech) {
        Err("destination".into())
    } else if !pcm.iter().any(|sample| sample.unsigned_abs() >= 300) {
        Err("empty".into())
    } else {
        match speech.recognize(state, &pcm, &cancel, |_| {}).await {
            Ok(turns) => {
                let text = turns
                    .into_iter()
                    .map(|turn| turn.text)
                    .collect::<Vec<_>>()
                    .join("\n");
                let text = text.trim().to_owned();
                if text.is_empty() { Err("empty".into()) } else { Ok(text) }
            }
            Err(err) => Err(err),
        }
    };
    if !state.notes.review(id, result) {
        return Err("cancelled".into());
    }
    Ok(state.notes.status())
}

fn checked_duration(captured: u64, requested: u64) -> Result<u64, String> {
    if requested == 0 || requested > captured {
        return Err("duration".into());
    }
    Ok(requested)
}

fn save_take(desk: &Desk, dir: &Path, input: &SaveInput, allow_store: bool) -> Result<Note, String> {
    if !allow_store {
        return Err("disabled".into());
    }
    let _files = desk.files.lock().unwrap();
    let mut slot = desk.slot.lock().unwrap();
    let take = slot.as_ref().filter(|take| take.phase == Phase::Review).ok_or("cancelled")?;
    if take.error.is_some() || take.transcript.is_none() {
        return Err("transcript".into());
    }
    let captured = elapsed_ms(&take.pcm);
    let duration = if input.keep_audio {
        if input.duration_ms != captured {
            return Err("duration".into());
        }
        captured
    } else {
        checked_duration(LIMIT_MS, input.duration_ms)?
    };
    let title = clean_title(&input.title)?;
    let transcript = clean_body(&input.transcript)?;
    // Keep the whole take. A later edit must not rewrite retained audio.
    let pcm = take.pcm.clone();
    if input.keep_audio && pcm.is_empty() {
        return Err("audio".into());
    }
    let note = Note {
        id: take.id,
        title,
        created_at: input.created_at,
        duration_ms: duration,
        transcript,
        project: input.project,
        audio: input.keep_audio,
    };
    let mut catalog = load_catalog(dir)?;
    if input.keep_audio {
        write_wav(&audio_path(dir, note.id), &pcm)?;
    } else if let Err(err) = remove_audio_file(dir, note.id) {
        return Err(err);
    }
    catalog.notes.retain(|saved| saved.id != note.id);
    catalog.notes.insert(0, note.clone());
    if let Err(err) = store_catalog(dir, &catalog) {
        if input.keep_audio {
            let _ = remove_audio_file(dir, note.id);
        }
        return Err(err);
    }
    slot.take().unwrap().cancel.cancel();
    Ok(note)
}

fn hits(dir: &Path, packs: &Path, query: &str, project: Option<Uuid>) -> Result<Vec<NoteHit>, String> {
    let catalog = load_catalog(dir)?;
    let links = linked::voice_links(packs).unwrap_or_default();
    let mut found = Vec::new();
    for note in catalog.notes {
        let in_project = match project {
            Some(id) => note.project == Some(id),
            None => true,
        };
        if in_project && matches_query(&note, query) {
            found.push(NoteHit {
                id: note.id,
                title: note.title.clone(),
                created_at: note.created_at,
                duration_ms: note.duration_ms,
                project: note.project,
                audio: note.audio,
                attached: attached_to(&links, &note),
                excerpt: excerpt(&note.transcript),
            });
        }
    }
    Ok(found)
}

fn read_note(dir: &Path, packs: &Path, id: Uuid) -> Result<NoteDetail, String> {
    let catalog = load_catalog(dir)?;
    let links = linked::voice_links(packs).unwrap_or_default();
    let note = catalog.notes.into_iter().find(|note| note.id == id).ok_or("missing")?;
    Ok(detail(&note, attached_to(&links, &note)))
}

fn update_note(dir: &Path, packs: &Path, input: &UpdateInput) -> Result<(NoteDetail, Option<String>), String> {
    let mut catalog = load_catalog(dir)?;
    let note = catalog.notes.iter_mut().find(|note| note.id == input.id).ok_or("missing")?;
    let title = clean_title(&input.title)?;
    let transcript = clean_body(&input.transcript)?;
    let duration = if note.audio {
        let (file_ms, _file) = open_wav(&audio_path(dir, note.id))?;
        if input.duration_ms != file_ms {
            return Err("duration".into());
        }
        file_ms
    } else {
        checked_duration(LIMIT_MS, input.duration_ms)?
    };
    // Detach before the catalog commit so a failed save cannot leave the text on the old project.
    let removed = if note.project != input.project {
        linked::detach_voice(packs, note.id)?
    } else {
        None
    };
    note.duration_ms = duration;
    note.title = title;
    note.transcript = transcript;
    note.created_at = input.created_at;
    note.project = input.project;
    let saved = note.clone();
    store_catalog(dir, &catalog)?;
    let links = linked::voice_links(packs).unwrap_or_default();
    Ok((detail(&saved, attached_to(&links, &saved)), removed))
}

fn delete_note(dir: &Path, packs: &Path, id: Uuid) -> Result<Option<String>, String> {
    let mut catalog = load_catalog(dir)?;
    let Some(position) = catalog.notes.iter().position(|note| note.id == id) else {
        return Err("missing".into());
    };
    let removed = linked::detach_voice(packs, id)?;
    let note = catalog.notes.remove(position);
    if let Err(err) = store_catalog(dir, &catalog) {
        return Err(err);
    }
    if let Err(err) = remove_audio_file(dir, id) {
        catalog.notes.insert(0, note);
        let _ = store_catalog(dir, &catalog);
        return Err(err);
    }
    Ok(removed)
}

fn clip(dir: &Path, id: Uuid, offset: u64) -> Result<Vec<u8>, String> {
    let catalog = load_catalog(dir)?;
    let note = catalog.notes.iter().find(|note| note.id == id).ok_or("missing")?;
    if !note.audio {
        return Err("audio".into());
    }
    let (duration, mut file) = open_wav(&audio_path(dir, id))?;
    if offset >= duration {
        return Err("audio".into());
    }
    let total = file.metadata().map_err(|_| "audio")?.len().saturating_sub(44) / 2;
    let start = offset * (RATE as u64) / 1000;
    if start >= total {
        return Err("audio".into());
    }
    let samples = ((CLIP_MS * RATE as u64) / 1000).min(total - start) as usize;
    file.seek(SeekFrom::Start(44 + start * 2)).map_err(|_| "audio")?;
    let mut raw = vec![0u8; samples * 2];
    file.read_exact(&mut raw).map_err(|_| "audio")?;
    let pcm: Vec<i16> = raw
        .chunks_exact(2)
        .map(|bytes| i16::from_le_bytes([bytes[0], bytes[1]]))
        .collect();
    Ok(audio::pcm_wav(&pcm))
}

#[tauri::command]
pub async fn voice_note_destination(
    window: WebviewWindow,
    state: State<'_, Arc<AppState>>,
) -> Result<Destination, String> {
    require_main(&window)?;
    Ok(local_speech(&state.inner.lock().await.settings)?.1)
}

#[tauri::command]
pub fn voice_note_status(window: WebviewWindow, state: State<'_, Arc<AppState>>) -> Result<VoiceStatus, String> {
    require_main(&window)?;
    Ok(state.notes.status())
}

#[tauri::command]
pub async fn voice_note_start(
    window: WebviewWindow,
    state: State<'_, Arc<AppState>>,
    expected: String,
) -> Result<VoiceStatus, String> {
    require_main(&window)?;
    if !platform::microphone_authorized() {
        return Err("permission".into());
    }
    let id = Uuid::new_v4();
    let device = {
        let _transition = state.archive_lock.try_lock().map_err(|_| "busy")?;
        let inner = state.inner.try_lock().map_err(|_| "busy")?;
        if capture_blocked(inner.session_phase.clone(), state.dictation.active(), state.notes.mic_held()) {
            return Err("busy".into());
        }
        let (speech, destination) = local_speech(&inner.settings)?;
        if destination.label != expected {
            return Err("destination".into());
        }
        state.notes.begin(id, speech, destination.label, state.dictation.epoch())?;
        inner.settings.mic_device.clone()
    };
    let desk = state.notes.clone();
    let tap = state.dictation.clone();
    let (ready_tx, ready_rx) = tokio::sync::oneshot::channel();
    std::thread::spawn(move || {
        let sink = desk.clone();
        let deliver = sink.clone();
        let opened = audio::microphone_stream(&device, tap, move |epoch, pcm, rate| {
            deliver.append(id, epoch, &pcm, rate);
        });
        let mut started = false;
        let mut interrupted = false;
        if let Ok((stream, _, _, failed)) = opened {
            if stream.play().is_ok() && sink.live(id) && ready_tx.send(()).is_ok() {
                started = true;
                while sink.live(id) && !failed.load(Ordering::Acquire) {
                    std::thread::sleep(Duration::from_millis(20));
                }
                interrupted = failed.load(Ordering::Acquire) && sink.live(id);
            }
        }
        if interrupted {
            sink.fault(id);
        } else if !started {
            sink.discard(id);
        }
        sink.release_reader();
    });
    if ready_rx.await.is_err() {
        state.notes.discard(id);
        state.notes.release_reader();
        return Err("unavailable".into());
    }
    let _ = window.emit("voice-note", state.notes.status());
    Ok(state.notes.status())
}

#[tauri::command]
pub fn voice_note_pause(window: WebviewWindow, state: State<'_, Arc<AppState>>) -> Result<VoiceStatus, String> {
    require_main(&window)?;
    let id = state.notes.status().id.ok_or("cancelled")?;
    state.notes.set_phase(id, &[Phase::Recording], Phase::Paused)?;
    Ok(state.notes.status())
}

#[tauri::command]
pub fn voice_note_resume(window: WebviewWindow, state: State<'_, Arc<AppState>>) -> Result<VoiceStatus, String> {
    require_main(&window)?;
    let id = state.notes.status().id.ok_or("cancelled")?;
    state.notes.set_phase(id, &[Phase::Paused], Phase::Recording)?;
    Ok(state.notes.status())
}

#[tauri::command]
pub async fn voice_note_stop(
    window: WebviewWindow,
    state: State<'_, Arc<AppState>>,
) -> Result<VoiceStatus, String> {
    require_main(&window)?;
    let id = state.notes.status().id.ok_or("cancelled")?;
    state.notes.set_phase(id, &[Phase::Recording, Phase::Paused], Phase::Transcribing)?;
    wait_for_reader(&state.notes).await;
    transcribe(&state, id).await
}

#[tauri::command]
pub async fn voice_note_retry(
    window: WebviewWindow,
    state: State<'_, Arc<AppState>>,
) -> Result<VoiceStatus, String> {
    require_main(&window)?;
    let id = state.notes.status().id.ok_or("cancelled")?;
    state.notes.set_phase(id, &[Phase::Review], Phase::Transcribing)?;
    transcribe(&state, id).await
}

#[tauri::command]
pub fn voice_note_discard(window: WebviewWindow, state: State<'_, Arc<AppState>>) -> Result<(), String> {
    require_main(&window)?;
    let Some(id) = state.notes.status().id else { return Ok(()) };
    state.notes.discard(id);
    Ok(())
}

#[tauri::command]
pub async fn voice_note_save(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, Arc<AppState>>,
    input: SaveInput,
) -> Result<NoteDetail, String> {
    require_main(&window)?;
    let allow = {
        let settings = state.inner.lock().await.settings.clone();
        storage_ready(&settings)?;
        settings.save_transcripts
    };
    let _archive = state.archive_lock.lock().await;
    let desk = state.notes.clone();
    let app_io = app.clone();
    let note = tauri::async_runtime::spawn_blocking(move || {
        project_ok(&app_io, input.project)?;
        let dir = notes_dir(&app_io)?;
        save_take(&desk, &dir, &input, allow)
    })
        .await
        .map_err(|_| "storage")??;
    let packs = context::context_packs_path(&app)?;
    let links = linked::voice_links(&packs).unwrap_or_default();
    Ok(detail(&note, attached_to(&links, &note)))
}

#[tauri::command]
pub async fn voice_note_search(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, Arc<AppState>>,
    input: SearchInput,
) -> Result<Vec<NoteHit>, String> {
    require_main(&window)?;
    let desk = state.notes.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _files = desk.files.lock().unwrap();
        let dir = notes_dir(&app)?;
        let packs = context::context_packs_path(&app)?;
        hits(&dir, &packs, &input.query, input.project)
    })
        .await
        .map_err(|_| "storage")?
}

#[tauri::command]
pub async fn voice_note_read(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, Arc<AppState>>,
    id: Uuid,
) -> Result<NoteDetail, String> {
    require_main(&window)?;
    let desk = state.notes.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _files = desk.files.lock().unwrap();
        let dir = notes_dir(&app)?;
        let packs = context::context_packs_path(&app)?;
        read_note(&dir, &packs, id)
    })
        .await
        .map_err(|_| "storage")?
}

async fn invalidate(app: &AppHandle, state: &Arc<AppState>, pack: Option<String>) {
    let Some(id) = pack else { return };
    if state.inner.lock().await.context_source_changed(&id, None) {
        crate::broadcast_snapshot(app, state);
    }
}

#[tauri::command]
pub async fn voice_note_update(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, Arc<AppState>>,
    input: UpdateInput,
) -> Result<NoteDetail, String> {
    require_main(&window)?;
    storage_ready(&state.inner.lock().await.settings)?;
    let _edit = state.edit_materials().await;
    let _io = state.context_lock.lock().await;
    let _archive = state.archive_lock.lock().await;
    let desk = state.notes.clone();
    let app_io = app.clone();
    let (detail, removed) = tauri::async_runtime::spawn_blocking(move || {
        let _files = desk.files.lock().unwrap();
        project_ok(&app_io, input.project)?;
        let dir = notes_dir(&app_io)?;
        let packs = context::context_packs_path(&app_io)?;
        update_note(&dir, &packs, &input)
    })
    .await
    .map_err(|_| "storage")??;
    invalidate(&app, state.inner(), removed).await;
    Ok(detail)
}

#[tauri::command]
pub async fn voice_note_clip(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, Arc<AppState>>,
    id: Uuid,
    offset: u64,
) -> Result<tauri::ipc::Response, String> {
    require_main(&window)?;
    let desk = state.notes.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _files = desk.files.lock().unwrap();
        let dir = notes_dir(&app)?;
        clip(&dir, id, offset)
    })
        .await
        .map_err(|_| "storage")?
        .map(tauri::ipc::Response::new)
}

#[tauri::command]
pub async fn voice_note_remove_audio(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, Arc<AppState>>,
    id: Uuid,
) -> Result<NoteDetail, String> {
    require_main(&window)?;
    let desk = state.notes.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _files = desk.files.lock().unwrap();
        let dir = notes_dir(&app)?;
        let packs = context::context_packs_path(&app)?;
        let mut catalog = load_catalog(&dir)?;
        let note = catalog.notes.iter_mut().find(|note| note.id == id).ok_or("missing")?;
        remove_audio_file(&dir, id)?;
        note.audio = false;
        let saved = note.clone();
        store_catalog(&dir, &catalog)?;
        let links = linked::voice_links(&packs).unwrap_or_default();
        Ok(detail(&saved, attached_to(&links, &saved)))
    })
    .await
    .map_err(|_| "storage")?
}

#[tauri::command]
pub async fn voice_note_delete(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, Arc<AppState>>,
    id: Uuid,
) -> Result<(), String> {
    require_main(&window)?;
    let _edit = state.edit_materials().await;
    let _io = state.context_lock.lock().await;
    let _archive = state.archive_lock.lock().await;
    let desk = state.notes.clone();
    let app_io = app.clone();
    let removed = tauri::async_runtime::spawn_blocking(move || {
        let _files = desk.files.lock().unwrap();
        let dir = notes_dir(&app_io)?;
        let packs = context::context_packs_path(&app_io)?;
        delete_note(&dir, &packs, id)
    })
    .await
    .map_err(|_| "storage")??;
    invalidate(&app, state.inner(), removed).await;
    Ok(())
}

#[tauri::command]
pub async fn voice_note_attach(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, Arc<AppState>>,
    id: Uuid,
) -> Result<NoteDetail, String> {
    require_main(&window)?;
    let _edit = state.edit_materials().await;
    let _io = state.context_lock.lock().await;
    let _archive = state.archive_lock.lock().await;
    let desk = state.notes.clone();
    let app_io = app.clone();
    let (saved, pack_id) = tauri::async_runtime::spawn_blocking(move || -> Result<(NoteDetail, String), String> {
        let _files = desk.files.lock().unwrap();
        let dir = notes_dir(&app_io)?;
        let packs = context::context_packs_path(&app_io)?;
        let catalog = load_catalog(&dir)?;
        let note = catalog.notes.into_iter().find(|note| note.id == id).ok_or("missing")?;
        let project = note.project.ok_or("project")?;
        series::require_series(&app_io, project).map_err(|err| if err == "stale" { "project".into() } else { err })?;
        let pack_id = linked::attach_voice(&packs, project, note.id, &note.title, &note.transcript)?;
        Ok((detail(&note, true), pack_id))
    })
    .await
    .map_err(|_| "storage")??;
    invalidate(&app, state.inner(), Some(pack_id)).await;
    Ok(saved)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::ModelMode;
    use std::io::{BufRead, BufReader, Write};

    fn temp_dir() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("voice-notes-{}", Uuid::new_v4()));
        fs::create_dir(&dir).unwrap();
        dir
    }

    fn sample_take(desk: &Desk, pcm: Vec<i16>) -> Uuid {
        let settings = Settings::default();
        let (speech, destination) = local_speech(&settings).unwrap();
        let id = Uuid::new_v4();
        desk.begin(id, speech, destination.label, 1).unwrap();
        {
            let mut slot = desk.slot.lock().unwrap();
            let take = slot.as_mut().unwrap();
            take.pcm = pcm;
            take.phase = Phase::Review;
            take.transcript = Some("draft".into());
            take.error = None;
        }
        desk.release_reader();
        id
    }

    fn input(id_duration: u64, text: &str, project: Option<Uuid>, audio: bool) -> SaveInput {
        SaveInput {
            title: "Note".into(),
            created_at: Utc::now(),
            duration_ms: id_duration,
            transcript: text.into(),
            keep_audio: audio,
            project,
        }
    }

    #[test]
    fn cloud_speech_is_not_a_fallback() {
        let mut settings = Settings::default();
        settings.model_mode = ModelMode::Cloud;
        settings.cloud_disclosure_accepted = true;
        settings.cloud_stt_url = "https://api.openai.com/v1".into();
        let (speech, destination) = local_speech(&settings).unwrap();
        assert!(speech.endpoint.contains("127.0.0.1"));
        assert!(!destination.endpoint.contains("openai"));
        assert!(!destination.label.contains("whisper-1"));
        assert!(!destination_changed(&settings, &speech));
        let mut moved = settings.clone();
        moved.stt_language = "zh".into();
        assert!(destination_changed(&moved, &speech));
        moved.stt_language = settings.stt_language.clone();
        moved.cloud_stt_model = "other".into();
        assert!(!destination_changed(&moved, &speech));
        assert!(storage_ready(&settings).is_ok());
        settings.save_transcripts = false;
        assert_eq!(storage_ready(&settings).unwrap_err(), "disabled");
        settings.stt_url = "https://api.openai.com/v1".into();
        assert_eq!(local_speech(&settings).unwrap_err(), "destination");
    }

    #[test]
    fn recording_conflicts_pause_and_discard_keep_meetings_untouched() {
        for phase in [
            SessionPhase::Starting,
            SessionPhase::Active,
            SessionPhase::Paused,
            SessionPhase::Stopping,
        ] {
            assert!(capture_blocked(phase, false, false));
        }
        assert!(!capture_blocked(SessionPhase::Idle, false, false));
        assert!(!capture_blocked(SessionPhase::Ended, false, false));
        assert!(capture_blocked(SessionPhase::Idle, true, false));
        assert!(capture_blocked(SessionPhase::Idle, false, true));

        let desk = Desk::default();
        let settings = Settings::default();
        let (speech, destination) = local_speech(&settings).unwrap();
        let id = Uuid::new_v4();
        desk.begin(id, speech, destination.label, 7).unwrap();
        desk.append(id, 7, &[0.4; 1600], 16000);
        assert_eq!(desk.status().elapsed_ms, 100);
        desk.set_phase(id, &[Phase::Recording], Phase::Paused).unwrap();
        desk.append(id, 7, &[0.4; 1600], 16000);
        assert_eq!(desk.status().elapsed_ms, 100);
        desk.set_phase(id, &[Phase::Paused], Phase::Recording).unwrap();
        desk.append(id, 7, &[0.4; 1600], 16000);
        assert!(desk.status().elapsed_ms > 100);
        assert!(desk.begin(Uuid::new_v4(), local_speech(&settings).unwrap().0, "x".into(), 7).is_err());
        assert!(desk.discard(id));
        assert_eq!(desk.status().phase, "idle");
        // The capture thread owns the reader until it exits.
        assert!(desk.mic_held());
        desk.release_reader();
        assert!(!desk.mic_held());

        let (speech, destination) = local_speech(&settings).unwrap();
        let empty = Uuid::new_v4();
        desk.begin(empty, speech, destination.label, 7).unwrap();
        desk.fault(empty);
        assert_eq!(desk.status().phase, "idle");
        desk.release_reader();
        let (speech, destination) = local_speech(&settings).unwrap();
        let kept = Uuid::new_v4();
        desk.begin(kept, speech, destination.label, 7).unwrap();
        desk.append(kept, 7, &[0.4; 1600], 16000);
        desk.fault(kept);
        let status = desk.status();
        assert_eq!(status.phase, "review");
        assert_eq!(status.error.as_deref(), Some("unavailable"));
        assert!(!desk.slot.lock().unwrap().as_ref().unwrap().pcm.is_empty());
        assert!(desk.discard(kept));
        desk.release_reader();
    }

    #[test]
    fn bilingual_notes_do_not_cross_projects_or_enter_a_session_folder() {
        let dir = temp_dir();
        let sessions = dir.join("sessions");
        fs::create_dir(&sessions).unwrap();
        let packs = dir.join("packs.json");
        let brief = dir.join(".meeting-series");
        fs::write(&brief, b"brief-before").unwrap();
        let desk = Desk::default();
        let project_a = Uuid::new_v4();
        let project_b = Uuid::new_v4();
        let chinese = sample_take(&desk, vec![800; RATE]);
        let mut chinese_input = input(1000, "下一次会议要确认预算", Some(project_a), false);
        chinese_input.title = "预算".into();
        save_take(&desk, &dir, &chinese_input, true).unwrap();
        let english = sample_take(&desk, vec![800; RATE]);
        let mut english_input = input(1000, "Confirm the budget next week", Some(project_b), true);
        english_input.title = "Budget".into();
        save_take(&desk, &dir, &english_input, true).unwrap();

        let zh_hits = hits(&dir, &packs, "预算", None).unwrap();
        assert_eq!(zh_hits.len(), 1);
        assert_eq!(zh_hits[0].id, chinese);
        let en_hits = hits(&dir, &packs, "budget", Some(project_b)).unwrap();
        assert_eq!(en_hits.len(), 1);
        assert_eq!(en_hits[0].id, english);
        assert!(hits(&dir, &packs, "预算", Some(project_b)).unwrap().is_empty());
        assert!(hits(&dir, &packs, "budget", Some(project_a)).unwrap().is_empty());
        assert!(sessions.read_dir().unwrap().next().is_none());
        assert!(!dir.join(LIBRARY).starts_with(&sessions));
        let library = fs::read(&dir.join(LIBRARY)).unwrap();
        assert!(!library.windows(4).any(|bytes| bytes == b"RIFF"));
        assert_eq!(fs::read(&brief).unwrap(), b"brief-before");

        linked::attach_voice(&packs, project_a, chinese, "预算", "下一次会议要确认预算").unwrap();
        let materials = context::approved_materials(&packs, project_a).unwrap();
        assert_eq!(materials.len(), 1);
        assert_eq!(materials[0].content, "下一次会议要确认预算");
        assert_eq!(materials[0].source_kind, "voice-note");
        assert!(!materials[0].content.contains("RIFF"));
        assert!(context::approved_materials(&packs, project_b).unwrap().is_empty());
        assert!(context::meeting_packs(&packs, None, &[]).unwrap().is_empty());
        assert_eq!(fs::read(&brief).unwrap(), b"brief-before");
        let pack_id = materials[0].id.clone();
        assert!(context::references(&packs, project_b, Some(context::Pin::for_test(
            pack_id.clone(),
            materials[0].updated_at.clone(),
            Some(materials[0].updated_at.clone()),
            true,
        ))).is_err());
        assert_eq!(context::approved_materials(&packs, project_a).unwrap().len(), 1);
        assert!(context::delete_pack_from_path(&packs, &pack_id).is_err());
        context::references(&packs, project_a, Some(context::Pin::for_test(
            pack_id,
            materials[0].updated_at.clone(),
            Some(materials[0].updated_at.clone()),
            true,
        ))).unwrap();
        assert!(context::approved_materials(&packs, project_a).unwrap().is_empty());
        assert_eq!(hits(&dir, &packs, "预算", Some(project_a)).unwrap().len(), 1);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn discard_and_a_failed_save_keep_or_drop_the_take_on_purpose() {
        let dir = temp_dir();
        let desk = Desk::default();
        let id = sample_take(&desk, vec![800; RATE]);
        assert!(desk.discard(id));
        assert!(load_catalog(&dir).unwrap().notes.is_empty());
        assert!(!audio_path(&dir, id).exists());

        let _kept = sample_take(&desk, vec![800; RATE]);
        assert_eq!(save_take(&desk, &dir, &input(1000, "text", None, true), false).unwrap_err(), "disabled");
        assert_eq!(desk.slot.lock().unwrap().as_ref().unwrap().pcm.len(), RATE);
        {
            let mut slot = desk.slot.lock().unwrap();
            let take = slot.as_mut().unwrap();
            take.transcript = None;
            take.error = Some("network".into());
        }
        assert_eq!(save_take(&desk, &dir, &input(1000, "text", None, true), true).unwrap_err(), "transcript");
        assert_eq!(desk.slot.lock().unwrap().as_ref().unwrap().pcm.len(), RATE);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn playback_survives_reload_and_deletion_removes_audio_and_search() {
        let dir = temp_dir();
        let packs = dir.join("packs.json");
        let desk = Desk::default();
        let id = sample_take(&desk, vec![900; RATE * 2]);
        save_take(&desk, &dir, &input(2000, "Keep the local recording", None, true), true).unwrap();
        desk.release_reader();
        let reloaded = load_catalog(&dir).unwrap();
        assert_eq!(reloaded.notes[0].transcript, "Keep the local recording");
        let created = reloaded.notes[0].created_at;
        let path = audio_path(&dir, id);
        let before = fs::read(&path).unwrap();
        assert_eq!(update_note(&dir, &packs, &UpdateInput {
            id, title: "Keep the local recording".into(), created_at: created, duration_ms: 1000,
            transcript: "Keep the local recording".into(), project: None,
        }).unwrap_err(), "duration");
        assert_eq!(fs::read(&path).unwrap(), before);
        let (detail, removed) = update_note(&dir, &packs, &UpdateInput {
            id, title: "Kept".into(), created_at: created, duration_ms: 2000,
            transcript: "Keep the local recording".into(), project: None,
        }).unwrap();
        assert!(removed.is_none());
        assert_eq!(detail.title, "Kept");
        assert_eq!(fs::read(&path).unwrap(), before);
        let wav = clip(&dir, id, 1000).unwrap();
        assert!(wav.starts_with(b"RIFF"));
        assert!(wav.len() < audio::pcm_wav(&vec![0; RATE * 2]).len());
        let mut catalog = load_catalog(&dir).unwrap();
        catalog.notes[0].audio = false;
        // Removing audio keeps the searchable text.
        remove_audio_file(&dir, id).unwrap();
        catalog.notes[0].audio = false;
        store_catalog(&dir, &catalog).unwrap();
        assert!(hits(&dir, &packs, "recording", None).unwrap()[0].id == id);
        assert!(clip(&dir, id, 0).is_err());
        delete_note(&dir, &packs, id).unwrap();
        assert!(hits(&dir, &packs, "recording", None).unwrap().is_empty());
        assert!(!audio_path(&dir, id).exists());
        fs::remove_dir_all(dir).unwrap();
    }

    #[tokio::test]
    async fn failed_transcription_keeps_the_take_until_retry_or_discard() {
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let address = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            for status in ["500", "200"] {
                let (mut socket, _) = listener.accept().unwrap();
                socket.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
                let mut input = BufReader::new(socket.try_clone().unwrap());
                let mut length = 0usize;
                loop {
                    let mut line = String::new();
                    if input.read_line(&mut line).unwrap() == 0 || line == "\n" || line == "\r\n" {
                        break;
                    }
                    let header = line.to_lowercase();
                    if let Some(value) = header.strip_prefix("content-length: ") {
                        length = value.trim().parse().unwrap();
                    }
                }
                let mut body = vec![0; length];
                input.read_exact(&mut body).unwrap();
                let payload = if status == "200" {
                    serde_json::json!({"text":"这条中文和 English note"}).to_string()
                } else {
                    "{}".into()
                };
                write!(socket, "HTTP/1.1 {status} ERROR\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}", payload.len()).unwrap();
            }
        });
        let settings = Settings {
            stt_url: format!("http://{address}/v1"),
            ..Settings::default()
        };
        let state = AppState::new(settings.clone());
        let (speech, destination) = local_speech(&settings).unwrap();
        let id = Uuid::new_v4();
        state.notes.begin(id, speech, destination.label, 1).unwrap();
        state.notes.append(id, 1, &[0.4; RATE], 16000);
        state.notes.set_phase(id, &[Phase::Recording], Phase::Transcribing).unwrap();
        state.notes.release_reader();
        let failed = transcribe(&state, id).await.unwrap();
        assert_eq!(failed.phase, "review");
        assert_eq!(failed.error.as_deref(), Some("transcription"));
        assert_eq!(state.notes.slot.lock().unwrap().as_ref().unwrap().pcm.len(), RATE);
        state.notes.set_phase(id, &[Phase::Review], Phase::Transcribing).unwrap();
        let saved = transcribe(&state, id).await.unwrap();
        assert_eq!(saved.transcript.as_deref(), Some("这条中文和 English note"));
        assert!(saved.error.is_none());
        assert!(state.inner.lock().await.current_session.is_none());
        server.join().unwrap();
    }

    #[test]
    fn moving_a_note_does_not_carry_its_text_into_the_other_project() {
        let dir = temp_dir();
        let packs = dir.join("packs.json");
        let desk = Desk::default();
        let first = Uuid::new_v4();
        let second = Uuid::new_v4();
        let id = sample_take(&desk, vec![800; RATE]);
        let mut saved = input(1000, "只给甲项目", Some(first), false);
        saved.title = "甲".into();
        let note = save_take(&desk, &dir, &saved, true).unwrap();
        linked::attach_voice(&packs, first, id, "甲", "只给甲项目").unwrap();
        let (detail, removed) = update_note(&dir, &packs, &UpdateInput {
            id, title: "甲".into(), created_at: note.created_at, duration_ms: 1000,
            transcript: "只给甲项目".into(), project: Some(second),
        }).unwrap();
        assert_eq!(detail.project, Some(second));
        assert!(!detail.attached);
        assert!(removed.is_some());
        assert!(context::approved_materials(&packs, first).unwrap().is_empty());
        assert!(context::approved_materials(&packs, second).unwrap().is_empty());
        assert_eq!(hits(&dir, &packs, "甲项目", Some(second)).unwrap().len(), 1);
        assert!(hits(&dir, &packs, "甲项目", Some(first)).unwrap().is_empty());
        fs::remove_dir_all(dir).unwrap();
    }
}
