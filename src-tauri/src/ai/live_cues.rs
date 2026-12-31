//! Short local excerpts for the overlay. No archive, inference or outbound requests.
use super::QuestionScope;
use crate::state::{RuntimeInner, SessionPhase};
use chrono::{DateTime, Duration, Utc};
use std::collections::{BTreeSet, HashSet};

#[derive(serde::Serialize)]
pub(crate) struct Cue {
    project: bool,
    reference: String,
    quote: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum SuggestionKind {
    Contradiction,
    Objection,
    OpenQuestion,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Suggestion {
    id: String,
    expires_at: Option<i64>,
    kind: SuggestionKind,
    call_ref: Option<String>,
    call_quote: Option<String>,
    source_ref: Option<String>,
    source_quote: Option<String>,
    uncertain: bool,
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

struct ProjectLine {
    title: String,
    quote: String,
    decision: bool,
    open: bool,
    markers: BTreeSet<String>,
    terms: BTreeSet<String>,
}

const STOP_WORDS: &[&str] = &[
    "the", "and", "for", "with", "that", "this", "from", "have", "has", "had", "will", "would",
    "could", "should", "about", "into", "your", "our", "they", "them", "their", "been", "were",
    "was", "are", "not", "but", "can", "may", "just", "also", "then", "than", "when", "what",
    "which", "who", "how", "why", "need", "needs", "want", "said", "says", "think", "know", "like",
    "some", "more", "very", "here", "there", "over", "after", "before", "only", "still", "next",
    "last", "well", "yes", "yeah", "okay", "sure",
    "meeting", "call", "today", "week", "month", "date", "time", "project", "client", "team",
    "thing", "things", "make", "made", "keep", "talk", "look", "good", "back", "right", "really",
    "maybe", "probably", "actually", "going", "doing", "getting", "lets", "item", "work", "part",
    "question", "confirm", "confirmed", "move", "moved", "change", "changed", "push", "stay",
    "stays",
];

const MAX_PROJECT_LINES_PER_DOC: usize = 200;
const MAX_PROJECT_LINES_TOTAL: usize = 600;
const MAX_PROJECT_SCAN_BYTES: usize = 32_768;

fn fingerprint(parts: &[&str]) -> String {
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    for part in parts {
        for byte in part.as_bytes() {
            hash ^= u64::from(*byte);
            hash = hash.wrapping_mul(0x0100_0000_01b3);
        }
        hash ^= 0xff;
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{hash:016x}")
}

fn is_decision_heading(line: &str) -> bool {
    matches!(
        line,
        "## Current decisions" | "## Decisions" | "## 当前决定" | "## 当前决策" | "## 已确认决策" | "## 决策"
    )
}

fn is_open_heading(line: &str) -> bool {
    matches!(line, "## Open work and questions" | "## 待办与待确认问题")
}

fn is_cjk(ch: char) -> bool {
    ('\u{4e00}'..='\u{9fff}').contains(&ch)
}

fn cjk_noise(ch: char) -> bool {
    matches!(
        ch,
        '的' | '了' | '是' | '在' | '我' | '你' | '他' | '她' | '们' | '这' | '那' | '有' | '和'
            | '与' | '就' | '都' | '也' | '很' | '吗' | '呢' | '吧' | '啊' | '把' | '被' | '给'
            | '到' | '从' | '对' | '于' | '为' | '个' | '些' | '要' | '会' | '能' | '可' | '以'
            | '不' | '没' | '再' | '还' | '请' | '说' | '看' | '想' | '去' | '来'
    )
}

fn cjk_noise_bigram(bigram: &str) -> bool {
    matches!(
        bigram,
        "我们" | "你们" | "他们" | "这个" | "那个" | "可以" | "没有" | "不是" | "就是"
            | "还是" | "觉得" | "感觉" | "确认" | "时间" | "日期" | "问题" | "一下"
            | "一个" | "会议" | "项目" | "客户" | "目前" | "现在" | "之后" | "之前"
            | "如果" | "因为" | "所以" | "但是" | "然后" | "或者" | "需要" | "应该"
            | "改成" | "改为" | "改到" | "推迟" | "延期" | "提前" | "维持"
    )
}

fn topic_terms(text: &str) -> BTreeSet<String> {
    let lower = text.to_lowercase();
    let mut out = BTreeSet::new();
    let mut word = String::new();
    let mut cjk_prev: Option<char> = None;
    for ch in lower.chars() {
        if ch.is_ascii_alphanumeric() {
            word.push(ch);
            cjk_prev = None;
        } else {
            if word.len() >= 3
                && !word.chars().all(|c| c.is_ascii_digit())
                && !STOP_WORDS.contains(&word.as_str())
            {
                out.insert(std::mem::take(&mut word));
            } else {
                word.clear();
            }
            if is_cjk(ch) {
                if let Some(prev) = cjk_prev
                    && (!cjk_noise(prev) || !cjk_noise(ch))
                {
                    let mut bigram = String::with_capacity(8);
                    bigram.push(prev);
                    bigram.push(ch);
                    if !cjk_noise_bigram(&bigram) {
                        out.insert(bigram);
                    }
                }
                cjk_prev = Some(ch);
            } else {
                cjk_prev = None;
            }
        }
    }
    if word.len() >= 3
        && !word.chars().all(|c| c.is_ascii_digit())
        && !STOP_WORDS.contains(&word.as_str())
    {
        out.insert(word);
    }
    out
}

fn month_num(word: &str) -> Option<u32> {
    match word {
        "jan" | "january" => Some(1),
        "feb" | "february" => Some(2),
        "mar" | "march" => Some(3),
        "apr" | "april" => Some(4),
        "may" => Some(5),
        "jun" | "june" => Some(6),
        "jul" | "july" => Some(7),
        "aug" | "august" => Some(8),
        "sep" | "sept" | "september" => Some(9),
        "oct" | "october" => Some(10),
        "nov" | "november" => Some(11),
        "dec" | "december" => Some(12),
        _ => None,
    }
}

// Convert explicit yuan amounts to fen so 5.5万元 and 55,000元 compare exactly.
fn yuan_fen(prefix: &str) -> Option<u64> {
    let prefix = prefix.trim_end();
    let (number, places) = match prefix.strip_suffix('万') {
        Some(value) => (value.trim_end(), 6),
        None => (prefix, 2),
    };
    let value = number.rsplit(|c: char| !c.is_ascii_digit() && c != '.').next()?;
    let (whole, fraction) = value.split_once('.').unwrap_or((value, ""));
    if whole.is_empty() || fraction.len() > places {
        return None;
    }
    let digits = format!("{whole}{fraction}").parse::<u64>().ok()?;
    digits.checked_mul(10_u64.pow((places - fraction.len()) as u32))
}

// Keep the vocabulary small and reject partial quantities such as the end of a range.
fn quantity(prefix: &str) -> Option<u32> {
    let prefix = prefix.trim_end();
    let value = prefix.rsplit(|ch: char| {
        !ch.is_ascii_alphanumeric() && !"零一二两三四五六七八九十百千万.-~–/".contains(ch)
    }).next()?;
    let context = prefix.strip_suffix(value)?;
    if context.strip_suffix('点').is_some_and(|s| s.ends_with(|c: char| c.is_ascii_digit() || "零一二三四五六七八九十".contains(c)))
        || matches!(context.split_whitespace().next_back(), Some("twenty" | "thirty" | "forty"
            | "fifty" | "sixty" | "seventy" | "eighty" | "ninety" | "hundred" | "thousand"))
    {
        return None;
    }
    if let Ok(n) = value.parse() {
        return Some(n);
    }
    let digit = |word| match word {
        "one" | "一" => Some(1),
        "two" | "二" | "两" => Some(2),
        "three" | "三" => Some(3),
        "four" | "四" => Some(4),
        "five" | "五" => Some(5),
        "six" | "六" => Some(6),
        "seven" | "七" => Some(7),
        "eight" | "八" => Some(8),
        "nine" | "九" => Some(9),
        _ => None,
    };
    match value {
        "ten" => Some(10),
        "twenty" => Some(20),
        "thirty" => Some(30),
        "forty" => Some(40),
        "fifty" => Some(50),
        "sixty" => Some(60),
        "seventy" => Some(70),
        "eighty" => Some(80),
        "ninety" => Some(90),
        _ => {
            if let Some((tens, ones)) = value.split_once('十') {
                let tens = if tens.is_empty() { 1 } else { digit(tens)? };
                let ones = if ones.is_empty() { 0 } else { digit(ones)? };
                Some(10 * tens + ones)
            } else {
                digit(value)
            }
        }
    }
}

fn is_retention(text: &str) -> bool {
    ["retention", "retain", "保留", "留存", "保存期"].iter().any(|word| text.contains(word))
}

fn scope_markers(text: &str, retention: bool, out: &mut BTreeSet<String>) {
    for (unit, family) in [("team", "teams"), ("团队", "teams"), ("day", "retention"), ("天", "retention")] {
        if family == "retention" && !retention {
            continue;
        }
        for (index, _) in text.match_indices(unit) {
            let before = text[..index].trim_end();
            let prefix = match unit {
                "团队" => before.strip_suffix('个').unwrap_or(before),
                "天" => before,
                _ => {
                    let after = &text[index + unit.len()..];
                    if after.strip_prefix('s').unwrap_or(after).starts_with(|c: char| c.is_ascii_alphanumeric()) {
                        continue;
                    }
                    before.strip_suffix('-').unwrap_or(before)
                }
            };
            if let Some(n) = quantity(prefix) {
                out.insert(format!("{family}:{n}"));
            }
        }
    }
}

mod clock;

fn extract_markers(text: &str) -> BTreeSet<String> {
    let lower = text.to_lowercase();
    let mut out = BTreeSet::new();

    clock::collect(&lower, &mut out);

    // Canonicalize weekday and relative date phrases across English and Chinese.
    for (code, needles) in [
        ("wd:mon", ["monday", "周一", "星期一", "礼拜一"].as_slice()),
        ("wd:tue", ["tuesday", "周二", "星期二", "礼拜二"].as_slice()),
        ("wd:wed", ["wednesday", "周三", "星期三", "礼拜三"].as_slice()),
        ("wd:thu", ["thursday", "周四", "星期四", "礼拜四"].as_slice()),
        ("wd:fri", ["friday", "周五", "星期五", "礼拜五"].as_slice()),
        ("wd:sat", ["saturday", "周六", "星期六", "礼拜六"].as_slice()),
        ("wd:sun", ["sunday", "周日", "星期日", "礼拜日", "星期天"].as_slice()),
        ("rel:tomorrow", ["tomorrow", "明天"].as_slice()),
        ("rel:next_week", ["next week", "下周"].as_slice()),
        ("rel:eom", ["end of month", "月底"].as_slice()),
    ] {
        if needles.iter().any(|n| lower.contains(n)) {
            out.insert(code.to_string());
        }
    }

    // Extract Chinese M月D日 dates.
    let chars: Vec<char> = lower.chars().collect();
    for i in 0..chars.len() {
        if chars[i] == '月' {
            let mut m_start = i;
            while m_start > 0 && chars[m_start - 1].is_ascii_digit() {
                m_start -= 1;
            }
            let mut d_end = i + 1;
            while d_end < chars.len() && chars[d_end].is_ascii_digit() {
                d_end += 1;
            }
            if m_start < i
                && d_end > i + 1
                && (matches!(chars.get(d_end), Some('日' | '号') | None)
                    || chars
                        .get(d_end)
                        .is_some_and(|c| !c.is_ascii_digit() && *c != '个'))
            {
                let m: u32 = chars[m_start..i].iter().collect::<String>().parse().unwrap_or(0);
                let d: u32 = chars[i + 1..d_end].iter().collect::<String>().parse().unwrap_or(0);
                if (1..=12).contains(&m) && (1..=31).contains(&d) {
                    out.insert(format!("date:{m}-{d}"));
                }
            }
        }
    }

    // Strip thousands commas inside numbers so values like $50,000 stay intact.
    let mut normalized = String::with_capacity(lower.len());
    for i in 0..chars.len() {
        if chars[i] == ','
            && i > 0
            && i + 1 < chars.len()
            && chars[i - 1].is_ascii_digit()
            && chars[i + 1].is_ascii_digit()
        {
            continue;
        }
        normalized.push(chars[i]);
    }

    scope_markers(&normalized, is_retention(&normalized), &mut out);
    for (end, _) in normalized.match_indices('元') {
        if let Some(fen) = yuan_fen(&normalized[..end]) {
            out.insert(format!("cny:{fen}"));
        }
    }

    // Extract ISO dates, slash dates, English month+day, and numeric budgets/durations.
    let tokens: Vec<&str> = normalized
        .split(|ch: char| !(ch.is_ascii_alphanumeric() || matches!(ch, '-' | '/' | '$' | '%')))
        .filter(|t| !t.is_empty())
        .collect();
    for (idx, tok) in tokens.iter().enumerate() {
        let prev = idx.checked_sub(1).and_then(|i| tokens.get(i)).copied().unwrap_or("");
        let non_date_prefix = matches!(
            prev,
            "phase" | "step" | "option" | "part" | "version" | "ver" | "tier" | "sprint"
                | "slide" | "page" | "ratio" | "score" | "item" | "section" | "chapter" | "v"
        );
        if let Some(m) = month_num(tok)
            && let Some(next) = tokens.get(idx + 1)
            && let Ok(d) = next.trim_end_matches(|c: char| !c.is_ascii_digit()).parse::<u32>()
            && (1..=31).contains(&d)
        {
            out.insert(format!("date:{m}-{d}"));
        }
        if tok.contains('-') {
            let parts: Vec<&str> = tok.split('-').collect();
            if parts.len() == 3
                && parts[0].len() == 4
                && parts[0].chars().all(|c| c.is_ascii_digit())
                && let (Ok(m), Ok(d)) = (parts[1].parse::<u32>(), parts[2].parse::<u32>())
                && (1..=12).contains(&m)
                && (1..=31).contains(&d)
            {
                out.insert(format!("date:{m}-{d}"));
            }
        } else if tok.contains('/') && !non_date_prefix {
            let parts: Vec<&str> = tok.split('/').collect();
            if parts.len() == 3
                && parts[0].len() == 4
                && parts[0].chars().all(|c| c.is_ascii_digit())
                && let (Ok(m), Ok(d)) = (parts[1].parse::<u32>(), parts[2].parse::<u32>())
                && (1..=12).contains(&m)
                && (1..=31).contains(&d)
            {
                out.insert(format!("date:{m}-{d}"));
            } else if parts.len() == 2
                && let (Ok(m), Ok(d)) = (parts[0].parse::<u32>(), parts[1].parse::<u32>())
                && (1..=12).contains(&m)
                && (1..=31).contains(&d)
            {
                out.insert(format!("date:{m}-{d}"));
            }
        } else if let Some(percent) = tok.strip_suffix('%').and_then(|value| value.parse::<u64>().ok()) {
            out.insert(format!("pct:{percent}"));
        } else if tok.starts_with('$') || tok.ends_with('k') {
            let amount = tok.strip_prefix('$').unwrap_or(tok);
            let (digits, scale) = amount.strip_suffix('k').map_or((amount, 1), |n| (n, 1000));
            if let Some(value) = digits.parse::<u64>().ok().and_then(|n| n.checked_mul(scale)) {
                out.insert(format!("num:${value}"));
            }
        }
    }
    out
}

// Only the hint sees a joined caption. Keep the first timestamp for expiry.
fn split_proposal(
    session: &crate::state::SessionRecord,
    first: &crate::state::TranscriptSegment,
    last: &crate::state::TranscriptSegment,
) -> Option<crate::state::TranscriptSegment> {
    let a = &first.segment_id;
    let b = &last.segment_id;
    let speakers = &session.live_speakers;
    if first.channel != last.channel
        || last.timestamp - first.timestamp > Duration::seconds(6)
        || first.timestamp >= last.timestamp
        || session.speaker_names.get(a) != session.speaker_names.get(b)
        || speakers.hints.get(a) != speakers.hints.get(b)
        || speakers.overlaps.contains(a) || speakers.overlaps.contains(b)
    {
        return None;
    }

    let left = first.text.trim();
    let right = last.text.trim();
    // Require a continuous sentence that fits in the displayed quote.
    if left.ends_with(['.', '!', '?', '。', '！', '？'])
        || left.chars().count() + right.chars().count() >= 220
    {
        return None;
    }
    let lower = left.to_lowercase();
    let english = lower.ends_with(" to") || right.to_lowercase().starts_with("to ");
    let chinese = CHANGE_TO.iter().any(|verb| left.ends_with(verb) || right.starts_with(verb));
    if !english && !chinese {
        return None;
    }
    let text = format!("{left} {right}");
    // Without a stated old value, require the change verb before the pause
    // and a single destination. A date range alone is not a proposal.
    if lower.contains(" from ") || left.contains(['从', '由']) {
        proposed_change(&text)?;
    } else {
        let explicit = (english && proposes_move(&lower)) || (chinese && !negated_change(left));
        if !explicit || !extract_markers(left).is_empty() || extract_markers(&text).len() != 1 {
            return None;
        }
    }
    Some(crate::state::TranscriptSegment { text, ..first.clone() })
}

const CHANGE_TO: &[&str] = &[
    "改到", "改为", "改成", "推迟到", "推到", "提前到", "调整为", "调整到", "延至",
    "延期至", "提高到", "降到", "扩大到", "扩到", "增加到", "延长到", "缩短到",
];

fn proposes_move(subject: &str) -> bool {
    let mut words = subject.split_whitespace();
    words.clone().any(|word| matches!(word,
        "move" | "moved" | "moving" | "shift" | "shifted" | "change" | "changed"
        | "push" | "pushed" | "reschedule" | "rescheduled" | "delay" | "delayed"
        | "raise" | "increase" | "reduce" | "cut" | "expand" | "extend" | "shorten"))
        && !words.any(|word| word == "not" || word.ends_with("n't") || word.ends_with("n’t"))
}

fn negated_change(subject: &str) -> bool {
    ["不要", "不能", "不会", "不想", "不打算"].iter().any(|s| subject.contains(s))
}

// A proposed change often repeats the approved value. Compare the destination
// without making the old value a shared topic. Keep the original quotes for review.
fn proposed_change(text: &str) -> Option<String> {
    let lower = text.to_lowercase();
    let (subject, old, new) = if let Some((subject, rest)) = lower.split_once(" from ") {
        if !proposes_move(subject) {
            return None;
        }
        let (old, new) = rest.split_once(" to ")?;
        (subject, old, new)
    } else {
        let (subject, rest) = lower.split_once(['从', '由'])?;
        if negated_change(subject) {
            return None;
        }
        let (old, new) = CHANGE_TO.iter().find_map(|sep| rest.split_once(sep))?;
        (subject, old, new)
    };
    let mut before = extract_markers(old);
    let mut after = extract_markers(new);
    // Day counts in a change can share a single retention qualifier in the subject.
    if is_retention(subject) {
        scope_markers(old, true, &mut before);
        scope_markers(new, true, &mut after);
    }
    // “下周一” is a single destination even though it includes a week qualifier.
    for markers in [&mut before, &mut after] {
        if markers.iter().any(|m| m.starts_with("wd:")) {
            markers.remove("rel:next_week");
        }
    }
    // Leave ranges, alternatives and mixed units to the normal conservative comparison.
    if before.len() != 1 || after.len() != 1 || !marker_conflict(&before, &after) {
        return None;
    }
    Some(format!("{subject} {new}"))
}

fn is_objection(text: &str) -> bool {
    let lower = text.to_lowercase();
    [
        "concern",
        "worried",
        "risk",
        "blocker",
        "blocked",
        "too expensive",
        "over budget",
        "cannot",
        "can't",
        "won't work",
        "pushback",
        "not sure",
        "doubt",
        "too soon",
        "tight timeline",
        "too tight",
        "hesitat",
        "objection",
        "风险",
        "担心",
        "顾虑",
        "太贵",
        "超预算",
        "不行",
        "来不及",
        "卡住",
        "障碍",
        "不同意",
        "反对",
        "有难度",
        "受阻",
        "有点悬",
    ]
    .iter()
    .any(|term| lower.contains(term))
}

fn is_casual_check(lower: &str) -> bool {
    [
        "can you hear",
        "hear me",
        "see my screen",
        "share my screen",
        "sound good",
        "sounds good",
        "make sense",
        "makes sense",
        "ready to start",
        "how are you",
        "doing today",
        "move on",
        "能听到",
        "听得到",
        "听清了吗",
        "看到屏幕",
        "准备好了吗",
        "方便吗",
        "可以开始",
    ]
    .iter()
    .any(|term| lower.contains(term))
}

fn is_open_question(text: &str, terms: &BTreeSet<String>) -> bool {
    let lower = text.to_lowercase();
    if is_casual_check(&lower) {
        return false;
    }
    let explicit = [
        "open question",
        "need to confirm",
        "let's check",
        "confirm whether",
        "what happens next",
        "who will",
        "by when",
        "deadline",
        "tbd",
        "to be decided",
        "not decided",
        "待确认",
        "回头确认",
        "谁来",
        "什么时候",
        "何时",
        "怎么解决",
        "是否确认",
        "确认一下",
        "还没定",
        "未定",
        "截止",
    ]
    .iter()
    .any(|term| lower.contains(term));
    if explicit {
        return true;
    }
    (text.contains('?') || text.contains('？')) && terms.len() >= 2
}

fn collect_project_lines(guard: &RuntimeInner) -> Vec<ProjectLine> {
    let Some(mount) = &guard.mounted_context else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut scanned_bytes = 0usize;
    let mut push_doc = |title: &str, body: &str| {
        let mut decision = false;
        let mut open = false;
        let mut fence = None;
        let mut doc_lines = 0usize;
        for raw in body.lines().map(str::trim) {
            if out.len() >= MAX_PROJECT_LINES_TOTAL
                || doc_lines >= MAX_PROJECT_LINES_PER_DOC
                || scanned_bytes >= MAX_PROJECT_SCAN_BYTES
            {
                break;
            }
            scanned_bytes = scanned_bytes.saturating_add(raw.len() + 1);
            if scanned_bytes > MAX_PROJECT_SCAN_BYTES {
                break;
            }
            if let Some(marker) = fence {
                if raw.starts_with(marker) {
                    fence = None;
                }
                continue;
            }
            fence = ["```", "~~~"].into_iter().find(|marker| raw.starts_with(marker));
            if fence.is_some() || raw.is_empty() {
                continue;
            }
            if !raw.starts_with("- ") {
                decision = is_decision_heading(raw);
                open = is_open_heading(raw);
                continue;
            }
            if (!decision && !open) || closed(raw) {
                continue;
            }
            doc_lines += 1;
            let quote = clip(raw);
            out.push(ProjectLine {
                title: clip(title),
                markers: extract_markers(raw),
                terms: topic_terms(raw),
                quote,
                decision,
                open,
            });
        }
    };
    if mount.parts.is_empty() {
        push_doc(&mount.title, &mount.content);
    } else {
        for pack in &mount.parts {
            push_doc(&pack.title, &pack.content);
        }
    }
    out
}

fn overlap_score(a: &BTreeSet<String>, b: &BTreeSet<String>) -> usize {
    a.intersection(b).count()
}

fn marker_conflict(call: &BTreeSet<String>, src: &BTreeSet<String>) -> bool {
    if call.is_empty() || src.is_empty() {
        return false;
    }
    // Compare only like units. Different currencies do not imply a conflict.
    for family in ["date:", "wd:", "rel:", "num:", "cny:", "pct:", "teams:", "retention:", "clock:"] {
        let c_fam: BTreeSet<_> = call.iter().filter(|m| m.starts_with(family)).collect();
        let s_fam: BTreeSet<_> = src.iter().filter(|m| m.starts_with(family)).collect();
        if matches!(family, "teams:" | "retention:" | "clock:") && (c_fam.len() != 1 || s_fam.len() != 1) {
            continue;
        }
        if !c_fam.is_empty() && !s_fam.is_empty() && c_fam.is_disjoint(&s_fam) {
            return true;
        }
    }
    false
}

/// Generates bounded, local-only proactive prompts for contradictions, objections, and open questions.
/// Never calls a model, sends outbound traffic, or mutates meeting state or briefs.
pub(crate) fn suggestions(
    guard: &RuntimeInner,
    scope: &QuestionScope,
    include_transcript: bool,
    hidden: &HashSet<String>,
    now: DateTime<Utc>,
) -> Result<Vec<Suggestion>, String> {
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

    let project = collect_project_lines(guard);
    let mut contradictions = Vec::new();
    let mut objections = Vec::new();
    let mut questions = Vec::new();
    let mut seen_ids = HashSet::new();
    let mut seen_pairs = HashSet::new();
    let mut flagged_quotes = HashSet::new();

    let mut push_unique = |target: &mut Vec<Suggestion>, item: Suggestion| {
        if target.len() >= 2 || hidden.contains(&item.id) {
            return false;
        }
        let norm_key = format!(
            "{:?}|{}|{}",
            item.kind,
            item.call_quote.as_deref().unwrap_or("").to_lowercase(),
            item.source_quote.as_deref().unwrap_or("").to_lowercase()
        );
        if !seen_ids.insert(item.id.clone()) || !seen_pairs.insert(norm_key) {
            return false;
        }
        target.push(item);
        true
    };

    if include_transcript {
        let start = (now - Duration::minutes(5)).max(session.started_at);
        let mut recent: Vec<_> = session
            .segments
            .iter()
            .filter(|s| (start..=now).contains(&s.timestamp)
                && s.timestamp + Duration::minutes(5) > now && !s.text.trim().is_empty())
            .collect();
        recent.sort_by_key(|s| std::cmp::Reverse(s.timestamp));
        recent.truncate(30);

        let mut turns = recent.iter().copied().peekable();
        while let Some(last) = turns.next() {
            let first = turns.peek().copied();
            let joined = first.and_then(|earlier| split_proposal(session, earlier, last));
            let row = joined.as_ref().unwrap_or(last);
            let call_quote = clip(&row.text);
            let elapsed = (row.timestamp - session.started_at).num_seconds().max(0);
            let mut call_ref = format!("{:02}:{:02}", elapsed / 60, elapsed % 60);
            if joined.is_some() {
                turns.next();
                let end = (last.timestamp - session.started_at).num_seconds();
                call_ref.push_str(&format!("–{:02}:{:02}", end / 60, end % 60));
            }
            let change = proposed_change(&row.text);
            let claim = change.as_deref().unwrap_or(&row.text);
            let call_terms = topic_terms(&clock::subject(claim));
            let mut call_markers = extract_markers(claim);
            // A time mentioned in passing is not a proposal to reschedule.
            if change.is_none() && !proposes_move(&claim.to_lowercase())
                && (negated_change(claim) || !CHANGE_TO.iter().any(|word| claim.contains(word)))
            {
                call_markers.retain(|m| !m.starts_with("clock:"));
            }

            // 1. Possible contradiction against an approved decision line only.
            if !call_markers.is_empty() {
                let matched = project
                    .iter()
                    .filter(|p| p.decision)
                    .filter_map(|p| {
                        // The unit alone cannot establish that the two statements concern the same work.
                        let score = call_terms.intersection(&p.terms)
                            .filter(|term| !matches!(term.as_str(), "teams" | "days" | "day" | "团队" | "个团"))
                            .count();
                        if score == 0 || !marker_conflict(&call_markers, &p.markers) {
                            return None;
                        }
                        Some((score, p))
                    })
                    .max_by_key(|(score, _)| *score);
                if let Some((_, src)) = matched {
                    let id = fingerprint(&["contradiction", &src.title, &src.quote, &call_quote]);
                    if push_unique(
                        &mut contradictions,
                        Suggestion {
                            id,
                            expires_at: Some(row.timestamp.timestamp_millis() + 300_000),
                            kind: SuggestionKind::Contradiction,
                            call_ref: Some(call_ref.clone()),
                            call_quote: Some(call_quote.clone()),
                            source_ref: Some(src.title.clone()),
                            source_quote: Some(src.quote.clone()),
                            // Heuristic matching always flags contradictions for user verification.
                            uncertain: true,
                        },
                    ) {
                        flagged_quotes.insert(call_quote.to_lowercase());
                    }
                    // A dismissed proposal must not return as a separate question fragment.
                    if joined.is_some() && let Some(earlier) = first {
                        flagged_quotes.insert(clip(&earlier.text).to_lowercase());
                        flagged_quotes.insert(clip(&last.text).to_lowercase());
                    }
                }
            }

            // 2. Objection or risk prompt, citing matching approved source or marking uncertainty.
            if is_objection(&row.text) {
                let matched = project
                    .iter()
                    .filter_map(|p| {
                        let score = overlap_score(&call_terms, &p.terms);
                        (score > 0).then_some((score + (p.decision as usize) * 2, p))
                    })
                    .max_by_key(|(score, _)| *score);
                let strong = matched.is_some_and(|(score, p)| p.decision && score >= 4);
                let matched = matched.map(|(_, p)| p);
                let id = fingerprint(&[
                    "objection",
                    matched.map(|p| p.title.as_str()).unwrap_or(""),
                    matched.map(|p| p.quote.as_str()).unwrap_or(""),
                    &call_quote,
                ]);
                if push_unique(
                    &mut objections,
                    Suggestion {
                        id,
                        expires_at: Some(row.timestamp.timestamp_millis() + 300_000),
                        kind: SuggestionKind::Objection,
                        call_ref: Some(call_ref.clone()),
                        call_quote: Some(call_quote.clone()),
                        source_ref: matched.map(|p| p.title.clone()),
                        source_quote: matched.map(|p| p.quote.clone()),
                        uncertain: !strong,
                    },
                ) {
                        flagged_quotes.insert(call_quote.to_lowercase());
                }
            }
        }

        // 3. Open questions from the current call (skipping turns already flagged above).
        for row in &recent {
            let call_terms = topic_terms(&row.text);
            let call_quote = clip(&row.text);
            if flagged_quotes.contains(&call_quote.to_lowercase())
                || !is_open_question(&row.text, &call_terms)
            {
                continue;
            }
            let elapsed = (row.timestamp - session.started_at).num_seconds().max(0);
            let call_ref = format!("{:02}:{:02}", elapsed / 60, elapsed % 60);
            let matched = project
                .iter()
                .filter_map(|p| {
                    let score = overlap_score(&call_terms, &p.terms);
                    (score > 0).then_some((score + (p.open as usize) * 2, p))
                })
                .max_by_key(|(score, _)| *score)
                .map(|(_, p)| p);
            let id = fingerprint(&[
                "open_question",
                matched.map(|p| p.title.as_str()).unwrap_or(""),
                matched.map(|p| p.quote.as_str()).unwrap_or(""),
                &call_quote,
            ]);
            push_unique(
                &mut questions,
                Suggestion {
                    id,
                    expires_at: Some(row.timestamp.timestamp_millis() + 300_000),
                    kind: SuggestionKind::OpenQuestion,
                    call_ref: Some(call_ref),
                    call_quote: Some(call_quote),
                    source_ref: matched.map(|p| p.title.clone()),
                    source_quote: matched.map(|p| p.quote.clone()),
                    uncertain: matched.is_none(),
                },
            );
        }
    }

    // Include approved open questions/items from mounted materials when capacity remains.
    for src in project.iter().filter(|p| p.open) {
        let id = fingerprint(&["open_question_src", &src.title, &src.quote]);
        push_unique(
            &mut questions,
            Suggestion {
                id,
                expires_at: None,
                kind: SuggestionKind::OpenQuestion,
                call_ref: None,
                call_quote: None,
                source_ref: Some(src.title.clone()),
                source_quote: Some(src.quote.clone()),
                uncertain: false,
            },
        );
    }

    let mut out = contradictions;
    out.extend(objections);
    out.extend(questions);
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

    #[tokio::test]
    async fn detects_date_contradiction_objection_and_open_questions_with_sources() {
        let state = AppState::new(Settings::default());
        let mut guard = state.inner.lock().await;
        let mut session = SessionRecord::new(ModelMode::Local);
        let now = session.started_at + Duration::minutes(4);
        for (age, id, text) in [
            (90, "1", "Can we move the launch date to 2027-01-25?"),
            (60, "2", "I am worried the budget looks too tight right now."),
            (30, "3", "Who will own onboarding after rollout?"),
            (20, "4", "Can we move the launch date to 2027-01-25?"),
        ] {
            session.segments.push(TranscriptSegment {
                timestamp: now - Duration::seconds(age),
                channel: "system_audio".into(),
                text: text.into(),
                segment_id: id.into(),
            });
        }
        guard.session_phase = SessionPhase::Active;
        guard.current_session = Some(session);
        guard.mounted_context = Some(MountedContext {
            parts: vec![],
            source_ids: vec![],
            in_flight: Default::default(),
            pack_id: "p1".into(),
            pack_updated_at: "r1".into(),
            title: "Project Brief r1".into(),
            source_label: "text".into(),
            content: "## Current decisions\n- Launch date confirmed for 2027-01-12 [M1]\n## Open work and questions\n- Confirm vendor SLA [M2]".into(),
            estimated_tokens: 20,
            redacted_count: 0,
            allow_auto_answer: false,
            cloud_consent_destination: None,
        });
        let scope = QuestionScope::current(&guard);
        let items = suggestions(&guard, &scope, true, &HashSet::new(), now).unwrap();
        let contradiction = items
            .iter()
            .find(|s| s.kind == SuggestionKind::Contradiction)
            .expect("expected contradiction");
        assert!(contradiction.uncertain, "heuristic contradictions must ask for verification");
        assert_eq!(contradiction.expires_at, Some((now + Duration::seconds(280)).timestamp_millis()));
        assert_eq!(contradiction.source_ref.as_deref(), Some("Project Brief r1"));
        assert!(contradiction.source_quote.as_deref().unwrap().contains("[M1]"));
        assert_eq!(
            items.iter().filter(|s| s.kind == SuggestionKind::Contradiction).count(),
            1,
            "duplicate turns must collapse"
        );

        let objection = items
            .iter()
            .find(|s| s.kind == SuggestionKind::Objection)
            .expect("expected objection");
        assert!(objection.uncertain);
        assert!(objection.source_ref.is_none());

        let open_items: Vec<_> = items
            .iter()
            .filter(|s| s.kind == SuggestionKind::OpenQuestion)
            .collect();
        assert_eq!(open_items.len(), 2);

        // Mentioning the old date as well as the proposed one must not hide the change.
        let proposal = "Can we move the launch from January 12 to January 25?";
        let captions = &mut guard.current_session.as_mut().unwrap().segments;
        captions.truncate(1);
        captions[0].text = proposal.into();
        let moved = suggestions(&guard, &scope, true, &HashSet::new(), now).unwrap();
        assert!(moved.iter().any(|item| item.kind == SuggestionKind::Contradiction
            && item.uncertain && item.call_quote.as_deref() == Some(proposal)
            && item.source_quote.as_deref().unwrap_or("").contains("[M1]")));

        // Disabling transcript keeps only approved project open items.
        let project_only = suggestions(&guard, &scope, false, &HashSet::new(), now).unwrap();
        assert_eq!(suggestions(&guard, &scope, true, &HashSet::new(), now + Duration::minutes(5)).unwrap(), project_only);
        assert_eq!(project_only.len(), 1);
        assert!(project_only[0].call_quote.is_none());
        assert!(project_only[0].source_quote.as_deref().unwrap().contains("[M2]"));

        guard.mounted_context.as_mut().unwrap().content.push_str("\n- Confirm the venue\n- Confirm catering");
        let hidden = open_items.iter().map(|item| item.id.clone()).collect();
        let next = suggestions(&guard, &scope, true, &hidden, now).unwrap();
        assert!(next.iter().any(|item| item.source_quote.as_deref() == Some("- Confirm catering")));
        assert!(next.iter().all(|item| !hidden.contains(&item.id)));

        // Scope mismatch and ended session are rejected.
        guard.mounted_context = None;
        assert!(suggestions(&guard, &scope, true, &hidden, now).is_err());
        guard.session_phase = SessionPhase::Ended;
        let ended_scope = QuestionScope::current(&guard);
        assert!(suggestions(&guard, &ended_scope, true, &hidden, now).is_err());
    }

    #[tokio::test]
    async fn compares_a_change_across_adjacent_captions_without_rewriting_the_call() {
        let state = AppState::new(Settings::default());
        let mut guard = state.inner.lock().await;
        let mut session = SessionRecord::new(ModelMode::Local);
        let now = session.started_at + Duration::minutes(2);
        for (id, age) in [("a", 9), ("b", 6)] {
            session.segments.push(TranscriptSegment {
                timestamp: now - Duration::seconds(age),
                channel: "system_audio".into(),
                text: String::new(),
                segment_id: id.into(),
            });
        }
        guard.session_phase = SessionPhase::Active;
        guard.current_session = Some(session);
        guard.mounted_context = Some(MountedContext {
            parts: vec![],
            source_ids: vec![],
            in_flight: Default::default(),
            pack_id: "changes".into(),
            pack_updated_at: "v1".into(),
            title: "Brief".into(),
            source_label: "text".into(),
            content: "## Decisions\n- Launch on Friday [M1]\n- Demo on Friday at 14:00 [M3]\n- 评审定在下午两点 [M4]\n- 数据保留30天 [M2]".into(),
            estimated_tokens: 20,
            redacted_count: 0,
            allow_auto_answer: false,
            cloud_consent_destination: None,
        });
        let scope = QuestionScope::current(&guard);
        let hints = |g: &RuntimeInner| suggestions(g, &scope, true, &HashSet::new(), now).unwrap();
        for (first, second, source) in [
            ("Move the launch from Friday", "to Monday", "[M1]"),
            ("Move the launch from Friday to", "Monday", "[M1]"),
            ("Move the launch to", "Monday", "[M1]"),
            ("Can we move the launch from Friday", "to Monday morning?", "[M1]"),
            ("Move the demo from 2 pm", "to 3 pm", "[M3]"),
            ("评审从下午两点", "改到下午三点半", "[M4]"),
            ("数据保留从30天", "延长到90天", "[M2]"),
        ] {
            let rows = &mut guard.current_session.as_mut().unwrap().segments;
            rows[0].text = first.into();
            rows[1].text = second.into();
            let items = hints(&guard);
            assert_eq!(items.len(), 1, "{first} / {second}");
            let hint = &items[0];
            assert_eq!(hint.kind, SuggestionKind::Contradiction);
            assert!(hint.uncertain && hint.source_quote.as_ref().unwrap().contains(source));
            let quote = hint.call_quote.as_ref().unwrap();
            assert!(quote.contains(first) && quote.contains(second));
            assert_eq!(hint.call_ref.as_deref(), Some("01:51–01:54"));
            assert_eq!(hint.expires_at, Some((now + Duration::seconds(291)).timestamp_millis()));
            let hidden = HashSet::from([hint.id.clone()]);
            assert!(suggestions(&guard, &scope, true, &hidden, now).unwrap().is_empty());
            let rows = &guard.current_session.as_ref().unwrap().segments;
            assert_eq!((&*rows[0].text, &*rows[1].text), (first, second));
        }
        assert!(suggestions(&guard, &scope, false, &HashSet::new(), now).unwrap().is_empty());
        guard.current_session.as_mut().unwrap().live_speakers.overlaps.insert("b".into());
        assert!(hints(&guard).is_empty());
        let session = guard.current_session.as_mut().unwrap();
        session.live_speakers.overlaps.clear();
        session.speaker_names.insert("a".into(), "Lin".into());
        session.speaker_names.insert("b".into(), "Sam".into());
        assert!(hints(&guard).is_empty());
        let session = guard.current_session.as_mut().unwrap();
        session.speaker_names.clear();
        session.segments[1].channel = "microphone".into();
        assert!(hints(&guard).is_empty());
        let rows = &mut guard.current_session.as_mut().unwrap().segments;
        rows[1].channel = "system_audio".into();
        rows[0].timestamp -= Duration::seconds(15);
        assert!(hints(&guard).is_empty());
        let rows = &mut guard.current_session.as_mut().unwrap().segments;
        rows[0].timestamp += Duration::seconds(15);
        rows[0].text = "Launch runs from Friday".into();
        rows[1].text = "to Monday".into();
        assert!(hints(&guard).is_empty());
        for call in ["Move the demo to 2 pm", "Demo runs from 15:00 to 16:00",
            "Move the demo to 3 pm or 4 pm", "培训改到下午三点", "The demo ended at 16:00",
            "Move the training on Friday to 3 pm"] {
            let rows = &mut guard.current_session.as_mut().unwrap().segments;
            rows[0].text.clear();
            rows[1].text = call.into();
            assert!(hints(&guard).is_empty(), "{call}");
        }
    }

    #[test]
    fn explicit_changes_compare_the_proposal_without_reinterpreting_ranges() {
        for (line, old, new) in [
            ("上线日期从1月12日改到1月25日", "1月12日", "1月25日"),
            ("Move the launch from Friday to Monday", "周五", "周一"),
            ("上线从周五推迟到下周一", "Friday", "Monday"),
            ("预算从5万元调整为5.5万元", "50,000元", "55,000元"),
            ("Raise the budget from $40k to $50k", "$40,000", "$50,000"),
        ] {
            let proposal = proposed_change(line).unwrap();
            let markers = extract_markers(&proposal);
            assert!(marker_conflict(&markers, &extract_markers(old)));
            assert!(!marker_conflict(&markers, &extract_markers(new)));
        }
        for line in ["Review runs from Monday to Friday", "Don't move the launch from Friday to Monday",
            "上线窗口从1月12日到1月25日", "Change the slot from Friday to Monday or Tuesday"] {
            assert!(proposed_change(line).is_none());
        }
    }

    #[test]
    fn compare_clock_changes_without_guessing_ranges_or_missing_periods() {
        let approved = extract_markers("Demo on Friday at 14:00");
        for time in ["3pm", "15:30", "上午九点", "下午三点半"] {
            assert!(marker_conflict(&extract_markers(time), &approved), "{time}");
        }
        for time in ["2 pm", "下午两点", "14：00", "two", "2 pm to 4 pm", "上午九点或下午三点"] {
            assert!(!marker_conflict(&extract_markers(time), &approved), "{time}");
        }
        assert_eq!(extract_markers("12:30 pm"), extract_markers("12:30"));
        assert_eq!(extract_markers("12 am"), extract_markers("00:00"));
        assert!(proposed_change("Move the demo from 2 pm to 3 pm or 4 pm").is_none());
    }

    #[test]
    fn equivalent_bilingual_weekdays_do_not_trigger_false_contradiction() {
        let en = extract_markers("Launch stays on Friday");
        let zh = extract_markers("上线时间维持在周五");
        assert!(!marker_conflict(&en, &zh));
        let mon = extract_markers("Let's push launch to Monday");
        assert!(marker_conflict(&mon, &zh));
    }

    #[test]
    fn filters_false_dates_casual_questions_and_non_decision_conflicts() {
        assert!(!extract_markers("Delivery usually takes 3-4 days.").iter().any(|m| m.starts_with("date:")));
        assert!(!extract_markers("Compare phase 1/2 rollout.").iter().any(|m| m.starts_with("date:")));
        assert!(extract_markers("Budget cap is $50,000.").contains("num:$50000"));
        assert_eq!(extract_markers("$50k"), extract_markers("$50,000"));
        assert_eq!(extract_markers("5.5万元"), extract_markers("55,000 元"));
        assert!(!marker_conflict(&extract_markers("5万元"), &extract_markers("$50k")));
        assert!(!marker_conflict(&extract_markers("$50k"), &extract_markers("20%")));
        assert!(extract_markers("改为 1月25日 发布").contains("date:1-25"));
        assert!(!is_open_question("Can you hear me?", &topic_terms("Can you hear me?")));
        assert!(!is_open_question("你听得到吗？", &topic_terms("你听得到吗？")));
        assert!(!is_open_question("What?", &topic_terms("What?")));
        assert!(is_open_question(
            "Who owns vendor onboarding after rollout?",
            &topic_terms("Who owns vendor onboarding after rollout?")
        ));
    }

    #[tokio::test]
    async fn compares_pilot_size_and_retention_against_the_matching_decision() {
        let state = AppState::new(Settings::default());
        let mut guard = state.inner.lock().await;
        let mut session = SessionRecord::new(ModelMode::Local);
        let now = session.started_at + Duration::minutes(2);
        session.segments.push(TranscriptSegment {
            timestamp: now - Duration::seconds(5),
            channel: "system_audio".into(),
            text: String::new(),
            segment_id: "proposal".into(),
        });
        guard.session_phase = SessionPhase::Active;
        guard.current_session = Some(session);
        guard.mounted_context = Some(MountedContext {
            parts: vec![],
            source_ids: vec![],
            in_flight: Default::default(),
            pack_id: "pilot".into(),
            pack_updated_at: "r1".into(),
            title: "Approved brief".into(),
            source_label: "text".into(),
            content: "## Decisions\n- Pilot covers two teams [M1]\n- Data retention is 30 days [M2]\n- 试点两个团队 [M3]\n- 数据保留三十天 [M4]".into(),
            estimated_tokens: 40,
            redacted_count: 0,
            allow_auto_answer: false,
            cloud_consent_destination: None,
        });
        let scope = QuestionScope::current(&guard);
        for (line, source) in [
            ("Expand the pilot from two teams to three teams", "[M1]"),
            ("Extend data retention from 30 days to 90 days", "[M2]"),
            ("试点从两个团队扩大到三个团队", "[M3]"),
            ("数据保留从30天延长到90天", "[M4]"),
            ("Pilot covers 2 teams", ""),
            ("Data retention has a 30-day limit", ""),
            ("数据保留30天", ""),
            ("Data migration takes 90 days", ""),
            ("Support needs three teams", ""),
            ("试点需要 90 天", ""),
        ] {
            guard.current_session.as_mut().unwrap().segments[0].text = line.into();
            let hints = suggestions(&guard, &scope, true, &HashSet::new(), now).unwrap();
            let mut conflicts = hints.iter().filter(|h| h.kind == SuggestionKind::Contradiction);
            if !source.is_empty() {
                let hint = conflicts.next().unwrap_or_else(|| panic!("Missing hint for {line}"));
                assert!(hint.uncertain);
                assert_eq!(hint.call_quote.as_deref(), Some(line));
                assert!(hint.source_quote.as_deref().unwrap().contains(source), "{line}");
            }
            assert!(conflicts.next().is_none(), "{line}");
        }
    }

    #[tokio::test]
    async fn ignores_non_decision_lines_and_caps_project_scan() {
        let state = AppState::new(Settings::default());
        let mut guard = state.inner.lock().await;
        let mut session = SessionRecord::new(ModelMode::Local);
        let now = session.started_at + Duration::minutes(2);
        session.segments.push(TranscriptSegment {
            timestamp: now - Duration::seconds(10),
            channel: "system_audio".into(),
            text: "We could move the alpha pilot to 2027-02-09.".into(),
            segment_id: "seg-a".into(),
        });
        guard.session_phase = SessionPhase::Active;
        guard.current_session = Some(session);
        let mut big_body = String::from("## Notes\n- Alpha pilot originally mentioned 2027-02-01\n```\n## Current decisions\n- Alpha pilot fixed 2027-02-01\n```\n");
        for idx in 0..300 {
            big_body.push_str(&format!("- Filler line {idx}\n"));
        }
        guard.mounted_context = Some(MountedContext {
            parts: vec![],
            source_ids: vec![],
            in_flight: Default::default(),
            pack_id: "p-cap".into(),
            pack_updated_at: "r1".into(),
            title: "Long Notes".into(),
            source_label: "text".into(),
            content: big_body,
            estimated_tokens: 100,
            redacted_count: 0,
            allow_auto_answer: false,
            cloud_consent_destination: None,
        });
        assert!(collect_project_lines(&guard).is_empty());
        guard.mounted_context.as_mut().unwrap().content.push_str("\n## Decisions\nNotes\n=====\n- Outside\n");
        assert!(collect_project_lines(&guard).is_empty());
        guard.mounted_context.as_mut().unwrap().content.push_str("\n## Decisions\n");
        guard.mounted_context.as_mut().unwrap().content.push_str(&"- Sample\n".repeat(250));
        assert_eq!(collect_project_lines(&guard).len(), MAX_PROJECT_LINES_PER_DOC);
        let scope = QuestionScope::current(&guard);
        let items = suggestions(&guard, &scope, true, &HashSet::new(), now).unwrap();
        assert!(items.iter().all(|s| s.kind != SuggestionKind::Contradiction));
        guard.mounted_context.as_mut().unwrap().content =
            "## Current decisions\n- Alpha pilot on Friday, budget $50,000".into();
        guard.current_session.as_mut().unwrap().segments[0].text =
            "Change to Friday for the Alpha pilot, budget $50k".into();
        assert!(suggestions(&guard, &scope, true, &HashSet::new(), now).unwrap().is_empty());
        guard.mounted_context.as_mut().unwrap().content = "## 当前决定\n- 产品上线周五".into();
        guard.current_session.as_mut().unwrap().segments[0].text = "产品上线改到周一".into();
        let hints = suggestions(&guard, &scope, true, &HashSet::new(), now).unwrap();
        assert_eq!(hints[0].kind, SuggestionKind::Contradiction);
    }
}
