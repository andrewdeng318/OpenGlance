// Topic chapters stay local and separate from transcripts, audio, review fingerprints and exports.
use crate::{
    ai::live_cues::topic_terms,
    archive::{self, SavedDetail},
    context,
    state::{AppState, Settings, TranscriptSegment},
};
use chrono::{Days, NaiveTime, Timelike};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
    sync::Arc,
};
use tauri::{AppHandle, State, WebviewWindow};
use uuid::Uuid;

const MAX_CHAPTERS: usize = 60;
const MAX_TITLE_CHARS: usize = 120;
const MAX_SUMMARY_CHARS: usize = 400;
const GAP_SPLIT_SECS: i64 = 90;
const TARGET_BUCKETS: usize = 6;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Chapter {
    pub id: Uuid,
    pub title: String,
    pub summary: String,
    pub start_segment_id: String,
    pub end_segment_id: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum ChapterEdit {
    Generate,
    Add {
        title: String,
        summary: String,
        #[serde(rename = "startSegmentId")]
        start_segment_id: String,
        #[serde(rename = "endSegmentId")]
        end_segment_id: String,
    },
    Update {
        id: Uuid,
        title: String,
        summary: String,
        #[serde(rename = "startSegmentId")]
        start_segment_id: String,
        #[serde(rename = "endSegmentId")]
        end_segment_id: String,
    },
    Remove {
        id: Uuid,
    },
}

fn validate_text(title: &str, summary: &str) -> Result<(String, String), String> {
    let trimmed_title = title.trim();
    let trimmed_summary = summary.trim();
    if trimmed_title.is_empty()
        || trimmed_title.chars().count() > MAX_TITLE_CHARS
        || trimmed_title.contains(['\r', '\n'])
        || trimmed_summary.chars().count() > MAX_SUMMARY_CHARS
        || trimmed_summary.contains(['\r', '\n'])
    {
        return Err("invalid".into());
    }
    Ok((trimmed_title.to_string(), trimmed_summary.to_string()))
}

fn validate_bounds(
    segments: &[TranscriptSegment],
    start_id: &str,
    end_id: &str,
) -> Result<(usize, usize), String> {
    let start_idx = segments
        .iter()
        .position(|s| s.segment_id == start_id)
        .ok_or("stale")?;
    let end_idx = segments
        .iter()
        .position(|s| s.segment_id == end_id)
        .ok_or("stale")?;
    if start_idx > end_idx {
        return Err("invalid".into());
    }
    Ok((start_idx, end_idx))
}

fn compact_line(text: &str, max_chars: usize) -> String {
    let collapsed = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut chars = collapsed.chars();
    let prefix: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{}…", prefix.trim_end())
    } else {
        prefix
    }
}

fn agenda_subject(text: &str) -> Option<&str> {
    let text = text.trim();
    [
        "moving on to ",
        "let's move on to ",
        "next topic",
        "next item",
        "turning to ",
        "下一个议题",
        "下一个话题",
        "下一项",
        "接下来讨论",
        "我们再来看",
    ]
    .iter()
    .find_map(|prefix| {
        let head = text.get(..prefix.len())?;
        if !head.eq_ignore_ascii_case(prefix) {
            return None;
        }
        let subject = text[prefix.len()..].trim_start_matches([' ', ':', '：', ',', '，', '、']);
        (!subject.is_empty()).then_some(subject)
    })
}

// Require a recurring term on both sides. A single unrelated turn is not a new topic.
fn changed_subject(window: &[BTreeSet<String>]) -> bool {
    let [a, b, c, d] = window else { return false };
    b.is_disjoint(c)
        && a.intersection(b).any(|term| !d.contains(term))
        && c.intersection(d).any(|term| !a.contains(term))
}

#[derive(Default, Serialize)]
pub(crate) struct MarkdownTranscript {
    #[serde(rename = "markdownTurns", skip_serializing_if = "Vec::is_empty")]
    pub(crate) turns: Vec<TranscriptSegment>,
    #[serde(
        rename = "markdownSpeakers",
        skip_serializing_if = "BTreeMap::is_empty"
    )]
    pub(crate) speakers: BTreeMap<String, String>,
}

// Only the first section may be speech. Later sections can quote an entire transcript.
pub(crate) fn markdown_transcript(raw: &str) -> MarkdownTranscript {
    let mut lines = raw.lines().enumerate();
    let Some((_, "## Transcript")) = lines.find(|(_, line)| line.starts_with("## ")) else {
        return MarkdownTranscript::default();
    };
    let Some(summary) = archive::parse_markdown_summary(raw) else {
        return MarkdownTranscript::default();
    };
    let mut day = summary.started_at.date_naive();
    // The first spoken line can already be on the next UTC day.
    let mut previous = summary.started_at.time().with_nanosecond(0);
    let mut transcript = MarkdownTranscript::default();
    for (index, line) in lines.take_while(|(_, line)| !line.starts_with("## ")) {
        let Some((source, rest)) = line
            .strip_prefix("- **[")
            .and_then(|s| s.split_once("]** ("))
        else {
            continue;
        };
        let Some((label, text)) = rest.split_once("): ") else {
            continue;
        };
        let clock = label.split(" · ").next().unwrap_or_default();
        let Ok(time) = NaiveTime::parse_from_str(clock, "%H:%M:%S") else {
            continue;
        };
        if text.trim().is_empty() {
            continue;
        }
        if previous.is_some_and(|last| time < last) {
            let Some(next) = day.checked_add_days(Days::new(1)) else {
                break;
            };
            day = next;
        }
        previous = Some(time);
        // Bind a jump to both its original line and content. Never silently retarget an edit.
        let tag: String = Sha256::digest(line)
            .iter()
            .take(12)
            .map(|b| format!("{b:02x}"))
            .collect();
        let segment_id = format!("md:{index}:{tag}");
        if let Some((_, name)) = label.split_once(" · ") {
            transcript
                .speakers
                .insert(segment_id.clone(), name.to_owned());
        }
        transcript.turns.push(TranscriptSegment {
            segment_id,
            channel: source.to_owned(),
            text: text.to_owned(),
            timestamp: day.and_time(time).and_utc(),
        });
    }
    transcript
}

pub(crate) fn markdown_turns(raw: &str) -> Vec<TranscriptSegment> {
    markdown_transcript(raw).turns
}

fn generate_from_segments(
    segments: &[TranscriptSegment],
    stars: &BTreeSet<String>,
) -> Vec<Chapter> {
    if segments.is_empty() {
        return Vec::new();
    }
    let terms: Vec<_> = segments
        .iter()
        .map(|turn| topic_terms(&compact_line(&turn.text, 240)))
        .collect();
    let mut starts = vec![0usize];
    for idx in 1..segments.len() {
        let pause =
            (segments[idx].timestamp - segments[idx - 1].timestamp).num_seconds() >= GAP_SPLIT_SECS;
        let shift = idx >= starts.last().unwrap() + 2
            && idx + 1 < segments.len()
            && changed_subject(&terms[idx - 2..idx + 2]);
        if pause || shift || agenda_subject(&segments[idx].text).is_some() {
            starts.push(idx);
        }
    }
    if starts.len() == 1 && segments.len() >= 8 {
        let bucket_count = TARGET_BUCKETS.min((segments.len() + 3) / 4);
        let step = (segments.len() + bucket_count - 1) / bucket_count;
        starts = (0..segments.len()).step_by(step.max(1)).collect();
    }
    // Reserve the opening and exact highlighted turns first. Spread the remaining
    // automatic boundaries across the whole recording, including its final part.
    let mut selected = BTreeSet::from([0]);
    for (idx, turn) in segments.iter().enumerate() {
        if selected.len() == MAX_CHAPTERS {
            break;
        }
        if stars.contains(&turn.segment_id) {
            selected.insert(idx);
        }
    }
    starts.retain(|idx| !selected.contains(idx));
    let slots = starts.len().min(MAX_CHAPTERS - selected.len());
    for i in 0..slots {
        selected.insert(starts[i * starts.len() / slots]);
    }
    let starts: Vec<_> = selected.into_iter().collect();
    starts
        .iter()
        .enumerate()
        .map(|(i, &start_idx)| {
            let end_idx = starts
                .get(i + 1)
                .map(|&next| next.saturating_sub(1))
                .unwrap_or(segments.len() - 1)
                .max(start_idx);
            let lead_idx = if stars.contains(&segments[start_idx].segment_id) {
                start_idx
            } else {
                (start_idx..=end_idx)
                    .find(|&idx| !terms[idx].is_empty())
                    .unwrap_or(start_idx)
            };
            let lead = segments[lead_idx].text.trim();
            let subject = agenda_subject(lead).unwrap_or(lead);
            let title = if subject.is_empty() {
                format!("Chapter {}", i + 1)
            } else {
                compact_line(subject, 42)
            };
            let mut summary = compact_line(lead, 78);
            if let Some(last) = (lead_idx + 1..=end_idx)
                .rev()
                .find(|&idx| !terms[idx].is_empty() && segments[idx].text.trim() != lead)
            {
                summary.push_str(" · ");
                summary.push_str(&compact_line(&segments[last].text, 78));
            }
            Chapter {
                id: Uuid::new_v4(),
                title,
                summary,
                start_segment_id: segments[start_idx].segment_id.clone(),
                end_segment_id: segments[end_idx].segment_id.clone(),
            }
        })
        .collect()
}

fn path(dir: &Path, id: &str) -> Result<PathBuf, String> {
    let uuid = Uuid::parse_str(id).map_err(|_| "invalid")?;
    if id != uuid.to_string() {
        return Err("invalid".into());
    }
    Ok(dir.join(format!("{uuid}.chapters")))
}

pub fn save(dir: &Path, id: &str, chapters: &[Chapter]) -> Result<(), String> {
    let file = path(dir, id)?;
    if chapters.is_empty() {
        return match fs::remove_file(file) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(_) => Err("storage".into()),
        };
    }
    let data = serde_json::to_vec(&(id, chapters)).map_err(|_| "storage")?;
    context::atomic_write_private(&file, &data).map_err(|_| "storage".into())
}

// Keep chapters recoverable if deleting the underlying meeting fails.
pub fn remove_with(
    dir: &Path,
    id: &str,
    remove: impl FnOnce() -> Result<(), String>,
) -> Result<(), String> {
    let file = path(dir, id)?;
    match fs::symlink_metadata(&file) {
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return remove(),
        Ok(m) if m.is_file() => {}
        _ => return Err("storage".into()),
    }
    let staged = dir.join(format!(".{id}.{}.deleting", Uuid::new_v4()));
    fs::rename(&file, &staged).map_err(|_| "storage")?;
    if let Err(error) = remove() {
        fs::rename(staged, file).map_err(|_| "storage")?;
        return Err(error);
    }
    fs::remove_file(staged).map_err(|_| "storage".into())
}

fn read(dir: &Path, id: &str) -> Result<Vec<Chapter>, String> {
    let file = path(dir, id)?;
    match fs::symlink_metadata(&file) {
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Ok(m) if m.is_file() && m.len() <= 2_000_000 => {}
        _ => return Err("storage".into()),
    }
    let (owner, chapters): (String, Vec<Chapter>) =
        serde_json::from_slice(&fs::read(file).map_err(|_| "storage")?).map_err(|_| "storage")?;
    if owner != id {
        return Err("stale".into());
    }
    Ok(chapters)
}

fn sort_chapters(chapters: &mut [Chapter], segments: &[TranscriptSegment]) {
    chapters.sort_by_key(|chapter| {
        segments
            .iter()
            .position(|s| s.segment_id == chapter.start_segment_id)
            .unwrap_or(usize::MAX)
    });
}

fn apply_edit(
    chapters: &mut Vec<Chapter>,
    segments: &[TranscriptSegment],
    stars: &BTreeSet<String>,
    edit: ChapterEdit,
) -> Result<(), String> {
    match edit {
        ChapterEdit::Generate => {
            if segments.is_empty() {
                return Err("empty".into());
            }
            *chapters = generate_from_segments(segments, stars);
        }
        ChapterEdit::Add {
            title,
            summary,
            start_segment_id,
            end_segment_id,
        } => {
            if chapters.len() >= MAX_CHAPTERS {
                return Err("limit".into());
            }
            let (title, summary) = validate_text(&title, &summary)?;
            validate_bounds(segments, &start_segment_id, &end_segment_id)?;
            chapters.push(Chapter {
                id: Uuid::new_v4(),
                title,
                summary,
                start_segment_id,
                end_segment_id,
            });
            sort_chapters(chapters, segments);
        }
        ChapterEdit::Update {
            id,
            title,
            summary,
            start_segment_id,
            end_segment_id,
        } => {
            let (title, summary) = validate_text(&title, &summary)?;
            validate_bounds(segments, &start_segment_id, &end_segment_id)?;
            let chapter = chapters.iter_mut().find(|c| c.id == id).ok_or("stale")?;
            chapter.title = title;
            chapter.summary = summary;
            chapter.start_segment_id = start_segment_id;
            chapter.end_segment_id = end_segment_id;
            sort_chapters(chapters, segments);
        }
        ChapterEdit::Remove { id } => {
            let index = chapters.iter().position(|c| c.id == id).ok_or("stale")?;
            chapters.remove(index);
        }
    }
    Ok(())
}

fn check_retention(settings: &Settings, edit: &ChapterEdit) -> Result<(), String> {
    // Disabling retention must not prevent erasure of existing chapters.
    if matches!(edit, ChapterEdit::Remove { .. })
        || (settings.save_transcripts && settings.save_answers)
    {
        Ok(())
    } else {
        Err("disabled".into())
    }
}

fn resolve_links(record: &crate::state::SessionRecord, chapters: &mut [Chapter], stars: &mut BTreeSet<String>) {
    if record.merged_turns.is_empty() {
        return;
    }
    for chapter in chapters {
        record.resolve_turn(&mut chapter.start_segment_id);
        record.resolve_turn(&mut chapter.end_segment_id);
    }
    for mut id in std::mem::take(stars) {
        record.resolve_turn(&mut id);
        stars.insert(id);
    }
}

#[tauri::command]
pub async fn meeting_chapters(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, Arc<AppState>>,
    session_id: String,
    edit: Option<ChapterEdit>,
) -> Result<Vec<Chapter>, String> {
    crate::require_main_window(&window)?;
    let _archive = state.archive_lock.lock().await;
    if let Some(change) = &edit {
        let inner = state.inner.lock().await;
        if inner
            .current_session
            .as_ref()
            .is_some_and(|r| r.session_id == session_id)
        {
            return Err("active".into());
        }
        check_retention(&inner.settings, change)?;
    }
    let dir = archive::sessions_dir(&app)?;
    let mut chapters = read(&dir, &session_id)?;
    if edit.is_some() || !chapters.is_empty() {
        let detail = archive::read_session_in_dir(&dir, &session_id).map_err(|_| "stale")?;
        let mut stars = if matches!(edit, Some(ChapterEdit::Generate)) {
            crate::annotations::starred_turns(&dir, &session_id)?
        } else {
            BTreeSet::new()
        };
        if let SavedDetail::Json(record) = &detail {
            resolve_links(record, &mut chapters, &mut stars);
        }
        let Some(edit) = edit else {
            return Ok(chapters);
        };
        let segments = match detail {
            SavedDetail::Json(record) => record.segments,
            SavedDetail::Markdown(raw) => markdown_turns(&raw),
        };
        apply_edit(&mut chapters, &segments, &stars, edit)?;
        save(&dir, &session_id, &chapters)?;
    }
    Ok(chapters)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{ModelMode, SessionRecord};
    use chrono::{DateTime, Utc};

    fn seg(id: &str, text: &str, ts: &str) -> TranscriptSegment {
        TranscriptSegment {
            segment_id: id.into(),
            text: text.into(),
            channel: "microphone".into(),
            timestamp: DateTime::parse_from_rfc3339(ts)
                .unwrap()
                .with_timezone(&Utc),
        }
    }

    fn sample_record() -> SessionRecord {
        let mut rec = SessionRecord::new(ModelMode::Local);
        rec.segments = vec![
            seg(
                "s1",
                "Kickoff and goals for Q1 planning",
                "2026-12-30T09:00:00Z",
            ),
            seg(
                "s2",
                "Review timeline milestones and owners",
                "2026-12-30T09:00:30Z",
            ),
            seg(
                "s3",
                "Budget review for cloud inference spend",
                "2026-12-30T09:03:00Z",
            ),
            seg(
                "s4",
                "Confirm cap and monthly alert thresholds",
                "2026-12-30T09:03:45Z",
            ),
        ];
        rec
    }

    #[test]
    fn retention_blocks_derived_text_but_allows_removal() {
        let mut settings = Settings::default();
        for (transcripts, answers) in [(true, false), (false, true), (true, true)] {
            settings.save_transcripts = transcripts;
            settings.save_answers = answers;
            assert_eq!(
                check_retention(&settings, &ChapterEdit::Generate).is_ok(),
                transcripts && answers
            );
            check_retention(&settings, &ChapterEdit::Remove { id: Uuid::new_v4() }).unwrap();
        }
    }

    #[test]
    fn generates_chapters_on_time_gaps_and_preserves_order() {
        let rec = sample_record();
        let chapters = generate_from_segments(&rec.segments, &BTreeSet::new());
        assert_eq!(chapters.len(), 2);
        assert_eq!(chapters[0].start_segment_id, "s1");
        assert_eq!(chapters[0].end_segment_id, "s2");
        assert_eq!(chapters[1].start_segment_id, "s3");
        assert_eq!(chapters[1].end_segment_id, "s4");
    }

    #[test]
    fn uninterrupted_topics_have_grounded_titles_and_closing_excerpts() {
        for (lines, title) in [
            (
                [
                    "Launch schedule",
                    "Launch is Friday",
                    "Cloud budget",
                    "Budget cap approved",
                ],
                "Cloud budget",
            ),
            (
                ["发布排期", "周五发布", "云端预算", "预算上限已确认"],
                "云端预算",
            ),
            (
                [
                    "Rollout",
                    "Friday",
                    "Moving on to vendor costs",
                    "Invoice due Friday",
                ],
                "vendor costs",
            ),
            (
                ["排期", "周五", "接下来讨论：供应商费用", "发票周五到期"],
                "供应商费用",
            ),
        ] {
            let turns: Vec<_> = lines
                .iter()
                .enumerate()
                .map(|(i, line)| seg(&i.to_string(), line, "2026-12-30T09:00:00Z"))
                .collect();
            let chapters = generate_from_segments(&turns, &BTreeSet::new());
            assert_eq!(chapters.len(), 2, "{lines:?}");
            assert_eq!(chapters[0].end_segment_id, "1");
            assert_eq!(chapters[1].start_segment_id, "2");
            assert_eq!(chapters[1].title, title);
            assert!(chapters[1].summary.ends_with(lines[3]));
        }
    }

    #[test]
    fn splits_long_continuous_transcripts_into_bounded_buckets() {
        let mut rec = SessionRecord::new(ModelMode::Local);
        for i in 0..12 {
            rec.segments.push(seg(
                &format!("t{i}"),
                &format!("Topic discussion turn {i}"),
                &format!("2026-12-30T10:00:{:02}Z", i * 4),
            ));
        }
        let chapters = generate_from_segments(&rec.segments, &BTreeSet::new());
        assert!(chapters.len() >= 3 && chapters.len() <= TARGET_BUCKETS);
        assert_eq!(chapters.first().unwrap().start_segment_id, "t0");
        assert_eq!(chapters.last().unwrap().end_segment_id, "t11");
    }

    #[test]
    fn saved_chapter_and_star_follow_the_merged_turn_without_regenerating_text() {
        let mut rec = sample_record();
        let mut chapters = generate_from_segments(&rec.segments, &BTreeSet::new());
        let original = chapters[1].clone();
        let mut stars = BTreeSet::from(["s3".to_owned(), "s2".to_owned()]);
        crate::speakers::merge_previous(&mut rec, "s3").unwrap();
        rec.merged_turns.insert("s3".into(), "s2".into());
        resolve_links(&rec, &mut chapters, &mut stars);
        assert_eq!(chapters[1].start_segment_id, "s2");
        assert_eq!(chapters[1].end_segment_id, original.end_segment_id);
        assert_eq!(chapters[1].title, original.title);
        assert_eq!(chapters[1].summary, original.summary);
        assert_eq!(stars, BTreeSet::from(["s2".to_owned()]));
    }

    #[test]
    fn stars_start_chapters_even_when_turns_share_a_timestamp() {
        let mut rec = sample_record();
        rec.started_at = rec.segments[0].timestamp;
        for turn in &mut rec.segments {
            turn.timestamp = rec.started_at;
            turn.text = "Same discussion".into();
        }
        rec.segments[1].text = "Budget approved".into();
        let dir = std::env::temp_dir().join(format!("og-stars-{}", Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        for json in [true, false] {
            rec.session_id = Uuid::new_v4().to_string();
            rec.annotations = [("s2", true), ("s3", false)]
                .map(|(segment, star)| {
                    serde_json::from_value(serde_json::json!({
                        "id": Uuid::new_v4(), "at": rec.started_at, "segmentId": segment,
                        "text": "Private draft", "star": star, "included": false
                    }))
                    .unwrap()
                })
                .to_vec();
            let settings = Settings {
                export_json: json,
                export_markdown: !json,
                ..Settings::default()
            };
            archive::persist_session_in_dir(&dir, &rec, &settings, &Default::default());
            let turns = match archive::read_session_in_dir(&dir, &rec.session_id).unwrap() {
                SavedDetail::Json(record) => record.segments,
                SavedDetail::Markdown(raw) => markdown_turns(&raw),
            };
            let stars = crate::annotations::starred_turns(&dir, &rec.session_id).unwrap();
            let mut chapters = Vec::new();
            apply_edit(&mut chapters, &turns, &stars, ChapterEdit::Generate).unwrap();
            assert_eq!(chapters.len(), 2);
            assert_eq!(chapters[0].end_segment_id, turns[0].segment_id);
            assert_eq!(chapters[1].start_segment_id, turns[1].segment_id);
            assert_eq!(chapters[1].title, "Budget approved");
            assert!(
                !serde_json::to_string(&chapters)
                    .unwrap()
                    .contains("Private draft")
            );
            assert_eq!(
                generate_from_segments(&turns, &BTreeSet::from(["stale".into()])).len(),
                1
            );
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn stars_take_priority_over_automatic_cuts_at_the_limit() {
        let turns: Vec<_> = (0..100)
            .map(|i| {
                seg(
                    &i.to_string(),
                    "Next topic: testing",
                    "2026-12-30T09:00:00Z",
                )
            })
            .collect();
        let chapters = generate_from_segments(&turns, &BTreeSet::from(["99".into()]));
        assert_eq!(chapters.len(), MAX_CHAPTERS);
        assert_eq!(chapters[0].start_segment_id, "0");
        assert_eq!(chapters.last().unwrap().start_segment_id, "99");
        assert!(
            chapters
                .windows(2)
                .all(|pair| pair[0].end_segment_id.parse::<usize>().unwrap() + 1
                    == pair[1].start_segment_id.parse::<usize>().unwrap())
        );
    }

    #[test]
    fn validates_rename_bounds_and_stale_ids() {
        let rec = sample_record();
        let mut chapters = Vec::new();
        apply_edit(
            &mut chapters,
            &rec.segments,
            &BTreeSet::new(),
            ChapterEdit::Generate,
        )
        .unwrap();
        let id = chapters[1].id;
        assert_eq!(
            apply_edit(
                &mut chapters,
                &rec.segments,
                &BTreeSet::new(),
                ChapterEdit::Update {
                    id,
                    title: "Budget".into(),
                    summary: "Cap approved".into(),
                    start_segment_id: "s4".into(),
                    end_segment_id: "s2".into(),
                }
            ),
            Err("invalid".into())
        );
        assert_eq!(
            apply_edit(
                &mut chapters,
                &rec.segments,
                &BTreeSet::new(),
                ChapterEdit::Update {
                    id,
                    title: "Budget".into(),
                    summary: "Cap approved".into(),
                    start_segment_id: "missing".into(),
                    end_segment_id: "s4".into(),
                }
            ),
            Err("stale".into())
        );
        apply_edit(
            &mut chapters,
            &rec.segments,
            &BTreeSet::new(),
            ChapterEdit::Update {
                id,
                title: "Budget review".into(),
                summary: "Monthly cap confirmed".into(),
                start_segment_id: "s2".into(),
                end_segment_id: "s4".into(),
            },
        )
        .unwrap();
        let updated = chapters.iter().find(|c| c.id == id).unwrap();
        assert_eq!(updated.title, "Budget review");
        assert_eq!(updated.start_segment_id, "s2");
    }

    #[test]
    fn markdown_only_meeting_keeps_editable_chapters_on_original_lines() {
        let dir = std::env::temp_dir().join(format!("og-chapters-{}", Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let mut rec = sample_record();
        rec.started_at = rec.segments[0].timestamp;
        rec.speaker_names.insert("s1".into(), "Casey".into());
        rec.segments[2].channel = "system_audio".into();
        let settings = Settings {
            export_json: false,
            export_markdown: true,
            ..Settings::default()
        };
        let (result, _) =
            archive::persist_session_in_dir(&dir, &rec, &settings, &Default::default());
        let file = result.local_path.unwrap();
        let raw = fs::read_to_string(&file).unwrap();
        let turns = markdown_turns(&raw);
        assert_eq!(turns.len(), 4);
        assert_eq!(turns[0].text, rec.segments[0].text);
        assert_eq!(turns[2].timestamp, rec.segments[2].timestamp);
        let mut chapters = Vec::new();
        apply_edit(
            &mut chapters,
            &turns,
            &BTreeSet::new(),
            ChapterEdit::Generate,
        )
        .unwrap();
        assert_eq!(chapters.len(), 2);
        let id = chapters[1].id;
        apply_edit(
            &mut chapters,
            &turns,
            &BTreeSet::new(),
            ChapterEdit::Update {
                id,
                title: "Budget review".into(),
                summary: "Monthly cap".into(),
                start_segment_id: turns[1].segment_id.clone(),
                end_segment_id: turns[3].segment_id.clone(),
            },
        )
        .unwrap();
        save(&dir, &rec.session_id, &chapters).unwrap();
        let opened =
            serde_json::to_value(crate::review::open(&dir, &rec.session_id).unwrap()).unwrap();
        let saved = read(&dir, &rec.session_id).unwrap();
        assert_eq!(opened["format"], "markdown");
        assert_eq!(opened["markdownSpeakers"][&turns[0].segment_id], "Casey");
        assert_eq!(opened["markdownSpeakers"].as_object().unwrap().len(), 1);
        assert_eq!(
            opened["markdownTurns"][1]["segmentId"],
            saved[1].start_segment_id
        );
        assert_eq!(saved[1].title, "Budget review");
        assert_eq!(fs::read_to_string(&file).unwrap(), raw);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn markdown_turns_stop_before_quoted_speech_and_follow_midnight() {
        let header = format!(
            "# OpenGlance Session {}\n- Started: `2026-12-30T23:59:30Z`\n",
            Uuid::new_v4()
        );
        let speech = "## Transcript\n\n- **[microphone]** (23:59:45): First\n- **[system_audio]** (00:00:10): Second";
        let quoted = format!("## Answers\n\n### Q: Example\n\n{speech}");
        assert!(markdown_turns(&format!("{header}{quoted}")).is_empty());
        let turns = markdown_turns(&format!("{header}{speech}\n\n{quoted}"));
        assert_eq!(turns.len(), 2);
        assert_eq!((turns[1].timestamp - turns[0].timestamp).num_seconds(), 25);
    }

    #[test]
    fn persists_separately_and_rolls_back_failed_delete() {
        let dir = std::env::temp_dir().join(format!("og-chapters-{}", Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let rec = sample_record();
        let chapters = generate_from_segments(&rec.segments, &BTreeSet::new());
        save(&dir, &rec.session_id, &chapters).unwrap();
        assert_eq!(read(&dir, &rec.session_id).unwrap().len(), 2);
        assert_eq!(
            remove_with(&dir, &rec.session_id, || Err("locked".into())),
            Err("locked".into())
        );
        assert_eq!(read(&dir, &rec.session_id).unwrap().len(), 2);
        remove_with(&dir, &rec.session_id, || Ok(())).unwrap();
        assert!(read(&dir, &rec.session_id).unwrap().is_empty());
        let _ = fs::remove_dir_all(dir);
    }
}
