//! One explicit export from a saved transcript. No review text, private notes or audio.
use super::{
    AppHandle, AppState, Arc, Deserialize, Language, Path, SavedDetail, Settings, State, Uuid,
    WebviewWindow, archive,
};
use chrono::{DateTime, Utc};
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, fs::OpenOptions, io::Write};
use tauri_plugin_dialog::DialogExt;

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    Srt,
    Vtt,
    Txt,
}

impl Format {
    fn ext(self) -> &'static str {
        match self {
            Self::Srt => "srt",
            Self::Vtt => "vtt",
            Self::Txt => "txt",
        }
    }

    fn clock(self, ms: u64) -> String {
        let separator = match self {
            Self::Srt => ',',
            Self::Vtt | Self::Txt => '.',
        };
        format!(
            "{:02}:{:02}:{:02}{separator}{:03}",
            ms / 3_600_000,
            ms / 60_000 % 60,
            ms / 1000 % 60,
            ms % 1000
        )
    }
}

// Tie the file picker to the viewed speech, independent of speaker map iteration order.
pub(super) fn key(detail: &SavedDetail) -> Result<String, String> {
    let mut hash = Sha256::new();
    match detail {
        SavedDetail::Json(r) => {
            let speakers: BTreeMap<_, _> = r.speaker_names.iter().collect();
            hash.update(
                serde_json::to_vec(&(
                    &r.session_id,
                    r.started_at,
                    r.ended_at,
                    &r.segments,
                    speakers,
                ))
                .map_err(|_| "storage")?,
            );
        }
        SavedDetail::Markdown(raw) => hash.update(raw.as_bytes()),
    }
    Ok(hash.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

fn millis(start: DateTime<Utc>, time: DateTime<Utc>) -> u64 {
    (time - start).num_milliseconds().max(0) as u64
}

fn plain(text: &str) -> String {
    text.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .replace('\0', "")
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn render(
    dir: &Path,
    id: Uuid,
    detail: &SavedDetail,
    format: Format,
) -> Result<(String, usize), String> {
    let markdown = match detail {
        SavedDetail::Markdown(raw) => crate::chapters::markdown_transcript(raw),
        SavedDetail::Json(_) => Default::default(),
    };
    let (started, ended, turns) = match detail {
        SavedDetail::Json(r) if r.session_id == id.to_string() => {
            (r.started_at, r.ended_at, r.segments.as_slice())
        }
        SavedDetail::Markdown(raw) => {
            let info = archive::parse_markdown_summary(raw).ok_or("stale")?;
            if info.session_id != id.to_string() {
                return Err("stale".into());
            }
            (info.started_at, info.ended_at, markdown.turns.as_slice())
        }
        _ => return Err("stale".into()),
    };
    let end = millis(started, ended.ok_or("stale")?);
    let txt = matches!(format, Format::Txt);
    let recording = if !txt && matches!(detail, SavedDetail::Json(_)) {
        crate::playback::markers(dir, id)
    } else {
        None
    };
    let mut cues = BTreeMap::<u64, Vec<String>>::new();
    let mut limit = end;
    let field = |value: &str| {
        if txt {
            value
                .replace(['\t', '\r', '\n'], " ")
                .replace('\0', "")
                .trim()
                .to_owned()
        } else {
            plain(value)
        }
    };
    for turn in turns {
        let text = field(&turn.text);
        if text.is_empty() {
            continue;
        }
        let speaker = match detail {
            SavedDetail::Json(r) => r.speaker_names.get(&turn.segment_id),
            SavedDetail::Markdown(_) => markdown.speakers.get(&turn.segment_id).or_else(|| {
                // Imported Markdown places a confirmed name in the source column.
                (!matches!(
                    turn.channel.as_str(),
                    "microphone" | "system_audio" | "imported"
                ))
                .then_some(&turn.channel)
            }),
        };
        let name = speaker.map(|s| field(s)).unwrap_or_default();
        if txt {
            // Keep simultaneous turns distinct and independent of recording pauses.
            let start = millis(started, turn.timestamp);
            cues.entry(start)
                .or_default()
                .push(format!("{}\t{name}\t{text}\n", format.clock(start)));
            continue;
        }
        let line = if name.is_empty() {
            text
        } else {
            format!("{name}: {text}")
        };
        let offset = recording.as_ref().and_then(|(duration, markers)| {
            let ms = *markers.get(&turn.segment_id)?;
            if ms >= *duration {
                return None;
            }
            limit = *duration;
            Some(ms)
        });
        let start = offset.unwrap_or_else(|| millis(started, turn.timestamp));
        cues.entry(start).or_default().push(line);
    }
    if cues.is_empty() {
        return Err("empty".into());
    }
    let count = cues.len();
    let mut output = match format {
        Format::Vtt => String::from("WEBVTT\n\n"),
        Format::Srt => String::new(),
        Format::Txt => {
            let turns = cues.values().map(Vec::len).sum();
            return Ok((cues.into_values().flatten().collect(), turns));
        }
    };
    let mut ordered = cues.into_iter().peekable();
    let mut number = 0;
    while let Some((start, lines)) = ordered.next() {
        number += 1;
        // There is no stored word end time. Bound each cue by the next start or six seconds.
        let mut stop = start + 6000;
        if let Some((next, _)) = ordered.peek() {
            stop = stop.min(*next);
        }
        if limit > start {
            stop = stop.min(limit);
        }
        output.push_str(&format!(
            "{number}\n{} --> {}\n{}\n\n",
            format.clock(start),
            format.clock(stop),
            lines.join("\n")
        ));
    }
    Ok((output, count))
}

fn write_new(path: &Path, format: Format, text: &str) -> Result<(), String> {
    if !path
        .extension()
        .and_then(|s| s.to_str())
        .is_some_and(|s| s.eq_ignore_ascii_case(format.ext()))
    {
        return Err("extension".into());
    }
    let mut options = OpenOptions::new();
    options.create_new(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(path).map_err(|e| {
        if e.kind() == std::io::ErrorKind::AlreadyExists {
            "exists"
        } else {
            "storage"
        }
    })?;
    file.write_all(text.as_bytes())
        .and_then(|_| file.sync_all())
        .map_err(|_| "storage".into())
}

fn allowed(settings: &Settings) -> Result<(), String> {
    if settings.save_transcripts && settings.save_answers {
        Ok(())
    } else {
        Err("disabled".into())
    }
}

fn prepare(
    dir: &Path,
    id: Uuid,
    expected: &str,
    format: Format,
) -> Result<(String, usize), String> {
    let detail = archive::read_session_in_dir(dir, &id.to_string()).map_err(|_| "stale")?;
    if key(&detail)? != expected {
        return Err("stale".into());
    }
    render(dir, id, &detail, format)
}

#[tauri::command]
pub async fn export_subtitles(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, Arc<AppState>>,
    session_id: Uuid,
    subtitle_key: String,
    format: Format,
) -> Result<Option<usize>, String> {
    crate::require_main_window(&window)?;
    let zh = {
        let inner = state.inner.lock().await;
        allowed(&inner.settings)?;
        matches!(inner.settings.language, Language::Zh)
    };
    let title = if zh {
        "导出会议原话与发言人（时间为估算值）"
    } else {
        "Export speech and speaker names with estimated timing"
    };
    let ext = format.ext();
    let Some(file) = app
        .dialog()
        .file()
        .set_title(title)
        .add_filter(ext.to_uppercase(), &[ext])
        .set_file_name(format!("OpenGlance.{ext}"))
        .blocking_save_file()
    else {
        return Ok(None);
    };
    let path = file.into_path().map_err(|_| "storage")?;
    // Never hold an archive or settings lock while the native dialog is open.
    let _lock = state.archive_lock.lock().await;
    let (output, count) = tauri::async_runtime::spawn_blocking(move || {
        prepare(
            &archive::sessions_dir(&app)?,
            session_id,
            &subtitle_key,
            format,
        )
    })
    .await
    .map_err(|_| "storage")??;
    allowed(&state.inner.lock().await.settings)?;
    tauri::async_runtime::spawn_blocking(move || write_new(&path, format, &output))
        .await
        .map_err(|_| "storage")??;
    Ok(Some(count))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{ModelMode, SessionRecord, TranscriptSegment};
    use chrono::Duration;
    use std::fs;

    fn sample() -> SessionRecord {
        let mut r = SessionRecord::new(ModelMode::Local);
        r.started_at = "2026-12-31T23:59:58Z".parse().unwrap();
        r.ended_at = Some(r.started_at + Duration::seconds(12));
        for (at, speaker, text) in [
            (2, "Lee", "A & B"),
            (2, "Casey", "确认 <test>"),
            (5, "Lee", "Ship on Friday"),
        ] {
            let id = Uuid::new_v4().to_string();
            r.speaker_names.insert(id.clone(), speaker.into());
            r.segments.push(TranscriptSegment {
                segment_id: id,
                channel: "system_audio".into(),
                text: text.into(),
                timestamp: r.started_at + Duration::seconds(at),
            });
        }
        r
    }

    #[test]
    fn both_archives_export_only_speech_and_preserve_existing_files() {
        for json in [true, false] {
            let r = sample();
            let id = Uuid::parse_str(&r.session_id).unwrap();
            let dir = std::env::temp_dir().join(format!("og-subtitles-{id}"));
            fs::create_dir(&dir).unwrap();
            let settings = Settings {
                export_json: json,
                export_markdown: !json,
                ..Settings::default()
            };
            archive::persist_session_in_dir(&dir, &r, &settings, &Default::default());
            if !json {
                let md = fs::read_dir(&dir)
                    .unwrap()
                    .flatten()
                    .map(|entry| entry.path())
                    .find(|p| p.extension().is_some_and(|ext| ext == "md"))
                    .unwrap();
                writeln!(
                    OpenOptions::new().append(true).open(md).unwrap(),
                    "\n## Answers\n- **[microphone]** (00:00:04): private"
                )
                .unwrap();
            }
            let saved = super::super::open(&dir, &r.session_id).unwrap();
            for format in [Format::Srt, Format::Vtt, Format::Txt] {
                let (content, n) = prepare(&dir, id, &saved.subtitle_key, format).unwrap();
                assert_eq!(n, if matches!(format, Format::Txt) { 3 } else { 2 });
                let srt = "1\n00:00:02,000 --> 00:00:05,000\nLee: A &amp; B\nCasey: 确认 &lt;test&gt;\n\n2\n00:00:05,000 --> 00:00:11,000\nLee: Ship on Friday\n\n";
                match format {
                    Format::Srt => assert_eq!(content, srt),
                    Format::Txt => assert_eq!(
                        content,
                        "00:00:02.000\tLee\tA & B\n00:00:02.000\tCasey\t确认 <test>\n00:00:05.000\tLee\tShip on Friday\n"
                    ),
                    Format::Vtt => {
                        assert_eq!(content, format!("WEBVTT\n\n{}", srt.replace(',', ".")))
                    }
                }
                let path = dir.join(format!("speech.{}", format.ext()));
                write_new(&path, format, &content).unwrap();
                assert_eq!(write_new(&path, format, "replace").unwrap_err(), "exists");
                assert_eq!(fs::read_to_string(&path).unwrap(), content);
                assert_eq!(prepare(&dir, id, "outdated", format).unwrap_err(), "stale");
            }
            assert_eq!(
                allowed(&Settings {
                    save_transcripts: false,
                    ..settings
                })
                .unwrap_err(),
                "disabled"
            );
            fs::remove_dir_all(dir).unwrap();
        }
    }

    #[tokio::test]
    async fn retained_audio_places_the_cue_on_the_playback_clock() {
        let mut r = sample();
        r.segments.truncate(1);
        let id = Uuid::parse_str(&r.session_id).unwrap();
        let dir = std::env::temp_dir().join(format!("og-subtitles-{id}"));
        fs::create_dir(&dir).unwrap();
        let capture = crate::playback::Recording::start(&dir, &r.session_id, true, false).unwrap();
        {
            let mut audio = capture.lock().unwrap();
            audio.append("microphone", 100, &[0.1; 1600], 16000);
            audio.mark(&r.segments[0].segment_id, 50);
        }
        assert!(crate::playback::save(dir.clone(), capture, 300).await);
        r.speaker_names.clear();
        r.segments[0].text = "A\t&\nB".into();
        let detail = SavedDetail::Json(r);
        let (txt, _) = render(&dir, id, &detail, Format::Txt).unwrap();
        assert_eq!(txt, "00:00:02.000\t\tA & B\n");
        let (vtt, _) = render(&dir, id, &detail, Format::Vtt).unwrap();
        assert!(vtt.contains("00:00:00.050 --> 00:00:00.300"));
        fs::remove_dir_all(dir).unwrap();
    }
}
