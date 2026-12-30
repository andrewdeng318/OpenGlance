// One local helper per enabled meeting. No microphone access, files of captured audio or sockets.
use std::{path::{Path, PathBuf}, process::Stdio, sync::Arc, time::Duration};
use tokio::{io::{AsyncReadExt, AsyncWriteExt}, process::Command, sync::{mpsc, oneshot}};

#[derive(Debug)]
pub(crate) struct Worker {
    queue: mpsc::Sender<Job>,
    task: tokio::task::AbortHandle,
}

struct Job {
    source: u8,
    pcm: Vec<u8>,
    reply: oneshot::Sender<Vec<u8>>,
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.task.abort();
    }
}

#[cfg(target_os = "macos")]
fn macos_supports_speakers() -> bool {
    unsafe extern "C" {
        fn __isPlatformVersionAtLeast(platform: u32, major: u32, minor: u32, patch: u32) -> i32;
    }
    // platform 1 is macOS (defined in src-tauri/src/platform/capture.m).
    unsafe { __isPlatformVersionAtLeast(1, 14, 0, 0) != 0 }
}

#[cfg(not(target_os = "macos"))]
fn macos_supports_speakers() -> bool {
    false
}

fn mach_executable(path: &Path) -> bool {
    // Snapshots call this often. Read the header, not the whole helper.
    let mut header = [0u8; 16];
    let Ok(mut file) = std::fs::File::open(path) else { return false };
    use std::io::Read;
    file.read_exact(&mut header).is_ok()
        && header[..4] == [0xcf, 0xfa, 0xed, 0xfe]
        && u32::from_le_bytes(header[12..16].try_into().unwrap()) == 2
}

fn ready(helper: &Path, model: &Path) -> Option<(PathBuf, PathBuf)> {
    mach_executable(helper).then_some(())?;
    model.join("coremldata.bin").is_file().then_some((helper.to_path_buf(), model.to_path_buf()))
}

fn dev_speakers_dir() -> Option<&'static Path> {
    // Release bundles must not keep a developer machine path.
    #[cfg(debug_assertions)]
    {
        option_env!("OPENGLANCE_SPEAKERS_DIR").map(Path::new)
    }
    #[cfg(not(debug_assertions))]
    {
        None
    }
}

pub(crate) fn locate_from(exe_dir: &Path, macos14: bool, dev_dir: Option<&Path>) -> Option<(PathBuf, PathBuf)> {
    if !macos14 { return None; }
    if let Some(dir) = dev_dir {
        if let Some(found) = ready(&dir.join("OpenGlanceSpeakers"), &dir.join("Sortformer_v2.1.mlmodelc")) {
            return Some(found);
        }
    }
    ready(
        &exe_dir.join("../Helpers/OpenGlanceSpeakers"),
        &exe_dir.join("../Resources/Sortformer_v2.1.mlmodelc"),
    )
}

fn locate() -> Option<(PathBuf, PathBuf)> {
    let exe_dir = std::env::current_exe().ok()?.parent()?.to_path_buf();
    locate_from(&exe_dir, macos_supports_speakers(), dev_speakers_dir())
}

pub(crate) fn available() -> bool {
    locate().is_some()
}

impl Worker {
    pub fn open() -> Option<Arc<Self>> {
        let (exe, model) = locate()?;
        Self::start(&exe, &model)
    }

    pub(crate) fn start(exe: &Path, model: &Path) -> Option<Arc<Self>> {
        ready(exe, model)?;
        let mut child = Command::new(exe)
            .arg(model).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null())
            .kill_on_drop(true).spawn().ok()?;
        let mut input = child.stdin.take()?;
        let mut output = child.stdout.take()?;
        let (queue, mut jobs) = mpsc::channel::<Job>(6);
        let task = tokio::spawn(async move {
            while let Some(job) = jobs.recv().await {
                // Each byte covers 80 ms. Bound work independently of the speech service.
                let mut frames = vec![0u8; job.pcm.len().div_ceil(2560)];
                let result = tokio::time::timeout(Duration::from_secs(20), async {
                    input.write_u8(job.source).await?;
                    input.write_u32_le(job.pcm.len() as u32).await?;
                    input.write_all(&job.pcm).await?;
                    output.read_exact(&mut frames).await
                }).await;
                if !matches!(result, Ok(Ok(_))) || frames.iter().any(|&x| x > 5) { break; }
                let _ = job.reply.send(frames);
            }
            let _ = child.kill().await;
        });
        Some(Arc::new(Self { queue, task: task.abort_handle() }))
    }

    pub fn submit(&self, source: &str, pcm: &[u8]) -> Option<oneshot::Receiver<Vec<u8>>> {
        let source = match source {
            "microphone" => 0,
            "system_audio" => 1,
            _ => return None,
        };
        if pcm.is_empty() || pcm.len() > 16 * 32000 || pcm.len() % 2 != 0 { return None; }
        let (reply, rx) = oneshot::channel();
        self.queue.try_send(Job { source, pcm: pcm.to_vec(), reply }).ok()?;
        Some(rx)
    }

    pub fn running(&self) -> bool { !self.queue.is_closed() }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn missing_helper_or_model_returns_none() {
        assert!(Worker::start(Path::new("/nonexistent/helper"), Path::new("/nonexistent/model")).is_none());
    }

    #[test]
    fn macos13_and_placeholders_do_not_resolve_a_helper() {
        let root = std::env::temp_dir().join(format!("og-spk-layout-{}", uuid::Uuid::new_v4()));
        let macos = root.join("Contents/MacOS");
        let helpers = root.join("Contents/Helpers");
        let model = root.join("Contents/Resources/Sortformer_v2.1.mlmodelc");
        std::fs::create_dir_all(&macos).unwrap();
        std::fs::create_dir_all(&helpers).unwrap();
        std::fs::create_dir_all(&model).unwrap();
        std::fs::write(helpers.join("OpenGlanceSpeakers"), []).unwrap();
        assert!(locate_from(&macos, true, None).is_none());
        let mut header = vec![0xcf, 0xfa, 0xed, 0xfe, 0, 0, 0, 0, 0, 0, 0, 0, 10, 0, 0, 0];
        std::fs::write(helpers.join("OpenGlanceSpeakers"), &header).unwrap();
        std::fs::write(model.join("coremldata.bin"), [1, 2, 3]).unwrap();
        assert!(locate_from(&macos, true, None).is_none());
        header[12] = 2;
        std::fs::write(helpers.join("OpenGlanceSpeakers"), &header).unwrap();
        let found = locate_from(&macos, true, None).unwrap();
        assert_eq!(found.0.canonicalize().unwrap(), helpers.join("OpenGlanceSpeakers").canonicalize().unwrap());
        assert!(locate_from(&macos, false, None).is_none());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn staged_helper_restarts_numbering_and_keeps_one_source_stable() {
        let Some(dir) = option_env!("OPENGLANCE_SPEAKERS_DIR") else { return };
        let helper = Path::new(dir).join("OpenGlanceSpeakers");
        let model = Path::new(dir).join("Sortformer_v2.1.mlmodelc");
        if ready(&helper, &model).is_none() { return; }
        let tmp = std::env::temp_dir().join(format!("og-spk-synth-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&tmp).unwrap();
        let first = say_pcm(&tmp, "Samantha", "hello this is the first meeting voice");
        let second = say_pcm(&tmp, "Alex", "good afternoon this is a different meeting voice");
        let mut child = std::process::Command::new(&helper)
            .arg(&model).stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).spawn().unwrap();
        let first_labels = roundtrip(child.stdin.as_mut().unwrap(), child.stdout.as_mut().unwrap(), 0, &first);
        let second_labels = roundtrip(child.stdin.as_mut().unwrap(), child.stdout.as_mut().unwrap(), 0, &second);
        let again = roundtrip(child.stdin.as_mut().unwrap(), child.stdout.as_mut().unwrap(), 0, &first);
        let system = roundtrip(child.stdin.as_mut().unwrap(), child.stdout.as_mut().unwrap(), 1, &second);
        drop(child.stdin.take());
        assert!(child.wait().unwrap().success());
        let a = majority(&first_labels);
        let b = majority(&second_labels);
        assert_ne!(a, 0);
        assert_ne!(b, 0);
        assert_ne!(a, b);
        assert_eq!(majority(&again), a);
        assert!(system.iter().all(|v| *v <= 5));
        let mut restarted = std::process::Command::new(&helper)
            .arg(&model).stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).spawn().unwrap();
        let fresh = roundtrip(restarted.stdin.as_mut().unwrap(), restarted.stdout.as_mut().unwrap(), 0, &second);
        drop(restarted.stdin.take());
        assert!(restarted.wait().unwrap().success());
        assert_eq!(majority(&fresh), 1);
        let _ = std::fs::remove_dir_all(&tmp);
    }

    fn say_pcm(dir: &Path, voice: &str, text: &str) -> Vec<u8> {
        let wav = dir.join(format!("{voice}.wav"));
        let status = std::process::Command::new("say")
            .args(["-v", voice, "-o"]).arg(&wav)
            .args(["--data-format=LEI16@16000", text])
            .status().expect("say");
        assert!(status.success());
        wav_pcm(&wav)
    }

    fn wav_pcm(path: &Path) -> Vec<u8> {
        let bytes = std::fs::read(path).unwrap();
        assert_eq!(&bytes[..4], b"RIFF");
        let mut offset = 12;
        while offset + 8 <= bytes.len() {
            let size = u32::from_le_bytes(bytes[offset + 4..offset + 8].try_into().unwrap()) as usize;
            let start = offset + 8;
            if &bytes[offset..offset + 4] == b"data" {
                return bytes[start..start + size].to_vec();
            }
            offset = start + size + (size % 2);
        }
        panic!("wav data missing");
    }

    fn roundtrip(stdin: &mut std::process::ChildStdin, stdout: &mut std::process::ChildStdout, source: u8, pcm: &[u8]) -> Vec<u8> {
        use std::io::{Read, Write};
        stdin.write_all(&[source]).unwrap();
        stdin.write_all(&(pcm.len() as u32).to_le_bytes()).unwrap();
        stdin.write_all(pcm).unwrap();
        stdin.flush().unwrap();
        let mut frames = vec![0u8; pcm.len().div_ceil(2560)];
        stdout.read_exact(&mut frames).unwrap();
        assert!(frames.iter().all(|v| *v <= 5));
        frames
    }

    fn majority(frames: &[u8]) -> u8 {
        let mut counts = [0usize; 6];
        for &frame in frames {
            counts[frame as usize] += 1;
        }
        (1..6).max_by_key(|&slot| counts[slot]).unwrap_or(0) as u8
    }
}
