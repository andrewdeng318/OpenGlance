//! Only selected contact fields persist. Matches come from the current project brief.
use super::{AppState, Item, archive, context, digest, edition::Edition, evidence, load, save};
use serde::{Deserialize, Serialize};
use std::{path::Path, sync::Arc};
use tauri::{AppHandle, State, WebviewWindow};
use uuid::Uuid;

#[derive(Serialize, Deserialize, Clone)]
pub struct Link {
    name: String,
    alias: String,
    organization: bool,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Edit {
    Match { link: Link, proof: Option<String> },
    Remove { index: usize, revision: Uuid },
}

#[derive(Serialize)]
pub struct Directory {
    revision: Uuid,
    links: Vec<Link>,
    items: Vec<Item>,
    proof: Option<String>,
}

fn check(link: &Link, saved: &[Link]) -> Result<(), String> {
    for word in [&link.name, &link.alias] {
        if !(2..=80).contains(&word.chars().count())
            || word.trim() != word
            || !word.chars().any(char::is_alphanumeric)
            || word.chars().any(char::is_control)
            || context::redact_secrets(word).1 > 0
        {
            return Err("contact".into());
        }
    }
    let alias = link.alias.to_lowercase();
    let name = link.name.to_lowercase();
    if alias == name
        || saved.len() >= 100
        || saved.iter().any(|other| {
            other.alias.to_lowercase() == alias
                || other.name.to_lowercase() == alias
                || other.alias.to_lowercase() == name
        })
    {
        return Err("contact".into());
    }
    Ok(())
}

fn contains_alias(text: &str, alias: &str) -> bool {
    let text = text.to_lowercase();
    let alias = alias.to_lowercase();
    let word = |c: char| c.is_ascii_alphanumeric() || c == '_';
    text.match_indices(&alias).any(|(i, _)| {
        !(alias.starts_with(word) && text[..i].ends_with(word)
            || alias.ends_with(word) && text[i + alias.len()..].starts_with(word))
    })
}

fn directory(dir: &Path, id: Uuid, enabled: bool, edit: Option<Edit>) -> Result<Directory, String> {
    let mut lib = load(dir)?;
    if !lib.series.contains_key(&id) {
        return Err("stale".into());
    }
    let mut proof = None;
    let mut items = Vec::new();
    if enabled {
        let mut data = evidence(dir, id)?;
        Edition::preparation(&mut data, None)?;
        items = data.items;
    }
    let revision = lib.revision.ok_or("stale")?;
    let mut links = lib.contacts.remove(&id).unwrap_or_default();
    let mut changed = false;
    match edit {
        Some(Edit::Remove {
            index,
            revision: expected,
        }) => {
            if revision != expected || index >= links.len() {
                return Err("stale".into());
            }
            links.remove(index);
            changed = true;
        }
        Some(Edit::Match {
            link,
            proof: expected,
        }) => {
            if !enabled {
                return Err("disabled".into());
            }
            check(&link, &links)?;
            if !items
                .iter()
                .any(|item| !item.sources.is_empty() && contains_alias(&item.text, &link.alias))
            {
                return Err("noMention".into());
            }
            let stamp = digest(&(id, revision, &link, &items));
            if let Some(expected) = expected {
                if expected != stamp {
                    return Err("stale".into());
                }
                links.push(link);
                changed = true;
            } else {
                proof = Some(stamp);
            }
        }
        None => {}
    }
    if changed {
        if !links.is_empty() {
            lib.contacts.insert(id, links.clone());
        }
        save(dir, &mut lib)?;
    }
    Ok(Directory {
        revision: lib.revision.ok_or("stale")?,
        links,
        items,
        proof,
    })
}

#[tauri::command]
pub async fn series_contacts(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, Arc<AppState>>,
    series_id: Uuid,
    edit: Option<Edit>,
) -> Result<Directory, String> {
    crate::require_main_window(&window)?;
    let _lock = state.archive_lock.lock().await;
    let enabled = state.inner.lock().await.settings.save_answers;
    let dir = archive::sessions_dir(&app)?;
    tauri::async_runtime::spawn_blocking(move || directory(&dir, series_id, enabled, edit))
        .await
        .map_err(|_| "storage")?
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::series::{Change, update};

    #[test]
    fn a_preview_is_scoped_and_revocation_survives_disabled_answers() {
        let dir = std::env::temp_dir().join(format!("og-contacts-{}", Uuid::new_v4()));
        std::fs::create_dir(&dir).unwrap();
        let first = update(
            &dir,
            None,
            Some(Change::Create {
                name: "North".into(),
            }),
        )
        .unwrap();
        let a = *first.series.keys().next().unwrap();
        let book = update(
            &dir,
            first.revision,
            Some(Change::Create {
                name: "East".into(),
            }),
        )
        .unwrap();
        let b = *book.series.keys().find(|key| **key != a).unwrap();
        let link = Link {
            name: "Alex North".into(),
            alias: "A.N.".into(),
            organization: false,
        };
        let request = |proof| {
            Some(Edit::Match {
                link: link.clone(),
                proof,
            })
        };
        assert!(!contains_alias("Raw data", "AW"));
        assert!(contains_alias("请周工复核", "周工"));
        assert!(matches!(directory(&dir, a, true, request(None)), Err(e) if e == "noMention"));
        for (id, title) in [(a, "North"), (b, "East")] {
            let sid = crate::series::tests::add(&dir, 1, "## Decisions\n- Ask A.N. about delivery");
            crate::series::link_saved(&dir, id, &sid.to_string(), title).unwrap();
            let view = evidence(&dir, id).unwrap();
            let approval = serde_json::from_value(serde_json::json!({
                "seriesId": id, "revision":view.revision, "labels":{(view.items[0].key.clone()):"current"}
            })).unwrap();
            crate::series::edition::confirm(&dir, approval, crate::state::Language::En).unwrap();
        }
        let review = directory(&dir, a, true, request(None)).unwrap();
        assert!(review.links.is_empty());
        assert!(directory(&dir, b, true, request(review.proof.clone())).is_err());
        let saved = directory(&dir, a, true, request(review.proof.clone())).unwrap();
        assert_eq!(saved.links.len(), 1);
        assert!(directory(&dir, b, true, None).unwrap().links.is_empty());
        let removed = directory(
            &dir,
            a,
            false,
            Some(Edit::Remove {
                index: 0,
                revision: saved.revision,
            }),
        )
        .unwrap();
        assert!(removed.links.is_empty());
        assert!(directory(&dir, a, true, request(review.proof)).is_err());
        assert!(load(&dir).unwrap().contacts.is_empty());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
