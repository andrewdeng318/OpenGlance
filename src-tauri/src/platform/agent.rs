//! A grant lives in the desktop process. Each read uses a fresh private Unix socket connection.
use std::{
    fs::{self, DirBuilder},
    io::{self, Read, Write},
    os::unix::{
        fs::DirBuilderExt,
        net::{UnixListener, UnixStream},
    },
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use uuid::Uuid;

fn directory(id: Uuid) -> PathBuf {
    PathBuf::from("/tmp").join(format!("og-{}", id.simple()))
}

pub(crate) struct Endpoint {
    id: Uuid,
    stopped: Arc<AtomicBool>,
    worker: std::thread::Thread,
}

impl Drop for Endpoint {
    fn drop(&mut self) {
        self.stopped.store(true, Ordering::Release);
        let dir = directory(self.id);
        self.worker.unpark();
        let _ = fs::remove_file(dir.join("read"));
        let _ = fs::remove_dir(dir);
    }
}

pub(crate) fn serve(
    read: impl Fn(bool) -> Option<String> + Send + 'static,
) -> io::Result<(Endpoint, String)> {
    let id = Uuid::new_v4();
    let key = Uuid::new_v4();
    let stopped = Arc::new(AtomicBool::new(false));
    let dir = directory(id);
    DirBuilder::new().mode(0o700).create(&dir)?;
    let mut endpoint = Endpoint {
        id,
        stopped: stopped.clone(),
        worker: std::thread::current(),
    };
    let listener = UnixListener::bind(dir.join("read"))?;
    listener.set_nonblocking(true)?;
    endpoint.worker = std::thread::Builder::new()
        .spawn(move || {
            while !stopped.load(Ordering::Acquire) {
                let mut stream = match listener.accept() {
                    Ok((stream, _)) => stream,
                    Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                        std::thread::park_timeout(Duration::from_millis(100));
                        continue;
                    }
                    Err(_) => break,
                };
                let mut bytes = [0u8; 17];
                let limit = Some(Duration::from_secs(1));
                if stream.set_nonblocking(false).is_err()
                    || stream.set_read_timeout(limit).is_err()
                    || stream.set_write_timeout(limit).is_err()
                    || stream.read_exact(&mut bytes).is_err()
                    || bytes[..16] != *key.as_bytes()
                    || bytes[16] > 1
                    || stopped.load(Ordering::Acquire)
                {
                    continue;
                }
                if let Some(text) =
                    read(bytes[16] == 1).filter(|_| !stopped.load(Ordering::Acquire))
                {
                    let _ = stream.write_all(text.as_bytes());
                }
            }
        })?
        .thread()
        .clone();
    Ok((endpoint, format!("{id}.{key}")))
}

pub(crate) fn read(token: &str, include_text: bool) -> Option<String> {
    let (id, key) = token.split_once('.')?;
    let mut stream = UnixStream::connect(directory(id.parse().ok()?).join("read")).ok()?;
    stream.set_read_timeout(Some(Duration::from_secs(5))).ok()?;
    stream
        .write_all(Uuid::parse_str(key).ok()?.as_bytes())
        .ok()?;
    stream.write_all(&[u8::from(include_text)]).ok()?;
    let mut reply = String::new();
    stream.take(256 * 1024).read_to_string(&mut reply).ok()?;
    (!reply.is_empty()).then_some(reply)
}
