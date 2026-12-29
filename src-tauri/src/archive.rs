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
    let mut tmp_name = path
        .file_name()
        .map(|n| n.to_os_string())
        .unwrap_or_default();
    tmp_name.push(".tmp");
    let tmp = path.with_file_name(tmp_name);
    fs::write(&tmp, bytes).map_err(|e| format!("Write failed for {}: {e}", path.display()))?;
    if let Err(e) = fs::rename(&tmp, path) {
        let _ = fs::remove_file(&tmp);
        return Err(format!("Rename failed for {}: {e}", path.display()));
    }
    Ok(())
}

fn render_markdown(session: &SessionRecord, save_transcripts: bool, save_answers: bool) -> String {
    let mut out = String::new();
    out.push_str(&format!("# OpenGlance Session {}\n\n", session.session_id));
    out.push_str(&format!("- Started: `{}`\n", session.started_at.to_rfc3339()));
    if let Some(ended) = session.ended_at {
        out.push_str(&format!("- Ended: `{}`\n", ended.to_rfc3339()));
    }
    out.push_str(&format!("- Mode: `{:?}`\n\n", session.mode));

    if save_transcripts && !session.segments.is_empty() {
        out.push_str("## Transcript\n\n");
        for seg in &session.segments {
            out.push_str(&format!(
                "- **[{}]** ({}): {}\n",
                seg.channel,
                seg.timestamp.format("%H:%M:%S"),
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
            out.push_str(&format!("- Question: {}\n\n", snap.question));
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
    if !settings.export_json && !settings.export_markdown {
        return (
            ArchiveOutcome {
                status: ArchiveStatus::Failed,
                session_id: session.session_id.clone(),
                local_path: None,
                mirror_path: None,
                message: "Enable at least one save format (JSON or Markdown) in Archive & Privacy."
                    .into(),
                mirror_copied: false,
                mirror_excluded_snapshots: false,
                mirror_error: None,
                snapshot_error: None,
                missing_format: true,
                local_write_error: None,
            },
            HashMap::new(),
        );
    }

    let dir = match sessions_dir(app) {
        Ok(d) => d,
        Err(err) => {
            return (
                ArchiveOutcome {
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
    if !settings.export_json && !settings.export_markdown {
        return (
            ArchiveOutcome {
                status: ArchiveStatus::Failed,
                session_id: session.session_id.clone(),
                local_path: None,
                mirror_path: None,
                message: "Enable at least one save format (JSON or Markdown) in Archive & Privacy."
                    .into(),
                mirror_copied: false,
                mirror_excluded_snapshots: false,
                mirror_error: None,
                snapshot_error: None,
                missing_format: true,
                local_write_error: None,
            },
            HashMap::new(),
        );
    }

    let mut filtered = session.clone();
    if !settings.save_transcripts {
        filtered.segments.clear();
    }
    if !settings.save_answers {
        filtered.answers.clear();
        for snap in &mut filtered.snapshots {
            snap.observations.clear();
            snap.answer_id = None;
            snap.request_id = None;
            snap.error = None;
        }
    }

    let stem = format!(
        "session-{}-{}",
        filtered.started_at.format("%Y%m%d-%H%M%S"),
        &filtered.session_id[..8.min(filtered.session_id.len())]
    );

    let mut partial_failure = false;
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
                let rel = snap.image_rel_path.clone().unwrap_or_else(|| {
                    format!("{stem}/snapshots/snap-{seq:03}.png")
                });
                seq += 1;
                let target = dir.join(&rel);
                let existed_before = target.exists();
                let write_ok = if let Some(bytes) = snapshot_blobs.get(&snap.snapshot_id) {
                    match atomic_write(&target, bytes) {
                        Ok(()) => {
                            if !existed_before {
                                newly_written_images.push(target.clone());
                            }
                            true
                        }
                        Err(err) => {
                            partial_failure = true;
                            snapshot_note = format!(" Snapshot image write failed: {err}");
                            snapshot_error = Some(err);
                            false
                        }
                    }
                } else if target.exists() {
                    true
                } else {
                    partial_failure = true;
                    snapshot_note = " Snapshot image data missing.".into();
                    snapshot_error = Some("Snapshot image data missing.".into());
                    false
                };
                if write_ok {
                    snap.image_rel_path = Some(rel.clone());
                    snap.archived = true;
                    snap.archived_path = Some(rel.clone());
                    archived_updates.insert(snap.snapshot_id.clone(), (Some(rel.clone()), Some(rel)));
                } else {
                    snap.image_rel_path = None;
                    snap.archived = false;
                    snap.archived_path = None;
                    image_failed.push(snap.snapshot_id.clone());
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

    // Only remove stale snapshot attachments after local session files are safely written.
    if cleanup_stale_snapshot_dirs && local_saved.is_some() && local_write_error.is_none() {
        let snap_dir = dir.join(&stem).join("snapshots");
        if snap_dir.is_dir() {
            if let Err(err) = fs::remove_dir_all(&snap_dir) {
                partial_failure = true;
                snapshot_error = Some(format!("Failed to remove old snapshot images: {err}"));
                snapshot_note = format!(" Failed to remove old snapshot images: {err}");
            }
        }
        let attach_dir = dir.join(&stem);
        if attach_dir.is_dir() {
            let _ = fs::remove_dir(&attach_dir);
        }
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
    if session_id.is_empty() {
        return None;
    }
    let mut started_at: Option<DateTime<Utc>> = None;
    let mut ended_at: Option<DateTime<Utc>> = None;
    let mut mode = ModelMode::Local;
    let mut segment_count = 0usize;
    let mut answer_count = 0usize;
    let mut snapshot_count = 0usize;

    for line in lines {
        let trimmed = line.trim();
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
        } else if trimmed.starts_with("- **[") {
            segment_count += 1;
        } else if trimmed.starts_with("### Q:") {
            answer_count += 1;
        } else if trimmed.starts_with("### Snapshot ") {
            snapshot_count += 1;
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

fn list_sessions_in_dir(dir: &Path) -> Result<Vec<SessionSummary>, String> {
    let mut by_id: HashMap<String, SessionSummary> = HashMap::new();
    let mut md_candidates: Vec<PathBuf> = Vec::new();
    let entries = fs::read_dir(dir).map_err(|e| e.to_string())?;
    for entry in entries.flatten() {
        let path = entry.path();
        match path.extension().and_then(|s| s.to_str()) {
            Some("json") => {
                let Ok(raw) = fs::read_to_string(&path) else {
                    continue;
                };
                let Ok(session) = serde_json::from_str::<SessionRecord>(&raw) else {
                    continue;
                };
                by_id.insert(
                    session.session_id.clone(),
                    SessionSummary {
                        session_id: session.session_id,
                        started_at: session.started_at,
                        ended_at: session.ended_at,
                        mode: session.mode,
                        segment_count: session.segments.len(),
                        answer_count: session.answers.len(),
                        snapshot_count: session.snapshots.len(),
                    },
                );
            }
            Some("md") => md_candidates.push(path),
            _ => {}
        }
    }
    for md_path in md_candidates {
        let Ok(raw) = fs::read_to_string(&md_path) else {
            continue;
        };
        if let Some(summary) = parse_markdown_summary(&raw) {
            by_id.entry(summary.session_id.clone()).or_insert(summary);
        }
    }
    let mut items: Vec<SessionSummary> = by_id.into_values().collect();
    items.sort_by(|a, b| b.started_at.cmp(&a.started_at));
    Ok(items)
}

pub fn delete_session(app: &AppHandle, session_id: &str) -> Result<bool, String> {
    let trimmed = session_id.trim();
    if trimmed.is_empty() || trimmed.contains('/') || trimmed.contains('\\') {
        return Err("Invalid session ID.".into());
    }
    let dir = sessions_dir(app)?;
    delete_session_in_dir(&dir, trimmed)
}

fn delete_session_in_dir(dir: &Path, session_id: &str) -> Result<bool, String> {
    let mut matched_files: Vec<PathBuf> = Vec::new();
    let mut matched_dirs: Vec<PathBuf> = Vec::new();
    let entries = fs::read_dir(dir).map_err(|e| e.to_string())?;
    for entry in entries.flatten() {
        let path = entry.path();
        match path.extension().and_then(|s| s.to_str()) {
            Some("json") => {
                let Ok(raw) = fs::read_to_string(&path) else {
                    continue;
                };
                let Ok(rec) = serde_json::from_str::<SessionRecord>(&raw) else {
                    continue;
                };
                if rec.session_id == session_id {
                    matched_files.push(path.clone());
                    let md_path = path.with_extension("md");
                    if md_path.exists() {
                        matched_files.push(md_path);
                    }
                    if let Some(stem) = path.file_stem() {
                        let attach_dir = dir.join(stem);
                        if attach_dir.is_dir() {
                            matched_dirs.push(attach_dir);
                        }
                    }
                }
            }
            Some("md") => {
                let Ok(raw) = fs::read_to_string(&path) else {
                    continue;
                };
                if let Some(first_line) = raw.lines().next() {
                    if first_line.trim() == format!("# OpenGlance Session {session_id}") {
                        if let Some(stem) = path.file_stem() {
                            let attach_dir = dir.join(stem);
                            if attach_dir.is_dir() {
                                matched_dirs.push(attach_dir);
                            }
                        }
                        matched_files.push(path);
                    }
                }
            }
            _ => {}
        }
    }

    let mut deleted = false;
    matched_files.sort();
    matched_files.dedup();
    for target in matched_files {
        if target.exists() {
            fs::remove_file(&target).map_err(|e| e.to_string())?;
            deleted = true;
        }
    }
    matched_dirs.sort();
    matched_dirs.dedup();
    for target_dir in matched_dirs {
        if target_dir.is_dir() {
            fs::remove_dir_all(&target_dir).map_err(|e| e.to_string())?;
            deleted = true;
        }
    }
    Ok(deleted)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{AiRequestStatus, AnswerRecord, SnapshotRecord, TranscriptSegment};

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
        atomic_write(&m1, b"# s1").unwrap();
        atomic_write(&p2, serde_json::to_vec(&s2).unwrap().as_slice()).unwrap();
        atomic_write(&m2, b"# s2").unwrap();

        assert!(delete_session_in_dir(&dir, &s1.session_id).unwrap());
        assert!(!p1.exists() && !m1.exists());
        assert!(p2.exists() && m2.exists());
        let _ = fs::remove_dir_all(&dir);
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
            "session-{}-99999999",
            session.started_at.format("%Y%m%d-%H%M%S")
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

        assert!(delete_session_in_dir(&sessions, &session.session_id).unwrap());
        assert!(!sessions.join(&stem).exists());

        let _ = fs::remove_dir_all(&base);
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
            "session-{}-88888888",
            session.started_at.format("%Y%m%d-%H%M%S")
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
            "session-{}-66666666",
            session.started_at.format("%Y%m%d-%H%M%S")
        );
        let saved: SessionRecord =
            serde_json::from_str(&fs::read_to_string(dir.join(format!("{stem}.json"))).unwrap())
                .unwrap();
        assert_eq!(saved.snapshots.len(), 1);

        let _ = fs::remove_dir_all(&dir);
    }
}
