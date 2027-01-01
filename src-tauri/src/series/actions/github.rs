//! One confirmed create per saved action. Unknown outcomes allow recovery by GET only.
use super::{
    AppHandle, AppState, Arc, Board, Deserialize, Path, Request, Serialize, State, Uuid,
    WebviewWindow, archive, board, load, save,
};
use reqwest::{Client, redirect::Policy};
use serde_json::{Value, json};
use std::time::Duration;

#[derive(Clone, Serialize, Deserialize, PartialEq)]
pub(super) struct Link {
    repo: String,
    reference: Uuid,
    number: Option<u64>,
    // An existing issue has no creation marker. Pin its identity after verification.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    issue_id: Option<u64>,
    closed: Option<bool>,
    #[serde(
        default,
        rename = "closeReason",
        skip_serializing_if = "Option::is_none"
    )]
    close_reason: Option<CloseReason>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
enum CloseReason {
    Completed,
    NotPlanned,
    Duplicate,
}

fn close_reason(closed: bool, issue: &Value) -> Option<CloseReason> {
    match (closed, issue["state_reason"].as_str()) {
        (true, Some("completed")) => Some(CloseReason::Completed),
        (true, Some("not_planned")) => Some(CloseReason::NotPlanned),
        (true, Some("duplicate")) => Some(CloseReason::Duplicate),
        _ => None,
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncRequest {
    series_id: Uuid,
    action_id: Uuid,
    revision: Uuid,
    evidence_revision: String,
    repo: String,
    token: String,
    operation: Operation,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
enum Operation {
    Create {
        confirmed: bool,
        title: String,
        body: String,
        reference: Uuid,
    },
    Link {
        confirmed: bool,
        number: u64,
    },
    Find,
    Refresh {
        number: u64,
    },
}

#[derive(Serialize)]
pub struct ResultView {
    board: Board,
    error: Option<String>,
}

fn validate(req: &SyncRequest) -> Result<(), String> {
    let (owner, repo) = req.repo.split_once('/').ok_or("repo")?;
    if owner.is_empty()
        || owner.len() > 39
        || repo.is_empty()
        || repo.len() > 100
        || matches!(repo, "." | "..")
        || !owner
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'-')
        || !repo
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"-_.".contains(&c))
    {
        return Err("repo".into());
    }
    if req.token.is_empty()
        && matches!(
            req.operation,
            Operation::Link {
                confirmed: true,
                ..
            } | Operation::Refresh { .. }
        )
    {
        return Ok(());
    }
    if !req.token.starts_with("github_pat_")
        || !(24..=512).contains(&req.token.len())
        || !req
            .token
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'_')
        || req.repo.contains(&req.token)
    {
        return Err("permission".into());
    }
    Ok(())
}

impl SyncRequest {
    fn read(&self, dir: &Path) -> Result<Board, String> {
        board(
            dir,
            Request {
                series_id: self.series_id,
                evidence_revision: self.evidence_revision.clone(),
                revision: None,
                change: None,
            },
        )
    }

    fn persist(
        &self,
        dir: &Path,
        expected: Option<&Link>,
        next: Option<Link>,
    ) -> Result<(), String> {
        let mut lib = load(dir)?;
        let task = lib
            .actions
            .get_mut(&self.series_id)
            .and_then(|tasks| tasks.get_mut(&self.action_id))
            .ok_or("stale")?;
        if task.github.as_ref() != expected {
            return Err("stale".into());
        }
        task.github = next;
        save(dir, &mut lib)
    }

    fn prepare(&self, dir: &Path) -> Result<(Link, Option<Value>), String> {
        validate(self)?;
        let current = self.read(dir)?;
        let row = current.actions.get(&self.action_id).ok_or("stale")?;
        if current.revision != Some(self.revision) || row.needs_relink {
            return Err("stale".into());
        }
        match (&self.operation, &row.github) {
            (
                Operation::Create {
                    confirmed: true,
                    title,
                    body,
                    reference,
                },
                None,
            ) => {
                let owner = row.fields.owner.as_deref().unwrap_or("—");
                let due = row
                    .fields
                    .due
                    .map(|date| date.to_string())
                    .unwrap_or_else(|| "—".into());
                let expected = format!("Owner: {owner}\nDue: {due}\nOpenGlance: {reference}");
                if *title != row.fields.title || *body != expected {
                    return Err("stale".into());
                }
                for field in [title.as_str(), owner] {
                    if field.contains(&self.token)
                        || field.contains("github_pat_")
                        || crate::context::redact_secrets(field).1 > 0
                    {
                        return Err("sensitive".into());
                    }
                }
                let pending = Link {
                    repo: self.repo.clone(),
                    reference: *reference,
                    number: None,
                    issue_id: None,
                    closed: None,
                    close_reason: None,
                };
                // A crash after dispatch must not make a second POST possible.
                self.persist(dir, None, Some(pending.clone()))?;
                Ok((pending, Some(json!({"title":title,"body":body}))))
            }
            (
                Operation::Link {
                    confirmed: true,
                    number,
                },
                None,
            ) if *number > 0 => {
                // A read needs no pending record. Never replace an unresolved create.
                Ok((
                    Link {
                        repo: self.repo.clone(),
                        reference: Uuid::new_v4(),
                        number: Some(*number),
                        issue_id: None,
                        closed: None,
                        close_reason: None,
                    },
                    None,
                ))
            }
            (Operation::Find, Some(link)) if link.repo == self.repo && link.number.is_none() => {
                Ok((link.clone(), None))
            }
            (Operation::Refresh { number }, Some(link))
                if link.repo == self.repo
                    && *number > 0
                    && link.number.is_none_or(|known| known == *number) =>
            {
                // An unconfirmed creation still needs the original recovery flow.
                if link.number.is_none() && self.token.is_empty() {
                    return Err("permission".into());
                }
                Ok((link.clone(), None))
            }
            _ => Err("stale".into()),
        }
    }

    fn finish(
        &self,
        dir: &Path,
        link: Link,
        outcome: Result<Link, String>,
    ) -> Result<ResultView, String> {
        let error = match outcome {
            Ok(next) => {
                if matches!(self.operation, Operation::Link { .. }) {
                    let board = self.read(dir)?;
                    if board.revision != Some(self.revision)
                        || board
                            .actions
                            .get(&self.action_id)
                            .is_none_or(|row| row.needs_relink)
                    {
                        return Err("stale".into());
                    }
                    self.persist(dir, None, Some(next))?;
                } else {
                    self.persist(dir, Some(&link), Some(next))?;
                }
                None
            }
            Err(reason) => {
                // Only a definite failure before creation allows another confirmed POST.
                if matches!(self.operation, Operation::Create { .. })
                    && matches!(reason.as_str(), "rejected" | "disconnected")
                {
                    self.persist(dir, Some(&link), None)?;
                }
                Some(reason)
            }
        };
        Ok(ResultView {
            board: self.read(dir)?,
            error,
        })
    }
}

fn unique_match(search: &Value) -> Result<&Value, String> {
    if search["incomplete_results"] != false || search["total_count"] != 1 {
        return Err("unresolved".into());
    }
    match search["items"].as_array().map(Vec::as_slice) {
        Some([issue]) => Ok(issue),
        _ => Err("unresolved".into()),
    }
}

async fn send(
    api: &str,
    req: &SyncRequest,
    link: &Link,
    payload: Option<Value>,
) -> Result<Link, String> {
    let client = Client::builder()
        .redirect(Policy::none())
        .retry(reqwest::retry::never())
        .timeout(Duration::from_secs(8))
        .user_agent("OpenGlance")
        .build()
        .map_err(|_| "disconnected")?;
    let path = format!("{api}/repos/{}/issues", link.repo);
    let (builder, expected, status) = match (&req.operation, payload) {
        (Operation::Create { .. }, Some(body)) => (client.post(path).json(&body), None, 201),
        (Operation::Find, None) if link.number.is_none() => {
            let query = format!(
                r#"repo:{} is:issue in:body "{}""#,
                link.repo, link.reference
            );
            (
                client
                    .get(format!("{api}/search/issues"))
                    .query(&[("q", query.as_str()), ("per_page", "2")]),
                None,
                200,
            )
        }
        (
            Operation::Link {
                confirmed: true,
                number,
            }
            | Operation::Refresh { number },
            None,
        ) => (client.get(format!("{path}/{number}")), Some(*number), 200),
        _ => return Err("stale".into()),
    };
    let builder = if req.token.is_empty() {
        builder
    } else {
        builder.bearer_auth(&req.token)
    };
    let mut response = builder
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .map_err(|error| {
            if error.is_connect() {
                "disconnected"
            } else {
                "network"
            }
        })?;
    match response.status().as_u16() {
        code if code == status => (),
        401 | 403 | 404 | 429 if req.token.is_empty() => return Err("publicRead".into()),
        400 | 401 | 403 | 404 | 410 | 422 => return Err("rejected".into()),
        _ => return Err("network".into()),
    }
    let mut bytes = Vec::new();
    while let Some(part) = response.chunk().await.map_err(|_| "network")? {
        if bytes.len() + part.len() > 1_000_000 {
            return Err("network".into());
        }
        bytes.extend_from_slice(&part);
    }
    let data: Value = serde_json::from_slice(&bytes).map_err(|_| "network")?;
    let issue = if matches!(req.operation, Operation::Find) {
        unique_match(&data)?
    } else {
        &data
    };
    let number = issue["number"]
        .as_u64()
        .filter(|n| *n > 0)
        .ok_or("network")?;
    let url = format!("https://github.com/{}/issues/{number}", link.repo);
    let issue_id = issue["id"].as_u64().filter(|id| *id > 0);
    let marker = format!("OpenGlance: {}", link.reference);
    if expected.is_some_and(|id| id != number)
        || (matches!(req.operation, Operation::Link { .. }) && issue_id.is_none())
        || (link.issue_id.is_some() && link.issue_id != issue_id)
        || issue.get("pull_request").is_some()
        || !issue["html_url"]
            .as_str()
            .is_some_and(|s| s.eq_ignore_ascii_case(&url))
        || (link.number.is_none()
            && !issue["body"]
                .as_str()
                .is_some_and(|s| s.lines().any(|line| line == marker)))
    {
        return Err("mismatch".into());
    }
    let closed = match issue["state"].as_str() {
        Some("open") => false,
        Some("closed") => true,
        _ => return Err("network".into()),
    };
    Ok(Link {
        number: Some(number),
        issue_id,
        closed: Some(closed),
        close_reason: close_reason(closed, issue),
        ..link.clone()
    })
}

#[tauri::command]
pub async fn github_issue(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, Arc<AppState>>,
    request: SyncRequest,
) -> Result<ResultView, String> {
    crate::require_main_window(&window)?;
    let dir = archive::sessions_dir(&app)?;
    let _writer = crate::review::notion::WRITER
        .try_lock()
        .map_err(|_| "busy")?;
    let (link, payload) = {
        let _lock = state.archive_lock.lock().await;
        if !state.inner.lock().await.settings.save_answers {
            return Err("disabled".into());
        }
        request.prepare(&dir)?
    };
    let outcome = send("https://api.github.com", &request, &link, payload).await;
    let _lock = state.archive_lock.lock().await;
    if matches!(request.operation, Operation::Link { .. })
        && !state.inner.lock().await.settings.save_answers
    {
        return Err("disabled".into());
    }
    request.finish(&dir, link, outcome)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::series::{Change, actions, evidence, tests::add, update};
    use std::{
        fs,
        io::{BufRead, BufReader, Read, Write},
        net::TcpListener,
    };

    #[test]
    fn only_known_reasons_from_closed_issues_are_saved() {
        let old = json!({"repo":"demo/north","reference":Uuid::new_v4(),"number":42,"closed":true});
        let link: Link = serde_json::from_value(old.clone()).unwrap();
        assert_eq!(serde_json::to_value(link).unwrap(), old);
        for reason in ["completed", "not_planned", "duplicate"] {
            let issue = json!({"state_reason": reason});
            assert_eq!(
                serde_json::to_value(close_reason(true, &issue)).unwrap(),
                reason
            );
            assert_eq!(close_reason(false, &issue), None);
        }
        for reason in [Value::Null, json!("other"), json!("reopened")] {
            assert_eq!(close_reason(true, &json!({"state_reason":reason})), None);
        }
    }

    #[test]
    fn incomplete_or_ambiguous_search_does_not_establish_a_link() {
        for (incomplete, count) in [(true, 1), (false, 2), (false, 0)] {
            assert!(
                unique_match(&json!({
                    "incomplete_results": incomplete, "total_count": count,
                    "items": [{"number": 42}]
                }))
                .is_err()
            );
        }
    }

    fn blocked_action() -> (std::path::PathBuf, Uuid, Uuid, String, Board) {
        let dir = std::env::temp_dir().join(format!("tracker-{}", Uuid::new_v4()));
        fs::create_dir(&dir).unwrap();
        let lib = update(
            &dir,
            None,
            Some(Change::Create {
                name: "North".into(),
            }),
        )
        .unwrap();
        let series_id = *lib.series.keys().next().unwrap();
        let session = add(&dir, 1, "- Private meeting evidence");
        let lib = update(
            &dir,
            lib.revision,
            Some(Change::Assign {
                from: None,
                to: Some(series_id),
                sessions: [session].into(),
            }),
        )
        .unwrap();
        let data = evidence(&dir, series_id).unwrap();
        let result = board(
            &dir,
            Request {
                series_id,
                evidence_revision: data.revision,
                revision: lib.revision,
                change: Some(
                    serde_json::from_value(json!({
                        "kind": "put",
                        "id": null,
                        "fields": {
                            "title": "Prepare demo",
                            "status": "blocked",
                            "owner": "Kai",
                            "reason": "Private blocker",
                            "due": null
                        },
                        "keys": [data.items[0].key]
                    }))
                    .unwrap(),
                ),
            },
        )
        .unwrap();
        (dir, series_id, session, data.items[0].key.clone(), result)
    }

    #[tokio::test]
    async fn existing_issue_uses_only_get_and_keeps_the_local_blocker() {
        let (dir, series_id, _, _, result) = blocked_action();
        let action_id = *result.actions.keys().next().unwrap();
        let mut req = SyncRequest {
            series_id,
            action_id,
            revision: result.revision.unwrap(),
            evidence_revision: result.evidence_revision,
            repo: "demo/north".into(),
            token: format!("github_pat_{}", Uuid::new_v4().simple()),
            operation: Operation::Link {
                confirmed: false,
                number: 42,
            },
        };
        assert!(req.prepare(&dir).is_err());
        req.operation = Operation::Link {
            confirmed: true,
            number: 42,
        };
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let api = format!("http://{}", listener.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            for i in 0..5 {
                let (mut socket, _) = listener.accept().unwrap();
                socket
                    .set_read_timeout(Some(Duration::from_secs(3)))
                    .unwrap();
                let mut request = BufReader::new(&socket).lines();
                assert_eq!(
                    request.next().unwrap().unwrap(),
                    "GET /repos/demo/north/issues/42 HTTP/1.1"
                );
                let mut authorized = false;
                for header in request {
                    let line = header.unwrap();
                    if line.is_empty() {
                        break;
                    }
                    authorized |= line.to_lowercase().starts_with("authorization:");
                    assert!(!line.to_lowercase().starts_with("content-length:"));
                    assert!(!line.contains("Private") && !line.contains("Prepare demo"));
                }
                assert_eq!(authorized, i == 0 || i == 4);
                if i == 3 {
                    write!(
                        socket,
                        "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                    )
                    .unwrap();
                    continue;
                }
                let mut issue = json!({"html_url":"https://github.com/demo/north/issues/42",
                    "id":if i==4 { 100 } else { 99 }, "number":42, "state":"closed", "state_reason":"completed"});
                if i == 0 {
                    issue["pull_request"] = json!({});
                }
                let reply = issue.to_string();
                write!(
                    socket,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    reply.len(),
                    reply
                )
                .unwrap();
            }
        });
        for i in 0..5 {
            if i == 1 {
                req.token.clear();
            } else if i == 4 {
                req.token = format!("github_pat_{}", Uuid::new_v4().simple());
            }
            let (link, payload) = req.prepare(&dir).unwrap();
            assert!(payload.is_none());
            let outcome = send(&api, &req, &link, payload).await;
            let result = req.finish(&dir, link, outcome).unwrap();
            let row = &result.board.actions[&action_id];
            assert!(row.fields.status == actions::Status::Blocked);
            assert_eq!(row.fields.reason.as_deref(), Some("Private blocker"));
            assert_eq!(
                result.error.as_deref(),
                match i {
                    0 | 4 => Some("mismatch"),
                    3 => Some("publicRead"),
                    _ => None,
                }
            );
            if i == 0 {
                assert!(row.github.is_none());
            } else {
                let saved = row.github.as_ref().unwrap();
                assert_eq!(saved.issue_id, Some(99));
                assert_eq!(saved.closed, Some(true));
                req.revision = result.board.revision.unwrap();
                if i == 1 {
                    assert!(req.prepare(&dir).is_err());
                }
                req.operation = Operation::Refresh { number: 42 };
            }
        }
        server.join().unwrap();
        fs::remove_dir_all(dir).unwrap();
    }

    #[tokio::test]
    async fn saved_action_posts_once_then_recovers_and_refreshes_without_overwriting() {
        let (dir, series_id, session, key, result) = blocked_action();
        let action_id = *result.actions.keys().next().unwrap();
        let reference = Uuid::new_v4();
        let body = format!("Owner: Kai\nDue: —\nOpenGlance: {reference}");
        let mut req = SyncRequest {
            series_id,
            action_id,
            revision: result.revision.unwrap(),
            evidence_revision: result.evidence_revision,
            repo: "demo/north".into(),
            token: format!("github_pat_{}", Uuid::new_v4().simple()),
            operation: Operation::Create {
                confirmed: false,
                title: "Prepare demo".into(),
                body: body.clone(),
                reference,
            },
        };
        assert!(req.prepare(&dir).is_err());
        if let Operation::Create { confirmed, .. } = &mut req.operation {
            *confirmed = true;
        }
        let token = std::mem::take(&mut req.token);
        assert!(matches!(req.prepare(&dir), Err(e) if e == "permission"));
        req.token = token;
        for reason in ["disconnected", "rejected"] {
            let (pending, _) = req.prepare(&dir).unwrap();
            let result = req.finish(&dir, pending, Err(reason.into())).unwrap();
            assert!(result.board.actions[&action_id].github.is_none());
            assert!(req.prepare(&dir).is_err());
            req.revision = result.board.revision.unwrap();
        }
        let (pending, payload) = req.prepare(&dir).unwrap();
        req.revision = load(&dir).unwrap().revision.unwrap();
        assert!(req.prepare(&dir).is_err());
        assert!(
            !fs::read_to_string(dir.join(".meeting-series"))
                .unwrap()
                .contains(&req.token)
        );
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let api = format!("http://{}", listener.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            for i in 0..3 {
                let (mut socket, _) = listener.accept().unwrap();
                socket
                    .set_read_timeout(Some(Duration::from_secs(3)))
                    .unwrap();
                let mut reader = BufReader::new(&socket);
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                match i {
                    0 => assert!(line.starts_with("POST /repos/demo/north/issues ")),
                    1 => {
                        let path = line
                            .strip_prefix("GET /search/issues?")
                            .unwrap()
                            .split_whitespace()
                            .next()
                            .unwrap();
                        let params: Vec<_> = url::form_urlencoded::parse(path.as_bytes()).collect();
                        assert_eq!(params.len(), 2);
                        assert_eq!(params[0].0, "q");
                        assert_eq!(
                            params[0].1,
                            format!(r#"repo:demo/north is:issue in:body "{reference}""#)
                        );
                        assert_eq!(params[1].1, "2");
                    }
                    _ => assert!(line.starts_with("GET /repos/demo/north/issues/42 ")),
                }
                let mut size = 0;
                loop {
                    line.clear();
                    if reader.read_line(&mut line).unwrap() == 0 || line == "\r\n" {
                        break;
                    }
                    if let Some(len) = line.to_lowercase().strip_prefix("content-length: ") {
                        size = len.trim().parse().unwrap();
                    }
                }
                if i == 0 {
                    let mut bytes = vec![0; size];
                    reader.read_exact(&mut bytes).unwrap();
                    assert_eq!(
                        serde_json::from_slice::<Value>(&bytes).unwrap(),
                        json!({"title":"Prepare demo","body":body})
                    );
                    // Simulate an accepted issue whose response never arrives.
                    continue;
                }
                let issue = json!({"html_url":"https://github.com/demo/north/issues/42","number":42,"body":body,
                    "state":if i==1{"open"}else{"closed"}, "state_reason":if i==1{"reopened"}else{"completed"}});
                let reply = if i == 1 {
                    json!({"total_count": 1, "incomplete_results": false, "items": [issue]})
                } else {
                    issue
                }
                .to_string();
                write!(
                    socket,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    reply.len(),
                    reply
                )
                .unwrap();
            }
        });
        let outcome = send(&api, &req, &pending, payload).await;
        let result = req.finish(&dir, pending, outcome).unwrap();
        assert_eq!(result.error.as_deref(), Some("network"));
        assert!(result.board.actions[&action_id].github.is_some());
        assert!(req.prepare(&dir).is_err());
        let token = std::mem::take(&mut req.token);
        req.operation = Operation::Find;
        assert!(matches!(req.prepare(&dir), Err(e) if e == "permission"));
        req.operation = Operation::Refresh { number: 42 };
        assert!(matches!(req.prepare(&dir), Err(e) if e == "permission"));
        req.token = token;
        assert!(req.prepare(&dir).is_ok());
        for closed in [false, true] {
            req.operation = if closed {
                Operation::Refresh { number: 42 }
            } else {
                Operation::Find
            };
            let (current, payload) = req.prepare(&dir).unwrap();
            let link = send(&api, &req, &current, payload).await.unwrap();
            let board = req.finish(&dir, current, Ok(link)).unwrap().board;
            let row = &board.actions[&action_id];
            let saved = row.github.as_ref().unwrap();
            assert_eq!(saved.closed, Some(closed));
            assert_eq!(saved.close_reason, closed.then_some(CloseReason::Completed));
            assert!(row.fields.status == actions::Status::Blocked);
            req.revision = board.revision.unwrap();
        }
        server.join().unwrap();

        // The confirmed adoption uses the same local action command as the dialog.
        let adopt = || Request {
            series_id,
            evidence_revision: req.evidence_revision.clone(),
            revision: Some(req.revision),
            change: Some(
                serde_json::from_value(json!({
                    "kind": "put",
                    "id": action_id,
                    "fields": {
                        "title": "Prepare demo",
                        "owner": "Kai",
                        "due": null,
                        "reason": null,
                        "status": "closed"
                    },
                    "keys": [key]
                }))
                .unwrap(),
            ),
        };
        let adopted = board(&dir, adopt()).unwrap();
        assert!(matches!(board(&dir, adopt()), Err(reason) if reason == "stale"));
        req.evidence_revision = adopted.evidence_revision;
        let saved = req.read(&dir).unwrap();
        let row = &saved.actions[&action_id];
        assert!(row.fields.status == actions::Status::Closed);
        assert!(row.fields.reason.is_none());
        assert_eq!(row.github.as_ref().unwrap().number, Some(42));
        assert_eq!(row.github.as_ref().unwrap().reference, reference);
        assert_eq!(saved.closed_sources[&key], [session].into());
        fs::remove_dir_all(dir).unwrap();
    }
}
