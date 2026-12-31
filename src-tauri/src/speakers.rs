//! Meeting-scoped speaker suggestions and confirmed labels. Never retain voice state after a meeting.
use crate::state::{AppState, ModelMode, SessionPhase, SessionRecord, TranscriptSegment};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{collections::{HashMap, HashSet}, sync::Arc};
use tauri::{AppHandle, State, WebviewWindow};
use uuid::Uuid;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FrameMatch {
    Speaker(u8),
    Overlap,
    Unknown,
}

#[derive(Clone, Debug, Default)]
pub struct Live {
    pub enabled: bool,
    pub epoch: u32,
    pub hints: HashMap<String, u8>,
    pub overlaps: HashSet<String>,
    pub manual: HashSet<String>,
    pub slots: HashMap<(u8, u8), u8>,
    pub worker: Option<Arc<crate::platform::speakers::Worker>>,
}

impl Live {
    pub fn clear_runtime(&mut self) {
        self.hints.clear();
        self.overlaps.clear();
        self.manual.clear();
        self.slots.clear();
        self.worker = None;
    }

    /// Maps a channel-local helper slot (1..=4) to a meeting number that is not already used.
    pub fn resolve_slot(&mut self, source: u8, slot: u8, used: &HashSet<u8>) -> Option<u8> {
        if !(1..=4).contains(&slot) || source > 1 {
            return None;
        }
        if let Some(&id) = self.slots.get(&(source, slot)) {
            return Some(id);
        }
        if self.slots.len() >= 16 {
            return None;
        }
        let next = (1..=16).find(|n| !self.slots.values().any(|v| v == n) && !used.contains(n))?;
        self.slots.insert((source, slot), next);
        Some(next)
    }
}

fn used_numbers(record: &SessionRecord) -> HashSet<u8> {
    let mut used: HashSet<u8> = record.live_speakers.hints.values().copied().collect();
    for name in record.speaker_names.values() {
        if let Some(n) = name.strip_prefix("Speaker ").and_then(|raw| raw.parse::<u8>().ok()) {
            if (1..=16).contains(&n) {
                used.insert(n);
            }
        }
    }
    used
}

pub struct Turn {
    pub text: String,
    pub offset: i64,
    pub end_offset: Option<i64>,
    pub hint: Option<u8>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "op", rename_all = "camelCase")]
pub enum SpeakerEdit {
    Confirm {
        #[serde(rename = "segmentId")]
        segment_id: String,
    },
    SetLabel {
        #[serde(rename = "segmentId")]
        segment_id: String,
        name: Option<String>,
    },
    RenameGroup {
        from: String,
        to: String,
    },
    Split {
        #[serde(rename = "segmentId")]
        segment_id: String,
        #[serde(rename = "splitAt")]
        split_at: usize,
    },
    MergePrevious {
        #[serde(rename = "segmentId")]
        segment_id: String,
    },
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SpeakerEditResult {
    pub changed: usize,
    pub segment_id: Option<String>,
    pub record: Option<SessionRecord>,
    pub markdown_error: Option<String>,
}

pub fn source_slot(channel: &str) -> Option<u8> {
    match channel {
        "microphone" => Some(0),
        "system_audio" => Some(1),
        _ => None,
    }
}

/// Summarizes 80 ms diarizer frames across [start_ms, end_ms] without forcing ambiguous matches.
pub fn classify_frames(frames: &[u8], start_ms: i64, end_ms: i64) -> FrameMatch {
    if frames.is_empty() {
        return FrameMatch::Unknown;
    }
    let raw_from = (start_ms.max(0) as usize) / 80;
    let from = raw_from.min(frames.len().saturating_sub(1));
    let raw_to = (end_ms.max(start_ms + 80) as usize).div_ceil(80);
    let to = raw_to.max(from + 1).min(frames.len());
    let mut counts = [0usize; 6];
    for &frame in &frames[from..to] {
        if (frame as usize) < counts.len() {
            counts[frame as usize] += 1;
        }
    }
    let active: usize = counts[1..=5].iter().sum();
    if active == 0 {
        return FrameMatch::Unknown;
    }
    if counts[5] >= 2 || counts[5] * 5 >= active {
        return FrameMatch::Overlap;
    }
    let (slot, best) = (1..=4)
        .map(|s| (s as u8, counts[s]))
        .max_by_key(|&(_, count)| count)
        .unwrap_or((0, 0));
    let second = (1..=4)
        .filter(|s| *s != slot)
        .map(|s| counts[s as usize])
        .max()
        .unwrap_or(0);
    // One STT block has no word times. A second voice of 240 ms or more stays unlabeled.
    if second >= 3 || best * 4 < active * 3 {
        FrameMatch::Unknown
    } else {
        FrameMatch::Speaker(slot)
    }
}

pub fn apply_frame_match(
    record: &mut SessionRecord,
    seg_id: &str,
    source: u8,
    start_ms: i64,
    end_ms: i64,
    frames: &[u8],
) -> (Option<u8>, bool) {
    if record.speaker_names.contains_key(seg_id) || record.live_speakers.manual.contains(seg_id) {
        return (None, false);
    }
    match classify_frames(frames, start_ms, end_ms) {
        FrameMatch::Speaker(slot) => {
            let mut used = used_numbers(record);
            used.remove(&record.live_speakers.hints.get(seg_id).copied().unwrap_or(0));
            let hint = record.live_speakers.resolve_slot(source, slot, &used);
            record.live_speakers.overlaps.remove(seg_id);
            if let Some(num) = hint {
                record.live_speakers.hints.insert(seg_id.to_owned(), num);
            }
            (hint, false)
        }
        FrameMatch::Overlap => {
            record.live_speakers.hints.remove(seg_id);
            record.live_speakers.overlaps.insert(seg_id.to_owned());
            (None, true)
        }
        FrameMatch::Unknown => {
            record.live_speakers.hints.remove(seg_id);
            record.live_speakers.overlaps.remove(seg_id);
            (None, false)
        }
    }
}

fn normalize_name(name: &str) -> Result<String, String> {
    let trimmed = name.trim();
    if trimmed.is_empty()
        || trimmed.chars().count() > 64
        || trimmed.chars().any(|c| c.is_control())
    {
        return Err("invalid".into());
    }
    Ok(trimmed.to_owned())
}

fn join_text(left: &str, right: &str) -> String {
    let l = left.trim_end();
    let r = right.trim_start();
    if l.is_empty() {
        return r.to_owned();
    }
    if r.is_empty() {
        return l.to_owned();
    }
    let needs_space = l.chars().last().is_some_and(|c| c.is_ascii())
        && r.chars().next().is_some_and(|c| c.is_ascii_alphanumeric());
    if needs_space {
        format!("{l} {r}")
    } else {
        format!("{l}{r}")
    }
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
            end_offset: Some(duration_ms.max(0)),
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
            end_offset: Some(stop),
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
    record.live_speakers.overlaps.remove(&id);
    record.live_speakers.manual.insert(id);
    Ok(())
}

pub fn confirm_turn(record: &mut SessionRecord, id: &str) -> Result<usize, String> {
    if !record.segments.iter().any(|s| s.segment_id == id) {
        return Err("stale".into());
    }
    if record.live_speakers.overlaps.contains(id) {
        return Err("overlap".into());
    }
    let num = record.live_speakers.hints.remove(id).ok_or("stale")?;
    record.speaker_names.insert(id.to_owned(), format!("Speaker {num}"));
    Ok(1)
}

pub fn set_label(record: &mut SessionRecord, id: &str, name: Option<&str>) -> Result<usize, String> {
    if !record.segments.iter().any(|s| s.segment_id == id) {
        return Err("stale".into());
    }
    match name.map(str::trim).filter(|s| !s.is_empty()) {
        Some(raw) => {
            if record.live_speakers.overlaps.contains(id) {
                return Err("overlap".into());
            }
            let valid = normalize_name(raw)?;
            record.speaker_names.insert(id.to_owned(), valid);
        }
        None => {
            record.speaker_names.remove(id);
        }
    }
    record.live_speakers.hints.remove(id);
    record.live_speakers.overlaps.remove(id);
    record.live_speakers.manual.insert(id.to_owned());
    Ok(1)
}

/// Renames every confirmed turn with `from` to `to` (merging groups when `to` already exists).
pub fn rename_group(record: &mut SessionRecord, from: &str, to: &str) -> Result<usize, String> {
    let old_name = normalize_name(from)?;
    let new_name = normalize_name(to)?;
    let ids: Vec<String> = record
        .speaker_names
        .iter()
        .filter(|(_, value)| value.as_str() == old_name)
        .map(|(id, _)| id.clone())
        .collect();
    if ids.is_empty() {
        return Err("stale".into());
    }
    for id in &ids {
        record.speaker_names.insert(id.clone(), new_name.clone());
        record.live_speakers.hints.remove(id);
        record.live_speakers.overlaps.remove(id);
    }
    Ok(ids.len())
}

pub fn split_turn(record: &mut SessionRecord, id: &str, split_at: usize) -> Result<String, String> {
    let idx = record
        .segments
        .iter()
        .position(|s| s.segment_id == id)
        .ok_or("stale")?;
    if record.live_speakers.overlaps.contains(id) {
        return Err("overlap".into());
    }
    let chars: Vec<char> = record.segments[idx].text.chars().collect();
    if split_at == 0 || split_at >= chars.len() {
        return Err("invalid".into());
    }
    let first: String = chars[..split_at].iter().collect::<String>().trim().to_owned();
    let second: String = chars[split_at..].iter().collect::<String>().trim().to_owned();
    if first.is_empty() || second.is_empty() {
        return Err("invalid".into());
    }
    let cur_ts = record.segments[idx].timestamp;
    let channel = record.segments[idx].channel.clone();
    let raw = record.original_speech.remove(id);
    record.segments[idx].text = first;
    record.live_speakers.hints.remove(id);
    record.live_speakers.overlaps.remove(id);
    record.live_speakers.manual.insert(id.to_owned());
    let new_id = Uuid::new_v4().to_string();
    if let Some(raw) = raw {
        let raw_chars: Vec<char> = raw.chars().collect();
        // A correction can keep the same length and still move the split point.
        if raw_chars == chars {
            let raw_first: String = raw_chars[..split_at].iter().collect::<String>().trim().to_owned();
            let raw_second: String = raw_chars[split_at..].iter().collect::<String>().trim().to_owned();
            if !raw_first.is_empty() && !raw_second.is_empty() {
                record.original_speech.insert(id.to_owned(), raw_first);
                record.original_speech.insert(new_id.clone(), raw_second);
            }
        }
    }
    record.live_speakers.manual.insert(new_id.clone());
    record.segments.insert(
        idx + 1,
        TranscriptSegment {
            segment_id: new_id.clone(),
            channel,
            timestamp: cur_ts,
            text: second,
        },
    );
    Ok(new_id)
}

pub fn merge_previous(record: &mut SessionRecord, id: &str) -> Result<String, String> {
    let idx = record
        .segments
        .iter()
        .position(|s| s.segment_id == id)
        .ok_or("stale")?;
    if idx == 0 {
        return Err("invalid".into());
    }
    let prev_id = record.segments[idx - 1].segment_id.clone();
    if record.segments[idx - 1].channel != record.segments[idx].channel {
        return Err("channel".into());
    }
    if record.live_speakers.overlaps.contains(id)
        || record.live_speakers.overlaps.contains(&prev_id)
    {
        return Err("overlap".into());
    }
    let removed = record.segments.remove(idx);
    let merged = join_text(&record.segments[idx - 1].text, &removed.text);
    record.segments[idx - 1].text = merged;
    let prev_raw = record.original_speech.remove(&prev_id);
    let next_raw = record.original_speech.remove(&removed.segment_id);
    // A missing side would copy the vocabulary-corrected text into the original.
    if let (Some(left), Some(right)) = (prev_raw, next_raw) {
        record.original_speech.insert(prev_id.clone(), join_text(&left, &right));
    }
    crate::annotations::move_turn(&mut record.annotations, &removed.segment_id, &prev_id);
    record.speaker_names.remove(&removed.segment_id);
    record.live_speakers.hints.remove(&removed.segment_id);
    record.live_speakers.overlaps.remove(&removed.segment_id);
    record.live_speakers.manual.remove(&removed.segment_id);
    record.live_speakers.hints.remove(&prev_id);
    record.live_speakers.manual.insert(prev_id.clone());
    Ok(prev_id)
}

fn apply_edit(record: &mut SessionRecord, action: SpeakerEdit, saved: bool) -> Result<SpeakerEditResult, String> {
    match action {
        SpeakerEdit::Confirm { segment_id } => {
            let changed = confirm_turn(record, &segment_id)?;
            Ok(SpeakerEditResult { changed, segment_id: Some(segment_id), record: None, markdown_error: None })
        }
        SpeakerEdit::SetLabel { segment_id, name } => {
            let changed = set_label(record, &segment_id, name.as_deref())?;
            Ok(SpeakerEditResult { changed, segment_id: Some(segment_id), record: None, markdown_error: None })
        }
        SpeakerEdit::RenameGroup { from, to } => {
            let changed = rename_group(record, &from, &to)?;
            Ok(SpeakerEditResult { changed, segment_id: None, record: None, markdown_error: None })
        }
        SpeakerEdit::Split { segment_id, split_at } => {
            let new_id = split_turn(record, &segment_id, split_at)?;
            Ok(SpeakerEditResult { changed: 2, segment_id: Some(new_id), record: None, markdown_error: None })
        }
        SpeakerEdit::MergePrevious { segment_id } => {
            let kept_id = merge_previous(record, &segment_id)?;
            if saved {
                // Commit redirects with the transcript. Keep chains one hop long.
                for target in record.merged_turns.values_mut() {
                    if target == &segment_id {
                        target.clone_from(&kept_id);
                    }
                }
                record.merged_turns.insert(segment_id, kept_id.clone());
            }
            Ok(SpeakerEditResult { changed: 1, segment_id: Some(kept_id), record: None, markdown_error: None })
        }
    }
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
    let mut spawn_epoch = None;
    {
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
                if on && !crate::platform::speakers::available() {
                    return Err("unavailable".into());
                }
                let live = &mut rec.live_speakers;
                live.enabled = on;
                live.epoch = live.epoch.wrapping_add(1);
                if !on {
                    live.clear_runtime();
                } else if live.worker.as_ref().is_none_or(|w| !w.running()) {
                    live.slots.clear();
                    spawn_epoch = Some(live.epoch);
                }
            }
            (None, Some(id)) => label(rec, id, number)?,
            _ => return Err("invalid".into()),
        }
    }
    if let Some(epoch) = spawn_epoch {
        let worker = crate::platform::speakers::Worker::open();
        let mut failed = false;
        {
            let mut guard = state.inner.lock().await;
            if matches!(guard.session_phase, SessionPhase::Active | SessionPhase::Paused)
                && let Some(rec) = guard.current_session.as_mut().filter(|s| s.session_id == session_id)
                && rec.live_speakers.enabled
                && rec.live_speakers.epoch == epoch
            {
                if let Some(worker) = worker {
                    rec.live_speakers.worker = Some(worker);
                } else {
                    rec.live_speakers.enabled = false;
                    rec.live_speakers.clear_runtime();
                    failed = true;
                }
            }
        }
        if failed {
            crate::broadcast_snapshot(&app, state.inner());
            return Err("unavailable".into());
        }
    }
    crate::broadcast_snapshot(&app, state.inner());
    Ok(())
}

#[tauri::command]
pub async fn edit_speaker(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, Arc<AppState>>,
    session_id: String,
    saved: bool,
    action: SpeakerEdit,
) -> Result<SpeakerEditResult, String> {
    if !saved {
        crate::require_overlay_window(&window)?;
    }
    let _lock = state.archive_lock.lock().await;
    if saved {
        {
            let guard = state.inner.lock().await;
            if guard.current_session.as_ref().is_some_and(|s| s.session_id == session_id) {
                return Err("active".into());
            }
        }
        let dir = crate::archive::sessions_dir(&app)?;
        let mut result = SpeakerEditResult { changed: 0, segment_id: None, record: None, markdown_error: None };
        let (record, markdown_error) = crate::archive::update_saved_session_in_dir(&dir, &session_id, |rec| {
            result = apply_edit(rec, action, true)?;
            Ok(())
        })?;
        result.record = Some(record);
        result.markdown_error = markdown_error;
        return Ok(result);
    }
    let mut guard = state.inner.lock().await;
    if !matches!(guard.session_phase, SessionPhase::Active | SessionPhase::Paused) {
        return Err("stale".into());
    }
    let rec = guard
        .current_session
        .as_mut()
        .filter(|s| s.session_id == session_id)
        .ok_or("stale")?;
    let result = apply_edit(rec, action, false)?;
    drop(guard);
    crate::broadcast_snapshot(&app, state.inner());
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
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

    #[test]
    fn frame_classification_keeps_continuity_and_withholds_overlap() {
        let a = vec![1u8; 40];
        let b = vec![2u8; 40];
        let overlap = [vec![1u8; 8], vec![5u8; 32]].concat();
        let mixed = [vec![1u8; 20], vec![2u8; 20]].concat();
        assert_eq!(classify_frames(&a, 0, 3200), FrameMatch::Speaker(1));
        assert_eq!(classify_frames(&b, 0, 3200), FrameMatch::Speaker(2));
        assert_eq!(classify_frames(&overlap, 0, 3200), FrameMatch::Overlap);
        assert_eq!(classify_frames(&mixed, 0, 3200), FrameMatch::Unknown);
        let mut rec = SessionRecord::new(ModelMode::Local);
        assert_eq!(apply_frame_match(&mut rec, "t1", 0, 0, 3200, &a), (Some(1), false));
        assert_eq!(apply_frame_match(&mut rec, "t2", 0, 0, 3200, &b), (Some(2), false));
        // Same helper slot on system_audio must get its own meeting-scoped number.
        assert_eq!(apply_frame_match(&mut rec, "t3", 1, 0, 3200, &a), (Some(3), false));
        assert_eq!(apply_frame_match(&mut rec, "t4", 0, 0, 3200, &a), (Some(1), false));
        assert_eq!(apply_frame_match(&mut rec, "t5", 0, 0, 3200, &overlap), (None, true));
        assert!(rec.live_speakers.overlaps.contains("t5"));
        let json = serde_json::to_string(&rec).unwrap();
        assert!(!json.contains("overlaps") && !json.contains("slots") && !json.contains("worker"));
    }

    #[test]
    fn saved_merges_redirect_private_links_without_exporting_notes() {
        let mut rec = SessionRecord::new(ModelMode::Local);
        for id in ["first", "second", "third", "fourth"] {
            rec.segments.push(TranscriptSegment {
                segment_id: id.into(), text: "Same words".into(),
                channel: "microphone".into(), timestamp: rec.started_at,
            });
        }
        assert!(serde_json::to_value(&rec).unwrap().get("mergedTurns").is_none());
        for id in ["fourth", "third"] {
            apply_edit(&mut rec, SpeakerEdit::MergePrevious { segment_id: id.into() }, true).unwrap();
        }
        rec.annotations.push(serde_json::from_value(json!({
            "id": Uuid::new_v4(), "at": rec.started_at, "segmentId": "fourth",
            "text": "Personal note", "star": true, "included": false
        })).unwrap());
        let raw = serde_json::to_string(&rec).unwrap();
        assert!(!raw.contains("Personal note"));
        let reopened: SessionRecord = serde_json::from_str(&raw).unwrap();
        for (id, expected) in [("fourth", "second"), ("third", "second"), ("first", "first"), ("missing", "missing")] {
            let mut target = id.to_owned();
            reopened.resolve_turn(&mut target);
            assert_eq!(target, expected);
        }
        assert_eq!(reopened.segments.len(), 2);
    }

    #[test]
    fn confirm_rename_merge_and_split_preserve_scope_and_channels() {
        let mut rec = SessionRecord::new(ModelMode::Local);
        rec.segments.push(TranscriptSegment {
            segment_id: "s1".into(),
            channel: "microphone".into(),
            timestamp: rec.started_at,
            text: "第一句内容。第二句内容".into(),
        });
        rec.segments.push(TranscriptSegment {
            segment_id: "s2".into(),
            channel: "microphone".into(),
            timestamp: rec.started_at + chrono::Duration::seconds(4),
            text: "补充说明".into(),
        });
        rec.segments.push(TranscriptSegment {
            segment_id: "s3".into(),
            channel: "system_audio".into(),
            timestamp: rec.started_at + chrono::Duration::seconds(6),
            text: "远端发言".into(),
        });
        rec.live_speakers.hints.insert("s1".into(), 1);
        rec.live_speakers.overlaps.insert("s2".into());
        assert!(confirm_turn(&mut rec, "s2").is_err());
        assert!(merge_previous(&mut rec, "s2").is_err());
        assert!(merge_previous(&mut rec, "s3").is_err());
        assert_eq!(confirm_turn(&mut rec, "s1").unwrap(), 1);
        assert_eq!(rec.speaker_names["s1"], "Speaker 1");
        rec.live_speakers.overlaps.remove("s2");
        assert_eq!(set_label(&mut rec, "s2", Some("Speaker 2")).unwrap(), 1);
        // Split preserves first segment_id and creates a new unlabeled second turn.
        let new_id = split_turn(&mut rec, "s1", 6).unwrap();
        assert_eq!(rec.segments[0].segment_id, "s1");
        assert_eq!(rec.segments[0].text, "第一句内容。");
        assert_eq!(rec.segments[1].segment_id, new_id);
        assert_eq!(rec.segments[1].text, "第二句内容");
        assert!(!rec.speaker_names.contains_key(&new_id));
        // Rename + merge duplicate groups returns exact changed count.
        set_label(&mut rec, &new_id, Some("Alice")).unwrap();
        assert_eq!(rename_group(&mut rec, "Speaker 1", "Alice").unwrap(), 1);
        assert_eq!(rename_group(&mut rec, "Alice", "林哲").unwrap(), 2);
        assert_eq!(rec.speaker_names["s1"], "林哲");
        assert_eq!(rec.speaker_names[&new_id], "林哲");
        // Merge adjacent same-channel turn into s1 keeps s1.
        let kept = merge_previous(&mut rec, &new_id).unwrap();
        assert_eq!(kept, "s1");
        assert_eq!(rec.segments[0].text, "第一句内容。第二句内容");
        assert!(!rec.speaker_names.contains_key(&new_id));
    }

    #[test]
    fn manual_clear_and_split_merge_guard_late_frames_and_raw_speech() {
        let mut rec = SessionRecord::new(ModelMode::Local);
        rec.segments.push(TranscriptSegment {
            segment_id: "s1".into(),
            channel: "microphone".into(),
            timestamp: rec.started_at,
            text: "OpenGlance rocks. Next line.".into(),
        });
        rec.original_speech.insert("s1".into(), "Open Glans rocks. Next line.".into());
        set_label(&mut rec, "s1", None).unwrap();
        let frames = vec![1u8; 40];
        assert_eq!(apply_frame_match(&mut rec, "s1", 0, 0, 3200, &frames), (None, false));
        assert!(rec.live_speakers.hints.is_empty());

        let ts = rec.segments[0].timestamp;
        let new_id = split_turn(&mut rec, "s1", 17).unwrap();
        assert_eq!(rec.segments[1].timestamp, ts);
        assert!(!rec.original_speech.contains_key("s1"));
        assert_eq!(apply_frame_match(&mut rec, &new_id, 0, 0, 3200, &frames), (None, false));

        rec.original_speech.insert(new_id.clone(), "Nex line.".into());
        merge_previous(&mut rec, &new_id).unwrap();
        assert!(rec.original_speech.is_empty());

        rec.original_speech.insert("s1".into(), "Open Glans rocks.".into());
        rec.segments.push(TranscriptSegment {
            segment_id: "s2".into(),
            channel: "microphone".into(),
            timestamp: ts,
            text: "Next line.".into(),
        });
        rec.original_speech.insert("s2".into(), "Nex line.".into());
        merge_previous(&mut rec, "s2").unwrap();
        assert_eq!(rec.original_speech["s1"], "Open Glans rocks. Nex line.");
    }

    #[test]
    fn mixed_clip_and_restart_do_not_reuse_or_force_a_label() {
        let mostly = [vec![1u8; 37], vec![2u8; 3]].concat();
        let stray = [vec![1u8; 40], vec![2u8; 2]].concat();
        assert_eq!(classify_frames(&mostly, 0, 3200), FrameMatch::Unknown);
        assert_eq!(classify_frames(&stray, 0, 3200), FrameMatch::Speaker(1));
        let mut rec = SessionRecord::new(ModelMode::Local);
        rec.speaker_names.insert("kept".into(), "Speaker 1".into());
        rec.live_speakers.hints.insert("old".into(), 2);
        rec.live_speakers.slots.clear();
        let frames = vec![1u8; 40];
        assert_eq!(apply_frame_match(&mut rec, "fresh", 0, 0, 3200, &frames), (Some(3), false));
    }
}
