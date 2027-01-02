//! Explicit local search. Keep the current call and attached materials separate.
use super::live_cues::{ReplyWindow, clip, has_reply, passages, rank_passages};
use super::{AiRequestStatus, AnswerRecord, SessionPhase, Utc, Uuid};
use crate::state::{Language, RuntimeInner, SessionRecord};
use std::borrow::Cow;

#[derive(Debug, PartialEq)]
pub(crate) enum Query<'a> {
    Materials(&'a str),
    Transcript(&'a str, Speech),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Speech {
    Any,
    Speakers,
    Questions,
    Replies,
    Unanswered,
    Requests,
    Promises,
    Decisions,
    Risks,
    WrapUp,
}

pub(crate) fn topic(question: &str) -> Option<Query<'_>> {
    let command = question.strip_prefix(['/', '／'])?;
    for (en, zh) in [
        ("find", "查资料"),
        ("recall", "查发言"),
        ("speakers", "发言人"),
        ("questions", "查问题"),
        ("replies", "查问答"),
        ("unanswered", "查漏答"),
        ("wrapup", "收尾"),
        ("risks", "查风险"),
        ("requests", "查请求"),
        ("promises", "查承诺"),
        ("decisions", "查决定"),
        ("decisions", "查决策"),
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
                return Some(Query::Transcript("", Speech::Any));
            }
            tail
        } else {
            continue;
        };
        let text = rest.trim_start_matches([':', '：']).trim();
        return Some(match en {
            "find" => Query::Materials(text),
            "speakers" => Query::Transcript(text, Speech::Speakers),
            "wrapup" => Query::Transcript(text, Speech::WrapUp),
            "risks" => Query::Transcript(text, Speech::Risks),
            "questions" => Query::Transcript(text, Speech::Questions),
            "replies" => Query::Transcript(text, Speech::Replies),
            "unanswered" => Query::Transcript(text, Speech::Unanswered),
            "requests" => Query::Transcript(text, Speech::Requests),
            "promises" => Query::Transcript(text, Speech::Promises),
            "decisions" => Query::Transcript(text, Speech::Decisions),
            _ => Query::Transcript(text, Speech::Any),
        });
    }
    None
}

impl Speech {
    pub(crate) fn notice(self, zh: bool) -> Option<&'static str> {
        match (self, zh) {
            (Self::Speakers, true) => Some("占比按匹配的转写条数计算，包含未署名片段。提问和漏答为估算，请核对原话。"),
            (Self::Speakers, false) => {
                Some("Shares count matching turns, including unlabeled speech. Check the suggested questions and possible gaps against the transcript.")
            }
            (Self::Risks, true) => Some("可能的风险或异议，请核对原话和后续进展。"),
            (Self::Risks, false) => {
                Some("Possible risks or objections. Check whether later turns addressed them.")
            }
            (Self::Replies, true) => Some("以下问答可能相关，请核对提问和回答的原话。"),
            (Self::Replies, false) => Some("Possible matches. Verify each question and reply."),
            (Self::WrapUp, true) => Some("请核对原话和后续变更。漏答判断最多跳过两句停顿语。"),
            (Self::WrapUp, false) => {
                Some("Check later changes and replies. The reply check skips up to two brief pauses.")
            }
            (Self::Unanswered, true) => {
                Some("可能漏答的问题。检查时最多跳过两句停顿语，请核对后续发言。")
            }
            (Self::Unanswered, false) => {
                Some("Possibly unanswered. Up to two brief pauses were skipped. Verify later replies.")
            }
            (Self::Requests, true) => Some("可能的跟进请求和回应。回应可能是拒绝，请核对谁实际接手。"),
            (Self::Requests, false) => Some("Possible requests and replies. A reply may decline the work. Verify who accepted it."),
            (Self::Promises, true) => Some("可能的承诺，请核对原话和后续变更。"),
            (Self::Promises, false) => {
                Some("Possible commitments. Check the original turns and any later changes.")
            }
            (Self::Decisions, true) => Some("可能的决定，请核对原话和后续变更。"),
            (Self::Decisions, false) => {
                Some("Possible decisions. Check the original turns and any later changes.")
            }
            _ => None,
        }
    }
}

// An explicit agreement may have been superseded. Never promote it to a brief.
fn decision(text: &str) -> bool {
    if super::should_auto_answer(text) {
        return false;
    }
    let lower = text.to_ascii_lowercase().replace('’', "'");
    lower.split(['.', '。', '!', '！', ';', '；']).any(|part| {
        let clause = part.trim();
        if [
            "if ",
            "unless ",
            "pending",
            "undecided",
            "not final",
            "subject to ",
            "not yet",
            "haven't ",
            "还没",
            "尚未",
            "没有决定",
            "决定不了",
            "未决定",
            "暂未",
            "如果",
            "假如",
            "建议",
            "待定",
            "可能",
            "尚待",
            "还需",
        ]
        .iter()
        .any(|w| clause.contains(w))
        {
            return false;
        }
        let statement = ["okay, ", "so, ", "好的，", "好，"]
            .iter()
            .find_map(|prefix| clause.strip_prefix(prefix))
            .unwrap_or(clause);
        [
            "we decided ",
            "we've decided ",
            "we agreed ",
            "we've agreed ",
            "we approved ",
            "the team agreed ",
            "the team decided ",
            "the team approved ",
            "the decision is ",
            "我们决定",
            "我们已决定",
            "大家一致同意",
            "最终决定",
            "决定采用",
            "决定将",
            "确定采用",
            "我们同意",
            "我们批准",
            "就这么定",
            "那就定在",
        ]
        .iter()
        .any(|prefix| statement.starts_with(prefix))
            || [
                " is approved",
                " was approved",
                " has been approved",
                " is confirmed",
                "已获批准",
                "已经批准",
                "已批准",
                "正式获批",
                "已敲定",
                "正式通过",
            ]
            .iter()
            .any(|suffix| statement.ends_with(suffix))
    })
}

// Look for a first-person offer to act. Quoting it never assigns work or infers progress.
pub(super) fn promise(text: &str) -> bool {
    if text.contains(['?', '？']) || super::should_auto_answer(text) {
        return false;
    }
    let lower = text.to_ascii_lowercase().replace('’', "'");
    lower
        .split(['.', '。', '!', '！', ';', '；', ',', '，'])
        .any(|part| promise_clause(part.trim()))
}

fn work_verb(words: &str) -> bool {
    const VERBS: &[&str] = &[
        "send", "share", "deliver", "prepare", "draft", "write", "review", "check", "confirm",
        "update", "finish", "schedule", "arrange", "follow", "handle", "take", "submit", "contact",
        "test", "fix", "email", "provide", "upload",
    ];
    words.split_whitespace().next().is_some_and(|verb| VERBS.contains(&verb))
}

fn promise_clause(clause: &str) -> bool {
    for prefix in [
        "i will ",
        "i'll ",
        "we will ",
        "we'll ",
        "i commit to ",
        "we commit to ",
    ] {
        if let Some(rest) = clause.strip_prefix(prefix) {
            return work_verb(rest);
        }
    }
    let Some(rest) = [
        "我会",
        "我们会",
        "我来",
        "我们来",
        "我负责",
        "我这边会",
        "我将",
        "我们将",
    ]
    .iter()
    .find_map(|prefix| clause.strip_prefix(prefix)) else {
        return false;
    };
    chinese_work(rest, clause.starts_with("我负责"))
}

fn chinese_work(rest: &str, responsible: bool) -> bool {
    if rest.is_empty()
        || ["不", "没法", "无法", "可能", "取消", "如果", "无需", "勿", "别再", "先别"]
            .iter()
            .any(|w| rest.contains(w))
    {
        return false;
    }
    responsible
        || rest.starts_with('发')
        || [
            "负责", "跟进", "发送", "发给", "发出", "提供", "分享", "提交", "交付", "准备", "整理",
            "核对", "确认", "更新", "完成", "安排", "联系", "测试", "修复", "发我", "发报价", "发一下", "上传",
        ]
        .iter()
        .any(|w| rest.contains(w))
}

// A request is evidence of what was asked, even if the next speaker declined.
fn work_request(text: &str) -> bool {
    let lower = super::question_key(text);
    if super::small_talk(&lower) {
        return false;
    }
    lower.split(['.', '。', '!', '！', '?', '？', ';', '；', ',', '，']).any(|part| {
        let clause = part.trim();
        if let Some(rest) = ["please ", "can you ", "could you ", "would you ", "will you "]
            .iter().find_map(|prefix| clause.strip_prefix(prefix))
        {
            let words = rest.strip_prefix("please ").unwrap_or(rest);
            return work_verb(words)
                && !matches!(words, "share your screen" | "check your microphone" | "test your mic");
        }
        let Some(rest) = ["麻烦", "请", "能不能", "能否", "可以帮", "能帮"]
            .iter().find_map(|prefix| clause.strip_prefix(prefix))
        else {
            return false;
        };
        !rest.starts_with('问')
            && !["别", "屏幕", "麦克风"].iter().any(|word| rest.contains(word))
            && chinese_work(rest, false)
    })
}

// An adjacent response can decline a request. Never classify it as task ownership.
fn work_response(request: &str, reply: &str) -> bool {
    if reply.contains(['?', '？']) || super::should_auto_answer(reply) {
        return false;
    }
    let answer = super::question_key(reply).replace('’', "'");
    if matches!(answer.as_str(),
        "yes" | "no" | "i can" | "i can't" | "i cannot" | "i can't take this on"
        | "i cannot take this on" | "no, i can't" | "i'll take it" | "i'll handle it" | "i'll do it"
        | "i will do it" | "i'm on it" | "yes, we can" | "no, we can't" | "confirmed"
        | "可以" | "不可以" | "是的" | "不是" | "没问题" | "已确认" | "我来" | "我来处理"
        | "我来负责" | "不行" | "我接不了" | "这件事我没法接" | "我没法接" | "我没法接这个任务")
    {
        return true;
    }
    if [" if ", " maybe", " might ", " not sure", "不确定", "如果", "可能"].iter().any(|part| answer.contains(part)) {
        return false;
    }
    let question = super::question_key(request);
    let clause = answer.strip_prefix("yes, ").or_else(|| answer.strip_prefix("sure, "))
        .or_else(|| answer.strip_prefix("好的，")).unwrap_or(&answer);
    if let Some(rest) = ["i'll ", "i will ", "we'll ", "we will ", "i can't ", "i cannot "]
        .iter().find_map(|prefix| clause.strip_prefix(prefix))
    {
        let Some((verb, object)) = rest.split_once(' ') else { return false };
        if !work_verb(rest) || !question.split_whitespace().any(|word| word == verb) {
            return false;
        }
        let object = object.strip_prefix("the ").unwrap_or(object);
        // A shared qualifier such as "pilot" cannot turn "pilot slides" into "pilot quote".
        let subject = object.split_whitespace()
            .take_while(|word| !matches!(*word, "by" | "on" | "today" | "tomorrow" | "tonight" | "now" | "later"))
            .collect::<Vec<_>>().join(" ");
        return matches!(subject.as_str(), "it" | "them" | "that")
            || (subject.len() >= 3 && format!(" {question} ").contains(&format!(" {subject} ")));
    }
    let Some(rest) = ["我来", "我会", "我今天", "我明天", "我们会", "我不能", "我没法"]
        .iter().find_map(|prefix| clause.strip_prefix(prefix))
    else { return false };
    chinese_work(rest, false) && (question.contains(rest) || rest.strip_prefix('发')
        .is_some_and(|object| question.contains('发') && question.contains(object)))
}

#[derive(Clone)]
pub(crate) struct Turn<'a> {
    pub label: Option<&'a str>,
    pub channel: &'a str,
    pub millis: i64,
    pub reference: String,
    pub text: &'a str,
}

impl<'a> Turn<'a> {
    pub(super) fn live(
        session: &'a SessionRecord,
        segment: &'a crate::state::TranscriptSegment,
        reference: String,
    ) -> Self {
        Self {
            label: session.speaker_names.get(&segment.segment_id).map(String::as_str),
            text: &segment.text,
            channel: &segment.channel,
            millis: segment.timestamp.timestamp_millis(),
            reference,
        }
    }

    pub(super) fn responds_to(&self, earlier: &Turn<'_>, question: &str) -> bool {
        if !work_request(question) {
            return has_reply(question, self.text);
        }
        let distinct = match (earlier.label, self.label) {
            (Some(a), Some(b)) => !a.trim().is_empty() && !b.trim().is_empty()
                && a.trim().to_lowercase() != b.trim().to_lowercase(),
            _ => earlier.channel != self.channel,
        };
        distinct && (0..=30_000).contains(&(self.millis - earlier.millis))
            && work_response(question, self.text)
    }

    fn continues_into(&self, last: &Turn<'_>) -> bool {
        self.label.is_some_and(|name| !name.trim().is_empty())
            && self.label == last.label
            && self.channel == last.channel
            && (0..=6_000).contains(&(last.millis - self.millis))
    }

    fn opens(&self, last: &Turn<'_>, middle: Option<&Turn<'_>>) -> bool {
        if !self.continues_into(last) {
            return false;
        }
        let prefix = self.text.trim().trim_end_matches([',', '，', '…']).trim_end().to_ascii_lowercase();
        let interview = matches!(prefix.as_str(),
            "tell me about a time when" | "describe a situation where" | "could you describe"
            | "can you describe" | "能不能讲一次你遇到" | "请你讲讲" | "请你介绍一下");
        if !interview && !matches!(prefix.as_str(),
            "how many" | "how much" | "how long" | "who will" | "who owns"
            | "what date" | "when will" | "when can" | "can we" | "can you"
            | "请问" | "什么时候" | "谁来" | "能不能" | "是否")
        {
            return false;
        }
        let Some(mid) = middle else { return true };
        let text = mid.text.trim();
        if mid.millis < self.millis || !mid.continues_into(last)
            || text.is_empty() || text.chars().nth(120).is_some()
            || text.contains(['?', '？', '!', '！', '。', '.'])
            || super::should_auto_answer(text)
        {
            return false;
        }
        // A fresh question starts a new turn unless it asks for the outcome
        // explicitly connected to the example in the preceding caption.
        let tail = super::question_key(last.text);
        let bridge = super::question_key(text);
        if matches!(bridge.as_str(), "never mind" | "nevermind" | "forget it" | "算了" | "不用了") {
            return false;
        }
        let outcome = interview && [" and", "并说明", "以及", "并且", "然后"].iter().any(|s| bridge.ends_with(s))
            && ["how ", "what ", "你是怎么", "你如何", "结果", "最后"].iter().any(|s| tail.starts_with(s));
        outcome || !["who ", "when ", "what ", "which ", "where ", "how ", "why ", "can you ",
            "could you ", "谁", "什么时候", "请问", "能不能", "如何", "为什么", "你是怎么", "你如何"]
            .iter().any(|s| tail.starts_with(s))
    }
}

// Both search and hints read newest first. A failed lookahead must leave
// earlier captions available for their own question or reply.
pub(super) fn question_turns<'a>(
    rows: impl Iterator<Item = Turn<'a>>,
    join: bool,
) -> impl Iterator<Item = (Turn<'a>, Vec<Turn<'a>>, Cow<'a, str>)> {
    let mut rows = rows.peekable();
    let mut pending = None;
    std::iter::from_fn(move || {
        let row = pending.take().or_else(|| rows.next())?;
        let mut parts = Vec::new();
        if join && row.text.trim_end().ends_with(['?', '？']) && row.text.chars().nth(220).is_none()
            && let Some(prior) = rows.next()
        {
            if prior.opens(&row, None) {
                parts.push(prior);
            } else if let Some(first) = rows.next_if(|first| first.opens(&row, Some(&prior))) {
                parts.extend([first, prior]);
            } else {
                pending = Some(prior);
            }
        }
        let question = if parts.is_empty() {
            Cow::Borrowed(row.text)
        } else {
            let mut combined = String::new();
            for part in &parts {
                let prefix = super::question_key(part.text.trim_end().trim_end_matches('…'));
                combined.push_str(&prefix);
                if prefix.is_ascii() {
                    combined.push(' ');
                }
            }
            combined.push_str(row.text.trim());
            Cow::Owned(combined)
        };
        Some((row, parts, question))
    })
}

pub(crate) fn rank_speech<'a>(
    query: &str,
    kind: Speech,
    rows: impl Iterator<Item = Turn<'a>> + Clone,
    zh: bool,
) -> Vec<String> {
    if kind == Speech::Speakers {
        return speaker_turns(query, rows, zh);
    }
    if kind != Speech::WrapUp {
        return rank_category(query, kind, rows, zh);
    }
    // Keep headings separate so each quote still starts with its own source marker.
    let mut results = Vec::new();
    for (category, en, cn) in [
        (Speech::Decisions, "Possible decisions", "可能的决定"),
        (Speech::Promises, "Possible commitments", "可能的承诺"),
        (Speech::Requests, "Possible requests", "可能的跟进请求"),
        (Speech::Risks, "Possible risks or objections", "可能的风险或异议"),
        (Speech::Unanswered, "Possibly unanswered", "可能漏答的问题"),
    ] {
        let mut hits = rank_category(query, category, rows.clone(), zh);
        if category == Speech::Unanswered {
            hits.retain(|quote| !results.contains(quote));
        }
        if !hits.is_empty() {
            results.push(if zh { cn } else { en }.to_owned());
            results.extend(hits);
        }
    }
    results
}

fn is_question(text: &str) -> bool {
    super::should_auto_answer(text) && !super::small_talk(&super::question_key(text))
}

// Rows arrive newest first. A single question can span multiple matching turns.
fn speaker_turns<'a>(
    query: &str,
    rows: impl Iterator<Item = Turn<'a>>,
    zh: bool,
) -> Vec<String> {
    const LIMIT: usize = 12;
    struct Speaker<'a> {
        name: &'a str,
        latest: Turn<'a>,
        turns: usize,
        questions: usize,
        gaps: usize,
        last_gap: Vec<Turn<'a>>,
    }
    let topic = query.trim().to_lowercase();
    let mut groups: Vec<Speaker<'a>> = Vec::new();
    let mut unlabeled = 0;
    let mut other = 0;
    let mut total = 0;
    let mut replies = ReplyWindow::default();
    for (row, parts, question) in question_turns(rows, true) {
        // Observe the next reply even when its speaker or words fall outside the filter.
        let reply = replies.observe(&row);
        let mut matching = std::iter::once(&row).chain(parts.iter().rev())
            .filter(|part| topic.is_empty() || part.text.to_lowercase().contains(&topic));
        let Some(latest) = matching.next() else { continue };
        let turns = 1 + matching.count();
        total += turns;
        let Some(name) = row.label.map(str::trim).filter(|name| !name.is_empty()) else {
            unlabeled += turns;
            continue;
        };
        let group = if let Some(index) = groups.iter().position(|g| g.name == name) {
            &mut groups[index]
        } else if groups.len() < LIMIT {
            groups.push(Speaker {
                name, latest: latest.clone(), turns: 0, questions: 0, gaps: 0, last_gap: Vec::new(),
            });
            groups.last_mut().unwrap()
        } else {
            other += turns;
            continue;
        };
        group.turns += turns;
        if is_question(&question) {
            group.questions += 1;
            if !reply.is_some_and(|next| next.responds_to(&row, &question)) {
                group.gaps += 1;
                if group.gaps == 1 && (group.turns > turns || !parts.is_empty()) {
                    group.last_gap = parts;
                    group.last_gap.push(row);
                }
            }
        }
    }
    if total == 0 {
        return Vec::new();
    }
    let share = |n: usize| format!("{:.1}%", n as f64 * 100.0 / total as f64);
    let mut hits = Vec::new();
    for Speaker { latest, turns, questions, gaps, last_gap, .. } in groups {
        let stats = if zh {
            format!("{turns} 条 · {} · 提问 {questions} · 可能漏答 {gaps}", share(turns))
        } else {
            let unit = if turns == 1 { "turn" } else { "turns" };
            format!("{turns} {unit} · {} · Questions: {questions} · Possibly unanswered: {gaps}", share(turns))
        };
        let gap = if zh { "最近可能漏答" } else { "Latest possible gap" };
        // If the latest match is the question, label the existing citation once.
        let marker = if gaps > 0 && last_gap.is_empty() { format!(" · {gap}") } else { String::new() };
        hits.push(format!("{} · {stats}{marker}\n{}", latest.reference, clip(latest.text)));
        if !last_gap.is_empty() {
            hits.push(gap.to_owned());
            for part in last_gap {
                hits.push(format!("{}\n{}", part.reference, clip(part.text)));
            }
        }
    }
    if other > 0 {
        hits.push(if zh {
            format!("仅显示最近匹配的 {LIMIT} 个姓名。其他已确认姓名共 {other} 条 · {}", share(other))
        } else {
            format!("Showing the {LIMIT} most recent matching labels. Other confirmed turns: {other} · {}", share(other))
        });
    }
    if unlabeled > 0 {
        hits.push(if zh {
            format!("未确认姓名的转写条数：{unlabeled} · {}", share(unlabeled))
        } else {
            format!("Unlabeled turns: {unlabeled} · {}", share(unlabeled))
        });
    }
    hits
}

// Keep the confirmed label separate from the display reference. A channel,
// provisional ID or mention in the spoken words cannot identify a speaker.
fn rank_category<'a>(
    query: &str,
    kind: Speech,
    rows: impl Iterator<Item = Turn<'a>>,
    zh: bool,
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
    // Rows arrive newest first. A different speaker may have replied.
    let mut replies = ReplyWindow::default();
    let paired = matches!(kind, Speech::Replies | Speech::Unanswered);
    let questions = kind == Speech::Questions || paired;
    let matches = question_turns(rows, questions || kind == Speech::Requests).filter_map(|(row, parts, question)| {
        let reply = if paired || kind == Speech::Requests {
            replies.observe(&row)
        } else {
            None
        };
        let Turn { label, text, .. } = row;
        if let Some(name) = &speaker
            && label?.trim().to_lowercase() != *name
        {
            return None;
        }
        if questions && !is_question(&question) {
            return None;
        }
        if (kind == Speech::Requests && !work_request(&question))
            || (kind == Speech::Promises && !promise(text))
            || (kind == Speech::Decisions && !decision(text))
            || (kind == Speech::Risks && !super::live_cues::spoken_risk(text))
        {
            return None;
        }
        let reply = reply.filter(|answer| answer.responds_to(&row, &question));
        let reference = row.reference;
        if paired && reply.is_some() != (kind == Speech::Replies) {
            return None;
        }
        Some(((reference, reply, parts, text), question))
    });
    let mut hits = Vec::new();
    for ((mut reference, reply, parts, original), mut text) in rank_passages(topic.trim(), matches) {
        // Rank the whole question once but keep every quote independently navigable.
        let label = match (kind, zh) {
            (Speech::Requests, true) => "请求",
            (Speech::Requests, false) => "Request",
            (_, true) => "问",
            (_, false) => "Question",
        };
        if !parts.is_empty() {
            let continued = if zh { "接上句" } else { "Continued" };
            for (i, part) in parts.iter().enumerate() {
                let tag = if i == 0 { label } else { continued };
                hits.push(format!("{} · {tag}\n{}", part.reference, clip(part.text)));
            }
            text = clip(original);
            reference.push_str(&format!(" · {continued}"));
        } else if reply.is_some() {
            reference.push_str(&format!(" · {label}"));
        }
        hits.push(format!("{reference}\n{text}"));
        if let Some(Turn { reference: source, text: answer, .. }) = reply {
            let a = match (kind, zh) {
                (Speech::Requests, true) => "可能的回应",
                (Speech::Requests, false) => "Possible reply",
                (_, true) => "答",
                (_, false) => "Reply",
            };
            hits.push(format!("{source} · {a}\n{}", clip(answer)));
        }
    }
    hits
}

// Parse before the optional speaker and topic. Ordinary phrases such as
// "last quarter" and "最近的预算" are still literal search terms.
pub(crate) fn recent_filter(topic: &str) -> Result<(&str, Option<i64>), &'static str> {
    let (digits, rest) = if topic.get(..5).is_some_and(|s| s.eq_ignore_ascii_case("last:")) {
        let tail = topic[5..].trim_start();
        let (token, rest) = tail.split_once(char::is_whitespace).unwrap_or((tail, ""));
        (token.strip_suffix(['m', 'M']).ok_or("interval")?, rest.trim_start())
    } else if let Some(tail) = topic.strip_prefix("最近")
        && let Some((digits, rest)) = tail.split_once("分钟")
        && digits.trim().starts_with(|c: char| c.is_ascii_digit() || c == '-')
    {
        (digits.trim(), rest.trim_start())
    } else {
        return Ok((topic, None));
    };
    let minutes = digits.parse::<i64>().ok().filter(|n| (1..=30).contains(n)).ok_or("interval")?;
    Ok((rest, Some(minutes)))
}

const CALL_TURNS: usize = 1200;

fn spoken(
    session: &SessionRecord, topic: &str, kind: Speech, zh: bool, minutes: Option<i64>,
) -> (Vec<String>, bool) {
    let now = Utc::now();
    let start = minutes.map_or(session.started_at, |n| {
        (now - chrono::Duration::minutes(n)).max(session.started_at)
    });
    let mut turns: Vec<_> = session
        .segments
        .iter()
        .filter(|s| (start..=now).contains(&s.timestamp) && !s.text.trim().is_empty())
        .collect();
    // Input channels can deliver turns out of order.
    turns.sort_by_key(|s| std::cmp::Reverse(s.timestamp));
    let limited = turns.len() > CALL_TURNS;
    let rows = turns.iter().take(CALL_TURNS).map(|s| {
        let elapsed = (s.timestamp - session.started_at).num_seconds();
        let mut row = Turn::live(session, s, String::new());
        let name = crate::context::redact_secrets(row.label.unwrap_or(row.channel)).0;
        row.reference = format!(
            "{:02}:{:02}:{:02} · {name}",
            elapsed / 3600,
            elapsed / 60 % 60,
            elapsed % 60
        );
        row
    });
    (rank_speech(topic, kind, rows, zh), limited)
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
        Query::Materials(t) | Query::Transcript(t, _) => t,
    };
    let needs_topic = matches!(
        query,
        Query::Materials(_) | Query::Transcript(_, Speech::Any)
    );
    if (needs_topic && topic.is_empty()) || topic.chars().count() > 200 {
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
    let mut interval = None;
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
        Query::Transcript(_, kind) => {
            if !include_transcript {
                return Err(tr(
                    "Enable Transcript to search this call.",
                    "请先勾选「附带转写」再查询本场发言。",
                ));
            }
            let (topic, minutes) = recent_filter(topic).map_err(|_| tr(
                "Use 1 to 30 minutes, for example /wrapup last:5m.",
                "请输入 1 到 30 分钟，例如 /收尾 最近5分钟。",
            ))?;
            interval = minutes;
            let (rows, limited) =
                spoken(session, topic, kind, guard.live().language == Language::Zh, minutes);
            (
                rows,
                if let Some(note) = kind.notice(guard.live().language == Language::Zh) {
                    note.to_owned()
                } else {
                    tr(
                        "Verify these quotes in this call’s transcript. Times are from meeting start.",
                        "请核对本场转写原文。时间从会议开始计算。",
                    )
                },
                if minutes.is_some() {
                    tr("No matching speech in this interval.", "这段时间内未找到匹配发言。")
                } else {
                    tr("No matching speech found in this call.", "在本场转写中未找到匹配发言。")
                },
                limited,
            )
        }
    };
    let mut content = if rows.is_empty() {
        missing
    } else {
        format!("{header}\n\n{}", rows.join("\n\n"))
    };
    if let Some(n) = interval {
        let label = tr(&format!("Last {n} min"), &format!("最近 {n} 分钟"));
        content = format!("{label}\n\n{content}");
    }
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

    #[test]
    fn decisions_require_agreement_instead_of_questions_and_proposals() {
        for line in [
            "We agreed to run a pilot.",
            "We’ve decided on two teams.",
            "The budget is approved.",
            "好的，我们决定周五上线。",
            "最终决定保留三十天。",
            "试点预算已获批准。",
        ] {
            assert!(decision(line), "{line}");
        }
        for line in [
            "We should approve the pilot.",
            "Can we agree on Friday?",
            "We have not yet decided.",
            "If we agreed to the pilot, that would change things.",
            "The budget is not approved.",
            "The decision is pending.",
            "我们还没决定。",
            "我们决定周五上线吗？",
            "我建议周五上线。",
            "预算尚未获批。",
        ] {
            assert!(!decision(line), "{line}");
        }
    }

    #[test]
    fn offers_to_act_are_distinct_from_questions_negation_and_other_peoples_plans() {
        for text in [
            "I'll check the samples.",
            "Agreed, we’ll share the dates.",
            "我负责试点。",
            "好的，我会在周五把报价发给你。",
            "我来发预算表。",
        ] {
            assert!(promise(text), "{text}");
        }
        for text in [
            "Can we send the budget?",
            "I will not send it.",
            "Sam will submit it.",
            "Will you deliver it",
            "我来负责吗？",
            "我不会发给他们。",
            "他会提交预算。",
            "我会英语。",
        ] {
            assert!(!promise(text), "{text}");
        }
    }

    #[tokio::test]
    async fn recent_speech_uses_the_live_clock_before_pairing_or_counting() {
        let state = AppState::new(Settings {
            model_mode: ModelMode::Cloud, language: Language::En, ..Settings::default()
        });
        let mut guard = state.inner.lock().await;
        let now = Utc::now();
        let mut session = SessionRecord::new(ModelMode::Cloud);
        session.started_at = now - chrono::Duration::minutes(20);
        for (ago, name, text) in [
            (610, "Sam", "We decided to delay the pilot."),
            (301, "Sam", "When will we launch?"),
            (296, "Lee", "Friday."),
            (40, "Sam", "We agreed to run a pilot."),
            (20, "Lee", "I will send a pilot budget."),
        ] {
            session.speaker_names.insert(ago.to_string(), name.into());
            session.segments.push(TranscriptSegment {
                timestamp: now - chrono::Duration::seconds(ago),
                channel: "system_audio".into(), text: text.into(), segment_id: ago.to_string(),
            });
        }
        guard.current_session = Some(session);
        guard.session_phase = SessionPhase::Active;
        let query = "/wrapup last:5m";
        let ReserveResult::Local(_, result) =
            try_reserve_request_locked(&mut guard, query, true, None, None, Instant::now())
        else { panic!("time filters must stay local") };
        assert!(result.quotes_transcript && result.content.contains("Last 5 min"));
        assert!(result.content.contains("00:19:20 · Sam") && result.content.contains("I will send"));
        assert!(!result.content.contains("delay") && !result.content.contains("launch?"));

        guard.session_phase = SessionPhase::Paused;
        let search = |q| answer(&guard, q, topic(q).unwrap(), true).map(|(_, hit)| hit.content);
        let hit = search("/查发言 最近5分钟 @Sam: pilot").unwrap();
        assert!(hit.contains("agreed") && !hit.contains("delay") && !hit.contains("Lee"));
        assert!(search("/speakers last:5m").unwrap().contains("Sam · 1 turn"));
        assert!(search("/recall last:1m").unwrap().contains("send a pilot"));
        assert!(search("/replies last:5m").unwrap().contains("No matching speech in this interval"));
        assert!(search("/replies last:10m").unwrap().contains("Friday"));
        assert!(search("/decisions last:0m").is_err());
        assert!(search("/recall 最近31分钟").is_err());
        assert!(answer(&guard, query, topic(query).unwrap(), false).is_err());
    }

    #[test]
    fn participation_keeps_unknown_turns_and_links_an_earlier_gap() {
        let rows = [
            (None, "T6", "Pilot notes."),
            (Some("Lee"), "T5", "Pilot review starts tomorrow."),
            (Some("Sam"), "T4", "Pilot notes are ready."),
            (Some("Sam"), "T3", "Who will review the pilot?"),
            (Some("Lee"), "T2", "Yes."),
            (Some("Sam"), "T1", "Can we start the pilot?"),
        ];
        let hits = speaker_turns("pilot", rows.iter().map(|&(label, id, text)| Turn {
            label, reference: id.into(), channel: "microphone", millis: 0, text,
        }), false).join("\n");
        assert!(hits.contains("T4 · 3 turns · 60.0% · Questions: 2 · Possibly unanswered: 1"), "{hits}");
        assert!(hits.contains("Latest possible gap\nT3\nWho will review"));
        assert!(hits.contains("Unlabeled turns: 1 · 20.0%"));
        assert!(!hits.contains("T2") && !hits.contains("T6"));
    }

    #[test]
    fn split_question_lookup_matches_one_exchange_and_respects_turn_boundaries() {
        let mut call = SessionRecord::new(ModelMode::Local);
        call.started_at = Utc::now() - chrono::Duration::minutes(1);
        for (sec, name, line) in [
            (1, "Sam", "How many,"),
            (3, "Sam", "pilot seats are left?"),
            (4, "Lee", "Let me check."),
            (6, "Lee", "12"),
        ] {
            call.speaker_names.insert(sec.to_string(), name.into());
            call.segments.push(TranscriptSegment {
                timestamp: call.started_at + chrono::Duration::seconds(sec),
                channel: "system_audio".into(),
                text: line.into(),
                segment_id: sec.to_string(),
            });
        }
        let find = |call: &SessionRecord, kind| spoken(call, "@Sam: pilot", kind, false, None).0;
        let summary = spoken(&call, "", Speech::Speakers, false, None).0.join("\n");
        assert!(summary.contains("Sam · 2 turns · 50.0% · Questions: 1 · Possibly unanswered: 0"), "{summary}");
        let pairs = find(&call, Speech::Replies);
        assert_eq!(pairs.len(), 3, "{pairs:?}");
        assert!(pairs[0].starts_with("00:00:01 · Sam") && pairs[0].ends_with("How many,"));
        assert!(pairs[1].starts_with("00:00:03 · Sam") && pairs[1].ends_with("pilot seats are left?"));
        assert!(pairs[2].starts_with("00:00:06 · Lee") && pairs[2].ends_with("12"));
        assert_eq!(find(&call, Speech::Questions).len(), 2);
        assert!(find(&call, Speech::Unanswered).is_empty());
        assert!(find(&call, Speech::WrapUp).is_empty());

        call.speaker_names.insert("1".into(), "Lee".into());
        assert_eq!(find(&call, Speech::Questions).len(), 1);
        assert!(find(&call, Speech::Replies).is_empty());
        call.speaker_names.insert("1".into(), "Sam".into());
        call.segments[0].channel = "mic".into();
        assert!(find(&call, Speech::Replies).is_empty());
        call.segments[0].channel = "system_audio".into();
        call.segments[0].text = "How many?".into();
        assert!(find(&call, Speech::Replies).is_empty());
        call.segments[0].text = "How many".into();
        for turn in &mut call.segments[1..] {
            turn.timestamp += chrono::Duration::seconds(10);
        }
        assert_eq!(find(&call, Speech::Questions).len(), 1);
    }

    #[test]
    fn two_pauses_keep_the_topic_and_the_individual_sources() {
        let find = |kind, first, middle, last, speaker, time, query| {
            let turns = [
                ("Lee", 9_000, "T4", "12"),
                ("Sam", time, "T3", last),
                (speaker, 4_000, "T2", middle),
                ("Sam", 1_000, "T1", first),
            ];
            rank_speech(query, kind, turns.into_iter().map(|(name, millis, id, text)| Turn {
                label: Some(name), channel: "system_audio", millis, reference: id.into(), text,
            }), false)
        };
        let pilot = |kind, speaker, time, last| {
            find(kind, "How many", "pilot seats", last, speaker, time, "@Sam: pilot")
        };
        let hits = pilot(Speech::Replies, "Sam", 7_000, "are left?");
        assert_eq!(hits.len(), 4, "{hits:?}");
        for (i, text) in ["How many", "pilot seats", "are left?", "12"].iter().enumerate() {
            assert!(hits[i].starts_with(&format!("T{}", i + 1)) && hits[i].ends_with(text));
        }
        assert!(pilot(Speech::Unanswered, "Sam", 7_000, "are left?").is_empty());
        assert!(pilot(Speech::WrapUp, "Sam", 7_000, "are left?").is_empty());
        assert!(pilot(Speech::Questions, "Lee", 7_000, "are left?").is_empty());
        assert!(pilot(Speech::Questions, "Sam", 8_000, "are left?").is_empty());
        assert!(pilot(Speech::Questions, "Sam", 7_000, "Who owns billing?").is_empty());

        for (first, middle, last, topic) in [
            ("Tell me about a time when", "you fixed a production outage and", "how did you measure recovery?", "outage"),
            ("能不能讲一次你遇到", "生产故障并说明", "你是怎么处理的？", "故障"),
            ("Could you describe,", "for the mobile client,", "a cache failure?", "mobile"),
        ] {
            let hits = find(Speech::Questions, first, middle, last, "Sam", 6_000, topic);
            assert_eq!(hits.len(), 3, "{hits:?}");
            assert!(hits[1].ends_with(middle));
        }
    }

    #[test]
    fn request_response_keeps_the_requester_filter_and_separate_evidence() {
        let find = |kind, who, answer, time| {
            let turns = [
                (who, time, "T3", answer),
                ("Lee", 2_000, "T2", "Um."),
                ("Sam", 1_000, "T1", "Could you send the pilot quote by Friday?"),
            ];
            rank_speech("@Sam: quote", kind, turns.into_iter().map(|(name, millis, id, text)| Turn {
                label: Some(name), channel: "system_audio", millis, reference: id.into(), text,
            }), false)
        };
        for answer in ["I’ll send it tomorrow.", "I will send the quote.", "I can't take this on."] {
            for kind in [Speech::Requests, Speech::Replies, Speech::WrapUp] {
                let hits = find(kind, "Lee", answer, 4_000);
                assert!(hits.iter().any(|line| line.starts_with("T1") && line.contains("quote")));
                assert!(hits.iter().any(|line| line.starts_with("T3") && line.ends_with(answer)), "{hits:?}");
                assert!(!hits.iter().any(|line| line.contains("unanswered")));
            }
            assert!(find(Speech::Unanswered, "Lee", answer, 4_000).is_empty());
        }
        for (who, answer, time) in [
            ("Sam", "I'll send it.", 3_000),
            ("Lee", "I'll send it.", 48_000),
            ("Lee", "I'll send the pilot slides.", 5_000),
            ("Lee", "Maybe I will send the quote.", 3_000),
            ("Lee", "I'll send it if we get approval.", 3_000),
        ] {
            assert_eq!(find(Speech::Requests, who, answer, time).len(), 1);
            assert_eq!(find(Speech::Unanswered, who, answer, time).len(), 1);
        }
    }

    #[test]
    fn replies_stop_at_another_question_or_uncertain_turn() {
        for middle in ["When do we ship?", "I'm not sure.", "Let's discuss the budget."] {
            let rows = ["Friday.", middle, "When will we launch?"]
                .into_iter()
                .map(|text| Turn {
                    label: None,
                    channel: "mic",
                    millis: 0,
                    reference: String::new(),
                    text,
                });
            let hits = rank_speech("", Speech::Replies, rows, false);
            assert!(!hits.iter().any(|hit| hit.contains("launch")));
        }
    }

    #[tokio::test]
    async fn risks_recall_earlier_objections_even_when_live_hints_are_off() {
        let state = AppState::new(Settings {
            model_mode: ModelMode::Cloud,
            language: Language::En,
            ..Settings::default()
        });
        let mut guard = state.inner.lock().await;
        let mut session = SessionRecord::new(ModelMode::Cloud);
        session.started_at = Utc::now() - chrono::Duration::minutes(30);
        for (sec, name, text) in [
            (10, "Lee", "The pilot is too expensive."),
            (20, "Sam", "试点排期来不及。"),
            (30, "Sam", "No blockers for the pilot."),
            (40, "Lee", "I can’t hear you."),
            (50, "Sam", "没有风险。"),
        ] {
            session.speaker_names.insert(sec.to_string(), name.into());
            session.segments.push(TranscriptSegment {
                timestamp: session.started_at + chrono::Duration::seconds(sec),
                channel: "system_audio".into(),
                text: text.into(),
                segment_id: sec.to_string(),
            });
        }
        guard.current_session = Some(session);
        guard.session_phase = SessionPhase::Active;
        let query = "/risks";
        let ask = |g: &mut RuntimeInner, include| {
            try_reserve_request_locked(g, query, include, None, None, Instant::now())
        };
        assert!(matches!(ask(&mut guard, false), ReserveResult::ManualError(_)));
        let ReserveResult::Local(_, hit) = ask(&mut guard, true) else {
            panic!("risk lookup must stay local");
        };
        assert!(hit.quotes_transcript && hit.content.contains("00:00:10 · Lee"));
        assert!(hit.content.contains("too expensive") && hit.content.contains("来不及"));
        assert!(!hit.content.contains("blockers") && !hit.content.contains("hear you"));
        assert!(!hit.content.contains("没有风险"));

        guard.session_phase = SessionPhase::Paused;
        let query = "／查风险 ＠Sam：试点";
        let (_, hit) = answer(&guard, query, topic(query).unwrap(), true).unwrap();
        assert!(hit.content.contains("00:00:20 · Sam") && !hit.content.contains("expensive"));
    }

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
            (86, "嗯。"),
            (87, "我看一下。"),
            (88, "试点下周五开始。"),
            (95, "How do we test the demo"),
            (133, "Can you hear me?"),
            (134, "听得到吗？"),
            (150, "I’ll send the pilot budget on Friday."),
            (160, "我来整理试点反馈。"),
            (170, "I will not send another budget."),
            (175, "我们决定保留三十天。"),
        ] {
            session.segments.push(TranscriptSegment {
                timestamp: session.started_at + chrono::Duration::seconds(sec),
                channel: "system_audio".into(),
                text: text.into(),
                segment_id: sec.to_string(),
            });
        }
        session.speaker_names.insert("45".into(), "Sam Lee".into());
        session.speaker_names.insert("85".into(), "Sam Lee".into());
        session.speaker_names.insert("150".into(), "Sam Lee".into());
        session.speaker_names.insert("51".into(), "Rae".into());
        session.speaker_names.insert("88".into(), "Rae".into());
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
            assert!(!hit.content.contains("demo"));
            assert_eq!(
                hit.content.contains("试点什么时候"),
                command == "/questions @Sam Lee"
            );
        }
        guard.ai_status = AiRequestStatus::Completed;
        guard.active_request_id = None;
        assert!(matches!(
            request(&mut guard, "/unanswered", false),
            ReserveResult::ManualError(_)
        ));
        let ReserveResult::Local(_, pending) = request(&mut guard, "／查漏答 ＠Sam Lee", true)
        else {
            panic!("expected local unanswered question search");
        };
        assert!(pending.quotes_transcript && pending.content.contains("Possibly unanswered"));
        assert!(
            pending.content.contains("00:00:45 · Sam Lee")
                && pending.content.contains("Who will approve")
        );
        assert!(!pending.content.contains("试点什么时候") && !pending.content.contains("demo"));

        guard.ai_status = AiRequestStatus::Completed;
        guard.active_request_id = None;
        assert!(matches!(
            request(&mut guard, "/replies", false),
            ReserveResult::ManualError(_)
        ));
        let ReserveResult::Local(_, pair) = request(&mut guard, "／查问答 ＠Sam Lee：试点", true)
        else {
            panic!("question and reply lookup must stay local");
        };
        assert!(pair.quotes_transcript && pair.content.contains("00:01:25 · Sam Lee"));
        assert!(pair.content.contains("00:01:28 · Rae") && pair.content.contains("试点下周五开始"));
        assert!(!pair.content.contains("我看一下") && !pair.content.contains("approve"));

        // The first reserved local result has been displayed before the next lookup.
        guard.ai_status = AiRequestStatus::Completed;
        guard.active_request_id = None;
        assert!(matches!(
            request(&mut guard, "/promises", false),
            ReserveResult::ManualError(_)
        ));
        let ReserveResult::Local(_, all) = request(&mut guard, "/promises", true) else {
            panic!("commitment lookup must stay local");
        };
        assert!(all.quotes_transcript && all.content.contains("我来整理试点反馈"));
        assert!(all.content.contains("00:02:30 · Sam Lee") && !all.content.contains("not send"));
        let query = "／查承诺 ＠Sam Lee：预算";
        let (_, hit) = answer(&guard, query, topic(query).unwrap(), true).unwrap();
        assert!(hit.content.contains("I’ll send") && hit.content.contains("Possible commitments"));
        assert!(!hit.content.contains("反馈") && !hit.content.contains("Who will approve"));

        guard.ai_status = AiRequestStatus::Completed;
        guard.active_request_id = None;
        assert!(matches!(
            request(&mut guard, "/decisions", false),
            ReserveResult::ManualError(_)
        ));
        let ReserveResult::Local(_, all) = request(&mut guard, "/decisions", true) else {
            panic!("decision lookup must stay local");
        };
        assert!(all.quotes_transcript && all.content.contains("我们决定保留三十天"));
        assert!(all.content.contains("Possible decisions") && !all.content.contains("Who will"));
        let query = "／查决定 ＠Rae：预算";
        let (_, hit) = answer(&guard, query, topic(query).unwrap(), true).unwrap();
        assert!(
            hit.content.contains("00:00:51 · Rae") && hit.content.contains("budget is approved")
        );
        assert!(!hit.content.contains("三十天") && !hit.content.contains("send"));

        guard.ai_status = AiRequestStatus::Completed;
        guard.active_request_id = None;
        assert!(matches!(
            request(&mut guard, "/wrapup", false),
            ReserveResult::ManualError(_)
        ));
        let ReserveResult::Local(_, wrap) = request(&mut guard, "／收尾", true) else {
            panic!("wrap-up must use local transcript search");
        };
        assert!(wrap.quotes_transcript && wrap.content.contains("Possible decisions"));
        assert!(
            wrap.content.contains("Possible commitments")
                && wrap.content.contains("Possibly unanswered")
        );
        assert!(
            wrap.content.contains("00:00:51 · Rae") && wrap.content.contains("我来整理试点反馈")
        );
        assert!(
            wrap.content.contains("Who will approve") && !wrap.content.contains("试点什么时候")
        );
        let query = "/speakers BUDGET";
        let (_, people) = answer(&guard, query, topic(query).unwrap(), true).unwrap();
        assert!(
            people.quotes_transcript && people.content.contains("00:02:30 · Sam Lee · 2 turns")
        );
        assert!(people.content.contains("00:00:51 · Rae · 1 turn"));
        assert!(people.content.contains("Unlabeled turns: 1 · 25.0%"));
        assert!(people.content.contains("Sam Lee · 2 turns · 50.0% · Questions: 1 · Possibly unanswered: 1"));
        assert!(people.content.contains("00:00:45 · Sam Lee\nWho will approve the pilot budget?"));
        assert!(!people.content.contains("I will not") && !people.content.contains("system_audio"));
        assert!(answer(&guard, query, topic(query).unwrap(), false).is_err());
        let query = "／发言人：试点";
        let (_, hits) = answer(&guard, query, topic(query).unwrap(), true).unwrap();
        assert!(hits.content.contains("试点下周五") && hits.content.contains("试点什么时候"));
        assert!(!hits.content.contains("整理试点反馈") && !hits.content.contains("budget"));
        let query = "/wrapup @Sam Lee: budget";
        let (_, scoped) = answer(&guard, query, topic(query).unwrap(), true).unwrap();
        assert!(
            scoped.content.contains("I’ll send") && scoped.content.contains("Who will approve")
        );
        assert!(!scoped.content.contains("Possible decisions") && !scoped.content.contains("反馈"));

        let call = guard.current_session.as_mut().unwrap();
        for (sec, words) in [
            (180, "Could you send the quote by Friday?"),
            (182, "I’ll send it tomorrow."),
            (185, "麻烦你整理试点反馈。"),
            (187, "Please do not send a quote."),
            (189, "请不要发我旧版。"),
            (190, "请周五发报价单。"),
        ] {
            let mut row = call.segments[0].clone();
            row.segment_id = sec.to_string();
            row.timestamp = call.started_at + chrono::Duration::seconds(sec);
            row.text = words.into();
            call.speaker_names.insert(row.segment_id.clone(), "Rae".into());
            call.segments.push(row);
        }
        guard.ai_status = AiRequestStatus::Completed;
        guard.active_request_id = None;
        let ReserveResult::Local(_, requests) = request(&mut guard, "/requests", true) else {
            panic!("requests must stay local");
        };
        assert!(requests.quotes_transcript && requests.content.contains("00:03:00 · Rae"));
        assert!(requests.content.contains("麻烦你整理") && requests.content.contains("send the quote"));
        assert!(requests.content.contains("请周五发报价单"));
        assert!(!requests.content.contains("not send") && !requests.content.contains("请不要"));
        assert!(!requests.content.contains("hear me") && !requests.content.contains("I’ll send"));
        let query = "／查请求 ＠Rae：试点";
        let (_, scoped) = answer(&guard, query, topic(query).unwrap(), true).unwrap();
        assert!(scoped.content.contains("整理试点") && !scoped.content.contains("quote"));
        assert!(answer(&guard, query, topic(query).unwrap(), false).is_err());

        guard.current_session = Some(SessionRecord::new(ModelMode::Cloud));
        let query = "/speakers";
        let (_, fresh) = answer(&guard, query, topic(query).unwrap(), true).unwrap();
        assert!(!fresh.content.contains("Sam Lee") && !fresh.content.contains("Rae"));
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
                spoken(
                    guard.current_session.as_ref().unwrap(),
                    filter,
                    Speech::Any,
                    false,
                    None,
                )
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
