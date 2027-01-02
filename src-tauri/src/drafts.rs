use crate::{
    annotations, archive, context, series,
    state::{
        AnswerRecord, AppState, ArchiveOutcome, ArchiveStatus, RuntimeInner, SessionPhase, SessionRecord,
        Settings, SnapshotArchiveMode, SnapshotRecord, TranscriptSegment, TranscriptionIssue,
    },
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::{
    collections::hash_map::DefaultHasher,
    fs,
    hash::{Hash, Hasher},
    path::{Path, PathBuf},
    sync::Arc,
};
use tauri::{AppHandle, Manager, State, WebviewWindow};
use uuid::Uuid;

const DRAFT_SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DraftRetention {
    pub save_transcripts: bool,
    pub save_answers: bool,
    pub snapshot_archive_mode: SnapshotArchiveMode,
    pub export_json: bool,
    pub export_markdown: bool,
}

impl From<&Settings> for DraftRetention {
    fn from(settings: &Settings) -> Self {
        Self {
            save_transcripts: settings.save_transcripts,
            save_answers: settings.save_answers,
            snapshot_archive_mode: settings.snapshot_archive_mode.clone(),
            export_json: settings.export_json,
            export_markdown: settings.export_markdown,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DraftGap {
    Interrupted,
    AudioNotRetained,
    TranscriptsOmitted,
    AnswersOmitted,
    SnapshotsOmitted,
    SnapshotImagesOmitted,
    TranscriptionTimeout,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DraftFile {
    pub schema_version: u32,
    pub session_id: String,
    pub started_at: DateTime<Utc>,
    pub checkpointed_at: DateTime<Utc>,
    pub session: SessionRecord,
    #[serde(default)]
    pub annotations: Vec<annotations::Note>,
    #[serde(default)]
    pub series_link: Option<(Uuid, String)>,
    #[serde(default)]
    pub mounted_context_title: Option<String>,
    #[serde(default)]
    pub mounted_source_ids: Vec<String>,
    pub retention: DraftRetention,
    #[serde(default)]
    pub gaps: Vec<DraftGap>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DraftSummary {
    pub session_id: String,
    pub started_at: DateTime<Utc>,
    pub checkpointed_at: DateTime<Utc>,
    pub template_name: Option<String>,
    pub series_title: Option<String>,
    pub mounted_context_title: Option<String>,
    pub segment_count: usize,
    pub answer_count: usize,
    pub snapshot_count: usize,
    pub annotation_count: usize,
    pub gaps: Vec<DraftGap>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DraftPreview {
    pub summary: DraftSummary,
    pub segments: Vec<TranscriptSegment>,
    pub answers: Vec<AnswerRecord>,
    pub snapshots: Vec<SnapshotRecord>,
    pub annotations: Vec<annotations::Note>,
}

impl DraftFile {
    fn summary(&self) -> DraftSummary {
        DraftSummary {
            session_id: self.session_id.clone(),
            started_at: self.started_at,
            checkpointed_at: self.checkpointed_at,
            template_name: self.session.template.as_ref().map(|t| t.name.clone()),
            series_title: self.series_link.as_ref().map(|(_, title)| title.clone()),
            mounted_context_title: self.mounted_context_title.clone(),
            segment_count: self.session.segments.len(),
            answer_count: self.session.answers.len(),
            snapshot_count: self.session.snapshots.len(),
            annotation_count: self.annotations.len(),
            gaps: self.gaps.clone(),
        }
    }
}

pub fn drafts_dir(app: &AppHandle) -> Result<PathBuf, String> {
    let base = app
        .path()
        .app_data_dir()
        .map_err(|err| format!("Failed to resolve app data directory: {err}"))?;
    let dir = base.join("drafts");
    ensure_private_dir(&dir)?;
    Ok(dir)
}

fn ensure_private_dir(dir: &Path) -> Result<(), String> {
    fs::create_dir_all(dir)
        .map_err(|err| format!("Failed to create drafts directory: {err}"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(dir, fs::Permissions::from_mode(0o700));
    }
    Ok(())
}

fn draft_path(dir: &Path, session_id: &str) -> Result<PathBuf, String> {
    if !archive::valid_id(session_id) {
        return Err("Invalid session ID.".into());
    }
    Ok(dir.join(format!("{session_id}.json")))
}

fn should_checkpoint(session: &SessionRecord, settings: &Settings) -> bool {
    if session.template.as_ref().is_some_and(|t| t.ephemeral) {
        return false;
    }
    if !settings.export_json && !settings.export_markdown {
        return false;
    }
    settings.save_transcripts
        || settings.save_answers
        || settings.snapshot_archive_mode != SnapshotArchiveMode::Disabled
}

fn snapshot_mode_rank(mode: &SnapshotArchiveMode) -> u8 {
    match mode {
        SnapshotArchiveMode::Disabled => 0,
        SnapshotArchiveMode::SummaryOnly => 1,
        SnapshotArchiveMode::ImageAndSummary => 2,
    }
}

pub(crate) fn checkpoint_key(session: &SessionRecord, guard: &RuntimeInner) -> String {
    let settings = guard.live();
    let mut hasher = DefaultHasher::new();
    session.session_id.hash(&mut hasher);
    session.segments.len().hash(&mut hasher);
    if let Some(last) = session.segments.last() {
        last.segment_id.hash(&mut hasher);
        last.text.hash(&mut hasher);
    }
    session.answers.len().hash(&mut hasher);
    if let Some(last) = session.answers.last() {
        last.answer_id.hash(&mut hasher);
        last.content.len().hash(&mut hasher);
        format!("{:?}", last.status).hash(&mut hasher);
    }
    for answer in &session.answers {
        answer.pinned.hash(&mut hasher);
    }
    session.snapshots.len().hash(&mut hasher);
    for snapshot in &session.snapshots {
        std::mem::discriminant(&snapshot.status).hash(&mut hasher);
    }
    session.annotations.len().hash(&mut hasher);
    session.speaker_names.len().hash(&mut hasher);
    session.speaker_names.iter().for_each(|(k, v)| {
        k.hash(&mut hasher);
        v.hash(&mut hasher);
    });
    format!("{:?}", session.transcription_issue).hash(&mut hasher);
    settings.save_transcripts.hash(&mut hasher);
    settings.save_answers.hash(&mut hasher);
    format!("{:?}", settings.snapshot_archive_mode).hash(&mut hasher);
    settings.export_json.hash(&mut hasher);
    settings.export_markdown.hash(&mut hasher);
    guard.series_link.hash(&mut hasher);
    if let Some(mounted) = &guard.mounted_context {
        mounted.title.hash(&mut hasher);
        mounted.pack_id.hash(&mut hasher);
        mounted.source_ids.hash(&mut hasher);
    }
    guard.playback.is_some().hash(&mut hasher);
    format!("{}:{:016x}", session.session_id, hasher.finish())
}

pub fn remove_in_dir(dir: &Path, session_id: &str) -> Result<bool, String> {
    let path = draft_path(dir, session_id)?;
    match fs::remove_file(path) {
        Ok(()) => Ok(true),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(err) => Err(format!("Failed to remove draft: {err}")),
    }
}

pub fn checkpoint_in_dir(
    dir: &Path,
    session: &SessionRecord,
    settings: &Settings,
    series_link: Option<&(Uuid, String)>,
    mounted_title: Option<&str>,
    mounted_source_ids: &[String],
    has_audio: bool,
    at: DateTime<Utc>,
) -> Result<bool, String> {
    if !archive::valid_id(&session.session_id) {
        return Err("Invalid session ID.".into());
    }
    if !should_checkpoint(session, settings) {
        remove_in_dir(dir, &session.session_id)?;
        return Ok(false);
    }

    let mut filtered = session.clone();
    let mut gaps = vec![DraftGap::Interrupted];
    if has_audio {
        gaps.push(DraftGap::AudioNotRetained);
    }

    if !settings.save_transcripts {
        if !filtered.segments.is_empty() {
            gaps.push(DraftGap::TranscriptsOmitted);
        }
        filtered.segments.clear();
        filtered.speaker_names.clear();
        filtered.transcription_issue = None;
    } else {
        for segment in &mut filtered.segments {
            if let Some(raw) = filtered.original_speech.remove(&segment.segment_id) {
                segment.text = raw;
            }
        }
    }

    if !settings.save_answers {
        if !filtered.answers.is_empty() {
            gaps.push(DraftGap::AnswersOmitted);
        }
        filtered.answers.clear();
        for snap in &mut filtered.snapshots {
            snap.question.clear();
            snap.observations.clear();
            snap.answer_id = None;
            snap.request_id = None;
            snap.error = None;
        }
    }

    if settings.snapshot_archive_mode == SnapshotArchiveMode::Disabled {
        if !filtered.snapshots.is_empty() {
            gaps.push(DraftGap::SnapshotsOmitted);
        }
        filtered.snapshots.clear();
        filtered.answers.retain(|ans| ans.snapshot_id.is_none());
    } else if !filtered.snapshots.is_empty() {
        gaps.push(DraftGap::SnapshotImagesOmitted);
        for snap in &mut filtered.snapshots {
            snap.archived_path = None;
            snap.image_rel_path = None;
            snap.archived = false;
        }
    }

    if matches!(filtered.transcription_issue, Some(TranscriptionIssue::Timeout)) {
        gaps.push(DraftGap::TranscriptionTimeout);
    }

    let notes = session.annotations.clone();
    let has_content = !filtered.segments.is_empty()
        || !filtered.answers.is_empty()
        || !filtered.snapshots.is_empty()
        || !notes.is_empty();
    if !has_content {
        remove_in_dir(dir, &session.session_id)?;
        return Ok(false);
    }

    filtered.ended_at = None;
    let draft = DraftFile {
        schema_version: DRAFT_SCHEMA_VERSION,
        session_id: filtered.session_id.clone(),
        started_at: filtered.started_at,
        checkpointed_at: at,
        session: filtered,
        annotations: notes,
        series_link: series_link.cloned(),
        mounted_context_title: mounted_title.map(|s| s.to_string()),
        mounted_source_ids: mounted_source_ids.to_vec(),
        retention: DraftRetention::from(settings),
        gaps,
    };

    ensure_private_dir(dir)?;
    let path = draft_path(dir, &draft.session_id)?;
    let bytes = serde_json::to_vec(&draft).map_err(|err| format!("Failed to serialize draft: {err}"))?;
    context::atomic_write_private(&path, &bytes)?;
    Ok(true)
}

fn read_draft_file(path: &Path) -> Result<DraftFile, String> {
    let raw = fs::read_to_string(path).map_err(|err| format!("Failed to read draft: {err}"))?;
    let draft: DraftFile =
        serde_json::from_str(&raw).map_err(|err| format!("Invalid draft file: {err}"))?;
    if !archive::valid_id(&draft.session_id)
        || draft.session.session_id != draft.session_id
        || path.file_stem().and_then(|s| s.to_str()) != Some(draft.session_id.as_str())
        || draft.started_at != draft.session.started_at
    {
        return Err("Invalid draft session ID.".into());
    }
    Ok(draft)
}

pub fn list_in_dir(dir: &Path, active_session_id: Option<&str>) -> Vec<DraftSummary> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|s| s.to_str()) != Some("json") {
            continue;
        }
        let Ok(draft) = read_draft_file(&path) else {
            continue;
        };
        if active_session_id == Some(draft.session_id.as_str()) {
            continue;
        }
        out.push(draft.summary());
    }
    out.sort_by(|a, b| b.checkpointed_at.cmp(&a.checkpointed_at));
    out
}

pub fn preview_in_dir(
    dir: &Path,
    session_id: &str,
    active_session_id: Option<&str>,
) -> Result<DraftPreview, String> {
    if active_session_id == Some(session_id) {
        return Err("Cannot preview a currently active meeting as a draft.".into());
    }
    let path = draft_path(dir, session_id)?;
    let draft = read_draft_file(&path)?;
    Ok(DraftPreview {
        summary: draft.summary(),
        segments: draft.session.segments,
        answers: draft.session.answers,
        snapshots: draft.session.snapshots,
        annotations: draft.annotations,
    })
}

pub fn recover_in_dir(
    sessions_dir: &Path,
    drafts_dir: &Path,
    session_id: &str,
    current_settings: &Settings,
    active_session_id: Option<&str>,
) -> Result<ArchiveOutcome, String> {
    if active_session_id == Some(session_id) {
        return Err("Cannot recover a currently active meeting.".into());
    }
    let path = draft_path(drafts_dir, session_id)?;
    let draft = read_draft_file(&path)?;

    let mut effective = current_settings.clone();
    // Never implicitly mirror, upload, or retain audio when recovering a draft.
    effective.mirror_folder = None;
    effective.save_transcripts = draft.retention.save_transcripts && current_settings.save_transcripts;
    effective.save_answers = draft.retention.save_answers && current_settings.save_answers;
    let mode_rank = snapshot_mode_rank(&draft.retention.snapshot_archive_mode)
        .min(snapshot_mode_rank(&current_settings.snapshot_archive_mode))
        .min(snapshot_mode_rank(&SnapshotArchiveMode::SummaryOnly));
    effective.snapshot_archive_mode = match mode_rank {
        0 => SnapshotArchiveMode::Disabled,
        _ => SnapshotArchiveMode::SummaryOnly,
    };

    let mut record = draft.session;
    record.ended_at = Some(draft.checkpointed_at);
    record.annotations = draft.annotations;
    // Preserve the checkpoint warnings even after the draft file is removed.
    let mut gaps = draft.gaps;
    if effective.snapshot_archive_mode == SnapshotArchiveMode::Disabled {
        gaps.retain(|gap| *gap != DraftGap::SnapshotImagesOmitted);
    }
    for (gap, omitted) in [
        (DraftGap::Interrupted, true),
        (DraftGap::TranscriptsOmitted, !effective.save_transcripts && !record.segments.is_empty()),
        (DraftGap::AnswersOmitted, !effective.save_answers && !record.answers.is_empty()),
        (DraftGap::SnapshotsOmitted, mode_rank == 0 && !record.snapshots.is_empty()),
    ] {
        if omitted && !gaps.contains(&gap) {
            gaps.push(gap);
        }
    }
    record.recovery_gaps = gaps;

    // Interrupted requests cannot resume. Keep partial text under the original retention rules.
    use crate::state::AiRequestStatus;
    for status in record.answers.iter_mut().map(|a| &mut a.status)
        .chain(record.snapshots.iter_mut().map(|s| &mut s.status))
    {
        if matches!(status, AiRequestStatus::Queued | AiRequestStatus::Streaming) {
            *status = AiRequestStatus::Cancelled;
        }
    }

    let mut outcome = archive::persist_checkpoint(sessions_dir, &record, &effective, draft.checkpointed_at);
    if outcome.status != ArchiveStatus::Failed {
        if let Some((series_id, title)) = &draft.series_link {
            let linked = series::link_saved(sessions_dir, *series_id, &record.session_id, title);
            outcome.series_link_failed = linked.is_err();
            outcome.series_id = linked.ok().map(|_| *series_id);
        }
        let _ = remove_in_dir(drafts_dir, session_id);
    }
    Ok(outcome)
}

pub async fn maybe_checkpoint(app: &AppHandle, state: &Arc<AppState>) {
    checkpoint_current(state, || drafts_dir(app)).await;
}

async fn checkpoint_current(state: &AppState, directory: impl FnOnce() -> Result<PathBuf, String>) {
    let _draft_guard = state.draft_lock.lock().await;
    let payload = {
        let guard = state.inner.lock().await;
        if !matches!(guard.session_phase, SessionPhase::Active | SessionPhase::Paused) {
            return;
        }
        let Some(session) = guard.current_session.as_ref() else {
            return;
        };
        let key = checkpoint_key(session, &guard);
        if guard.last_draft_key.as_deref() == Some(key.as_str()) {
            return;
        }
        let settings = guard.live().clone();
        let series_link = guard.series_link.clone();
        let mounted_title = guard.mounted_context.as_ref().map(|m| m.title.clone());
        let mounted_source_ids = guard
            .mounted_context
            .as_ref()
            .map(|m| {
                if m.source_ids.is_empty() {
                    vec![m.pack_id.clone()]
                } else {
                    m.source_ids.clone()
                }
            })
            .unwrap_or_default();
        let has_audio = guard.playback.is_some();
        (
            key,
            session.clone(),
            settings,
            series_link,
            mounted_title,
            mounted_source_ids,
            has_audio,
        )
    };
    let (key, session, settings, series_link, mounted_title, mounted_source_ids, has_audio) =
        payload;
    let Ok(dir) = directory() else {
        return;
    };
    if checkpoint_in_dir(
        &dir,
        &session,
        &settings,
        series_link.as_ref(),
        mounted_title.as_deref(),
        &mounted_source_ids,
        has_audio,
        Utc::now(),
    )
    .is_ok()
    {
        let mut guard = state.inner.lock().await;
        if guard.current_session.as_ref().map(|s| s.session_id.as_str())
            == Some(session.session_id.as_str())
        {
            guard.last_draft_key = Some(key);
        }
    }
}

pub async fn clear_for_session(app: &AppHandle, state: &Arc<AppState>, session_id: &str) {
    let _draft_guard = state.draft_lock.lock().await;
    if let Ok(dir) = drafts_dir(app) {
        let _ = remove_in_dir(&dir, session_id);
    }
    let mut guard = state.inner.lock().await;
    if guard
        .last_draft_key
        .as_deref()
        .is_some_and(|k| k.starts_with(session_id))
    {
        guard.last_draft_key = None;
    }
}

#[tauri::command]
pub async fn list_drafts(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, Arc<AppState>>,
) -> Result<Vec<DraftSummary>, String> {
    crate::require_main_window(&window)?;
    let active_id = state
        .inner
        .lock()
        .await
        .current_session
        .as_ref()
        .map(|s| s.session_id.clone());
    let dir = drafts_dir(&app)?;
    Ok(list_in_dir(&dir, active_id.as_deref()))
}

#[tauri::command]
pub async fn preview_draft(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, Arc<AppState>>,
    session_id: String,
) -> Result<DraftPreview, String> {
    crate::require_main_window(&window)?;
    let active_id = state
        .inner
        .lock()
        .await
        .current_session
        .as_ref()
        .map(|s| s.session_id.clone());
    let dir = drafts_dir(&app)?;
    preview_in_dir(&dir, &session_id, active_id.as_deref())
}

#[tauri::command]
pub async fn recover_draft(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, Arc<AppState>>,
    session_id: String,
) -> Result<ArchiveOutcome, String> {
    crate::require_main_window(&window)?;
    let _archive_guard = state.archive_lock.lock().await;
    let _draft_guard = state.draft_lock.lock().await;
    let (settings, active_id) = {
        let guard = state.inner.lock().await;
        (
            guard.settings.clone(),
            guard.current_session.as_ref().map(|s| s.session_id.clone()),
        )
    };
    let sessions = archive::sessions_dir(&app)?;
    let drafts = drafts_dir(&app)?;
    recover_in_dir(&sessions, &drafts, &session_id, &settings, active_id.as_deref())
}

#[tauri::command]
pub async fn discard_draft(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, Arc<AppState>>,
    session_id: String,
) -> Result<bool, String> {
    crate::require_main_window(&window)?;
    let _draft_guard = state.draft_lock.lock().await;
    let active_id = state
        .inner
        .lock()
        .await
        .current_session
        .as_ref()
        .map(|s| s.session_id.clone());
    if active_id.as_deref() == Some(session_id.as_str()) {
        return Err("Cannot discard a currently active meeting draft.".into());
    }
    let dir = drafts_dir(&app)?;
    remove_in_dir(&dir, &session_id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{AiRequestStatus, ModelMode};

    fn temp_root(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("openglance-drafts-{label}-{}", Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn synthetic_session() -> SessionRecord {
        let mut rec = SessionRecord::new(ModelMode::Local);
        rec.segments.push(TranscriptSegment {
            segment_id: "seg-1".into(),
            channel: "microphone".into(),
            text: "Synthetic review point one.".into(),
            timestamp: rec.started_at,
        });
        rec.answers.push(AnswerRecord {
            answer_id: "ans-1".into(),
            question_id: "q-1".into(),
            request_id: "req-1".into(),
            question: "What was decided?".into(),
            content: "Proceed with checkpoint recovery.".into(),
            provider_label: "Local".into(),
            model: "local-test".into(),
            status: AiRequestStatus::Completed,
            error: None,
            pinned: false,
            context_pack_title: None,
            snapshot_id: None,
            snapshot_source_label: None,
            snapshot_archived_path: None,
            created_at: rec.started_at,
        });
        rec
    }

    #[test]
    fn checkpoint_respects_retention_and_records_gaps() {
        let root = temp_root("retention");
        let drafts = root.join("drafts");
        let mut rec = synthetic_session();
        let mut settings = Settings::default();
        settings.save_transcripts = false;
        settings.save_answers = true;
        settings.snapshot_archive_mode = SnapshotArchiveMode::Disabled;
        rec.snapshots.push(SnapshotRecord {
            snapshot_id: "snap-1".into(),
            captured_at: rec.started_at,
            app_name: "Preview".into(),
            window_title: "Doc".into(),
            image_rel_path: Some("fake.png".into()),
            question: "Check chart".into(),
            answer_id: None,
            request_id: None,
            observations: "Upward trend".into(),
            provider_label: "Local".into(),
            model: "local-test".into(),
            status: AiRequestStatus::Completed,
            error: None,
            archived: false,
            archived_path: Some("/tmp/fake.png".into()),
        });

        let wrote = checkpoint_in_dir(
            &drafts,
            &rec,
            &settings,
            None,
            Some("Synthetic Pack"),
            &["pack-1".into()],
            true,
            Utc::now(),
        )
        .unwrap();
        assert!(wrote);

        let preview = preview_in_dir(&drafts, &rec.session_id, None).unwrap();
        assert_eq!(preview.segments.len(), 0);
        assert_eq!(preview.snapshots.len(), 0);
        assert_eq!(preview.answers.len(), 1);
        assert_eq!(preview.summary.mounted_context_title.as_deref(), Some("Synthetic Pack"));
        assert!(preview.summary.gaps.contains(&DraftGap::Interrupted));
        assert!(preview.summary.gaps.contains(&DraftGap::AudioNotRetained));
        assert!(preview.summary.gaps.contains(&DraftGap::TranscriptsOmitted));
        assert!(preview.summary.gaps.contains(&DraftGap::SnapshotsOmitted));

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(drafts.join(format!("{}.json", rec.session_id)))
                .unwrap()
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(mode, 0o600);
        }
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn live_only_and_disabled_formats_leave_no_draft() {
        let root = temp_root("ephemeral");
        let drafts = root.join("drafts");
        let mut rec = synthetic_session();
        let mut settings = Settings::default();
        // First write a valid draft, then switch to ephemeral and verify cleanup.
        assert!(checkpoint_in_dir(&drafts, &rec, &settings, None, None, &[], false, Utc::now()).unwrap());
        assert_eq!(list_in_dir(&drafts, None).len(), 1);

        rec.template = Some(crate::meeting::Template {
            id: "live".into(),
            name: "Live only".into(),
            source: crate::state::AutoAnswerSource::Microphone,
            trigger: crate::meeting::Trigger::Manual,
            sections: Vec::new(),
            manual: true,
            ephemeral: true,
            cloud: false,
        });
        assert!(!checkpoint_in_dir(&drafts, &rec, &settings, None, None, &[], false, Utc::now()).unwrap());
        assert!(list_in_dir(&drafts, None).is_empty());

        rec.template = None;
        settings.export_json = false;
        settings.export_markdown = false;
        assert!(!checkpoint_in_dir(&drafts, &rec, &settings, None, None, &[], false, Utc::now()).unwrap());
        assert!(list_in_dir(&drafts, None).is_empty());
        let _ = fs::remove_dir_all(root);
    }

    #[tokio::test]
    async fn active_checkpoint_survives_exit_without_a_pause_or_end() {
        const CHILD: &str = "OPENGLANCE_TEST_DRAFT_CHILD";
        if let Some(root) = std::env::var_os(CHILD) {
            let drafts = PathBuf::from(root).join("drafts");
            let state = AppState::new(Settings::default());
            let mut session = synthetic_session();
            let answer = session.answers.pop().unwrap();
            let id = session.session_id.clone();
            {
                let mut guard = state.inner.lock().await;
                guard.session_phase = SessionPhase::Active;
                guard.current_session = Some(session);
            }
            let directory = || Ok(drafts.clone());
            checkpoint_current(&state, directory).await;
            assert_eq!(preview_in_dir(&drafts, &id, None).unwrap().segments.len(), 1);

            // A manual save removes the checkpoint. An unchanged refresh must leave it gone.
            remove_in_dir(&drafts, &id).unwrap();
            checkpoint_current(&state, directory).await;
            assert!(list_in_dir(&drafts, None).is_empty());
            state.inner.lock().await.current_session.as_mut().unwrap().answers.push(answer);
            checkpoint_current(&state, directory).await;
            state.inner.lock().await.current_session.as_mut().unwrap().answers[0].pinned = true;
            checkpoint_current(&state, directory).await;
            assert!(preview_in_dir(&drafts, &id, None).unwrap().answers[0].pinned);

            state.inner.lock().await.settings.save_transcripts = false;
            checkpoint_current(&state, directory).await;
            // Exit the isolated test process without unwinding or ending the meeting.
            std::process::exit(73);
        }

        let root = temp_root("process");
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "drafts::tests::active_checkpoint_survives_exit_without_a_pause_or_end"])
            .env(CHILD, &root)
            .status().unwrap();
        assert_eq!(status.code(), Some(73));
        let drafts = root.join("drafts");
        let sessions = root.join("sessions");
        fs::create_dir_all(&sessions).unwrap();
        let found = list_in_dir(&drafts, None);
        assert_eq!(found.len(), 1);
        let id = &found[0].session_id;
        let preview = preview_in_dir(&drafts, id, None).unwrap();
        assert!(preview.segments.is_empty());
        assert!(preview.summary.gaps.contains(&DraftGap::TranscriptsOmitted));
        assert!(preview.answers[0].pinned);
        let saved = recover_in_dir(&sessions, &drafts, id, &Settings::default(), None).unwrap();
        assert_eq!(saved.status, ArchiveStatus::Saved);
        let archive::SavedDetail::Json(record) = archive::read_session_in_dir(&sessions, id).unwrap()
            else { panic!("expected restored record") };
        assert!(record.segments.is_empty());
        assert!(record.answers[0].pinned);
        assert!(list_in_dir(&drafts, None).is_empty());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn forced_exit_recovery_preserves_identity_avoids_mirror_and_prevents_duplicates() {
        let root = temp_root("recover");
        let sessions = root.join("sessions");
        let drafts = root.join("drafts");
        let mirror = root.join("mirror");
        fs::create_dir_all(&sessions).unwrap();
        fs::create_dir_all(&mirror).unwrap();

        let rec = synthetic_session();
        let original_id = rec.session_id.clone();
        let checkpoint_at = Utc::now();
        let settings = Settings {
            mirror_folder: Some(mirror.to_string_lossy().into_owned()),
            ..Settings::default()
        };

        // Simulate writing a checkpoint before forced exit (no end_session called).
        assert!(checkpoint_in_dir(
            &drafts,
            &rec,
            &settings,
            None,
            Some("Q4 Brief"),
            &["pack-q4".into()],
            true,
            checkpoint_at,
        )
        .unwrap());
        drop(rec);

        // Simulated second launch: corrupt sibling file must not hide valid draft.
        fs::write(drafts.join("broken.json"), "{not json").unwrap();
        let found = list_in_dir(&drafts, None);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].session_id, original_id);

        // Active session ID must stay hidden and unrecoverable.
        assert!(list_in_dir(&drafts, Some(&original_id)).is_empty());
        assert!(recover_in_dir(&sessions, &drafts, &original_id, &settings, Some(&original_id)).is_err());

        // Recover once with mirror configured: must NOT copy to mirror.
        let outcome = recover_in_dir(&sessions, &drafts, &original_id, &settings, None).unwrap();
        assert_eq!(outcome.status, ArchiveStatus::Saved);
        assert_eq!(outcome.session_id, original_id);
        assert!(!outcome.mirror_copied);
        assert!(fs::read_dir(&mirror).unwrap().next().is_none());

        // Draft removed after successful save; second recovery fails cleanly.
        assert!(list_in_dir(&drafts, None).is_empty());
        assert!(recover_in_dir(&sessions, &drafts, &original_id, &settings, None).is_err());

        // Exactly one saved session exists with the original meeting identity.
        let saved: Vec<_> = fs::read_dir(&sessions)
            .unwrap()
            .flatten()
            .filter(|e| e.path().extension().and_then(|s| s.to_str()) == Some("json"))
            .collect();
        assert_eq!(saved.len(), 1);
        let detail = archive::read_session_in_dir(&sessions, &original_id).unwrap();
        match detail {
            archive::SavedDetail::Json(data) => {
                assert_eq!(data.session_id, original_id);
                assert_eq!(data.segments.len(), 1);
                assert_eq!(data.answers.len(), 1);
                assert_eq!(data.ended_at, Some(checkpoint_at));
            }
            _ => panic!("expected json detail"),
        }
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn reopening_a_recovered_record_shows_the_checkpoint_and_retention_gaps() {
        let root = temp_root("recovery-gaps");
        let sessions = root.join("sessions");
        let drafts = root.join("drafts");
        fs::create_dir_all(&sessions).unwrap();
        let mut rec = synthetic_session();
        let id = &rec.session_id;
        let at = Utc::now();
        rec.answers[0].status = AiRequestStatus::Streaming;
        let settings = Settings {
            export_json: true, export_markdown: true, ..Settings::default()
        };
        assert!(checkpoint_in_dir(&drafts, &rec, &settings, None, None, &[], true, at).unwrap());
        let stricter = Settings { save_transcripts: false, ..settings };
        let saved = recover_in_dir(&sessions, &drafts, id, &stricter, None).unwrap();
        assert_eq!(saved.status, ArchiveStatus::Saved);
        let archive::SavedDetail::Json(record) = archive::read_session_in_dir(&sessions, id).unwrap()
            else { panic!("expected restored record") };
        assert_eq!(record.ended_at, Some(at));
        let json = serde_json::to_value(&record).unwrap();
        assert_eq!(json["recoveryGaps"], serde_json::json!([
            "interrupted", "audio_not_retained", "transcripts_omitted"
        ]));
        assert!(record.segments.is_empty());
        assert_eq!(record.answers[0].status, AiRequestStatus::Cancelled);
        assert_eq!(record.answers[0].content, rec.answers[0].content);
        let md = fs::read_to_string(Path::new(saved.local_path.as_ref().unwrap()).with_extension("md")).unwrap();
        assert!(md.contains("Recovered from the last checkpoint") && md.contains(&at.to_rfc3339()));
        assert!(md.contains("Audio was not retained") && md.contains("Transcript omitted"));
        assert!(md.contains("Cancelled") && !md.contains("Synthetic review point"));
        assert!(list_in_dir(&drafts, None).is_empty());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn recovery_protects_newer_saves_but_keeps_later_turns_after_a_manual_save() {
        let root = temp_root("manual-save");
        let sessions = root.join("sessions");
        let drafts = root.join("drafts");
        fs::create_dir_all(&sessions).unwrap();
        let settings = Settings { export_json: true, export_markdown: true, ..Settings::default() };

        for json in [true, false] {
            let mut rec = synthetic_session();
            let id = rec.session_id.clone();
            let before = Utc::now() - chrono::Duration::seconds(2);
            checkpoint_in_dir(&drafts, &rec, &settings, None, None, &[], false, before).unwrap();

            // The app exits after writing a single format but before clearing the draft.
            rec.answers[0].content = "Updated before saving.".into();
            let single = Settings { export_json: json, export_markdown: !json, ..settings.clone() };
            let (saved, _) = archive::persist_session_in_dir(&sessions, &rec, &single, &Default::default());
            let file = saved.local_path.unwrap();
            let original = fs::read(&file).unwrap();
            let result = recover_in_dir(&sessions, &drafts, &id, &settings, None).unwrap();
            assert_eq!(result.status, ArchiveStatus::Failed);
            assert_eq!(result.local_write_error.as_deref(), Some("archive_conflict"));
            assert_eq!(fs::read(&file).unwrap(), original);
            assert!(preview_in_dir(&drafts, &id, None).is_ok());

            // A genuine later checkpoint can still update this same meeting.
            rec.segments.push(TranscriptSegment {
                segment_id: "seg-2".into(),
                text: "Later turn.".into(),
                ..rec.segments[0].clone()
            });
            let after = Utc::now() + chrono::Duration::seconds(2);
            checkpoint_in_dir(&drafts, &rec, &settings, None, None, &[], false, after).unwrap();
            let recovered = recover_in_dir(&sessions, &drafts, &id, &settings, None).unwrap();
            assert_eq!(recovered.status, ArchiveStatus::Saved);
            let archive::SavedDetail::Json(data) = archive::read_session_in_dir(&sessions, &id).unwrap()
                else { panic!("expected structured meeting") };
            assert_eq!(data.segments[1].text, "Later turn.");
            assert_eq!(data.answers[0].content, rec.answers[0].content);
            assert!(list_in_dir(&drafts, None).is_empty());
        }
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn recovery_leaves_newer_private_notes_and_the_draft_intact() {
        let root = temp_root("newer-notes");
        let sessions = root.join("sessions");
        let drafts = root.join("drafts");
        fs::create_dir_all(&sessions).unwrap();
        let mut rec = synthetic_session();
        let id = rec.session_id.clone();
        let settings = Settings::default();
        let before = Utc::now() - chrono::Duration::seconds(2);
        let mut note = serde_json::json!({
            "id": Uuid::new_v4(), "at": before, "segmentId": "seg-1",
            "text": "First note", "star": true, "included": false
        });
        rec.annotations.push(serde_json::from_value(note.clone()).unwrap());
        checkpoint_in_dir(&drafts, &rec, &settings, None, None, &[], false, before).unwrap();
        note["text"] = "Edited note".into();
        annotations::save(&sessions, &id, &[serde_json::from_value(note).unwrap()]).unwrap();
        let file = sessions.join(format!("{id}.annotations"));
        let original = fs::read(&file).unwrap();
        let result = recover_in_dir(&sessions, &drafts, &id, &settings, None).unwrap();
        assert_eq!(result.local_write_error.as_deref(), Some("archive_conflict"));
        assert_eq!(fs::read(file).unwrap(), original);
        assert!(archive::read_session_in_dir(&sessions, &id).is_err());
        assert_eq!(preview_in_dir(&drafts, &id, None).unwrap().annotations.len(), 1);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn failed_recovery_keeps_draft_for_retry() {
        let root = temp_root("retry");
        let sessions = root.join("sessions");
        let drafts = root.join("drafts");
        fs::create_dir_all(&sessions).unwrap();
        let rec = synthetic_session();
        let id = rec.session_id.clone();
        assert!(checkpoint_in_dir(&drafts, &rec, &Settings::default(), None, None, &[], false, Utc::now()).unwrap());

        let mut no_formats = Settings::default();
        no_formats.export_json = false;
        no_formats.export_markdown = false;
        let outcome = recover_in_dir(&sessions, &drafts, &id, &no_formats, None).unwrap();
        assert_eq!(outcome.status, ArchiveStatus::Failed);
        assert_eq!(list_in_dir(&drafts, None).len(), 1);

        assert!(remove_in_dir(&drafts, &id).unwrap());
        assert!(list_in_dir(&drafts, None).is_empty());
        let _ = fs::remove_dir_all(root);
    }
}
