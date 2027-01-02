//! Read only speech from a completed archive. Never reuse its identity or other content.
use super::{Draft, HashMap, MAX_TURNS, Turn, Uuid, draft};
use crate::state::{SCHEMA_VERSION, TranscriptSegment};
use chrono::{DateTime, Datelike, Utc};
use serde::Deserialize;
use std::collections::HashSet;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Transcript {
    schema_version: u32,
    session_id: Uuid,
    started_at: DateTime<Utc>,
    ended_at: Option<DateTime<Utc>>,
    transcription_issue: Option<serde::de::IgnoredAny>,
    #[serde(default)]
    recovery_gaps: Vec<serde::de::IgnoredAny>,
    segments: Vec<TranscriptSegment>,
    #[serde(default)]
    speaker_names: HashMap<String, String>,
}

impl Transcript {
    pub(super) fn review(self) -> Option<Draft> {
        let end = self.ended_at?;
        let duration = end - self.started_at;
        if self.schema_version != SCHEMA_VERSION
            || self.session_id.is_nil()
            || self.transcription_issue.is_some()
            || !self.recovery_gaps.is_empty()
            || !(1..=MAX_TURNS).contains(&self.segments.len())
            || !(1..=9999).contains(&self.started_at.year())
            || duration.num_milliseconds() < 1
            || duration > chrono::Duration::hours(2)
        {
            return None;
        }
        let mut seen = HashSet::new();
        let mut rows = Vec::with_capacity(self.segments.len());
        for segment in self.segments {
            let id = segment.segment_id;
            let name = self.speaker_names.get(&id);
            if id.trim().is_empty()
                || !seen.insert(id)
                || !(self.started_at..=end).contains(&segment.timestamp)
                || segment.text.trim().is_empty()
                || segment.text.len() > 64_000
                || segment.text.contains('\0')
                || name.is_some_and(|s| {
                    s.trim().is_empty()
                        || s.chars().count() > 120
                        || s.chars().any(char::is_control)
                })
            {
                return None;
            }
            rows.push((
                Turn {
                    start_ms: (segment.timestamp - self.started_at).num_milliseconds() as usize,
                    // Only turn starts are stored. Preserve trailing silence in the meeting duration.
                    end_ms: duration.num_milliseconds() as usize,
                    text: segment.text,
                    cluster: None,
                },
                name.cloned(),
            ));
        }
        let mut result = draft(rows)?;
        result.started_at = Some(self.started_at);
        Some(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        archive,
        imports::{Approval, Recording, Source, captions::read, save},
        state::{ModelMode, SessionRecord, Settings},
    };
    use std::{fs, sync::Arc};

    #[test]
    fn a_completed_archive_round_trips_as_a_distinct_reviewed_transcript() {
        let dir = std::env::temp_dir().join(format!("transcript-{}", Uuid::new_v4()));
        fs::create_dir(&dir).unwrap();
        let mut session = SessionRecord::new(ModelMode::Local);
        session.started_at = "2026-11-01T06:23:44.123456Z".parse().unwrap();
        session.ended_at = Some(session.started_at + chrono::Duration::seconds(20));
        for (id, ms, text) in [
            ("a", 2050, "Confirmed."),
            ("b", 2050, "收到。"),
            ("c", 5000, "Friday."),
        ] {
            session.segments.push(TranscriptSegment {
                segment_id: id.into(),
                channel: "microphone".into(),
                text: text.into(),
                timestamp: session.started_at + chrono::Duration::milliseconds(ms),
            });
        }
        session.speaker_names =
            HashMap::from([("a".into(), "Lee".into()), ("c".into(), "Lee".into())]);
        let settings = Settings::default();
        archive::persist_session_in_dir(&dir, &session, &settings, &HashMap::new());
        let path = fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .map(|f| f.path())
            .find(|p| p.extension().is_some_and(|e| e == "json"))
            .unwrap();
        let raw = fs::read(&path).unwrap();
        let draft = read(&path, "json").unwrap();
        assert_eq!(draft.started_at, Some(session.started_at));
        assert_eq!(draft.names[&2], "Lee");
        assert_eq!(
            draft.candidate.turns[0].cluster,
            draft.candidate.turns[2].cluster
        );
        assert_eq!(draft.candidate.turns[1].cluster, None);
        let id = Uuid::new_v4();
        let mut names = draft.names.clone();
        names.insert(2, "Sam".into());
        let approval = Approval {
            id,
            revision: draft.candidate.id,
            started_at: draft.started_at.unwrap(),
            series_id: None,
            title: String::new(),
            names,
        };
        let input = Recording {
            source: Source {
                id,
                name: "Meeting.json".into(),
                duration_ms: draft.duration(),
            },
            samples: Arc::new(vec![]),
            job: None,
            candidate: Some(draft.candidate),
        };
        let result = save(&dir, &settings, &input, approval).unwrap();
        assert_ne!(result.session_id, session.session_id);
        let archive::SavedDetail::Json(new) =
            archive::read_session_in_dir(&dir, &result.session_id).unwrap()
        else {
            panic!()
        };
        assert_eq!(new.started_at, session.started_at);
        assert_eq!(new.ended_at, session.ended_at);
        assert_eq!(new.segments.len(), 3);
        for (before, after) in session.segments.iter().zip(&new.segments) {
            assert_ne!(before.segment_id, after.segment_id);
            assert_eq!(before.text, after.text);
            assert_eq!(before.timestamp, after.timestamp);
        }
        assert_eq!(new.speaker_names[&new.segments[2].segment_id], "Sam");
        assert_eq!(fs::read(&path).unwrap(), raw);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn private_fields_stay_out_and_incomplete_files_do_not_lose_warnings() {
        let mut data = serde_json::json!({
            "schemaVersion":SCHEMA_VERSION, "sessionId":Uuid::new_v4(),
            "startedAt":"2026-12-31T00:00:00Z","endedAt":"2026-12-31T00:00:10Z",
            "segments":[{"segmentId":"t","channel":"system_audio","timestamp":"2026-12-31T00:00:01Z","text":"Ready."}],
            "speakerNames":{"other":"Private"}, "answers":[{"content":"Private"}], "annotations":["Private"],"snapshots":["Private"]
        });
        let review = |v| serde_json::from_value::<Transcript>(v).unwrap().review();
        let preview = serde_json::to_string(&review(data.clone()).unwrap()).unwrap();
        assert!(!preview.contains("Private"));
        assert!(preview.contains("startedAt"));
        for field in ["transcriptionIssue", "recoveryGaps"] {
            let mut partial = data.clone();
            partial[field] = serde_json::json!(["gap"]);
            assert!(review(partial).is_none());
        }
        let mut unfinished = data.clone();
        unfinished["endedAt"] = serde_json::Value::Null;
        assert!(review(unfinished).is_none());
        let duplicate = data["segments"][0].clone();
        data["segments"].as_array_mut().unwrap().push(duplicate);
        assert!(review(data).is_none());
    }
}
