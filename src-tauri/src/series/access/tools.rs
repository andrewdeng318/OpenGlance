//! Local automation uses the desktop's grant. No secondary archive reader or HTTP server.
use super::{Grants, agent};
use ring::hmac;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    io::{self, BufRead, Read, Write},
    time::Duration,
};
use uuid::Uuid;

pub(super) struct Hook {
    pub port: u16,
    pub key: String,
}

impl Hook {
    pub(super) fn new(port: u16) -> Result<Self, String> {
        if port < 1024 {
            return Err("port".into());
        }
        Ok(Self {
            port,
            key: Uuid::new_v4().to_string(),
        })
    }

    async fn deliver(self, project: Uuid, revision: &str) -> Result<(), ()> {
        let body =
            json!({"apiVersion":1,"event":"brief.approved","project":project,"revision":revision})
                .to_string();
        let key = hmac::Key::new(hmac::HMAC_SHA256, self.key.as_bytes());
        let tag = hmac::sign(&key, body.as_bytes());
        let signature: String = tag.as_ref().iter().map(|b| format!("{b:02x}")).collect();
        let client = reqwest::Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(3))
            .build()
            .map_err(|_| ())?;
        let status = client
            .post(format!("http://127.0.0.1:{}/openglance/review", self.port))
            .header("Content-Type", "application/json")
            .header("X-OpenGlance-Signature", signature)
            .body(body)
            .send()
            .await
            .map_err(|_| ())?
            .status();
        status.is_success().then_some(()).ok_or(())
    }
}

impl Grants {
    // Consume the opt-in before dispatch. Repeated approvals and errors never replay a POST.
    fn take_hook(
        &self,
        id: Uuid,
        revision: &str,
    ) -> Option<(Hook, std::sync::Arc<crate::state::CancelHandle>)> {
        let mut map = self.0.lock().ok()?;
        let grant = map.get_mut(&id)?;
        if grant.version == revision {
            return None;
        }
        let hook = grant.hook.take()?;
        let pending = std::sync::Arc::new(crate::state::CancelHandle::new());
        grant.pending = Some(pending.clone());
        Some((hook, pending))
    }

    pub(crate) async fn completed(&self, id: Uuid, revision: &str) {
        if let Some((hook, pending)) = self.take_hook(id, revision) {
            // Keep cancellation reachable from revoke and privacy changes until the POST ends.
            tokio::select! {
                biased;
                _ = pending.cancelled() => {},
                result = hook.deliver(id,revision) => if result.is_err() {
                    eprintln!("Local review notification failed");
                }
            }
        }
    }
}

pub(super) fn response(id: Uuid, revision: &str, text: &str, include_text: bool) -> String {
    let mut data = json!({"apiVersion":1,"project":id,"revision":revision});
    if include_text {
        data["text"] = json!(text);
    }
    data.to_string()
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Request {
    api_version: u8,
    #[serde(default)]
    include_text: bool,
}

fn read(token: &str, include_text: bool) -> Option<Value> {
    let reply = agent::read(token, include_text)?;
    serde_json::from_str(&reply).ok()
}

fn api(mut input: impl BufRead, mut output: impl Write, token: &str) -> io::Result<()> {
    loop {
        let mut line = String::new();
        if input.by_ref().take(4097).read_line(&mut line)? == 0 || line.len() > 4096 {
            return Ok(());
        }
        let result = match serde_json::from_str::<Request>(&line) {
            Ok(request) if request.api_version == 1 => {
                read(token, request.include_text).unwrap_or_else(|| json!({"error":"denied"}))
            }
            _ => json!({"error":"invalid_request"}),
        };
        writeln!(output, "{result}")?;
        output.flush()?;
    }
}

pub(crate) fn run(mode: &str) {
    let token = std::env::var("OPENGLANCE_GRANT").unwrap_or_default();
    let args: Vec<_> = std::env::args_os().skip(2).collect();
    if mode == "--brief-api" && args.is_empty() {
        let _ = api(io::stdin().lock(), io::stdout().lock(), &token);
        return;
    }
    if mode != "--brief" || (!args.is_empty() && (args.len() != 1 || args[0] != "--text")) {
        eprintln!("Usage: --brief [--text] or --brief-api");
        std::process::exit(2);
    }
    let Some(data) = read(&token, !args.is_empty()) else {
        eprintln!("Grant expired or revoked");
        std::process::exit(1);
    };
    println!("{data}");
}

#[cfg(all(test, any(unix, windows)))]
mod tests {
    use super::*;
    use std::{io::BufReader, net::TcpListener};

    #[test]
    fn metadata_by_default_text_only_on_request() {
        let id = Uuid::new_v4();
        let (endpoint, token) =
            agent::serve(move |text| Some(response(id, "r1", "Decision [M1]", text))).unwrap();
        let mut output = Vec::new();
        api(&b"{\"apiVersion\":1}\n{\"apiVersion\":1,\"includeText\":true}\n{\"apiVersion\":1,\"path\":\"other\"}\n"[..],&mut output,&token).unwrap();
        let replies = output
            .lines()
            .map(|line| serde_json::from_str::<Value>(&line.unwrap()).unwrap())
            .collect::<Vec<_>>();
        assert_eq!(
            replies[0],
            json!({"apiVersion":1,"project":id,"revision":"r1"})
        );
        assert_eq!(replies[1]["text"], "Decision [M1]");
        assert_eq!(replies[2]["error"], "invalid_request");
        drop(endpoint);
        assert!(read(&token, true).is_none());
    }

    #[tokio::test]
    async fn one_signed_loopback_event_without_content_or_access_key() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let hook = Hook::new(listener.local_addr().unwrap().port()).unwrap();
        let key = hook.key.clone();
        let id = Uuid::new_v4();
        let grants = Grants::default();
        let (endpoint, _) = agent::serve(|_| None).unwrap();
        grants.0.lock().unwrap().insert(
            id,
            super::super::Grant {
                label: "Demo".into(),
                version: "r1".into(),
                _endpoint: endpoint,
                pending: None,
                hook: Some(hook),
            },
        );
        assert!(grants.take_hook(id, "r1").is_none());
        assert!(grants.take_hook(Uuid::new_v4(), "r2").is_none());
        let (hook, pending) = grants.take_hook(id, "r2").unwrap();
        grants.clear();
        assert!(pending.is_cancelled());
        let (endpoint, _) = agent::serve(|_| None).unwrap();
        grants.0.lock().unwrap().insert(
            id,
            super::super::Grant {
                label: "Demo".into(),
                version: "r1".into(),
                _endpoint: endpoint,
                pending: None,
                hook: Some(hook),
            },
        );
        let receiver = std::thread::spawn(move || {
            let (client, _) = listener.accept().unwrap();
            client
                .set_read_timeout(Some(Duration::from_secs(3)))
                .unwrap();
            let mut reader = BufReader::new(client);
            let mut header = String::new();
            while !header.ends_with("\r\n\r\n") {
                assert!(reader.read_line(&mut header).unwrap() > 0);
            }
            let size = header
                .lines()
                .find_map(|s| s.strip_prefix("content-length: "))
                .unwrap()
                .parse::<usize>()
                .unwrap();
            let mut body = vec![0; size];
            reader.read_exact(&mut body).unwrap();
            assert_eq!(
                serde_json::from_slice::<Value>(&body).unwrap(),
                json!({"apiVersion":1,"event":"brief.approved","project":id,"revision":"r2"})
            );
            assert!(header.starts_with("POST /openglance/review "));
            assert!(!header.contains(&key));
            let sig = header
                .lines()
                .find_map(|s| s.strip_prefix("x-openglance-signature: "))
                .unwrap();
            let bytes: Vec<_> = (0..sig.len())
                .step_by(2)
                .map(|i| u8::from_str_radix(&sig[i..i + 2], 16).unwrap())
                .collect();
            hmac::verify(
                &hmac::Key::new(hmac::HMAC_SHA256, key.as_bytes()),
                &body,
                &bytes,
            )
            .unwrap();
            reader
                .get_mut()
                .write_all(b"HTTP/1.1 204 No Content\r\nConnection: close\r\n\r\n")
                .unwrap();
        });
        grants.completed(id, "r2").await;
        assert!(grants.take_hook(id, "r2").is_none());
        receiver.join().unwrap();
    }
}
