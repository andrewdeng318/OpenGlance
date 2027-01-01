//! Local spelling corrections. Only the explicitly selected revision is active during a meeting.
use super::{digest, load, save};
use crate::{archive, context, state::AppState};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, path::Path, sync::Arc};
use tauri::{AppHandle, State, WebviewWindow};
use uuid::Uuid;

#[derive(Serialize, Deserialize)]
pub struct Term {
    name: String,
    aliases: Vec<String>,
}

#[derive(Serialize)]
pub struct Vocabulary {
    revision: Uuid,
    version: String,
    terms: Vec<Term>,
    headings: Vec<String>,
}

#[derive(Default)]
pub(crate) struct Rules(Vec<(String, String)>);

impl Rules {
    pub(crate) fn compile(terms: &[Term]) -> Result<Self, String> {
        let valid = |s: &str| {
            !s.is_empty()
                && s == s.trim()
                && s.chars().count() <= 80
                && s.chars().any(char::is_alphanumeric)
                && !s.chars().any(char::is_control)
                && context::redact_secrets(s).1 == 0
        };
        if terms.len() > 100 {
            return Err("large".into());
        }
        let mut pairs = BTreeMap::new();
        for term in terms {
            if !valid(&term.name) || term.aliases.len() > 10 {
                return Err("invalid".into());
            }
            for variant in term.aliases.iter().chain([&term.name]) {
                if !valid(variant) {
                    return Err("invalid".into());
                }
                let saved = pairs.insert(variant.to_ascii_lowercase(), term.name.clone());
                if saved.is_some_and(|name| name != term.name) {
                    return Err("duplicate".into());
                }
            }
        }
        let mut rules: Vec<_> = pairs.into_iter().collect();
        rules.sort_by_key(|(key, _)| std::cmp::Reverse(key.len()));
        Ok(Self(rules))
    }

    // Expand only the search topic. Keep a multiword spelling together and prefer
    // the longest glossary entry at each word boundary, just as in live correction.
    pub(super) fn search_terms(&self, mut topic: &str) -> Vec<Vec<String>> {
        let entries: Vec<_> = self.0.iter().map(|(key, name)| (key.to_lowercase(), name)).collect();
        let mut terms = Vec::new();
        while !topic.is_empty() {
            if let Some((key, name)) = entries.iter().find(|(key, _)| {
                topic.strip_prefix(key).is_some_and(|rest| rest.is_empty() || rest.starts_with(char::is_whitespace))
            }) {
                terms.push(entries.iter().filter(|(_, group)| group == name)
                    .map(|(variant, _)| variant.clone()).collect());
                topic = topic[key.len()..].trim_start();
            } else {
                let (word, rest) = topic.split_once(char::is_whitespace).unwrap_or((topic, ""));
                terms.push(vec![word.to_owned()]);
                topic = rest.trim_start();
            }
        }
        terms
    }

    pub(crate) fn correct(&self, text: String) -> String {
        if self.0.is_empty() {
            return text;
        }
        // Prefer the longest literal match, never run replacement text through the rules again.
        let word = |c: char| c.is_ascii_alphanumeric() || c == '_';
        let mut output = String::new();
        let mut rest = text.as_str();
        while !rest.is_empty() {
            let before = text[..text.len() - rest.len()].chars().next_back();
            let matched = self.0.iter().find(|(alias, _)| {
                rest.get(..alias.len())
                    .is_some_and(|s| s.eq_ignore_ascii_case(alias))
                    && !(alias.starts_with(word) && before.is_some_and(word))
                    && !(alias.ends_with(word) && rest[alias.len()..].starts_with(word))
            });
            if let Some((alias, name)) = matched {
                output.push_str(name);
                rest = &rest[alias.len()..];
            } else {
                let c = rest.chars().next().unwrap();
                output.push(c);
                rest = &rest[c.len_utf8()..];
            }
        }
        output
    }
}

fn update(
    dir: &Path,
    id: Uuid,
    expected: Option<&str>,
    edit: Option<Vec<Term>>,
    headings: Option<Vec<String>>,
) -> Result<Vocabulary, String> {
    let mut lib = load(dir)?;
    if !lib.series.contains_key(&id) {
        return Err("stale".into());
    }
    let previous = lib
        .vocabulary
        .get(&id)
        .map(Vec::as_slice)
        .unwrap_or_default();
    let current = lib.recap_headings.get(&id).map(Vec::as_slice).unwrap_or_default();
    let version = digest(&(id, previous, current));
    let writing = edit.is_some() || headings.is_some();
    if expected.is_some_and(|v| v != version) || (writing && expected.is_none()) {
        return Err("stale".into());
    }
    if let Some(terms) = edit {
        Rules::compile(&terms)?;
        if terms.is_empty() {
            lib.vocabulary.remove(&id);
        } else {
            lib.vocabulary.insert(id, terms);
        }
    }
    if let Some(labels) = headings {
        let mut seen = std::collections::BTreeSet::new();
        if labels.len() > 6 || labels.iter().any(|label| {
            label.trim() != label || label.chars().count() > 64 || label.chars().any(char::is_control)
                || !label.chars().any(char::is_alphanumeric) || context::redact_secrets(label).1 > 0
                || !seen.insert(label.to_lowercase())
        }) {
            return Err("headings".into());
        }
        if labels.is_empty() {
            lib.recap_headings.remove(&id);
        } else {
            lib.recap_headings.insert(id, labels);
        }
    }
    if writing { save(dir, &mut lib)?; }
    let terms = lib.vocabulary.remove(&id).unwrap_or_default();
    let headings = lib.recap_headings.remove(&id).unwrap_or_default();
    Ok(Vocabulary {
        revision: lib.revision.ok_or("stale")?,
        version: digest(&(id, &terms, &headings)),
        terms,
        headings,
    })
}

pub(crate) fn for_meeting(dir: &Path, id: Uuid, version: &str) -> Result<Rules, String> {
    Rules::compile(&update(dir, id, Some(version), None, None)?.terms)
}

pub(crate) fn headings_for_meeting(dir: &Path, id: Uuid, version: &str) -> Result<Vec<String>, String> {
    let labels = update(dir, id, Some(version), None, None)?.headings;
    if labels.is_empty() { return Err("stale".into()); }
    Ok(labels)
}

#[tauri::command]
pub async fn series_vocabulary(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, Arc<AppState>>,
    series_id: Uuid,
    expected: Option<String>,
    terms: Option<Vec<Term>>,
    headings: Option<Vec<String>>,
) -> Result<Vocabulary, String> {
    crate::require_main_window(&window)?;
    let _lock = state.archive_lock.lock().await;
    if terms.is_some() || headings.is_some() {
        super::ensure_inactive(&state, series_id).await?;
    }
    let dir = archive::sessions_dir(&app)?;
    tauri::async_runtime::spawn_blocking(move || {
        update(&dir, series_id, expected.as_deref(), terms, headings)
    })
    .await
    .map_err(|_| "storage")?
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::series::{Change, update as change};

    #[test]
    fn spelling_is_scoped_versioned_and_applied_once() {
        let dir = std::env::temp_dir().join(format!("vocabulary-{}", Uuid::new_v4()));
        std::fs::create_dir(&dir).unwrap();
        let lib = change(
            &dir,
            None,
            Some(Change::Create {
                name: "Alpha".into(),
            }),
        )
        .unwrap();
        let a = *lib.series.keys().next().unwrap();
        let lib = change(
            &dir,
            lib.revision,
            Some(Change::Create {
                name: "Beta".into(),
            }),
        )
        .unwrap();
        let b = *lib.series.keys().find(|id| **id != a).unwrap();
        let empty = update(&dir, a, None, None, None).unwrap();
        let edit = vec![
            Term {
                name: "OpenGlance".into(),
                aliases: vec!["open glance".into(), "欧喷".into()],
            },
            Term {
                name: "OGL".into(),
                aliases: vec!["open glance labs".into()],
            },
        ];
        let saved = update(&dir, a, Some(&empty.version), Some(edit), None).unwrap();
        let mut selection: super::super::edition::Selection = serde_json::from_value(
            serde_json::json!({"id": a, "vocabularyVersion": saved.version}),
        )
        .unwrap();
        assert!(matches!(selection.resolve(&dir, true, true), Err(e) if e == "consent"));
        assert!(selection.resolve(&dir, false, true).unwrap().is_none());
        selection.cloud_confirmed = true;
        assert!(selection.resolve(&dir, true, true).unwrap().is_none());
        assert!(for_meeting(&dir, a, &empty.version).is_err());
        assert!(for_meeting(&dir, b, &saved.version).is_err());
        assert!(update(&dir, b, None, None, None).unwrap().terms.is_empty());
        let rules = for_meeting(&dir, a, &saved.version).unwrap();
        assert_eq!(
            rules.correct(
                "试试OPEN GLANCE、欧喷和open glance labs。Reopen glance XOpenGlance2".into()
            ),
            "试试OpenGlance、OpenGlance和OGL。Reopen glance XOpenGlance2"
        );
        let conflict = vec![
            Term {
                name: "A".into(),
                aliases: vec!["same".into()],
            },
            Term {
                name: "B".into(),
                aliases: vec!["SAME".into()],
            },
        ];
        assert!(update(&dir, a, Some(&saved.version), Some(conflict), None).is_err());
        let labels = vec!["Decisions".to_string(), "Follow-up".to_string()];
        let format = update(&dir, a, Some(&saved.version), None, Some(labels.clone())).unwrap();
        assert_eq!(format.terms.len(), 2);
        let snapshot = headings_for_meeting(&dir, a, &format.version).unwrap();
        assert!(headings_for_meeting(&dir, b, &format.version).is_err());
        assert!(headings_for_meeting(&dir, a, &saved.version).is_err());
        let reset = update(&dir, a, Some(&format.version), None, Some(vec![])).unwrap();
        assert!(reset.headings.is_empty());
        assert!(headings_for_meeting(&dir, a, &format.version).is_err());
        assert_eq!(snapshot, labels);
        let lib = load(&dir).unwrap();
        change(&dir, lib.revision, Some(Change::Delete { id: a })).unwrap();
        assert!(load(&dir).unwrap().vocabulary.is_empty());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
