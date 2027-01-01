//! One selected invitation. Only timed, non-recurring events are eligible for preparation.
use super::{Choice, Event, event_choices};
use chrono::{Local, NaiveDateTime};
use chrono_tz::Tz;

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

fn time<'a>(value: &str, fields: impl Iterator<Item = &'a str>) -> Option<i64> {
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
    let dt = NaiveDateTime::parse_from_str(clock, "%Y%m%dT%H%M%S").ok()?;
    Some(if utc {
        dt.and_utc().timestamp()
    } else if let Some(tz) = named {
        dt.and_local_timezone(tz).single()?.timestamp()
    } else {
        dt.and_local_timezone(Local).single()?.timestamp()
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

fn event(lines: &[&str]) -> Option<Event> {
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
            "RRULE" | "RDATE" | "RECURRENCE-ID" | "EXDATE" | "DURATION" => return None,
            "STATUS" if value.eq_ignore_ascii_case("CANCELLED") => return None,
            "DTSTART" | "DTEND" => {
                let slot = if key == "DTSTART" {
                    &mut start
                } else {
                    &mut end
                };
                if slot.replace(time(value, fields)?).is_some() {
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
    Some(Event {
        start: start?,
        end: end?,
        title: summary,
        calendar: "iCalendar".into(),
        links: Vec::new(),
        attendees,
        attendee_count: 0,
    })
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
    let mut events = Vec::new();
    let mut from = None;
    for (i, line) in lines.iter().enumerate() {
        if line.eq_ignore_ascii_case("BEGIN:VEVENT") {
            if from.replace(i + 1).is_some() {
                return Err("calendar".into());
            }
        } else if line.eq_ignore_ascii_case("END:VEVENT") {
            let block = &lines[from.take().ok_or("calendar")?..i];
            if let Some(item) = event(block) {
                events.push(item);
            }
        }
    }
    if from.is_some() || events.is_empty() {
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
    fn does_not_guess_a_recurrence_or_time_zone() {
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
