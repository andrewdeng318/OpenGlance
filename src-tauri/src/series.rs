//! Private series membership, approved briefs and spelling rules. Consent is never persisted here.
pub(crate) mod access;
pub(crate) mod actions;
pub(crate) mod brief;
pub(crate) mod contacts;
pub(crate) mod edition;
pub(crate) mod vocabulary;
use crate::{archive, context, review, state::AppState};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    fs,
    path::Path,
    sync::Arc,
};
use tauri::{AppHandle, State, WebviewWindow};
use uuid::Uuid;

const FILE: &str = ".meeting-series";

#[derive(Default, Serialize, Deserialize)]
pub struct Library {
    revision: Option<Uuid>,
    series: BTreeMap<Uuid, String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    vocabulary: BTreeMap<Uuid, Vec<vocabulary::Term>>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    recap_headings: BTreeMap<Uuid, Vec<String>>,
    members: BTreeMap<Uuid, Uuid>,
    #[serde(default)]
    titles: BTreeMap<Uuid, String>,
    #[serde(default)]
    briefs: BTreeMap<Uuid, edition::History>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    actions: BTreeMap<Uuid, BTreeMap<Uuid, actions::Stored>>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    contacts: BTreeMap<Uuid, Vec<contacts::Link>>,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Change {
    Create {
        name: String,
    },
    Rename {
        id: Uuid,
        name: String,
    },
    Delete {
        id: Uuid,
    },
    Assign {
        from: Option<Uuid>,
        to: Option<Uuid>,
        sessions: BTreeSet<Uuid>,
    },
}

fn load(dir: &Path) -> Result<Library, String> {
    let path = dir.join(FILE);
    match fs::symlink_metadata(&path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Library::default()),
        Ok(meta) if meta.is_file() => {
            let data = fs::read(path).map_err(|_| "storage")?;
            let lib: Library = serde_json::from_slice(&data).map_err(|_| "corrupt")?;
            if lib.revision.is_none() || lib.members.values().any(|id| !lib.series.contains_key(id))
            {
                return Err("corrupt".into());
            }
            Ok(lib)
        }
        _ => Err("storage".into()),
    }
}

fn save(dir: &Path, lib: &mut Library) -> Result<(), String> {
    lib.revision = Some(Uuid::new_v4());
    let data = serde_json::to_vec(lib).map_err(|_| "storage")?;
    context::atomic_write_private(&dir.join(FILE), &data).map_err(|_| "storage".into())
}

pub(crate) fn forget(dir: &Path, session: &str) -> Result<(), String> {
    // A damaged secondary index must neither block erasure nor be overwritten.
    // Evidence is always resolved from the original meeting by its full UUID.
    let mut lib = match load(dir) {
        Err(e) if e == "corrupt" => return Ok(()),
        other => other?,
    };
    let id = Uuid::parse_str(session).map_err(|_| "invalid")?;
    if let Some(parent) = lib.members.remove(&id) {
        actions::detach(&mut lib, parent, id);
        lib.briefs.remove(&parent);
        lib.titles.remove(&id);
        save(dir, &mut lib)?;
    }
    Ok(())
}

// Narrow file discovery by prefix, then validate the full ID from the archive itself.
fn visit(
    dir: &Path,
    ids: &BTreeSet<Uuid>,
    mut found: impl FnMut(Uuid, DateTime<Utc>, bool, archive::SavedDetail),
) -> Result<(), String> {
    if ids.is_empty() {
        return Ok(());
    }
    let prefixes: HashSet<_> = ids
        .iter()
        .map(|id| id.to_string()[..8].to_owned())
        .collect();
    archive::visit_sessions(
        dir,
        |name| name.split(['-', '.']).any(|part| prefixes.contains(part)),
        |summary, detail| {
            if let Ok(id) = Uuid::parse_str(&summary.session_id)
                && ids.contains(&id)
            {
                found(id, summary.started_at, summary.ended_at.is_some(), detail);
            }
        },
    )
    .map_err(|_| "storage".into())
}

#[cfg(test)]
fn update(dir: &Path, expected: Option<Uuid>, change: Option<Change>) -> Result<Library, String> {
    update_with_packs(dir, expected, change, &dir.join("context_packs.json"))
}

fn update_with_packs(dir: &Path, expected: Option<Uuid>, change: Option<Change>, packs: &Path) -> Result<Library, String> {
    let mut lib = load(dir)?;
    context::recover_unlink(packs, |id| {
        context::sync_directory(dir)?;
        Ok(lib.series.contains_key(&id))
    })?;
    let Some(change) = change else { return Ok(lib) };
    if lib.revision != expected {
        return Err("stale".into());
    }
    match change {
        Change::Create { ref name } | Change::Rename { ref name, .. } => {
            let id = match change {
                Change::Rename { id, .. } if lib.series.contains_key(&id) => id,
                Change::Create { .. } => Uuid::new_v4(),
                _ => return Err("invalid".into()),
            };
            let name = name.trim();
            if name.is_empty() || name.chars().count() > 120 || name.chars().any(char::is_control) {
                return Err("invalid".into());
            }
            if lib
                .series
                .iter()
                .any(|(key, other)| *key != id && other.eq_ignore_ascii_case(name))
            {
                return Err("duplicate".into());
            }
            if lib.series.get(&id).is_some_and(|old| old == name) {
                return Ok(lib);
            }
            lib.series.insert(id, name.into());
        }
        Change::Delete { id } => {
            lib.series.remove(&id).ok_or("invalid")?;
            lib.actions.remove(&id);
            lib.contacts.remove(&id);
            lib.members.retain(|_, parent| *parent != id);
            lib.vocabulary.remove(&id);
            lib.recap_headings.remove(&id);
            lib.briefs.remove(&id);
            lib.titles.retain(|id, _| lib.members.contains_key(id));
            context::unlink_series(packs, id, || {
                save(dir, &mut lib)?;
                context::sync_directory(dir)
            })?;
            return Ok(lib);
        }
        Change::Assign { from, to, sessions } => {
            if sessions.is_empty()
                || from == to
                || [from, to]
                    .into_iter()
                    .flatten()
                    .any(|id| !lib.series.contains_key(&id))
            {
                return Err("invalid".into());
            }
            let mut pending = BTreeSet::new();
            for id in sessions {
                let current = lib.members.get(&id).copied();
                if current == to {
                    continue;
                }
                if current != from {
                    return Err("conflict".into());
                }
                pending.insert(id);
            }
            if pending.is_empty() {
                return Ok(lib);
            }
            if to.is_some() {
                let mut saved = HashMap::new();
                visit(dir, &pending, |id, _, ended, _| {
                    saved.insert(id, ended);
                })?;
                if pending.iter().any(|id| saved.get(id) != Some(&true)) {
                    return Err("unavailable".into());
                }
            }
            if let Some(parent) = from {
                lib.briefs.remove(&parent);
            }
            for id in pending {
                if let Some(parent) = from {
                    actions::detach(&mut lib, parent, id);
                }
                if let Some(parent) = to {
                    lib.members.insert(id, parent);
                } else {
                    lib.members.remove(&id);
                    lib.titles.remove(&id);
                }
            }
        }
    }
    save(dir, &mut lib)?;
    Ok(lib)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Source {
    session_id: Uuid,
    started_at: Option<DateTime<Utc>>,
    status: &'static str,
    digest: Option<String>,
}

#[derive(Serialize)]
struct Item {
    key: String,
    heading: String,
    text: String,
    sources: Vec<Uuid>,
}

#[derive(Serialize)]
pub struct Evidence {
    revision: String,
    #[serde(rename = "closedSources")]
    closed_sources: BTreeMap<String, BTreeSet<Uuid>>,
    sources: Vec<Source>,
    items: Vec<Item>,
    approved: Option<edition::View>,
    previous: Option<edition::View>,
}

impl Evidence {
    fn refresh_actions(&mut self, lib: &Library, series_id: Uuid) {
        self.closed_sources = actions::closed_sources(lib, series_id, &self.items);
        self.revision = digest(&(series_id, &self.sources, &self.items, &self.closed_sources));
    }
}

fn digest(data: &impl Serialize) -> String {
    let bytes = serde_json::to_vec(data).expect("serializable series evidence");
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn evidence(dir: &Path, series_id: Uuid) -> Result<Evidence, String> {
    scoped_evidence(dir, series_id, None, None)
}

fn scoped_evidence(
    dir: &Path,
    series_id: Uuid,
    focus: Option<Uuid>,
    agenda_keys: Option<&BTreeSet<String>>,
) -> Result<Evidence, String> {
    evidence_from_library(dir, &load(dir)?, series_id, focus, agenda_keys)
}

fn evidence_from_library(
    dir: &Path,
    lib: &Library,
    series_id: Uuid,
    focus: Option<Uuid>,
    agenda_keys: Option<&BTreeSet<String>>,
) -> Result<Evidence, String> {
    if !lib.series.contains_key(&series_id) {
        return Err("invalid".into());
    }
    let ids: BTreeSet<_> = lib
        .members
        .iter()
        .filter_map(|(id, parent)| (*parent == series_id).then_some(*id))
        .collect();
    let mut rows = HashMap::new();
    visit(dir, &ids, |id, started, ended, detail| {
        let notes = if ended {
            review::series_notes(dir, &id.to_string(), &detail)
        } else {
            Err("unavailable".into())
        };
        rows.insert(id, (started, notes));
    })?;
    let mut sources = Vec::new();
    let mut notes = BTreeMap::new();
    for session_id in ids {
        let row = rows.remove(&session_id);
        let started_at = row.as_ref().map(|r| r.0);
        let source_digest = row.as_ref().and_then(|(time, notes)| {
            notes
                .as_ref()
                .ok()?
                .as_ref()
                .map(|text| digest(&(time, text)))
        });
        let status = match row {
            Some((time, Ok(Some(text)))) => {
                notes.insert((time, session_id), text);
                "ready"
            }
            Some((_, Ok(None))) => "pending",
            Some((_, Err(e))) if e == "stale" => "stale",
            _ => "unavailable",
        };
        sources.push(Source {
            session_id,
            started_at,
            status,
            digest: source_digest,
        });
    }
    sources.sort_by_key(|s| (s.started_at, s.session_id));

    // Only combine exact duplicates under the same heading. Conflicts remain visible.
    let mut items: Vec<Item> = Vec::new();
    let mut positions = HashMap::new();
    for ((_, id), summary) in notes {
        let mut heading = "";
        for line in summary.lines().map(str::trim).filter(|s| !s.is_empty()) {
            if let Some(title) = line.strip_prefix("## ") {
                heading = title.trim();
                continue;
            }
            let text = line
                .strip_prefix("- ")
                .or_else(|| line.strip_prefix("* "))
                .unwrap_or(line)
                .trim();
            let key = (heading.to_owned(), text.to_owned());
            let index = *positions.entry(key).or_insert_with(|| {
                items.push(Item {
                    key: digest(&(heading, text)),
                    heading: heading.into(),
                    text: text.into(),
                    sources: Vec::new(),
                });
                items.len() - 1
            });
            let refs = &mut items[index].sources;
            if refs.last() != Some(&id) {
                refs.push(id);
            }
        }
    }
    let mut data = Evidence {
        revision: String::new(),
        closed_sources: BTreeMap::new(),
        sources,
        items,
        approved: None,
        previous: None,
    };
    data.refresh_actions(lib, series_id);
    if let Some(history) = lib.briefs.get(&series_id) {
        data.approved = history.current.view(&data, focus, agenda_keys);
        if focus.is_none() && agenda_keys.is_none() {
            data.previous = history.previous.as_ref().and_then(|p| p.view(&data, None, None));
        }
    }
    if (focus.is_some() || agenda_keys.is_some()) && data.approved.is_none() {
        return Err("stale".into());
    }
    Ok(data)
}

pub(crate) fn link_saved(
    dir: &Path,
    series_id: Uuid,
    session: &str,
    title: &str,
) -> Result<(), String> {
    // Only link an ended meeting after a successful local write.
    let mut lib = load(dir)?;
    let id = Uuid::parse_str(session).map_err(|_| "invalid")?;
    if !lib.series.contains_key(&series_id) {
        return Err("stale".into());
    }
    if let Some(existing) = lib.members.get(&id) {
        return if *existing == series_id {
            Ok(())
        } else {
            Err("conflict".into())
        };
    }
    let mut saved = false;
    visit(dir, &BTreeSet::from([id]), |_, _, ended, _| saved = ended)?;
    if !saved {
        return Err("unavailable".into());
    }
    lib.members.insert(id, series_id);
    if !title.trim().is_empty() {
        lib.titles
            .insert(id, context::redact_secrets(title.trim()).0);
    }
    save(dir, &mut lib)
}

pub(crate) fn require_series(app: &AppHandle, id: Uuid) -> Result<(), String> {
    if !load(&archive::sessions_dir(app)?)?.series.contains_key(&id) {
        return Err("stale".into());
    }
    Ok(())
}

#[tauri::command]
pub async fn series_materials(
    app: AppHandle, window: WebviewWindow, state: State<'_, Arc<AppState>>,
    series_id: Uuid, edit: Option<context::Pin>,
) -> Result<Vec<context::Reference>, String> {
    crate::require_main_window(&window)?;
    let _edit = if edit.is_some() { Some(state.edit_materials().await) } else { None };
    let _io = state.context_lock.lock().await;
    let _archive = state.archive_lock.lock().await;
    require_series(&app, series_id)?;
    context::references(&context::context_packs_path(&app)?, series_id, edit)
}

#[tauri::command]
pub async fn meeting_series(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, Arc<AppState>>,
    revision: Option<Uuid>,
    change: Option<Change>,
) -> Result<Library, String> {
    crate::require_main_window(&window)?;
    let _edit = if matches!(&change, Some(Change::Delete { .. } | Change::Assign { .. })) {
        Some(state.edit_materials().await)
    } else {
        None
    };
    let _io = state.context_lock.lock().await;
    let _lock = state.archive_lock.lock().await;
    if let Some(Change::Delete { id }) = &change {
        ensure_inactive(&state, *id).await?;
    }
    let changed = match &change {
        Some(Change::Delete { id } | Change::Rename { id, .. }) => Some(*id),
        Some(Change::Assign { from, .. }) => *from,
        _ => None,
    };
    let dir = archive::sessions_dir(&app)?;
    let packs = context::context_packs_path(&app)?;
    let mut result = tauri::async_runtime::spawn_blocking(move || update_with_packs(&dir, revision, change, &packs))
        .await
        .map_err(|_| "storage")??;
    // Only the scoped vocabulary command returns the terms for one series.
    result.vocabulary.clear();
    result.recap_headings.clear();
    // Only the scoped actions command may disclose action titles and ownership.
    result.actions.clear();
    result.contacts.clear();
    if let Some(id) = changed {
        edition::invalidate(&app, &state, &format!("series:{id}")).await;
    }
    Ok(result)
}

pub(crate) fn recover_materials(app: &AppHandle) -> Result<(), String> {
    context::recover_unlink(&context::context_packs_path(app)?, |id| {
        let dir = archive::sessions_dir(app)?;
        context::sync_directory(&dir)?;
        Ok(load(&dir)?.series.contains_key(&id))
    })
}

// The archive lock serializes this check with session start and end.
async fn ensure_inactive(state: &AppState, id: Uuid) -> Result<(), String> {
    if state.inner.lock().await.series_link.as_ref().is_some_and(|(active, _)| *active == id) {
        return Err("busy".into());
    }
    Ok(())
}

#[tauri::command]
pub async fn series_evidence(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, Arc<AppState>>,
    series_id: Uuid,
    focus_id: Option<Uuid>,
    agenda_keys: Option<BTreeSet<String>>,
    preparation: Option<bool>,
    calendar: Option<bool>,
    inspect: Option<Uuid>,
) -> Result<Evidence, String> {
    crate::require_main_window(&window)?;
    let _lock = state.archive_lock.lock().await;
    if !state.inner.lock().await.settings.save_answers {
        return Err("disabled".into());
    }
    tauri::async_runtime::spawn_blocking(move || {
        let dir = archive::sessions_dir(&app)?;
        let lib = load(&dir)?;
        let mut data = evidence_from_library(&dir, &lib, series_id, focus_id, agenda_keys.as_ref())?;
        if preparation == Some(true) || inspect.is_some() {
            edition::Edition::preparation(&mut data, inspect)?;
            if calendar == Some(true) && inspect.is_none() && focus_id.is_none() && agenda_keys.is_none() {
                if let Some(view) = &mut data.approved {
                    view.include_calendar_actions(&lib, series_id);
                }
            }
        }
        Ok(data)
    })
    .await
    .map_err(|_| "storage")?
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{ModelMode, SessionRecord, Settings};
    use chrono::Duration;
    use serde_json::json;

    pub(super) fn add(dir: &Path, age: i64, note: &str) -> Uuid {
        let mut m = SessionRecord::new(ModelMode::Local);
        m.started_at -= Duration::days(age);
        m.ended_at = Some(m.started_at + Duration::minutes(age % 103 + 1));
        let id = Uuid::parse_str(&m.session_id).unwrap();
        archive::persist_session_in_dir(dir, &m, &Settings::default(), &Default::default());
        let detail = serde_json::to_value(review::open(dir, &m.session_id).unwrap()).unwrap();
        let file = dir.join(format!("{id}.review"));
        let data = json!({
            "sessionId":id,"revision":Uuid::new_v4(),"model":"test","edited":false,
            "summary":note,"sourceFingerprint":detail["fingerprint"],"followups":[]
        });
        context::atomic_write_private(&file, data.to_string().as_bytes()).unwrap();
        id
    }

    #[test]
    fn combines_all_members_in_meeting_order_without_implicit_moves_or_duplicate_saves() {
        let dir = std::env::temp_dir().join(format!("series-{}", Uuid::new_v4()));
        fs::create_dir(&dir).unwrap();
        let mut lib = load(&dir).unwrap();
        let mut groups = Vec::new();
        for (count, name) in [(24, "Project"), (7, "Weekly"), (2, "Workshop")] {
            lib = update(
                &dir,
                lib.revision,
                Some(Change::Create { name: name.into() }),
            )
            .unwrap();
            let group = *lib.series.iter().find(|(_, n)| *n == name).unwrap().0;
            groups.push(group);
            let sessions = (1..=count).map(|n| {
                add(&dir, n*n, &format!("## Actions\n- {name} task\n- {name} task\n## Decisions\n- {name} item {n}"))
            }).collect::<BTreeSet<_>>();
            let assign = || {
                Some(Change::Assign {
                    from: None,
                    to: Some(group),
                    sessions: sessions.clone(),
                })
            };
            lib = update(&dir, lib.revision, assign()).unwrap();
            assert_eq!(
                lib.revision,
                update(&dir, lib.revision, assign()).unwrap().revision
            );
            assert_eq!(evidence(&dir, group).unwrap().sources.len(), count as usize);
        }
        let group = groups[0];
        let latest = add(&dir, 0, "## Decisions\n- New item");
        let oldest = add(&dir, 740, "## Decisions\n- Older item");
        let rev = lib.revision;
        for (id, total) in [(latest, 25), (oldest, 26)] {
            lib = update(
                &dir,
                lib.revision,
                Some(Change::Assign {
                    from: None,
                    to: Some(group),
                    sessions: BTreeSet::from([id]),
                }),
            )
            .unwrap();
            assert_eq!(evidence(&dir, group).unwrap().sources.len(), total);
        }
        assert!(update(&dir, rev, Some(Change::Delete { id: group })).is_err());
        let out = evidence(&dir, group).unwrap();
        assert_eq!(out.sources.first().unwrap().session_id, oldest);
        assert_eq!(out.sources.last().unwrap().session_id, latest);
        assert_eq!(out.items.len(), 27);
        assert_eq!(
            out.items
                .iter()
                .find(|item| item.text == "Project task")
                .unwrap()
                .sources
                .len(),
            24
        );
        assert!(
            out.items
                .iter()
                .all(|item| !item.text.contains("Weekly") && !item.text.contains("Workshop"))
        );
        for (i, n) in [(1, 7), (2, 2)] {
            assert_eq!(evidence(&dir, groups[i]).unwrap().sources.len(), n);
        }
        assert!(!fs::read_to_string(dir.join(FILE)).unwrap().contains("task"));
        let move_one = |from| {
            Some(Change::Assign {
                from,
                to: Some(groups[1]),
                sessions: BTreeSet::from([latest]),
            })
        };
        assert!(update(&dir, lib.revision, move_one(None)).is_err());
        update(&dir, lib.revision, move_one(Some(group))).unwrap();
        assert!(
            !evidence(&dir, group)
                .unwrap()
                .items
                .iter()
                .any(|i| i.text == "New item")
        );
        archive::delete_session_in_dir(&dir, &oldest.to_string()).unwrap();
        assert_eq!(evidence(&dir, group).unwrap().sources.len(), 24);
        assert!(!load(&dir).unwrap().members.contains_key(&oldest));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn incomplete_or_changed_notes_never_appear_as_current_evidence() {
        let dir = std::env::temp_dir().join(format!("series-{}", Uuid::new_v4()));
        fs::create_dir(&dir).unwrap();
        let lib = update(
            &dir,
            None,
            Some(Change::Create {
                name: "Group".into(),
            }),
        )
        .unwrap();
        let group = *lib.series.keys().next().unwrap();
        let pending = add(&dir, 1, "");
        let stale = add(&dir, 2, "Obsolete decision");
        let bad = dir.join(format!("{stale}.review"));
        let mut notes: serde_json::Value =
            serde_json::from_slice(&fs::read(&bad).unwrap()).unwrap();
        notes["sourceFingerprint"] = json!("changed");
        fs::write(&bad, notes.to_string()).unwrap();
        let assign = |sessions| {
            Some(Change::Assign {
                from: None,
                to: Some(group),
                sessions,
            })
        };
        assert!(
            update(
                &dir,
                lib.revision,
                assign(BTreeSet::from([pending, Uuid::new_v4()]))
            )
            .is_err()
        );
        assert!(load(&dir).unwrap().members.is_empty());
        let lib = update(&dir, lib.revision, assign(BTreeSet::from([pending, stale]))).unwrap();
        let out = evidence(&dir, group).unwrap();
        assert!(out.items.is_empty());
        assert_eq!(
            [out.sources[0].status, out.sources[1].status],
            ["stale", "pending"]
        );
        update(&dir, lib.revision, Some(Change::Delete { id: group })).unwrap();
        assert!(review::open(&dir, &pending.to_string()).is_ok());
        fs::remove_dir_all(dir).unwrap();
    }
}
