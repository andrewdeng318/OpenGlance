//! Short local excerpts for the overlay. No archive, inference or outbound requests.
use super::QuestionScope;
use crate::state::{MountedContext, RuntimeInner, SessionPhase};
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

pub(super) fn clip(text: &str) -> String {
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

// Spoken offers and task cues are candidates only. Attached checklists use
// their own status and heading rules, even when a line is phrased as a question.
fn spoken_action(text: &str) -> bool {
    if closed(text) {
        return false;
    }
    if !action(text) {
        return super::lookup::promise(text);
    }
    let lower = text.to_ascii_lowercase().replace('’', "'");
    !super::should_auto_answer(text)
        && ![
            "will not ", "won't ", "don't need to ", "do not need to ", "no need to ",
            "不需要", "无需", "不用", "不负责", "不会负责", "不会跟进", "不再跟进",
        ]
        .iter()
        .any(|term| lower.contains(term))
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

fn project_lines(body: &str, series: bool, tasks: bool) -> impl Iterator<Item = (usize, &str)> {
    let mut open = false;
    body.lines().enumerate().filter_map(move |(index, raw)| {
        let line = raw.trim();
        if line.starts_with('#') {
            open = is_open_heading(line);
            return None;
        }
        if line.is_empty() || (!series && closed(line)) || (series && !line.starts_with("- ")) {
            return None;
        }
        if tasks && !(if series { open } else { action(line) }) {
            return None;
        }
        Some((index + 1, line))
    })
}

static GROUPS: std::sync::LazyLock<Vec<Vec<&str>>> = std::sync::LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../src/lib/evidence-concepts.json"))
        .expect("valid built-in meeting vocabulary")
});

struct ExcerptTerms {
    words: BTreeSet<String>,
    concepts: BTreeSet<usize>,
}

impl ExcerptTerms {
    fn from_text(text: &str) -> Self {
        let words = topic_terms(text);
        let lower = text.to_ascii_lowercase();
        let matches = |term: &&str| {
            if !term.is_ascii() {
                return text.contains(*term);
            }
            if term.bytes().all(|b| b.is_ascii_alphanumeric()) {
                return words.contains(*term);
            }
            lower.match_indices(*term).any(|(i, _)| {
                let word = |c: char| c.is_ascii_alphanumeric();
                !lower[..i].ends_with(word) && !lower[i + term.len()..].starts_with(word)
            })
        };
        let concepts = GROUPS.iter().enumerate()
            .filter_map(|(i, group)| group.iter().any(matches).then_some(i))
            .collect();
        Self { words, concepts }
    }

    fn hint_subjects(&self) -> BTreeSet<usize> {
        // A date, change verb or approval alone cannot identify the work being discussed.
        self.concepts.iter().copied().filter(|&i| {
            matches!(GROUPS[i].first(), Some(&"pilot" | &"release" | &"budget"))
        }).collect()
    }

    fn score(&self, other: &Self) -> usize {
        // Match project search's two-to-one weight for shared concepts over literal terms.
        self.concepts.intersection(&other.concepts).count() * 2
            + overlap_score(&self.words, &other.words)
    }
}

// Multi-source mounts also have a joined copy. Always cite the individual part.
fn attachments(mount: &MountedContext) -> impl Iterator<Item = (&str, &str, bool)> {
    let direct =
        mount
            .parts
            .is_empty()
            .then_some((mount.title.as_str(), mount.content.as_str(), false));
    direct.into_iter().chain(mount.parts.iter().map(|p| {
        (
            p.title.as_str(),
            p.content.as_str(),
            p.source_kind == "series",
        )
    }))
}

// A lookup may cite completed work. Rank visible passages and keep one excerpt per line.
pub(super) fn passages(mount: &MountedContext, topic: &str) -> Vec<String> {
    let rows = attachments(mount).flat_map(|(title, body, series)| {
        let title = clip(title);
        body.lines()
            .enumerate()
            .map(|(i, line)| (i + 1, line.trim()))
            .filter(move |(_, line)| !line.is_empty() && (!series || line.starts_with("- ")))
            .take(MAX_PROJECT_LINES_PER_DOC)
            .map(move |(number, line)| (format!("{title} · L{number}"), line))
    });
    rank_passages(topic, rows)
        .into_iter()
        .map(|(reference, text)| format!("{reference}\n{text}"))
        .collect()
}

// Keep source metadata separate until the display excerpt is chosen.
pub(super) fn rank_passages<T, S: AsRef<str>>(
    topic: &str,
    rows: impl Iterator<Item = (T, S)>,
) -> Vec<(T, String)> {
    if topic.is_empty() {
        return rows.take(3).map(|(source, line)| (source, clip(line.as_ref()))).collect();
    }
    let query = ExcerptTerms::from_text(topic);
    let literal = topic.to_lowercase();
    let mut ranked = Vec::new();
    for (reference, line) in rows {
        let clean = crate::context::redact_secrets(line.as_ref()).0;
        // Overlap windows so a term crossing the display boundary is still visible.
        let mut best = None;
        for (start, _) in clean.char_indices().step_by(160) {
            let tail = &clean[start..];
            let end = tail.char_indices().nth(220).map_or(tail.len(), |(i, _)| i);
            let text = &tail[..end];
            let lower = text.to_lowercase();
            let word = |c: char| c.is_ascii_alphanumeric();
            let exact = lower.match_indices(&literal).any(|(i, _)| {
                (!literal.starts_with(word) || !lower[..i].ends_with(word))
                    && (!literal.ends_with(word) || !lower[i + literal.len()..].starts_with(word))
            });
            let score = (exact, query.score(&ExcerptTerms::from_text(text)));
            if score > (false, 0) && best.as_ref().is_none_or(|(prior, _)| score > *prior) {
                let before = if start == 0 { "" } else { "…" };
                let after = if end == tail.len() { "" } else { "…" };
                best = Some((score, format!("{before}{text}{after}")));
            }
            if end == tail.len() {
                break;
            }
        }
        if let Some((score, text)) = best {
            ranked.push((std::cmp::Reverse(score), (reference, text)));
        }
    }
    ranked.sort_by_key(|row| row.0);
    ranked.into_iter().take(3).map(|(_, row)| row).collect()
}

fn project_cues(mount: &MountedContext, tasks: bool, caption: Option<&str>) -> Vec<Cue> {
    let terms = caption.filter(|_| !tasks).map(ExcerptTerms::from_text);
    let limit = if tasks { 3 } else { 1 };
    let full_score = terms.as_ref().map_or(0, |q| q.score(q));
    let mut best = 0;
    let mut rows = Vec::new();
    for (title, body, series) in attachments(mount) {
        for (number, line) in project_lines(body, series, tasks).take(MAX_PROJECT_LINES_PER_DOC) {
            let quote = clip(line);
            if let Some(query) = &terms {
                // Only match words the user can verify in the displayed excerpt.
                let score = query.score(&ExcerptTerms::from_text(&quote));
                if score <= best {
                    continue;
                }
                best = score;
                rows.clear();
            }
            let reference = if tasks {
                clip(title)
            } else {
                format!("{} · L{number}", clip(title))
            };
            rows.push(Cue { project: true, reference, quote });
            if rows.len() == limit && best == full_score {
                return rows;
            }
        }
    }
    rows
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
            if tasks && !spoken_action(&row.text) {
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
        let caption = out.first().map(|row| row.quote.as_str());
        out.extend(project_cues(mount, tasks, caption));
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
    subjects: BTreeSet<usize>,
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

fn extract_markers(text: &str) -> BTreeSet<String> {
    let lower = text.to_lowercase();
    let mut out = BTreeSet::new();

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

fn is_objection(text: &str) -> bool {
    if [
        "no blocker", "no risk", "no concern", "no objection", "not blocked",
        "unblocked", "not worried", "not concerned", "not too expensive",
        "can't hear", "cannot hear", "can't see your screen", "cannot see your screen",
        "没风险", "没有风险", "无风险", "没有顾虑", "没有障碍", "不用担心", "不担心",
        "不反对", "没有受阻", "没有卡住", "没有超预算", "声音不行",
    ]
    .iter()
    .any(|term| text.contains(term))
    {
        return false;
    }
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
        "i disagree",
        "we disagree",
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
    .any(|term| text.contains(term))
}

pub(super) fn spoken_risk(text: &str) -> bool {
    let lower = text.to_ascii_lowercase().replace('’', "'");
    // A reassurance can be followed by a separate concern in the same turn.
    lower
        .split(['.', '。', '!', '！', '?', '？', ';', '；', ',', '，'])
        .flat_map(|part| part.split(" but "))
        .flat_map(|part| part.split('但'))
        .any(is_objection)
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

// Read newest first, before filtering by speaker. Only standalone pauses
// can separate a question from the next turn. Keep the original reply source.
#[derive(Default)]
pub(super) struct ReplyWindow<'a> {
    next: Option<super::lookup::Turn<'a>>,
    skipped: u8,
}

impl<'a> ReplyWindow<'a> {
    pub(super) fn observe(&mut self, turn: &super::lookup::Turn<'a>) -> Option<super::lookup::Turn<'a>> {
        let text = turn.text;
        if self.skipped < 2 && text.len() <= 48 && !text.contains(['?', '？'])
            && matches!(super::question_key(text).as_str(),
                "um" | "uh" | "hmm" | "let me check" | "one moment" | "just a second"
                | "嗯" | "呃" | "稍等" | "等一下" | "我看一下" | "我查一下")
        {
            self.skipped += 1;
            return None;
        }
        self.skipped = 0;
        self.next.replace(turn.clone())
    }
}

pub(super) fn has_reply(question: &str, reply: &str) -> bool {
    if !super::should_auto_answer(question) || super::should_auto_answer(reply) {
        return false;
    }
    let q = super::question_key(question);
    let a = super::question_key(reply);
    let asks = |terms: &[&str]| terms.iter().any(|word| q.contains(word));
    if a.is_empty() || [
        "not sure", "don't know", "don’t know", "not yet", "maybe", "might ", "probably",
        "depends", "let me", "check", "pending", "tentative", "i think", "unsure",
        "不确定", "不知道", "不清楚", "再确认", "还没", "没定", "待定", "可能", "大概", "也许",
    ].iter().any(|word| a.contains(word)) {
        return false;
    }

    // A bare yes or no cannot answer who, when or how much.
    let polar = ["is ", "are ", "do ", "did ", "does ", "has ", "have ", "can ", "will ", "should "]
        .iter().any(|prefix| q.starts_with(prefix)) || q.ends_with('吗') || q.contains("是否");
    if polar {
        return matches!(a.as_str(), "yes" | "no" | "confirmed" | "yes, we can" | "no, we can't"
            | "是的" | "不是" | "可以" | "不可以" | "没问题" | "已确认");
    }
    let same_topic = || {
        let left = ExcerptTerms::from_text(&q);
        let right = ExcerptTerms::from_text(&a);
        let subjects = left.hint_subjects();
        if subjects.is_empty() {
            !left.words.is_disjoint(&right.words)
        } else {
            subjects.is_subset(&right.hint_subjects())
        }
    };
    if asks(&["who ", "谁"]) {
        return (a.starts_with("i will own ") || a.starts_with("i'll own ")
            || a.starts_with("我来负责") || a.starts_with("我负责")) && same_topic();
    }
    let dated = extract_markers(&a).iter().any(|marker| {
        marker.starts_with("date:") || marker.starts_with("wd:") || marker.starts_with("rel:")
    });
    if asks(&["when ", "what date", "which day", "什么时候", "何时", "哪天", "几号"]) {
        // A standalone weekday is a common complete answer.
        let day = a.strip_prefix("next ").or_else(|| a.strip_prefix('下')).unwrap_or(&a);
        return dated && (same_topic() || matches!(day, "monday" | "tuesday" | "wednesday"
            | "thursday" | "friday" | "saturday" | "sunday" | "tomorrow" | "明天"
            | "周一" | "周二" | "周三" | "周四" | "周五" | "周六" | "周日"));
    }
    if asks(&["how many ", "how much ", "多少"]) {
        let quantity = a.contains(|c: char| c.is_ascii_digit())
            || a.contains(['十', '百', '千', '万', '亿']);
        let bare = a.trim_start_matches(['$', '¥', '￥']).trim_end_matches(['元', '人']);
        return quantity && !dated && (same_topic() || bare.chars().all(|c| c.is_ascii_digit()));
    }
    false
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
            let terms = ExcerptTerms::from_text(raw);
            out.push(ProjectLine {
                title: clip(title),
                markers: extract_markers(raw),
                subjects: terms.hint_subjects(),
                terms: terms.words,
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

// A vocabulary match can suggest a source only when a single line covers
// the whole subject. Prefer the existing literal matches whenever available.
fn related_line<'a>(
    caption: &str,
    project: &'a [ProjectLine],
    eligible: impl Fn(&ProjectLine) -> bool,
) -> Option<&'a ProjectLine> {
    let subjects = ExcerptTerms::from_text(caption).hint_subjects();
    if subjects.is_empty() {
        return None;
    }
    let mut matches = project.iter().filter(|p| subjects.is_subset(&p.subjects) && eligible(p));
    let first = matches.next()?;
    matches.next().is_none().then_some(first)
}

fn marker_conflict(call: &BTreeSet<String>, src: &BTreeSet<String>) -> bool {
    if call.is_empty() || src.is_empty() {
        return false;
    }
    // Compare only within matching marker families (date/wd/rel/num) to avoid spurious mismatches.
    for family in ["date:", "wd:", "rel:", "num:", "pct:"] {
        let c_fam: BTreeSet<_> = call.iter().filter(|m| m.starts_with(family)).collect();
        let s_fam: BTreeSet<_> = src.iter().filter(|m| m.starts_with(family)).collect();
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

        for row in &recent {
            let call_quote = clip(&row.text);
            let elapsed = (row.timestamp - session.started_at).num_seconds().max(0);
            let call_ref = format!("{:02}:{:02}", elapsed / 60, elapsed % 60);
            let call_terms = topic_terms(&row.text);
            let call_markers = extract_markers(&row.text);

            // 1. Possible contradiction against an approved decision line only.
            if !call_markers.is_empty() {
                let matched = project
                    .iter()
                    .filter(|p| p.decision)
                    .filter_map(|p| {
                        let score = overlap_score(&call_terms, &p.terms);
                        if score == 0 || !marker_conflict(&call_markers, &p.markers) {
                            return None;
                        }
                        Some((score, p))
                    })
                    .max_by_key(|(score, _)| *score);
                let source = matched.map(|(_, p)| p).or_else(|| {
                    related_line(&row.text, &project, |p| p.decision)
                        .filter(|p| marker_conflict(&call_markers, &p.markers))
                });
                if let Some(src) = source {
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
                }
            }

            // 2. Objection or risk prompt, citing matching approved source or marking uncertainty.
            if spoken_risk(&row.text) {
                let matched = project
                    .iter()
                    .filter_map(|p| {
                        let score = overlap_score(&call_terms, &p.terms);
                        (score > 0).then_some((score + (p.decision as usize) * 2, p))
                    })
                    .max_by_key(|(score, _)| *score);
                let strong = matched.is_some_and(|(score, p)| p.decision && score >= 4);
                let matched = matched.map(|(_, p)| p)
                    .or_else(|| related_line(&row.text, &project, |_| true));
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
        let rows = recent.iter().map(|segment| {
            let elapsed = (segment.timestamp - session.started_at).num_seconds().max(0);
            let reference = format!("{:02}:{:02}", elapsed / 60, elapsed % 60);
            super::lookup::Turn::live(session, segment, reference)
        });
        let mut replies = ReplyWindow::default();
        for (row, parts, question) in super::lookup::question_turns(rows, true) {
            let reply = replies.observe(&row);
            let call_terms = topic_terms(&question);
            let flagged = |text: &str| flagged_quotes.contains(&clip(text).to_lowercase());
            if flagged(row.text)
                || parts.iter().any(|part| flagged(part.text))
                || !is_open_question(&question, &call_terms)
                || reply.is_some_and(|answer| answer.responds_to(&row, &question))
            {
                continue;
            }
            let (call_ref, call_quote, start) = if let Some(first) = parts.first() {
                let sources = parts.iter().chain([&row]);
                let refs = sources.clone().map(|part| part.reference.as_str()).collect::<Vec<_>>();
                let words = sources.map(|part| part.text.trim()).collect::<Vec<_>>();
                (refs.join(" + "), clip(&words.join(" ")), first.millis)
            } else {
                (row.reference, clip(row.text), row.millis)
            };
            let matched = project
                .iter()
                .filter_map(|p| {
                    let score = overlap_score(&call_terms, &p.terms);
                    (score > 0).then_some((score + (p.open as usize) * 2, p))
                })
                .max_by_key(|(score, _)| *score)
                .map(|(_, p)| p);
            let uncertain = matched.is_none();
            let matched = matched.or_else(|| related_line(&question, &project, |_| true));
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
                    expires_at: Some(start + 300_000),
                    kind: SuggestionKind::OpenQuestion,
                    call_ref: Some(call_ref),
                    call_quote: Some(call_quote),
                    source_ref: matched.map(|p| p.title.clone()),
                    source_quote: matched.map(|p| p.quote.clone()),
                    uncertain,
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
            (11, "I’ll send the pilot budget."),
            (10, "我来整理试点反馈。"),
            (9, "Who will send it?"),
            (8, "谁负责预算？"),
            (7, "I will not send it."),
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
        assert_eq!(both.len(), 4);
        assert_eq!(both[0].quote, "我来整理试点反馈。");
        assert_eq!(both[1].quote, "I’ll send the pilot budget.");
        assert_eq!(both[2].reference, "09:48");
        assert_eq!(both[3].reference, "Plan r3");
        let tasks = cues(&guard, &scope, false, true, now).unwrap();
        assert_eq!(tasks.len(), 1);
        assert_eq!(tasks[0].quote, "- [ ] Review changes");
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

    #[tokio::test]
    async fn next_question_matches_visible_evidence_across_selected_materials() {
        use crate::meeting::{Attachment, assemble};
        use crate::state::ContextPack;

        let state = AppState::new(Settings::default());
        let mut guard = state.inner.lock().await;
        let mut session = SessionRecord::new(ModelMode::Local);
        let now = session.started_at + Duration::seconds(45);
        session.segments.push(TranscriptSegment {
            timestamp: now,
            channel: "system_audio".into(),
            text: "What is the pilot budget?".into(),
            segment_id: "1".into(),
        });
        guard.current_session = Some(session);
        guard.session_phase = SessionPhase::Active;
        let pack = |title: &str, kind: &str, content: &str| ContextPack {
            id: title.into(),
            title: title.into(),
            source_kind: kind.into(),
            source_label: "Test".into(),
            content: content.into(),
            redacted_count: 0,
            estimated_tokens: 20,
            over_budget: false,
            updated_at: "v1".into(),
        };
        let packs = [
            pack("Excluded", "text", "Pilot budget is confidential"),
            pack("Travel", "text", "Meet at the station\nPilot travel plan"),
            pack("Brief", "series", "## Decisions\n- Pilot budget is $45k [M1]\n- 试点预算为三万元 [M2]"),
        ];
        let selected = packs[1..]
            .iter()
            .map(|p| Attachment { id: p.id.clone(), updated_at: p.updated_at.clone() })
            .collect();
        guard.mounted_context = assemble(selected, &packs, false, None).unwrap();
        let scope = QuestionScope::current(&guard);
        let rows = cues(&guard, &scope, true, false, now).unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].reference, "00:45");
        assert_eq!(rows[1].quote, "- Pilot budget is $45k [M1]");
        assert_eq!(rows[1].reference, "Brief · L2");
        let off = cues(&guard, &scope, false, false, now).unwrap();
        assert_eq!(off.len(), 1);
        assert_eq!(off[0].quote, "Meet at the station");

        guard.current_session.as_mut().unwrap().segments[0].text = "试点预算是多少？".into();
        let rows = cues(&guard, &scope, true, false, now).unwrap();
        assert_eq!(rows[1].reference, "Brief · L3");
        assert_eq!(rows[1].quote, "- 试点预算为三万元 [M2]");
        // A partial match in the spoken language must not hide a more relevant bilingual match.
        guard.mounted_context.as_mut().unwrap().parts[1].content =
            "## Decisions\n- Pilot budget is $45k [M1]".into();
        let scope = QuestionScope::current(&guard);
        let rows = cues(&guard, &scope, true, false, now).unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[1].quote, "- Pilot budget is $45k [M1]");

        guard.mounted_context.as_mut().unwrap().parts[1].content =
            "## Decisions\n- 试点预算为三万元 [M2]".into();
        let scope = QuestionScope::current(&guard);
        guard.current_session.as_mut().unwrap().segments[0].text = "What is the pilot budget?".into();
        let rows = cues(&guard, &scope, true, false, now).unwrap();
        assert_eq!(rows[1].quote, "- 试点预算为三万元 [M2]");

        guard.current_session.as_mut().unwrap().segments[0].text = "Where is the warehouse?".into();
        let rows = cues(&guard, &scope, true, false, now).unwrap();
        assert_eq!(rows.len(), 1);
        assert!(!rows[0].project);
    }

    #[test]
    fn project_tasks_exclude_decisions_and_keep_approved_source_markers() {
        let body = "## Current decisions\n- Need to exclude [M1]\n## Open work and questions\n- Demo not done [M2]";
        let lines: Vec<_> = project_lines(body, true, true).collect();
        assert_eq!(lines, [(4, "- Demo not done [M2]")]);
    }

    #[tokio::test]
    async fn bilingual_hints_keep_original_quotes_and_require_a_matching_topic() {
        let state = AppState::new(Settings::default());
        let mut guard = state.inner.lock().await;
        let mut session = SessionRecord::new(ModelMode::Local);
        let now = session.started_at + Duration::minutes(1);
        session.segments.push(TranscriptSegment {
            timestamp: now - Duration::seconds(2),
            channel: "system_audio".into(),
            text: String::new(),
            segment_id: "example".into(),
        });
        guard.session_phase = SessionPhase::Active;
        guard.current_session = Some(session);
        guard.mounted_context = Some(MountedContext {
            parts: vec![],
            source_ids: vec![],
            in_flight: Default::default(),
            pack_id: "p1".into(),
            pack_updated_at: "r1".into(),
            title: "Brief".into(),
            source_label: "text".into(),
            content: "## Decisions\n- Launch scheduled for 2027-01-12 [M1]\n## 待办与待确认问题\n- 核对试点预算 [M2]\n- 确认差旅预算 [M3]".into(),
            estimated_tokens: 40,
            redacted_count: 0,
            allow_auto_answer: false,
            cloud_consent_destination: None,
        });
        let scope = QuestionScope::current(&guard);
        for (caption, expected) in [
            ("上线改到 2027-01-25", Some("- Launch scheduled for 2027-01-12 [M1]")),
            ("Who will check the pilot budget?", Some("- 核对试点预算 [M2]")),
            ("I am worried about the pilot budget.", Some("- 核对试点预算 [M2]")),
            ("确认培训日期改到 2027-02-10", None),
            ("上线日期是 2027-01-12", None),
            ("Who will check the budget?", None),
        ] {
            guard.current_session.as_mut().unwrap().segments[0].text = caption.into();
            let hints = suggestions(&guard, &scope, true, &HashSet::new(), now).unwrap();
            let hit = hints.iter().find(|h| h.call_quote.as_deref() == Some(caption));
            assert_eq!(hit.and_then(|h| h.source_quote.as_deref()), expected, "{caption}");
            if let Some(hit) = hit {
                assert_eq!(hit.source_ref.as_deref(), expected.map(|_| "Brief"));
                assert!(hit.uncertain);
            }
        }
    }

    #[test]
    fn only_direct_replies_hide_question_candidates() {
        assert!(has_reply("When will we launch?", "Next Friday."));
        assert!(has_reply("试点预算是多少？", "试点预算定为五万元。"));
        assert!(has_reply("Who owns the pilot?", "I'll own the pilot."));
        assert!(has_reply("Can we run the pilot?", "Yes."));
        assert!(has_reply("可以提前上线吗？", "不可以。"));
        assert!(!has_reply("试点什么时候开始？", "试点可能下周五开始。"));
        assert!(!has_reply("When is the launch?", "The budget was approved on Friday."));
        assert!(!has_reply("Who approves the pilot?", "The pilot is approved."));
        assert!(!has_reply("When will we launch?", "Friday?"));
        assert!(!has_reply("How much is the budget?", "I'll check the budget on Friday."));
    }

    #[tokio::test]
    async fn request_response_clears_a_question_hint_only_after_a_direct_reply() {
        let state = AppState::new(Settings::default());
        let mut guard = state.inner.lock().await;
        let mut session = SessionRecord::new(ModelMode::Cloud);
        let start = session.started_at;
        for (sec, name, text) in [(1, "Sam", "Could you send the pilot quote?"), (5, "Lee", "I'll send it.")] {
            session.speaker_names.insert(sec.to_string(), name.into());
            session.segments.push(TranscriptSegment {
                timestamp: start + Duration::seconds(sec), channel: "system_audio".into(),
                text: text.into(), segment_id: sec.to_string(),
            });
        }
        guard.session_phase = SessionPhase::Active;
        guard.current_session = Some(session);
        let scope = QuestionScope::current(&guard);
        let open = |sec| suggestions(&guard, &scope, true, &HashSet::new(), start + Duration::seconds(sec))
            .unwrap().iter().any(|hint| hint.kind == SuggestionKind::OpenQuestion);
        assert!(open(3));
        assert!(!open(7));
    }

    #[tokio::test]
    async fn split_question_hint_clears_on_the_same_answer_as_lookup() {
        let state = AppState::new(Settings::default());
        let mut guard = state.inner.lock().await;
        let mut session = SessionRecord::new(ModelMode::Local);
        let start = session.started_at;
        for (sec, name, text) in [
            (1, "Sam", "How many,"),
            (3, "Sam", "pilot seats are left?"),
            (4, "Lee", "Let me check."),
            (6, "Lee", "12"),
        ] {
            session.speaker_names.insert(sec.to_string(), name.into());
            session.segments.push(TranscriptSegment {
                timestamp: start + Duration::seconds(sec),
                channel: "system_audio".into(),
                text: text.into(),
                segment_id: sec.to_string(),
            });
        }
        guard.session_phase = SessionPhase::Active;
        guard.current_session = Some(session);
        let scope = QuestionScope::current(&guard);
        let hints = |sec| {
            suggestions(&guard, &scope, true, &HashSet::new(), start + Duration::seconds(sec)).unwrap()
        };
        assert!(hints(7).is_empty());
        let pending = hints(5);
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0].kind, SuggestionKind::OpenQuestion);
        assert_eq!(pending[0].call_ref.as_deref(), Some("00:01 + 00:03"));
        assert_eq!(pending[0].call_quote.as_deref(), Some("How many, pilot seats are left?"));

        let session = guard.current_session.as_mut().unwrap();
        let turns = &mut session.segments;
        let mut middle = turns[1].clone();
        middle.timestamp = start + Duration::seconds(2);
        middle.text = "pilot seats".into();
        middle.segment_id = "2".into();
        turns[1].text = "are left?".into();
        turns.insert(1, middle);
        session.speaker_names.insert("2".into(), "Sam".into());
        let hints = |sec| {
            suggestions(&guard, &scope, true, &HashSet::new(), start + Duration::seconds(sec)).unwrap()
        };
        let pending = hints(5);
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0].call_ref.as_deref(), Some("00:01 + 00:02 + 00:03"));
        assert_eq!(pending[0].call_quote.as_deref(), Some("How many, pilot seats are left?"));
        assert!(hints(7).is_empty());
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
            (10, "5", "When will the pilot start?"),
            (8, "pause", "Let me check."),
            (5, "6", "The pilot starts next Friday."),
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
        assert!(open_items.iter().any(|item| item.call_quote.as_deref() == Some("Who will own onboarding after rollout?")));
        assert!(!open_items.iter().any(|item| item.call_quote.as_deref() == Some("When will the pilot start?")));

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
