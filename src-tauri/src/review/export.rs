//! Share only the reviewed recap. All local exports use a user-selected, new file.
use super::{
    AppHandle, AppState, Arc, Language, Path, Settings, State, Uuid, WebviewWindow, archive, clean,
};
use std::{fs::OpenOptions, io::Write};
use tauri_plugin_dialog::DialogExt;

fn sanitize(notes: &str) -> String {
    clean(notes)
        .lines()
        .map(|line| {
            if [
                "/Users/",
                "/private/",
                "/Volumes/",
                "/home/",
                "/tmp/",
                "~/",
                "file://",
                "ntn_",
                "secret_",
                "-----BEGIN ",
                "Bearer ",
            ]
            .iter()
            .any(|s| line.contains(s))
            {
                "[redacted line]"
            } else {
                line
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

pub(super) fn recap(
    dir: &Path,
    id: &str,
    fingerprint: &str,
    revision: &str,
) -> Result<String, String> {
    let saved = super::open(dir, id)?;
    let review = saved.review.ok_or("stale")?;
    let bound = review.summary_fingerprint.or(review.source_fingerprint);
    if revision.is_empty()
        || revision != review.revision
        || fingerprint != saved.fingerprint
        || bound.as_ref() != Some(&saved.fingerprint)
        || review.summary.trim().is_empty()
    {
        return Err("stale".into());
    }
    let body = sanitize(&review.summary);
    if body.chars().count() > 32_000 {
        return Err("large".into());
    }
    Ok(body)
}

pub(super) fn write_new(path: &Path, ext: &str, text: &str) -> Result<(), String> {
    if !path
        .extension()
        .and_then(|s| s.to_str())
        .is_some_and(|s| s.eq_ignore_ascii_case(ext))
    {
        return Err("extension".into());
    }
    let mut options = OpenOptions::new();
    options.create_new(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(path).map_err(|e| {
        if e.kind() == std::io::ErrorKind::AlreadyExists {
            "exists"
        } else {
            "storage"
        }
    })?;
    file.write_all(text.as_bytes())
        .and_then(|_| file.sync_all())
        .map_err(|_| "storage".into())
}

pub(super) fn allowed(settings: &Settings) -> Result<(), String> {
    if settings.save_transcripts && settings.save_answers {
        Ok(())
    } else {
        Err("disabled".into())
    }
}

pub(super) async fn save(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    ext: &'static str,
    titles: (&str, &str),
    prepare: impl FnOnce(&Path) -> Result<(String, usize), String> + Send + 'static,
) -> Result<Option<usize>, String> {
    let zh = {
        let inner = state.inner.lock().await;
        allowed(&inner.settings)?;
        matches!(inner.settings.language, Language::Zh)
    };
    let title = if zh { titles.1 } else { titles.0 };
    let Some(file) = app
        .dialog()
        .file()
        .set_title(title)
        .add_filter(ext.to_uppercase(), &[ext])
        .set_file_name(format!("OpenGlance.{ext}"))
        .blocking_save_file()
    else {
        return Ok(None);
    };
    let path = file.into_path().map_err(|_| "storage")?;
    // Never hold an archive or settings lock while the native dialog is open.
    let _lock = state.archive_lock.lock().await;
    let (output, count) =
        tauri::async_runtime::spawn_blocking(move || prepare(&archive::sessions_dir(&app)?))
            .await
            .map_err(|_| "storage")??;
    allowed(&state.inner.lock().await.settings)?;
    tauri::async_runtime::spawn_blocking(move || write_new(&path, ext, &output))
        .await
        .map_err(|_| "storage")??;
    Ok(Some(count))
}

#[tauri::command]
pub async fn export_minutes(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, Arc<AppState>>,
    session_id: Uuid,
    fingerprint: String,
    revision: String,
) -> Result<Option<usize>, String> {
    crate::require_main_window(&window)?;
    save(
        app,
        state,
        "md",
        ("Save only the reviewed recap", "仅保存已核对的纪要正文"),
        move |dir| {
            let body = recap(dir, &session_id.to_string(), &fingerprint, &revision)?;
            Ok((format!("{body}\n"), 1))
        },
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{ModelMode, SessionRecord};
    use std::fs;

    #[test]
    fn minutes_include_only_the_current_edited_summary() {
        for json in [true, false] {
            let mut meeting = SessionRecord::new(ModelMode::Local);
            meeting.ended_at = Some(meeting.started_at + chrono::Duration::seconds(10));
            let id = &meeting.session_id;
            let dir = std::env::temp_dir().join(format!("og-minutes-{id}"));
            fs::create_dir(&dir).unwrap();
            let settings = Settings {
                export_json: json,
                export_markdown: !json,
                ..Settings::default()
            };
            archive::persist_session_in_dir(&dir, &meeting, &settings, &Default::default());
            let fingerprint = super::super::open(&dir, id).unwrap().fingerprint;
            let mut review = super::super::Review {
                session_id: id.clone(),
                revision: "new".into(),
                summary_fingerprint: Some(fingerprint.clone()),
                edited: true,
                summary: "## Decision\n\n- 发货日期为周五\nfile://private".into(),
                model: "private model".into(),
                followups: vec![super::super::Followup {
                    question: "private question".into(),
                    answer: "private response".into(),
                    model: "private model".into(),
                    source_fingerprint: None,
                    scope: super::super::Scope::Summary,
                }],
                ..Default::default()
            };
            let path = super::super::path(&dir, id).unwrap();
            let persist = |review: &super::super::Review| {
                fs::write(&path, serde_json::to_vec(review).unwrap()).unwrap()
            };
            persist(&review);
            let body = recap(&dir, id, &fingerprint, "new").unwrap();
            assert_eq!(body, "## Decision\n\n- 发货日期为周五\n[redacted line]");
            let out = dir.join("minutes.md");
            write_new(&out, "md", &body).unwrap();
            assert_eq!(write_new(&out, "md", "replace").unwrap_err(), "exists");
            assert_eq!(fs::read_to_string(out).unwrap(), body);
            assert_eq!(recap(&dir, id, &fingerprint, "old").unwrap_err(), "stale");
            review.summary_fingerprint = Some("stale".into());
            persist(&review);
            assert_eq!(recap(&dir, id, &fingerprint, "new").unwrap_err(), "stale");
            fs::remove_dir_all(dir).unwrap();
        }
        assert_eq!(
            sanitize("Notes\n/Users/example/a\nntn_sample"),
            "Notes\n[redacted line]\n[redacted line]"
        );
    }
}
