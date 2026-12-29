//! Approved versions store source fingerprints and item choices, never a second copy of notes.
use super::{Evidence, brief::Label, digest, evidence, load, save};
use crate::{
    archive, context,
    state::{AppState, ContextPack, Language},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashMap},
    path::Path,
    sync::Arc,
};
use tauri::{AppHandle, State, WebviewWindow};
use uuid::Uuid;

#[derive(Serialize, Deserialize)]
pub(super) struct History {
    pub(super) current: Edition,
    pub(super) previous: Option<Edition>,
}

#[derive(Serialize, Deserialize, PartialEq)]
pub(super) struct Edition {
    sources: BTreeMap<Uuid, String>,
    labels: BTreeMap<String, Label>,
    language: Language,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct View {
    version: String,
    labels: BTreeMap<String, Label>,
    text: String,
    estimated_tokens: usize,
    source_ids: Vec<Uuid>,
}

impl Edition {
    pub(super) fn view(&self, data: &Evidence) -> Option<View> {
        let source_ids: Vec<_> = data
            .sources
            .iter()
            .filter(|s| s.digest.is_some() && self.sources.get(&s.session_id) == s.digest.as_ref())
            .map(|s| s.session_id)
            .collect();
        if source_ids.len() != self.sources.len() {
            return None;
        }
        let numbers: HashMap<_, _> = source_ids
            .iter()
            .enumerate()
            .map(|(i, id)| (*id, i + 1))
            .collect();
        let mut blocks = Vec::new();
        for (label, zh, en) in [
            (Label::Current, "当前决定", "Current decisions"),
            (Label::Open, "待办与待确认问题", "Open work and questions"),
            (Label::Conflicting, "争议未决", "Unresolved conflicts"),
        ] {
            let mut lines = Vec::new();
            for item in &data.items {
                if self.labels.get(&item.key) != Some(&label) {
                    continue;
                }
                let refs = item
                    .sources
                    .iter()
                    .filter_map(|id| numbers.get(id))
                    .map(|n| format!("[M{n}]"))
                    .collect::<Vec<_>>();
                if refs.is_empty() {
                    return None;
                }
                lines.push(format!("- {} {}", item.text, refs.join(" ")));
            }
            if !lines.is_empty() {
                let title = if self.language == Language::Zh {
                    zh
                } else {
                    en
                };
                blocks.push(format!("## {title}\n{}", lines.join("\n")));
            }
        }
        let text = blocks.join("\n\n");
        Some(View {
            version: digest(&(self, &text)),
            estimated_tokens: context::estimate_tokens(&text),
            text,
            source_ids,
            labels: self.labels.clone(),
        })
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Approval {
    series_id: Uuid,
    revision: String,
    expected: Option<String>,
    labels: BTreeMap<String, Label>,
}

fn confirm(dir: &Path, request: Approval, language: Language) -> Result<String, String> {
    let data = evidence(dir, request.series_id)?;
    if data.revision != request.revision {
        return Err("stale".into());
    }
    if request.labels.len() != data.items.len()
        || data
            .items
            .iter()
            .any(|item| !request.labels.contains_key(&item.key))
    {
        return Err("invalid".into());
    }
    let edition = Edition {
        sources: data
            .sources
            .iter()
            .filter_map(|s| Some((s.session_id, s.digest.clone()?)))
            .collect(),
        labels: request.labels,
        language,
    };
    let view = edition.view(&data).ok_or("stale")?;
    if view.source_ids.is_empty() {
        return Err("empty".into());
    }
    if view.estimated_tokens > context::CONTEXT_TOKEN_BUDGET {
        return Err("large".into());
    }
    let current = data.approved.as_ref().map(|a| &a.version);
    if current == Some(&view.version) {
        return Ok(view.version);
    }
    if current != request.expected.as_ref() {
        return Err("stale".into());
    }
    let mut lib = load(dir)?;
    let previous = lib.briefs.remove(&request.series_id).map(|h| h.current);
    lib.briefs.insert(
        request.series_id,
        History {
            current: edition,
            previous,
        },
    );
    save(dir, &mut lib)?;
    Ok(view.version)
}

pub async fn invalidate(app: &AppHandle, state: &Arc<AppState>, key: &str) {
    if state.inner.lock().await.context_source_changed(key, None) {
        crate::broadcast_snapshot(app, state);
    }
}

#[tauri::command]
pub async fn approve_series_brief(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, Arc<AppState>>,
    request: Approval,
) -> Result<String, String> {
    crate::require_main_window(&window)?;
    let _lock = state.archive_lock.lock().await;
    let settings = state.inner.lock().await.settings.clone();
    if !settings.save_answers {
        return Err("disabled".into());
    }
    let id = request.series_id;
    let dir = archive::sessions_dir(&app)?;
    let version =
        tauri::async_runtime::spawn_blocking(move || confirm(&dir, request, settings.language))
            .await
            .map_err(|_| "storage")??;
    invalidate(&app, &state, &format!("series:{id}")).await;
    Ok(version)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Selection {
    #[serde(default)]
    pub title: String,
    pub id: Uuid,
    pub version: Option<String>,
    #[serde(default)]
    pub cloud_confirmed: bool,
}

impl Selection {
    pub fn resolve(
        &self,
        dir: &Path,
        cloud: bool,
        enabled: bool,
    ) -> Result<Option<(ContextPack, Vec<Uuid>)>, String> {
        let lib = load(dir)?;
        if self.title.chars().count() > 120 || self.title.chars().any(char::is_control) {
            return Err("invalid".into());
        }
        let title = lib.series.get(&self.id).ok_or("stale")?.clone();
        let Some(version) = &self.version else {
            return Ok(None);
        };
        if !enabled {
            return Err("disabled".into());
        }
        if cloud && !self.cloud_confirmed {
            return Err("consent".into());
        }
        let view = evidence(dir, self.id)?.approved.ok_or("stale")?;
        if &view.version != version
            || view.text.is_empty()
            || view.estimated_tokens > context::CONTEXT_TOKEN_BUDGET
        {
            return Err("stale".into());
        }
        Ok(Some((
            ContextPack {
                id: format!("series:{}", self.id),
                title,
                source_kind: "series".into(),
                source_label: "Meeting series".into(),
                content: view.text,
                redacted_count: 0,
                estimated_tokens: view.estimated_tokens,
                over_budget: false,
                updated_at: view.version,
            },
            view.source_ids,
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        meeting::Start,
        series::{Change, link_saved, tests::add, update},
        state::Settings,
    };
    use serde_json::json;

    #[test]
    fn confirm_once_carry_forward_a_reviewed_version_and_revoke_after_removal() {
        let root = std::env::temp_dir().join(format!("series-{}", Uuid::new_v4()));
        std::fs::create_dir(&root).unwrap();
        let library = update(
            &root,
            None,
            Some(Change::Create {
                name: "Pilot".into(),
            }),
        )
        .unwrap();
        let id = *library.series.keys().next().unwrap();
        let first = add(&root, 20, "## Decisions\n- Two teams\n- Old proposal");
        link_saved(&root, id, &first.to_string(), "First").unwrap();
        let data = evidence(&root, id).unwrap();
        let approval = || Approval {
            series_id: id,
            revision: data.revision.clone(),
            expected: None,
            labels: BTreeMap::from([
                (data.items[0].key.clone(), Label::Current),
                (data.items[1].key.clone(), Label::Retired),
            ]),
        };
        let version = confirm(&root, approval(), Language::En).unwrap();
        let rev = load(&root).unwrap().revision;
        assert_eq!(version, confirm(&root, approval(), Language::En).unwrap());
        assert_eq!(rev, load(&root).unwrap().revision);
        let defaults = Settings {
            local_llm_model: "fixture".into(),
            ..Default::default()
        };
        let start = |version: Option<&str>| {
            serde_json::from_value::<Start>(json!({
            "series":{"id":id,"version":version},
            "template":{"id":"team","name":"Team","source":"all","trigger":"manual","sections":["Scope"],"manual":true,"ephemeral":false,"cloud":false},
            "destinationKey":context::current_llm_destination(&defaults).key,"instruction":"","packs":[],
            "expectedSystemMode":"disabled","enableSystem":false
        })).unwrap()
        };
        assert!(
            start(None)
                .with_series(&root, &defaults, vec![])
                .unwrap()
                .mounted
                .is_none()
        );
        let mounted = start(Some(&version))
            .with_series(&root, &defaults, vec![])
            .unwrap()
            .mounted
            .unwrap();
        assert!(mounted.content.contains("Two teams") && !mounted.content.contains("proposal"));
        assert!(
            start(Some(&version))
                .series
                .unwrap()
                .resolve(&root, true, true)
                .is_err()
        );
        let next = add(&root, 1, "## Decisions\n- Three teams");
        link_saved(&root, id, &next.to_string(), "Follow-up").unwrap();
        let updated = evidence(&root, id).unwrap();
        assert_eq!(updated.approved.unwrap().version, version);
        assert!(confirm(&root, approval(), Language::En).is_err());
        let revision = confirm(
            &root,
            Approval {
                series_id: id,
                revision: updated.revision,
                expected: Some(version.clone()),
                labels: updated
                    .items
                    .iter()
                    .map(|item| {
                        (
                            item.key.clone(),
                            if item.text == "Three teams" {
                                Label::Current
                            } else {
                                Label::Retired
                            },
                        )
                    })
                    .collect(),
            },
            Language::En,
        )
        .unwrap();
        assert_eq!(
            evidence(&root, id).unwrap().previous.unwrap().version,
            version
        );
        assert!(
            start(Some(&version))
                .with_series(&root, &defaults, vec![])
                .is_err()
        );
        assert!(
            start(Some(&revision))
                .with_series(&root, &defaults, vec![])
                .unwrap()
                .mounted
                .unwrap()
                .content
                .contains("Three teams")
        );
        archive::delete_session_in_dir(&root, &next.to_string()).unwrap();
        assert!(
            start(Some(&revision))
                .with_series(&root, &defaults, vec![])
                .is_err()
        );
        std::fs::remove_dir_all(&root).unwrap();
    }
}
