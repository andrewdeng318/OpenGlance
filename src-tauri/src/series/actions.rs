//! A private action belongs to one series. Only explicit user edits are persisted.
use super::{Library, evidence, load, save};
use crate::{archive, state::AppState};
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
    sync::Arc,
};
use tauri::{AppHandle, State, WebviewWindow};
use uuid::Uuid;

#[derive(Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
enum Status {
    Open,
    Blocked,
    Closed,
}

#[derive(Clone, Serialize, Deserialize)]
struct Fields {
    title: String,
    status: Status,
    owner: Option<String>,
    due: Option<NaiveDate>,
    reason: Option<String>,
}

#[derive(Serialize, Deserialize)]
pub(super) struct Stored {
    fields: Fields,
    sources: BTreeMap<String, BTreeSet<Uuid>>,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
enum Change {
    Put {
        id: Option<Uuid>,
        fields: Fields,
        keys: BTreeSet<String>,
    },
    Remove {
        id: Uuid,
    },
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Request {
    series_id: Uuid,
    evidence_revision: String,
    revision: Option<Uuid>,
    change: Option<Change>,
}

#[derive(Serialize)]
struct Row {
    #[serde(flatten)]
    fields: Fields,
    keys: Vec<String>,
}

#[derive(Serialize)]
pub struct Board {
    revision: Option<Uuid>,
    actions: BTreeMap<Uuid, Row>,
}

pub(super) fn detach(lib: &mut Library, series: Uuid, session: Uuid) {
    if let Some(tasks) = lib.actions.get_mut(&series) {
        tasks.retain(|_, task| {
            for sources in task.sources.values_mut() {
                sources.remove(&session);
            }
            task.sources.values().all(|ids| !ids.is_empty())
        });
    }
}

fn checked(text: Option<String>, max: usize) -> Result<Option<String>, String> {
    let Some(text) = text else { return Ok(None) };
    let text = text.trim();
    if text.chars().count() > max || text.chars().any(char::is_control) {
        return Err("invalid".into());
    }
    Ok((!text.is_empty()).then(|| text.to_owned()))
}

fn board(dir: &Path, req: Request) -> Result<Board, String> {
    let data = evidence(dir, req.series_id)?;
    if data.revision != req.evidence_revision {
        return Err("stale".into());
    }
    let mut lib = load(dir)?;
    if req.change.is_some() && req.revision != lib.revision {
        return Err("conflict".into());
    }
    let current: BTreeMap<_, BTreeSet<_>> = data
        .items
        .into_iter()
        .map(|item| (item.key, item.sources.into_iter().collect()))
        .collect();
    let tasks = lib.actions.entry(req.series_id).or_default();
    // An unrelated meeting repeating an old line cannot revive an orphaned task.
    // Temporarily unavailable notes hide a row without destroying it on another edit.
    let visible = |task: &Stored| {
        task.sources.iter().all(|(key, sources)| {
            current
                .get(key)
                .is_some_and(|ids| !ids.is_disjoint(sources))
        })
    };
    let writing = req.change.is_some();
    match req.change {
        Some(Change::Put {
            id,
            mut fields,
            keys,
        }) => {
            if keys.is_empty() || id.is_some_and(|id| !tasks.get(&id).is_some_and(visible)) {
                return Err("invalid".into());
            }
            if tasks.iter().any(|(other, t)| {
                Some(*other) != id && keys.iter().any(|key| t.sources.contains_key(key))
            }) {
                return Err("duplicate".into());
            }
            let mut sources = BTreeMap::new();
            for key in keys {
                let ids = current.get(&key).ok_or("stale")?;
                sources.insert(key, ids.clone());
            }
            fields.title = checked(Some(fields.title), 240)?.ok_or("invalid")?;
            fields.owner = checked(fields.owner, 100)?;
            fields.reason = if fields.status == Status::Blocked {
                checked(fields.reason, 500)?
            } else {
                None
            };
            tasks.insert(id.unwrap_or_else(Uuid::new_v4), Stored { fields, sources });
        }
        Some(Change::Remove { id }) => {
            tasks.remove(&id).ok_or("invalid")?;
        }
        None => {}
    }
    let actions = tasks
        .iter()
        .filter(|(_, task)| visible(task))
        .map(|(id, task)| {
            (
                *id,
                Row {
                    keys: task.sources.keys().cloned().collect(),
                    fields: task.fields.clone(),
                },
            )
        })
        .collect();
    if writing {
        save(dir, &mut lib)?;
    }
    Ok(Board {
        revision: lib.revision,
        actions,
    })
}

#[tauri::command]
pub async fn series_actions(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, Arc<AppState>>,
    request: Request,
) -> Result<Board, String> {
    crate::require_main_window(&window)?;
    let _lock = state.archive_lock.lock().await;
    if !state.inner.lock().await.settings.save_answers {
        return Err("disabled".into());
    }
    let dir = archive::sessions_dir(&app)?;
    tauri::async_runtime::spawn_blocking(move || board(&dir, request))
        .await
        .map_err(|_| "storage")?
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::series::{Change as Membership, forget, tests::add, update};
    use std::fs;

    #[test]
    fn repeated_commitment_stays_scoped_and_survives_until_last_source_is_removed() {
        let dir = std::env::temp_dir().join(format!("actions-{}", Uuid::new_v4()));
        fs::create_dir(&dir).unwrap();
        let mut lib = Library::default();
        let mut groups = vec![];
        for name in ["Pilot", "Other"] {
            lib = update(
                &dir,
                lib.revision,
                Some(Membership::Create { name: name.into() }),
            )
            .unwrap();
            let id = *lib.series.iter().find(|(_, n)| *n == name).unwrap().0;
            let sessions = [
                add(&dir, 24, "- Prepare demo"),
                add(&dir, 2, "- Prepare demo"),
            ];
            lib = update(
                &dir,
                lib.revision,
                Some(Membership::Assign {
                    from: None,
                    to: Some(id),
                    sessions: sessions.into_iter().collect(),
                }),
            )
            .unwrap();
            groups.push((id, sessions));
        }
        let (first, [a, b]) = groups[0];
        let query = |series_id, change| {
            let evidence_revision = evidence(&dir, series_id).unwrap().revision;
            board(
                &dir,
                Request {
                    series_id,
                    evidence_revision,
                    revision: load(&dir).unwrap().revision,
                    change,
                },
            )
        };
        let key = evidence(&dir, first).unwrap().items[0].key.clone();
        let put = |id, status| Change::Put {
            id,
            fields: Fields {
                title: "Demo".into(),
                status,
                reason: Some("Waiting for access".into()),
                owner: None,
                due: None,
            },
            keys: BTreeSet::from([key.clone()]),
        };
        let result = query(first, Some(put(None, Status::Blocked))).unwrap();
        let id = *result.actions.keys().next().unwrap();
        assert!(query(first, Some(put(None, Status::Open))).is_err());
        assert!(query(groups[1].0, None).unwrap().actions.is_empty());
        let result = query(first, Some(put(Some(id), Status::Closed))).unwrap();
        assert!(result.actions[&id].fields.reason.is_none());
        query(first, Some(put(Some(id), Status::Open))).unwrap();
        forget(&dir, &a.to_string()).unwrap();
        let list = query(first, None).unwrap();
        assert!(list.actions[&id].fields.status == Status::Open);
        assert!(list.actions[&id].fields.owner.is_none());
        forget(&dir, &b.to_string()).unwrap();
        assert!(load(&dir).unwrap().actions[&first].is_empty());
        fs::remove_dir_all(dir).unwrap();
    }
}
