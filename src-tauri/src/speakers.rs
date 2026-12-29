//! Anonymous, response-local speaker suggestions. Never retain service identities.
use crate::state::{AppState, ModelMode, SessionPhase, SessionRecord};
use serde_json::Value;
use std::{collections::HashMap, sync::Arc};
use tauri::{AppHandle, State, WebviewWindow};

#[derive(Clone, Debug, Default)]
pub struct Live {
    pub enabled: bool,
    pub epoch: u32,
    pub hints: HashMap<String, u8>,
}

pub struct Turn {
    pub text: String,
    pub offset: i64,
    pub hint: Option<u8>,
}

pub fn parse(json: &Value, separate: bool, duration_ms: i64) -> Option<Vec<Turn>> {
    let rows = json["segments"].as_array();
    let plain = || {
        let text = json["text"].as_str().map(str::to_owned).or_else(|| {
            let parts = rows?
                .iter()
                .map(|r| r["text"].as_str())
                .collect::<Option<Vec<_>>>()?;
            Some(parts.join(" "))
        })?;
        Some(vec![Turn {
            text: text.trim().into(),
            offset: 0,
            hint: None,
        }])
    };
    let Some(rows) = rows.filter(|r| separate && !r.is_empty() && r.len() <= 128) else {
        return plain();
    };
    let mut people = Vec::new();
    let mut turns: Vec<Turn> = Vec::new();
    let mut end = 0;
    for row in rows {
        let (Some(start), Some(stop), Some(text)) = (
            row["start"].as_f64(),
            row["end"].as_f64(),
            row["text"].as_str(),
        ) else {
            return plain();
        };
        let (start, stop) = (
            (start * 1000.).round() as i64,
            (stop * 1000.).round() as i64,
        );
        if start < 0
            || start >= stop
            || stop > duration_ms + 100
            || turns.last().is_some_and(|t| start < t.offset)
        {
            return plain();
        }
        if text.trim().is_empty() {
            continue;
        }
        let overlap = start < end;
        if overlap && let Some(last) = turns.last_mut() {
            last.hint = None;
        }
        let hint = row["speaker"]
            .as_str()
            .map(str::trim)
            .filter(|label| {
                !overlap
                    && label.len() <= 128
                    && !matches!(
                        label.to_ascii_lowercase().as_str(),
                        "" | "unknown"
                            | "unassigned"
                            | "overlap"
                            | "uncertain"
                            | "?"
                            | "none"
                            | "-1"
                    )
                    && !row["overlap"].as_bool().unwrap_or(false)
                    && ["speaker_confidence", "confidence"].iter().all(|key| {
                        row.get(*key)
                            .is_none_or(|v| v.as_f64().is_some_and(|c| (0.8..=1.0).contains(&c)))
                    })
            })
            .and_then(|label| {
                if let Some(i) = people.iter().position(|name| *name == label) {
                    return Some((i + 1) as u8);
                }
                if people.len() >= 16 {
                    return None;
                }
                people.push(label);
                Some(people.len() as u8)
            });
        end = end.max(stop);
        turns.push(Turn {
            text: text.trim().into(),
            offset: start,
            hint,
        });
    }
    // Keep the complete text if a provider sends a partial segment list.
    if let Some(full) = json["text"].as_str() {
        let compact = |s: &str| s.split_whitespace().collect::<String>();
        if !full.trim().is_empty()
            && compact(full) != turns.iter().map(|t| compact(&t.text)).collect::<String>()
        {
            return plain();
        }
    }
    if turns.is_empty() {
        plain()
    } else {
        Some(turns)
    }
}

fn label(record: &mut SessionRecord, id: String, number: Option<u8>) -> Result<(), String> {
    if !record.segments.iter().any(|s| s.segment_id == id) {
        return Err("stale".into());
    }
    match number {
        Some(n @ 1..=16) => {
            record
                .speaker_names
                .insert(id.clone(), format!("Speaker {n}"));
        }
        Some(_) => return Err("invalid".into()),
        None => {
            record.speaker_names.remove(&id);
        }
    }
    record.live_speakers.hints.remove(&id);
    Ok(())
}

#[tauri::command]
pub async fn live_speaker(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, Arc<AppState>>,
    session_id: String,
    enabled: Option<bool>,
    segment_id: Option<String>,
    number: Option<u8>,
) -> Result<(), String> {
    crate::require_overlay_window(&window)?;
    let _lock = state.archive_lock.lock().await;
    let mut guard = state.inner.lock().await;
    if !matches!(
        guard.session_phase,
        SessionPhase::Active | SessionPhase::Paused
    ) {
        return Err("stale".into());
    }
    let local = guard.live().model_mode != ModelMode::Cloud;
    let rec = guard
        .current_session
        .as_mut()
        .filter(|s| s.session_id == session_id)
        .ok_or("stale")?;
    match (enabled, segment_id) {
        (Some(on), None) if !on || local => {
            let live = &mut rec.live_speakers;
            live.enabled = on;
            live.epoch = live.epoch.wrapping_add(1);
            if !on {
                live.hints.clear();
            }
        }
        (None, Some(id)) => label(rec, id, number)?,
        _ => return Err("invalid".into()),
    }
    drop(guard);
    crate::broadcast_snapshot(&app, state.inner());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::TranscriptSegment;
    use serde_json::json;
    #[test]
    fn two_voices_on_one_input_stay_anonymous_until_review() {
        let json = json!({"text":"Hello 你好 Yes","segments":[
            {"start":0,"end":1,"text":"Hello","speaker":"remote-a"},
            {"start":1.1,"end":2,"text":"你好","speaker":"remote-b"},
            {"start":2,"end":3,"text":"Yes","speaker":"remote-a","confidence":0.4}
        ]});
        let turns = parse(&json, true, 3000).unwrap();
        assert_eq!(
            turns.iter().map(|t| t.hint).collect::<Vec<_>>(),
            vec![Some(1), Some(2), None]
        );
        assert_eq!(turns[1].offset, 1100);
        assert_eq!(parse(&json, false, 3000).unwrap()[0].text, "Hello 你好 Yes");
        assert_eq!(
            parse(&json!({"text":"plain"}), true, 3000).unwrap()[0].hint,
            None
        );
        let mut rec = SessionRecord::new(ModelMode::Local);
        rec.segments.push(TranscriptSegment {
            segment_id: "x".into(),
            channel: "microphone".into(),
            timestamp: rec.started_at,
            text: turns[0].text.clone(),
        });
        rec.live_speakers.hints.insert("x".into(), 1);
        assert!(!serde_json::to_string(&rec).unwrap().contains("hints"));
        label(&mut rec, "x".into(), Some(2)).unwrap();
        assert_eq!(rec.speaker_names["x"], "Speaker 2");
        assert!(rec.live_speakers.hints.is_empty());
        label(&mut rec, "x".into(), None).unwrap();
        assert!(rec.speaker_names.is_empty());
        assert!(label(&mut rec, "other".into(), Some(1)).is_err());
    }
}
