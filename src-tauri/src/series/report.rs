//! Save the user's edited text, independently of future report generation.
use super::{
    AppHandle, AppState, Arc, Deserialize, Path, State, Uuid, WebviewWindow, archive, evidence,
    load,
};
use crate::state::Language;
use std::{fs::OpenOptions, io::Write};
use tauri_plugin_dialog::DialogExt;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Draft {
    series_id: Uuid,
    revision: Uuid,
    evidence_revision: String,
    version: String,
    text: String,
}

fn write_report(dir: &Path, path: &Path, draft: &Draft) -> Result<(), String> {
    if !path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("txt"))
    {
        return Err("extension".into());
    }
    if load(dir)?.revision != Some(draft.revision) {
        return Err("stale".into());
    }
    let current = evidence(dir, draft.series_id)?;
    if current.revision != draft.evidence_revision
        || !current
            .approved
            .is_some_and(|view| view.version == draft.version)
    {
        return Err("stale".into());
    }

    let mut options = OpenOptions::new();
    options.create_new(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(path).map_err(|e| match e.kind() {
        std::io::ErrorKind::AlreadyExists => "exists",
        _ => "storage",
    })?;
    file.write_all(draft.text.as_bytes())
        .and_then(|_| file.sync_all())
        .map_err(|_| "storage".into())
}

#[tauri::command]
pub async fn save_project_report(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, Arc<AppState>>,
    draft: Draft,
) -> Result<bool, String> {
    crate::require_main_window(&window)?;
    if draft.text.len() > 1_000_000 || draft.text.trim().is_empty() || draft.text.contains('\0') {
        return Err("invalid".into());
    }
    let title = {
        let inner = state.inner.lock().await;
        if !inner.settings.save_answers {
            return Err("disabled".into());
        }
        match inner.settings.language {
            Language::Zh => "将当前报告另存为新文本文件",
            _ => "Save current report as a new text file",
        }
    };
    let Some(file) = app
        .dialog()
        .file()
        .set_title(title)
        .add_filter("TXT", &["txt"])
        .set_file_name("OpenGlance Report.txt")
        .blocking_save_file()
    else {
        return Ok(false);
    };
    let path = file.into_path().map_err(|_| "storage")?;

    // The native picker may stay open while project membership or approvals change.
    let _lock = state.archive_lock.lock().await;
    if !state.inner.lock().await.settings.save_answers {
        return Err("disabled".into());
    }
    let dir = archive::sessions_dir(&app)?;
    tauri::async_runtime::spawn_blocking(move || write_report(&dir, &path, &draft))
        .await
        .map_err(|_| "storage")??;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::series::{Change, edition, link_saved, tests::add, update};
    use serde_json::json;
    use std::fs;

    #[test]
    fn saves_edited_text_only_once_while_the_approved_evidence_is_current() {
        let dir = std::env::temp_dir().join(format!("report-{}", Uuid::new_v4()));
        fs::create_dir(&dir).unwrap();
        let lib = update(
            &dir,
            None,
            Some(Change::Create {
                name: "Sample".into(),
            }),
        )
        .unwrap();
        let id = *lib.series.keys().next().unwrap();
        let session = add(&dir, 1, "## Decisions\n- Original wording");
        link_saved(&dir, id, &session.to_string(), "Pilot").unwrap();
        let source = evidence(&dir, id).unwrap();
        let approval = serde_json::from_value(json!({
            "seriesId": id, "revision": source.revision,
            "labels": { (source.items[0].key.clone()): "current" }
        }))
        .unwrap();
        let draft = Draft {
            series_id: id,
            version: edition::confirm(&dir, approval, Language::En).unwrap(),
            revision: load(&dir).unwrap().revision.unwrap(),
            evidence_revision: source.revision,
            text: "Reviewed project update\n- 本周进展 [M1]\n".into(),
        };
        let path = dir.join("Weekly.txt");
        write_report(&dir, &path, &draft).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), draft.text);
        assert_eq!(write_report(&dir, &path, &draft).unwrap_err(), "exists");
        fs::remove_file(dir.join(format!("{session}.review"))).unwrap();
        let next = dir.join("Updated.txt");
        assert_eq!(write_report(&dir, &next, &draft).unwrap_err(), "stale");
        assert!(!next.exists());
        fs::remove_dir_all(dir).unwrap();
    }
}
