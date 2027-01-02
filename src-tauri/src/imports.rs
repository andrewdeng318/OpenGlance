//! One user-selected recording or timed transcript in memory. Saving a revision never overwrites prior notes.
mod captions;
pub(crate) mod speech;
use crate::{
    archive, audio, context, platform, series,
    state::{
        AppState, ArchiveOutcome, ArchiveStatus, CancelHandle, ModelMode, SessionRecord, Settings,
        TranscriptSegment,
    },
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::{collections::HashMap, sync::Arc};
use tauri::{AppHandle, Emitter, State, WebviewWindow};
use tauri_plugin_dialog::DialogExt;
use uuid::Uuid;

const FORMATS: &[&str] = &[
    "wav", "m4a", "mp3", "aiff", "caf", "flac", "srt", "vtt", "txt", "json",
];

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Source {
    id: Uuid,
    name: String,
    duration_ms: usize,
}

#[derive(Clone, Serialize)]
pub struct Candidate {
    id: Uuid,
    turns: Vec<speech::Turn>,
}

#[derive(Serialize)]
pub struct Selection {
    #[serde(flatten)]
    source: Source,
    #[serde(skip_serializing_if = "Option::is_none")]
    captions: Option<captions::Draft>,
}

pub(crate) struct Recording {
    source: Source,
    samples: Arc<Vec<i16>>,
    job: Option<Arc<CancelHandle>>,
    candidate: Option<Candidate>,
}

impl Drop for Recording {
    fn drop(&mut self) {
        if let Some(job) = self.job.take() {
            job.cancel();
        }
    }
}

fn current(slot: &mut Option<Recording>, id: Uuid) -> Result<&mut Recording, String> {
    slot.as_mut()
        .filter(|r| r.source.id == id)
        .ok_or_else(|| "stale".into())
}

#[tauri::command]
pub async fn choose_audio(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, Arc<AppState>>,
) -> Result<Option<Selection>, String> {
    crate::require_main_window(&window)?;
    let mut slot = state.audio_import.try_lock().map_err(|_| "busy")?;
    if slot.is_some() {
        return Err("busy".into());
    }
    let Some(file) = app
        .dialog()
        .file()
        .add_filter("Audio / Timed transcript", FORMATS)
        .blocking_pick_file()
    else {
        return Ok(None);
    };
    let path = file.into_path().map_err(|_| "file")?;
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    if !FORMATS.contains(&ext.as_str()) {
        return Err("file".into());
    }
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or("file")?
        .to_string();
    let (pcm, captions) = tauri::async_runtime::spawn_blocking(move || {
        if matches!(ext.as_str(), "srt" | "vtt" | "txt" | "json") {
            return captions::read(&path, &ext).map(|draft| (Vec::new(), Some(draft)));
        }
        platform::decode_audio(&path, &CancelHandle::new()).map(|pcm| (pcm, None))
    })
    .await
    .map_err(|_| "decode")??;
    let source = Source {
        id: Uuid::new_v4(),
        name,
        duration_ms: captions
            .as_ref()
            .map_or_else(|| pcm.len().div_ceil(16), captions::Draft::duration),
    };
    *slot = Some(Recording {
        source: source.clone(),
        samples: Arc::new(pcm),
        job: None,
        candidate: captions.as_ref().map(|draft| draft.candidate.clone()),
    });
    Ok(Some(Selection { source, captions }))
}

#[tauri::command]
pub async fn discard_audio(
    window: WebviewWindow,
    state: State<'_, Arc<AppState>>,
    id: Uuid,
    cancel_only: bool,
) -> Result<(), String> {
    crate::require_main_window(&window)?;
    let mut slot = state.audio_import.lock().await;
    let recording = current(&mut slot, id)?;
    if cancel_only {
        if let Some(job) = &recording.job {
            job.cancel();
        }
    } else {
        *slot = None;
    }
    Ok(())
}

#[tauri::command]
pub async fn transcribe_audio(
    window: WebviewWindow,
    state: State<'_, Arc<AppState>>,
    id: Uuid,
    request: speech::Request,
) -> Result<Candidate, String> {
    crate::require_main_window(&window)?;
    let cancel = Arc::new(CancelHandle::new());
    let pcm = {
        let mut slot = state.audio_import.lock().await;
        let recording = current(&mut slot, id)?;
        if recording.job.is_some() {
            return Err("busy".into());
        }
        if recording.samples.is_empty() {
            return Err("file".into());
        }
        // A confirmed retry invalidates the unsaved revision even if the new job fails.
        recording.candidate = None;
        recording.job = Some(cancel.clone());
        recording.samples.clone()
    };
    let result = request
        .recognize(&state, &pcm, &cancel, |percent| {
            let _ = window.emit_to(
                "main",
                "audio-import-progress",
                serde_json::json!({"id":id,"percent":percent}),
            );
        })
        .await;
    let mut slot = state.audio_import.lock().await;
    let recording = current(&mut slot, id)?;
    recording.job = None;
    if cancel.is_cancelled() {
        return Err("cancelled".into());
    }
    let candidate = Candidate {
        id: Uuid::new_v4(),
        turns: result?,
    };
    recording.candidate = Some(candidate.clone());
    Ok(candidate)
}

#[tauri::command]
pub async fn preview_turn(
    window: WebviewWindow,
    state: State<'_, Arc<AppState>>,
    id: Uuid,
    revision: Uuid,
    index: usize,
) -> Result<tauri::ipc::Response, String> {
    crate::require_main_window(&window)?;
    let mut slot = state.audio_import.lock().await;
    let recording = current(&mut slot, id)?;
    if recording.samples.is_empty() {
        return Err("file".into());
    }
    let turn = recording
        .candidate
        .as_ref()
        .filter(|c| c.id == revision)
        .and_then(|c| c.turns.get(index))
        .ok_or("stale")?;
    let end = turn.end_ms.min(turn.start_ms + 15_000) * 16;
    let clip = recording
        .samples
        .get(turn.start_ms * 16..end.min(recording.samples.len()))
        .ok_or("range")?;
    Ok(tauri::ipc::Response::new(audio::pcm_wav(clip)))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Approval {
    id: Uuid,
    revision: Uuid,
    started_at: DateTime<Utc>,
    series_id: Option<Uuid>,
    title: String,
    names: HashMap<usize, String>,
}

fn save(
    dir: &std::path::Path,
    settings: &Settings,
    recording: &Recording,
    approval: Approval,
) -> Result<ArchiveOutcome, String> {
    let candidate = recording
        .candidate
        .as_ref()
        .filter(|c| c.id == approval.revision)
        .ok_or("stale")?;
    if recording.source.id != approval.id || recording.job.is_some() {
        return Err("busy".into());
    }
    if !settings.save_transcripts || !settings.export_json {
        return Err("disabled".into());
    }
    let valid = |name: &str| {
        !name.chars().any(char::is_control)
            && name.chars().count() <= 120
            && context::redact_secrets(name).1 == 0
    };
    if !valid(&approval.title)
        || approval
            .names
            .iter()
            .any(|(i, n)| *i >= candidate.turns.len() || !valid(n) || n.trim().is_empty())
    {
        return Err("invalid".into());
    }
    let time = |ms: usize| {
        approval
            .started_at
            .checked_add_signed(chrono::Duration::milliseconds(ms as i64))
            .ok_or("date")
    };
    let mut rec = SessionRecord::new(ModelMode::Local);
    rec.started_at = approval.started_at;
    rec.ended_at = Some(time(recording.source.duration_ms)?);
    for (index, turn) in candidate.turns.iter().enumerate() {
        let segment_id = Uuid::new_v4().to_string();
        // Only names supplied at review are stored. A cluster never implies identity or ownership.
        if let Some(name) = approval.names.get(&index) {
            rec.speaker_names
                .insert(segment_id.clone(), name.trim().to_owned());
        }
        rec.segments.push(TranscriptSegment {
            segment_id,
            channel: "imported".into(),
            text: turn.text.clone(),
            timestamp: time(turn.start_ms)?,
        });
    }
    let mut local = settings.clone();
    local.mirror_folder = None;
    let (mut outcome, _) = archive::persist_session_in_dir(dir, &rec, &local, &HashMap::new());
    if outcome.status != ArchiveStatus::Failed
        && let Some(id) = approval.series_id
    {
        outcome.series_link_failed =
            series::link_saved(dir, id, &rec.session_id, &approval.title).is_err();
        if !outcome.series_link_failed {
            outcome.series_id = Some(id);
        }
    }
    Ok(outcome)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn approvals_are_local_immutable_and_require_the_reviewed_candidate() {
        let dir = std::env::temp_dir().join(format!("import-test-{}", Uuid::new_v4()));
        std::fs::create_dir(&dir).unwrap();
        let settings = Settings {
            mirror_folder: Some(dir.join("mirror").to_string_lossy().into_owned()),
            ..Default::default()
        };
        let id = Uuid::new_v4();
        let mut input = Recording {
            source: Source {
                id,
                name: "private.wav".into(),
                duration_ms: 1000,
            },
            samples: Arc::new(vec![]),
            job: None,
            candidate: None,
        };
        let approve = |revision| Approval {
            id,
            revision,
            started_at: Utc::now(),
            series_id: None,
            title: String::new(),
            names: HashMap::from([(0, "Guest".into())]),
        };
        let mut ids = Vec::new();
        for text in ["Original", "Alternative"] {
            let revision = Uuid::new_v4();
            input.candidate = Some(Candidate {
                id: revision,
                turns: vec![speech::Turn {
                    start_ms: 0,
                    end_ms: 1000,
                    text: text.into(),
                    cluster: Some(0),
                }],
            });
            assert!(save(&dir, &settings, &input, approve(Uuid::new_v4())).is_err());
            let result = save(&dir, &settings, &input, approve(revision)).unwrap();
            assert_eq!(result.status, ArchiveStatus::Saved);
            assert!(!result.mirror_copied);
            ids.push(result.session_id);
        }
        assert_ne!(ids[0], ids[1]);
        let archive::SavedDetail::Json(old) = archive::read_session_in_dir(&dir, &ids[0]).unwrap()
        else {
            panic!()
        };
        assert_eq!(old.segments[0].text, "Original");
        assert_eq!(old.speaker_names[&old.segments[0].segment_id], "Guest");
        assert!(!serde_json::to_string(&old).unwrap().contains("private.wav"));
        assert!(!dir.join("mirror").exists());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(target_os = "macos")]
    #[tokio::test]
    #[ignore = "Requires a synthetic audio fixture and an explicitly configured local speech server"]
    async fn local_recording() {
        let settings = Settings {
            stt_url: std::env::var("OG_FIXTURE_ENDPOINT").unwrap(),
            stt_model: std::env::var("OG_FIXTURE_MODEL").unwrap(),
            ..Default::default()
        };
        let request = speech::Request {
            endpoint: settings.stt_url.clone(),
            model: settings.stt_model.clone(),
            separate_speakers: false,
            language: String::new(),
        };
        let path = std::path::PathBuf::from(std::env::var_os("OG_FIXTURE_AUDIO").unwrap());
        let cancel = CancelHandle::new();
        let pcm = platform::decode_audio(&path, &cancel).unwrap();
        let state = AppState::new(settings);
        let turns = request
            .recognize(&state, &pcm, &cancel, |_| {})
            .await
            .unwrap();
        assert!(
            turns
                .iter()
                .any(|s| s.text.to_lowercase().contains("friday"))
        );
    }
}

#[tauri::command]
pub async fn save_audio_transcript(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, Arc<AppState>>,
    approval: Approval,
) -> Result<ArchiveOutcome, String> {
    crate::require_main_window(&window)?;
    let _archive = state.archive_lock.lock().await;
    let settings = state.inner.lock().await.settings.clone();
    let mut slot = state.audio_import.lock().await;
    let recording = current(&mut slot, approval.id)?;
    let outcome = save(
        &archive::sessions_dir(&app)?,
        &settings,
        recording,
        approval,
    )?;
    if outcome.status != ArchiveStatus::Failed {
        recording.candidate = None;
    }
    Ok(outcome)
}
