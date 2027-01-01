//! On-demand calendar reads. Only opaque event handles and checked hosts leave native code.
#[cfg(any(windows, test))]
mod ical;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tauri::WebviewWindow;

#[cfg(target_os = "macos")]
fn read_calendar(request: bool) -> Result<String, String> {
    use std::ffi::{CStr, c_char};
    unsafe extern "C" {
        fn og_calendar_events(request: bool) -> *mut c_char;
        fn free(ptr: *mut std::ffi::c_void);
    }
    let ptr = unsafe { og_calendar_events(request) };
    if ptr.is_null() {
        return Err("access".into());
    }
    let value = unsafe { CStr::from_ptr(ptr) }
        .to_string_lossy()
        .into_owned();
    unsafe { free(ptr.cast()) };
    Ok(value)
}

#[cfg(target_os = "macos")]
fn open_invitation(url: &str) -> Result<(), String> {
    unsafe extern "C" {
        fn og_calendar_open(url: *const std::ffi::c_char) -> bool;
    }
    let value = std::ffi::CString::new(url).map_err(|_| "link")?;
    if unsafe { og_calendar_open(value.as_ptr()) } {
        Ok(())
    } else {
        Err("link".into())
    }
}
#[cfg(not(any(windows, target_os = "macos")))]
fn read_calendar(_: bool) -> Result<String, String> {
    Err("unsupported".into())
}
#[cfg(not(target_os = "macos"))]
fn open_invitation(_: &str) -> Result<(), String> {
    Err("unsupported".into())
}

use url::Url;

use std::collections::HashSet;

#[derive(Deserialize)]
struct Event {
    title: String,
    #[serde(default)]
    calendar: String,
    start: i64,
    end: i64,
    links: Vec<String>,
    #[serde(default)]
    attendees: Vec<String>,
    #[serde(default, rename = "attendeeCount")]
    attendee_count: usize,
}

#[derive(Serialize)]
pub struct Choice {
    id: String,
    title: String,
    calendar: String,
    start: i64,
    end: i64,
    host: Option<String>,
    attendees: Vec<String>,
    #[serde(rename = "attendeeCount")]
    attendee_count: usize,
    #[serde(skip)]
    link: Option<Url>,
}

fn clean_display(value: String, limit: usize) -> String {
    value
        .chars()
        .filter(|c| {
            !c.is_control()
                && !matches!(
                    c,
                    '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'
                )
        })
        .take(limit)
        .collect()
}

fn sanitize_attendees(raw: Vec<String>) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for entry in raw {
        let cleaned = clean_display(entry, 256)
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        let lower = cleaned.to_lowercase();
        if cleaned.is_empty()
            || cleaned.contains('@')
            || cleaned.contains("://")
            || lower.starts_with("mailto:")
            || lower.starts_with("http:")
            || lower.starts_with("https:")
        {
            continue;
        }
        let bounded: String = cleaned.chars().take(64).collect();
        let key = bounded.to_lowercase();
        if seen.insert(key) {
            out.push(bounded);
            if out.len() == 12 {
                break;
            }
        }
    }
    out
}

fn meeting_url(value: &str) -> Option<Url> {
    let url = Url::parse(value).ok()?;
    if url.scheme() != "https"
        || !url.username().is_empty()
        || url.password().is_some()
        || url.port().is_some()
    {
        return None;
    }
    let path = url.path();
    let ok = match url.host_str()? {
        "meet.google.com" => path.strip_prefix('/').is_some_and(|id| {
            id.len() == 12
                && id.bytes().enumerate().all(|(i, b)| match i {
                    3 | 8 => b == b'-',
                    _ => b.is_ascii_lowercase(),
                })
        }),
        "teams.microsoft.com" | "teams.live.com" => {
            path.starts_with("/l/meetup-join/") || path.starts_with("/meet/")
        }
        host if host == "zoom.us" || host.ends_with(".zoom.us") => {
            path.strip_prefix("/j/").is_some_and(|id| {
                (9..=11).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_digit())
            })
        }
        _ => false,
    };
    ok.then_some(url)
}

#[cfg(any(not(windows), test))]
fn choices(raw: &str, now: i64) -> Result<Vec<Choice>, String> {
    let rows: Vec<Event> = serde_json::from_str(raw).map_err(|_| "calendar")?;
    Ok(event_choices(rows, now))
}

fn event_choices(rows: Vec<Event>, now: i64) -> Vec<Choice> {
    rows.into_iter()
        .filter(|e| e.end > now && e.start < now + 7200 && e.start < e.end)
        .map(|e| {
            let link = e.links.iter().find_map(|s| meeting_url(s));
            let host = link.as_ref().and_then(Url::host_str).map(str::to_owned);
            let title = clean_display(e.title, 120);
            let calendar = clean_display(e.calendar, 120);
            let attendees = sanitize_attendees(e.attendees);
            let attendee_count = e.attendee_count.max(attendees.len());
            let key = serde_json::to_vec(&(
                &title,
                &calendar,
                e.start,
                e.end,
                link.as_ref().map(Url::as_str),
            ))
            .unwrap();
            Choice {
                id: Sha256::digest(key)
                    .iter()
                    .map(|byte| format!("{byte:02x}"))
                    .collect(),
                title,
                calendar,
                start: e.start,
                end: e.end,
                host,
                attendees,
                attendee_count,
                link,
            }
        })
        .collect()
}

#[tauri::command]
pub async fn calendar_events(
    window: WebviewWindow,
    open_id: Option<String>,
) -> Result<Vec<Choice>, String> {
    crate::require_main_window(&window)?;
    tauri::async_runtime::spawn_blocking(move || {
        #[cfg(windows)]
        let events = if open_id.is_some() {
            return Err("unsupported".into());
        } else {
            ical::pick(&window)?
        };
        #[cfg(not(windows))]
        let raw = read_calendar(open_id.is_none())?;
        #[cfg(not(windows))]
        let events = choices(&raw, chrono::Utc::now().timestamp())?;
        if let Some(id) = open_id {
            // Never accept a URL from the webview. A changed or revoked invitation requires refresh.
            let url = events
                .iter()
                .find(|e| e.id == id)
                .and_then(|e| e.link.as_ref())
                .ok_or("changed")?;
            open_invitation(url.as_str())?;
            return Ok(Vec::new());
        }
        Ok::<_, String>(events)
    })
    .await
    .map_err(|_| "calendar")?
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_supported_meeting_paths_and_hosts() {
        for url in [
            "https://us02web.zoom.us/j/123456789?pwd=example",
            "https://teams.microsoft.com/l/meetup-join/example",
            "https://meet.google.com/abc-defg-hij",
        ] {
            assert!(meeting_url(url).is_some());
        }
        for url in [
            "https://zoom.us.evil.invalid/j/123456789",
            "https://zoom.us/redirect",
            "https://evil.invalid@zoom.us/j/123456789",
            "https://meet.google.com:8888/abc-defg-hij",
            "http://teams.microsoft.com/meet/1",
            "file:///etc/example",
        ] {
            assert!(meeting_url(url).is_none());
        }
    }
    #[test]
    fn matching_titles_and_times_retain_the_source_calendar() {
        let raw = r#"[{"title":"North","calendar":"Team","start":900,"end":1500,"links":["https://zoom.us/j/123456789"]},
            {"title":"North","calendar":"Partner","start":900,"end":1500,"links":["https://zoom.us/j/987654321"]}]"#;
        let rows = choices(raw, 1000).unwrap();
        assert_ne!(rows[0].id, rows[1].id);
        assert_eq!(rows[0].calendar, "Team");
        assert_eq!(rows[1].calendar, "Partner");
    }
    #[test]
    fn overlaps_are_choices_and_invite_secrets_do_not_reach_the_ui() {
        let raw = r#"[{"title":"North","start":900,"end":1500,"links":["https://zoom.us/j/123456789?pwd=test"]},
            {"title":"North 2","start":1100,"end":1600,"links":[]},
            {"title":"Ended","start":800,"end":1000,"links":[]},
            {"title":"Later","start":8200,"end":8800,"links":[]}]"#;
        let rows = choices(raw, 1000).unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].host.as_deref(), Some("zoom.us"));
        assert!(rows[1].host.is_none());
        assert!(!serde_json::to_string(&rows).unwrap().contains("pwd"));
        assert_ne!(
            rows[0].id,
            choices(&raw.replace("pwd=test", "pwd=updated"), 1000).unwrap()[0].id
        );
    }
    #[test]
    fn attendees_keep_bounded_display_names_without_emails_or_urls() {
        let names: Vec<String> = (1..=16).map(|i| format!("\"Member {i}\"")).collect();
        let raw = format!(
            r#"[{{"title":"Review","start":900,"end":1500,"links":[],"attendees":["  Alice\u202e  Chen  ","alice chen","bob@example.com","mailto:carol@example.com","https://evil.invalid/p","   ",{}],"attendeeCount":18}}]"#,
            names.join(",")
        );
        let rows = choices(&raw, 1000).unwrap();
        let serialized = serde_json::to_string(&rows).unwrap();
        assert!(!serialized.contains('@'));
        assert!(!serialized.contains("mailto:"));
        assert!(!serialized.contains("evil.invalid"));
        assert!(!serialized.contains('\u{202e}'));
        assert_eq!(rows[0].attendees.len(), 12);
        assert_eq!(rows[0].attendees[0], "Alice Chen");
        assert_eq!(rows[0].attendees[1], "Member 1");
        assert_eq!(rows[0].attendee_count, 18);
    }
}
