//! A linked note belongs to one project. Only a reviewed snapshot enters retrieval.
use super::{
    ContextPack, Reference, SaveContextPackInput, StoredPack, build_pack, context_packs_path,
    load_packs_from_path, references, save_packs_to_path,
};
use crate::{series, state::AppState};
use serde::{Deserialize, Serialize};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};
use tauri::{AppHandle, State, WebviewWindow};
use tauri_plugin_dialog::DialogExt;
use tokio::sync::Mutex;
use uuid::Uuid;

pub(crate) mod notion;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(super) enum Source {
    Markdown(PathBuf),
    Notion(Uuid),
    Synced(Provider, PathBuf),
    // Reviewed voice-note text for one project. The audio file is never stored here.
    Voice(Uuid),
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub(crate) enum Provider {
    GoogleDrive,
    OneDrive,
    SharePoint,
}

#[derive(Clone, Serialize)]
pub(crate) struct Preview {
    token: Uuid,
    note: ContextPack,
    #[serde(skip)]
    project: Uuid,
    #[serde(skip)]
    source: Source,
    #[serde(skip)]
    previous: Option<String>,
}

#[derive(Default)]
pub(crate) struct Pending(Mutex<Option<Preview>>);

impl Source {
    fn preview(self, project: Uuid, previous: Option<&ContextPack>) -> Result<Preview, String> {
        let path = match &self {
            Self::Markdown(path) | Self::Synced(_, path) => path,
            Self::Notion(_) | Self::Voice(_) => return Err("stale".into()),
        };
        let extension = path
            .extension()
            .and_then(|x| x.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        let text_file = extension == "txt" && matches!(self, Self::Synced(..));
        if !path.is_absolute() || (!text_file && !matches!(extension.as_str(), "md" | "markdown")) {
            return Err("note".into());
        }
        let title = path.file_name().and_then(|s| s.to_str()).ok_or("note")?;
        let content = crate::platform::read_note(path, super::MAX_RAW_BYTES)?;
        let title = title.to_owned();
        self.draft(project, previous, &title, content)
    }

    fn draft(
        self,
        project: Uuid,
        previous: Option<&ContextPack>,
        title: &str,
        content: String,
    ) -> Result<Preview, String> {
        let (kind, label) = match &self {
            Self::Markdown(_) => ("obsidian", "Obsidian / Markdown".into()),
            Self::Synced(provider, _) => (
                "synced",
                match provider {
                    Provider::GoogleDrive => "Google Drive",
                    Provider::OneDrive => "OneDrive",
                    Provider::SharePoint => "SharePoint",
                }
                .to_owned(),
            ),
            Self::Notion(id) => ("notion", format!("Notion · {id}")),
            Self::Voice(_) => ("voice-note", "Voice note".into()),
        };
        let mut note = build_pack(SaveContextPackInput {
            id: previous.map(|p| p.id.clone()),
            title: super::redact_secrets(title)
                .0
                .chars()
                .take(super::MAX_TITLE_CHARS)
                .collect(),
            source_label: Some(label),
            content,
        })
        .map_err(|_| "note")?;
        note.source_kind = kind.into();
        Ok(Preview {
            token: Uuid::new_v4(),
            note,
            project,
            source: self,
            previous: previous.map(|p| p.updated_at.clone()),
        })
    }
}

fn linked<'a>(library: &'a [StoredPack], series: Uuid, id: &str) -> Result<&'a StoredPack, String> {
    library
        .iter()
        .find(|p| p.source.is_some() && p.pack.id == id && p.visible_in(Some(series)))
        .ok_or_else(|| "stale".into())
}

fn approve(path: &Path, series: Uuid, draft: Preview) -> Result<String, String> {
    if draft.project != series {
        return Err("stale".into());
    }
    if matches!(draft.source, Source::Synced(..)) {
        let check = draft.source.clone().preview(series, None)?;
        if check.note.content != draft.note.content || check.note.title != draft.note.title {
            return Err("stale".into());
        }
    }
    if draft.note.over_budget {
        return Err("large".into());
    }
    let mut library = load_packs_from_path(path)?;
    let id = draft.note.id.clone();
    if let Some(revision) = draft.previous {
        let old = linked(&library, series, &id)?;
        if old.pack.updated_at != revision || old.source.as_ref() != Some(&draft.source) {
            return Err("stale".into());
        }
        library.retain(|p| p.pack.id != id);
    }
    if library.iter().any(|p| {
        p.pack.id == id
            || (p.pins.contains_key(&series) && p.source.as_ref() == Some(&draft.source))
    }) {
        return Err("linked".into());
    }
    library.insert(
        0,
        StoredPack {
            pins: [(series, draft.note.updated_at.clone())].into(),
            pack: draft.note,
            retained: Vec::new(),
            source: Some(draft.source),
        },
    );
    save_packs_to_path(path, &library)?;
    Ok(id)
}

fn revoke(path: &Path, series: Uuid, id: &str) -> Result<(), String> {
    let mut library = load_packs_from_path(path)?;
    linked(&library, series, id)?;
    library.retain(|p| p.pack.id != id);
    save_packs_to_path(path, &library)
}

/// Replace this note's text in one project only. Other projects and the brief are untouched.
pub(crate) fn attach_voice(
    path: &Path,
    series: Uuid,
    note: Uuid,
    title: &str,
    content: &str,
) -> Result<String, String> {
    let mut pack = build_pack(SaveContextPackInput {
        id: None,
        title: title.to_owned(),
        source_label: Some("Voice note".into()),
        content: content.to_owned(),
    })
    .map_err(|_| "empty")?;
    if pack.over_budget {
        return Err("large".into());
    }
    pack.source_kind = "voice-note".into();
    let mut library = load_packs_from_path(path)?;
    if let Some(existing) = library.iter().find(|p| matches!(p.source, Some(Source::Voice(id)) if id == note)) {
        pack.id = existing.pack.id.clone();
    }
    library.retain(|p| !matches!(p.source, Some(Source::Voice(id)) if id == note));
    let id = pack.id.clone();
    library.insert(
        0,
        StoredPack {
            pins: [(series, pack.updated_at.clone())].into(),
            pack,
            retained: Vec::new(),
            source: Some(Source::Voice(note)),
        },
    );
    save_packs_to_path(path, &library)?;
    Ok(id)
}

pub(crate) fn detach_voice(path: &Path, note: Uuid) -> Result<Option<String>, String> {
    let mut library = load_packs_from_path(path)?;
    let removed = library
        .iter()
        .find(|pack| matches!(pack.source, Some(Source::Voice(id)) if id == note))
        .map(|pack| pack.pack.id.clone());
    let before = library.len();
    library.retain(|pack| !matches!(pack.source, Some(Source::Voice(id)) if id == note));
    if library.len() != before {
        save_packs_to_path(path, &library)?;
    }
    Ok(removed)
}

/// Note id, project id and pack id for text that is still pinned to exactly one project.
pub(crate) fn voice_links(path: &Path) -> Result<Vec<(Uuid, Uuid, String)>, String> {
    let library = load_packs_from_path(path)?;
    let mut links = Vec::new();
    for pack in library {
        let Some(Source::Voice(note)) = pack.source else { continue };
        if pack.pins.len() == 1 {
            let (series, version) = pack.pins.iter().next().unwrap();
            if version == &pack.pack.updated_at {
                links.push((note, *series, pack.pack.id));
            }
        }
    }
    Ok(links)
}

#[tauri::command]
pub(crate) async fn preview_note(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, Arc<AppState>>,
    pending: State<'_, Pending>,
    series_id: Uuid,
    id: Option<String>,
    provider: Option<Provider>,
) -> Result<Option<Preview>, String> {
    crate::require_main_window(&window)?;
    let mut slot = pending.0.try_lock().map_err(|_| "busy")?;
    *slot = None;
    let picked = if id.is_none() {
        let Some(file) = app
            .dialog()
            .file()
            .add_filter(
                if provider.is_some() {
                    "Markdown / Text"
                } else {
                    "Markdown"
                },
                if provider.is_some() {
                    &["md", "markdown", "txt"]
                } else {
                    &["md", "markdown"]
                },
            )
            .blocking_pick_file()
        else {
            return Ok(None);
        };
        Some(file.into_path().map_err(|_| "note")?)
    } else {
        None
    };
    let _io = state.context_lock.lock().await;
    let path = context_packs_path(&app)?;
    let library = load_packs_from_path(&path)?;
    let draft = if let Some(id) = id {
        let item = linked(&library, series_id, &id)?;
        item.source
            .clone()
            .ok_or("stale")?
            .preview(series_id, Some(&item.pack))?
    } else {
        let file = picked.ok_or("note")?;
        match provider {
            Some(p) => Source::Synced(p, file),
            None => Source::Markdown(file),
        }
        .preview(series_id, None)?
    };
    *slot = Some(draft);
    Ok(slot.clone())
}

#[tauri::command]
pub(crate) async fn update_note(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, Arc<AppState>>,
    pending: State<'_, Pending>,
    series_id: Uuid,
    token: Option<Uuid>,
    remove: Option<String>,
) -> Result<Vec<Reference>, String> {
    crate::require_main_window(&window)?;
    let mut slot = pending.0.try_lock().map_err(|_| "busy")?;
    let _edit = state.edit_materials().await;
    let _io = state.context_lock.lock().await;
    let _archive = state.archive_lock.lock().await;
    series::require_series(&app, series_id)?;
    let path = context_packs_path(&app)?;
    let id = match (token, remove) {
        (Some(token), None) => {
            let draft = slot.take().filter(|d| d.token == token).ok_or("stale")?;
            approve(&path, series_id, draft)?
        }
        (None, Some(id)) => {
            revoke(&path, series_id, &id)?;
            *slot = None;
            id
        }
        _ => return Err("stale".into()),
    };
    if state.inner.lock().await.context_source_changed(&id, None) {
        crate::broadcast_snapshot(&app, state.inner());
    }
    references(&path, series_id, None)
}

#[cfg(all(test, any(windows, target_os = "macos")))]
mod tests {
    use super::*;
    use crate::context::{approved_materials, meeting_packs, unlink_series};
    use std::fs;

    fn synced_file(provider: Provider, name: &str) {
        let project = Uuid::new_v4();
        let dir = std::env::temp_dir()
            .canonicalize()
            .unwrap()
            .join(project.to_string());
        fs::create_dir(&dir).unwrap();
        let path = dir.join("library.json");
        let file = dir.join("Plan.txt");
        let src = Source::Synced(provider, file.clone());
        fs::write(&file, "First approved plan").unwrap();
        let draft = src.clone().preview(project, None).unwrap();
        assert_eq!(draft.note.source_label, name);
        assert!(
            !serde_json::to_string(&draft)
                .unwrap()
                .contains(dir.to_str().unwrap())
        );
        let id = approve(&path, project, draft.clone()).unwrap();
        fs::write(&file, "Second proposal").unwrap();
        let update = src.clone().preview(project, Some(&draft.note)).unwrap();
        assert_eq!(
            approved_materials(&path, project).unwrap()[0].content,
            "First approved plan"
        );
        fs::write(&file, "Third proposal").unwrap();
        assert!(approve(&path, project, update).is_err());
        let update = src.clone().preview(project, Some(&draft.note)).unwrap();
        approve(&path, project, update.clone()).unwrap();
        assert_eq!(
            approved_materials(&path, project).unwrap()[0].content,
            "Third proposal"
        );
        let old = src.preview(project, Some(&update.note)).unwrap();
        fs::write(&file, [0xff, 0xfe]).unwrap();
        assert!(approved_materials(&path, project).unwrap().is_empty());
        assert!(meeting_packs(&path, Some(project), std::slice::from_ref(&id)).is_err());
        assert!(references(&path, project, None).unwrap()[0].unavailable);
        fs::remove_file(&file).unwrap();
        assert!(approved_materials(&path, project).unwrap().is_empty());
        assert!(meeting_packs(&path, Some(project), std::slice::from_ref(&id)).is_err());
        assert!(references(&path, project, None).unwrap()[0].unavailable);
        revoke(&path, project, &id).unwrap();
        fs::write(&file, "Third proposal").unwrap();
        assert!(approve(&path, project, old).is_err());
        assert!(references(&path, project, None).unwrap().is_empty());
        assert_eq!(fs::read_to_string(&file).unwrap(), "Third proposal");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn google_drive_selected_file() {
        synced_file(Provider::GoogleDrive, "Google Drive");
    }
    #[test]
    fn one_drive_selected_file() {
        synced_file(Provider::OneDrive, "OneDrive");
    }
    #[test]
    fn sharepoint_selected_file() {
        synced_file(Provider::SharePoint, "SharePoint");
    }

    #[test]
    fn approval_is_scoped_and_revocation_invalidates_old_previews() {
        let project = Uuid::new_v4();
        let other = Uuid::new_v4();
        let dir = std::env::temp_dir()
            .canonicalize()
            .unwrap()
            .join(project.to_string());
        fs::create_dir(&dir).unwrap();
        let path = dir.join("library.json");
        let file = dir.join("Plan.md");
        let source = Source::Markdown(file.clone());
        fs::write(&file, "First [[Other]]\npassword: \"sample with space\"").unwrap();
        fs::write(dir.join("Other.md"), "Out of scope").unwrap();
        let draft = source.clone().preview(project, None).unwrap();
        let dto = serde_json::to_string(&draft).unwrap();
        assert!(!dto.contains("sample with space") && !dto.contains("Out of scope"));
        assert!(!dto.contains(dir.to_str().unwrap()));
        assert!(draft.note.content.contains("[REDACTED_SECRET]"));
        assert!(!path.exists());
        assert!(approve(&path, other, draft.clone()).is_err());
        let id = approve(&path, project, draft.clone()).unwrap();
        assert!(approve(&path, project, draft.clone()).is_err());
        assert!(references(&path, other, None).unwrap().is_empty());
        assert!(meeting_packs(&path, None, &[]).unwrap().is_empty());
        assert!(meeting_packs(&path, Some(other), std::slice::from_ref(&id)).is_err());
        assert_eq!(
            meeting_packs(&path, Some(project), std::slice::from_ref(&id))
                .unwrap()
                .len(),
            1
        );
        fs::write(&file, "Second").unwrap();
        let changed = source.clone().preview(project, Some(&draft.note)).unwrap();
        assert!(
            approved_materials(&path, project).unwrap()[0]
                .content
                .starts_with("First")
        );
        approve(&path, project, changed.clone()).unwrap();
        assert!(approve(&path, project, changed.clone()).is_err());
        assert_eq!(
            approved_materials(&path, project).unwrap()[0].content,
            "Second"
        );
        let stale = source
            .clone()
            .preview(project, Some(&changed.note))
            .unwrap();
        assert!(revoke(&path, other, &id).is_err());
        revoke(&path, project, &id).unwrap();
        assert!(approve(&path, project, stale).is_err());
        assert!(approved_materials(&path, project).unwrap().is_empty());
        assert_eq!(fs::read_to_string(&file).unwrap(), "Second");
        #[cfg(unix)]
        {
            let alias = dir.join("Alias.md");
            std::os::unix::fs::symlink(&file, &alias).unwrap();
            assert!(Source::Markdown(alias).preview(project, None).is_err());
        }
        approve(&path, project, source.preview(project, None).unwrap()).unwrap();
        unlink_series(&path, project, || Ok(())).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "[]");
        fs::remove_dir_all(dir).unwrap();
    }
}
