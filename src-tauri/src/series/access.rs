//! One revision, one local bearer grant per project, no durable agent credentials.
use crate::{archive, context, platform::agent, state::AppState};
use serde::Serialize;
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    io::{self, BufRead, Read, Write},
    path::Path,
    sync::{Arc, Mutex},
};
use tauri::{AppHandle, State, WebviewWindow};
use uuid::Uuid;

pub(crate) mod tools;

struct Grant {
    hook: Option<tools::Hook>,
    pending: Option<Arc<crate::state::CancelHandle>>,
    label: String,
    version: String,
    _endpoint: agent::Endpoint,
}

impl Drop for Grant {
    fn drop(&mut self) {
        if let Some(request) = &self.pending {
            request.cancel();
        }
    }
}

#[derive(Default)]
pub(crate) struct Grants(Mutex<HashMap<Uuid, Grant>>);

impl Grants {
    fn retain_current(&self, mut version: impl FnMut(Uuid) -> Option<String>) {
        self.0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .retain(|id, grant| version(*id).as_ref() == Some(&grant.version));
    }

    pub(crate) fn clear(&self) {
        self.retain_current(|_| None);
    }
}

// Revoke at the change, even if nobody reads until the same content is approved again.
pub(super) fn revalidate(app: &AppHandle) {
    use tauri::Manager;
    let dir = archive::sessions_dir(app).ok();
    app.state::<Grants>()
        .retain_current(|id| approved(dir.as_ref()?, id).map(|p| p.0));
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Access {
    label: Option<String>,
    version: Option<String>,
    text: Option<String>,
    token: Option<String>,
    port: Option<u16>,
    signing_key: Option<String>,
}

fn approved(dir: &Path, id: Uuid) -> Option<(String, String)> {
    let view = super::evidence(dir, id).ok()?.approved?;
    let text = context::redact_secrets(&view.text).0;
    (!text.trim().is_empty()).then_some((view.version, text))
}

#[tauri::command]
pub(crate) async fn agent_access(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, Arc<AppState>>,
    grants: State<'_, Grants>,
    series_id: Uuid,
    action: String,
    label: Option<String>,
    expected: Option<String>,
    port: Option<u16>,
) -> Result<Access, String> {
    crate::require_main_window(&window)?;
    if action == "revoke" {
        grants.0.lock().map_err(|_| "busy")?.remove(&series_id);
        return Ok(Access {
            label: None,
            version: None,
            text: None,
            token: None,
            port: None,
            signing_key: None,
        });
    }
    let _archive = state.archive_lock.lock().await;
    let dir = archive::sessions_dir(&app)?;
    let settings_guard = state.inner.lock().await;
    let allowed = settings_guard.settings.save_answers;
    let (version, text) = allowed.then(|| approved(&dir, series_id)).flatten().unzip();
    let mut active = grants.0.lock().map_err(|_| "busy")?;
    if active
        .get(&series_id)
        .is_some_and(|g| Some(&g.version) != version.as_ref())
    {
        active.remove(&series_id);
    }
    let mut token = None;
    let mut signing_key = None;
    if action == "notify" || action == "disable" {
        let grant = active
            .get_mut(&series_id)
            .filter(|g| Some(&g.version) == expected.as_ref())
            .ok_or("stale")?;
        grant.hook = if action == "notify" {
            let hook = tools::Hook::new(port.ok_or("port")?)?;
            signing_key = Some(hook.key.clone());
            Some(hook)
        } else {
            None
        };
    }
    if action == "grant" {
        let revision = version
            .clone()
            .filter(|v| Some(v) == expected.as_ref())
            .ok_or("stale")?;
        let label = label.unwrap_or_default().trim().to_owned();
        if label.is_empty() || label.chars().count() > 80 || context::redact_secrets(&label).1 > 0 {
            return Err("agent".into());
        }
        let state = Arc::clone(state.inner());
        let (endpoint, key) = agent::serve(move |include| {
            let _guard = state.archive_lock.blocking_lock();
            if !state.inner.blocking_lock().settings.save_answers {
                return None;
            }
            let (v, text) = approved(&dir, series_id)?;
            (v == revision).then(|| tools::response(series_id, &v, &text, include))
        })
        .map_err(|_| "storage")?;
        active.insert(
            series_id,
            Grant {
                label,
                pending: None,
                hook: None,
                version: version.clone().ok_or("stale")?,
                _endpoint: endpoint,
            },
        );
        token = Some(key);
    }
    Ok(Access {
        label: active.get(&series_id).map(|g| g.label.clone()),
        port: active
            .get(&series_id)
            .and_then(|g| g.hook.as_ref())
            .map(|h| h.port),
        signing_key,
        version,
        text,
        token,
    })
}

const URI: &str = "openglance://project/brief";

fn answer(request: &Value, token: &str) -> Option<Value> {
    let id = request.get("id")?;
    let error =
        |code, message| json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message}});
    if request["jsonrpc"] != "2.0" || !(id.is_string() || id.is_i64()) {
        return Some(error(-32600, "Invalid request"));
    }
    let result = match request["method"].as_str()? {
        "initialize" => json!({"protocolVersion":"2025-11-25","capabilities":{"resources":{}},
            "serverInfo":{"name":"OpenGlance","version":env!("CARGO_PKG_VERSION")}}),
        "ping" => json!({}),
        "resources/templates/list" => json!({"resourceTemplates":[]}),
        method @ ("resources/list" | "resources/read") => {
            let Some(brief) = agent::read(
                token,
                method == "resources/read" && request["params"]["uri"] == URI,
            )
            .and_then(|s| serde_json::from_str::<Value>(&s).ok()) else {
                return Some(error(-32002, "Grant expired or revoked"));
            };
            if method == "resources/list" {
                json!({"resources":[{"uri":URI,"name":"Approved brief","mimeType":"text/markdown"}]})
            } else if request["params"]["uri"] == URI {
                json!({"contents":[{"uri":URI,"mimeType":"text/markdown","text":brief["text"]}]})
            } else {
                return Some(error(-32002, "Unknown resource"));
            }
        }
        _ => return Some(error(-32601, "Method not found")),
    };
    Some(json!({"jsonrpc":"2.0","id":id,"result":result}))
}

fn serve(mut input: impl BufRead, mut output: impl Write, token: &str) -> io::Result<()> {
    loop {
        let mut line = String::new();
        if input.by_ref().take(65537).read_line(&mut line)? == 0 || line.len() > 65536 {
            return Ok(());
        }
        let reply = match serde_json::from_str(&line) {
            Ok(request) => answer(&request, token),
            Err(_) => Some(
                json!({"jsonrpc":"2.0","id":null,"error":{"code":-32700,"message":"Parse error"}}),
            ),
        };
        if let Some(reply) = reply {
            writeln!(output, "{reply}")?;
            output.flush()?;
        }
    }
}

pub(crate) fn stdio() {
    let token = std::env::var("OPENGLANCE_GRANT").unwrap_or_default();
    let _ = serve(io::stdin().lock(), io::stdout().lock(), &token);
}

#[cfg(all(test, any(unix, windows)))]
mod tests {
    use super::*;
    #[test]
    fn restoring_a_replaced_revision_never_revives_the_key() {
        let grants = Grants::default();
        let (endpoint, key) = agent::serve(|_| Some("allowed".into())).unwrap();
        let id = Uuid::new_v4();
        grants.0.lock().unwrap().insert(
            id,
            Grant {
                label: "Test".into(),
                pending: None,
                hook: None,
                version: "A".into(),
                _endpoint: endpoint,
            },
        );
        grants.retain_current(|_| Some("A".into()));
        assert!(agent::read(&key, false).is_some());
        grants.retain_current(|_| Some("B".into()));
        grants.retain_current(|_| Some("A".into()));
        assert!(agent::read(&key, false).is_none());
    }

    #[test]
    fn open_stdio_rechecks_each_read_and_never_lists_an_archive() {
        let (endpoint, token) = agent::serve(|_| {
            Some(json!({"text":"Plan [M1]","version":"r1","extra":"private"}).to_string())
        })
        .unwrap();
        let read = json!({"jsonrpc":"2.0","id":1,"method":"resources/read","params":{"uri":URI}});
        let list = json!({"jsonrpc":"2.0","id":2,"method":"resources/list"});
        assert_eq!(
            answer(&list, &token).unwrap()["result"]["resources"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
        let bad = format!("{}.{}", token.split_once('.').unwrap().0, Uuid::new_v4());
        assert!(answer(&read, &bad).unwrap().get("error").is_some());
        let mut archive = read.clone();
        archive["params"]["uri"] = json!("openglance://archive");
        assert!(answer(&archive, &token).unwrap().get("error").is_some());
        let mut output = Vec::new();
        let mut input = io::BufReader::new(std::io::Cursor::new(format!("{read}\n{read}\n")));
        let mut line = String::new();
        input.read_line(&mut line).unwrap();
        let first = answer(&serde_json::from_str(&line).unwrap(), &token).unwrap();
        assert_eq!(first["result"]["contents"][0]["text"], "Plan [M1]");
        assert!(!first.to_string().contains("private"));
        drop(endpoint);
        serve(input, &mut output, &token).unwrap();
        assert_eq!(
            serde_json::from_slice::<Value>(&output).unwrap()["error"]["code"],
            -32002
        );
    }
}
