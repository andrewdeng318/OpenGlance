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
    #[serde(default, rename = "completedOn", skip_serializing_if = "Option::is_none")]
    completed_on: Option<NaiveDate>,
    #[serde(default, rename = "blockedOn", skip_serializing_if = "Option::is_none")]
    blocked_on: Option<NaiveDate>,
    #[serde(default, rename = "openedOn", skip_serializing_if = "Option::is_none")]
    opened_on: Option<NaiveDate>,
    #[serde(default, rename = "ownerChangedOn", skip_serializing_if = "Option::is_none")]
    owner_changed_on: Option<NaiveDate>,
    #[serde(default, rename = "dueChangedOn", skip_serializing_if = "Option::is_none")]
    due_changed_on: Option<NaiveDate>,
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
        #[serde(default, rename = "repairSources")]
        repair_sources: bool,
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
    sessions: BTreeSet<Uuid>,
    #[serde(rename = "coveredSources")]
    covered_sources: BTreeMap<String, BTreeSet<Uuid>>,
    #[serde(rename = "needsRelink")]
    needs_relink: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Board {
    revision: Option<Uuid>,
    evidence_revision: String,
    closed_sources: BTreeMap<String, BTreeSet<Uuid>>,
    actions: BTreeMap<Uuid, Row>,
    approved: Option<super::edition::View>,
}

pub(super) fn detach(lib: &mut Library, series: Uuid, session: Uuid) {
    if let Some(tasks) = lib.actions.get_mut(&series) {
        tasks.retain(|_, task| {
            for sources in task.sources.values_mut() {
                sources.remove(&session);
            }
            // Keep empty links as repair markers until the final source is gone.
            task.sources.values().any(|ids| !ids.is_empty())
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

// An action only closes the mentions linked when it was saved. An incomplete
// link needs review before it can suppress any of the remaining mentions.
pub(super) fn closed_sources(
    lib: &Library,
    series: Uuid,
    items: &[super::Item],
) -> BTreeMap<String, BTreeSet<Uuid>> {
    let mut closed = BTreeMap::<String, BTreeSet<Uuid>>::new();
    let Some(tasks) = lib.actions.get(&series) else {
        return closed;
    };
    let current: BTreeMap<_, _> = items.iter().map(|i| (&i.key, &i.sources)).collect();
    for task in tasks.values().filter(|t| t.fields.status == Status::Closed) {
        if task.sources.iter().all(|(key, ids)| {
            current.get(key).is_some_and(|refs| refs.iter().any(|id| ids.contains(id)))
        }) {
            for (key, ids) in &task.sources {
                closed.entry(key.clone()).or_default().extend(ids);
            }
        }
    }
    closed
}

pub(super) fn board(dir: &Path, req: Request) -> Result<Board, String> {
    let mut data = evidence(dir, req.series_id)?;
    if data.revision != req.evidence_revision {
        return Err("stale".into());
    }
    let mut lib = load(dir)?;
    if req.change.is_some() && req.revision != lib.revision {
        return Err("conflict".into());
    }
    let current: BTreeMap<_, BTreeSet<_>> = data
        .items
        .iter()
        .map(|item| (item.key.clone(), item.sources.iter().copied().collect()))
        .collect();
    let tasks = lib.actions.entry(req.series_id).or_default();
    // An unrelated meeting repeating an old line cannot revive an orphaned task.
    // Keep partial rows available for repair, but never use them in a draft.
    let active_keys = |task: &Stored| {
        task.sources
            .iter()
            .filter(|(key, sources)| {
                current
                    .get(*key)
                    .is_some_and(|ids| !ids.is_disjoint(sources))
            })
            .map(|(key, _)| key.clone())
            .collect::<Vec<_>>()
    };
    let writing = req.change.is_some();
    match req.change {
        Some(Change::Put {
            id,
            mut fields,
            keys,
            repair_sources,
        }) => {
            let original = id.and_then(|id| tasks.get(&id));
            if keys.is_empty() || id.is_some() && original.is_none() {
                return Err("invalid".into());
            }
            if let Some(task) = original {
                let active = active_keys(task);
                if active.is_empty() || active.len() != task.sources.len() && !repair_sources {
                    return Err("stale".into());
                }
            }
            let mut sources = BTreeMap::new();
            for key in keys {
                let ids = current.get(&key).ok_or("stale")?;
                // Changing a status must never bind a later meeting by accident.
                let bound = original.and_then(|t| t.sources.get(&key)).unwrap_or(ids);
                if bound.is_disjoint(ids) {
                    return Err("stale".into());
                }
                if tasks.iter().any(|(other, t)| {
                    Some(*other) != id
                        && t.sources.get(&key).is_some_and(|prior| {
                            prior.intersection(bound).any(|source| ids.contains(source))
                        })
                }) {
                    return Err("duplicate".into());
                }
                sources.insert(key, bound.clone());
            }
            // Only a local transition sets a date. Ignore form dates and preserve
            // missing dates on unchanged actions saved by earlier versions.
            let previous = original.map(|task| &task.fields);
            let today = Some(chrono::Local::now().date_naive());
            (fields.completed_on, fields.blocked_on, fields.opened_on) = match (&fields.status, previous) {
                (Status::Closed, Some(old)) if old.status == Status::Closed => (old.completed_on, None, None),
                (Status::Blocked, Some(old)) if old.status == Status::Blocked => (None, old.blocked_on, None),
                (Status::Open, Some(old)) if old.status == Status::Open => (None, None, old.opened_on),
                (Status::Closed, _) => (today, None, None),
                (Status::Blocked, _) => (None, today, None),
                (Status::Open, _) => (None, None, today),
            };
            fields.title = checked(Some(fields.title), 240)?.ok_or("invalid")?;
            fields.owner = checked(fields.owner, 100)?;
            // Compare normalized values after validation. Never trust client dates
            // or retain previous names and deadlines in a separate change history.
            fields.owner_changed_on = previous.and_then(|old| {
                if fields.owner == old.owner { old.owner_changed_on } else { today }
            });
            fields.due_changed_on = previous.and_then(|old| {
                if fields.due == old.due { old.due_changed_on } else { today }
            });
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
        .filter_map(|(id, task)| {
            let keys = active_keys(task);
            if keys.is_empty() {
                return None;
            }
            let covered_sources: BTreeMap<String, BTreeSet<Uuid>> = keys.iter().map(|key| {
                (key.clone(), task.sources[key].intersection(&current[key]).copied().collect())
            }).collect();
            Some((
                *id,
                Row {
                    needs_relink: keys.len() != task.sources.len(),
                    sessions: covered_sources.values().flatten().copied().collect(),
                    covered_sources,
                    keys,
                    fields: task.fields.clone(),
                },
            ))
        })
        .collect();
    if writing {
        save(dir, &mut lib)?;
        data.refresh_actions(&lib, req.series_id);
        data.approved = lib.briefs.get(&req.series_id)
            .and_then(|history| history.current.view(&data, None, None));
    }
    Ok(Board {
        revision: lib.revision,
        actions,
        approved: data.approved,
        evidence_revision: data.revision,
        closed_sources: data.closed_sources,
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
    let changed = request.change.is_some();
    let result = tauri::async_runtime::spawn_blocking(move || board(&dir, request))
        .await
        .map_err(|_| "storage")??;
    if changed { super::access::revalidate(&app); }
    Ok(result)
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
                completed_on: NaiveDate::from_ymd_opt(1999, 1, 1),
                blocked_on: NaiveDate::from_ymd_opt(1999, 1, 1),
                opened_on: NaiveDate::from_ymd_opt(1999, 1, 1),
                owner_changed_on: NaiveDate::from_ymd_opt(1999, 1, 1),
                due_changed_on: NaiveDate::from_ymd_opt(1999, 1, 1),
                owner: None,
                due: None,
            },
            keys: BTreeSet::from([key.clone()]),
            repair_sources: false,
        };
        let created = query(first, Some(put(None, Status::Open))).unwrap();
        let id = *created.actions.keys().next().unwrap();
        let today = chrono::Local::now().date_naive();
        assert_eq!(created.actions[&id].fields.opened_on, Some(today));
        let initial = serde_json::to_value(&created.actions[&id]).unwrap();
        assert!(initial.get("ownerChangedOn").is_none() && initial.get("dueChangedOn").is_none());
        let unchanged = query(first, Some(put(Some(id), Status::Open))).unwrap();
        let fields = &unchanged.actions[&id].fields;
        assert!(fields.owner_changed_on.is_none() && fields.due_changed_on.is_none());
        let mut assigned = put(Some(id), Status::Open);
        if let Change::Put { fields, .. } = &mut assigned {
            fields.owner = Some(" Sam ".into());
            fields.due = today.succ_opt();
        }
        let changed = query(first, Some(assigned)).unwrap();
        let assigned = serde_json::to_value(&changed.actions[&id]).unwrap();
        assert_eq!(assigned["owner"], "Sam");
        assert_eq!(assigned["ownerChangedOn"], today.to_string());
        assert_eq!(assigned["dueChangedOn"], today.to_string());
        let cleared = query(first, Some(put(Some(id), Status::Open))).unwrap();
        let cleared = serde_json::to_value(&cleared.actions[&id]).unwrap();
        assert_eq!(cleared["ownerChangedOn"], today.to_string());
        assert_eq!(cleared["dueChangedOn"], today.to_string());
        let result = query(first, Some(put(Some(id), Status::Blocked))).unwrap();
        assert!(result.actions[&id].fields.opened_on.is_none());
        assert_eq!(result.actions[&id].fields.blocked_on, Some(today));
        assert!(result.actions[&id].fields.completed_on.is_none());
        let saved = query(first, None).unwrap();
        assert_eq!(serde_json::to_value(&saved.actions[&id]).unwrap()["blockedOn"], today.to_string());
        let edited = query(first, Some(put(Some(id), Status::Blocked))).unwrap();
        assert_eq!(edited.actions[&id].fields.blocked_on, Some(today));
        assert!(query(first, Some(put(None, Status::Open))).is_err());
        assert!(query(groups[1].0, None).unwrap().actions.is_empty());
        let resumed = query(first, Some(put(Some(id), Status::Open))).unwrap();
        assert_eq!(resumed.actions[&id].fields.opened_on, Some(today));
        assert!(resumed.actions[&id].fields.blocked_on.is_none());
        let result = query(first, Some(put(Some(id), Status::Closed))).unwrap();
        assert!(result.actions[&id].fields.opened_on.is_none());
        assert!(result.actions[&id].fields.reason.is_none());
        assert!(result.actions[&id].fields.blocked_on.is_none());
        assert_eq!(result.actions[&id].fields.completed_on, Some(today));
        let saved = query(first, None).unwrap();
        assert_eq!(serde_json::to_value(&saved.actions[&id]).unwrap()["completedOn"], today.to_string());
        let edited = query(first, Some(put(Some(id), Status::Closed))).unwrap();
        assert_eq!(edited.actions[&id].fields.completed_on, Some(today));
        assert!(result.actions[&id].covered_sources[&key].contains(&a));
        query(first, Some(put(Some(id), Status::Open))).unwrap();
        forget(&dir, &a.to_string()).unwrap();
        let list = query(first, None).unwrap();
        assert!(list.actions[&id].fields.status == Status::Open);
        assert!(list.actions[&id].fields.completed_on.is_none());
        assert_eq!(serde_json::to_value(&list.actions[&id]).unwrap()["openedOn"], today.to_string());
        assert!(list.actions[&id].fields.owner.is_none());
        assert!(!list.actions[&id].covered_sources[&key].contains(&a));
        let extra = add(&dir, 3, "- Prepare walkthrough");
        update(
            &dir,
            list.revision,
            Some(Membership::Assign {
                from: None,
                to: Some(first),
                sessions: BTreeSet::from([extra]),
            }),
        )
        .unwrap();
        let mut link = put(Some(id), Status::Open);
        if let Change::Put { keys, .. } = &mut link {
            keys.extend(
                evidence(&dir, first)
                    .unwrap()
                    .items
                    .into_iter()
                    .map(|item| item.key),
            );
        }
        query(first, Some(link)).unwrap();
        fs::rename(dir.join(format!("{extra}.review")), dir.join("missing")).unwrap();
        let partial = query(first, None).unwrap();
        assert!(partial.actions[&id].needs_relink);
        assert_eq!(partial.actions[&id].sessions, BTreeSet::from([b]));
        assert!(query(first, Some(put(Some(id), Status::Open))).is_err());
        fs::rename(dir.join("missing"), dir.join(format!("{extra}.review"))).unwrap();
        update(
            &dir,
            partial.revision,
            Some(Membership::Assign {
                from: Some(first),
                to: Some(groups[1].0),
                sessions: BTreeSet::from([extra]),
            }),
        )
        .unwrap();
        let partial = query(first, None).unwrap();
        assert!(partial.actions[&id].needs_relink);
        assert_eq!(partial.actions[&id].sessions, BTreeSet::from([b]));
        assert!(query(groups[1].0, None).unwrap().actions.is_empty());
        let later = add(&dir, 1, "- Prepare demo");
        update(
            &dir,
            partial.revision,
            Some(Membership::Assign {
                from: None,
                to: Some(first),
                sessions: BTreeSet::from([later]),
            }),
        )
        .unwrap();
        let mut repair = put(Some(id), Status::Open);
        if let Change::Put { repair_sources, .. } = &mut repair {
            *repair_sources = true;
        }
        let repaired = query(first, Some(repair)).unwrap();
        assert!(!repaired.actions[&id].needs_relink);
        assert_eq!(repaired.actions[&id].sessions, BTreeSet::from([b]));
        let edited = query(first, Some(put(Some(id), Status::Closed))).unwrap();
        assert_eq!(edited.actions[&id].sessions, BTreeSet::from([b]));
        fs::rename(dir.join(format!("{b}.review")), dir.join("away")).unwrap();
        assert!(query(first, None).unwrap().actions.is_empty());
        let new = query(first, Some(put(None, Status::Open))).unwrap();
        assert_eq!(new.actions.len(), 1);
        assert_eq!(
            new.actions.values().next().unwrap().sessions,
            BTreeSet::from([later])
        );
        fs::rename(dir.join("away"), dir.join(format!("{b}.review"))).unwrap();
        assert_eq!(query(first, None).unwrap().actions.len(), 2);
        forget(&dir, &b.to_string()).unwrap();
        assert_eq!(query(first, None).unwrap().actions.len(), 1);
        forget(&dir, &later.to_string()).unwrap();
        assert!(load(&dir).unwrap().actions[&first].is_empty());
        fs::remove_dir_all(dir).unwrap();
    }
}
