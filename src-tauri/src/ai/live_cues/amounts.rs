//! Compare explicitly quoted amounts without floating-point rounding.
use regex::Regex;
use std::{collections::BTreeSet, sync::LazyLock};

static AMOUNT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r"(?:(\$|usd|百分之)\s*)?",
        r"([0-9]+(?:,[0-9]{3})*(?:\.[0-9]+)?)",
        r"(?:\s*((?:thousand|million|k|m)(?-u:\b)|万))?",
        r"(?:\s*(%|％|percent|usd|dollars?|美元|元))?",
    ))
    .expect("valid decimal amount")
});

fn scaled(number: &str, places: usize) -> Option<u64> {
    let (whole, part) = number.split_once('.').unwrap_or((number, ""));
    let part = part.trim_end_matches('0');
    let zeros = places.checked_sub(part.len())?;
    let digits = format!("{}{part}", whole.replace(',', ""))
        .parse::<u64>()
        .ok()?;
    digits.checked_mul(10u64.pow(zeros as u32))
}

pub(super) fn collect(lower: &str, out: &mut BTreeSet<String>) {
    for fields in AMOUNT.captures_iter(lower) {
        let value = |n| fields.get(n).map_or("", |m| m.as_str());
        let (prefix, number, scale, suffix) = (value(1), value(2), value(3), value(4));
        let (unit, places) = match (prefix, suffix) {
            ("百分之", "") | ("", "%" | "％" | "percent") if scale.is_empty() => ("pct", 4),
            ("", "元") if matches!(scale, "" | "万") => ("cny", 2),
            ("$" | "usd", "") | ("" | "$" | "usd", "usd" | "dollar" | "dollars" | "美元") => {
                ("usd", 2)
            }
            _ => continue,
        };
        // Do not read a trailing fraction, a currency such as CA$, or part of a word.
        let matched = fields.get(0).unwrap();
        let before = &lower[..matched.start()];
        let after = &lower[matched.end()..];
        if before.ends_with(|c: char| c.is_ascii_alphanumeric() || c == '.')
            || after.starts_with(|c: char| c.is_ascii_alphanumeric())
            || [',', '.'].iter().any(|c| {
                after
                    .strip_prefix(*c)
                    .is_some_and(|s| s.starts_with(|d: char| d.is_ascii_digit()))
            })
        {
            continue;
        }
        let extra = match scale {
            "k" | "thousand" => 3,
            "万" => 4,
            "m" | "million" => 6,
            _ => 0,
        };
        if let Some(value) = scaled(number, places + extra) {
            out.insert(format!("{unit}:{value}"));
        }
    }
}
