//! On-demand local search. Transcript turns never become model evidence.
use super::{
    AppHandle, AppState, Arc, BTreeMap, BTreeSet, DateTime, Path, State, Utc, Uuid, WebviewWindow,
    archive, context, digest, load, visit, vocabulary::Rules,
};
use crate::{review::SavedMeeting, state::Settings};
use chrono::{Datelike, Days, Local, NaiveDate};
use serde::{Deserialize, Serialize};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Hit {
    session_id: Uuid,
    line: usize,
    digest: String,
    excerpt: String,
    speaker: Option<String>,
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
        saved: &SavedMeeting,
    ) -> Result<(), String> {
        let id = Uuid::parse_str(session_id).map_err(|_| "stale")?;
        let (started, turn, speaker) = self
            .line
            .checked_sub(1)
            .and_then(|n| saved.spoken_turn(n))
            .ok_or("stale")?;
        if digest(&(id, started, turn, speaker)) != self.digest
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

struct Filters<'a> {
    dates: Option<std::ops::RangeInclusive<NaiveDate>>,
    speaker: Option<&'a str>,
    topic: &'a str,
}

fn filters(query: &str, today: NaiveDate) -> Result<Filters<'_>, String> {
    let mut rest = query.trim();
    let mut dates = None;
    if let Some(("meeting" | "会议", value)) = rest.split_once([':', '：']) {
        let (when, topic) = value
            .trim_start()
            .split_once(char::is_whitespace)
            .unwrap_or((value.trim(), ""));
        rest = topic.trim_start();
        let day = |date| date..=date;
        dates = Some(match when {
            "today" | "今天" => day(today),
            "yesterday" | "昨天" => day(today.pred_opt().ok_or("invalid")?),
            "this-week" | "本周" | "last-week" | "上周" => {
                let offset = today.weekday().num_days_from_monday() as u64
                    + if matches!(when, "last-week" | "上周") {
                        7
                    } else {
                        0
                    };
                let first = today.checked_sub_days(Days::new(offset)).ok_or("invalid")?;
                first..=first.checked_add_days(Days::new(6)).ok_or("invalid")?
            }
            _ if when.len() == 10 => {
                day(NaiveDate::parse_from_str(when, "%Y-%m-%d").map_err(|_| "invalid")?)
            }
            _ => return Err("invalid".into()),
        });
    }
    let mut speaker = None;
    if let Some(label) = rest.strip_prefix('@') {
        let (name, topic) = label.split_once([':', '：']).unwrap_or((label, ""));
        if name.trim().is_empty() {
            return Err("invalid".into());
        }
        speaker = Some(name.trim());
        rest = topic;
    }
    Ok(Filters {
        dates,
        speaker,
        topic: rest.trim(),
    })
}

fn position(text: &str, spellings: &[String]) -> Option<usize> {
    if let [word] = spellings {
        return text.find(word);
    }
    // A short alias such as "AI" must not match the middle of "mail".
    let word = |c: char| c.is_ascii_alphanumeric() || c == '_';
    spellings
        .iter()
        .filter_map(|variant| {
            text.match_indices(variant).find_map(|(i, matched)| {
                let before = matched.starts_with(word) && text[..i].ends_with(word);
                let after = matched.ends_with(word) && text[i + matched.len()..].starts_with(word);
                (!before && !after).then_some(i)
            })
        })
        .min()
}

fn excerpt(text: &str, terms: &[Vec<String>]) -> Option<String> {
    let safe = context::redact_secrets(text.trim()).0;
    if safe.is_empty() {
        return None;
    }
    let offset = if let Some((first, rest)) = terms.split_first() {
        let lower = safe.to_lowercase();
        let start = position(&lower, first)?;
        for term in rest {
            position(&lower, term)?;
        }
        lower[..start].chars().count().saturating_sub(60)
    } else {
        0
    };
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
    let filter = filters(&normalized, Local::now().date_naive())?;
    let lib = load(dir)?;
    let ids: BTreeSet<_> = lib
        .members
        .iter()
        .filter_map(|(id, parent)| (*parent == series_id).then_some(*id))
        .collect();
    if !lib.series.contains_key(&series_id) || &ids != source_ids {
        return Err("stale".into());
    }
    let glossary = lib
        .vocabulary
        .get(&series_id)
        .map(Vec::as_slice)
        .unwrap_or_default();
    let terms = Rules::compile(glossary)?.search_terms(filter.topic);
    let mut by_meeting = BTreeMap::new();
    visit(dir, &ids, |id, started, ended, detail| {
        by_meeting.remove(&id);
        if !ended
            || filter
                .dates
                .as_ref()
                .is_some_and(|days| !days.contains(&started.with_timezone(&Local).date_naive()))
        {
            return;
        }
        let (turns, speakers, markdown) = match detail {
            archive::SavedDetail::Json(record) => (record.segments, record.speaker_names, false),
            archive::SavedDetail::Markdown(raw) => {
                let parsed = crate::chapters::markdown_transcript(&raw);
                (parsed.turns, parsed.speakers.into_iter().collect(), true)
            }
        };
        let hits: Vec<_> = turns
            .iter()
            .enumerate()
            .rev()
            .filter_map(|(n, turn)| {
                // Only explicit labels count. A channel or a name in the text is not attribution.
                let name = speakers.get(&turn.segment_id).map(String::as_str);
                let speaker = name
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(|s| context::redact_secrets(s).0);
                if let Some(expected) = filter.speaker
                    && speaker.as_deref()?.to_lowercase() != expected
                {
                    return None;
                }
                let excerpt = excerpt(&turn.text, &terms)?;
                Some(Hit {
                    session_id: id,
                    line: n + 1,
                    digest: digest(&(id, started, turn, name)),
                    speaker,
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
    use crate::state::{ModelMode, SessionRecord, TranscriptSegment};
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
        library.vocabulary.insert(
            project,
            serde_json::from_value(serde_json::json!([
                {"name":"Spare Kit","aliases":["备件", "Replacement devices"]},
                {"name":"Spare","aliases":["Introduction"]}
            ]))
            .unwrap(),
        );
        library.vocabulary.insert(
            other,
            serde_json::from_value(serde_json::json!([
                {"name":"OtherKit","aliases":["Replacement devices"]}
            ]))
            .unwrap(),
        );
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
            record
                .speaker_names
                .insert(record.segments[1].segment_id.clone(), "Sam Lee".into());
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
        let day = hits[0].timestamp.with_timezone(&Local).date_naive();
        assert_eq!(
            search(&dir, project, &ids, &format!("会议：{day} @SAM Lee：设备"))
                .unwrap()
                .len(),
            2
        );
        assert_eq!(search(&dir, project, &ids, "@sam lee").unwrap().len(), 2);
        for term in [
            "@Sam",
            "@system_audio",
            "@Sam Lee: Introduction",
            "meeting:1999-05-01",
        ] {
            assert!(search(&dir, project, &ids, term).unwrap().is_empty());
        }
        for topic in [
            "Spare Kit",
            "备件 设备",
            "replacement devices",
            "spare kit 替换",
        ] {
            let query = format!("meeting:{day} @Sam Lee: {topic}");
            let found = search(&dir, project, &ids, &query).unwrap();
            assert_eq!(found.len(), 2);
            assert!(
                found
                    .iter()
                    .all(|hit| hit.excerpt == "Replacement devices 替换设备"
                        && hits.iter().any(|src| src.digest == hit.digest))
            );
        }
        for query in ["otherkit", "@备件", "备件 introduction"] {
            assert!(search(&dir, project, &ids, query).unwrap().is_empty());
        }
        for hit in hits {
            assert_eq!(hit.speaker.as_deref(), Some("Sam Lee"));
            assert!(ids.contains(&hit.session_id));
            assert_eq!(hit.line, 2);
            let id = hit.session_id.to_string();
            let saved = crate::review::open(&dir, &id).unwrap();
            let quote = || Quote {
                series_id: project,
                line: hit.line,
                digest: hit.digest.clone(),
            };
            quote().verify(&dir, &id, &saved).unwrap();
            let (started, turn, name) = saved.spoken_turn(1).unwrap();
            let mut changed = turn.clone();
            changed.text = "Revised".into();
            for stale in [
                digest(&(hit.session_id, started, &changed, name)),
                digest(&(hit.session_id, started, turn, "Sam Lee Jr")),
                digest(&(
                    hit.session_id,
                    started + chrono::Duration::days(1),
                    turn,
                    name,
                )),
            ] {
                assert!(
                    Quote {
                        digest: stale,
                        ..quote()
                    }
                    .verify(&dir, &id, &saved)
                    .is_err()
                );
            }
            library.members.insert(hit.session_id, other);
            super::super::save(&dir, &mut library).unwrap();
            assert!(quote().verify(&dir, &id, &saved).is_err());
        }
        assert!(search(&dir, project, &ids, "设备").is_err());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn filters_meetings_by_local_calendar_week_then_speaker_and_topic() {
        let friday = NaiveDate::from_ymd_opt(2027, 1, 1).unwrap();
        let last = filters("meeting:last-week @sam lee: pilot", friday).unwrap();
        assert_eq!(last.speaker, Some("sam lee"));
        assert_eq!(last.topic, "pilot");
        assert_eq!(
            last.dates.unwrap(),
            friday - Days::new(11)..=friday - Days::new(5)
        );
        assert!(
            filters("会议：本周 @李明", friday)
                .unwrap()
                .dates
                .unwrap()
                .contains(&friday)
        );
        assert!(filters("meeting:2027-02-29", friday).is_err());
        assert!(filters("@: pilot", friday).is_err());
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
        let terms = vec![vec!["人工智能".into(), "ai".into()]];
        assert!(excerpt("Send mail", &terms).is_none());
        assert_eq!(excerpt("AI 项目", &terms).as_deref(), Some("AI 项目"));
        let text = format!("{} delivery {}", "交".repeat(300), "付".repeat(500));
        let sample = excerpt(&text, &[vec!["delivery".into()]]).unwrap();
        assert!(sample.contains("delivery") && sample.chars().count() <= 222);
        assert!(excerpt("{{SECRET_jzxhqtoc}}", &[vec!["exampleprivatevalue".into()]]).is_none());
    }
}
