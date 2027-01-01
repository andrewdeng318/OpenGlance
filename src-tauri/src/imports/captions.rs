//! Read a bounded local text file into the existing import review, without decoding audio.
mod session;
mod txt;
use super::{Candidate, HashMap, Serialize, Uuid, speech::Turn};
use std::{fs, io::Read, path::Path};

const MAX_BYTES: u64 = 4_000_000;
const MAX_TURNS: usize = 5_000;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Draft {
    pub candidate: Candidate,
    names: HashMap<usize, String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    started_at: Option<chrono::DateTime<chrono::Utc>>,
}

impl Draft {
    pub fn duration(&self) -> usize {
        self.candidate
            .turns
            .iter()
            .map(|t| t.end_ms)
            .max()
            .unwrap_or_default()
    }
}

pub(super) fn read(path: &Path, ext: &str) -> Result<Draft, String> {
    let info = fs::symlink_metadata(path).map_err(|_| "file")?;
    if !info.is_file() || info.len() > MAX_BYTES {
        return Err("captions".into());
    }
    let mut raw = String::new();
    fs::File::open(path)
        .map_err(|_| "file")?
        .take(MAX_BYTES + 1)
        .read_to_string(&mut raw)
        .map_err(|_| "captions")?;
    if raw.len() as u64 > MAX_BYTES || raw.contains('\0') {
        return Err("captions".into());
    }
    match ext {
        "json" => {
            if let Ok(session) =
                serde_json::from_str::<session::Transcript>(raw.trim_start_matches('\u{feff}'))
            {
                return session.review().ok_or_else(|| "sessionJson".into());
            }
            let turns = super::speech::file_segments(&raw, MAX_TURNS).ok_or("timedJson")?;
            Ok(Draft {
                candidate: Candidate {
                    id: Uuid::new_v4(),
                    turns,
                },
                names: HashMap::new(),
                started_at: None,
            })
        }
        "txt" => txt::parse(&raw).ok_or_else(|| "timedText".into()),
        "srt" | "vtt" => parse(&raw, ext == "vtt").ok_or_else(|| "captions".into()),
        _ => Err("file".into()),
    }
}

fn timestamp(input: &str, vtt: bool) -> Option<usize> {
    let (clock, fraction) = input.split_once(if vtt { '.' } else { ',' })?;
    let number = |s: &str, len| {
        (s.len() == len && s.bytes().all(|c| c.is_ascii_digit()))
            .then(|| s.parse::<usize>().ok())
            .flatten()
    };
    let mut parts = clock.rsplit(':');
    let seconds = number(parts.next()?, 2)?;
    let minutes = number(parts.next()?, 2)?;
    let hours = match parts.next() {
        None if vtt => 0,
        Some(h) => number(h, 2)?,
        _ => return None,
    };
    if parts.next().is_some() || seconds >= 60 || minutes >= 60 {
        return None;
    }
    Some(((hours * 60 + minutes) * 60 + seconds) * 1000 + number(fraction, 3)?)
}

fn decode(text: &str) -> String {
    text.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&nbsp;", " ")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&amp;", "&")
}

// Discard known presentation tags only. Literal angle brackets in speech remain text.
fn speech(line: &str) -> String {
    let mut out = String::new();
    let mut rest = line;
    while let Some((before, after)) = rest.split_once('<') {
        out.push_str(before);
        let Some((tag, tail)) = after.split_once('>') else {
            out.push('<');
            out.push_str(after);
            rest = "";
            break;
        };
        let kind = tag
            .trim_start_matches('/')
            .split([' ', '.'])
            .next()
            .unwrap_or_default();
        if !matches!(
            kind,
            "i" | "b" | "u" | "c" | "lang" | "font" | "ruby" | "rt"
        ) && timestamp(tag, true).is_none()
        {
            out.push('<');
            out.push_str(tag);
            out.push('>');
        }
        rest = tail;
    }
    out.push_str(rest);
    decode(&out)
}

fn parse(raw: &str, vtt: bool) -> Option<Draft> {
    let raw = raw
        .trim_start_matches('\u{feff}')
        .replace("\r\n", "\n")
        .replace('\r', "\n");
    let mut lines = raw.lines().map(str::trim).peekable();
    if vtt {
        let header = lines.next()?;
        if header.split_whitespace().next()? != "WEBVTT" || header.contains("-->") {
            return None;
        }
        for line in lines.by_ref().take_while(|line| !line.is_empty()) {
            if line.contains("-->") {
                return None;
            }
        }
    }
    let mut rows = Vec::new();
    while let Some(start) = lines.next() {
        if start.is_empty() {
            continue;
        }
        let mut block = lines.by_ref().take_while(|line| !line.is_empty());
        if vtt
            && (matches!(start, "STYLE" | "REGION")
                || start.split_whitespace().next() == Some("NOTE"))
        {
            if block.any(|line| line.contains("-->")) {
                return None;
            }
            continue;
        }
        let timing = if start.contains("-->") {
            start
        } else {
            if !vtt && !start.bytes().all(|c| c.is_ascii_digit()) {
                return None;
            }
            block.next()?
        };
        let (from, to) = timing.split_once("-->")?;
        let start_ms = timestamp(from.trim(), vtt)?;
        let mut end = to.split_whitespace();
        let end_ms = timestamp(end.next()?, vtt)?;
        if start_ms >= end_ms
            || end_ms > 7_200_000
            || end.any(|opt| !vtt || !opt.contains(':') || opt.contains("-->"))
        {
            return None;
        }
        let mut text = String::new();
        for line in block {
            if line.contains("-->") {
                return None;
            }
            if !text.is_empty() {
                text.push(' ');
            }
            text.push_str(line);
        }
        // A single explicit WebVTT voice is reviewable. Never guess names from punctuation.
        let mut name = None;
        let mut body = text.as_str();
        if vtt && let Some(voice) = body.strip_prefix("<v ") {
            let (label, rest) = voice.split_once('>')?;
            let words = rest.strip_suffix("</v>").unwrap_or(rest);
            if !words.contains("<v ") && !words.contains("</v>") {
                let label = decode(label.trim());
                if label.is_empty()
                    || label.chars().count() > 120
                    || label.chars().any(char::is_control)
                {
                    return None;
                }
                name = Some(label);
                body = words;
            }
        }
        let text = speech(body)
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        if text.is_empty() || text.len() > 64_000 || rows.len() >= MAX_TURNS {
            return None;
        }
        rows.push((
            Turn {
                start_ms,
                end_ms,
                text,
                cluster: None,
            },
            name,
        ));
    }
    draft(rows)
}

fn draft(mut rows: Vec<(Turn, Option<String>)>) -> Option<Draft> {
    if rows.is_empty() {
        return None;
    }
    rows.sort_by_key(|(t, _)| t.start_ms);
    let mut groups = HashMap::new();
    let mut names = HashMap::new();
    let mut turns = Vec::with_capacity(rows.len());
    for (mut turn, name) in rows {
        if let Some(name) = name {
            let next = groups.len();
            turn.cluster = Some(*groups.entry(name.clone()).or_insert(next));
            names.insert(turns.len(), name);
        }
        turns.push(turn);
    }
    Some(Draft {
        candidate: Candidate {
            id: Uuid::new_v4(),
            turns,
        },
        names,
        started_at: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        archive,
        imports::{Approval, Recording, Source, save},
        state::Settings,
    };
    use std::sync::Arc;

    #[test]
    fn timed_transcripts_use_reviewed_names_and_relative_times_in_a_new_archive() {
        let srt = "\u{feff}1\r\n00:00:02,050 --> 00:00:04,000\r\nA &amp; B\r\n请确认\r\n\r\n2\r\n00:00:04,000 --> 00:00:05,010\r\n&lt;test&gt;";
        let web = "WEBVTT\nKind: captions\n\nNOTE private\nkeep this out\n\nSTYLE\n::cue { color: red }\n\nfirst\n00:02.050 --> 00:04.000 align:start\n<v Pat><i>A &amp; B</i>\n请确认</v>\n\n00:04.000 --> 00:05.010\n<v Pat>&lt;test&gt;";
        let text = "[00:02.050]\tPat\tA & B 请确认\nPat 0:04.000\n<test>";
        let json = r#"{"text":"ignored","segments":[
          {"start":4,"end":5.01,"text":"<test>","speaker":"S2"},
          {"start":2.05,"end":4,"text":"A & B 请确认","speaker":"S2","words":[]}
        ]}"#;
        for (ext, raw) in [("srt", srt), ("vtt", web), ("txt", text), ("json", json)] {
            let id = Uuid::new_v4();
            let dir = std::env::temp_dir().join(format!("og-captions-{id}"));
            fs::create_dir(&dir).unwrap();
            let path = dir.join(format!("test.{ext}"));
            fs::write(&path, raw).unwrap();
            let draft = read(&path, ext).unwrap();
            assert_eq!(draft.candidate.turns.len(), 2);
            if ext == "json" {
                assert!(draft.names.is_empty());
                assert!(draft.candidate.turns.iter().all(|t| t.cluster == Some(0)));
            } else if ext != "srt" {
                assert_eq!(draft.names[&0], "Pat");
                assert_eq!(draft.candidate.turns[1].cluster, Some(0));
            } else {
                assert!(draft.names.is_empty());
            }
            let revision = draft.candidate.id;
            let input = Recording {
                source: Source {
                    id,
                    name: "sample".into(),
                    duration_ms: draft.duration(),
                },
                samples: Arc::new(vec![]),
                job: None,
                candidate: Some(draft.candidate),
            };
            let start = "2026-12-31T23:59:58Z".parse().unwrap();
            let approve = || Approval {
                id,
                revision,
                started_at: start,
                series_id: None,
                title: String::new(),
                names: HashMap::from([(1, "Lee".into())]),
            };
            let mut settings = Settings {
                save_transcripts: false,
                mirror_folder: Some(dir.join("mirror").to_string_lossy().into_owned()),
                ..Settings::default()
            };
            assert!(matches!(save(&dir,&settings,&input,approve()),Err(e) if e=="disabled"));
            settings.save_transcripts = true;
            let outcome = save(&dir, &settings, &input, approve()).unwrap();
            let archive::SavedDetail::Json(r) =
                archive::read_session_in_dir(&dir, &outcome.session_id).unwrap()
            else {
                panic!()
            };
            assert_eq!(r.segments.len(), 2);
            assert_eq!(r.segments[0].text, "A & B 请确认");
            assert_eq!(r.segments[1].text, "<test>");
            assert_eq!((r.segments[0].timestamp - start).num_milliseconds(), 2050);
            assert_eq!(
                (r.ended_at.unwrap() - start).num_milliseconds(),
                if ext == "txt" { 7000 } else { 5010 }
            );
            assert_eq!(r.speaker_names.len(), 1);
            assert_eq!(r.speaker_names[&r.segments[1].segment_id], "Lee");
            assert!(!dir.join("mirror").exists());
            assert_eq!(fs::read_to_string(path).unwrap(), raw);
            fs::remove_dir_all(dir).unwrap();
        }
    }

    #[test]
    fn timed_json_accepts_plain_speech_and_rejects_incomplete_segments() {
        let first = r#"{"start":0,"end":1.25,"text":"Keep <this>."}"#;
        let parse = |rows: &str| {
            super::super::speech::file_segments(
                &format!("\u{feff}{{\"segments\":[{rows}]}}"),
                MAX_TURNS,
            )
        };
        let turns = parse(first).unwrap();
        assert_eq!(turns[0].end_ms, 1250);
        assert_eq!(turns[0].cluster, None);
        assert_eq!(turns[0].text, "Keep <this>.");
        for broken in [
            r#"{"text":"No start"}"#,
            r#"{"start":2,"end":1,"text":"Reversed"}"#,
            r#"{"start":3,"end":4,"text":" "}"#,
            r#"{"start":4,"end":7201,"text":"Too long"}"#,
        ] {
            assert!(parse(&format!("{first},{broken}")).is_none());
        }
    }

    #[test]
    fn rejects_a_damaged_file_instead_of_importing_the_prefix() {
        let first = "1\n00:00:01,000 --> 00:00:02,000\nOK\n\n";
        for broken in [
            "2\n00:00:03,000 --> 00:00:02,000\nBad",
            "2\n00:00:02,000 --> 03:00:00,000\nLong",
            "2\nmissing timing",
        ] {
            assert!(parse(&format!("{first}{broken}"), false).is_none());
        }
    }
}
