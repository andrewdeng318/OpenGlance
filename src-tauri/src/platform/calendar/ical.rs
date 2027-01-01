//! Read timed meetings from one explicitly selected invitation.
mod recurrence;
use super::{Choice, Event, event_choices};
use chrono::{Local, NaiveDate, NaiveDateTime};
use chrono_tz::Tz;
use std::collections::HashSet;

#[cfg(windows)]
pub(super) fn pick(window: &tauri::WebviewWindow) -> Result<Vec<Choice>, String> {
    use tauri_plugin_dialog::DialogExt;
    let file = window
        .dialog()
        .file()
        .add_filter("iCalendar", &["ics"])
        .blocking_pick_file()
        .ok_or("cancelled")?;
    let path = file.into_path().map_err(|_| "calendar")?;
    if !path
        .extension()
        .is_some_and(|s| s.eq_ignore_ascii_case("ics"))
    {
        return Err("calendar".into());
    }
    let raw = crate::platform::read_note(&path, 1_000_000).map_err(|_| "calendar")?;
    invitations(&raw, chrono::Utc::now().timestamp())
}

// Common Outlook identifiers use the Unicode CLDR world mappings. Resolve dates
// with the bundled rules, never with a guessed offset or a URL from the file.
fn zone(value: &str) -> Option<Tz> {
    let name = value
        .strip_prefix('"')
        .and_then(|v| v.strip_suffix('"'))
        .unwrap_or(value);
    let iana = match name {
        "China Standard Time" => "Asia/Shanghai",
        "Singapore Standard Time" => "Asia/Singapore",
        "Taipei Standard Time" => "Asia/Taipei",
        "Tokyo Standard Time" => "Asia/Tokyo",
        "Korea Standard Time" => "Asia/Seoul",
        "AUS Eastern Standard Time" => "Australia/Sydney",
        "GMT Standard Time" => "Europe/London",
        "W. Europe Standard Time" => "Europe/Berlin",
        "Eastern Standard Time" => "America/New_York",
        "Central Standard Time" => "America/Chicago",
        "Mountain Standard Time" => "America/Denver",
        "Pacific Standard Time" => "America/Los_Angeles",
        _ if name.contains('/') || name == "UTC" => name,
        _ => return None,
    };
    iana.parse().ok()
}

#[derive(Clone, Copy)]
struct Clock {
    wall: NaiveDateTime,
    zone: Option<Tz>,
}

impl Clock {
    fn on(self, date: NaiveDate) -> Option<i64> {
        let wall = date.and_time(self.wall.time());
        Some(match self.zone {
            Some(tz) => wall.and_local_timezone(tz).single()?.timestamp(),
            None => wall.and_local_timezone(Local).single()?.timestamp(),
        })
    }
}

fn time<'a>(value: &str, fields: impl Iterator<Item = &'a str>) -> Option<i64> {
    let clock = clock(value, fields)?;
    clock.on(clock.wall.date())
}

fn clock<'a>(value: &str, fields: impl Iterator<Item = &'a str>) -> Option<Clock> {
    let utc = value.ends_with('Z');
    let clock = value.strip_suffix('Z').unwrap_or(value);
    if clock.len() != 15 {
        return None;
    }
    let mut named = None;
    for field in fields {
        if field.eq_ignore_ascii_case("VALUE=DATE-TIME") {
            continue;
        }
        let (key, id) = field.split_once('=')?;
        if !key.eq_ignore_ascii_case("TZID") || utc || named.is_some() {
            return None;
        }
        named = Some(zone(id)?);
    }
    Some(Clock {
        wall: NaiveDateTime::parse_from_str(clock, "%Y%m%dT%H%M%S").ok()?,
        zone: if utc { Some(chrono_tz::UTC) } else { named },
    })
}

fn title(text: &str) -> String {
    let mut chars = text.chars();
    let mut out = String::new();
    while let Some(c) = chars.next() {
        match c {
            '\\' => match chars.next() {
                Some('n' | 'N') => out.push(' '),
                Some(c) => out.push(c),
                None => break,
            },
            _ => out.push(c),
        }
    }
    if out.contains('@') || out.contains("://") {
        return String::new();
    }
    out
}

fn event(
    lines: &[&str],
    duplicates: &HashSet<&str>,
    now: i64,
    budget: &mut usize,
) -> Option<Vec<Event>> {
    let (mut uid, mut rule) = (None, None);
    let mut excluded = HashSet::new();
    let (mut start, mut end) = (None, None);
    let mut summary = String::new();
    let mut attendees = Vec::new();
    let mut depth = 0usize;
    for line in lines {
        let (head, value) = line.split_once(':')?;
        let mut fields = head.split(';');
        let key = fields.next()?.to_ascii_uppercase();
        match key.as_str() {
            "BEGIN" => depth += 1,
            "END" => depth = depth.checked_sub(1)?,
            _ if depth != 0 => continue,
            "RDATE" | "RECURRENCE-ID" | "DURATION" | "EXRULE" => return None,
            "UID" => {
                if value.is_empty() || uid.replace(value).is_some() || duplicates.contains(value) {
                    return None;
                }
            }
            "RRULE" => {
                if fields.next().is_some() || rule.replace(value).is_some() {
                    return None;
                }
            }
            "EXDATE" => {
                for date in value.split(',') {
                    excluded.insert(time(date, fields.clone())?);
                }
            }
            "STATUS" if value.eq_ignore_ascii_case("CANCELLED") => return None,
            "DTSTART" | "DTEND" => {
                let slot = if key == "DTSTART" {
                    &mut start
                } else {
                    &mut end
                };
                if slot.replace(clock(value, fields)?).is_some() {
                    return None;
                }
            }
            "SUMMARY" => summary = title(value),
            "ATTENDEE"
                if value
                    .get(..7)
                    .is_some_and(|v| v.eq_ignore_ascii_case("mailto:")) =>
            {
                let mut name = None;
                for field in fields {
                    let (param, v) = field.split_once('=')?;
                    let v = v.trim_matches('"');
                    if param.eq_ignore_ascii_case("CUTYPE") && !v.eq_ignore_ascii_case("INDIVIDUAL")
                    {
                        name = None;
                        break;
                    }
                    if param.eq_ignore_ascii_case("CN") {
                        name = Some(v.to_owned());
                    }
                }
                if let Some(name) = name {
                    attendees.push(name);
                }
            }
            _ => {}
        }
    }
    if depth != 0 {
        return None;
    }
    let (start, end) = (start?, end?);
    let first = start.on(start.wall.date())?;
    let duration = end.on(end.wall.date())? - first;
    let starts = if let Some(rule) = rule {
        uid?;
        recurrence::starts(rule, start, duration, &excluded, now, budget)?
    } else if excluded.is_empty() {
        vec![first]
    } else {
        return None;
    };
    Some(
        starts
            .into_iter()
            .map(|at| Event {
                start: at,
                end: at + duration,
                title: summary.clone(),
                calendar: "iCalendar".into(),
                links: Vec::new(),
                attendees: attendees.clone(),
                attendee_count: 0,
            })
            .collect(),
    )
}

pub(super) fn invitations(raw: &str, now: i64) -> Result<Vec<Choice>, String> {
    let raw = raw
        .trim_start_matches('\u{feff}')
        .replace("\r\n", "\n")
        .replace("\n ", "")
        .replace("\n\t", "");
    let lines: Vec<_> = raw.lines().filter(|l| !l.is_empty()).collect();
    if !lines
        .first()
        .is_some_and(|l| l.eq_ignore_ascii_case("BEGIN:VCALENDAR"))
        || !lines
            .last()
            .is_some_and(|l| l.eq_ignore_ascii_case("END:VCALENDAR"))
        || lines
            .iter()
            .any(|l| l.eq_ignore_ascii_case("METHOD:CANCEL"))
    {
        return Err("calendar".into());
    }
    // A detached change or cancellation can follow its master in the file.
    // Skip all versions of that UID rather than offering an obsolete occurrence.
    let mut seen = HashSet::new();
    let mut duplicates = HashSet::new();
    for line in &lines {
        if let Some((head, value)) = line.split_once(':')
            && head
                .split(';')
                .next()
                .is_some_and(|key| key.eq_ignore_ascii_case("UID"))
            && !seen.insert(value)
        {
            duplicates.insert(value);
        }
    }
    let mut budget = 100_000;
    let mut supported = false;
    let mut events = Vec::new();
    let mut from = None;
    for (i, line) in lines.iter().enumerate() {
        if line.eq_ignore_ascii_case("BEGIN:VEVENT") {
            if from.replace(i + 1).is_some() {
                return Err("calendar".into());
            }
        } else if line.eq_ignore_ascii_case("END:VEVENT") {
            let block = &lines[from.take().ok_or("calendar")?..i];
            if let Some(items) = event(block, &duplicates, now, &mut budget) {
                supported = true;
                events.extend(items);
            } else if budget == 0 {
                return Err("calendar".into());
            }
        }
    }
    if from.is_some() || !supported {
        return Err("calendar".into());
    }
    events.sort_by_key(|e| e.start);
    Ok(event_choices(events, now).into_iter().take(100).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    const EVENT: &str = "BEGIN:VEVENT\r\nDTSTART:20270101T010000Z\r\nDTEND:20270101T020000Z\r\nSUMMARY:Pilot\\, deli\r\n very\r\nATTENDEE;CN=\"Sam Lee\":mailto:sam@example.invalid\r\nATTENDEE;CUTYPE=ROOM;CN=Room:mailto:room@example.invalid\r\nURL:https://zoom.us/j/123456789\r\nDESCRIPTION:Private\r\nBEGIN:VALARM\r\nSUMMARY:Private alarm\r\nEND:VALARM\r\nEND:VEVENT";
    #[test]
    fn prepares_overlapping_invitations_without_links_notes_or_addresses() {
        let now = time("20270101T003000Z", std::iter::empty()).unwrap();
        let other = EVENT.replace("Pilot", "Team");
        let file = format!("BEGIN:VCALENDAR\n{EVENT}\n{other}\nEND:VCALENDAR");
        let choices = invitations(&file, now).unwrap();
        assert_eq!(choices.len(), 2);
        assert_eq!(choices[0].title, "Pilot, delivery");
        assert_eq!(choices[0].attendees, ["Sam Lee"]);
        assert_ne!(choices[0].id, choices[1].id);
        let json = serde_json::to_string(&choices).unwrap();
        for excluded in ["Private", "Room", "@", "zoom.us"] {
            assert!(!json.contains(excluded));
        }
        assert!(invitations(&file, now + 7200).unwrap().is_empty());
    }

    #[test]
    fn prepares_the_same_call_across_zones_and_seasons() {
        let utc = |value| time(value, std::iter::empty()).unwrap();
        let file = format!("BEGIN:VCALENDAR\n{EVENT}\nEND:VCALENDAR")
            .replace(
                "DTSTART:20270101T010000Z",
                "DTSTART;VALUE=DATE-TIME;TZID=Asia/Shanghai:20270101T090000",
            )
            .replace(
                "DTEND:20270101T020000Z",
                "DTEND;TZID=\"Pacific Standard Time\":20261231T180000",
            );
        let choices = invitations(&file, utc("20270101T003000Z")).unwrap();
        assert_eq!(choices.len(), 1);
        assert_eq!(choices[0].start, utc("20270101T010000Z"));
        assert_eq!(choices[0].end, utc("20270101T020000Z"));
        assert_eq!(
            time(
                "20270701T180000",
                ["TZID=Pacific Standard Time"].into_iter()
            ),
            Some(utc("20270702T010000Z"))
        );
    }

    #[test]
    fn weekly_review_keeps_its_local_hour_and_exclusions_count_toward_the_limit() {
        let utc = |value| time(value, std::iter::empty()).unwrap();
        let file = "BEGIN:VCALENDAR\nBEGIN:VEVENT\nUID:review\n\
            DTSTART;TZID=America/New_York:20270308T090000\n\
            DTEND;TZID=America/New_York:20270308T093000\n\
            RRULE:FREQ=WEEKLY;BYDAY=MO;COUNT=3\n\
            EXDATE;TZID=America/New_York:20270322T090000\n\
            SUMMARY:Review\nEND:VEVENT\nEND:VCALENDAR";
        let first = invitations(file, utc("20270308T133000Z")).unwrap();
        assert_eq!(first[0].start, utc("20270308T140000Z"));
        let next = invitations(file, utc("20270315T131000Z")).unwrap();
        assert_eq!(next[0].start, utc("20270315T130000Z"));
        assert_eq!(next[0].end, utc("20270315T133000Z"));
        for now in ["20270315T110000Z", "20270322T130000Z", "20270329T130000Z"] {
            assert!(invitations(file, utc(now)).unwrap().is_empty());
        }
    }

    #[test]
    fn prepares_weekday_calls_and_skips_detached_changes() {
        let at = |value| time(value, std::iter::empty()).unwrap();
        let file = format!("BEGIN:VCALENDAR\n{EVENT}\nEND:VCALENDAR").replace(
            "DTSTART:",
            "UID:team\nRRULE:FREQ=DAILY;BYDAY=MO,TU,WE,TH,FR;UNTIL=20270104T010000Z\nDTSTART:",
        );
        assert!(
            invitations(&file, at("20270102T003000Z"))
                .unwrap()
                .is_empty()
        );
        assert_eq!(
            invitations(&file, at("20270104T003000Z")).unwrap()[0].title,
            "Pilot, delivery"
        );
        assert!(
            invitations(&file, at("20270105T003000Z"))
                .unwrap()
                .is_empty()
        );
        let every_other = file.replace(
            "DAILY;BYDAY=MO,TU,WE,TH,FR;UNTIL=20270104T010000Z",
            "WEEKLY;INTERVAL=2;WKST=SU",
        );
        assert!(
            invitations(&every_other, at("20270108T003000Z"))
                .unwrap()
                .is_empty()
        );
        assert_eq!(
            invitations(&every_other, at("20270115T003000Z"))
                .unwrap()
                .len(),
            1
        );
        let changed = file.replace("END:VCALENDAR", "BEGIN:VEVENT\nUID:team\nRECURRENCE-ID:20270104T010000Z\nSTATUS:CANCELLED\nEND:VEVENT\nEND:VCALENDAR");
        assert!(invitations(&changed, at("20270104T003000Z")).is_err());
        assert!(invitations(&file.replace("DAILY", "MONTHLY"), at("20270101T003000Z")).is_err());
    }

    #[test]
    fn does_not_guess_a_missing_uid_or_time_zone() {
        for clock in ["20270314T023000", "20271107T013000"] {
            assert!(time(clock, ["TZID=America/New_York"].into_iter()).is_none());
        }
        assert!(time("20270101T120000", ["TZID=Unknown/City"].into_iter()).is_none());
        let file = format!("BEGIN:VCALENDAR\n{EVENT}\nEND:VCALENDAR");
        assert!(time("20270101T120000", std::iter::empty()).is_some());
        for invalid in [
            "DTSTART;TZID=Europe/London",
            "RRULE:FREQ=WEEKLY\nDTSTART",
            "STATUS:CANCELLED\nDTSTART",
            "DTSTART;VALUE=DATE",
        ] {
            assert!(invitations(&file.replace("DTSTART", invalid), 0).is_err());
        }
    }
}
