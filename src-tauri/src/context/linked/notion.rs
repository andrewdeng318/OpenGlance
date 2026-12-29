//! Read only the selected page's own top-level text. Never follow a pasted URL.
use super::{Pending, Preview, Source, context_packs_path, linked, load_packs_from_path};
use crate::{series, state::AppState};
use reqwest::{Client, RequestBuilder, redirect::Policy};
use serde_json::Value;
use std::{sync::Arc, time::Duration};
use tauri::{AppHandle, State, WebviewWindow};
use url::Url;
use uuid::Uuid;

const API: &str = "https://api.notion.com/v1";
const DENIED: &str = "notion_denied";
const FAILED: &str = "notion_failed";

fn page_id(input: &str) -> Result<Uuid, &'static str> {
    let text = input.trim();
    if let Ok(id) = Uuid::parse_str(text) {
        return Ok(id);
    }
    let url = Url::parse(text).map_err(|_| "notion_id")?;
    if url.scheme() != "https"
        || !url.host_str().is_some_and(|host| {
            matches!(host, "notion.so" | "www.notion.so") || host.ends_with(".notion.site")
        })
    {
        return Err("notion_id");
    }
    let last = url
        .path()
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or_default();
    Uuid::parse_str(last)
        .or_else(|_| Uuid::parse_str(last.rsplit('-').next().unwrap_or_default()))
        .map_err(|_| "notion_id")
}

async fn get(request: RequestBuilder, key: &str) -> Result<Value, &'static str> {
    let mut response = request
        .header("Notion-Version", "2026-12-01")
        .bearer_auth(key)
        .send()
        .await
        .map_err(|_| FAILED)?;
    match response.status().as_u16() {
        200 => (),
        401 | 403 | 404 => return Err(DENIED),
        _ => return Err(FAILED),
    }
    let mut bytes = Vec::new();
    while let Some(part) = response.chunk().await.map_err(|_| FAILED)? {
        if bytes.len() + part.len() > 2_000_000 {
            return Err("notion_size");
        }
        bytes.extend_from_slice(&part);
    }
    serde_json::from_slice(&bytes).map_err(|_| FAILED)
}

fn plain(value: &Value) -> String {
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|span| span.get("plain_text")?.as_str())
        .collect()
}

async fn read_page(api: &str, page: Uuid, key: &str) -> Result<(String, String), &'static str> {
    let client = Client::builder()
        .redirect(Policy::none())
        .no_proxy()
        .timeout(Duration::from_secs(10))
        .build()
        .map_err(|_| FAILED)?;
    let metadata = get(client.get(format!("{api}/pages/{page}")), key).await?;
    if metadata["in_trash"] == true || metadata["archived"] == true {
        return Err(DENIED);
    }
    if metadata["id"]
        .as_str()
        .and_then(|v| Uuid::parse_str(v).ok())
        != Some(page)
    {
        return Err(FAILED);
    }
    let title = metadata["properties"]
        .as_object()
        .and_then(|props| props.values().find(|v| v["type"] == "title"))
        .map(|v| plain(&v["title"]))
        .filter(|v| !v.trim().is_empty())
        .unwrap_or_else(|| "Notion".into());
    let mut body = String::new();
    let mut cursor = None::<String>;
    for _ in 0..10 {
        let mut request = client.get(format!("{api}/blocks/{page}/children?page_size=100"));
        if let Some(ref cursor) = cursor {
            request = request.query(&[("start_cursor", cursor)]);
        }
        let batch = get(request, key).await?;
        for item in batch["results"].as_array().ok_or(FAILED)? {
            let kind = item["type"].as_str().ok_or(FAILED)?;
            if !matches!(
                kind,
                "paragraph"
                    | "heading_1"
                    | "heading_2"
                    | "heading_3"
                    | "bulleted_list_item"
                    | "numbered_list_item"
                    | "quote"
                    | "callout"
                    | "to_do"
                    | "toggle"
                    | "code"
            ) {
                continue;
            }
            let text = plain(&item[kind]["rich_text"]);
            if text.trim().is_empty() {
                continue;
            }
            if kind == "to_do" {
                body.push_str(if item[kind]["checked"] == true {
                    "- [x] "
                } else {
                    "- [ ] "
                });
            }
            body.push_str(&text);
            body.push('\n');
            if body.len() > super::super::MAX_RAW_BYTES {
                return Err("notion_size");
            }
        }
        if !batch["has_more"].as_bool().ok_or(FAILED)? {
            if body.trim().is_empty() {
                return Err("notion_empty");
            }
            // Mask a reflected credential even when it spans rich text runs.
            return Ok((
                title.replace(key, "[REDACTED_SECRET]"),
                body.replace(key, "[REDACTED_SECRET]"),
            ));
        }
        cursor = Some(batch["next_cursor"].as_str().ok_or(FAILED)?.to_owned());
    }
    Err("notion_size")
}

#[tauri::command]
pub(crate) async fn preview_page(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, Arc<AppState>>,
    pending: State<'_, Pending>,
    series_id: Uuid,
    id: Option<String>,
    page: String,
    secret: String,
) -> Result<Preview, String> {
    crate::require_main_window(&window)?;
    let key = secret.trim();
    if key.is_empty() || key.len() > 1024 || key.contains(char::is_whitespace) {
        return Err("notion_key".into());
    }
    let mut slot = pending.0.try_lock().map_err(|_| "busy")?;
    *slot = None;
    let path = context_packs_path(&app)?;
    let (page, previous) = {
        let _io = state.context_lock.lock().await;
        let _archive = state.archive_lock.lock().await;
        series::require_series(&app, series_id)?;
        let library = load_packs_from_path(&path)?;
        if let Some(id) = &id {
            let item = linked(&library, series_id, id)?;
            let Some(Source::Notion(page)) = item.source else {
                return Err("stale".into());
            };
            (page, Some(item.pack.clone()))
        } else {
            let page = page_id(&page)?;
            if library
                .iter()
                .any(|p| p.source == Some(Source::Notion(page)) && p.pins.contains_key(&series_id))
            {
                return Err("linked".into());
            }
            (page, None)
        }
    };
    let response = tokio::time::timeout(Duration::from_secs(25), read_page(API, page, key))
        .await
        .map_err(|_| FAILED)?;
    let (title, content) = match response {
        Err(DENIED) if previous.is_some() => {
            let _edit = state.edit_materials().await;
            let _io = state.context_lock.lock().await;
            let _archive = state.archive_lock.lock().await;
            let id = id.ok_or("stale")?;
            super::revoke(&path, series_id, &id)?;
            if state.inner.lock().await.context_source_changed(&id, None) {
                crate::broadcast_snapshot(&app, state.inner());
            }
            return Err("notion_revoked".into());
        }
        other => other?,
    };
    let draft = Source::Notion(page).draft(series_id, previous.as_ref(), &title, content)?;
    *slot = Some(draft.clone());
    Ok(draft)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::io::{BufRead, BufReader, Write};

    #[tokio::test]
    async fn reads_only_the_requested_page_and_surfaces_access_loss() {
        let page = Uuid::new_v4();
        assert_eq!(
            page_id(&format!(
                "https://www.notion.so/demo/Plan-{}?v=ignored",
                page.simple()
            ))
            .unwrap(),
            page
        );
        assert!(page_id(&format!("https://example.org/{page}")).is_err());
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let api = format!("http://{}", listener.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            let block = format!("/blocks/{page}/children?page_size=100");
            for (path, status, data) in [
                (
                    format!("/pages/{page}"),
                    200,
                    json!({"id":page,"properties":{"Name":{"type":"title","title":[{"plain_text":"Launch fixture"}]}}}),
                ),
                (
                    block.clone(),
                    200,
                    json!({"has_more":true,"next_cursor":"next","results":[
                        {"type":"child_page","child_page":{"title":"Excluded"}},
                        {"type":"paragraph","paragraph":{"rich_text":[{"plain_text":"Review fix","href":"private"},{"plain_text":"ture"}]}}
                    ]}),
                ),
                (
                    format!("{block}&start_cursor=next"),
                    200,
                    json!({"has_more":false,"results":[
                        {"type":"to_do","to_do":{"checked":true,"rich_text":[{"plain_text":"Pack"}]}}
                    ]}),
                ),
                (
                    format!("/pages/{page}"),
                    403,
                    json!({"message":"Not shown"}),
                ),
            ] {
                let (mut socket, _) = listener.accept().unwrap();
                socket
                    .set_read_timeout(Some(Duration::from_secs(3)))
                    .unwrap();
                let mut lines = BufReader::new(&socket).lines();
                assert_eq!(
                    lines.next().unwrap().unwrap(),
                    format!("GET {path} HTTP/1.1")
                );
                let headers = lines
                    .map(Result::unwrap)
                    .take_while(|l| !l.is_empty())
                    .collect::<Vec<_>>()
                    .join("\n")
                    .to_ascii_lowercase();
                assert!(headers.contains("authorization: bearer fixture"));
                assert!(headers.contains("notion-version: 2026-12-01"));
                let body = data.to_string();
                write!(socket,"HTTP/1.1 {status} Result\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()).unwrap();
            }
        });
        let (title, body) = read_page(&api, page, "fixture").await.unwrap();
        assert_eq!(title, "Launch [REDACTED_SECRET]");
        assert_eq!(body, "Review [REDACTED_SECRET]\n- [x] Pack\n");
        assert_eq!(read_page(&api, page, "fixture").await.unwrap_err(), DENIED);
        server.join().unwrap();
    }
}
