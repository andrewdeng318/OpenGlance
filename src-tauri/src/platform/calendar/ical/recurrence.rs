//! A bounded subset of RFC 5545 sections 3.3.10 and 3.8.5.3 for meeting invitations.
use super::{Clock, time};
use chrono::{DateTime, Datelike};
use std::collections::HashSet;

fn weekday(value: &str) -> Option<u32> {
    ["MO", "TU", "WE", "TH", "FR", "SA", "SU"]
        .iter()
        .position(|&day| day == value)
        .map(|n| n as u32)
}

fn positive(value: &str) -> Option<u32> {
    let n = value.parse::<u32>().ok()?;
    (n > 0 && value.bytes().all(|b| b.is_ascii_digit())).then_some(n)
}

pub(super) fn starts(
    rule: &str,
    start: Clock,
    duration: i64,
    excluded: &HashSet<i64>,
    now: i64,
    budget: &mut usize,
) -> Option<Vec<i64>> {
    if !(1..=12 * 3600).contains(&duration) {
        return None;
    }
    let (mut weekly, mut until, mut count) = (None, None, None);
    let (mut interval, mut week_start) = (1, 0);
    let mut weekdays = HashSet::new();
    let mut fields = HashSet::new();
    let rule = rule.to_ascii_uppercase();
    for part in rule.split(';') {
        let (key, value) = part.split_once('=')?;
        if !fields.insert(key) {
            return None;
        }
        match key {
            "FREQ" if matches!(value, "DAILY" | "WEEKLY") => weekly = Some(value == "WEEKLY"),
            "INTERVAL" => interval = positive(value)?,
            "COUNT" => count = Some(positive(value)?),
            "UNTIL" if start.zone.is_some() == value.ends_with('Z') => {
                until = Some(time(value, std::iter::empty())?);
            }
            "WKST" => week_start = weekday(value)?,
            "BYDAY" => {
                for day in value.split(',') {
                    weekdays.insert(weekday(day)?);
                }
            }
            _ => return None,
        }
    }
    let weekly = weekly?;
    let first = start.wall.date();
    let first_day = first.weekday().num_days_from_monday();
    if weekly && weekdays.is_empty() {
        weekdays.insert(first_day);
    }
    if (count.is_some() && until.is_some())
        || (!weekdays.is_empty() && !weekdays.contains(&first_day))
    {
        return None;
    }

    // Without COUNT we can jump directly to the window. Allow a day on either
    // side for local UTC offsets. Counted series must account for skipped DST gaps.
    let earliest = DateTime::from_timestamp(now - duration, 0)?
        .date_naive()
        .pred_opt()?;
    let last = DateTime::from_timestamp(now + 7200, 0)?
        .date_naive()
        .succ_opt()?;
    let mut day = if count.is_some() {
        first
    } else {
        first.max(earliest)
    };
    let mut result = Vec::new();
    while day <= last {
        *budget = budget.checked_sub(1)?;
        let days = (day - first).num_days() as u32;
        let periods = if weekly {
            (days + (first_day + 7 - week_start) % 7) / 7
        } else {
            days
        };
        if periods % interval == 0
            && (weekdays.is_empty() || weekdays.contains(&day.weekday().num_days_from_monday()))
            && let Some(at) = start.on(day)
        {
            if until.is_some_and(|end| at > end) {
                break;
            }
            if at + duration > now && at < now + 7200 && !excluded.contains(&at) {
                result.push(at);
            }
            // EXDATE removes a generated instance without extending COUNT.
            if let Some(left) = &mut count {
                *left -= 1;
                if *left == 0 {
                    break;
                }
            }
        }
        day = day.succ_opt()?;
    }
    Some(result)
}
