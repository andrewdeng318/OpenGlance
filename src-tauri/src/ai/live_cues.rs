//! Short local excerpts for the overlay. No archive, inference or outbound requests.
use super::QuestionScope;
use crate::state::{RuntimeInner, SessionPhase};
use chrono::{DateTime, Duration, Utc};

#[derive(serde::Serialize)]
pub(crate) struct Cue {
    project: bool,
    reference: String,
    quote: String,
}

fn clip(text: &str) -> String {
    let clean = crate::context::redact_secrets(text.trim()).0;
    match clean.char_indices().nth(220) {
        Some((end, _)) => format!("{}…", &clean[..end]),
        None => clean,
    }
}

fn action(text: &str) -> bool {
    let text = text.to_lowercase();
    [
        "todo",
        "to do",
        "[ ]",
        "action item",
        "will ",
        "need to ",
        "not done",
        "not completed",
        "follow up",
        "next step",
        "待办",
        "需要",
        "下一步",
        "负责",
        "跟进",
        "待确认",
        "计划",
        "安排",
        "还没",
    ]
    .iter()
    .any(|term| text.contains(term))
}

fn closed(text: &str) -> bool {
    let text = text.to_lowercase();
    if ["[x]", "已完成", "已取消", "不再需要"]
        .iter()
        .any(|term| text.contains(term))
    {
        return true;
    }
    // Treat explicit status phrases as closed, not future goals like "get it done".
    let mut previous = "";
    for word in text
        .split(|ch: char| !ch.is_alphabetic())
        .filter(|w| !w.is_empty())
    {
        if matches!(word, "completed" | "cancelled" | "canceled")
            && !matches!(previous, "not" | "never" | "be" | "t")
            || word == "done"
                && matches!(
                    previous,
                    "" | "is" | "was" | "are" | "were" | "already" | "status"
                )
        {
            return true;
        }
        previous = word;
    }
    false
}

fn project_rows(out: &mut Vec<Cue>, title: &str, body: &str, series: bool, tasks: bool) {
    let mut open = false;
    for line in body.lines().map(str::trim) {
        if line.starts_with('#') {
            open = matches!(line, "## Open work and questions" | "## 待办与待确认问题");
            continue;
        }
        if line.is_empty() || (!series && closed(line)) || (series && !line.starts_with("- ")) {
            continue;
        }
        if tasks && !(if series { open } else { action(line) }) {
            continue;
        }
        out.push(Cue {
            project: true,
            reference: clip(title),
            quote: clip(line),
        });
        if out.len() == 3 || !tasks {
            break;
        }
    }
}

pub(crate) fn cues(
    guard: &RuntimeInner,
    scope: &QuestionScope,
    include_transcript: bool,
    tasks: bool,
    now: DateTime<Utc>,
) -> Result<Vec<Cue>, String> {
    scope.validate(guard)?;
    let session = guard
        .current_session
        .as_ref()
        .filter(|_| {
            matches!(
                guard.session_phase,
                SessionPhase::Active | SessionPhase::Paused
            )
        })
        .ok_or("inactive")?;
    let mut out = Vec::new();
    if include_transcript {
        let start = (now - Duration::minutes(5)).max(session.started_at);
        let mut recent: Vec<_> = session
            .segments
            .iter()
            .filter(|s| (start..=now).contains(&s.timestamp) && !s.text.trim().is_empty())
            .collect();
        recent.sort_by_key(|s| std::cmp::Reverse(s.timestamp));
        for row in recent {
            if tasks && (!action(&row.text) || closed(&row.text)) {
                continue;
            }
            let elapsed = (row.timestamp - session.started_at).num_seconds();
            out.push(Cue {
                project: false,
                reference: format!("{:02}:{:02}", elapsed / 60, elapsed % 60),
                quote: clip(&row.text),
            });
            if out.len() == 3 || !tasks {
                break;
            }
        }
    }
    if let Some(mount) = &guard.mounted_context {
        let mut project = Vec::new();
        if mount.parts.is_empty() {
            project_rows(&mut project, &mount.title, &mount.content, false, tasks);
        }
        for pack in &mount.parts {
            project_rows(
                &mut project,
                &pack.title,
                &pack.content,
                pack.source_kind == "series",
                tasks,
            );
            if project.len() == 3 || (!tasks && !project.is_empty()) {
                break;
            }
        }
        out.extend(project);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{
        AppState, ModelMode, MountedContext, SessionRecord, Settings, TranscriptSegment,
    };

    #[tokio::test]
    async fn uses_only_checked_live_speech_and_current_materials() {
        let state = AppState::new(Settings::default());
        let mut guard = state.inner.lock().await;
        let mut session = SessionRecord::new(ModelMode::Local);
        let now = session.started_at + Duration::minutes(10);
        for (age, text) in [
            (301, "Need to exclude"),
            (12, "We need to get the demo done by Friday"),
            (6, "The action item is done"),
            (5, "We completed the action item"),
            (3, "待办已完成"),
        ] {
            session.segments.push(TranscriptSegment {
                timestamp: now - Duration::seconds(age),
                channel: "microphone".into(),
                text: text.into(),
                segment_id: age.to_string(),
            });
        }
        guard.session_phase = SessionPhase::Paused;
        guard.current_session = Some(session);
        guard.mounted_context = Some(MountedContext {
            parts: vec![],
            source_ids: vec![],
            in_flight: Default::default(),
            pack_id: "p".into(),
            pack_updated_at: "r3".into(),
            title: "Plan r3".into(),
            source_label: "text".into(),
            content: "- [ ] Review changes\n- [x] Follow up".into(),
            estimated_tokens: 9,
            redacted_count: 0,
            allow_auto_answer: false,
            cloud_consent_destination: None,
        });
        let scope = QuestionScope::current(&guard);
        let both = cues(&guard, &scope, true, true, now).unwrap();
        assert_eq!(both.len(), 2);
        assert_eq!(both[0].reference, "09:48");
        assert_eq!(both[1].reference, "Plan r3");
        let project = cues(&guard, &scope, false, false, now).unwrap();
        assert_eq!(project.len(), 1);
        assert!(project[0].project);
        guard.mounted_context = None;
        assert!(cues(&guard, &scope, true, true, now).is_err());
        let current = QuestionScope::current(&guard);
        assert!(cues(&guard, &current, false, true, now).unwrap().is_empty());
        guard.session_phase = SessionPhase::Ended;
        assert!(cues(&guard, &current, true, false, now).is_err());
    }

    #[test]
    fn project_tasks_exclude_decisions_and_keep_approved_source_markers() {
        let mut out = Vec::new();
        project_rows(
            &mut out,
            "Pilot",
            "## Current decisions\n- Need to exclude [M1]\n## Open work and questions\n- Demo not done [M2]",
            true,
            true,
        );
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].quote, "- Demo not done [M2]");
    }
}
