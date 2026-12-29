//! A single confirmed write to a dedicated paragraph. Never create or replace a page.
use super::{
    AppHandle, AppState, Arc, Deserialize, Path, State, Uuid, Value, WebviewWindow, archive, clean,
    json,
};
use reqwest::{Client, RequestBuilder, redirect::Policy};
use sha2::{Digest, Sha256};
use std::time::Duration;

const API: &str = "https://api.notion.com/v1";
static WRITER: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Export {
    session_id: String,
    revision: String,
    fingerprint: String,
    write: Option<Grant>,
}
#[derive(Deserialize)]
struct Grant {
    page: Uuid,
    token: String,
    text: String,
    confirmed: bool,
}

fn sanitize(notes: &str) -> String {
    clean(notes)
        .lines()
        .map(|line| {
            if [
                "/Users/",
                "/private/",
                "/Volumes/",
                "/home/",
                "/tmp/",
                "~/",
                "file://",
                "ntn_",
                "secret_",
                "-----BEGIN ",
                "Bearer ",
            ]
            .iter()
            .any(|s| line.contains(s))
            {
                "[redacted line]"
            } else {
                line
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn preview(dir: &Path, req: &Export) -> Result<String, String> {
    let saved = super::open(dir, &req.session_id)?;
    let review = saved.review.ok_or("stale")?;
    let bound = review.summary_fingerprint.or(review.source_fingerprint);
    if req.revision != review.revision
        || req.fingerprint != saved.fingerprint
        || bound.as_ref() != Some(&saved.fingerprint)
        || review.summary.trim().is_empty()
    {
        return Err("stale".into());
    }
    let tag: String = Sha256::digest(&req.session_id)
        .iter()
        .take(8)
        .map(|byte| format!("{byte:02x}"))
        .collect();
    let body = sanitize(&review.summary);
    if body.chars().count() > 32000 {
        return Err("large".into());
    }
    Ok(format!("OpenGlance · {tag}\n{body}"))
}

async fn request(builder: RequestBuilder, token: &str) -> Result<Value, String> {
    let mut res = builder
        .bearer_auth(token)
        .header("Notion-Version", "2026-12-01")
        .send()
        .await
        .map_err(|_| "network")?;
    match res.status().as_u16() {
        200 => (),
        401 | 403 | 404 => return Err("permission".into()),
        _ => return Err("network".into()),
    }
    let mut data = Vec::new();
    while let Some(part) = res.chunk().await.map_err(|_| "network")? {
        if data.len() + part.len() > 2_000_000 {
            return Err("large".into());
        }
        data.extend_from_slice(&part);
    }
    serde_json::from_slice(&data).map_err(|_| "network".into())
}

fn paragraph(block: &Value, page: Uuid) -> Option<(Uuid, String)> {
    if block["type"] != "paragraph"
        || block["has_children"] != false
        || block["archived"] == true
        || block["in_trash"] == true
        || Uuid::parse_str(block["parent"]["page_id"].as_str()?).ok()? != page
    {
        return None;
    }
    let id = Uuid::parse_str(block["id"].as_str()?).ok()?;
    let mut text = String::new();
    for part in block["paragraph"]["rich_text"].as_array()? {
        if part["type"] != "text" || !part["href"].is_null() {
            return None;
        }
        text.push_str(part["plain_text"].as_str()?);
    }
    Some((id, text))
}

async fn write(
    api: &str,
    grant: &Grant,
    check: impl AsyncFnOnce() -> Result<(), String>,
) -> Result<(), String> {
    let _writer = WRITER.try_lock().map_err(|_| "busy")?;
    let token = grant.token.trim();
    let page = grant.page;
    if !grant.confirmed
        || token.len() < 10
        || token.len() > 512
        || grant.text.contains(token)
        || !token.bytes().all(|b| b.is_ascii_graphic())
    {
        return Err("permission".into());
    }
    let client = Client::builder()
        .redirect(Policy::none())
        .timeout(Duration::from_secs(15))
        .build()
        .map_err(|_| "network")?;
    let blocks = request(
        client.get(format!("{api}/blocks/{page}/children?page_size=100")),
        token,
    )
    .await?;
    if blocks["has_more"] != false {
        return Err("target".into());
    }
    let marker = grant.text.lines().next().ok_or("stale")?;
    let mut targets = blocks["results"]
        .as_array()
        .ok_or("target")?
        .iter()
        .filter_map(|b| paragraph(b, page))
        .filter(|(_, s)| s == "OpenGlance" || s.lines().next() == Some(marker));
    let (id, old) = targets.next().ok_or("target")?;
    if targets.next().is_some() {
        return Err("target".into());
    }
    check().await?;
    if old == grant.text {
        return Ok(());
    }
    let chars: Vec<_> = grant.text.chars().collect();
    let parts: Vec<_> = chars
        .chunks(1000)
        .map(|c| json!({"type":"text","text":{"content":c.iter().collect::<String>()}}))
        .collect();
    let response = request(
        client
            .patch(format!("{api}/blocks/{id}"))
            .json(&json!({"paragraph":{"rich_text":parts}})),
        token,
    )
    .await?;
    if !paragraph(&response, page).is_some_and(|(block, text)| block == id && text == grant.text) {
        return Err("network".into());
    }
    Ok(())
}

#[tauri::command]
pub async fn notion_export(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, Arc<AppState>>,
    request: Export,
) -> Result<String, String> {
    crate::require_main_window(&window)?;
    let dir = archive::sessions_dir(&app)?;
    let current = async || {
        let _lock = state.archive_lock.lock().await;
        if !state.inner.lock().await.settings.save_answers {
            return Err("disabled".into());
        }
        preview(&dir, &request)
    };
    let text = current().await?;
    if let Some(grant) = &request.write {
        if grant.text != text {
            return Err("stale".into());
        }
        write(API, grant, async || {
            if current().await? != text {
                return Err("stale".into());
            }
            Ok(())
        })
        .await?;
    }
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Read, Write};

    #[tokio::test]
    async fn a_lost_ack_reuses_the_same_block_and_never_appends() {
        let page = Uuid::new_v4();
        let id = Uuid::new_v4();
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let api = format!("http://{}", listener.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            let mut content = "OpenGlance".to_string();
            for i in 0..5 {
                let (mut socket, _) = listener.accept().unwrap();
                socket
                    .set_read_timeout(Some(Duration::from_secs(3)))
                    .unwrap();
                let mut r = BufReader::new(&socket);
                let mut line = String::new();
                r.read_line(&mut line).unwrap();
                let patch = i == 1 || i == 4;
                if patch {
                    assert!(line.starts_with(&format!("PATCH /blocks/{id} ")));
                } else {
                    assert!(line.starts_with(&format!("GET /blocks/{page}/children?")));
                }
                let mut size = 0;
                loop {
                    line.clear();
                    if r.read_line(&mut line).unwrap() == 0 || line == "\r\n" {
                        break;
                    }
                    if let Some(s) = line.to_lowercase().strip_prefix("content-length: ") {
                        size = s.trim().parse().unwrap();
                    }
                }
                if patch {
                    let mut data = vec![0; size];
                    r.read_exact(&mut data).unwrap();
                    let body: Value = serde_json::from_slice(&data).unwrap();
                    content = body["paragraph"]["rich_text"][0]["text"]["content"]
                        .as_str()
                        .unwrap()
                        .into();
                    if i == 1 {
                        continue;
                    }
                }
                let block = json!({"type":"paragraph","parent":{"page_id":page},"id":id,"has_children":false,
                    "paragraph":{"rich_text":[{"type":"text","plain_text":content}]}});
                let bytes = if patch {
                    block
                } else {
                    json!({"has_more":false,"results":[block]})
                }
                .to_string();
                write!(
                    socket,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{bytes}",
                    bytes.len()
                )
                .unwrap();
            }
            content
        });
        let mut grant = Grant {
            page,
            token: "fixture-only".into(),
            confirmed: false,
            text: "OpenGlance · demo\nFirst".into(),
        };
        assert!(write(&api, &grant, async || Ok(())).await.is_err());
        grant.confirmed = true;
        assert!(write(&api, &grant, async || Ok(())).await.is_err());
        write(&api, &grant, async || Ok(())).await.unwrap();
        grant.text = "OpenGlance · demo\nSecond".into();
        write(&api, &grant, async || Ok(())).await.unwrap();
        assert_eq!(server.join().unwrap(), grant.text);
        assert_eq!(
            sanitize("Notes\n/Users/example/a\nntn_sample"),
            "Notes\n[redacted line]\n[redacted line]"
        );
    }
}
