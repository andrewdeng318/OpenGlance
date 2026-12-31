// Wall-clock comparisons only. A bare hour or elapsed time is not a schedule.
use regex::Regex;
use std::{borrow::Cow, collections::BTreeSet, sync::LazyLock};

static CLOCK: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r"(?i)(上午|下午|晚上)\s*([0-9]{1,2}|十[一二]?|[一二两三四五六七八九])",
        r"(?:点(半|[0-9]{1,2}分)?|[:：]([0-9]{2}))",
        r"|(?-u:\b)([0-9]{1,2})(?:[:：]([0-9]{2})(?:\s*([ap])\.?m)?|\s*([ap])\.?m)(?-u:\b)",
    ))
    .expect("valid clock pattern")
});

// Sharing a weekday or a clock expression does not identify the activity.
pub(super) fn subject(text: &str) -> Cow<'_, str> {
    static DAY: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)\b(?:mon|tues|wednes|thurs|fri|satur|sun)day\b|(?:周|星期|礼拜)[一二三四五六日天]")
            .expect("valid weekday pattern")
    });
    match CLOCK.replace_all(text, " ") {
        Cow::Borrowed(original) => Cow::Borrowed(original),
        Cow::Owned(stripped) => Cow::Owned(DAY.replace_all(&stripped, " ").into_owned()),
    }
}

pub(super) fn collect(lower: &str, markers: &mut BTreeSet<String>) {
    for fields in CLOCK.captures_iter(lower) {
        let period = fields
            .get(1)
            .or(fields.get(7))
            .or(fields.get(8))
            .map(|m| m.as_str());
        let Some(mut hour) = fields
            .get(2)
            .or(fields.get(5))
            .and_then(|m| super::quantity(m.as_str()))
        else {
            continue;
        };
        let minute = match fields
            .get(3)
            .or(fields.get(4))
            .or(fields.get(6))
            .map(|m| m.as_str())
        {
            Some("半") => 30,
            Some(value) => value.trim_end_matches('分').parse::<u32>().unwrap_or(60),
            None => 0,
        };
        if let Some(part) = period {
            if !(1..=12).contains(&hour) {
                continue;
            }
            hour = hour % 12
                + if matches!(part, "p" | "下午" | "晚上") {
                    12
                } else {
                    0
                };
        }
        if hour < 24 && minute < 60 {
            markers.insert(format!("clock:{}", hour * 60 + minute));
        }
    }
}
