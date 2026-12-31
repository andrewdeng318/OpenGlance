mod agenda;
mod ai;
mod annotations;
mod archive;
mod audio;
mod calls;
mod captions;
mod chapters;
mod context;
mod credentials;
mod dictation;
mod drafts;
mod echo;
mod imports;
mod live_materials;
mod platform;
mod playback;
mod meeting;
mod notes;
mod review;
mod series;
mod speakers;
mod state;

use crate::state::{
    AiRequestStatus, AnswerRecord, AppSnapshot, AppState, ArchiveOutcome, ArchiveStatus,
    AudioDeviceInfo, CloudProvider, ConnectionTestResult, ContextPack, ContextPreview,
    CredentialStatus, ModelMode, MountedContext, MountedContextMeta, PendingSnapshot, PendingSnapshotPreview,
    PermissionReport, ProtectionStatus, SaveContextPackInput, SessionPhase, SessionRecord,
    SessionSummary, Settings, ShortcutConfig, ShortcutRegistration,
};
use chrono::Utc;
use std::collections::HashMap;
use std::sync::Arc;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, State, WebviewWindow};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};
use uuid::Uuid;

fn require_main_window(window: &WebviewWindow) -> Result<(), String> {
    if window.label() != "main" {
        return Err("This action is only allowed from the Preferences window.".into());
    }
    Ok(())
}

fn require_overlay_window(window: &WebviewWindow) -> Result<(), String> {
    if window.label() != "overlay" {
        return Err("This action is only allowed from the Overlay window.".into());
    }
    Ok(())
}

fn build_pending_snapshot_preview(
    pending: &PendingSnapshot,
    guard: &state::RuntimeInner,
) -> PendingSnapshotPreview {
    let dest = context::current_llm_destination(guard.live());
    let (vision_supported, vision_reason) = ai::assess_vision_support(guard.live());
    let b64 = ai::encode_base64(&pending.png_bytes);
    let context_pack_title = guard.mounted_context.as_ref().map(|m| m.title.clone());
    PendingSnapshotPreview {
        snapshot_id: pending.snapshot_id.clone(),
        session_id: pending.session_id.clone(),
        captured_at: pending.captured_at,
        app_name: pending.app_name.clone(),
        window_title: pending.window_title.clone(),
        window_id: pending.window_id,
        width: pending.width,
        height: pending.height,
        preview_data_url: format!("data:image/png;base64,{b64}"),
        destination_key: dest.key.clone(),
        destination_label: dest.label,
        destination_changed: dest.key != pending.destination_key,
        vision_supported,
        vision_reason,
        context_pack_title,
        archive_mode: guard.live().snapshot_archive_mode.clone(),
    }
}

fn apply_archived_updates(
    session: &mut SessionRecord,
    updates: &HashMap<String, (Option<String>, Option<String>)>,
) {
    if updates.is_empty() {
        return;
    }
    for snap in &mut session.snapshots {
        if let Some((img_rel, arch_path)) = updates.get(&snap.snapshot_id) {
            snap.image_rel_path = img_rel.clone();
            snap.archived = true;
            snap.archived_path = arch_path.clone();
        }
    }
    for ans in &mut session.answers {
        if let Some(sid) = &ans.snapshot_id {
            if let Some((_, arch_path)) = updates.get(sid) {
                ans.snapshot_archived_path = arch_path.clone();
            }
        }
    }
}

async fn configure_overlay_on_main(
    app: &AppHandle,
    exclude_from_capture: bool,
) -> Option<ProtectionStatus> {
    let win = app.get_webview_window("overlay")?;
    let (tx, rx) = tokio::sync::oneshot::channel();
    let win_cb = win.clone();
    if app
        .run_on_main_thread(move || {
            let prot = platform::configure_overlay_window(&win_cb, exclude_from_capture);
            let _ = tx.send(prot);
        })
        .is_err()
    {
        return None;
    }
    rx.await.ok()
}

fn broadcast_snapshot(app: &AppHandle, state: &Arc<AppState>) {
    let app_clone = app.clone();
    let state_clone = state.clone();
    tauri::async_runtime::spawn(async move {
        let snap = build_snapshot(&app_clone, &state_clone).await;
        let _ = app_clone.emit("app-snapshot", snap);
        drafts::maybe_checkpoint(&app_clone, &state_clone).await;
    });
}

async fn build_snapshot(app: &AppHandle, state: &Arc<AppState>) -> AppSnapshot {
    let guard = state.inner.lock().await;
    let (session_id, segments, answers) = match &guard.current_session {
        Some(s) => (Some(s.session_id.clone()), s.segments.clone(), s.answers.clone()),
        None => (None, Vec::new(), Vec::new()),
    };
    let mounted_context =
        context::build_mounted_meta(guard.mounted_context.as_ref(), guard.live());
    let llm_destination = context::current_llm_destination(&guard.settings);
    let mut local = guard.settings.clone();
    local.model_mode = state::ModelMode::Local;
    AppSnapshot {
        local_speech: guard.live().model_mode != ModelMode::Cloud,
        speaker_mode: guard.current_session.as_ref().is_some_and(|s|s.live_speakers.enabled),
        speaker_helper_available: platform::speakers::available(),
        speaker_hints: guard.current_session.as_ref().map(|s|s.live_speakers.hints.clone()).unwrap_or_default(),
        speaker_overlaps: guard.current_session.as_ref().map(|s|s.live_speakers.overlaps.iter().cloned().collect()).unwrap_or_default(),
        speaker_names: guard.current_session.as_ref().map(|s|s.speaker_names.clone()).unwrap_or_default(),
        caption_epoch: guard.caption_epoch,
        question_scope: ai::QuestionScope::current(&guard),
        local_destination: context::current_llm_destination(&local),
        template: guard.template().cloned(),
        version: app.package_info().version.to_string(),
        settings: guard.settings.clone(),
        session_phase: guard.session_phase.clone(),
        session_id,
        recording_elapsed_ms: guard.recording_clock.elapsed_ms(),
        keeping_audio: guard.playback.is_some(),
        segments,
        answers,
        ai_status: guard.ai_status.clone(),
        active_request_id: guard.active_request_id.clone(),
        archive_status: guard.archive_status.clone(),
        archive_message: guard.archive_message.clone(),
        archive_outcome: guard.archive_outcome.clone(),
        click_through: guard.click_through,
        overlay_visible: guard.overlay_visible,
        overlay_mode: guard.overlay_mode.clone(),
        call_end_id: calls::inline_id(&guard),
        retry_end_id: guard.retry_end_id,
        protection: guard.protection.clone(),
        shortcuts: guard.shortcuts.clone(),
        mic_status: guard.mic_status.clone(),
        sys_status: guard.sys_status.clone(),
        default_archive_dir: audio::get_default_archive_dir(app),
        llm_destination,
        mounted_context,
        pending_snapshot_id: guard
            .pending_snapshot
            .as_ref()
            .map(|p| p.snapshot_id.clone()),
    }
}

fn register_shortcuts(app: &AppHandle, cfg: &ShortcutConfig) -> Vec<ShortcutRegistration> {
    let _ = app.global_shortcut().unregister_all();
    let entries = [
        ("toggle_overlay", cfg.toggle_overlay.trim()),
        ("resume_interaction", cfg.resume_interaction.trim()),
        ("toggle_session", cfg.toggle_session.trim()),
        ("snapshot_ask", cfg.snapshot_ask.trim()),
    ];
    let mut results = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for (id, accel) in entries {
        if accel.is_empty() {
            results.push(ShortcutRegistration {
                id: id.into(),
                accelerator: String::new(),
                registered: false,
                error: Some("Shortcut is empty.".into()),
            });
            continue;
        }
        let norm = accel.to_ascii_lowercase();
        if !seen.insert(norm) {
            results.push(ShortcutRegistration {
                id: id.into(),
                accelerator: accel.into(),
                registered: false,
                error: Some("Duplicate shortcut assigned to another action.".into()),
            });
            continue;
        }
        let id_owned = id.to_string();
        let res = app
            .global_shortcut()
            .on_shortcut(accel, move |app_handle, _shortcut, event| {
                if event.state() != ShortcutState::Pressed {
                    return;
                }
                let st = app_handle.state::<Arc<AppState>>().inner().clone();
                let ah = app_handle.clone();
                match id_owned.as_str() {
                    "toggle_overlay" => {
                        tauri::async_runtime::spawn(async move {
                            let _ = toggle_overlay_internal(&ah, &st).await;
                        });
                    }
                    "resume_interaction" => {
                        tauri::async_runtime::spawn(async move {
                            show_overlay_internal(&ah, &st).await;
                        });
                    }
                    "toggle_session" => {
                        tauri::async_runtime::spawn(async move {
                            let phase = st.inner.lock().await.session_phase.clone();
                            match phase {
                                SessionPhase::Active => {
                                    let _ = pause_session_internal(&ah, &st).await;
                                }
                                SessionPhase::Paused => {
                                    let _ = resume_session_internal(&ah, &st).await;
                                }
                                _ => {
                                    present_main(&ah);
                                    let _ = ah.emit_to("main", "choose-meeting", ());
                                }
                            }
                        });
                    }
                    "snapshot_ask" => {
                        tauri::async_runtime::spawn(async move {
                            if let Err(err) = capture_snapshot_internal(&ah, &st).await {
                                {
                                    let mut guard = st.inner.lock().await;
                                    guard.overlay_mode = "expanded".into();
                                }
                                show_overlay_internal(&ah, &st).await;
                                if let Some(ov) = ah.get_webview_window("overlay") {
                                    let _ = ov.set_focus();
                                }
                                let _ = ah.emit_to(
                                    "overlay",
                                    "snapshot-error",
                                    serde_json::json!({ "message": err }),
                                );
                                broadcast_snapshot(&ah, &st);
                            }
                        });
                    }
                    _ => {}
                }
            });

        match res {
            Ok(()) => results.push(ShortcutRegistration {
                id: id.into(),
                accelerator: accel.into(),
                registered: true,
                error: None,
            }),
            Err(err) => results.push(ShortcutRegistration {
                id: id.into(),
                accelerator: accel.into(),
                registered: false,
                error: Some(format!("Registration failed (may conflict with another app): {err}")),
            }),
        }
    }
    results
}

async fn show_overlay_internal(app: &AppHandle, state: &Arc<AppState>) {
    // Reopening from preferences, the tray or a shortcut must always restore input.
    let _ = set_click_through_internal(app, state, None).await;
    let _ = layout_overlay_internal(app, state, None).await;
    if let Some(win) = app.get_webview_window("overlay") {
        let exclude = state.inner.lock().await.settings.request_screen_share_exclusion;
        let prot = configure_overlay_on_main(app, exclude).await;
        let _ = win.show();
        let mut guard = state.inner.lock().await;
        if let Some(p) = prot {
            guard.protection = p;
        }
        guard.overlay_visible = true;
    }
    broadcast_snapshot(app, state);
}

async fn toggle_overlay_internal(app: &AppHandle, state: &Arc<AppState>) -> Result<(), String> {
    let win = app.get_webview_window("overlay").ok_or("Overlay window not available.")?;
    if win.is_visible().unwrap_or(false) {
        set_click_through_internal(app, state, None).await?;
        state.dictation.hide(&win).await.map_err(|e| e.to_string())?;
        state.inner.lock().await.overlay_visible = false;
        broadcast_snapshot(app, state);
    } else {
        show_overlay_internal(app, state).await;
    }
    Ok(())
}

async fn set_click_through_internal(
    app: &AppHandle,
    state: &Arc<AppState>,
    area: Option<[f64; 4]>,
) -> Result<bool, String> {
    let _lock = state.pointer_lock.lock().await;
    let enabled = area.is_some();
    {
        let guard = state.inner.lock().await;
        if !enabled && !guard.click_through {
            return Ok(false);
        }
        if enabled && !guard.overlay_visible {
            return Err("Open the overlay before enabling click-through.".into());
        }
        let has_shortcut = guard.shortcuts.iter().any(|s| s.id == "resume_interaction" && s.registered);
        if enabled && !guard.settings.show_menu_bar_icon && !has_shortcut {
            return Err("Enable a recovery shortcut or the menu bar icon first.".into());
        }
    }
    let win = app.get_webview_window("overlay").ok_or("Overlay window not available.")?;
    #[cfg(target_os = "macos")]
    {
        let handle = app.clone();
        let (tx, rx) = tokio::sync::oneshot::channel();
        app.run_on_main_thread(move || {
            let result = platform::pointer_mode(&win, area, move || resume_pointer(&handle));
            let _ = tx.send(result);
        }).map_err(|e| e.to_string())?;
        rx.await.map_err(|e| e.to_string())??;
    }
    #[cfg(not(target_os = "macos"))]
    win.set_ignore_cursor_events(enabled).map_err(|e| e.to_string())?;
    state.inner.lock().await.click_through = enabled;
    broadcast_snapshot(app, state);
    Ok(enabled)
}

fn resume_pointer(app: &AppHandle) {
    let Some(state) = app.try_state::<Arc<AppState>>() else { return };
    let state = state.inner().clone();
    let handle = app.clone();
    tauri::async_runtime::spawn(async move {
        // A click can arrive after AppKit installs the child and before Rust
        // records the enabled state. Always check it under the same lock.
        let _ = set_click_through_internal(&handle, &state, None).await;
    });
}

fn routing_changed(old: &Settings, next: &Settings) -> bool {
    old.model_mode != next.model_mode
        || old.stt_url.trim() != next.stt_url.trim()
        || old.cloud_stt_url.trim() != next.cloud_stt_url.trim()
        || old.cloud_stt_provider != next.cloud_stt_provider
        || old.local_llm_url.trim() != next.local_llm_url.trim()
        || old.local_llm_model != next.local_llm_model
        || old.cloud_provider != next.cloud_provider
        || old.cloud_custom_url.trim() != next.cloud_custom_url.trim()
        || old.cloud_disclosure_accepted != next.cloud_disclosure_accepted
        || old.cloud_model.trim() != next.cloud_model.trim()
        || old.remember_manual_mount != next.remember_manual_mount
        || old.system_audio_mode != next.system_audio_mode
        || old.mic_device != next.mic_device
        || old.loopback_device != next.loopback_device
}

fn cloud_destination_changed(old: &Settings, next: &Settings) -> bool {
    old.cloud_provider != next.cloud_provider
        || old.cloud_custom_url.trim().trim_end_matches('/')
            != next.cloud_custom_url.trim().trim_end_matches('/')
        || old.cloud_stt_provider != next.cloud_stt_provider
        || old.cloud_stt_url.trim().trim_end_matches('/')
            != next.cloud_stt_url.trim().trim_end_matches('/')
}

async fn start_session_internal(app: &AppHandle, state: &Arc<AppState>, request: Option<meeting::Start>) -> Result<(), String> {
    let session_id = {
        let _archive = state.archive_lock.lock().await;
        if state.dictation.active() || state.notes.mic_held() { return Err("busy".into()); }
        let mut guard = state.inner.lock().await;
        if matches!(guard.session_phase, SessionPhase::Active | SessionPhase::Starting) {
            return Err("busy".into());
        }
        if matches!(guard.session_phase, SessionPhase::Paused | SessionPhase::Stopping) {
            return Err("Resume or end the current session before starting a new one.".into());
        }
        if guard.active_request_id.is_some() { return Err("busy".into()); }
        let keep_audio = request.as_ref().is_some_and(|request| request.keep_audio);
        let series_link = request.as_ref().and_then(|r| r.series.as_ref()).map(|s| (s.id,s.title.clone()));
        let plan = match request {
            Some(input) => {
                let packs = if input.packs.is_empty() { Vec::new() } else {
                    context::meeting_packs(&context::context_packs_path(app)?, input.series.as_ref().map(|s| s.id), &input.recurring_ids)?
                };
                let plan = if series_link.is_some() {
                    input.with_series(&archive::sessions_dir(app)?, &guard.settings, packs)?
                } else { input.prepare(&guard.settings, &packs)? };
                if plan.template.cloud {
                    let (base, _, provider, _, _) = ai::active_llm_target(&plan.settings)?;
                    if !credentials::credential_status(provider.as_str(), &base).configured {
                        return Err("key".into());
                    }
                }
                Some(plan)
            }
            None => None,
        };
        let settings = plan.as_ref().map(|p| &p.settings).unwrap_or(&guard.settings);
        let mode = settings.model_mode.clone();
        if matches!(mode, state::ModelMode::Cloud | state::ModelMode::Hybrid)
            && !settings.cloud_disclosure_accepted
        {
            return Err("Review and accept the cloud data-flow notice before starting a Cloud or Hybrid session.".into());
        }
        if plan.is_none() && !matches!(mode, state::ModelMode::Cloud) && !settings.stt_url.trim().is_empty() {
            ai::validate_local_endpoint(&settings.stt_url)?;
        }
        let mut rec = SessionRecord::new(mode);
        guard.playback = if keep_audio {
            let template = &plan.as_ref().ok_or("recording")?.template;
            Some(playback::Recording::start(&archive::sessions_dir(app)?, &rec.session_id,
                template.microphone(), template.system()).map_err(|_| "recording")?)
        } else { None };
        guard.vocabulary = Default::default();
        if let Some(plan) = plan {
            guard.vocabulary = plan.vocabulary;
            rec.template = Some(plan.template);
            guard.mounted_context = plan.mounted;
            guard.meeting_settings = Some(plan.settings);
            guard.overlay_mode = "expanded".into();
        }
        let sid = rec.session_id.clone();
        guard.series_link = series_link;
        guard.session_phase = SessionPhase::Active;
        guard.current_session = Some(rec);
        guard.recording_clock = state::RecordingClock::default();
        guard.recording_clock.resume();
        guard.archive_status = ArchiveStatus::Unsaved;
        guard.retry_end_id = None;
        guard.archive_message = None;
        guard.archive_outcome = None;
        guard.pending_snapshot = None;
        guard.snapshot_blobs.clear();
        guard.stt_warned = false;
        guard.recent_turns.clear();
        guard.recent_auto.clear();
        guard.latest_auto_at = None;
        guard.clear_automatic();
        sid
    };
    audio::start_session_capture(app.clone(), state.clone(), session_id);
    show_overlay_internal(app, state).await;
    Ok(())
}

async fn pause_session_internal(app: &AppHandle, state: &Arc<AppState>) -> Result<(), String> {
    pause_readers(state).await;
    broadcast_snapshot(app, state);
    Ok(())
}

async fn pause_readers(state: &AppState) {
    let _transition = state.archive_lock.lock().await;
    let readers = {
        let mut guard = state.inner.lock().await;
        if guard.session_phase != SessionPhase::Active {
            return;
        }
        guard.clear_automatic();
        state.dictation.discard(None, None);
        audio::pause_capture(&mut guard);
        guard.recording_clock.pause();
        guard.captions = None;
        // A rapid resume can coalesce the paused and active snapshots.
        guard.caption_epoch = guard.caption_epoch.wrapping_add(1);
        guard.device_readers.take()
    };
    // Never wait under the state lock. A reader may still be in native startup
    // or need that lock to leave process_pcm. Do not wait for model responses.
    if let Some(readers) = readers { readers.closed().await; }
    state.inner.lock().await.session_phase = SessionPhase::Paused;
}

async fn resume_session_internal(app: &AppHandle, state: &Arc<AppState>) -> Result<(), String> {
    let _transition = state.archive_lock.lock().await;
    let session_id = {
        if state.dictation.active() || state.notes.mic_held() { return Err("busy".into()); }
        let mut guard = state.inner.lock().await;
        if guard.session_phase != SessionPhase::Paused {
            return Ok(());
        }
        let Some(sid) = guard.current_session.as_ref().map(|s| s.session_id.clone()) else {
            return Err("No paused session to resume.".into());
        };
        guard.session_phase = SessionPhase::Active;
        guard.recording_clock.resume();
        sid
    };
    audio::start_session_capture(app.clone(), state.clone(), session_id);
    broadcast_snapshot(app, state);
    Ok(())
}

async fn end_session_internal(
    app: &AppHandle,
    state: &Arc<AppState>,
    save: bool,
    expected_id: Option<&str>,
) -> Result<Option<ArchiveOutcome>, String> {
    let _archive_guard = state.archive_lock.lock().await;
    let (tasks, readers, ended_at, settings_clone, save) = {
        let mut guard = state.inner.lock().await;
        if !matches!(guard.session_phase, SessionPhase::Active | SessionPhase::Paused) {
            return Err("There is no open session to end.".into());
        }
        // An old confirmation must never affect a different meeting.
        if expected_id.is_some() && expected_id != guard.current_session.as_ref().map(|s| s.session_id.as_str()) {
            return Ok(None);
        }
        guard.recording_clock.pause();
        state.dictation.discard(None, None);
        guard.session_phase = SessionPhase::Stopping;
        guard.captions = None;
        let save = save && !guard.ephemeral();
        let tasks = audio::finish_capture(&mut guard, save);
        if let Some(cancel) = guard.active_cancel.take() {
            cancel.cancel();
        }
        guard.ai_status = AiRequestStatus::Idle;
        guard.active_request_id = None;
        guard.recent_auto.clear();
        guard.latest_auto_at = None;
        guard.clear_automatic();
        guard.pending_snapshot = None;
        (tasks, guard.device_readers.take(), Utc::now(), guard.live().clone(), save)
    };

    // The archive lock serializes saves. STT callbacks still need the state lock.
    if !tasks.is_empty() || readers.is_some() {
        broadcast_snapshot(app, state);
    }
    // Discard skips transcription but must still release every native reader.
    if let Some(readers) = readers { readers.closed().await; }
    let timed_out = !audio::finish_pending(tasks, audio::FINISH_LIMIT).await;
    let (session_opt, blobs_clone, series_link, recording, elapsed_ms) = {
        let mut guard = state.inner.lock().await;
        audio::stop_all_capture(&mut guard);
        let mut rec = guard.current_session.take();
        if let Some(r) = rec.as_mut() {
            r.ended_at = Some(ended_at);
            r.live_speakers.clear_runtime();
            if timed_out {
                r.transcription_issue = Some(state::TranscriptionIssue::Timeout);
            }
        }
        (rec, guard.snapshot_blobs.clone(), guard.series_link.take(),
            guard.playback.take(), guard.recording_clock.elapsed_ms())
    };

    let mut navigate_after_save = false;
    let outcome = if save {
        if let Some(ref session) = session_opt {
            let draft_session_id = session.session_id.clone();
            let (mut res, updates) =
                archive::persist_session(app, session, &settings_clone, &blobs_clone);
            if res.status != ArchiveStatus::Failed && let Some(capture) = recording.as_ref() {
                let saved = match archive::sessions_dir(app) {
                    Ok(dir) => playback::save(dir, capture.clone(), elapsed_ms).await,
                    Err(_) => false,
                };
                if !saved {
                    res.audio_failed = true;
                    res.status = ArchiveStatus::PartialFailure;
                }
            }
            if let Some((id,title)) = &series_link && res.status != ArchiveStatus::Failed {
                let linked = archive::sessions_dir(app).and_then(|dir| series::link_saved(&dir,*id,&session.session_id,title));
                res.series_link_failed = linked.is_err();
                res.series_id = linked.ok().map(|_|*id);
            }
            let mut guard = state.inner.lock().await;
            guard.archive_status = res.status.clone();
            guard.archive_message = Some(res.message.clone());
            guard.archive_outcome = Some(res.clone());
            if res.status == ArchiveStatus::Failed {
                guard.series_link = series_link;
                guard.playback = recording;
                // Preserve the session so transcript and answers are not lost on write errors.
                guard.current_session = session_opt.map(|mut record| {
                    record.ended_at = None;
                    record
                });
                guard.session_phase = SessionPhase::Paused;
                guard.retry_end_id = Some(guard.retry_end_id.unwrap_or_default().wrapping_add(1));
            } else {
                guard.mounted_context = None;
                guard.pending_snapshot = None;
                guard.snapshot_blobs.clear();
                guard.meeting_settings = None;
                guard.vocabulary = Default::default();
                guard.session_phase = SessionPhase::Ended;
                navigate_after_save = true;
                let _ = updates;
            }
            if res.status != ArchiveStatus::Failed {
                drop(guard);
                drafts::clear_for_session(app, state, &draft_session_id).await;
            }
            Some(res)
        } else {
            let mut guard = state.inner.lock().await;
            guard.mounted_context = None;
            guard.pending_snapshot = None;
            guard.snapshot_blobs.clear();
            guard.archive_outcome = None;
            guard.meeting_settings = None;
            guard.vocabulary = Default::default();
            guard.session_phase = SessionPhase::Idle;
            None
        }
    } else {
        let mut guard = state.inner.lock().await;
        guard.archive_status = ArchiveStatus::Unsaved;
        guard.archive_message = None;
        guard.archive_outcome = None;
        guard.mounted_context = None;
        guard.pending_snapshot = None;
        guard.snapshot_blobs.clear();
        guard.meeting_settings = None;
        guard.vocabulary = Default::default();
        guard.session_phase = SessionPhase::Idle;
        drop(guard);
        if let Some(ref session) = session_opt {
            drafts::clear_for_session(app, state, &session.session_id).await;
        }
        None
    };

    if navigate_after_save || !save {
        let _ = set_click_through_internal(app, state, None).await;
        if let Some(ov) = app.get_webview_window("overlay") {
            let _ = state.dictation.hide(&ov).await;
        }
        state.inner.lock().await.overlay_visible = false;
    }
    if navigate_after_save || !save {
        if let Some(main) = app.get_webview_window("main") {
            let _ = main.show();
            let _ = main.set_focus();
        }
    }

    broadcast_snapshot(app, state);
    Ok(outcome)
}

async fn capture_snapshot_internal(
    app: &AppHandle,
    state: &Arc<AppState>,
) -> Result<PendingSnapshotPreview, String> {
    let (pre_session_id, pre_dest_key) = {
        let guard = state.inner.lock().await;
        if guard.session_phase == SessionPhase::Stopping {
            return Err("Wait until the current session finishes stopping before capturing.".into());
        }
        let sid = guard.current_session.as_ref().map(|s| s.session_id.clone());
        let dest_key = context::current_llm_destination(guard.live()).key;
        (sid, dest_key)
    };

    let frame = tokio::task::spawn_blocking(platform::capture_frontmost_window)
        .await
        .map_err(|err| format!("Snapshot worker failed: {err}"))??;

    let pending = PendingSnapshot {
        snapshot_id: Uuid::new_v4().to_string(),
        session_id: pre_session_id.clone(),
        captured_at: Utc::now(),
        app_name: frame.app_name,
        window_title: frame.window_title,
        window_id: frame.window_id,
        width: frame.width,
        height: frame.height,
        png_bytes: frame.png_bytes,
        destination_key: pre_dest_key,
    };

    let snapshot_id = {
        let mut guard = state.inner.lock().await;
        if guard.session_phase == SessionPhase::Stopping {
            return Err("Session is stopping; captured frame was discarded.".into());
        }
        let current_sid = guard.current_session.as_ref().map(|s| s.session_id.as_str());
        if current_sid != pre_session_id.as_deref() {
            return Err("The session changed while capturing. Try again.".into());
        }
        let id = pending.snapshot_id.clone();
        guard.overlay_mode = "expanded".into();
        guard.clear_automatic();
        guard.pending_snapshot = Some(pending);
        id
    };

    show_overlay_internal(app, state).await;
    if let Some(ov) = app.get_webview_window("overlay") {
        let _ = ov.set_focus();
    }
    // Emit only the snapshot ID; the overlay fetches preview bytes through the gated command.
    let _ = app.emit_to(
        "overlay",
        "snapshot-preview-ready",
        serde_json::json!({ "snapshotId": snapshot_id }),
    );
    broadcast_snapshot(app, state);
    let guard = state.inner.lock().await;
    let preview = guard
        .pending_snapshot
        .as_ref()
        .map(|p| build_pending_snapshot_preview(p, &guard))
        .ok_or_else(|| "Pending snapshot was cleared before preview could be returned.".to_string())?;
    Ok(preview)
}

// ========================
// Tauri Commands
// ========================

#[tauri::command]
async fn get_snapshot(app: AppHandle, state: State<'_, Arc<AppState>>) -> Result<AppSnapshot, String> {
    Ok(build_snapshot(&app, state.inner()).await)
}

#[tauri::command]
async fn revoke_manual_approval(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, Arc<AppState>>,
) -> Result<AppSnapshot, String> {
    require_main_window(&window)?;
    {
        let mut guard = state.inner.lock().await;
        let mut next = guard.settings.clone();
        next.remember_manual_mount = false;
        next.manual_approval = None;
        archive::save_settings(&app, &next)?;
        // Template meetings and automatic answers have separate grants.
        if guard.meeting_settings.is_none() && guard.mounted_context.as_ref()
            .is_some_and(|m| !m.allow_auto_answer && m.cloud_consent_destination.is_some()) {
            guard.detach_context();
        }
        guard.settings = next;
    }
    let snap = build_snapshot(&app, state.inner()).await;
    let _ = app.emit("app-snapshot", snap.clone());
    Ok(snap)
}

#[tauri::command]
async fn set_screen_share_exclusion(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, Arc<AppState>>,
    exclude: bool,
) -> Result<AppSnapshot, String> {
    require_main_window(&window)?;
    {
        let mut guard = state.inner.lock().await;
        let mut next = guard.settings.clone();
        next.request_screen_share_exclusion = exclude;
        archive::save_settings(&app, &next)?;
        guard.settings = next;
        if let Some(meeting) = guard.meeting_settings.as_mut() {
            meeting.request_screen_share_exclusion = exclude;
        }
    }
    let protection = configure_overlay_on_main(&app, exclude).await;
    if let Some(protection) = protection {
        state.inner.lock().await.protection = protection;
    }
    let snap = build_snapshot(&app, state.inner()).await;
    let _ = app.emit("app-snapshot", snap.clone());
    Ok(snap)
}

#[tauri::command]
async fn save_settings(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, Arc<AppState>>,
    mut settings: Settings,
) -> Result<AppSnapshot, String> {
    require_main_window(&window)?;
    settings.overlay_opacity = settings.overlay_opacity.clamp(78, 100);
    // A confirmed external write must finish before disabling note storage.
    let _export = if !settings.save_answers {
        Some(review::notion::WRITER.lock().await)
    } else { None };
    let (shortcut_cfg, show_menu_bar_icon, exclude_from_capture) = {
        let mut guard = state.inner.lock().await;
        let session_open = matches!(
            guard.session_phase,
            SessionPhase::Starting | SessionPhase::Active | SessionPhase::Paused | SessionPhase::Stopping
        );
        if guard.meeting_settings.is_some() { return Err("End the template meeting before changing settings.".into()); }
        if session_open && routing_changed(&guard.settings, &settings) {
            return Err(
                "End the current session before changing model mode, endpoints, cloud consent, or audio devices."
                    .into(),
            );
        }
        if cloud_destination_changed(&guard.settings, &settings)
            && guard.settings.cloud_disclosure_accepted
            && settings.cloud_disclosure_accepted
        {
            settings.cloud_disclosure_accepted = false;
        }
        let old_dest = context::current_llm_destination(&guard.settings);
        let new_dest = context::current_llm_destination(&settings);
        let destination_changed = old_dest.key != new_dest.key;
        if destination_changed || !new_dest.is_cloud || !settings.cloud_disclosure_accepted {
            settings.remember_manual_mount = false;
        }
        // Only an explicit mount can create a grant, never a settings payload.
        settings.manual_approval = if settings.remember_manual_mount && guard.settings.remember_manual_mount {
            guard.settings.manual_approval.clone()
        } else { None };
        archive::save_settings(&app, &settings)?;
        if !settings.save_answers { app.state::<series::access::Grants>().clear(); }
        if destination_changed || (guard.settings.cloud_disclosure_accepted && !settings.cloud_disclosure_accepted) ||
            (guard.settings.remember_manual_mount && !settings.remember_manual_mount) {
            if let Some(mounted) = guard.mounted_context.as_mut() {
                mounted.cloud_consent_destination = None;
                if let Some(request) = mounted.in_flight.upgrade() { request.cancel(); }
            }
        }
        guard.clear_automatic();
        guard.settings = settings.clone();
        (
            settings.shortcuts.clone(),
            settings.show_menu_bar_icon,
            settings.request_screen_share_exclusion,
        )
    };
    let shortcuts = register_shortcuts(&app, &shortcut_cfg);
    let has_resume_sc = shortcuts
        .iter()
        .any(|s| s.id == "resume_interaction" && s.registered);
    if let Some(tray) = app.tray_by_id("main-tray") {
        let _ = tray.set_visible(show_menu_bar_icon);
    }
    let protection: Option<ProtectionStatus> =
        configure_overlay_on_main(&app, exclude_from_capture).await;
    let mut exited_click_through = false;

    {
        let mut guard = state.inner.lock().await;
        if guard.click_through && !guard.settings.show_menu_bar_icon && !has_resume_sc {
            exited_click_through = true;
        }
        guard.shortcuts = shortcuts;
        if let Some(p) = protection {
            guard.protection = p;
        }
    }
    if exited_click_through {
        set_click_through_internal(&app, state.inner(), None).await?;
    }
    let snap = build_snapshot(&app, state.inner()).await;
    let _ = app.emit("app-snapshot", snap.clone());
    Ok(snap)
}

#[tauri::command]
fn check_permissions() -> PermissionReport {
    platform::check_permissions()
}

#[tauri::command]
fn request_screen_permission(window: WebviewWindow) -> Result<PermissionReport, String> {
    require_main_window(&window)?;
    let _ = platform::request_screen_recording();
    Ok(platform::check_permissions())
}

#[tauri::command]
async fn request_mic_permission(window: WebviewWindow) -> Result<PermissionReport, String> {
    require_main_window(&window)?;
    let _ = platform::request_microphone().await;
    Ok(platform::check_permissions())
}

#[tauri::command]
fn open_system_settings(window: WebviewWindow, pane: String) -> Result<(), String> {
    require_main_window(&window)?;
    platform::open_system_settings(&pane)
}

#[tauri::command]
fn list_audio_devices() -> Vec<AudioDeviceInfo> {
    audio::list_input_devices()
}

#[tauri::command]
fn get_credential_status(
    window: WebviewWindow,
    provider: String,
    url: String,
) -> Result<CredentialStatus, String> {
    require_main_window(&window)?;
    Ok(credentials::credential_status(&provider, &url))
}

#[tauri::command]
fn save_api_key(
    window: WebviewWindow,
    provider: String,
    url: String,
    secret: String,
) -> Result<CredentialStatus, String> {
    require_main_window(&window)?;
    Ok(credentials::save_api_key(&provider, &url, &secret))
}

#[tauri::command]
fn delete_api_key(
    window: WebviewWindow,
    provider: String,
    url: String,
) -> Result<CredentialStatus, String> {
    require_main_window(&window)?;
    Ok(credentials::delete_api_key(&provider, &url))
}

#[tauri::command]
async fn test_connection(
    window: WebviewWindow,
    state: State<'_, Arc<AppState>>,
    service: String,
    url: String,
    provider: Option<CloudProvider>,
    is_cloud: bool,
) -> Result<ConnectionTestResult, String> {
    require_main_window(&window)?;
    Ok(ai::test_service_connection(state.inner(), &service, &url, provider, is_cloud).await)
}

#[tauri::command]
async fn show_overlay(app: AppHandle, state: State<'_, Arc<AppState>>) -> Result<(), String> {
    show_overlay_internal(&app, state.inner()).await;
    Ok(())
}

#[tauri::command]
async fn hide_overlay(app: AppHandle, state: State<'_, Arc<AppState>>) -> Result<(), String> {
    set_click_through_internal(&app, state.inner(), None).await?;
    if let Some(win) = app.get_webview_window("overlay") {
        state.dictation.hide(&win).await.map_err(|e| e.to_string())?;
    }
    state.inner.lock().await.overlay_visible = false;
    broadcast_snapshot(&app, state.inner());
    Ok(())
}

async fn layout_overlay_internal(
    app: &AppHandle,
    state: &Arc<AppState>,
    collapsed: Option<bool>,
) -> Result<(), String> {
    let _lock = state.pointer_lock.lock().await;
    let win = app.get_webview_window("overlay").ok_or("Overlay window not available.")?;
    let pill = match collapsed {
        Some(value) => value,
        None => state.inner.lock().await.overlay_mode == "pill",
    };
    let (tx, rx) = tokio::sync::oneshot::channel();
    app.run_on_main_thread(move || {
        let _ = tx.send(platform::layout_overlay(&win, pill));
    }).map_err(|e| e.to_string())?;
    rx.await.map_err(|e| e.to_string())??;
    if collapsed.is_some() {
        state.inner.lock().await.overlay_mode = if pill { "pill" } else { "expanded" }.into();
    }
    Ok(())
}

#[tauri::command]
async fn set_overlay_mode(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    mode: String,
) -> Result<(), String> {
    set_click_through_internal(&app, state.inner(), None).await?;
    layout_overlay_internal(&app, state.inner(), Some(mode == "pill")).await?;
    broadcast_snapshot(&app, state.inner());
    Ok(())
}

#[tauri::command]
async fn set_click_through(
    window: WebviewWindow,
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    enabled: bool,
    area: Option<[f64; 4]>,
) -> Result<bool, String> {
    require_overlay_window(&window)?;
    if enabled && area.is_none() {
        return Err("Missing recovery button.".into());
    }
    set_click_through_internal(&app, state.inner(), area.filter(|_| enabled)).await
}

#[tauri::command]
fn open_preferences(app: AppHandle) -> Result<(), String> {
    if let Some(win) = app.get_webview_window("main") {
        win.show().map_err(|e| e.to_string())?;
        win.set_focus().map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[tauri::command]
fn set_main_window_mode(window: WebviewWindow, onboarding: bool) -> Result<(), String> {
    require_main_window(&window)?;
    fit_main_window(&window, onboarding);
    Ok(())
}

#[tauri::command]
async fn start_session(app: AppHandle, window: WebviewWindow, state: State<'_, Arc<AppState>>, request: Option<meeting::Start>) -> Result<(), String> {
    require_main_window(&window)?;
    let _io = state.context_lock.lock().await;
    start_session_internal(&app, state.inner(), request).await
}

#[tauri::command]
fn choose_meeting(app: AppHandle) -> Result<(), String> {
    present_main(&app);
    app.emit_to("main", "choose-meeting", ()).map_err(|e| e.to_string())
}

#[tauri::command]
async fn pause_session(app: AppHandle, state: State<'_, Arc<AppState>>) -> Result<(), String> {
    pause_session_internal(&app, state.inner()).await
}

#[tauri::command]
async fn resume_session(app: AppHandle, state: State<'_, Arc<AppState>>) -> Result<(), String> {
    resume_session_internal(&app, state.inner()).await
}

#[tauri::command]
async fn end_session(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    save: bool,
    session_id: String,
) -> Result<Option<ArchiveOutcome>, String> {
    end_session_internal(&app, state.inner(), save, Some(&session_id)).await
}

#[tauri::command]
async fn live_cues(
    window: WebviewWindow,
    state: State<'_, Arc<AppState>>,
    scope: ai::QuestionScope,
    include_transcript: bool,
    tasks: bool,
) -> Result<Vec<ai::live_cues::Cue>, String> {
    require_overlay_window(&window)?;
    let guard = state.inner.lock().await;
    ai::live_cues::cues(&guard, &scope, include_transcript, tasks, chrono::Utc::now())
}

#[tauri::command]
async fn live_suggestions(
    window: WebviewWindow,
    state: State<'_, Arc<AppState>>,
    scope: ai::QuestionScope,
    include_transcript: bool,
    hidden: std::collections::HashSet<String>,
) -> Result<Vec<ai::live_cues::Suggestion>, String> {
    require_overlay_window(&window)?;
    let guard = state.inner.lock().await;
    ai::live_cues::suggestions(&guard, &scope, include_transcript, &hidden, chrono::Utc::now())
}

#[tauri::command]
async fn ask_question(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, Arc<AppState>>,
    question: String,
    include_transcript: bool,
    scope: ai::QuestionScope,
) -> Result<AnswerRecord, String> {
    require_overlay_window(&window)?;
    ai::ask_llm(app, state.inner().clone(), question, include_transcript, ai::QuestionOrigin::Manual(scope)).await
}

#[tauri::command]
async fn capture_snapshot(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, Arc<AppState>>,
) -> Result<PendingSnapshotPreview, String> {
    require_overlay_window(&window)?;
    capture_snapshot_internal(&app, state.inner()).await
}

#[tauri::command]
async fn get_pending_snapshot(
    window: WebviewWindow,
    state: State<'_, Arc<AppState>>,
) -> Result<Option<PendingSnapshotPreview>, String> {
    require_overlay_window(&window)?;
    let guard = state.inner.lock().await;
    Ok(guard
        .pending_snapshot
        .as_ref()
        .map(|p| build_pending_snapshot_preview(p, &guard)))
}

#[tauri::command]
async fn discard_pending_snapshot(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, Arc<AppState>>,
) -> Result<(), String> {
    require_overlay_window(&window)?;
    let had_pending = {
        let mut guard = state.inner.lock().await;
        guard.pending_snapshot.take().is_some()
    };
    if had_pending {
        broadcast_snapshot(&app, state.inner());
    }
    Ok(())
}

#[tauri::command]
async fn ask_snapshot_question(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, Arc<AppState>>,
    snapshot_id: String,
    expected_destination_key: String,
    question: String,
    include_transcript: bool,
) -> Result<AnswerRecord, String> {
    require_overlay_window(&window)?;
    ai::ask_llm(
        app,
        state.inner().clone(),
        question,
        include_transcript,
        ai::QuestionOrigin::Snapshot(ai::SnapshotRequest { snapshot_id, expected_destination_key }),
    )
    .await
}

#[tauri::command]
async fn set_auto_answer(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    enabled: bool,
) -> Result<(), String> {
    {
        let mut guard = state.inner.lock().await;
        if guard.meeting_settings.is_some() { return Err("The current template controls automatic answers.".into()); }
        let mut next = guard.settings.clone();
        next.auto_answer = enabled;
        archive::save_settings(&app, &next)?;
        guard.clear_automatic();
        guard.settings = next;
    }
    broadcast_snapshot(&app, state.inner());
    Ok(())
}

#[tauri::command]
async fn cancel_ai_request(state: State<'_, Arc<AppState>>) -> Result<(), String> {
    let mut guard = state.inner.lock().await;
    guard.clear_automatic();
    if let Some(flag) = &guard.active_cancel {
        flag.cancel();
    }
    Ok(())
}

#[tauri::command]
async fn toggle_pin_answer(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    answer_id: String,
) -> Result<bool, String> {
    let pinned = {
        let mut guard = state.inner.lock().await;
        let Some(session) = guard.current_session.as_mut() else {
            return Err("No active session.".into());
        };
        let Some(ans) = session.answers.iter_mut().find(|a| a.answer_id == answer_id) else {
            return Err("Answer not found.".into());
        };
        ans.pinned = !ans.pinned;
        ans.pinned
    };
    broadcast_snapshot(&app, state.inner());
    Ok(pinned)
}

#[tauri::command]
async fn save_current_session(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
) -> Result<ArchiveOutcome, String> {
    let _archive_guard = state.archive_lock.lock().await;
    // A paused save includes the tail of the previous utterance. Never wait
    // for a resumed reader or cancel work that can still finish for a retry.
    let pending = {
        let guard = state.inner.lock().await;
        if guard.ephemeral() {return Err("Saving is disabled for this meeting.".into());}
        if guard.session_phase == SessionPhase::Paused && guard.live().save_transcripts {
            audio::pending_speech(&guard)
        } else {
            Vec::new()
        }
    };
    let timed_out = !audio::finish_pending(pending, audio::FINISH_LIMIT).await;
    let (session, settings, blobs) = {
        let guard = state.inner.lock().await;
        let Some(mut s) = guard.current_session.clone() else {
            return Err("No active session to archive.".into());
        };
        if timed_out {
            s.transcription_issue = Some(state::TranscriptionIssue::Timeout);
        }
        (s, guard.live().clone(), guard.snapshot_blobs.clone())
    };
    let saved_session_id = session.session_id.clone();
    let (outcome, updates) = archive::persist_session(&app, &session, &settings, &blobs);
    {
        let mut guard = state.inner.lock().await;
        if outcome.status != ArchiveStatus::Failed {
            if let Some(current) = guard.current_session.as_mut() {
                if current.session_id == saved_session_id {
                    apply_archived_updates(current, &updates);
                }
            }
        }
        guard.archive_status = outcome.status.clone();
        guard.archive_message = Some(outcome.message.clone());
        guard.archive_outcome = Some(outcome.clone());
    }
    if outcome.status != ArchiveStatus::Failed {
        drafts::clear_for_session(&app, state.inner(), &saved_session_id).await;
    }
    broadcast_snapshot(&app, state.inner());
    Ok(outcome)
}

#[tauri::command]
async fn list_saved_sessions(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, Arc<AppState>>,
) -> Result<Vec<SessionSummary>, String> {
    require_main_window(&window)?;
    let _archive_guard = state.archive_lock.lock().await;
    tauri::async_runtime::spawn_blocking(move || archive::list_sessions(&app))
        .await.map_err(|err| err.to_string())?
}

#[tauri::command]
async fn read_saved_session(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, Arc<AppState>>,
    session_id: String,
    quote: Option<series::speech::Quote>,
) -> Result<review::SavedMeeting, String> {
    require_main_window(&window)?;
    let _archive_guard = state.archive_lock.lock().await;
    let from_search = quote.is_some();
    if from_search {
        series::speech::allowed(&state.inner.lock().await.settings)?;
    }
    let saved = tauri::async_runtime::spawn_blocking(move || {
        let dir = archive::sessions_dir(&app)?;
        let saved = review::open(&dir, &session_id)?;
        if let Some(quote) = quote {
            quote.verify(&dir, &session_id, &saved)?;
        }
        Ok::<_, String>(saved)
    }).await.map_err(|err| err.to_string())??;
    if from_search {
        series::speech::allowed(&state.inner.lock().await.settings)?;
    }
    Ok(saved)
}

#[tauri::command]
async fn delete_saved_session(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, Arc<AppState>>,
    session_id: String,
) -> Result<bool, String> {
    require_main_window(&window)?;
    let _edit = state.edit_materials().await;
    let _archive_guard = state.archive_lock.lock().await;
    if let Some((_, job)) = state.review_jobs.lock().await.active.get(&session_id) {
        job.cancel();
    }
    series::edition::invalidate(&app,&state,&format!("review:{session_id}")).await;
    tauri::async_runtime::spawn_blocking(move || archive::delete_session(&app, &session_id))
        .await.map_err(|err| err.to_string())?
}

#[tauri::command]
async fn list_context_packs(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, Arc<AppState>>,
) -> Result<Vec<ContextPack>, String> {
    require_main_window(&window)?;
    let _io = state.context_lock.lock().await;
    context::load_packs(&app)
}

#[tauri::command]
fn preview_context_pack(window: WebviewWindow, content: String) -> Result<ContextPreview, String> {
    require_main_window(&window)?;
    context::preview_content(&content)
}

#[tauri::command]
async fn save_context_pack(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, Arc<AppState>>,
    input: SaveContextPackInput,
) -> Result<context::SaveContextPackResult, String> {
    require_main_window(&window)?;
    let _edit = state.edit_materials().await;
    let _io = state.context_lock.lock().await;
    let mut guard = state.inner.lock().await;
    let result = context::save_pack(&app, input)?;
    let changed_mounted = guard.context_source_changed(&result.pack.id, Some(&result.pack));
    drop(guard);
    if changed_mounted {
        broadcast_snapshot(&app, state.inner());
    }
    Ok(result)
}

#[tauri::command]
async fn delete_context_pack(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, Arc<AppState>>,
    id: String,
) -> Result<Vec<ContextPack>, String> {
    require_main_window(&window)?;
    let _edit = state.edit_materials().await;
    let _io = state.context_lock.lock().await;
    let mut guard = state.inner.lock().await;
    let packs = context::delete_pack(&app, &id)?;
    let unmounted = guard.context_source_changed(&id, None);
    drop(guard);
    if unmounted {
        broadcast_snapshot(&app, state.inner());
    }
    Ok(packs)
}

#[tauri::command]
async fn mount_context_pack(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, Arc<AppState>>,
    pack_id: String,
    expected_updated_at: String,
    allow_auto_answer: bool,
    confirm_cloud_destination_key: Option<String>,
    reuse_manual_destination_key: Option<String>,
) -> Result<MountedContextMeta, String> {
    require_main_window(&window)?;
    let _io = state.context_lock.lock().await;
    let pack = context::load_packs(&app)?
        .into_iter()
        .find(|p| p.id == pack_id)
        .ok_or_else(|| "Context pack not found.".to_string())?;
    if pack.updated_at != expected_updated_at {
        return Err(
            "Context pack changed since you opened it. Review the latest version before mounting."
                .into(),
        );
    }
    if pack.over_budget || context::estimate_tokens(&pack.content) > context::CONTEXT_TOKEN_BUDGET {
        return Err(
            "Context pack exceeds the 4,000-token budget. Trim it manually before mounting.".into(),
        );
    }
    let meta = {
        let mut guard = state.inner.lock().await;
        if guard.meeting_settings.is_some() {return Err("Choose materials before starting a template meeting.".into());}
        if guard.session_phase == SessionPhase::Stopping {
            return Err("Wait until the current session finishes stopping before mounting.".into());
        }
        let dest = context::current_llm_destination(guard.live());
        if dest.is_cloud {
            ai::active_llm_target(&guard.settings)?;
            let confirmed = confirm_cloud_destination_key.as_deref() == Some(dest.key.as_str());
            let remembered = reuse_manual_destination_key.as_deref() == Some(dest.key.as_str())
                && guard.settings.reuse_manual_mount(&pack, &dest, allow_auto_answer);
            if !confirmed && !remembered {
                return Err(
                    "Confirm sending this reviewed context pack to the exact current cloud endpoint and model before mounting."
                        .into(),
                );
            }
            if confirmed && !allow_auto_answer && guard.settings.remember_manual_mount {
                let mut next = guard.settings.clone();
                next.manual_approval = Some(state::ManualApproval {
                    pack_id: pack.id.clone(), updated_at: pack.updated_at.clone(),
                    destination_key: dest.key.clone(),
                });
                archive::save_settings(&app, &next)?;
                guard.settings = next;
            }
        }
        let mounted = MountedContext {
            parts: Vec::new(),
            source_ids: Vec::new(),
            in_flight: Default::default(),
            pack_id: pack.id,
            pack_updated_at: pack.updated_at,
            title: pack.title,
            source_label: pack.source_label,
            content: pack.content,
            estimated_tokens: pack.estimated_tokens,
            redacted_count: pack.redacted_count,
            allow_auto_answer,
            cloud_consent_destination: if dest.is_cloud { Some(dest.key) } else { None },
        };
        let meta = context::build_mounted_meta(Some(&mounted), &guard.settings)
            .expect("mounted context metadata missing");
        guard.detach_context();
        guard.mounted_context = Some(mounted);
        meta
    };
    broadcast_snapshot(&app, state.inner());
    Ok(meta)
}

#[tauri::command]
async fn detach_context_pack(app: AppHandle, state: State<'_, Arc<AppState>>) -> Result<(), String> {
    let had_mounted = {
        let mut guard = state.inner.lock().await;
        guard.detach_context().is_some()
    };
    if had_mounted {
        broadcast_snapshot(&app, state.inner());
    }
    Ok(())
}

fn has_open_meeting(phase: &SessionPhase) -> bool {
    !matches!(phase, SessionPhase::Idle | SessionPhase::Ended)
}

fn present_main(app: &AppHandle) {
    if let Some(main) = app.get_webview_window("main") {
        let _ = main.unminimize();
        let _ = main.show();
        let _ = main.set_focus();
    }
}

async fn recover_open_meeting(app: AppHandle, state: Arc<AppState>, quitting: bool) {
    let sid = {
        let mut inner = state.inner.lock().await;
        if !has_open_meeting(&inner.session_phase) {
            drop(inner);
            let _ = set_click_through_internal(&app, &state, None).await;
            present_main(&app);
            return;
        }
        inner.overlay_mode = "expanded".into();
        inner.current_session.as_ref().map(|s| s.session_id.clone())
    };
    let Some(win) = app.get_webview_window("overlay") else {
        present_main(&app);
        return;
    };
    let _ = win.unminimize();
    show_overlay_internal(&app, &state).await;
    // A save may finish while the window is being restored.
    let inner = state.inner.lock().await;
    let same = has_open_meeting(&inner.session_phase)
        && inner.current_session.as_ref().map(|s| &s.session_id) == sid.as_ref();
    let can_end = matches!(inner.session_phase, SessionPhase::Active | SessionPhase::Paused);
    let ended = matches!(inner.session_phase, SessionPhase::Idle | SessionPhase::Ended);
    drop(inner);
    if ended {
        let _ = state.dictation.hide(&win).await;
        state.inner.lock().await.overlay_visible = false;
        present_main(&app);
    } else if same {
        let _ = win.set_focus();
        if quitting && can_end {
            if let Some(id) = sid {
                let _ = app.emit_to("overlay", "meeting-quit-requested", id);
            }
        }
    }
}

fn guard_meeting_exit(app: &AppHandle) -> bool {
    let Some(state) = app.try_state::<Arc<AppState>>() else { return false };
    // Never block the macOS event loop waiting for a worker that needs it.
    if state.inner.try_lock().is_ok_and(|inner| !has_open_meeting(&inner.session_phase)) {
        return false;
    }
    tauri::async_runtime::spawn(recover_open_meeting(app.clone(), state.inner().clone(), true));
    true
}

fn handle_app_event(app: &AppHandle, event: tauri::RunEvent) {
    match event {
        tauri::RunEvent::ExitRequested { api, .. } if guard_meeting_exit(app) => {
            api.prevent_exit();
        }
        #[cfg(target_os = "macos")]
        tauri::RunEvent::Reopen { .. } => {
            let Some(state) = app.try_state::<Arc<AppState>>() else { return };
            tauri::async_runtime::spawn(recover_open_meeting(app.clone(), state.inner().clone(), false));
        }
        _ => {}
    }
}

const SETTINGS_WINDOW_SIZE: (f64, f64) = (880.0, 590.0);
const ONBOARDING_WINDOW_SIZE: (f64, f64) = (740.0, 540.0);
const MIN_MAIN_WINDOW_SIZE: (f64, f64) = (700.0, 500.0);

/// Preferred main-window size clamped to the desktop work area without panicking.
fn fitted_main_size(work_width: f64, work_height: f64, onboarding: bool) -> (f64, f64) {
    let (preferred_w, preferred_h) = if onboarding { ONBOARDING_WINDOW_SIZE } else { SETTINGS_WINDOW_SIZE };
    let width = if work_width.is_finite() { work_width.max(1.0) } else { 1.0 };
    let height = if work_height.is_finite() { work_height.max(1.0) } else { 1.0 };
    let max_w = if width > 40.0 { width - 40.0 } else { width };
    let max_h = if height > 40.0 { height - 40.0 } else { height };
    let target_w = preferred_w.min(max_w).max(1.0);
    let target_h = preferred_h.min(max_h).max(1.0);
    (target_w, target_h)
}

fn fit_main_window(window: &tauri::WebviewWindow, onboarding: bool) {
    let monitor = window
        .current_monitor()
        .ok()
        .flatten()
        .or_else(|| window.primary_monitor().ok().flatten());
    let Some(monitor) = monitor else { return };
    let scale = monitor.scale_factor();
    if !scale.is_finite() || scale <= 0.0 { return; }
    let area = monitor.work_area().size;
    let (target_w, target_h) = fitted_main_size(area.width as f64 / scale, area.height as f64 / scale, onboarding);
    // Configured minimums must not force the window past a smaller desktop.
    let _ = window.set_min_size(Some(tauri::Size::Logical(tauri::LogicalSize::new(
        MIN_MAIN_WINDOW_SIZE.0.min(target_w),
        MIN_MAIN_WINDOW_SIZE.1.min(target_h),
    ))));
    let _ = window.set_size(tauri::Size::Logical(tauri::LogicalSize::new(target_w, target_h)));
    let _ = window.center();
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    if let Some(arg) = std::env::args_os().nth(1) {
        match arg.to_str() {
            Some("--mcp") => return series::access::stdio(),
            Some(mode @ ("--brief" | "--brief-api")) => return series::access::tools::run(mode),
            _ => {}
        }
    }
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .setup(|app| {
            let handle = app.handle().clone();
            let settings = archive::load_settings(&handle);
            if let Some(main) = app.get_webview_window("main") {
                fit_main_window(&main, !settings.onboarding_completed);
            }
            // Retry a failed cleanup on next series access without blocking startup.
            if series::recover_materials(&handle).is_err() {
                eprintln!("Series material cleanup pending");
            }
            let state = Arc::new(AppState::new(settings.clone()));
            let shortcuts = register_shortcuts(&handle, &settings.shortcuts);
            let prot = app.get_webview_window("overlay").map(|overlay| {
                platform::configure_overlay_window(
                    &overlay,
                    settings.request_screen_share_exclusion,
                )
            });
            {
                let st = state.clone();
                tauri::async_runtime::block_on(async move {
                    let mut guard = st.inner.lock().await;
                    if let Some(p) = prot {
                        guard.protection = p;
                    }
                    guard.shortcuts = shortcuts;
                });
            }

            app.manage(state.clone());
            app.manage(context::linked::Pending::default());
            app.manage(series::access::Grants::default());
            #[cfg(target_os = "macos")]
            calls::watch(handle.clone(), state.clone());
            #[cfg(target_os = "macos")]
            platform::install_quit_guard(handle.clone())?;

            // Always provide a menu bar tray recovery surface.
            let show_ov = MenuItem::with_id(&handle, "show_overlay", "Show Overlay", true, None::<&str>)?;
            let resume_ix =
                MenuItem::with_id(&handle, "resume_interaction", "Resume Interaction (Exit Click-through)", true, None::<&str>)?;
            let prefs = MenuItem::with_id(&handle, "open_prefs", "Preferences…", true, None::<&str>)?;
            let sep = PredefinedMenuItem::separator(&handle)?;
            let stop_sess = MenuItem::with_id(&handle, "stop_session", "End & Save Session", true, None::<&str>)?;
            let quit = MenuItem::with_id(&handle, "quit", "Quit OpenGlance", true, None::<&str>)?;
            let menu = Menu::with_items(&handle, &[&show_ov, &resume_ix, &prefs, &sep, &stop_sess, &quit])?;

            let tray_icon = tauri::image::Image::from_bytes(include_bytes!("../icons/tray.png"))?;
            TrayIconBuilder::with_id("main-tray")
                .icon_templated(tray_icon)
                .menu(&menu)
                .tooltip("OpenGlance")
                .on_menu_event(|app_handle, event| {
                    let st = app_handle.state::<Arc<AppState>>().inner().clone();
                    let ah = app_handle.clone();
                    match event.id.as_ref() {
                        "show_overlay" | "resume_interaction" => {
                            tauri::async_runtime::spawn(async move {
                                show_overlay_internal(&ah, &st).await;
                            });
                        }
                        "open_prefs" => {
                            if let Some(win) = ah.get_webview_window("main") {
                                let _ = win.show();
                                let _ = win.set_focus();
                            }
                        }
                        "stop_session" => {
                            tauri::async_runtime::spawn(async move {
                                let _ = end_session_internal(&ah, &st, true, None).await;
                            });
                        }
                        "quit" => {
                            ah.exit(0);
                        }
                        _ => {}
                    }
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        let ah = tray.app_handle().clone();
                        let st = ah.state::<Arc<AppState>>().inner().clone();
                        tauri::async_runtime::spawn(async move {
                            let _ = toggle_overlay_internal(&ah, &st).await;
                        });
                    }
                })
                .build(app)?;
            if let Some(tray) = app.tray_by_id("main-tray") {
                let _ = tray.set_visible(settings.show_menu_bar_icon);
            }

            Ok(())
        })
        .on_window_event(|window, event| {
            if window.label() == "overlay"
                && matches!(event, tauri::WindowEvent::Resized(_) | tauri::WindowEvent::ScaleFactorChanged { .. })
            {
                // Layout breakpoints can move the toolbar button. Never leave a stale hit target.
                resume_pointer(window.app_handle());
            }
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                if matches!(window.label(), "main" | "overlay") {
                    // Keep the webviews and their unsaved drafts available on Dock reopen.
                    api.prevent_close();
                    if window.label() == "overlay" {
                        resume_pointer(window.app_handle());
                    }
                    let app = window.app_handle().clone();
                    let label = window.label().to_owned();
                    tauri::async_runtime::spawn(async move {
                        let state = app.state::<Arc<AppState>>();
                        if let Some(win) = app.get_webview_window(&label) {
                            if state.dictation.hide(&win).await.is_ok() && label == "overlay" {
                                state.inner.lock().await.overlay_visible = false;
                                broadcast_snapshot(&app, state.inner());
                            }
                        }
                    });
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            get_snapshot,
            save_settings,
            set_screen_share_exclusion,
            revoke_manual_approval,
            check_permissions,
            request_screen_permission,
            request_mic_permission,
            dictation::reserve_dictation,
            dictation::start_dictation,
            dictation::stop_dictation,
            dictation::claim_dictation,
            dictation::cancel_dictation,
            open_system_settings,
            list_audio_devices,
            get_credential_status,
            save_api_key,
            delete_api_key,
            test_connection,
            show_overlay,
            hide_overlay,
            set_overlay_mode,
            set_click_through,
            open_preferences,
            set_main_window_mode,
            start_session,
            choose_meeting,
            calls::answer_call_reminder,
            platform::calendar::calendar_events,
            pause_session,
            resume_session,
            end_session,
            captions::set_live_captions,
            speakers::live_speaker,
            speakers::edit_speaker,
            ask_question,
            live_cues,
            live_suggestions,
            capture_snapshot,
            get_pending_snapshot,
            discard_pending_snapshot,
            ask_snapshot_question,
            set_auto_answer,
            cancel_ai_request,
            toggle_pin_answer,
            save_current_session,
            list_saved_sessions,
            read_saved_session,
            drafts::list_drafts,
            drafts::preview_draft,
            drafts::recover_draft,
            drafts::discard_draft,
            imports::choose_audio,
            imports::transcribe_audio,
            imports::discard_audio,
            imports::preview_turn,
            imports::save_audio_transcript,
            review::update_review,
            review::notion::notion_export,
            review::cancel_review,
            series::meeting_series,
            series::access::agent_access,
            series::actions::series_actions,
            series::series_evidence,
            series::vocabulary::series_vocabulary,
            series::contacts::series_contacts,
            series::speech::search_series_speech,
            series::series_materials,
            context::linked::preview_note,
            context::linked::notion::preview_page,
            context::linked::update_note,
            series::brief::draft_series_brief,
            series::brief::ask::ask_series,
            series::brief::materials::ask_materials,
            series::edition::approve_series_brief,
            delete_saved_session,
            annotations::annotate_meeting,
            annotations::meeting_annotations,
            review::export::export_minutes,
            review::subtitles::export_subtitles,
            chapters::meeting_chapters,
            playback::meeting_audio_info,
            playback::meeting_audio_clip,
            playback::delete_meeting_audio,
            notes::voice_note_destination,
            notes::voice_note_status,
            notes::voice_note_start,
            notes::voice_note_pause,
            notes::voice_note_resume,
            notes::voice_note_stop,
            notes::voice_note_retry,
            notes::voice_note_discard,
            notes::voice_note_save,
            notes::voice_note_search,
            notes::voice_note_read,
            notes::voice_note_update,
            notes::voice_note_clip,
            notes::voice_note_remove_audio,
            notes::voice_note_delete,
            notes::voice_note_attach,
            list_context_packs,
            preview_context_pack,
            save_context_pack,
            delete_context_pack,
            mount_context_pack,
            live_materials::meeting_materials,
            detach_context_pack,
        ])
        .build(tauri::generate_context!())
        .expect("error while building OpenGlance")
        .run(handle_app_event);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn pause_waits_for_native_startup_to_release_its_device() {
        use std::sync::atomic::{AtomicBool, Ordering};
        let state = AppState::new(Settings::default());
        let token = Arc::new(AtomicBool::new(false));
        let (devices, starting) = tokio::sync::watch::channel(());
        {
            let mut inner = state.inner.lock().await;
            inner.session_phase = SessionPhase::Active;
            inner.device_readers = Some(devices);
            inner.mic_stop_flags.insert("system_audio".into(), token.clone());
        }
        let pause = pause_readers(&state);
        tokio::pin!(pause);
        tokio::select! {
            biased;
            _ = &mut pause => panic!("pause acknowledged before the device exited"),
            _ = tokio::task::yield_now() => {}
        }
        assert!(token.load(Ordering::Acquire));
        assert!(state.archive_lock.try_lock().is_err());
        assert_eq!(state.inner.lock().await.session_phase, SessionPhase::Active);
        drop(starting);
        pause.await;
        assert_eq!(state.inner.lock().await.session_phase, SessionPhase::Paused);
    }

    #[test]
    fn only_idle_and_ended_meetings_can_quit_without_intervention() {
        for phase in [SessionPhase::Active, SessionPhase::Paused, SessionPhase::Starting, SessionPhase::Stopping] {
            assert!(has_open_meeting(&phase));
        }
        assert!(!has_open_meeting(&SessionPhase::Idle));
        assert!(!has_open_meeting(&SessionPhase::Ended));
    }

    #[test]
    fn main_window_uses_the_desktop_without_passing_its_minimum() {
        assert_eq!(fitted_main_size(1440.0, 900.0, false), (880.0, 590.0));
        assert_eq!(fitted_main_size(1440.0, 900.0, true), (740.0, 540.0));
        assert_eq!(fitted_main_size(800.0, 600.0, false), (760.0, 560.0));
        assert_eq!(fitted_main_size(800.0, 600.0, true), (740.0, 540.0));
        assert_eq!(fitted_main_size(700.0, 500.0, true), (660.0, 460.0));
        assert_eq!(fitted_main_size(f64::NAN, 900.0, false).0, 1.0);
    }

    #[test]
    fn local_caption_destination_stays_fixed_during_a_meeting() {
        let old = Settings { local_llm_model: "first".into(), ..Settings::default() };
        let mut new = old.clone();
        new.local_llm_model = "second".into();
        assert!(routing_changed(&old, &new));
        new.local_llm_model.clear();
        assert!(routing_changed(&old, &new));
    }

    #[test]
    fn detects_cloud_destination_changes() {
        let base = Settings::default();
        let mut trailing_slash = base.clone();
        trailing_slash.cloud_stt_url = "https://api.openai.com/v1/".into();
        assert!(!cloud_destination_changed(&base, &trailing_slash));

        let mut changed_provider = base.clone();
        changed_provider.cloud_provider = CloudProvider::Anthropic;
        assert!(cloud_destination_changed(&base, &changed_provider));

        let mut changed_url = base.clone();
        changed_url.cloud_custom_url = "https://example.com/v1".into();
        assert!(cloud_destination_changed(&base, &changed_url));
    }

    #[test]
    fn defaults_to_light_appearance() {
        assert_eq!(
            Settings::default().appearance,
            crate::state::Appearance::Light
        );
    }
}
