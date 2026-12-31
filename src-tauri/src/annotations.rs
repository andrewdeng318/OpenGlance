// Personal notes are independent of model input, review fingerprints and mirror formats.
use crate::{
    archive, context,
    state::{AppState, SessionPhase, SessionRecord},
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::Arc,
};
use tauri::{AppHandle, State, WebviewWindow};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Note {
    id: Uuid,
    at: DateTime<Utc>,
    segment_id: Option<String>,
    text: String,
    star: bool,
    included: bool,
}

pub(crate) fn move_turn(notes: &mut [Note], removed: &str, kept: &str) {
    for note in notes {
        if note.segment_id.as_deref() == Some(removed) {
            note.segment_id = Some(kept.to_owned());
        }
    }
}

fn validate(text: &str, star: bool) -> Result<(), String> {
    if (!star && text.trim().is_empty())
        || text.chars().count() > 1000
        || text.contains(['\r', '\n'])
    {
        return Err("invalid".into());
    }
    Ok(())
}

fn append(
    session: &mut SessionRecord,
    text: String,
    star: bool,
    anchor: Option<String>,
) -> Result<usize, String> {
    validate(&text, star)?;
    if session.annotations.len() >= 500 {
        return Err("limit".into());
    }
    if let Some(ref id) = anchor
        && !session.segments.iter().any(|s| &s.segment_id == id)
    {
        return Err("stale".into());
    }
    session.annotations.push(Note {
        id: Uuid::new_v4(),
        at: Utc::now(),
        segment_id: anchor,
        text,
        star,
        included: false,
    });
    Ok(session.annotations.len())
}

#[tauri::command]
pub async fn annotate_meeting(
    window: WebviewWindow,
    state: State<'_, Arc<AppState>>,
    session_id: String,
    text: String,
    star: bool,
    anchor: Option<String>,
) -> Result<usize, String> {
    crate::require_overlay_window(&window)?;
    let _archive = state.archive_lock.lock().await;
    let mut guard = state.inner.lock().await;
    if !matches!(
        guard.session_phase,
        SessionPhase::Active | SessionPhase::Paused
    ) {
        return Err("stale".into());
    }
    let session = guard
        .current_session
        .as_mut()
        .filter(|r| r.session_id == session_id)
        .ok_or("stale")?;
    append(session, text, star, anchor)
}

fn path(dir: &Path, id: &str) -> Result<PathBuf, String> {
    let uuid = Uuid::parse_str(id).map_err(|_| "invalid")?;
    if id != uuid.to_string() {
        return Err("invalid".into());
    }
    Ok(dir.join(format!("{uuid}.annotations")))
}

// Only bind the private copy at export. Matching by time would conflate simultaneous turns.
pub(crate) fn bind_markdown(session: &mut SessionRecord, raw: &str) {
    if session.annotations.is_empty() || session.segments.is_empty() {
        return;
    }
    let saved = crate::chapters::markdown_turns(raw);
    let source = session.segments.iter().filter_map(|turn| {
        let line = turn.text.lines().next()?;
        (!line.trim().is_empty()).then_some((&turn.segment_id, line))
    });
    // A malformed or ambiguous transcript must leave the notes time-only.
    if source.clone().count() != saved.len()
        || source
            .clone()
            .zip(&saved)
            .any(|((_, line), turn)| line != turn.text)
    {
        return;
    }
    let links: std::collections::HashMap<_, _> = source
        .zip(saved)
        .map(|((id, _), turn)| (id, turn.segment_id))
        .collect();
    for note in &mut session.annotations {
        note.segment_id = note
            .segment_id
            .as_ref()
            .and_then(|id| links.get(id).cloned());
    }
}

pub fn save(dir: &Path, id: &str, notes: &[Note]) -> Result<(), String> {
    let file = path(dir, id)?;
    if notes.is_empty() {
        return match fs::remove_file(file) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(_) => Err("storage".into()),
        };
    }
    let data = serde_json::to_vec(&(id, notes)).map_err(|_| "storage")?;
    context::atomic_write_private(&file, &data).map_err(|_| "storage".into())
}

// Keep notes recoverable if the OS refuses to delete a meeting file.
pub fn remove_with(
    dir: &Path,
    id: &str,
    remove: impl FnOnce() -> Result<(), String>,
) -> Result<(), String> {
    let file = path(dir, id)?;
    match fs::symlink_metadata(&file) {
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return remove(),
        Ok(m) if m.is_file() => {}
        _ => return Err("storage".into()),
    }
    let staged = dir.join(format!(".{id}.{}.deleting", Uuid::new_v4()));
    fs::rename(&file, &staged).map_err(|_| "storage")?;
    if let Err(error) = remove() {
        fs::rename(staged, file).map_err(|_| "storage")?;
        return Err(error);
    }
    fs::remove_file(staged).map_err(|_| "storage".into())
}

fn read(dir: &Path, id: &str) -> Result<Vec<Note>, String> {
    let file = path(dir, id)?;
    match fs::symlink_metadata(&file) {
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Ok(m) if m.is_file() && m.len() <= 4_000_000 => {}
        _ => return Err("storage".into()),
    }
    let (owner, notes): (String, Vec<Note>) =
        serde_json::from_slice(&fs::read(file).map_err(|_| "storage")?).map_err(|_| "storage")?;
    if owner != id {
        return Err("stale".into());
    }
    Ok(notes)
}

// Chapter generation needs anchors only. Never include private text or infer a turn by time.
pub(crate) fn starred_turns(
    dir: &Path,
    id: &str,
) -> Result<std::collections::BTreeSet<String>, String> {
    Ok(read(dir, id)?
        .into_iter()
        .filter(|note| note.star)
        .filter_map(|note| note.segment_id)
        .collect())
}

#[derive(Deserialize)]
pub struct Edit {
    id: Uuid,
    text: String,
    included: bool,
    remove: bool,
}

fn edit_note(notes: &mut Vec<Note>, edit: Edit) -> Result<(), String> {
    let index = notes.iter().position(|n| n.id == edit.id).ok_or("stale")?;
    if edit.remove {
        notes.remove(index);
    } else {
        let note = &mut notes[index];
        validate(&edit.text, note.star)?;
        note.text = edit.text;
        note.included = edit.included;
    }
    Ok(())
}

#[tauri::command]
pub async fn meeting_annotations(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, Arc<AppState>>,
    session_id: String,
    edit: Option<Edit>,
) -> Result<Vec<Note>, String> {
    crate::require_main_window(&window)?;
    let _archive = state.archive_lock.lock().await;
    if edit.is_some()
        && state
            .inner
            .lock()
            .await
            .current_session
            .as_ref()
            .is_some_and(|r| r.session_id == session_id)
    {
        return Err("active".into());
    }
    let dir = archive::sessions_dir(&app)?;
    let mut notes = read(&dir, &session_id)?;
    if edit.is_some() || !notes.is_empty() {
        let detail = archive::read_session_in_dir(&dir, &session_id).map_err(|_| "stale")?;
        if let archive::SavedDetail::Json(record) = detail {
            for id in notes.iter_mut().filter_map(|note| note.segment_id.as_mut()) {
                record.resolve_turn(id);
            }
        }
    }
    if let Some(edit) = edit {
        edit_note(&mut notes, edit)?;
        save(&dir, &session_id, &notes)?;
    }
    Ok(notes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{ArchiveStatus, ModelMode, Settings, TranscriptSegment};
    #[test]
    fn live_merge_keeps_exact_links_for_markdown_and_json() {
        let mut rec = SessionRecord::new(ModelMode::Local);
        for id in ["first", "second", "third"] {
            rec.segments.push(TranscriptSegment {
                segment_id: id.into(),
                text: "Same words".into(),
                channel: "microphone".into(),
                timestamp: rec.started_at,
            });
        }
        append(&mut rec, "Private".into(), false, Some("first".into())).unwrap();
        append(&mut rec, String::new(), true, Some("third".into())).unwrap();
        crate::speakers::merge_previous(&mut rec, "third").unwrap();
        assert_eq!(rec.annotations[1].segment_id.as_deref(), Some("second"));
        assert_eq!(rec.annotations[0].segment_id.as_deref(), Some("first"));

        let dir = std::env::temp_dir().join(format!("og-merge-{}", Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let settings = Settings { export_json: false, export_markdown: true, ..Settings::default() };
        archive::persist_session_in_dir(&dir, &rec, &settings, &Default::default());
        let archive::SavedDetail::Markdown(raw) = archive::read_session_in_dir(&dir, &rec.session_id).unwrap()
            else { panic!("expected Markdown") };
        let turns = crate::chapters::markdown_turns(&raw);
        assert!(starred_turns(&dir, &rec.session_id).unwrap().contains(&turns[1].segment_id));
        assert!(!raw.contains("Private"));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn markdown_notes_follow_the_exact_saved_turn() {
        let dir = std::env::temp_dir().join(format!("og-notes-{}", Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let mut settings = Settings {
            save_transcripts: true,
            export_json: false,
            export_markdown: true,
            ..Settings::default()
        };
        let mut rec = SessionRecord::new(ModelMode::Local);
        for id in ["first", "second"] {
            rec.segments.push(TranscriptSegment {
                segment_id: id.into(),
                text: "Same words".into(),
                channel: "microphone".into(),
                timestamp: rec.started_at,
            });
        }
        append(
            &mut rec,
            "Private draft".into(),
            false,
            Some("first".into()),
        )
        .unwrap();
        append(&mut rec, String::new(), true, Some("second".into())).unwrap();
        let id = &rec.session_id;
        archive::persist_session_in_dir(&dir, &rec, &settings, &Default::default());
        let archive::SavedDetail::Markdown(raw) = archive::read_session_in_dir(&dir, id).unwrap()
        else {
            panic!("Expected a Markdown archive");
        };
        assert!(!raw.contains("Private draft"));
        let turns = crate::chapters::markdown_turns(&raw);
        let notes = read(&dir, id).unwrap();
        assert_ne!(turns[0].segment_id, turns[1].segment_id);
        let stars = starred_turns(&dir, id).unwrap();
        assert_eq!(
            stars.into_iter().collect::<Vec<_>>(),
            [turns[1].segment_id.clone()]
        );
        for i in 0..2 {
            assert_eq!(notes[i].segment_id.as_ref(), Some(&turns[i].segment_id));
        }
        assert_eq!(rec.annotations[1].segment_id.as_deref(), Some("second"));
        let edited = crate::chapters::markdown_turns(&raw.replacen("Same words", "Edited", 1));
        assert_ne!(notes[0].segment_id.as_ref(), Some(&edited[0].segment_id));
        assert_eq!(notes[1].segment_id.as_ref(), Some(&edited[1].segment_id));

        settings.save_transcripts = false;
        archive::persist_session_in_dir(&dir, &rec, &settings, &Default::default());
        let notes = read(&dir, id).unwrap();
        assert_eq!(notes[1].segment_id.as_deref(), Some("second"));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn private_notes_stay_local_across_edits_and_deletion() {
        let dir = std::env::temp_dir().join(format!("og-notes-{}", Uuid::new_v4()));
        let mirror = dir.join("mirror");
        fs::create_dir_all(&mirror).unwrap();
        let settings = Settings {
            mirror_folder: Some(mirror.to_string_lossy().into()),
            save_transcripts: true,
            export_json: true,
            export_markdown: true,
            ..Settings::default()
        };
        let mut rec = SessionRecord::new(ModelMode::Local);
        rec.segments.push(TranscriptSegment {
            segment_id: "turn".into(),
            text: "The plan".into(),
            channel: "microphone".into(),
            timestamp: rec.started_at,
        });
        let other = Uuid::new_v4().to_string();
        assert!(append(&mut rec, "".into(), true, Some("other".into())).is_err());
        append(
            &mut rec,
            "Personal draft".into(),
            false,
            Some("turn".into()),
        )
        .unwrap();
        append(&mut rec, "".into(), true, None).unwrap();
        let (result, _) =
            archive::persist_session_in_dir(&dir, &rec, &settings, &Default::default());
        assert!(result.mirror_copied);
        let id = &rec.session_id;
        let mut notes = read(&dir, id).unwrap();
        assert!(starred_turns(&dir, id).unwrap().is_empty());
        assert_eq!(notes.len(), 2);
        assert_eq!(notes[0].segment_id.as_deref(), Some("turn"));
        assert!(notes.iter().all(|n| !n.included));
        assert!(read(&dir, &other).unwrap().is_empty());
        let first = notes[0].id;
        edit_note(
            &mut notes,
            Edit {
                id: first,
                text: "Personal update".into(),
                included: true,
                remove: false,
            },
        )
        .unwrap();
        save(&dir, id, &notes).unwrap();
        let saved = read(&dir, id).unwrap();
        assert!(saved[0].included && !saved[1].included);
        assert_eq!(saved[0].text, "Personal update");
        assert!(
            !serde_json::to_string(&crate::review::open(&dir, id).unwrap())
                .unwrap()
                .contains("Personal")
        );
        for folder in [&mirror, &dir] {
            for file in fs::read_dir(folder).unwrap().flatten() {
                let p = file.path();
                if p.is_file() && p != path(&dir, id).unwrap() {
                    assert!(!fs::read_to_string(p).unwrap().contains("Personal"));
                }
            }
        }
        assert!(remove_with(&dir, id, || Err("read-only".into())).is_err());
        assert_eq!(read(&dir, id).unwrap()[0].text, "Personal update");
        assert!(archive::delete_session_in_dir(&dir, id).unwrap());
        assert!(!path(&dir, id).unwrap().exists());
        rec.template=Some(serde_json::from_value(serde_json::json!({"id":"internal","name":"Internal","source":"microphone","trigger":"question","sections":[],"manual":false,"ephemeral":true,"cloud":false})).unwrap());
        let (result, _) =
            archive::persist_session_in_dir(&dir, &rec, &settings, &Default::default());
        assert!(matches!(result.status, ArchiveStatus::Failed));
        assert!(!path(&dir, id).unwrap().exists());
        fs::remove_dir_all(dir).unwrap();
    }
}
