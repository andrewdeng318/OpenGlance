//! On-demand local search. Transcript turns never become model evidence.
use super::{
    AppHandle, AppState, Arc, BTreeMap, BTreeSet, DateTime, Path, State, Utc, Uuid, WebviewWindow,
    archive, context, digest, load, visit,
};
use crate::state::{Settings, TranscriptSegment};
use serde::{Deserialize, Serialize};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Hit {
    session_id: Uuid,
    line: usize,
    digest: String,
    excerpt: String,
    timestamp: DateTime<Utc>,
    markdown: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Quote {
    series_id: Uuid,
    line: usize,
    digest: String,
}

impl Quote {
    pub(crate) fn verify(
        self,
        dir: &Path,
        session_id: &str,
        turns: &[TranscriptSegment],
    ) -> Result<(), String> {
        let id = Uuid::parse_str(session_id).map_err(|_| "stale")?;
        let turn = self
            .line
            .checked_sub(1)
            .and_then(|n| turns.get(n))
            .ok_or("stale")?;
        if digest(&(id, turn)) != self.digest
            || load(dir)?.members.get(&id) != Some(&self.series_id)
        {
            return Err("stale".into());
        }
        Ok(())
    }
}

pub(crate) fn allowed(settings: &Settings) -> Result<(), String> {
    if !settings.save_answers || !settings.save_transcripts {
        return Err("disabled".into());
    }
    Ok(())
}

fn excerpt(text: &str, words: &[&str]) -> Option<String> {
    let safe = context::redact_secrets(text.trim()).0;
    let lower = safe.to_lowercase();
    let first = lower.find(words[0])?;
    if !words[1..].iter().all(|word| lower.contains(word)) {
        return None;
    }
    let offset = lower[..first].chars().count().saturating_sub(60);
    let mut chars = safe.chars().skip(offset);
    let mut sample: String = chars.by_ref().take(220).collect();
    if offset > 0 {
        sample.insert(0, '…')
    }
    if chars.next().is_some() {
        sample.push('…')
    }
    Some(sample)
}

fn search(
    dir: &Path,
    series_id: Uuid,
    source_ids: &BTreeSet<Uuid>,
    query: &str,
) -> Result<Vec<Hit>, String> {
    let query = query.trim();
    if query.is_empty() || query.chars().count() > 120 {
        return Err("invalid".into());
    }
    let normalized = query.to_lowercase();
    let words: Vec<_> = normalized.split_whitespace().collect();
    let lib = load(dir)?;
    let ids: BTreeSet<_> = lib
        .members
        .iter()
        .filter_map(|(id, parent)| (*parent == series_id).then_some(*id))
        .collect();
    if !lib.series.contains_key(&series_id) || &ids != source_ids {
        return Err("stale".into());
    }
    let mut by_meeting = BTreeMap::new();
    visit(dir, &ids, |id, started, ended, detail| {
        by_meeting.remove(&id);
        if !ended {
            return;
        }
        let (turns, markdown) = match detail {
            archive::SavedDetail::Json(record) => (record.segments, false),
            archive::SavedDetail::Markdown(raw) => (crate::chapters::markdown_turns(&raw), true),
        };
        let hits: Vec<_> = turns
            .iter()
            .enumerate()
            .rev()
            .filter_map(|(n, turn)| {
                let excerpt = excerpt(&turn.text, &words)?;
                Some(Hit {
                    session_id: id,
                    line: n + 1,
                    digest: digest(&(id, turn)),
                    excerpt,
                    timestamp: turn.timestamp,
                    markdown,
                })
            })
            .take(3)
            .collect();
        if !hits.is_empty() {
            by_meeting.insert(id, (started, hits));
        }
    })?;
    let mut meetings: Vec<_> = by_meeting.into_values().collect();
    meetings.sort_by_key(|(started, _)| std::cmp::Reverse(*started));
    Ok(meetings
        .into_iter()
        .flat_map(|(_, hits)| hits)
        .take(30)
        .collect())
}

#[tauri::command]
pub async fn search_series_speech(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, Arc<AppState>>,
    series_id: Uuid,
    source_ids: BTreeSet<Uuid>,
    query: String,
) -> Result<Vec<Hit>, String> {
    crate::require_main_window(&window)?;
    let _lock = state.archive_lock.lock().await;
    allowed(&state.inner.lock().await.settings)?;
    let hits = tauri::async_runtime::spawn_blocking(move || {
        search(
            &archive::sessions_dir(&app)?,
            series_id,
            &source_ids,
            &query,
        )
    })
    .await
    .map_err(|_| "storage")??;
    allowed(&state.inner.lock().await.settings)?;
    Ok(hits)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{ModelMode, SessionRecord};
    use std::fs;

    #[test]
    fn finds_only_finished_project_turns_and_checks_the_opened_source() {
        let dir = std::env::temp_dir().join(format!("og-project-speech-{}", Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let project = Uuid::new_v4();
        let other = Uuid::new_v4();
        let mut library = super::super::Library::default();
        library.series.insert(project, "Test".into());
        library.series.insert(other, "Unrelated".into());
        let mut ids = BTreeSet::new();
        for (parent, json, finished) in [
            (project, true, true),
            (project, false, true),
            (project, true, false),
            (other, true, true),
        ] {
            let mut record = SessionRecord::new(ModelMode::Local);
            if finished {
                record.ended_at = Some(record.started_at + chrono::Duration::minutes(1));
            }
            for line in ["Introduction", "Replacement devices 替换设备"] {
                record.segments.push(TranscriptSegment {
                    segment_id: Uuid::new_v4().to_string(),
                    channel: "system_audio".into(),
                    text: line.into(),
                    timestamp: record.started_at,
                });
            }
            let id = Uuid::parse_str(&record.session_id).unwrap();
            library.members.insert(id, parent);
            if parent == project {
                ids.insert(id);
            }
            archive::persist_session_in_dir(
                &dir,
                &record,
                &Settings {
                    export_json: json,
                    export_markdown: !json,
                    ..Settings::default()
                },
                &Default::default(),
            );
        }
        super::super::save(&dir, &mut library).unwrap();
        let hits = search(&dir, project, &ids, "设备 replacement").unwrap();
        assert_eq!(hits.len(), 2);
        assert_eq!(hits.iter().filter(|h| h.markdown).count(), 1);
        for hit in hits {
            assert!(ids.contains(&hit.session_id));
            assert_eq!(hit.line, 2);
            let id = hit.session_id.to_string();
            let saved = crate::review::open(&dir, &id).unwrap();
            let quote = || Quote {
                series_id: project,
                line: hit.line,
                digest: hit.digest.clone(),
            };
            quote().verify(&dir, &id, saved.typed_turns()).unwrap();
            let mut changed = saved.typed_turns().to_vec();
            changed[1].text = "Revised".into();
            assert!(quote().verify(&dir, &id, &changed).is_err());
            library.members.insert(hit.session_id, other);
            super::super::save(&dir, &mut library).unwrap();
            assert!(quote().verify(&dir, &id, saved.typed_turns()).is_err());
        }
        assert!(search(&dir, project, &ids, "设备").is_err());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn restricts_retained_excerpts() {
        assert!(
            allowed(&Settings {
                save_transcripts: false,
                ..Settings::default()
            })
            .is_err()
        );
        assert!(
            allowed(&Settings {
                save_answers: false,
                ..Settings::default()
            })
            .is_err()
        );
        let text = format!("{} delivery {}", "交".repeat(300), "付".repeat(500));
        let sample = excerpt(&text, &["delivery"]).unwrap();
        assert!(sample.contains("delivery") && sample.chars().count() <= 222);
        assert!(excerpt("{{SECRET_jzxhqtoc}}", &["exampleprivatevalue"]).is_none());
    }
}
