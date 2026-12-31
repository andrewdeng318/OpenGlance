//! An explicit overlay search. Only selected text is eligible, independent of the current caption.
use super::live_cues::passages;
use super::{AiRequestStatus, AnswerRecord, SessionPhase, Utc, Uuid};
use crate::state::{Language, RuntimeInner};

pub(super) fn topic(question: &str) -> Option<&str> {
    let command = question.strip_prefix(['/', '／'])?;
    let rest = if let Some(tail) = command.strip_prefix("查资料") {
        tail
    } else if command.get(..4)?.eq_ignore_ascii_case("find") {
        let rest = &command[4..];
        if rest.starts_with(|c: char| c.is_ascii_alphanumeric()) {
            return Some("");
        }
        rest
    } else {
        return None;
    };
    Some(rest.trim_start_matches([':', '：']).trim())
}

pub(super) fn answer(
    guard: &RuntimeInner,
    question: &str,
    topic: &str,
) -> Result<(String, AnswerRecord), String> {
    let tr = |en: &str, zh: &str| {
        if guard.live().language == Language::Zh {
            zh.to_owned()
        } else {
            en.to_owned()
        }
    };
    if topic.is_empty() || topic.chars().count() > 200 {
        return Err(tr(
            "Use /find with a topic of up to 200 characters.",
            "请在 /查资料 后输入最多 200 字的主题。",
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
                "Start or pause a meeting to search its materials.",
                "请在会议进行中或暂停时查询资料。",
            )
        })?;
    let mount = guard.mounted_context.as_ref().ok_or_else(|| {
        tr(
            "Attach meeting materials to search them.",
            "请先挂载本场会议的资料。",
        )
    })?;
    let rows = passages(mount, topic);
    let content = if rows.is_empty() {
        tr(
            "No matching excerpts found in the selected materials.",
            "在所选资料中未找到匹配片段。",
        )
    } else {
        let header = tr(
            "Check these excerpts against the attached originals.",
            "请对照本场挂载的原文核实以下片段。",
        );
        format!("{header}\n\n{}", rows.join("\n\n"))
    };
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
        let (_, no_match) = answer(&guard, "/find volcano", "volcano").unwrap();
        assert!(no_match.content.starts_with("No matching excerpts"));
        let long = format!("{}Final contract value: $30k", "Background. ".repeat(28));
        guard.mounted_context.as_mut().unwrap().parts[0].content = long;
        let (_, contract) = answer(&guard, "/find contract", "contract").unwrap();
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
