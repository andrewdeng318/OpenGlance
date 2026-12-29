//! Agenda requests operate on the evidence already selected by the caller.
pub(crate) fn requested(text: &str) -> bool {
    let text = text.trim().trim_end_matches(['.', '。', '!', '！']);
    text.split_whitespace()
        .next()
        .is_some_and(|word| word.eq_ignore_ascii_case("/agenda"))
        || matches!(text, "准备下次会议议程" | "生成下次会议议程" | "生成会议议程")
        || text.eq_ignore_ascii_case("draft the next meeting agenda")
}

pub(crate) const INSTRUCTIONS: &str = "Draft a short numbered meeting agenda using only the supplied evidence. \
    Honor an optional focus or time limit after /agenda. Prioritize unresolved conflicts and blockers, \
    then open commitments and unanswered questions. For each item state the question to resolve and desired outcome. \
    Keep only explicit owners and dates. A channel is not a person. Respect later corrections, omit completed work \
    and use settled decisions only as constraints. Preserve competing claims until explicitly resolved. \
    If no supported topics remain, say so instead of inventing items. Never claim a meeting was scheduled.";
