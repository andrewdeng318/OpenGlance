//! A local, owner-only named pipe per grant. The desktop rechecks the brief on every read.
use std::{io, ptr, sync::mpsc, time::Duration};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::windows::named_pipe::{ClientOptions, NamedPipeServer, ServerOptions},
    runtime::Builder,
    sync::oneshot,
    time::{sleep, timeout},
};
use uuid::Uuid;
use windows_sys::Win32::{
    Foundation::{ERROR_PIPE_BUSY, LocalFree},
    Security::{
        Authorization::ConvertStringSecurityDescriptorToSecurityDescriptorW, SECURITY_ATTRIBUTES,
    },
};

const MAX_REPLY: usize = 256 * 1024;
const IO_LIMIT: Duration = Duration::from_secs(1);

pub(crate) struct Endpoint {
    // Dropping a grant wakes an idle worker without waiting for the archive lock.
    _lifetime: oneshot::Receiver<()>,
}

fn name(id: Uuid) -> String {
    format!(r"\\.\pipe\OpenGlance-{}", id.simple())
}

fn listen(path: &str, first: bool) -> io::Result<NamedPipeServer> {
    let owner_only: Vec<_> = "D:P(A;;GA;;;OW)".encode_utf16().chain([0]).collect();
    let mut descriptor = ptr::null_mut();
    // SAFETY: The input is a constant NUL-terminated SDDL string. The output
    // descriptor stays live through CreateNamedPipe and is released on both paths.
    unsafe {
        if ConvertStringSecurityDescriptorToSecurityDescriptorW(
            owner_only.as_ptr(),
            1,
            &mut descriptor,
            ptr::null_mut(),
        ) == 0
        {
            return Err(io::Error::last_os_error());
        }
        let mut attrs = SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: descriptor,
            bInheritHandle: 0,
        };
        let server = ServerOptions::new()
            .first_pipe_instance(first)
            .reject_remote_clients(true)
            .create_with_security_attributes_raw(path, ptr::addr_of_mut!(attrs).cast());
        LocalFree(descriptor);
        server
    }
}

pub(crate) fn serve(
    read: impl Fn(bool) -> Option<String> + Send + 'static,
) -> io::Result<(Endpoint, String)> {
    let id = Uuid::new_v4();
    let key = Uuid::new_v4();
    let (mut revoked, lifetime) = oneshot::channel();
    let (ready, started) = mpsc::sync_channel(1);
    std::thread::Builder::new().spawn(move || {
        let path = name(id);
        let start = || -> io::Result<_> {
            let runtime = Builder::new_current_thread().enable_all().build()?;
            let server = runtime.block_on(async { listen(&path, true) })?;
            Ok((runtime, server))
        };
        let (runtime, mut listener) = match start() {
            Ok(pair) => pair,
            Err(error) => {
                let _ = ready.send(Err(error));
                return;
            }
        };
        if ready.send(Ok(())).is_err() {
            return;
        }
        while !revoked.is_closed() {
            let next = runtime.block_on(async {
                tokio::select! {
                    _ = revoked.closed() => None,
                    connected = listener.connect() => {
                        listen(&path, false).ok().map(|next| (next, connected.is_ok()))
                    },
                }
            });
            let Some((next, connected)) = next else { break };
            // Keep the name occupied and give each request its own stream.
            let mut pipe = std::mem::replace(&mut listener, next);
            if !connected {
                continue;
            }
            let mut request = [0; 17];
            let received =
                runtime.block_on(async { timeout(IO_LIMIT, pipe.read_exact(&mut request)).await });
            if !matches!(received, Ok(Ok(_)))
                || request[..16] != *key.as_bytes()
                || request[16] > 1
                || revoked.is_closed()
            {
                continue;
            }
            // The callback takes blocking locks. Run it outside the async runtime.
            let Some(reply) = read(request[16] == 1) else {
                continue;
            };
            if revoked.is_closed() || reply.is_empty() || reply.len() > MAX_REPLY {
                continue;
            }
            runtime.block_on(async {
                let _ = timeout(IO_LIMIT, async {
                    pipe.write_u32(reply.len() as u32).await?;
                    pipe.write_all(reply.as_bytes()).await?;
                    // Let the client finish reading before closing the pipe.
                    pipe.read_u8().await
                })
                .await;
            });
        }
    })?;
    started.recv().map_err(|_| io::ErrorKind::BrokenPipe)??;
    Ok((
        Endpoint {
            _lifetime: lifetime,
        },
        format!("{id}.{key}"),
    ))
}

pub(crate) fn read(token: &str, include_text: bool) -> Option<String> {
    let (id, key) = token.split_once('.')?;
    let path = name(id.parse().ok()?);
    let key = Uuid::parse_str(key).ok()?;
    let runtime = Builder::new_current_thread().enable_all().build().ok()?;
    runtime.block_on(async {
        timeout(Duration::from_secs(5), async {
            let mut pipe = loop {
                match ClientOptions::new().open(&path) {
                    Ok(pipe) => break pipe,
                    Err(error) if error.raw_os_error() == Some(ERROR_PIPE_BUSY as i32) => {
                        sleep(Duration::from_millis(10)).await;
                    }
                    Err(_) => return None,
                }
            };
            let mut request = [0; 17];
            request[..16].copy_from_slice(key.as_bytes());
            request[16] = u8::from(include_text);
            pipe.write_all(&request).await.ok()?;
            let size = pipe.read_u32().await.ok()? as usize;
            if !(1..=MAX_REPLY).contains(&size) {
                return None;
            }
            let mut reply = vec![0; size];
            pipe.read_exact(&mut reply).await.ok()?;
            pipe.write_u8(1).await.ok()?;
            String::from_utf8(reply).ok()
        })
        .await
        .ok()?
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_grants_keep_separate_keys_and_return_complete_unicode_text() {
        let text = "Approval · 试点 [M1]\n".repeat(3000);
        let expected = text.clone();
        let (first, key) = serve(move |include| include.then(|| text.clone())).unwrap();
        let (_second, other) = serve(|_| Some("Other project".into())).unwrap();
        let swapped = format!(
            "{}.{}",
            key.split_once('.').unwrap().0,
            other.split_once('.').unwrap().1
        );
        assert!(read(&swapped, true).is_none());
        assert!(read(&key, false).is_none());
        assert_eq!(read(&key, true), Some(expected));
        drop(first);
        assert!(read(&key, true).is_none());
        assert_eq!(read(&other, true).as_deref(), Some("Other project"));
    }
}
