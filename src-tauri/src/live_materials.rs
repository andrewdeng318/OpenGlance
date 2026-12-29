//! Session-scoped edits. Only the overlay receives the reviewed source text.
use crate::{context, meeting, state::*};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use tauri::{AppHandle, State, WebviewWindow};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Materials {
    revision: Option<(String, String)>,
    destination: LlmDestination,
    allow_auto: bool,
    needs_consent: bool,
    brief: Option<ContextPack>,
    selected: Vec<String>,
    packs: Vec<ContextPack>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Update {
    revision: Option<(String, String)>,
    destination_key: String,
    confirm_cloud: bool,
    selected: Vec<meeting::Attachment>,
}

fn edit(
    g: &mut RuntimeInner,
    session: &str,
    mut packs: Vec<ContextPack>,
    update: Option<Update>,
) -> Result<Option<Materials>, String> {
    if !matches!(g.session_phase, SessionPhase::Active | SessionPhase::Paused)
        || g.current_session.as_ref().map(|r| r.session_id.as_str()) != Some(session)
        || !g.overlay_visible
    {
        return Err("session".into());
    }
    let current = g.mounted_context.as_ref();
    let revision = current.map(|m| (m.pack_id.clone(), m.pack_updated_at.clone()));
    let destination = context::current_llm_destination(g.live());
    let allow_auto = current.map_or(g.live().auto_answer, |m| m.allow_auto_answer);
    let brief = current.and_then(|m| {
        m.parts
            .iter()
            .find(|p| p.id.starts_with("series:"))
            .cloned()
    });
    let Some(mut change) = update else {
        let mut selected = Vec::new();
        if let Some(m) = current {
            if m.source_ids.is_empty() {
                selected.push(m.pack_id.clone());
            } else {
                selected.extend(
                    m.source_ids
                        .iter()
                        .filter(|id| !id.starts_with("series:") && !id.starts_with("review:"))
                        .cloned(),
                );
            }
        }
        if selected.iter().any(|id| !packs.iter().any(|p| p.id == *id)) {
            return Err("materials".into());
        }
        let needs_consent = destination.is_cloud
            && current
                .is_some_and(|m| m.cloud_consent_destination.as_ref() != Some(&destination.key));
        return Ok(Some(Materials {
            revision,
            destination,
            allow_auto,
            needs_consent,
            brief,
            selected,
            packs,
        }));
    };
    if g.active_request_id.is_some() || g.pending_snapshot.is_some() {
        return Err("busy".into());
    }
    if revision != change.revision || destination.key != change.destination_key {
        return Err("stale".into());
    }
    if let Some(p) = &brief {
        change.selected.push(meeting::Attachment {
            id: p.id.clone(),
            updated_at: p.updated_at.clone(),
        });
        packs.push(p.clone());
    }
    if destination.is_cloud
        && !change.selected.is_empty()
        && (!change.confirm_cloud || !destination.configured || !g.live().cloud_disclosure_accepted)
    {
        return Err("consent".into());
    }
    let mut next = meeting::assemble(
        change.selected,
        &packs,
        allow_auto,
        destination.is_cloud.then_some(destination.key),
    )?;
    if let (Some(m), Some(old)) = (&mut next, current) {
        m.source_ids.extend(
            old.source_ids
                .iter()
                .filter(|id| id.starts_with("review:"))
                .cloned(),
        );
    }
    g.detach_context();
    g.mounted_context = next;
    Ok(None)
}

#[tauri::command]
pub async fn meeting_materials(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, Arc<AppState>>,
    session_id: String,
    update: Option<Update>,
) -> Result<Option<Materials>, String> {
    crate::require_overlay_window(&window)?;
    let _io = state.context_lock.lock().await;
    let mut g = state.inner.lock().await;
    let packs = context::meeting_packs(&context::context_packs_path(&app)?, g.series_link.as_ref().map(|s| s.0), &[])
        .map_err(|_| "materials")?;
    let result = edit(&mut g, &session_id, packs, update)?;
    drop(g);
    if result.is_none() {
        crate::broadcast_snapshot(&app, state.inner());
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pack(id: &str) -> ContextPack {
        ContextPack {
            id: id.into(),
            title: id.into(),
            content: format!("Text for {id}"),
            updated_at: "v1".into(),
            source_kind: "text".into(),
            source_label: String::new(),
            redacted_count: 0,
            estimated_tokens: 3,
            over_budget: false,
        }
    }

    fn update(view: &Materials, ids: &[&str]) -> Update {
        Update {
            revision: view.revision.clone(),
            destination_key: view.destination.key.clone(),
            confirm_cloud: false,
            selected: ids
                .iter()
                .map(|id| meeting::Attachment {
                    id: id.to_string(),
                    updated_at: "v1".into(),
                })
                .collect(),
        }
    }

    #[tokio::test]
    async fn live_edits_keep_brief_and_provenance_but_never_cross_sessions() {
        let state = AppState::new(Settings::default());
        let mut g = state.inner.lock().await;
        g.session_phase = SessionPhase::Active;
        g.overlay_visible = true;
        let mut live = g.settings.clone();
        live.model_mode = ModelMode::Local;
        live.auto_answer = true;
        g.meeting_settings = Some(live);
        let record = SessionRecord::new(ModelMode::Local);
        let id = record.session_id.clone();
        g.current_session = Some(record);
        let brief = pack("series:sample");
        let mut m = meeting::assemble(
            vec![meeting::Attachment {
                id: brief.id.clone(),
                updated_at: "v1".into(),
            }],
            std::slice::from_ref(&brief),
            false,
            None,
        )
        .unwrap()
        .unwrap();
        m.source_ids.push("review:sample".into());
        g.mounted_context = Some(m);
        let library = || vec![pack("note")];
        let before = edit(&mut g, &id, library(), None).unwrap().unwrap();
        assert!(before.selected.is_empty());
        let add = || Some(update(&before, &["note"]));
        assert!(edit(&mut g, "other", library(), add()).is_err());
        let mut changed = library();
        changed[0].updated_at = "v2".into();
        assert!(edit(&mut g, &id, changed, add()).is_err());
        g.active_request_id = Some("busy".into());
        assert!(edit(&mut g, &id, library(), add()).is_err());
        g.active_request_id = None;
        edit(&mut g, &id, library(), add()).unwrap();
        assert!(edit(&mut g, &id, library(), add()).is_err());
        let mounted = g.mounted_context.as_ref().unwrap();
        assert!(!mounted.allow_auto_answer);
        assert_eq!(
            mounted.content,
            "Text for note\n\n---\n\nText for series:sample"
        );
        g.session_phase = SessionPhase::Paused;
        let after = edit(&mut g, &id, library(), None).unwrap().unwrap();
        assert_eq!(after.selected, vec!["note"]);
        let previous = g.mounted_context.clone();
        for replacement in [None, Some(pack("note"))] {
            g.mounted_context = previous.clone();
            assert!(g.context_source_changed("note", replacement.as_ref()));
            let remaining = g.mounted_context.as_ref().unwrap();
            assert_eq!(remaining.content, "Text for series:sample");
            assert!(remaining.cloud_consent_destination.is_none());
            assert!(remaining.source_ids.iter().any(|id| id == "review:sample"));
        }
        g.mounted_context = previous;
        edit(&mut g, &id, library(), Some(update(&after, &[]))).unwrap();
        assert_eq!(
            g.mounted_context.as_ref().unwrap().content,
            "Text for series:sample"
        );
        assert!(g.context_source_changed("review:sample", None));
        assert!(g.mounted_context.is_none());
    }

    #[tokio::test]
    async fn changes_require_fresh_consent_for_the_actual_live_destination() {
        let state = AppState::new(Settings::default());
        let mut g = state.inner.lock().await;
        let record = SessionRecord::new(ModelMode::Cloud);
        let id = record.session_id.clone();
        g.current_session = Some(record);
        g.session_phase = SessionPhase::Active;
        g.overlay_visible = true;
        g.settings.model_mode = ModelMode::Cloud;
        g.settings.cloud_model = "synthetic".into();
        g.settings.cloud_disclosure_accepted = true;
        let library = || vec![pack("a"), pack("b")];
        let data = edit(&mut g, &id, library(), None).unwrap().unwrap();
        assert!(data.destination.is_cloud);
        let mut consent = update(&data, &["a"]);
        assert!(edit(&mut g, &id, library(), Some(update(&data, &["a"]))).is_err());
        consent.confirm_cloud = true;
        edit(&mut g, &id, library(), Some(consent)).unwrap();
        let next = edit(&mut g, &id, library(), None).unwrap().unwrap();
        assert!(edit(&mut g, &id, library(), Some(update(&next, &["a", "b"]))).is_err());
        let mut stale = update(&next, &["a", "b"]);
        stale.confirm_cloud = true;
        g.settings.cloud_model = "different".into();
        assert!(edit(&mut g, &id, library(), Some(stale)).is_err());
        assert_eq!(g.mounted_context.as_ref().unwrap().content, "Text for a");
    }
}
