use crate::state::{
    ArchiveOutcome, ArchiveStatus, ModelMode, SessionRecord, SessionSummary, Settings,
    SnapshotArchiveMode,
};
use chrono::{DateTime, Utc};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Manager};

pub fn sessions_dir(app: &AppHandle) -> Result<PathBuf, String> {
    let base = app
        .path()
        .app_data_dir()
        .map_err(|err| format!("Failed to resolve app data directory: {err}"))?;
    let dir = base.join("sessions");
    fs::create_dir_all(&dir).map_err(|err| format!("Failed to create sessions directory: {err}"))?;
    Ok(dir)
}

pub fn settings_path(app: &AppHandle) -> Result<PathBuf, String> {
    let base = app
        .path()
        .app_data_dir()
        .map_err(|err| format!("Failed to resolve app data directory: {err}"))?;
    fs::create_dir_all(&base).map_err(|err| format!("Failed to create app data directory: {err}"))?;
    Ok(base.join("settings.json"))
}

pub fn load_settings(app: &AppHandle) -> Settings {
    match settings_path(app).and_then(|p| {
        if !p.exists() {
            return Ok(Settings::default());
        }
        let raw = fs::read_to_string(p).map_err(|e| e.to_string())?;
        serde_json::from_str::<Settings>(&raw).map_err(|e| e.to_string())
    }) {
        Ok(mut s) => {
            // Enforce minimum readable opacity even for edited config files.
            s.overlay_opacity = s.overlay_opacity.clamp(78, 100);
            s
        }
        Err(_) => Settings::default(),
    }
}

pub fn save_settings(app: &AppHandle, settings: &Settings) -> Result<(), String> {
    let path = settings_path(app)?;
    let json = serde_json::to_string_pretty(settings).map_err(|e| e.to_string())?;
    atomic_write(&path, json.as_bytes())
}

fn atomic_write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create directory {}: {e}", parent.display()))?;
    }
    crate::context::atomic_write_private(path, bytes)
}

fn snapshot_folder(root: &Path) -> Result<PathBuf, String> {
    let folder = root.join("snapshots");
    for part in [root, folder.as_path()] {
        match fs::symlink_metadata(part) {
            Ok(meta) if meta.is_dir() => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            _ => return Err("Invalid snapshot directory.".into()),
        }
    }
    Ok(folder)
}

// An archive may also contain manually added files. Only remove our own numbered images.
fn remove_snapshots(root: &Path) -> Result<(), String> {
    use std::io::ErrorKind;
    let folder = snapshot_folder(root)?;
    match fs::read_dir(&folder) {
        Err(e) if e.kind() == ErrorKind::NotFound => {}
        Err(e) => return Err(e.to_string()),
        Ok(entries) => {
            for entry in entries {
                let entry = entry.map_err(|e| e.to_string())?;
                let name = entry.file_name();
                if let Some(index) = name.to_str()
                    .and_then(|n| n.strip_prefix("snap-"))
                    .and_then(|n| n.strip_suffix(".png"))
                    && index.len() >= 3 && index.bytes().all(|b| b.is_ascii_digit())
                    && entry.file_type().map_err(|e| e.to_string())?.is_file()
                {
                    fs::remove_file(entry.path()).map_err(|e| e.to_string())?;
                }
            }
        }
    }
    for path in [folder.as_path(), root] {
        if let Err(e) = fs::remove_dir(path)
            && !matches!(e.kind(), ErrorKind::NotFound | ErrorKind::DirectoryNotEmpty)
        {
            return Err(e.to_string());
        }
    }
    Ok(())
}

pub(crate) fn valid_id(id: &str) -> bool {
    uuid::Uuid::parse_str(id).is_ok_and(|parsed| parsed.to_string() == id)
}

fn render_markdown(session: &SessionRecord, save_transcripts: bool, save_answers: bool) -> String {
    let mut out = String::new();
    out.push_str(&format!("# OpenGlance Session {}\n\n", session.session_id));
    out.push_str(&format!("- Started: `{}`\n", session.started_at.to_rfc3339()));
    if let Some(ended) = session.ended_at {
        out.push_str(&format!("- Ended: `{}`\n", ended.to_rfc3339()));
    }
    if let Some(template) = &session.template {
        out.push_str(&format!("- Template: {}\n",template.name));
        out.push_str(&format!("- Recap sections: {}\n",serde_json::to_string(&template.sections).unwrap_or_default()));
    }
    out.push_str(&format!("- Mode: `{:?}`\n\n", session.mode));

    for gap in &session.recovery_gaps {
        use crate::drafts::DraftGap;
        let warning = match gap {
            DraftGap::Interrupted => "Recovered from the last checkpoint. Later content may be missing.",
            DraftGap::AudioNotRetained => "Audio was not retained in the draft.",
            DraftGap::TranscriptsOmitted => "Transcript omitted by retention settings.",
            DraftGap::AnswersOmitted => "Answers omitted by retention settings.",
            DraftGap::SnapshotsOmitted => "Snapshots omitted by retention settings.",
            DraftGap::SnapshotImagesOmitted => "Snapshot images were not retained.",
            DraftGap::TranscriptionTimeout => "Final transcription timed out.",
        };
        out.push_str(&format!("> {warning}\n\n"));
    }
    if save_transcripts {
        match session.transcription_issue {
            Some(crate::state::TranscriptionIssue::Interrupted) =>
                out.push_str("> Audio input was interrupted. The transcript may be incomplete.\n\n"),
            Some(_) => out.push_str("> Some speech could not be transcribed before the meeting was saved.\n\n"),
            None => {}
        }
    }
    if save_transcripts && !session.segments.is_empty() {
        out.push_str("## Transcript\n\n");
        for seg in &session.segments {
            let speaker = session.speaker_names.get(&seg.segment_id);
            // Keep the input prefix and speech intact for Markdown-only review.
            let live = matches!(seg.channel.as_str(), "microphone" | "system_audio");
            let source = if live { &seg.channel } else { speaker.unwrap_or(&seg.channel) };
            let label = speaker.filter(|_| live).map(|name| format!(" · {name}")).unwrap_or_default();
            out.push_str(&format!(
                "- **[{}]** ({}{}): {}\n",
                source,
                seg.timestamp.format("%H:%M:%S"),
                label,
                seg.text
            ));
        }
        out.push('\n');
    }

    if !session.snapshots.is_empty() {
        out.push_str("## Snapshots\n\n");
        for snap in &session.snapshots {
            out.push_str(&format!(
                "### Snapshot {} ({} · {})\n\n",
                snap.captured_at.format("%H:%M:%S"),
                snap.app_name,
                snap.window_title
            ));
            out.push_str(&format!("- Snapshot ID: `{}`\n", snap.snapshot_id));
            out.push_str(&format!("- Captured: `{}`\n", snap.captured_at.to_rfc3339()));
            out.push_str(&format!("- Source: `{} — {}`\n", snap.app_name, snap.window_title));
            if let Some(rel) = &snap.image_rel_path {
                out.push_str(&format!("- Image: `{rel}`\n"));
            }
            out.push_str(&format!(
                "- Provider: `{}` / `{}` · Status: `{:?}`\n",
                snap.provider_label, snap.model, snap.status
            ));
            if save_answers && !snap.question.is_empty() {
                out.push_str(&format!("- Question: {}\n\n", snap.question));
            } else {
                out.push('\n');
            }
            if save_answers && !snap.observations.is_empty() {
                out.push_str(&snap.observations);
                out.push_str("\n\n");
            }
            if save_answers && let Some(err) = &snap.error {
                out.push_str(&format!("> Error: {err}\n\n"));
            }
        }
    }

    if save_answers && !session.answers.is_empty() {
        out.push_str("## Answers\n\n");
        for ans in &session.answers {
            out.push_str(&format!("### Q: {}\n\n", ans.question));
            out.push_str(&format!(
                "- Provider: `{}` / `{}` · Status: `{:?}`\n\n",
                ans.provider_label, ans.model, ans.status
            ));
            if let Some(src) = &ans.snapshot_source_label {
                out.push_str(&format!("- Snapshot source: `{src}`\n"));
            }
            if let Some(rel) = &ans.snapshot_archived_path {
                out.push_str(&format!("- Snapshot archive: `{rel}`\n"));
            }
            if !ans.content.is_empty() {
                out.push_str(&ans.content);
                out.push_str("\n\n");
            }
            if let Some(err) = &ans.error {
                out.push_str(&format!("> Error: {err}\n\n"));
            }
        }
    }
    out
}

pub fn persist_session(
    app: &AppHandle,
    session: &SessionRecord,
    settings: &Settings,
    snapshot_blobs: &HashMap<String, Vec<u8>>,
) -> (ArchiveOutcome, HashMap<String, (Option<String>, Option<String>)>) {
    let dir = match sessions_dir(app) {
        Ok(d) => d,
        Err(err) => {
            return (
                ArchiveOutcome {
                    series_id: None, series_link_failed: false, audio_failed: false,
                    transcription_issue: None,
                    status: ArchiveStatus::Failed,
                    session_id: session.session_id.clone(),
                    local_path: None,
                    mirror_path: None,
                    message: err.clone(),
                    mirror_copied: false,
                    mirror_excluded_snapshots: false,
                    mirror_error: None,
                    snapshot_error: None,
                    missing_format: false,
                    local_write_error: Some(err),
                },
                HashMap::new(),
            );
        }
    };

    persist_session_in_dir(&dir, session, settings, snapshot_blobs)
}

pub fn persist_session_in_dir(
    dir: &Path,
    session: &SessionRecord,
    settings: &Settings,
    snapshot_blobs: &HashMap<String, Vec<u8>>,
) -> (ArchiveOutcome, HashMap<String, (Option<String>, Option<String>)>) {
    write_session(dir, session, settings, snapshot_blobs, None)
}

pub(crate) fn persist_checkpoint(
    dir: &Path,
    session: &SessionRecord,
    settings: &Settings,
    checkpoint: DateTime<Utc>,
) -> ArchiveOutcome {
    write_session(dir, session, settings, &HashMap::new(), Some(checkpoint)).0
}

// A save can finish before the app gets to remove its draft. Check both formats
// before writing either, even if the user has since changed export formats.
fn recovery_conflicts(
    dir: &Path,
    stem: &str,
    record: &SessionRecord,
    settings: &Settings,
    checkpoint: DateTime<Utc>,
) -> std::io::Result<bool> {
    let changed = |path: &Path| match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_file() => meta.modified().map(|t| DateTime::<Utc>::from(t) >= checkpoint),
        Ok(_) => Err(std::io::Error::other("Expected a regular archive file.")),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
    };
    let json = dir.join(format!("{stem}.json"));
    let md = dir.join(format!("{stem}.md"));
    // A failed private note write may have already saved this exact checkpoint.
    // Compare structured data so speaker map ordering cannot prevent a retry.
    if changed(&json)? {
        let saved: serde_json::Value = serde_json::from_slice(&fs::read(&json)?)?;
        if saved != serde_json::to_value(record)? {
            return Ok(true);
        }
    }
    if changed(&md)? && fs::read_to_string(&md)?
        != render_markdown(record, settings.save_transcripts, settings.save_answers)
    {
        return Ok(true);
    }
    let notes = dir.join(format!("{}.annotations", record.session_id));
    Ok(!record.annotations.is_empty() && changed(&notes)?)
}

fn write_session(
    dir: &Path,
    session: &SessionRecord,
    settings: &Settings,
    snapshot_blobs: &HashMap<String, Vec<u8>>,
    checkpoint: Option<DateTime<Utc>>,
) -> (ArchiveOutcome, HashMap<String, (Option<String>, Option<String>)>) {
    let missing_format = !settings.export_json && !settings.export_markdown;
    let ephemeral = session.template.as_ref().is_some_and(|t| t.ephemeral);
    if ephemeral || missing_format || !valid_id(&session.session_id) {
        let message = if ephemeral {
            "This meeting is live only."
        } else if missing_format {
            "Enable at least one save format (JSON or Markdown) in Archive & Privacy."
        } else {
            "Invalid session ID."
        };
        return (
            ArchiveOutcome {
                series_id: None, series_link_failed: false, audio_failed: false,
                transcription_issue: None,
                status: ArchiveStatus::Failed,
                session_id: session.session_id.clone(),
                local_path: None,
                mirror_path: None,
                message: message.into(),
                mirror_copied: false,
                mirror_excluded_snapshots: false,
                mirror_error: None,
                snapshot_error: None,
                missing_format,
                local_write_error: (!missing_format).then(|| message.into()),
            },
            HashMap::new(),
        );
    }

    let mut filtered = session.clone();
    if !settings.save_transcripts {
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
        filtered.answers.clear();
        for snap in &mut filtered.snapshots {
            snap.question.clear();
            snap.observations.clear();
            snap.answer_id = None;
            snap.request_id = None;
            snap.error = None;
        }
    }

    let stem = format!(
        "session-{}-{}",
        filtered.started_at.format("%Y%m%d-%H%M%S"),
        filtered.session_id
    );

    let mut partial_failure = filtered.transcription_issue.is_some();
    let mut snapshot_note = String::new();
    let mut snapshot_error: Option<String> = None;
    let mut archived_updates: HashMap<String, (Option<String>, Option<String>)> = HashMap::new();
    let mut newly_written_images: Vec<PathBuf> = Vec::new();
    let mut cleanup_stale_snapshot_dirs = false;

    if settings.snapshot_archive_mode == SnapshotArchiveMode::Disabled {
        filtered.snapshots.clear();
        filtered.answers.retain(|ans| ans.snapshot_id.is_none());
        cleanup_stale_snapshot_dirs = true;
    } else if !filtered.snapshots.is_empty() {
        if settings.snapshot_archive_mode == SnapshotArchiveMode::SummaryOnly {
            cleanup_stale_snapshot_dirs = true;
        }
        let mut seq = 1usize;
        let mut image_failed = Vec::new();
        for snap in &mut filtered.snapshots {
            if settings.snapshot_archive_mode == SnapshotArchiveMode::ImageAndSummary {
                let name = format!("snap-{seq:03}.png");
                let rel = format!("{stem}/snapshots/{name}");
                seq += 1;
                let write = snapshot_folder(&dir.join(&stem)).and_then(|folder| {
                    let target = folder.join(name);
                    let existing = match fs::symlink_metadata(&target) {
                        Ok(meta) if meta.is_file() => true,
                        Err(e) if e.kind() == std::io::ErrorKind::NotFound => false,
                        _ => return Err("Invalid snapshot file.".into()),
                    };
                    if let Some(bytes) = snapshot_blobs.get(&snap.snapshot_id) {
                        atomic_write(&target, bytes)?;
                        if !existing {
                            newly_written_images.push(target);
                        }
                    } else if !existing || snap.image_rel_path.as_deref() != Some(&rel) {
                        return Err("Snapshot image data missing.".into());
                    }
                    Ok(())
                });
                if let Err(err) = write {
                    partial_failure = true;
                    snapshot_note = format!(" Snapshot image write failed: {err}");
                    snapshot_error = Some(err);
                    snap.image_rel_path = None;
                    snap.archived = false;
                    snap.archived_path = None;
                    image_failed.push(snap.snapshot_id.clone());
                } else {
                    snap.image_rel_path = Some(rel.clone());
                    snap.archived = true;
                    snap.archived_path = Some(rel.clone());
                    archived_updates.insert(snap.snapshot_id.clone(), (Some(rel.clone()), Some(rel)));
                }
            } else {
                let fallback_rel = if settings.export_json {
                    format!("{stem}.json")
                } else {
                    format!("{stem}.md")
                };
                snap.image_rel_path = None;
                snap.archived = true;
                snap.archived_path = Some(fallback_rel.clone());
                archived_updates.insert(snap.snapshot_id.clone(), (None, Some(fallback_rel)));
            }
        }
        for ans in &mut filtered.answers {
            if let Some(sid) = &ans.snapshot_id {
                if let Some((_, arch_path)) = archived_updates.get(sid) {
                    ans.snapshot_archived_path = arch_path.clone();
                } else if image_failed.contains(sid) {
                    ans.snapshot_archived_path = None;
                }
            }
        }
    }

    // Recovery never writes snapshot images, so the filtered record is ready
    // for comparison here and no files have been changed yet.
    if let Some(at) = checkpoint
        && recovery_conflicts(dir, &stem, &filtered, settings, at).unwrap_or(true)
    {
        return (ArchiveOutcome {
            series_id: None, series_link_failed: false, audio_failed: false,
            transcription_issue: None, status: ArchiveStatus::Failed,
            session_id: session.session_id.clone(), local_path: None, mirror_path: None,
            message: "The local archive may have changed since this checkpoint.".into(),
            mirror_copied: false, mirror_excluded_snapshots: false, mirror_error: None,
            snapshot_error: None, missing_format: false, local_write_error: Some("archive_conflict".into()),
        }, HashMap::new());
    }

    let mut local_saved: Option<PathBuf> = None;
    let mut local_written_names: Vec<String> = Vec::new();
    let mut local_write_error: Option<String> = None;

    if settings.export_json {
        let bytes = match serde_json::to_vec_pretty(&filtered) {
            Ok(b) => b,
            Err(err) => {
                for img_path in &newly_written_images {
                    let _ = fs::remove_file(img_path);
                }
                let msg = format!("Failed to serialize session JSON: {err}");
                return (
                    ArchiveOutcome {
                        series_id: None, series_link_failed: false, audio_failed: false,
                        transcription_issue: None,
                        status: ArchiveStatus::Failed,
                        session_id: session.session_id.clone(),
                        local_path: None,
                        mirror_path: None,
                        message: msg.clone(),
                        mirror_copied: false,
                        mirror_excluded_snapshots: false,
                        mirror_error: None,
                        snapshot_error,
                        missing_format: false,
                        local_write_error: Some(msg),
                    },
                    HashMap::new(),
                );
            }
        };
        let name = format!("{stem}.json");
        let path = dir.join(&name);
        if let Err(err) = atomic_write(&path, &bytes) {
            for img_path in &newly_written_images {
                let _ = fs::remove_file(img_path);
            }
            return (
                ArchiveOutcome {
                    series_id: None, series_link_failed: false, audio_failed: false,
                    transcription_issue: None,
                    status: ArchiveStatus::Failed,
                    session_id: session.session_id.clone(),
                    local_path: None,
                    mirror_path: None,
                    message: err.clone(),
                    mirror_copied: false,
                    mirror_excluded_snapshots: false,
                    mirror_error: None,
                    snapshot_error,
                    missing_format: false,
                    local_write_error: Some(err),
                },
                HashMap::new(),
            );
        }
        local_saved = Some(path);
        local_written_names.push(name);
    }

    if settings.export_markdown {
        let md = render_markdown(&filtered, settings.save_transcripts, settings.save_answers);
        let bytes = md.into_bytes();
        let name = format!("{stem}.md");
        let path = dir.join(&name);
        if let Err(err) = atomic_write(&path, &bytes) {
            if local_saved.is_none() {
                for img_path in &newly_written_images {
                    let _ = fs::remove_file(img_path);
                }
                return (
                    ArchiveOutcome {
                        series_id: None, series_link_failed: false, audio_failed: false,
                        transcription_issue: None,
                        status: ArchiveStatus::Failed,
                        session_id: session.session_id.clone(),
                        local_path: None,
                        mirror_path: None,
                        message: err.clone(),
                        mirror_copied: false,
                        mirror_excluded_snapshots: false,
                        mirror_error: None,
                        snapshot_error,
                        missing_format: false,
                        local_write_error: Some(err),
                    },
                    HashMap::new(),
                );
            }
            partial_failure = true;
            local_write_error = Some(err);
        } else {
            if local_saved.is_none() {
                local_saved = Some(path);
            }
            local_written_names.push(name);
        }
    }

    // Keep the live session available for retry if its private attachment failed.
    if !session.annotations.is_empty()
        && crate::annotations::save(dir, &session.session_id, &session.annotations).is_err()
    {
        let error = "Private notes could not be saved. Retry saving the meeting.".to_string();
        return (ArchiveOutcome {
            series_id: None, series_link_failed: false, audio_failed: false,
            transcription_issue: filtered.transcription_issue, status: ArchiveStatus::Failed,
            session_id: session.session_id.clone(),
            local_path: local_saved.map(|p| p.to_string_lossy().to_string()),
            mirror_path: None, message: error.clone(), mirror_copied: false,
            mirror_excluded_snapshots: false, mirror_error: None, snapshot_error,
            missing_format: false, local_write_error: Some("private_notes".into()),
        }, HashMap::new());
    }

    // Only remove stale snapshot attachments after local session files are safely written.
    if cleanup_stale_snapshot_dirs && local_saved.is_some() && local_write_error.is_none()
        && let Err(err) = remove_snapshots(&dir.join(&stem))
    {
        partial_failure = true;
        snapshot_error = Some(format!("Failed to remove old snapshot images: {err}"));
        snapshot_note = format!(" Failed to remove old snapshot images: {err}");
    }

    let mut mirror_status_note = String::new();
    let mut mirror_out: Option<String> = None;
    let mut mirror_copied = false;
    let mut mirror_excluded_snapshots = false;
    let mut mirror_error: Option<String> = None;

    // Exclude screenshots and snapshot-derived records from mirror folders by default.
    if let Some(mirror_raw) = settings.mirror_folder.as_deref() {
        let trimmed = mirror_raw.trim();
        if !trimmed.is_empty() {
            let mirror_dir = PathBuf::from(trimmed);
            let same_dir = mirror_dir.exists()
                && fs::canonicalize(&mirror_dir)
                    .ok()
                    .zip(fs::canonicalize(dir).ok())
                    .is_some_and(|(m, d)| m == d);
            if !mirror_dir.exists() {
                partial_failure = true;
                mirror_status_note = " Mirror folder is missing or unmounted.".into();
                mirror_error = Some("Mirror folder is missing or unmounted.".into());
            } else if same_dir {
                partial_failure = true;
                let msg = "Mirror folder cannot match the internal sessions directory.";
                mirror_status_note = format!(" {msg}");
                mirror_error = Some(msg.into());
            } else {
                let mut mirror_filtered = filtered.clone();
                let had_snapshots = !mirror_filtered.snapshots.is_empty()
                    || mirror_filtered.answers.iter().any(|a| a.snapshot_id.is_some());
                mirror_filtered.snapshots.clear();
                mirror_filtered.answers.retain(|a| a.snapshot_id.is_none());

                let mut mirror_failed = false;
                for name in &local_written_names {
                    let bytes = if name.ends_with(".json") {
                        match serde_json::to_vec_pretty(&mirror_filtered) {
                            Ok(b) => b,
                            Err(err) => {
                                partial_failure = true;
                                mirror_failed = true;
                                mirror_error = Some(format!("Mirror serialization failed: {err}"));
                                mirror_status_note = format!(" Mirror serialization failed: {err}");
                                break;
                            }
                        }
                    } else {
                        render_markdown(
                            &mirror_filtered,
                            settings.save_transcripts,
                            settings.save_answers,
                        )
                        .into_bytes()
                    };
                    if let Err(err) = atomic_write(&mirror_dir.join(name), &bytes) {
                        partial_failure = true;
                        mirror_failed = true;
                        mirror_error = Some(format!("Mirror copy failed: {err}"));
                        mirror_status_note = format!(" Mirror copy failed: {err}");
                        break;
                    }
                }
                if !mirror_failed {
                    mirror_copied = true;
                    mirror_excluded_snapshots = had_snapshots;
                    mirror_out = Some(mirror_dir.to_string_lossy().to_string());
                    mirror_status_note = if had_snapshots {
                        " Copied transcript & text-only answers to mirror folder (snapshots excluded; remote cloud sync is not verified).".into()
                    } else {
                        " Copied to mirror folder (local write confirmed; remote cloud sync is not verified).".into()
                    };
                }
            }
        }
    }

    let local_note = if let Some(ref err) = local_write_error {
        format!(" Markdown write failed: {err}")
    } else {
        String::new()
    };

    (
        ArchiveOutcome {
            series_id: None, series_link_failed: false, audio_failed: false,
            transcription_issue: filtered.transcription_issue,
            status: if partial_failure {
                ArchiveStatus::PartialFailure
            } else {
                ArchiveStatus::Saved
            },
            session_id: session.session_id.clone(),
            local_path: local_saved.map(|p| p.to_string_lossy().to_string()),
            mirror_path: mirror_out,
            message: format!(
                "Saved to app data directory.{snapshot_note}{local_note}{mirror_status_note}"
            ),
            mirror_copied,
            mirror_excluded_snapshots,
            mirror_error,
            snapshot_error,
            missing_format: false,
            local_write_error,
        },
        archived_updates,
    )
}

fn parse_markdown_summary(raw: &str) -> Option<SessionSummary> {
    let mut lines = raw.lines();
    let first = lines.next()?.trim();
    let session_id = first.strip_prefix("# OpenGlance Session ")?.trim().to_string();
    if !valid_id(&session_id) {
        return None;
    }
    let mut started_at: Option<DateTime<Utc>> = None;
    let mut ended_at: Option<DateTime<Utc>> = None;
    let mut mode = ModelMode::Local;
    let mut segment_count = 0usize;
    let mut answer_count = 0usize;
    let mut snapshot_count = 0usize;

    let mut section = None;
    for line in lines {
        let trimmed = line.trim();
        if let Some(title) = trimmed.strip_prefix("## ") {
            section = Some(title);
            continue;
        }
        if let Some(title) = section {
            match title {
                "Transcript" if trimmed.starts_with("- **[") => segment_count += 1,
                "Answers" if trimmed.starts_with("### Q:") => answer_count += 1,
                "Snapshots" if trimmed.starts_with("### Snapshot ") => snapshot_count += 1,
                _ => {}
            }
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("- Started: `") {
            if let Some(ts) = rest.strip_suffix('`') {
                started_at = DateTime::parse_from_rfc3339(ts)
                    .ok()
                    .map(|dt| dt.with_timezone(&Utc));
            }
        } else if let Some(rest) = trimmed.strip_prefix("- Ended: `") {
            if let Some(ts) = rest.strip_suffix('`') {
                ended_at = DateTime::parse_from_rfc3339(ts)
                    .ok()
                    .map(|dt| dt.with_timezone(&Utc));
            }
        } else if let Some(rest) = trimmed.strip_prefix("- Mode: `") {
            if let Some(m) = rest.strip_suffix('`') {
                mode = match m {
                    "Cloud" | "cloud" => ModelMode::Cloud,
                    "Hybrid" | "hybrid" => ModelMode::Hybrid,
                    _ => ModelMode::Local,
                };
            }
        }
    }

    Some(SessionSummary {
        session_id,
        started_at: started_at?,
        ended_at,
        mode,
        segment_count,
        answer_count,
        snapshot_count,
    })
}

pub fn list_sessions(app: &AppHandle) -> Result<Vec<SessionSummary>, String> {
    let dir = sessions_dir(app)?;
    list_sessions_in_dir(&dir)
}

#[derive(serde::Serialize)]
#[serde(tag = "format", content = "data", rename_all = "lowercase")]
pub enum SavedDetail {
    Json(SessionRecord),
    Markdown(String),
}

pub(crate) fn read_session_in_dir(dir: &Path, session_id: &str) -> Result<SavedDetail, String> {
    if !valid_id(session_id) { return Err("Invalid session ID.".into()); }
    let mut result = None;
    visit_sessions(dir, |name| name.contains(&session_id[..8]), |summary, detail| {
        if summary.session_id == session_id {
            result = Some(detail);
        }
    })?;
    result.ok_or_else(|| "Saved session unavailable.".to_string())
}

// Only use files discovered in the local archive. A filename prefix is not an ID.
pub(crate) fn visit_sessions(
    dir: &Path,
    include: impl Fn(&str) -> bool,
    mut visit: impl FnMut(SessionSummary, SavedDetail),
) -> Result<(), String> {
    let mut pairs = HashMap::<PathBuf, [Option<std::time::SystemTime>; 2]>::new();
    for entry in fs::read_dir(dir).map_err(|e| e.to_string())?.flatten() {
        if !entry.file_type().is_ok_and(|t| t.is_file()) {
            continue;
        }
        let path = entry.path();
        let idx = match path.extension().and_then(|s| s.to_str()) {
            Some("json") => 0,
            Some("md") => 1,
            _ => continue,
        };
        if !include(&entry.file_name().to_string_lossy()) {
            continue;
        }
        let stamp = entry.metadata().and_then(|m| m.modified()).unwrap_or(std::time::UNIX_EPOCH);
        pairs.entry(path.with_extension("json")).or_default()[idx] = Some(stamp);
    }
    // Visit older duplicate exports first so both the list and detail use the newest.
    let mut pairs: Vec<_> = pairs.into_iter().collect();
    pairs.sort_unstable_by(|(pa, a), (pb, b)| a.iter().max().cmp(&b.iter().max()).then(pa.cmp(pb)));
    for (path, [json_time, md_time]) in pairs {
        let json = json_time.and_then(|_| fs::read(&path).ok())
            .and_then(|bytes| serde_json::from_slice::<SessionRecord>(&bytes).ok())
            .filter(|rec| valid_id(&rec.session_id));
        // A newer Markdown-only save may exclude previously exported content.
        if (json.is_none() || md_time >= json_time)
            && let Some(raw) = md_time.and_then(|_| fs::read_to_string(path.with_extension("md")).ok())
            && let Some(summary) = parse_markdown_summary(&raw)
            && !json.as_ref().is_some_and(|s| s.session_id == summary.session_id && render_markdown(s, true, true) == raw)
        {
            let same = json.as_ref().is_some_and(|s| s.session_id == summary.session_id);
            visit(summary, SavedDetail::Markdown(raw));
            if same { continue; }
        }
        if let Some(session) = json {
            visit(SessionSummary {
                session_id: session.session_id.clone(),
                started_at: session.started_at,
                ended_at: session.ended_at,
                mode: session.mode.clone(),
                segment_count: session.segments.len(),
                answer_count: session.answers.len(),
                snapshot_count: session.snapshots.len(),
            }, SavedDetail::Json(session));
        }
    }
    Ok(())
}

fn list_sessions_in_dir(dir: &Path) -> Result<Vec<SessionSummary>, String> {
    let mut by_id = HashMap::new();
    visit_sessions(dir, |_| true, |summary, _| {
        by_id.insert(summary.session_id.clone(), summary);
    })?;
    let mut items: Vec<SessionSummary> = by_id.into_values().collect();
    items.sort_by(|a, b| b.started_at.cmp(&a.started_at).then(a.session_id.cmp(&b.session_id)));
    Ok(items)
}

pub(crate) fn update_saved_session_in_dir(
    dir: &Path,
    session_id: &str,
    edit: impl FnOnce(&mut SessionRecord) -> Result<(), String>,
) -> Result<(SessionRecord, Option<String>), String> {
    if !valid_id(session_id) {
        return Err("Invalid session ID.".into());
    }
    let mut json_path: Option<PathBuf> = None;
    let mut md_path: Option<PathBuf> = None;
    for entry in fs::read_dir(dir).map_err(|e| e.to_string())?.flatten() {
        if !entry.file_type().is_ok_and(|t| t.is_file()) {
            continue;
        }
        let path = entry.path();
        let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else { continue };
        if !stem.contains(&session_id[..8]) {
            continue;
        }
        match path.extension().and_then(|s| s.to_str()) {
            Some("json") => {
                if let Ok(bytes) = fs::read(&path)
                    && let Ok(rec) = serde_json::from_slice::<SessionRecord>(&bytes)
                    && rec.session_id == session_id
                {
                    json_path = Some(path);
                }
            }
            Some("md") => {
                if let Ok(text) = fs::read_to_string(&path)
                    && text.lines().next().is_some_and(|l| l.trim() == format!("# OpenGlance Session {session_id}"))
                {
                    md_path = Some(path);
                }
            }
            _ => {}
        }
    }
    let target = json_path.ok_or_else(|| "Saved JSON session unavailable.".to_string())?;
    let raw = fs::read(&target).map_err(|e| e.to_string())?;
    let mut record: SessionRecord = serde_json::from_slice(&raw).map_err(|e| e.to_string())?;
    edit(&mut record)?;
    let bytes = serde_json::to_vec_pretty(&record).map_err(|e| e.to_string())?;
    atomic_write(&target, &bytes)?;
    let markdown_error = if let Some(md_file) = md_path {
        let md = render_markdown(&record, !record.segments.is_empty(), !record.answers.is_empty());
        atomic_write(&md_file, md.as_bytes()).err()
    } else {
        None
    };
    Ok((record, markdown_error))
}

pub fn delete_session(app: &AppHandle, session_id: &str) -> Result<bool, String> {
    let trimmed = session_id.trim();
    if trimmed.is_empty() || trimmed.contains('/') || trimmed.contains('\\') {
        return Err("Invalid session ID.".into());
    }
    let dir = sessions_dir(app)?;
    delete_session_in_dir(&dir, trimmed)
}

pub(crate) fn delete_session_in_dir(dir: &Path, session_id: &str) -> Result<bool, String> {
    if !valid_id(session_id) { return Err("Invalid session ID.".into()); }
    let mut matched_files: Vec<PathBuf> = Vec::new();
    let mut matched_dirs = Vec::new();
    let entries = fs::read_dir(dir).map_err(|e| e.to_string())?;
    for entry in entries {
        let entry = entry.map_err(|e| e.to_string())?;
        if !entry.file_type().map_err(|e| e.to_string())?.is_file() {
            continue;
        }
        let path = entry.path();
        let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else { continue };
        if !stem.contains(&session_id[..8]) {
            continue;
        }
        let matches = match path.extension().and_then(|s| s.to_str()) {
            Some("json") => serde_json::from_slice::<SessionRecord>(
                &fs::read(&path).map_err(|e| e.to_string())?,
            ).is_ok_and(|rec| rec.session_id == session_id),
            Some("md") => fs::read_to_string(&path).map_err(|e| e.to_string())?
                .lines().next().is_some_and(|line| line.trim() == format!("# OpenGlance Session {session_id}")),
            _ => false,
        };
        if matches {
            if stem.starts_with("session-")
                && (stem.ends_with(session_id) || stem.ends_with(&session_id[..8]))
            {
                matched_dirs.push(dir.join(stem));
            }
            matched_files.push(path);
        }
    }

    if matched_files.is_empty() {
        return Ok(false);
    }
    // Resolve any index I/O errors before removing meeting content.
    crate::series::forget(dir, session_id)?;
    // Keep the record available for retry if image removal fails.
    matched_dirs.sort();
    matched_dirs.dedup();
    for target_dir in matched_dirs {
        remove_snapshots(&target_dir)?;
    }
    crate::playback::remove(dir, session_id)?;
    crate::annotations::remove_with(dir, session_id, || {
        crate::review::remove(dir, session_id)?;
        for target in matched_files {
            fs::remove_file(&target).map_err(|e| e.to_string())?;
        }
        Ok(())
    })?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{AiRequestStatus, AnswerRecord, SnapshotRecord, TranscriptSegment};

    #[test]
    fn archive_preserves_original_speech_without_modifying_glossary_display() {
        let dir = std::env::temp_dir().join(format!("og-speech-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let mut rec = SessionRecord::new(ModelMode::Local);
        rec.segments.push(TranscriptSegment {
            segment_id: "one".into(), channel: "microphone".into(),
            text: "OpenGlance".into(), timestamp: rec.started_at,
        });
        rec.original_speech.insert("one".into(), "Open Glans".into());
        let settings = Settings { export_json:true, export_markdown:true, save_transcripts:true, ..Default::default() };
        let (out, _) = persist_session_in_dir(&dir, &rec, &settings, &HashMap::new());
        assert_eq!(out.status, ArchiveStatus::Saved);
        assert_eq!(rec.segments[0].text, "OpenGlance");
        for file in fs::read_dir(&dir).unwrap().flatten() {
            let path=file.path();
            if matches!(path.extension().and_then(|s| s.to_str()),Some("json"|"md")) {
                let text=fs::read_to_string(path).unwrap();
                assert!(text.contains("Open Glans") && !text.contains("originalSpeech"));
            }
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn same_second_same_prefix_sessions_remain_independent() {
        let dir = std::env::temp_dir().join(format!("og-pair-{}", uuid::Uuid::new_v4()));
        let mirror = dir.join("mirror");
        fs::create_dir_all(&mirror).unwrap();
        let mut a = SessionRecord::new(ModelMode::Local);
        a.session_id = "12345678-aaaa-bbbb-cccc-000000000001".into();
        let mut b = a.clone();
        b.session_id = "12345678-aaaa-bbbb-cccc-000000000002".into();
        for (rec, label) in [(&mut a, "First"), (&mut b, "Second")] {
            rec.segments.push(TranscriptSegment {
                segment_id: "seg".into(), channel: "microphone".into(),
                text: label.into(), timestamp: rec.started_at,
            });
        }
        let settings = Settings {
            export_json: true, export_markdown: true, save_transcripts: true,
            mirror_folder: Some(mirror.to_string_lossy().into_owned()),
            ..Default::default()
        };
        for rec in [&a, &b, &a] {
            let (out, _) = persist_session_in_dir(&dir, rec, &settings, &HashMap::new());
            assert_eq!(out.status, ArchiveStatus::Saved);
        }
        for base in [&dir, &mirror] {
            assert_eq!(list_sessions_in_dir(base).unwrap().len(), 2);
            for rec in [&a, &b] {
                let SavedDetail::Json(saved) = read_session_in_dir(base, &rec.session_id).unwrap() else {panic!()};
                assert_eq!(saved.segments[0].text, rec.segments[0].text);
            }
        }
        assert!(delete_session_in_dir(&dir, &a.session_id).unwrap());
        assert!(read_session_in_dir(&dir, &a.session_id).is_err());
        assert!(read_session_in_dir(&dir, &b.session_id).is_ok());
        assert!(read_session_in_dir(&mirror, &a.session_id).is_ok());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn damaged_series_index_does_not_block_meeting_erasure() {
        let dir = std::env::temp_dir().join(format!("og-index-{}", uuid::Uuid::new_v4()));
        let rec = SessionRecord::new(ModelMode::Local);
        let settings = Settings { export_json: true, ..Default::default() };
        let (out, _) = persist_session_in_dir(&dir, &rec, &settings, &HashMap::new());
        let file = PathBuf::from(out.local_path.unwrap());
        let review = dir.join(format!("{}.review", rec.session_id));
        let images = file.with_extension("").join("snapshots");
        fs::create_dir_all(&images).unwrap();
        fs::write(images.join("snap-001.png"), b"fixture").unwrap();
        fs::write(&review, b"fixture").unwrap();
        let index = dir.join(".meeting-series");
        fs::write(&index, b"{broken").unwrap();
        assert!(delete_session_in_dir(&dir, &rec.session_id).unwrap());
        assert!(!file.exists() && !review.exists() && !images.join("snap-001.png").exists());
        assert_eq!(fs::read(index).unwrap(), b"{broken");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn deleting_a_meeting_keeps_unrelated_attachment_files() {
        let dir = std::env::temp_dir().join(format!("og-keep-{}", uuid::Uuid::new_v4()));
        let rec = SessionRecord::new(ModelMode::Local);
        let settings = Settings { export_json: true, ..Default::default() };
        let (out, _) = persist_session_in_dir(&dir, &rec, &settings, &HashMap::new());
        let folder = PathBuf::from(out.local_path.unwrap()).with_extension("");
        let images = folder.join("snapshots");
        fs::create_dir_all(&images).unwrap();
        fs::write(folder.join("user.txt"), b"keep").unwrap();
        fs::write(images.join("custom.png"), b"keep").unwrap();
        fs::write(images.join("snap-001.png"), b"fixture").unwrap();
        assert!(delete_session_in_dir(&dir, &rec.session_id).unwrap());
        assert!(!images.join("snap-001.png").exists());
        assert!(images.join("custom.png").exists());
        assert!(folder.join("user.txt").exists());
        fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn archive_writes_private_files_and_leaves_existing_temp_files_alone() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("og-private-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join("record.json");
        let temp = dir.join("record.json.tmp");
        fs::write(&temp, b"keep").unwrap();
        for text in [b"old", b"new"] {
            atomic_write(&file, text).unwrap();
            assert_eq!(fs::read(&file).unwrap(), text);
            assert_eq!(fs::read(&temp).unwrap(), b"keep");
            assert_eq!(file.metadata().unwrap().permissions().mode() & 0o777, 0o600);
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn deletes_only_matching_full_session_id() {
        let dir = std::env::temp_dir().join(format!("og-arch-test-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let mut s1 = SessionRecord::new(ModelMode::Local);
        s1.session_id = "12345678-aaaa-bbbb-cccc-000000000001".into();
        let mut s2 = SessionRecord::new(ModelMode::Local);
        s2.session_id = "12345678-aaaa-bbbb-cccc-000000000002".into();

        let p1 = dir.join("session-1-12345678.json");
        let m1 = dir.join("session-1-12345678.md");
        let p2 = dir.join("session-2-12345678.json");
        let m2 = dir.join("session-2-12345678.md");
        atomic_write(&p1, serde_json::to_vec(&s1).unwrap().as_slice()).unwrap();
        atomic_write(&m1, render_markdown(&s1, true, true).as_bytes()).unwrap();
        atomic_write(&p2, serde_json::to_vec(&s2).unwrap().as_slice()).unwrap();
        atomic_write(&m2, render_markdown(&s2, true, true).as_bytes()).unwrap();
        assert!(matches!(read_session_in_dir(&dir, &s2.session_id), Ok(SavedDetail::Json(s)) if s.session_id == s2.session_id));
        assert!(read_session_in_dir(&dir, "12345678").is_err());
        assert!(read_session_in_dir(&dir, "../bad").is_err());
        assert!(read_session_in_dir(&dir, "12345678-aaaa-bbbb-cccc-000000000003").is_err());

        assert!(delete_session_in_dir(&dir, &s1.session_id).unwrap());
        assert!(!p1.exists() && !m1.exists());
        assert!(p2.exists() && m2.exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn live_labels_leave_markdown_speech_and_source_intact() {
        let mut session = SessionRecord::new(ModelMode::Local);
        session.segments.push(TranscriptSegment {
            segment_id: "seg".into(), channel: "microphone".into(),
            text: "Example".into(), timestamp: session.started_at,
        });
        session.speaker_names.insert("seg".into(), "Speaker 2".into());
        let md = render_markdown(&session, true, false);
        assert!(md.contains("- **[microphone]** ("));
        assert!(md.contains(" · Speaker 2): Example\n"));
        assert!(!render_markdown(&session, false, false).contains("Speaker 2"));
    }

    #[test]
    fn invalid_id_never_creates_a_file_and_markdown_body_cannot_replace_the_header() {
        let dir = std::env::temp_dir().join(format!("og-invalid-{}", uuid::Uuid::new_v4()));
        let mut rec = SessionRecord::new(ModelMode::Local);
        let mut md = render_markdown(&rec, true, true);
        md.push_str("## Answers\n\n### Q: Mock\n\n- Mode: `Cloud`\n- Started: `bad date`\n");
        let summary = parse_markdown_summary(&md).unwrap();
        assert_eq!(summary.mode, ModelMode::Local);
        assert_eq!(summary.answer_count, 1);
        rec.session_id = "../../not-valid".into();
        let (result, _) = persist_session_in_dir(&dir, &rec, &Settings::default(), &HashMap::new());
        assert_eq!(result.status, ArchiveStatus::Failed);
        assert!(!result.missing_format && !dir.exists());
    }

    #[test]
    fn newer_markdown_and_symlink_isolation() {
        let dir = std::env::temp_dir().join(format!("og-reopen-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let mut session = SessionRecord::new(ModelMode::Local);
        let prefix = &session.session_id[..8];
        let path = dir.join(format!("session-export-{prefix}.json"));
        session.segments.push(TranscriptSegment {
            segment_id: "a".into(),
            channel: "microphone".into(),
            text: "excluded test content".into(),
            timestamp: Utc::now(),
        });
        atomic_write(&path, &serde_json::to_vec(&session).unwrap()).unwrap();
        let md = path.with_extension("md");
        atomic_write(&md, render_markdown(&session, false, false).as_bytes()).unwrap();
        assert!(matches!(read_session_in_dir(&dir, &session.session_id), Ok(SavedDetail::Markdown(raw)) if !raw.contains("excluded test content")));
        assert_eq!(list_sessions_in_dir(&dir).unwrap()[0].segment_count, 0);
        #[cfg(unix)]
        {
            let original = dir.join("other.data");
            fs::rename(&path, &original).unwrap();
            fs::remove_file(&md).unwrap();
            std::os::unix::fs::symlink(&original, &path).unwrap();
            assert!(read_session_in_dir(&dir, &session.session_id).is_err());
            assert!(list_sessions_in_dir(&dir).unwrap().is_empty());
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn lists_and_deletes_markdown_only_with_colliding_prefix() {
        let dir = std::env::temp_dir().join(format!("og-arch-md-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let mut s1 = SessionRecord::new(ModelMode::Hybrid);
        s1.session_id = "abcdef12-0000-0000-0000-000000000001".into();
        s1.segments.push(TranscriptSegment {
            segment_id: "seg-1".into(),
            channel: "microphone".into(),
            text: "Hello".into(),
            timestamp: Utc::now(),
        });
        s1.answers.push(AnswerRecord {
            answer_id: "ans-1".into(),
            question_id: "q-1".into(),
            request_id: "req-1".into(),
            question: "What was said?".into(),
            content: "Hello".into(),
            provider_label: "OpenAI".into(),
            model: "gpt-4.1-mini".into(),
            status: AiRequestStatus::Completed,
            error: None,
            pinned: false,
            context_pack_title: None,
            snapshot_id: None,
            snapshot_source_label: None,
            snapshot_archived_path: None,
            created_at: Utc::now(),
        });
        let mut s2 = SessionRecord::new(ModelMode::Local);
        s2.session_id = "abcdef12-0000-0000-0000-000000000002".into();

        let m1 = dir.join("session-a-abcdef12.md");
        let m2 = dir.join("session-b-abcdef12.md");
        atomic_write(&m1, render_markdown(&s1, true, true).as_bytes()).unwrap();
        atomic_write(&m2, render_markdown(&s2, true, true).as_bytes()).unwrap();

        let listed = list_sessions_in_dir(&dir).unwrap();
        assert_eq!(listed.len(), 2);
        let found_s1 = listed.iter().find(|s| s.session_id == s1.session_id).unwrap();
        assert_eq!(found_s1.mode, ModelMode::Hybrid);
        assert_eq!(found_s1.segment_count, 1);
        assert_eq!(found_s1.answer_count, 1);
        assert!(matches!(read_session_in_dir(&dir, &s1.session_id), Ok(SavedDetail::Markdown(md)) if md.contains("Hello")));
        assert!(matches!(read_session_in_dir(&dir, &s2.session_id), Ok(SavedDetail::Markdown(md)) if !md.contains("Hello")));

        assert!(delete_session_in_dir(&dir, &s1.session_id).unwrap());
        assert!(!m1.exists());
        assert!(m2.exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn persists_snapshots_locally_and_isolates_mirror() {
        let base = std::env::temp_dir().join(format!("og-arch-snap-{}", uuid::Uuid::new_v4()));
        let sessions = base.join("sessions");
        let mirror = base.join("mirror");
        fs::create_dir_all(&sessions).unwrap();
        fs::create_dir_all(&mirror).unwrap();

        let mut session = SessionRecord::new(ModelMode::Hybrid);
        session.session_id = "99999999-aaaa-bbbb-cccc-000000000001".into();
        session.segments.push(TranscriptSegment {
            segment_id: "seg-1".into(),
            channel: "system_audio".into(),
            text: "Let us check row 14.".into(),
            timestamp: Utc::now(),
        });
        session.answers.push(AnswerRecord {
            answer_id: "ans-text".into(),
            question_id: "q-text".into(),
            request_id: "req-text".into(),
            question: "Summarize agenda".into(),
            content: "Agenda summary.".into(),
            provider_label: "OpenAI".into(),
            model: "gpt-4.1-mini".into(),
            status: AiRequestStatus::Completed,
            error: None,
            pinned: false,
            context_pack_title: None,
            snapshot_id: None,
            snapshot_source_label: None,
            snapshot_archived_path: None,
            created_at: Utc::now(),
        });
        session.answers.push(AnswerRecord {
            answer_id: "ans-snap".into(),
            question_id: "q-snap".into(),
            request_id: "req-snap".into(),
            question: "Inspect SKU sheet".into(),
            content: "Row 14 duplicates Mart DB.".into(),
            provider_label: "OpenAI".into(),
            model: "gpt-4.1-mini".into(),
            status: AiRequestStatus::Completed,
            error: None,
            pinned: false,
            context_pack_title: None,
            snapshot_id: Some("snap-1".into()),
            snapshot_source_label: Some("Meeting App — Screen Share".into()),
            snapshot_archived_path: None,
            created_at: Utc::now(),
        });
        session.snapshots.push(SnapshotRecord {
            snapshot_id: "snap-1".into(),
            captured_at: Utc::now(),
            app_name: "Meeting App".into(),
            window_title: "Screen Share".into(),
            image_rel_path: None,
            question: "Inspect SKU sheet".into(),
            answer_id: Some("ans-snap".into()),
            request_id: Some("req-snap".into()),
            observations: "Row 14 duplicates Mart DB.".into(),
            provider_label: "OpenAI".into(),
            model: "gpt-4.1-mini".into(),
            status: AiRequestStatus::Completed,
            error: None,
            archived: false,
            archived_path: None,
        });

        let mut blobs = HashMap::new();
        blobs.insert("snap-1".to_string(), b"\x89PNG\r\n\x1a\nfake".to_vec());

        let mut settings = Settings::default();
        settings.export_json = true;
        settings.export_markdown = true;
        settings.mirror_folder = Some(mirror.to_string_lossy().to_string());
        settings.snapshot_archive_mode = SnapshotArchiveMode::ImageAndSummary;

        let (outcome, updates) = persist_session_in_dir(&sessions, &session, &settings, &blobs);
        assert_eq!(outcome.status, ArchiveStatus::Saved);
        let (img_rel, arch_path) = updates.get("snap-1").expect("snapshot update missing");
        let rel = img_rel.as_deref().expect("image rel path missing");
        assert_eq!(arch_path.as_deref(), Some(rel));
        assert!(sessions.join(rel).exists());

        let stem = format!(
            "session-{}-{}",
            session.started_at.format("%Y%m%d-%H%M%S"), session.session_id
        );
        let local_md = fs::read_to_string(sessions.join(format!("{stem}.md"))).unwrap();
        assert!(local_md.contains("## Snapshots"));
        assert!(local_md.contains(rel));

        let mirror_json: SessionRecord =
            serde_json::from_str(&fs::read_to_string(mirror.join(format!("{stem}.json"))).unwrap())
                .unwrap();
        assert!(mirror_json.snapshots.is_empty());
        assert_eq!(mirror_json.answers.len(), 1);
        assert_eq!(mirror_json.answers[0].answer_id, "ans-text");
        assert!(!mirror.join(&stem).exists());

        // A stale attachment path must never redirect a write outside the archive.
        session.snapshots[0].image_rel_path = Some("../foreign.png".into());
        let (resaved, _) = persist_session_in_dir(&sessions, &session, &settings, &blobs);
        assert_eq!(resaved.status, ArchiveStatus::Saved);
        assert!(!base.join("foreign.png").exists());
        #[cfg(unix)]
        {
            let folder = sessions.join(&stem).join("snapshots");
            let outside = base.join("outside");
            fs::rename(&folder, &outside).unwrap();
            std::os::unix::fs::symlink(&outside, &folder).unwrap();
            blobs.insert("snap-1".to_string(), b"replacement".to_vec());
            let (partial, _) = persist_session_in_dir(&sessions, &session, &settings, &blobs);
            assert!(partial.snapshot_error.is_some());
            assert!(delete_session_in_dir(&sessions, &session.session_id).is_err());
            assert!(read_session_in_dir(&sessions, &session.session_id).is_ok());
            assert_ne!(fs::read(outside.join("snap-001.png")).unwrap(), b"replacement");
            fs::remove_file(folder).unwrap();
        }

        assert!(delete_session_in_dir(&sessions, &session.session_id).unwrap());
        assert!(!sessions.join(&stem).exists());

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn partial_transcript_survives_reopening_and_respects_saving_preferences() {
        use crate::state::TranscriptionIssue;
        let dir = std::env::temp_dir().join(format!("og-final-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let mut session = SessionRecord::new(ModelMode::Local);
        let mut settings = Settings::default();
        settings.export_json = true;
        settings.export_markdown = true;
        for enabled in [true, false] {
            settings.save_transcripts = enabled;
            session.transcription_issue = Some(TranscriptionIssue::Timeout);
            let (outcome, _) = persist_session_in_dir(&dir, &session, &settings, &HashMap::new());
            let issue = enabled.then_some(TranscriptionIssue::Timeout);
            assert_eq!(outcome.transcription_issue, issue);
            assert_eq!(outcome.status, if enabled { ArchiveStatus::PartialFailure } else { ArchiveStatus::Saved });
            let SavedDetail::Json(saved) = read_session_in_dir(&dir, &session.session_id).unwrap() else {
                panic!("Missing JSON archive");
            };
            assert_eq!(saved.transcription_issue, issue);
            assert_eq!(render_markdown(&saved, enabled, true).contains("could not be transcribed"), enabled);
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn summary_only_and_disabled_snapshot_modes() {
        let dir = std::env::temp_dir().join(format!("og-arch-snap-mode-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let mut session = SessionRecord::new(ModelMode::Local);
        session.session_id = "88888888-aaaa-bbbb-cccc-000000000001".into();
        session.snapshots.push(SnapshotRecord {
            snapshot_id: "snap-1".into(),
            captured_at: Utc::now(),
            app_name: "Browser".into(),
            window_title: "Specs".into(),
            image_rel_path: None,
            question: "Check spec".into(),
            answer_id: None,
            request_id: None,
            observations: "Looks consistent.".into(),
            provider_label: "Local".into(),
            model: "qwen2.5-vl".into(),
            status: AiRequestStatus::Completed,
            error: None,
            archived: false,
            archived_path: None,
        });
        let mut blobs = HashMap::new();
        blobs.insert("snap-1".to_string(), b"pngdata".to_vec());

        let mut settings = Settings::default();
        settings.export_json = true;
        settings.export_markdown = true;
        settings.snapshot_archive_mode = SnapshotArchiveMode::SummaryOnly;
        let (out1, upd1) = persist_session_in_dir(&dir, &session, &settings, &blobs);
        assert_eq!(out1.status, ArchiveStatus::Saved);
        let (img1, path1) = upd1.get("snap-1").unwrap();
        assert!(img1.is_none());
        assert!(path1.is_some());
        let stem = format!(
            "session-{}-{}",
            session.started_at.format("%Y%m%d-%H%M%S"), session.session_id
        );
        assert!(!dir.join(&stem).exists());

        settings.snapshot_archive_mode = SnapshotArchiveMode::Disabled;
        let (out2, upd2) = persist_session_in_dir(&dir, &session, &settings, &blobs);
        assert_eq!(out2.status, ArchiveStatus::Saved);
        assert!(upd2.is_empty());
        let rec: SessionRecord =
            serde_json::from_str(&fs::read_to_string(dir.join(format!("{stem}.json"))).unwrap())
                .unwrap();
        assert!(rec.snapshots.is_empty());
        assert!(rec.answers.iter().all(|a| a.snapshot_id.is_none()));

        // save_answers = false clears snapshot observations and answer links.
        let mut session_with_snap_ans = session.clone();
        session_with_snap_ans.answers.push(AnswerRecord {
            answer_id: "ans-snap".into(),
            question_id: "q-snap".into(),
            request_id: "req-snap".into(),
            question: "Check spec".into(),
            content: "Looks consistent.".into(),
            provider_label: "Local".into(),
            model: "qwen2.5-vl".into(),
            status: AiRequestStatus::Completed,
            error: None,
            pinned: false,
            context_pack_title: None,
            snapshot_id: Some("snap-1".into()),
            snapshot_source_label: Some("Browser — Specs".into()),
            snapshot_archived_path: None,
            created_at: Utc::now(),
        });
        settings.snapshot_archive_mode = SnapshotArchiveMode::SummaryOnly;
        settings.save_answers = false;
        let (out3, _) = persist_session_in_dir(&dir, &session_with_snap_ans, &settings, &blobs);
        assert_eq!(out3.status, ArchiveStatus::Saved);
        let rec3: SessionRecord =
            serde_json::from_str(&fs::read_to_string(dir.join(format!("{stem}.json"))).unwrap())
                .unwrap();
        assert!(rec3.answers.is_empty());
        assert_eq!(rec3.snapshots.len(), 1);
        assert!(rec3.snapshots[0].observations.is_empty());
        assert!(rec3.snapshots[0].question.is_empty());
        let text = fs::read_to_string(dir.join(format!("{stem}.md"))).unwrap();
        assert!(!text.contains("Check spec") && !text.contains("Looks consistent."));
        assert!(rec3.snapshots[0].answer_id.is_none());

        // Disabled mode removes both snapshots and snapshot-derived answers.
        settings.save_answers = true;
        settings.snapshot_archive_mode = SnapshotArchiveMode::Disabled;
        let (out4, _) = persist_session_in_dir(&dir, &session_with_snap_ans, &settings, &blobs);
        assert_eq!(out4.status, ArchiveStatus::Saved);
        let rec4: SessionRecord =
            serde_json::from_str(&fs::read_to_string(dir.join(format!("{stem}.json"))).unwrap())
                .unwrap();
        assert!(rec4.snapshots.is_empty());
        assert!(rec4.answers.is_empty());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn reports_structured_mirror_and_missing_blob_outcomes() {
        let dir = std::env::temp_dir().join(format!("og-arch-out-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let mut session = SessionRecord::new(ModelMode::Local);
        session.session_id = "77777777-aaaa-bbbb-cccc-000000000001".into();
        session.snapshots.push(SnapshotRecord {
            snapshot_id: "snap-missing".into(),
            captured_at: Utc::now(),
            app_name: "Browser".into(),
            window_title: "Diagram".into(),
            image_rel_path: None,
            question: "Review diagram".into(),
            answer_id: None,
            request_id: None,
            observations: "Sample".into(),
            provider_label: "Local".into(),
            model: "qwen2.5-vl".into(),
            status: AiRequestStatus::Completed,
            error: None,
            archived: false,
            archived_path: None,
        });
        let mut settings = Settings::default();
        settings.export_json = true;
        settings.export_markdown = false;
        settings.snapshot_archive_mode = SnapshotArchiveMode::ImageAndSummary;
        settings.mirror_folder = Some(dir.join("missing-mirror").to_string_lossy().to_string());

        let (outcome, updates) =
            persist_session_in_dir(&dir, &session, &settings, &HashMap::new());
        assert_eq!(outcome.status, ArchiveStatus::PartialFailure);
        assert!(outcome.snapshot_error.is_some());
        assert!(outcome.mirror_error.is_some());
        assert!(!outcome.mirror_copied);
        assert!(updates.is_empty());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn rejects_mirror_folder_equal_to_sessions_dir() {
        let dir = std::env::temp_dir().join(format!("og-arch-same-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let mut session = SessionRecord::new(ModelMode::Local);
        session.session_id = "66666666-aaaa-bbbb-cccc-000000000001".into();
        session.snapshots.push(SnapshotRecord {
            snapshot_id: "snap-1".into(),
            captured_at: Utc::now(),
            app_name: "Browser".into(),
            window_title: "Architecture".into(),
            image_rel_path: None,
            question: "Review diagram".into(),
            answer_id: None,
            request_id: None,
            observations: "Matches draft.".into(),
            provider_label: "Local".into(),
            model: "qwen2.5-vl".into(),
            status: AiRequestStatus::Completed,
            error: None,
            archived: false,
            archived_path: None,
        });
        let mut blobs = HashMap::new();
        blobs.insert("snap-1".to_string(), b"\x89PNG\r\n\x1a\nfake".to_vec());
        let mut settings = Settings::default();
        settings.export_json = true;
        settings.export_markdown = false;
        settings.snapshot_archive_mode = SnapshotArchiveMode::ImageAndSummary;
        settings.mirror_folder = Some(dir.to_string_lossy().to_string());

        let (outcome, _) = persist_session_in_dir(&dir, &session, &settings, &blobs);
        assert_eq!(outcome.status, ArchiveStatus::PartialFailure);
        assert!(outcome.mirror_error.is_some());
        assert!(!outcome.mirror_copied);

        let stem = format!(
            "session-{}-{}",
            session.started_at.format("%Y%m%d-%H%M%S"), session.session_id
        );
        let saved: SessionRecord =
            serde_json::from_str(&fs::read_to_string(dir.join(format!("{stem}.json"))).unwrap())
                .unwrap();
        assert_eq!(saved.snapshots.len(), 1);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn update_saved_session_updates_json_and_sibling_markdown_only() {
        let dir = std::env::temp_dir().join(format!("og-spk-arch-{}", uuid::Uuid::new_v4()));
        let mirror = dir.join("mirror");
        fs::create_dir_all(&mirror).unwrap();
        let mut session = SessionRecord::new(ModelMode::Local);
        session.segments.push(TranscriptSegment {
            segment_id: "seg-1".into(),
            channel: "microphone".into(),
            text: "Hello world".into(),
            timestamp: session.started_at,
        });
        let settings = Settings {
            export_json: true,
            export_markdown: true,
            save_transcripts: true,
            mirror_folder: Some(mirror.to_string_lossy().into()),
            ..Settings::default()
        };
        let _ = persist_session_in_dir(&dir, &session, &settings, &HashMap::new());
        let stem = format!("session-{}-{}", session.started_at.format("%Y%m%d-%H%M%S"), session.session_id);
        let mirror_md_before = fs::read_to_string(mirror.join(format!("{stem}.md"))).unwrap();
        let (updated, md_err) = update_saved_session_in_dir(&dir, &session.session_id, |rec| {
            rec.speaker_names.insert("seg-1".into(), "Alice".into());
            Ok(())
        }).unwrap();
        assert!(md_err.is_none());
        assert_eq!(updated.speaker_names["seg-1"], "Alice");
        let md_after = fs::read_to_string(dir.join(format!("{stem}.md"))).unwrap();
        assert!(md_after.contains(" · Alice): Hello world\n"));
        // Mirror stays untouched until explicitly re-exported.
        let mirror_md_after = fs::read_to_string(mirror.join(format!("{stem}.md"))).unwrap();
        assert_eq!(mirror_md_before, mirror_md_after);
        let _ = fs::remove_dir_all(&dir);
    }
}
