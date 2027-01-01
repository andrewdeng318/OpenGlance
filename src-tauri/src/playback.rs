//! Local-only, opt-in meeting audio. The archive and model payloads never own the samples.
use crate::{archive, audio, state::AppState};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    fs::{self, File, OpenOptions},
    io::{self, BufWriter, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};
use tauri::{AppHandle, State, WebviewWindow};
use uuid::Uuid;

const PER_MS: u64 = 16;
const MAX_INDEX: usize = 8 * 1024 * 1024;
const MAGIC: &[u8; 4] = b"OGA1";
pub type Capture = Arc<Mutex<Recording>>;

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Index {
    id: Uuid,
    duration_ms: u64,
    anchors: HashMap<String, u64>,
    gaps: Vec<(String, u64, u64)>,
}

struct Track {
    samples: BufWriter<File>,
    end: u64,
}

pub struct Recording {
    index: Index,
    tracks: HashMap<String, Track>,
    failed: bool,
}

fn private_file(path: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.read(true).write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(path)
}

fn path(dir: &Path, id: Uuid) -> PathBuf {
    dir.join(format!(".{id}.og-audio"))
}

impl Recording {
    pub fn start(dir: &Path, id: &str, mic: bool, system: bool) -> io::Result<Capture> {
        let id = Uuid::parse_str(id).map_err(io::Error::other)?;
        let mut tracks = HashMap::new();
        for (channel, enabled) in [("microphone", mic), ("system_audio", system)] {
            if !enabled {
                continue;
            }
            // The open file has no directory entry. Discard, quit and a crash all
            // release it, without a cleanup job or an unbounded in-memory buffer.
            let tmp = dir.join(format!(".{}.capture", Uuid::new_v4()));
            let file = private_file(&tmp)?;
            fs::remove_file(tmp)?;
            tracks.insert(
                channel.to_owned(),
                Track {
                    samples: BufWriter::new(file),
                    end: 0,
                },
            );
        }
        if tracks.is_empty() {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        Ok(Arc::new(Mutex::new(Self {
            index: Index {
                id,
                duration_ms: 0,
                anchors: HashMap::new(),
                gaps: Vec::new(),
            },
            tracks,
            failed: false,
        })))
    }

    // Runs on the input worker after private dictation has been diverted, before VAD.
    pub fn append(
        &mut self,
        channel: &str,
        elapsed_ms: u64,
        mono: &[f32],
        rate: u32,
    ) -> Option<u64> {
        if self.failed || mono.is_empty() {
            return None;
        }
        let track = self.tracks.get_mut(channel)?;
        let pcm = audio::resample(mono, rate);
        let end = elapsed_ms * PER_MS;
        let start = end.saturating_sub(pcm.len() as u64);
        // Smooth callback jitter. A missing reader or a private microphone
        // question leaves silence on that track without moving the other one.
        if start > track.end + 40 * PER_MS {
            self.index
                .gaps
                .push((channel.into(), track.end / PER_MS, start / PER_MS));
            if track.samples.seek(SeekFrom::Start(start * 2)).is_err() {
                self.failed = true;
                return None;
            }
            track.end = start;
        }
        let at = track.end / PER_MS;
        // Never truncate a complete callback when a backlogged reader catches up.
        let count = pcm.len();
        for sample in &pcm[..count] {
            if track.samples.write_all(&sample.to_le_bytes()).is_err() {
                self.failed = true;
                return None;
            }
        }
        track.end += count as u64;
        Some(at)
    }

    pub fn mark(&mut self, segment: &str, ms: u64) {
        self.index.anchors.insert(segment.to_owned(), ms);
    }

    fn publish(&mut self, dir: &Path, elapsed_ms: u64) -> io::Result<()> {
        if self.failed || !self.tracks.values().any(|v| v.end > 0) {
            return Err(io::Error::other("empty recording"));
        }
        let duration = elapsed_ms.max(
            self.tracks
                .values()
                .map(|t| t.end.div_ceil(PER_MS))
                .max()
                .unwrap_or(0),
        );
        self.index.duration_ms = duration;
        for (channel, track) in &mut self.tracks {
            if track.end / PER_MS + 40 < duration {
                self.index
                    .gaps
                    .push((channel.clone(), track.end / PER_MS, duration));
            }
            track.samples.flush()?;
            let file = track.samples.get_mut();
            file.set_len(duration * PER_MS * 2)?;
            file.rewind()?;
        }
        let header = serde_json::to_vec(&self.index)?;
        if header.len() > MAX_INDEX {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let dest = path(dir, self.index.id);
        let staging = dest.with_extension("og-audio.partial");
        let mut out = BufWriter::new(private_file(&staging)?);
        let result = (|| -> io::Result<()> {
            out.write_all(MAGIC)?;
            out.write_all(&(header.len() as u32).to_le_bytes())?;
            out.write_all(&header)?;
            let mut raw = vec![0u8; 32000];
            let mut mix = vec![0i16; 16000];
            let mut left = duration * PER_MS;
            while left > 0 {
                let n = left.min(mix.len() as u64) as usize;
                mix[..n].fill(0);
                for track in self.tracks.values_mut() {
                    track.samples.get_mut().read_exact(&mut raw[..2 * n])?;
                    for (value, bytes) in mix[..n].iter_mut().zip(raw.chunks_exact(2)) {
                        *value = value.saturating_add(i16::from_le_bytes([bytes[0], bytes[1]]));
                    }
                }
                for (bytes, sample) in raw.chunks_exact_mut(2).zip(&mix[..n]) {
                    bytes.copy_from_slice(&sample.to_le_bytes());
                }
                out.write_all(&raw[..2 * n])?;
                left -= n as u64;
            }
            out.flush()?;
            out.get_ref().sync_all()?;
            // Publish the fully flushed file without overwriting an existing recording.
            fs::hard_link(&staging, &dest)
        })();
        drop(out);
        fs::remove_file(staging)?;
        result
    }
}

pub async fn save(dir: PathBuf, capture: Capture, elapsed_ms: u64) -> bool {
    tauri::async_runtime::spawn_blocking(move || {
        capture.lock().unwrap().publish(&dir, elapsed_ms).is_ok()
    })
    .await
    .unwrap_or(false)
}

fn open(dir: &Path, id: Uuid) -> io::Result<(Index, File)> {
    let p = path(dir, id);
    if !fs::symlink_metadata(&p)?.is_file() {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut file = File::open(p)?;
    let mut magic = [0; 4];
    let mut len = [0; 4];
    file.read_exact(&mut magic)?;
    file.read_exact(&mut len)?;
    let len = u32::from_le_bytes(len) as usize;
    if &magic != MAGIC || len > MAX_INDEX {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut header = vec![0; len];
    file.read_exact(&mut header)?;
    let index: Index = serde_json::from_slice(&header)?;
    let bytes = file.metadata()?.len().saturating_sub(8 + len as u64);
    if index.id != id || index.duration_ms.checked_mul(PER_MS * 2) != Some(bytes) {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok((index, file))
}

// Subtitle export reads timing metadata only. The recording never leaves the archive.
pub(crate) fn markers(dir: &Path, id: Uuid) -> Option<(u64, HashMap<String, u64>)> {
    let (index, _) = open(dir, id).ok()?;
    Some((index.duration_ms, index.anchors))
}

// Read a bounded clip on demand. Never expose a path or a whole meeting to the webview.
fn clip(dir: &Path, id: Uuid, offset: u64) -> io::Result<Vec<u8>> {
    let (info, mut file) = open(dir, id)?;
    if offset >= info.duration_ms {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    file.seek(SeekFrom::Current((offset * PER_MS * 2) as i64))?;
    let mut raw = vec![0; ((info.duration_ms - offset).min(15000) * PER_MS * 2) as usize];
    file.read_exact(&mut raw)?;
    let samples: Vec<i16> = raw
        .chunks_exact(2)
        .map(|v| i16::from_le_bytes([v[0], v[1]]))
        .collect();
    Ok(audio::pcm_wav(&samples))
}

pub fn remove(dir: &Path, session_id: &str) -> Result<(), String> {
    let id = Uuid::parse_str(session_id).map_err(|_| "session")?;
    let p = path(dir, id);
    for owned in [p.with_extension("og-audio.partial"), p] {
        match fs::symlink_metadata(&owned) {
            Err(err) if err.kind() == io::ErrorKind::NotFound => continue,
            Ok(meta) if meta.is_file() => fs::remove_file(owned).map_err(|_| "audio")?,
            _ => return Err("audio".into()),
        }
    }
    Ok(())
}

#[tauri::command]
pub async fn meeting_audio_info(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, Arc<AppState>>,
    id: Uuid,
) -> Result<Option<Index>, String> {
    crate::require_main_window(&window)?;
    let _lock = state.archive_lock.lock().await;
    let dir = archive::sessions_dir(&app)?;
    match open(&dir, id) {
        Ok((index, _)) => Ok(Some(index)),
        Err(err)
            if err.kind() == io::ErrorKind::NotFound
                && !path(&dir, id).with_extension("og-audio.partial").exists() =>
        {
            Ok(None)
        }
        Err(_) => Err("audio".into()),
    }
}

#[tauri::command]
pub async fn meeting_audio_clip(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, Arc<AppState>>,
    id: Uuid,
    offset: u64,
) -> Result<tauri::ipc::Response, String> {
    crate::require_main_window(&window)?;
    let _lock = state.archive_lock.lock().await;
    let dir = archive::sessions_dir(&app)?;
    clip(&dir, id, offset)
        .map(tauri::ipc::Response::new)
        .map_err(|_| "audio".into())
}

#[tauri::command]
pub async fn delete_meeting_audio(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, Arc<AppState>>,
    id: Uuid,
) -> Result<(), String> {
    crate::require_main_window(&window)?;
    let _lock = state.archive_lock.lock().await;
    remove(&archive::sessions_dir(&app)?, &id.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{ModelMode, SessionRecord, Settings};

    #[test]
    fn stalled_readers_use_capture_time_and_interrupted_saves_can_be_removed() {
        let dir = std::env::temp_dir().join(format!("playback-{}", Uuid::new_v4()));
        fs::create_dir(&dir).unwrap();
        let id = Uuid::new_v4();
        let cap = Recording::start(&dir, &id.to_string(), true, false).unwrap();
        let mut audio = cap.lock().unwrap();
        let mut clock = crate::state::RecordingClock::default();
        clock.resume();
        let base = std::time::Instant::now();
        for (captured_ms, expected) in [(100, 0), (200, 100), (300, 200)] {
            let captured = base + std::time::Duration::from_millis(captured_ms);
            assert_eq!(
                audio.append(
                    "microphone",
                    clock.elapsed_at(captured),
                    &[0.3; 1600],
                    16000
                ),
                Some(expected)
            );
        }
        assert!(
            audio
                .append("system_audio", 300, &[0.5; 1600], 16000)
                .is_none()
        );
        assert!(audio.index.gaps.is_empty());
        let partial = path(&dir, id).with_extension("og-audio.partial");
        fs::write(&partial, b"OGA1").unwrap();
        assert!(audio.publish(&dir, 300).is_err());
        assert!(!path(&dir, id).exists());
        remove(&dir, &id.to_string()).unwrap();
        assert!(!partial.exists());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn active_time_mix_survives_pause_rate_change_gaps_and_separate_deletion() {
        let dir = std::env::temp_dir().join(format!("playback-{}", Uuid::new_v4()));
        fs::create_dir(&dir).unwrap();
        let rec = SessionRecord::new(ModelMode::Local);
        let id = Uuid::parse_str(&rec.session_id).unwrap();
        let original = dir.join("import.wav");
        fs::write(&original, b"original").unwrap();
        let start = || Recording::start(&dir, &rec.session_id, true, true).unwrap();
        let capture = start();
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        {
            let mut audio = capture.lock().unwrap();
            // 100 ms of both sources. The clock stops during the pause.
            assert_eq!(
                audio.append("microphone", 100, &[0.25; 4800], 48000),
                Some(0)
            );
            audio.append("system_audio", 100, &[0.25; 1600], 16000);
            // Resume with another input rate and a missing system reader.
            assert_eq!(
                audio.append("microphone", 200, &[0.125; 4410], 44100),
                Some(100)
            );
            let ms = audio
                .append("system_audio", 300, &[0.375; 1600], 16000)
                .unwrap();
            audio.mark("turn", ms);
            audio.publish(&dir, 300).unwrap();
        }
        let (index, _) = open(&dir, id).unwrap();
        assert_eq!(index.duration_ms, 300);
        assert_eq!(index.anchors["turn"], 200);
        assert!(index.gaps.contains(&("system_audio".into(), 100, 200)));
        assert!(index.gaps.contains(&("microphone".into(), 200, 300)));
        for (ms, expected) in [(0, 16382), (100, 4095), (200, 12287)] {
            let bytes = clip(&dir, id, ms).unwrap();
            assert_eq!(&bytes[..4], b"RIFF");
            assert_eq!(i16::from_le_bytes([bytes[44], bytes[45]]), expected);
        }
        assert!(clip(&dir, id, 300).is_err());
        let mirror = dir.join("mirror");
        fs::create_dir(&mirror).unwrap();
        let settings = Settings {
            export_json: true,
            export_markdown: true,
            save_transcripts: true,
            mirror_folder: Some(mirror.to_string_lossy().into_owned()),
            ..Settings::default()
        };
        let (outcome, _) = archive::persist_session_in_dir(&dir, &rec, &settings, &HashMap::new());
        assert!(outcome.mirror_copied);
        assert!(!path(&mirror, id).exists());
        remove(&dir, &rec.session_id).unwrap();
        assert!(archive::read_session_in_dir(&dir, &rec.session_id).is_ok());
        assert!(clip(&dir, id, 0).is_err());
        let second = start();
        let mut audio = second.lock().unwrap();
        audio.append("microphone", 100, &[0.2; 1600], 16000);
        audio.publish(&dir, 100).unwrap();
        assert!(archive::delete_session_in_dir(&dir, &rec.session_id).unwrap());
        assert!(!path(&dir, id).exists());
        assert_eq!(fs::read(original).unwrap(), b"original");
        fs::remove_dir_all(dir).unwrap();
    }
}
