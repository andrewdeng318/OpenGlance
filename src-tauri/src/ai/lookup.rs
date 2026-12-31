//! Explicit local search. Keep the current call and attached materials separate.
use super::live_cues::{passages, rank_passages};
use super::{AiRequestStatus, AnswerRecord, SessionPhase, Utc, Uuid};
use crate::state::{Language, RuntimeInner, SessionRecord};

#[derive(Debug, PartialEq)]
pub(crate) enum Query<'a> {
    Materials(&'a str),
    Transcript(&'a str),
    Questions(&'a str),
}

pub(crate) fn topic(question: &str) -> Option<Query<'_>> {
    let command = question.strip_prefix(['/', '／'])?;
    for (en, zh) in [
        ("find", "查资料"),
        ("recall", "查发言"),
        ("questions", "查问题"),
    ] {
        let rest = if let Some(tail) = command.strip_prefix(zh) {
            tail
        } else if command
            .get(..en.len())
            .is_some_and(|v| v.eq_ignore_ascii_case(en))
        {
            let tail = &command[en.len()..];
            if tail.starts_with(|c: char| c.is_ascii_alphanumeric()) {
                // Never turn a malformed local command into a model request.
                return Some(Query::Transcript(""));
            }
            tail
        } else {
            continue;
        };
        let text = rest.trim_start_matches([':', '：']).trim();
        return Some(match en {
            "find" => Query::Materials(text),
            "questions" => Query::Questions(text),
            _ => Query::Transcript(text),
        });
    }
    None
}

// Keep the confirmed label separate from the display reference. A channel,
// provisional ID or mention in the spoken words cannot identify a speaker.
pub(crate) fn rank_speech<'a>(
    query: &str,
    questions: bool,
    rows: impl Iterator<Item = (Option<&'a str>, String, &'a str)>,
) -> Vec<String> {
    let (speaker, topic) = match query.strip_prefix(['@', '＠']) {
        Some(filter) => {
            let (name, topic) = filter.split_once([':', '：']).unwrap_or((filter, ""));
            if name.trim().is_empty() {
                return Vec::new();
            }
            (Some(name.trim().to_lowercase()), topic)
        }
        None => (None, query),
    };
    let matches = rows.filter_map(|(label, reference, text)| {
        if let Some(name) = &speaker
            && label?.trim().to_lowercase() != *name
        {
            return None;
        }
        // These are question candidates. A later answer can still exist.
        if questions
            && (!super::should_auto_answer(text) || super::small_talk(&super::question_key(text)))
        {
            return None;
        }
        Some((reference, text))
    });
    if !topic.trim().is_empty() {
        return rank_passages(topic.trim(), matches);
    }
    matches
        .take(3)
        .map(|(reference, text)| format!("{reference}\n{}", super::live_cues::clip(text)))
        .collect()
}

const CALL_TURNS: usize = 1200;

fn spoken(session: &SessionRecord, topic: &str, questions: bool) -> (Vec<String>, bool) {
    let now = Utc::now();
    let mut turns: Vec<_> = session
        .segments
        .iter()
        .filter(|s| (session.started_at..=now).contains(&s.timestamp) && !s.text.trim().is_empty())
        .collect();
    // Input channels can deliver turns out of order.
    turns.sort_by_key(|s| std::cmp::Reverse(s.timestamp));
    let limited = turns.len() > CALL_TURNS;
    let rows = turns.into_iter().take(CALL_TURNS).map(|s| {
        let elapsed = (s.timestamp - session.started_at).num_seconds();
        let label = session.speaker_names.get(&s.segment_id).map(String::as_str);
        let name = crate::context::redact_secrets(label.unwrap_or(&s.channel)).0;
        let reference = format!(
            "{:02}:{:02}:{:02} · {name}",
            elapsed / 3600,
            elapsed / 60 % 60,
            elapsed % 60
        );
        (label, reference, s.text.as_str())
    });
    (rank_speech(topic, questions, rows), limited)
}

pub(super) fn answer(
    guard: &RuntimeInner,
    question: &str,
    query: Query<'_>,
    include_transcript: bool,
) -> Result<(String, AnswerRecord), String> {
    let tr = |en: &str, zh: &str| {
        if guard.live().language == Language::Zh {
            zh.to_owned()
        } else {
            en.to_owned()
        }
    };
    let topic = match query {
        Query::Materials(t) | Query::Transcript(t) | Query::Questions(t) => t,
    };
    let questions = matches!(query, Query::Questions(_));
    if (!questions && topic.is_empty()) || topic.chars().count() > 200 {
        return Err(tr(
            "Enter a search topic of up to 200 characters.",
            "请输入最多 200 字的检索主题。",
        ));
    }
    let session = guard
        .current_session
        .as_ref()
        .filter(|_| {
            matches!(
                guard.session_phase,
                SessionPhase::Active | SessionPhase::Paused
            )
        })
        .ok_or_else(|| {
            tr(
                "Search during an active or paused meeting.",
                "请在会议进行中或暂停时检索。",
            )
        })?;
    let (rows, header, missing, limited) = match query {
        Query::Materials(_) => {
            let mount = guard.mounted_context.as_ref().ok_or_else(|| {
                tr(
                    "Attach meeting materials to search them.",
                    "请先挂载本场会议的资料。",
                )
            })?;
            (
                passages(mount, topic),
                tr(
                    "Check these excerpts against the attached originals.",
                    "请对照本场挂载的原文核实以下片段。",
                ),
                tr(
                    "No matching excerpts found in the selected materials.",
                    "在所选资料中未找到匹配片段。",
                ),
                false,
            )
        }
        Query::Transcript(_) | Query::Questions(_) => {
            if !include_transcript {
                return Err(tr(
                    "Enable Transcript to search this call.",
                    "请先勾选「附带转写」再查询本场发言。",
                ));
            }
            let (rows, limited) = spoken(session, topic, questions);
            (
                rows,
                tr(
                    "Verify these quotes in this call’s transcript. Times are from meeting start.",
                    "请核对本场转写原文。时间从会议开始计算。",
                ),
                tr(
                    "No matching speech found in this call.",
                    "在本场转写中未找到匹配发言。",
                ),
                limited,
            )
        }
    };
    let mut content = if rows.is_empty() {
        missing
    } else {
        format!("{header}\n\n{}", rows.join("\n\n"))
    };
    if limited {
        content.push_str(&tr(
            &format!("\n\nSearched the latest {CALL_TURNS} turns only."),
            &format!("\n\n仅检索了最近 {CALL_TURNS} 条发言。"),
        ));
    }
    Ok((
        session.session_id.clone(),
        AnswerRecord {
            answer_id: Uuid::new_v4().to_string(),
            question_id: Uuid::new_v4().to_string(),
            request_id: Uuid::new_v4().to_string(),
            question: crate::context::redact_secrets(question).0,
            content,
            provider_label: "OpenGlance".into(),
            model: tr("Local search", "本机检索"),
            status: AiRequestStatus::Completed,
            error: None,
            pinned: false,
            quotes_transcript: !matches!(query, Query::Materials(_)),
            context_pack_title: None,
            snapshot_id: None,
            snapshot_source_label: None,
            snapshot_archived_path: None,
            created_at: Utc::now(),
        },
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai::{QuestionScope, ReserveResult, try_reserve_request_locked};
    use crate::meeting::{Attachment, assemble};
    use crate::state::{
        AppState, ContextPack, ModelMode, SessionRecord, Settings, TranscriptSegment,
    };
    use std::time::Instant;

    #[tokio::test]
    async fn questions_find_earlier_prompts_without_sending_or_guessing_answer_status() {
        let state = AppState::new(Settings {
            model_mode: ModelMode::Cloud,
            language: Language::En,
            ..Settings::default()
        });
        let mut guard = state.inner.lock().await;
        let mut session = SessionRecord::new(ModelMode::Cloud);
        session.started_at = Utc::now() - chrono::Duration::hours(2);
        for (sec, text) in [
            (45, "Who will approve the pilot budget?"),
            (51, "The pilot budget is approved."),
            (85, "试点什么时候开始？"),
            (95, "How do we test the demo"),
            (133, "Can you hear me?"),
            (134, "听得到吗？"),
        ] {
            session.segments.push(TranscriptSegment {
                timestamp: session.started_at + chrono::Duration::seconds(sec),
                channel: "system_audio".into(),
                text: text.into(),
                segment_id: sec.to_string(),
            });
        }
        session.speaker_names.insert("45".into(), "Sam Lee".into());
        guard.current_session = Some(session);
        guard.session_phase = SessionPhase::Paused;
        let request = |guard: &mut RuntimeInner, q, include| {
            try_reserve_request_locked(guard, q, include, None, None, Instant::now())
        };
        assert!(matches!(
            request(&mut guard, "/questions", false),
            ReserveResult::ManualError(_)
        ));
        let ReserveResult::Local(_, result) = request(&mut guard, "/questions", true) else {
            panic!("expected a local transcript lookup");
        };
        assert!(result.quotes_transcript && result.content.contains("00:00:45 · Sam Lee"));
        assert!(result.content.contains("How do we") && result.content.contains("试点什么时候"));
        assert!(!result.content.contains("hear me") && !result.content.contains("听得到"));
        assert!(!result.content.contains("is approved."));
        for command in [
            "／查问题 ＠Sam Lee：预算",
            "/questions budget",
            "/questions @Sam Lee",
        ] {
            let (_, hit) = answer(&guard, command, topic(command).unwrap(), true).unwrap();
            assert!(
                hit.content.contains("Who will approve") && !hit.content.contains("is approved.")
            );
            assert!(!hit.content.contains("demo") && !hit.content.contains("试点什么时候"));
        }
    }

    #[tokio::test]
    async fn recall_finds_an_early_turn_and_requires_transcript_retention_to_save_it() {
        use crate::archive::{self, SavedDetail};
        use std::{collections::HashMap, fs};

        let state = AppState::new(Settings {
            model_mode: ModelMode::Cloud,
            language: Language::En,
            ..Settings::default()
        });
        let mut guard = state.inner.lock().await;
        let mut session = SessionRecord::new(ModelMode::Cloud);
        session.started_at = Utc::now() - chrono::Duration::hours(2);
        let turn = |sec, text: &str| TranscriptSegment {
            timestamp: session.started_at + chrono::Duration::seconds(sec),
            channel: "system_audio".into(),
            text: text.into(),
            segment_id: sec.to_string(),
        };
        session
            .segments
            .push(turn(3700, "Pilot budget now includes training."));
        session
            .segments
            .push(turn(45, "Pilot budget was provisional."));
        session.speaker_names.insert("45".into(), "Sam".into());
        session
            .segments
            .extend((0..25).map(|i| turn(3800 + i, "Travel arrangements")));
        guard.current_session = Some(session);
        guard.session_phase = SessionPhase::Active;
        let request = "/recall pilot budget";
        let search = |guard: &mut RuntimeInner, include| {
            try_reserve_request_locked(guard, request, include, None, None, Instant::now())
        };
        assert!(matches!(
            search(&mut guard, false),
            ReserveResult::ManualError(_)
        ));
        let ReserveResult::Local(_, record) = search(&mut guard, true) else {
            panic!("expected call quotes")
        };
        assert!(record.quotes_transcript);
        assert!(
            record
                .content
                .contains("00:00:45 · Sam\nPilot budget was provisional.")
        );
        assert!(record.content.contains("01:01:40 · system_audio"));
        assert!(record.content.find("01:01:40") < record.content.find("00:00:45"));
        assert!(!record.content.contains("Travel"));
        let zh = "/查发言 试点预算";
        let (_, translated) = answer(&guard, zh, topic(zh).unwrap(), true).unwrap();
        assert!(translated.content.contains("provisional"));

        let session = guard.current_session.as_mut().unwrap();
        session.speaker_names.insert("45".into(), "Sam Lee".into());
        for request in [
            "/recall @sam lee: pilot budget",
            "/查发言 ＠Sam Lee：试点预算",
            "/recall @Sam Lee",
        ] {
            let (_, hit) = answer(&guard, request, topic(request).unwrap(), true).unwrap();
            assert!(hit.quotes_transcript && hit.content.contains("00:00:45 · Sam Lee"));
            assert!(hit.content.contains("provisional") && !hit.content.contains("training"));
        }
        for filter in ["@Sam", "@system_audio: pilot", "@: pilot"] {
            assert!(
                spoken(guard.current_session.as_ref().unwrap(), filter, false)
                    .0
                    .is_empty()
            );
        }
        let session = guard.current_session.as_mut().unwrap();
        session.answers.push(*record);
        let dir = std::env::temp_dir().join(format!("og-recall-{}", Uuid::new_v4()));
        fs::create_dir(&dir).unwrap();
        for (save_transcripts, save_answers) in [(true, true), (false, true), (true, false)] {
            let settings = Settings {
                save_transcripts,
                save_answers,
                export_json: true,
                export_markdown: true,
                ..Settings::default()
            };
            let (out, _) =
                archive::persist_session_in_dir(&dir, session, &settings, &HashMap::new());
            assert_eq!(out.status, crate::state::ArchiveStatus::Saved);
            let SavedDetail::Json(saved) =
                archive::read_session_in_dir(&dir, &session.session_id).unwrap()
            else {
                panic!()
            };
            assert_eq!(
                saved.answers.len(),
                usize::from(save_transcripts && save_answers)
            );
            if let Some(first) = saved.answers.first() {
                assert!(first.quotes_transcript);
            }
            for file in fs::read_dir(&dir).unwrap() {
                let contents = fs::read_to_string(file.unwrap().path()).unwrap();
                assert_eq!(
                    contents.contains("/recall"),
                    save_transcripts && save_answers
                );
                assert_eq!(contents.contains("provisional"), save_transcripts);
            }
        }
        fs::remove_dir_all(&dir).unwrap();
    }

    #[tokio::test]
    async fn local_lookup_precedes_cloud_routing_and_ignores_the_call_and_excluded_files() {
        let state = AppState::new(Settings {
            model_mode: ModelMode::Cloud,
            language: Language::En,
            ..Settings::default()
        });
        let mut guard = state.inner.lock().await;
        let mut session = SessionRecord::new(ModelMode::Cloud);
        session.segments.push(TranscriptSegment {
            timestamp: Utc::now(),
            channel: "system_audio".into(),
            text: "Pilot budget from live speech".into(),
            segment_id: "a".into(),
        });
        guard.current_session = Some(session);
        guard.session_phase = SessionPhase::Paused;
        let pack = |title: &str, kind: &str, content: &str| ContextPack {
            id: title.into(),
            title: title.into(),
            source_kind: kind.into(),
            source_label: "Test".into(),
            content: content.into(),
            redacted_count: 0,
            estimated_tokens: 30,
            over_budget: false,
            updated_at: "v1".into(),
        };
        let packs = [
            pack("Excluded", "text", "Pilot budget from a different project"),
            pack(
                "Proposal",
                "text",
                "Monday travel\nPilot budget: $30k\nTrial cost estimate: $23k\nBudget only",
            ),
            pack("Brief", "series", "## Decisions\n- 试点预算为三万元 [M2]"),
        ];
        let selected = packs[1..]
            .iter()
            .map(|p| Attachment {
                id: p.id.clone(),
                updated_at: p.updated_at.clone(),
            })
            .collect();
        guard.mounted_context = assemble(selected, &packs, false, None).unwrap();
        let scope = QuestionScope::current(&guard);
        for (request, include, top) in [
            ("/find pilot budget", true, "Proposal · L2"),
            ("/查资料 试点预算", false, "Brief · L2"),
        ] {
            scope.validate(&guard).unwrap();
            let ReserveResult::Local(id, record) = try_reserve_request_locked(
                &mut guard,
                request,
                include,
                None,
                None,
                Instant::now(),
            ) else {
                panic!("lookup should finish locally")
            };
            assert_eq!(id, guard.current_session.as_ref().unwrap().session_id);
            assert_eq!(record.model, "Local search");
            assert!(
                record
                    .content
                    .split("\n\n")
                    .nth(1)
                    .unwrap()
                    .starts_with(top)
            );
            assert_eq!(record.content.matches(" · L").count(), 3);
            assert!(record.content.contains("试点预算为三万元 [M2]"));
            assert!(record.content.contains("Pilot budget: $30k"));
            assert!(
                !record.content.contains("live speech")
                    && !record.content.contains("different project")
            );
            guard.active_request_id = None;
            guard.ai_status = AiRequestStatus::Completed;
        }
        guard.session_phase = SessionPhase::Active;
        let (_, no_match) =
            answer(&guard, "/find volcano", Query::Materials("volcano"), false).unwrap();
        assert!(no_match.content.starts_with("No matching excerpts"));
        let long = format!("{}Final contract value: $30k", "Background. ".repeat(28));
        guard.mounted_context.as_mut().unwrap().parts[0].content = long;
        let (_, contract) = answer(
            &guard,
            "/find contract",
            Query::Materials("contract"),
            false,
        )
        .unwrap();
        assert!(contract.content.contains("Proposal · L1"));
        assert!(contract.content.contains("Final contract value: $30k"));
        guard.mounted_context = None;
        assert!(scope.validate(&guard).is_err());
        for request in ["/find", "/FIND budget", "／查资料：预算"] {
            assert!(matches!(
                try_reserve_request_locked(&mut guard, request, false, None, None, Instant::now()),
                ReserveResult::ManualError(_)
            ));
        }
        assert_eq!(topic("How do we find the budget?"), None);
    }
}
