//! Approved versions store source fingerprints and item choices, never a second copy of notes.
use super::{Evidence, brief::Label, digest, evidence, load, save};
use crate::{
    archive, context,
    state::{AppState, ContextPack, Language},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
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
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    deferred: Deferred,
    labels: BTreeMap<String, Label>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    comparisons: Comparisons,
    language: Language,
}

// A choice refers to two original item IDs. No model-generated text is stored.
type Comparisons = BTreeMap<String, Comparison>;
type Deferred = BTreeMap<String, BTreeSet<Uuid>>;

#[derive(Clone, Serialize, Deserialize, PartialEq)]
struct Comparison {
    primary: String,
    mode: Mode,
}

#[derive(Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
enum Mode {
    Merged,
    Separate,
    Disputed,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct View {
    pub(super) version: String,
    deferred: Deferred,
    pub(super) labels: BTreeMap<String, Label>,
    open_sources: BTreeMap<String, Vec<Uuid>>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    calendar_actions: Vec<super::actions::CalendarAction>,
    comparisons: Comparisons,
    pub(super) text: String,
    estimated_tokens: usize,
    source_ids: Vec<Uuid>,
}

impl View {
    pub(super) fn include_calendar_actions(&mut self, lib: &super::Library, series: Uuid) {
        if let Some(tasks) = lib.actions.get(&series) {
            self.calendar_actions = tasks.values()
                .filter_map(|task| task.for_calendar(&self.open_sources))
                .collect();
        }
    }
}

impl Edition {
    // Only expose the carried items during preparation. A citation can request
    // its own source notes separately after the approved version is validated.
    pub(super) fn preparation(data: &mut Evidence, inspect: Option<Uuid>) -> Result<(), String> {
        let approved = data.approved.as_ref();
        if let Some(id) = inspect {
            if !approved.is_some_and(|v| v.source_ids.contains(&id)) {
                return Err("stale".into());
            }
            data.items.retain(|item| item.sources.contains(&id));
            for item in &mut data.items {
                item.sources = vec![id];
            }
            data.previous = None;
            return Ok(());
        }
        if let Some(previous) = data.previous.as_mut() {
            previous.text.clear();
        }
        let Some(view) = approved else {
            data.items.clear();
            return Ok(());
        };
        let approved_ids: BTreeSet<_> = view.source_ids.iter().copied().collect();
        data.items.retain_mut(|item| {
            if view.labels.get(&item.key) == Some(&Label::Open) {
                let Some(ids) = view.open_sources.get(&item.key) else { return false };
                item.sources.clone_from(ids);
                return true;
            }
            let deferred = view.deferred.get(&item.key);
            item.sources.retain(|id| approved_ids.contains(id) && !deferred.is_some_and(|ids| ids.contains(id)));
            let closed = view.labels.get(&item.key) == Some(&Label::Retired)
                && matches!(data.previous.as_ref().and_then(|v| v.labels.get(&item.key)),
                    Some(Label::Current | Label::Open | Label::Conflicting));
            !item.sources.is_empty() && (closed || matches!(
                view.labels.get(&item.key), Some(Label::Current | Label::Conflicting)
            ))
        });
        Ok(())
    }

    fn mentions<'a>(&'a self, item: &'a super::Item) -> impl Iterator<Item = &'a Uuid> {
        let deferred = self.deferred.get(&item.key);
        item.sources.iter().filter(move |id| {
            self.sources.contains_key(id) && !deferred.is_some_and(|ids| ids.contains(id))
        })
    }

    fn merged_sources(&self, data: &Evidence) -> Option<HashMap<String, BTreeSet<Uuid>>> {
        let mut grouped = HashMap::<String, BTreeSet<Uuid>>::new();
        if self.comparisons.is_empty() {
            return Some(grouped);
        }
        let items: HashMap<_, _> = data.items.iter().map(|item| (&item.key, item)).collect();
        for (key, choice) in &self.comparisons {
            let primary = items.get(&choice.primary)?;
            let other = items.get(key)?;
            // Require a flat group within this edition, with at least two approved sources.
            if self.comparisons.contains_key(&choice.primary)
                || primary.heading != other.heading
                || !self.labels.contains_key(key)
                || !self.labels.contains_key(&choice.primary)
                || self.mentions(primary).chain(self.mentions(other)).collect::<BTreeSet<_>>().len() < 2 {
                return None;
            }
            let required = match choice.mode {
                Mode::Separate => continue,
                Mode::Disputed => Label::Conflicting,
                Mode::Merged => Label::Current,
            };
            if self.labels[key] != required || self.labels[&choice.primary] != required {
                return None;
            }
            if choice.mode == Mode::Merged {
                let ids = grouped.entry(choice.primary.clone()).or_default();
                ids.extend(self.mentions(primary).chain(self.mentions(other)).copied());
            }
        }
        Some(grouped)
    }

    pub(super) fn view(
        &self,
        data: &Evidence,
        focus: Option<Uuid>,
        agenda_keys: Option<&BTreeSet<String>>,
    ) -> Option<View> {
        let source_ids: Vec<_> = data
            .sources
            .iter()
            .filter(|s| s.digest.is_some() && self.sources.get(&s.session_id) == s.digest.as_ref())
            .map(|s| s.session_id)
            .collect();
        if source_ids.len() != self.sources.len() {
            return None;
        }
        let grouped = self.merged_sources(data)?;
        let numbers: HashMap<_, _> = source_ids
            .iter()
            .enumerate()
            .map(|(i, id)| (*id, i + 1))
            .collect();
        let mut blocks = Vec::new();
        if let Some(id) = focus {
            let number = numbers.get(&id)?;
            blocks.push(if self.language == Language::Zh {
                format!("跟进 [M{number}] 的未决事项。以系列当前决定为准。")
            } else {
                format!("Follow up on unresolved items from [M{number}]. Keep current series decisions in effect.")
            });
        }
        let mut has_open_item = false;
        let mut open_sources = BTreeMap::new();
        let mut included = 0;
        for (label, zh, en) in [
            (Label::Current, "当前决定", "Current decisions"),
            (Label::Open, "待办与待确认问题", "Open work and questions"),
            (Label::Conflicting, "争议未决", "Unresolved conflicts"),
        ] {
            let mut lines = Vec::new();
            for item in &data.items {
                if self.labels.get(&item.key) != Some(&label)
                    || self.comparisons.get(&item.key).is_some_and(|c| c.mode == Mode::Merged)
                    || label != Label::Open && agenda_keys.is_some_and(|keys| !keys.contains(&item.key)) {
                    continue;
                }
                let mut selections = 1;
                let mentions: Vec<_> = self.mentions(item).copied().collect();
                let sources = if label == Label::Open {
                    let closed = data.closed_sources.get(&item.key);
                    let mut remaining: Vec<_> = mentions.iter().copied()
                        .filter(|id| numbers.contains_key(id) && !closed.is_some_and(|ids| ids.contains(id)))
                        .collect();
                    // A split calendar topic selects occurrences by note key and
                    // meeting ID. Only count matches still approved and open.
                    if let Some(keys) = agenda_keys.filter(|keys| !keys.contains(&item.key)) {
                        remaining.retain(|id| keys.contains(&format!("{}@{id}", item.key)));
                        selections = remaining.len();
                    }
                    if remaining.is_empty() {
                        continue;
                    }
                    open_sources.entry(item.key.clone()).or_insert(remaining)
                } else {
                    &mentions
                };
                // Never restore a retired decision or import another meeting's backlog.
                if label != Label::Current {
                    if focus.is_some_and(|id| !sources.contains(&id)) {
                        continue;
                    }
                    has_open_item = true;
                }
                let mut refs: Vec<_> = match grouped.get(&item.key) {
                    Some(ids) => ids.iter().filter_map(|id| numbers.get(id)).collect(),
                    None => sources.iter().filter_map(|id| numbers.get(id)).collect(),
                };
                refs.sort_unstable();
                let refs = refs.into_iter()
                    .map(|n| format!("[M{n}]"))
                    .collect::<Vec<_>>();
                if refs.is_empty() {
                    return None;
                }
                lines.push(format!("- {} {}", item.text, refs.join(" ")));
                included += selections;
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
        // Reject a partial match rather than silently changing the user's selection.
        if (focus.is_some() && !has_open_item)
            || agenda_keys.is_some_and(|keys| keys.is_empty() || keys.len() != included) {
            return None;
        }
        let text = blocks.join("\n\n");
        Some(View {
            version: match agenda_keys {
                Some(keys) => digest(&(self, &text, keys, focus)),
                None => digest(&(self, &text)),
            },
            estimated_tokens: context::estimate_tokens(&text),
            text,
            source_ids,
            deferred: self.deferred.clone(),
            open_sources,
            calendar_actions: Vec::new(),
            labels: self.labels.clone(),
            comparisons: self.comparisons.clone(),
        })
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Approval {
    #[serde(default)]
    deferred: Deferred,
    series_id: Uuid,
    revision: String,
    expected: Option<String>,
    #[serde(default)]
    comparisons: Comparisons,
    labels: BTreeMap<String, Label>,
}

pub(super) fn confirm(dir: &Path, request: Approval, language: Language) -> Result<String, String> {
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
    for (key, deferred) in &request.deferred {
        let item = data.items.iter().find(|i| i.key == *key).ok_or("invalid")?;
        if deferred.is_empty() || deferred.len() >= item.sources.len()
            || !deferred.iter().all(|id| item.sources.contains(id)) {
            return Err("invalid".into());
        }
    }
    let edition = Edition {
        deferred: request.deferred,
        sources: data
            .sources
            .iter()
            .filter_map(|s| Some((s.session_id, s.digest.clone()?)))
            .collect(),
        labels: request.labels,
        comparisons: request.comparisons,
        language,
    };
    let view = edition.view(&data, None, None).ok_or("stale")?;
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
    super::access::revalidate(app);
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
    use tauri::Manager;
    app.state::<super::access::Grants>().completed(id, &version).await;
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
    pub focus_id: Option<Uuid>,
    pub agenda_keys: Option<BTreeSet<String>>,
    pub vocabulary_version: Option<String>,
    pub format_version: Option<String>,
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
        // Corrected words may be included in questions even without a mounted brief.
        if cloud && !self.cloud_confirmed && (self.vocabulary_version.is_some() || self.version.is_some() || self.format_version.is_some()) {
            return Err("consent".into());
        }
        let Some(version) = &self.version else {
            if self.focus_id.is_some() || self.agenda_keys.is_some() {
                return Err("invalid".into());
            }
            return Ok(None);
        };
        if !enabled {
            return Err("disabled".into());
        }
        let view = super::scoped_evidence(dir, self.id, self.focus_id, self.agenda_keys.as_ref())?
            .approved
            .ok_or("stale")?;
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
    fn deferring_a_repeated_decision_does_not_exclude_an_accepted_action() {
        let root = std::env::temp_dir().join(format!("repeat-{}", Uuid::new_v4()));
        std::fs::create_dir(&root).unwrap();
        let lib = update(&root, None, Some(Change::Create { name: "Pilot".into() })).unwrap();
        let id = *lib.series.keys().next().unwrap();
        let first = add(&root, 2, "## Decisions\n- Blue");
        let second = add(&root, 1, "## Decisions\n- Blue\n## Actions\n- Demo");
        for session in [first, second] {
            link_saved(&root, id, &session.to_string(), "Pilot").unwrap();
        }
        let data = evidence(&root, id).unwrap();
        let decision = data.items[0].key.clone();
        let action = data.items[1].key.clone();
        let approval = || Approval {
            series_id: id,
            deferred: BTreeMap::from([(decision.clone(), BTreeSet::from([second]))]),
            labels: BTreeMap::from([(decision.clone(), Label::Current), (action.clone(), Label::Open)]),
            revision: data.revision.clone(),
            comparisons: Comparisons::new(),
            expected: None,
        };
        let confirm_once = || confirm(&root, approval(), Language::En).unwrap();
        assert_eq!(confirm_once(), confirm_once());
        let mut prep = evidence(&root, id).unwrap();
        Edition::preparation(&mut prep, None).unwrap();
        assert_eq!(prep.items[0].sources, vec![first]);
        assert_eq!(prep.items[1].sources, vec![second]);
        let view = evidence(&root, id).unwrap().approved.unwrap();
        assert!(view.text.lines().any(|line| line == "- Blue [M1]"));
        assert!(view.text.lines().any(|line| line == "- Demo [M2]"));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn closed_work_drops_out_of_existing_selections_without_closing_later_mentions() {
        use crate::series::{actions, scoped_evidence};
        let root = std::env::temp_dir().join(format!("commitment-{}", Uuid::new_v4()));
        std::fs::create_dir(&root).unwrap();
        let lib = update(&root, None, Some(Change::Create { name: "Pilot".into() })).unwrap();
        let id = *lib.series.keys().next().unwrap();
        let add_call = |age| {
            let session = add(&root, age, "## Work\n- Prepare demo");
            link_saved(&root, id, &session.to_string(), "Pilot").unwrap();
            session
        };
        let first = add_call(4);
        add_call(3);
        add_call(2);
        let key = evidence(&root, id).unwrap().items[0].key.clone();
        let approve = || {
            let data = evidence(&root, id).unwrap();
            confirm(&root, Approval {
                deferred: Deferred::new(),
                series_id: id,
                comparisons: BTreeMap::new(),
                revision: data.revision,
                expected: data.approved.map(|a| a.version),
                labels: BTreeMap::from([(key.clone(), Label::Open)]),
            }, Language::En).unwrap()
        };
        let put = |status: &str| {
            let lib = load(&root).unwrap();
            let task = lib.actions.get(&id).and_then(|tasks| tasks.keys().next());
            actions::board(&root, serde_json::from_value(json!({
                "seriesId": id, "revision": lib.revision,
                "evidenceRevision": evidence(&root, id).unwrap().revision,
                "change": {"kind":"put", "id":task, "keys":[key], "fields":{
                    "title":"Demo", "status":status, "owner":"Morgan",
                    "due":"2027-02-01", "reason":"Waiting for access"
                }}
            })).unwrap()).unwrap()
        };
        let view = || evidence(&root, id).unwrap().approved.unwrap();
        let calendar = || {
            let mut preview = view();
            preview.include_calendar_actions(&load(&root).unwrap(), id);
            serde_json::to_value(preview).unwrap()
        };
        let version = approve();
        put("blocked");
        assert!(serde_json::to_value(view()).unwrap().get("calendarActions").is_none());
        assert_eq!(calendar()["calendarActions"], json!([{
            "keys":[key], "status":"blocked", "owner":"Morgan",
            "due":"2027-02-01", "reason":"Waiting for access"
        }]));
        let mut deferred = view();
        deferred.open_sources.get_mut(&key).unwrap().pop();
        deferred.include_calendar_actions(&load(&root).unwrap(), id);
        assert!(deferred.calendar_actions.is_empty());
        assert_eq!(view().text, "## Open work and questions\n- Prepare demo [M1] [M2] [M3]");
        assert_eq!(view().version, version);
        let agenda = BTreeSet::from([key.clone()]);
        let old = scoped_evidence(&root, id, None, Some(&agenda)).unwrap().approved.unwrap();
        let saved = serde_json::to_value(put("closed")).unwrap();
        assert_eq!(saved["evidenceRevision"], evidence(&root, id).unwrap().revision);
        assert_eq!(saved["closedSources"][&key].as_array().unwrap().len(), 3);
        assert_eq!(saved["approved"]["text"], "");
        assert_eq!(saved["approved"]["openSources"], json!({}));
        assert!(view().text.is_empty());
        assert_ne!(view().version, version);
        assert!(scoped_evidence(&root, id, Some(first), None).is_err());
        assert!(scoped_evidence(&root, id, None, Some(&agenda)).is_err());
        put("open");
        assert_eq!(view().version, version);
        assert_eq!(scoped_evidence(&root, id, None, Some(&agenda)).unwrap().approved.unwrap().version, old.version);
        put("closed");
        let later = add_call(1);
        assert!(view().text.is_empty());
        approve();
        assert_eq!(view().open_sources[&key], [later]);
        assert!(calendar().get("calendarActions").is_none());
        assert_eq!(view().text, "## Open work and questions\n- Prepare demo [M4]");
        assert!(scoped_evidence(&root, id, Some(first), None).is_err());
        put("blocked");
        let preview = calendar();
        let linked = &preview["calendarActions"][0];
        assert_eq!(linked["owner"], "Morgan");
        let covered = linked["coveredSources"][&key].as_array().unwrap();
        assert_eq!(covered.len(), 3);
        assert!(covered.contains(&json!(first)) && !covered.contains(&json!(later)));
        let first_only = BTreeSet::from([format!("{key}@{first}")]);
        let choose = |keys: &BTreeSet<String>| scoped_evidence(&root, id, None, Some(keys)).map(|d| d.approved.unwrap());
        let scoped = choose(&first_only).unwrap();
        assert_eq!(scoped.text, "## Open work and questions\n- Prepare demo [M1]");
        assert_eq!(scoped.open_sources[&key], [first]);
        assert!(choose(&BTreeSet::from([format!("{key}@{}", Uuid::new_v4())])).is_err());
        put("closed");
        assert!(choose(&first_only).is_err());
        let latest = choose(&BTreeSet::from([format!("{key}@{later}")])).unwrap();
        assert_eq!(latest.text, "## Open work and questions\n- Prepare demo [M4]");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn preparation_loads_only_approved_items_until_a_specific_citation_is_opened() {
        let root = std::env::temp_dir().join(format!("prep-{}", Uuid::new_v4()));
        std::fs::create_dir(&root).unwrap();
        let lib = update(&root, None, Some(Change::Create { name: "Pilot".into() })).unwrap();
        let id = *lib.series.keys().next().unwrap();
        let first = add(&root, 2, "## Decisions\n- Blue\n- Unverified");
        link_saved(&root, id, &first.to_string(), "Pilot").unwrap();
        let data = evidence(&root, id).unwrap();
        let approval = serde_json::from_value(json!({
            "seriesId":id, "revision":data.revision,
            "labels":{(data.items[0].key.clone()):"current",(data.items[1].key.clone()):"check"}
        })).unwrap();
        confirm(&root, approval, Language::En).unwrap();
        let second = add(&root, 1, "## Decisions\n- Blue\n- New");
        link_saved(&root, id, &second.to_string(), "Pilot").unwrap();
        let mut prep = evidence(&root, id).unwrap();
        Edition::preparation(&mut prep, None).unwrap();
        assert_eq!(prep.items.len(), 1);
        assert_eq!(prep.items[0].sources, vec![first]);
        let mut source = evidence(&root, id).unwrap();
        assert!(Edition::preparation(&mut source, Some(second)).is_err());
        Edition::preparation(&mut source, Some(first)).unwrap();
        assert_eq!(source.items.len(), 2);
        assert!(source.items.iter().all(|i| i.sources == [first]));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn merge_keeps_both_sources_and_only_the_reviewed_wording_in_the_next_meeting() {
        let root = std::env::temp_dir().join(format!("series-{}", Uuid::new_v4()));
        std::fs::create_dir(&root).unwrap();
        let lib = update(&root, None, Some(Change::Create { name: "Pilot".into() })).unwrap();
        let id = *lib.series.keys().next().unwrap();
        for (age, note) in [(3, "Release desktop first"), (2, "Desktop release comes first")] {
            let session = add(&root, age, &format!("## Decisions\n- {note}"));
            link_saved(&root, id, &session.to_string(), "Pilot").unwrap();
        }
        let data = evidence(&root, id).unwrap();
        let a = data.items[0].key.clone();
        let b = data.items[1].key.clone();
        let approval = |primary: &str, mode: Mode, expected| Approval {
            deferred: Deferred::new(),
            series_id: id,
            revision: data.revision.clone(),
            expected,
            labels: BTreeMap::from([(a.clone(), Label::Current), (b.clone(), Label::Current)]),
            comparisons: BTreeMap::from([(b.clone(), Comparison { primary: primary.into(), mode })]),
        };
        for invalid in [&b[..], "another-series"] {
            assert!(confirm(&root, approval(invalid, Mode::Merged, None), Language::En).is_err());
        }
        let first = confirm(&root, approval(&a, Mode::Separate, None), Language::En).unwrap();
        let version = confirm(&root, approval(&a, Mode::Merged, Some(first.clone())), Language::En).unwrap();
        let saved = evidence(&root, id).unwrap();
        assert_eq!(saved.items.len(), 2);
        assert_eq!(saved.previous.unwrap().version, first);
        let approved = saved.approved.unwrap();
        assert_eq!(approved.text, "## Current decisions\n- Release desktop first [M1] [M2]");
        assert_eq!(approved.version, version);
        let agenda = |key| super::super::scoped_evidence(&root, id, None, Some(&BTreeSet::from([key])));
        assert_eq!(agenda(a.clone()).unwrap().approved.unwrap().text, approved.text);
        assert!(agenda(b.clone()).is_err());
        let third = add(&root, 1, "## Decisions\n- Desktop release comes first");
        link_saved(&root, id, &third.to_string(), "Later").unwrap();
        let unchanged = evidence(&root, id).unwrap().approved.unwrap();
        assert_eq!(unchanged.version, version);
        assert_eq!(unchanged.text, approved.text);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn follow_up_keeps_current_decisions_and_only_the_requested_open_work() {
        let root = std::env::temp_dir().join(format!("series-{}", Uuid::new_v4()));
        std::fs::create_dir(&root).unwrap();
        let library = update(
            &root,
            None,
            Some(Change::Create {
                name: "Project".into(),
            }),
        )
        .unwrap();
        let id = *library.series.keys().next().unwrap();
        let earlier = add(
            &root,
            9,
            "## Scope\n- One team\n- Confirm dates\n- Retention unresolved",
        );
        let latest = add(&root, 1, "## Scope\n- Two teams\n- Check budget");
        for session in [earlier, latest] {
            link_saved(&root, id, &session.to_string(), "Review").unwrap();
        }
        let data = evidence(&root, id).unwrap();
        let labels = data
            .items
            .iter()
            .map(|item| {
                let label = match item.text.as_str() {
                    "One team" => Label::Retired,
                    "Two teams" => Label::Current,
                    "Retention unresolved" => Label::Conflicting,
                    _ => Label::Open,
                };
                (item.key.clone(), label)
            })
            .collect();
        let full = confirm(
            &root,
            Approval {
                deferred: Deferred::new(),
                series_id: id,
                comparisons: BTreeMap::new(),
                revision: data.revision,
                expected: None,
                labels,
            },
            Language::En,
        )
        .unwrap();
        let preview = super::super::scoped_evidence(&root, id, Some(earlier), None)
            .unwrap()
            .approved
            .unwrap();
        assert_ne!(preview.version, full);
        let mut selection = Selection {
            id,
            focus_id: Some(earlier),
            agenda_keys: None,
            vocabulary_version: None,
            format_version: None,
            title: String::new(),
            version: Some(preview.version),
            cloud_confirmed: false,
        };
        assert!(selection.resolve(&root, true, true).is_err());
        let (pack, _) = selection.resolve(&root, false, true).unwrap().unwrap();
        assert_eq!(pack.content, preview.text);
        assert!(pack.content.contains("Two teams [M2]"));
        assert!(
            pack.content.contains("Confirm dates") && pack.content.contains("Retention unresolved")
        );
        assert!(!pack.content.contains("One team") && !pack.content.contains("Check budget"));
        let key = |text: &str| data.items.iter().find(|item| item.text == text).unwrap().key.clone();
        let selected = BTreeSet::from([key("Check budget"), key("Confirm dates")]);
        let agenda = super::super::scoped_evidence(&root, id, None, Some(&selected))
            .unwrap().approved.unwrap();
        assert_eq!(agenda.text, "## Open work and questions\n- Confirm dates [M1]\n- Check budget [M2]");
        assert_ne!(agenda.version, full);
        let mut choice = Selection {
            id,
            focus_id: None,
            agenda_keys: Some(selected),
            vocabulary_version: None,
            format_version: None,
            title: String::new(),
            version: Some(agenda.version),
            cloud_confirmed: false,
        };
        assert!(choice.resolve(&root, true, true).is_err());
        assert_eq!(choice.resolve(&root, false, true).unwrap().unwrap().0.content, agenda.text);
        choice.cloud_confirmed = true;
        choice.focus_id = Some(earlier);
        assert!(choice.resolve(&root, true, true).is_err());
        choice.focus_id = None;
        for keys in [vec![], vec![key("One team")], vec![key("Confirm dates")], vec!["missing".into()]] {
            choice.agenda_keys = Some(keys.into_iter().collect());
            assert!(choice.resolve(&root, true, true).is_err());
        }
        choice.agenda_keys = None;
        assert!(choice.resolve(&root, true, true).is_err());
        assert_eq!(evidence(&root, id).unwrap().approved.unwrap().version, full);
        selection.focus_id = Some(latest);
        assert!(selection.resolve(&root, false, true).is_err());
        selection.focus_id = Some(Uuid::new_v4());
        assert!(selection.resolve(&root, false, true).is_err());
        let whole = evidence(&root, id).unwrap().approved.unwrap();
        assert_eq!(whole.version, full);
        assert!(whole.text.contains("Check budget"));
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn moving_and_unlinking_preserve_notes_but_revoke_the_original_brief() {
        let root = std::env::temp_dir().join(format!("membership-{}", Uuid::new_v4()));
        std::fs::create_dir(&root).unwrap();
        let create = |name: &str| {
            let lib = update(&root, load(&root).unwrap().revision,
                Some(Change::Create { name: name.into() })).unwrap();
            *lib.series.iter().find(|(_, title)| title.as_str() == name).unwrap().0
        };
        let a = create("Pilot");
        let b = create("Launch");
        let approve = |id| {
            let data = evidence(&root, id).unwrap();
            confirm(&root, Approval {
                deferred: Deferred::new(),
                series_id: id, revision: data.revision, expected: None,
                labels: data.items.iter().map(|i| (i.key.clone(), Label::Current)).collect(),
                comparisons: BTreeMap::new(),
            }, Language::En).unwrap()
        };
        let mut sessions = Vec::new();
        for age in 1..=10 {
            let session = add(&root, age, &format!("- Milestone {age}"));
            link_saved(&root, a, &session.to_string(), "Review").unwrap();
            sessions.push(session);
        }
        let other = add(&root, 3, "- Separate project");
        link_saved(&root, b, &other.to_string(), "Launch").unwrap();
        let version = approve(a);
        let target = approve(b);
        let selection = Selection {
            id: a, version: Some(version), title: "Meeting 11".into(),
            focus_id: None, agenda_keys: None, vocabulary_version: None, format_version: None, cloud_confirmed: false,
        };
        let (pack, ids) = selection.resolve(&root, false, true).unwrap().unwrap();
        assert_eq!(ids.len(), 10);
        assert_eq!(pack.content.matches("Milestone").count(), 10);
        assert!(!pack.content.contains("Separate project"));
        let transfer = |from, to| {
            update(&root, load(&root).unwrap().revision, Some(Change::Assign {
                from: Some(from), to, sessions: BTreeSet::from([sessions[0]]),
            })).unwrap()
        };
        transfer(a, Some(b));
        assert!(selection.resolve(&root, false, true).is_err());
        let destination = evidence(&root, b).unwrap();
        assert_eq!(destination.sources.len(), 2);
        let previous = destination.approved.unwrap();
        assert_eq!(previous.version, target);
        assert!(!previous.text.contains("Milestone"));
        let detached = transfer(b, None);
        assert!(!detached.members.contains_key(&sessions[0]));
        assert!(evidence(&root, b).unwrap().approved.is_none());
        let sid = sessions[0].to_string();
        let detail = serde_json::to_value(crate::review::open(&root, &sid).unwrap()).unwrap();
        assert_eq!(detail["review"]["summary"], "- Milestone 1");
        assert!(archive::delete_session_in_dir(&root, &sid).unwrap());
        assert!(crate::review::open(&root, &sid).is_err());
        assert!(crate::review::open(&root, &other.to_string()).is_ok());
        std::fs::remove_dir_all(root).unwrap();
    }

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
            deferred: Deferred::new(),
            series_id: id,
            comparisons: BTreeMap::new(),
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
                deferred: Deferred::new(),
                series_id: id,
                comparisons: BTreeMap::new(),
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
