//! Opt-in call reminders. Only allowlisted device activity bits enter the detector.
use crate::state::{AppState, RuntimeInner, SessionPhase};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use tauri::{AppHandle, State, WebviewWindow};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default, rename_all = "camelCase")]
pub struct Preferences {
    pub enabled: bool,
    pub zoom: bool,
    pub teams: bool,
    pub facetime: bool,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            enabled: false,
            zoom: true,
            teams: true,
            facetime: false,
        }
    }
}

impl Preferences {
    fn mask(&self) -> u32 {
        if !self.enabled {
            return 0;
        }
        self.zoom as u32 | (self.teams as u32) << 1 | (self.facetime as u32) << 2
    }
}

#[derive(Default)]
pub struct Detector {
    allowed: u32,
    previous_mic: u32,
    tracked: u32,
    quiet: u8,
    ignored_end: Option<String>,
    session: Option<String>,
    sequence: u32,
    prompt: Option<Prompt>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Prompt {
    id: u32,
    // None means a request to prepare, never a request to start recording.
    session: Option<String>,
    app: u32,
}

const QUIET_POLLS: u8 = 13;

impl Detector {
    fn offer(&mut self, session: Option<&str>, app: u32) {
        self.sequence = self.sequence.wrapping_add(1);
        self.prompt = Some(Prompt {
            id: self.sequence,
            session: session.map(str::to_owned),
            app,
        });
    }

    fn reset(&mut self, allowed: u32) {
        *self = Self {
            sequence: self.sequence,
            ignored_end: self.ignored_end.take(),
            allowed,
            ..Self::default()
        };
    }

    fn dismiss(&mut self) {
        if let Some(prompt) = self.prompt.take() {
            self.ignored_end = prompt.session;
        }
    }

    fn observe(&mut self, allowed: u32, session: Option<&str>, sample: Option<(u32, u32)>) {
        if allowed != self.allowed {
            self.reset(allowed);
        }
        if allowed == 0 {
            return;
        }
        if self.session.as_deref() != session {
            self.prompt = None;
            self.session = session.map(str::to_owned);
            self.quiet = 0;
            // Suppress a second start prompt after manually ending a recording.
            // A new recording must independently observe the microphone.
            if session.is_some() {
                self.tracked = 0;
                if self.ignored_end.as_deref() != session {
                    self.ignored_end = None;
                }
            }
        }
        let Some((mic, playback)) = sample else {
            self.previous_mic = 0;
            self.quiet = 0;
            if session.is_some() {
                self.prompt = None;
            }
            return;
        };
        let stable = self.previous_mic & mic & allowed;
        self.previous_mic = mic & allowed;
        if stable != 0 {
            if self.tracked == 0 {
                self.prompt = None;
                if session.is_none() {
                    self.offer(None, stable & stable.wrapping_neg());
                }
            }
            self.tracked |= stable;
        }
        if self.tracked == 0 {
            return;
        }
        if (mic | playback) & self.tracked != 0 {
            self.quiet = 0;
            if session.is_some() {
                self.prompt = None;
            }
            return;
        }
        if session.is_some() && (self.ignored_end.as_deref() == session || self.prompt.is_some()) {
            return;
        }
        self.quiet += 1;
        if self.quiet >= QUIET_POLLS {
            self.prompt = None;
            self.quiet = 0;
            if session.is_some() {
                self.offer(session, 0);
            } else {
                self.tracked = 0;
            }
        }
    }
}

fn scope(inner: &RuntimeInner) -> (u32, Option<String>) {
    let mask = inner.settings.call_reminders.mask();
    if !inner.settings.onboarding_completed || mask == 0 {
        return (0, None);
    }
    match inner.session_phase {
        SessionPhase::Idle | SessionPhase::Ended | SessionPhase::Stopping => (mask, None),
        SessionPhase::Active | SessionPhase::Paused
            if !inner.template().is_some_and(|t| t.manual) =>
        {
            inner
                .current_session
                .as_ref()
                .map_or((0, None), |s| (mask, Some(s.session_id.clone())))
        }
        _ => (0, None),
    }
}

fn current(inner: &RuntimeInner) -> Option<&Prompt> {
    let prompt = inner.calls.prompt.as_ref()?;
    if inner.session_phase == SessionPhase::Stopping {
        return None;
    }
    let (allowed, sid) = scope(inner);
    (allowed != 0 && allowed == inner.calls.allowed && prompt.session == sid).then_some(prompt)
}

pub fn inline_id(inner: &RuntimeInner) -> Option<u32> {
    let prompt = current(inner)?;
    (prompt.session.is_some()
        && inner.overlay_visible
        && inner.overlay_mode == "expanded"
        && !inner.click_through)
        .then_some(prompt.id)
}

#[tauri::command]
pub async fn answer_call_reminder(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, Arc<AppState>>,
    id: u32,
    accept: bool,
) -> Result<(), String> {
    crate::require_overlay_window(&window)?;
    respond(&app, state.inner(), id, accept).await
}

async fn respond(
    app: &AppHandle,
    state: &Arc<AppState>,
    id: u32,
    accept: bool,
) -> Result<(), String> {
    // Recheck at confirmation. A muted listener may have resumed playback
    // between the last poll and a click, without any microphone activity.
    #[cfg(target_os = "macos")]
    if accept {
        let mask = {
            let inner = state.inner.lock().await;
            let Some(prompt) = current(&inner).filter(|p| p.id == id) else {
                return Ok(());
            };
            if prompt.session.is_some() {
                inner.calls.tracked
            } else {
                0
            }
        };
        if mask != 0 {
            let sample = tokio::task::spawn_blocking(move || crate::platform::call_activity(mask))
                .await
                .ok()
                .flatten();
            let mut inner = state.inner.lock().await;
            if current(&inner).is_some_and(|p| p.id == id && p.session.is_some())
                && sample != Some((0, 0))
            {
                inner.calls.prompt = None;
                inner.calls.quiet = 0;
                drop(inner);
                crate::broadcast_snapshot(app, state);
                return Ok(());
            }
        }
    }
    let (prompt, ephemeral) = {
        let mut inner = state.inner.lock().await;
        let Some(prompt) = current(&inner).filter(|p| p.id == id).cloned() else {
            return Ok(());
        };
        inner.calls.dismiss();
        (prompt, inner.ephemeral())
    };
    crate::broadcast_snapshot(app, state);
    if !accept {
        return Ok(());
    }
    let Some(session) = prompt.session else {
        return crate::choose_meeting(app.clone());
    };
    if !ephemeral {
        let outcome = crate::end_session_internal(app, state, true, Some(&session), None).await?;
        if !outcome.is_some_and(|o| o.status == crate::state::ArchiveStatus::Failed) {
            return Ok(());
        }
    }
    // Live-only meetings use the existing explicit discard confirmation. A failed
    // save stays paused and offers retry on the same recording.
    let mut inner = state.inner.lock().await;
    if inner
        .current_session
        .as_ref()
        .is_some_and(|s| s.session_id == session)
    {
        inner.overlay_mode = "expanded".into();
        drop(inner);
        crate::show_overlay_internal(app, state).await;
    }
    Ok(())
}

#[cfg(target_os = "macos")]
pub fn watch(app: AppHandle, state: Arc<AppState>) {
    use crate::platform;
    use crate::state::{Appearance, Language};
    tauri::async_runtime::spawn(async move {
        let mut displayed = None;
        let mut inline = None;
        loop {
            tokio::time::sleep(std::time::Duration::from_secs(2)).await;
            let (mask, session) = scope(&*state.inner.lock().await);
            let sample = if mask == 0 {
                None
            } else {
                tokio::task::spawn_blocking(move || platform::call_activity(mask))
                    .await
                    .ok()
                    .flatten()
            };
            let mut inner = state.inner.lock().await;
            let (allowed, sid) = scope(&inner);
            if mask != allowed || sid != session {
                continue;
            }
            inner.calls.observe(mask, session.as_deref(), sample);
            let next = inline_id(&inner);
            let panel = current(&inner).filter(|_| next.is_none()).map(|p| {
                (
                    p.clone(),
                    inner.settings.language == Language::Zh,
                    match inner.settings.appearance {
                        Appearance::Dark => 2,
                        Appearance::Light => 1,
                        _ => 0,
                    },
                    inner.ephemeral(),
                    inner.session_phase == SessionPhase::Paused,
                )
            });
            drop(inner);
            if inline != next {
                inline = next;
                crate::broadcast_snapshot(&app, &state);
            }
            if displayed == panel {
                continue;
            }
            displayed = panel.clone();
            let handle = app.clone();
            let state = state.clone();
            let _ = app.run_on_main_thread(move || {
                if let Some((p, zh, theme, ephemeral, paused)) = panel {
                    platform::call_panel(p.app, zh, theme, ephemeral, paused, move |accept| {
                        let (app, state) = (handle.clone(), state.clone());
                        tauri::async_runtime::spawn(async move {
                            let _ = respond(&app, &state, p.id, accept).await;
                        });
                    });
                } else {
                    platform::hide_call_panel();
                }
            });
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{ModelMode, SessionRecord, Settings};

    #[test]
    fn reminders_are_off_for_existing_installations_and_filter_excluded_apps() {
        let mut saved = serde_json::to_value(Settings::default()).unwrap();
        saved.as_object_mut().unwrap().remove("callReminders");
        let mut prefs = serde_json::from_value::<Settings>(saved)
            .unwrap()
            .call_reminders;
        assert_eq!(prefs.mask(), 0);
        prefs.enabled = true;
        let mut calls = Detector::default();
        for _ in 0..3 {
            calls.observe(prefs.mask(), None, Some((4, 4)));
        }
        assert_eq!(calls.prompt, None);
        calls.observe(prefs.mask(), None, Some((2, 0)));
        assert_eq!(calls.prompt, None);
        calls.observe(prefs.mask(), None, Some((2, 0)));
        let id = calls.prompt.take().unwrap().id;
        for _ in 0..20 {
            calls.observe(prefs.mask(), None, Some((2, 2)));
        }
        assert_eq!(calls.prompt, None);
        for _ in 0..QUIET_POLLS {
            calls.observe(prefs.mask(), None, Some((0, 0)));
        }
        for _ in 0..2 {
            calls.observe(prefs.mask(), None, Some((1, 1)));
        }
        assert_ne!(calls.prompt.as_ref().unwrap().id, id);
        prefs.zoom = false;
        calls.observe(prefs.mask(), None, Some((1, 1)));
        assert_eq!(calls.prompt, None);
    }

    #[test]
    fn mute_missing_sample_and_short_device_switch_do_not_signal_an_end() {
        let mut calls = Detector::default();
        let mut tick = |sample| {
            calls.observe(1, Some("meeting-a"), sample);
            calls.prompt.clone()
        };
        for _ in 0..2 {
            assert_eq!(tick(Some((1, 1))), None);
        }
        for _ in 0..20 {
            assert_eq!(tick(Some((0, 1))), None);
        }
        for _ in 0..3 {
            assert_eq!(tick(Some((0, 0))), None);
        }
        assert_eq!(tick(Some((1, 1))), None);
        for _ in 0..QUIET_POLLS - 1 {
            assert_eq!(tick(Some((0, 0))), None);
        }
        assert_eq!(tick(None), None);
        for _ in 0..QUIET_POLLS - 1 {
            assert_eq!(tick(Some((0, 0))), None);
        }
        assert_eq!(
            tick(Some((0, 0))).unwrap().session.as_deref(),
            Some("meeting-a")
        );
        // Playback alone invalidates the stale prompt and starts a new idle interval.
        assert_eq!(tick(Some((0, 1))), None);
        for _ in 0..QUIET_POLLS - 1 {
            assert_eq!(tick(Some((0, 0))), None);
        }
        assert!(tick(Some((0, 0))).is_some());
        calls.dismiss();
        for _ in 0..3 {
            calls.observe(1, Some("meeting-a"), Some((1, 1)));
        }
        for _ in 0..30 {
            calls.observe(1, Some("meeting-a"), Some((0, 0)));
        }
        assert_eq!(calls.prompt, None);
    }

    #[tokio::test]
    async fn reminders_are_bound_to_one_session_and_cannot_end_a_later_one() {
        let state = AppState::new(Settings::default());
        let mut inner = state.inner.lock().await;
        inner.settings.call_reminders.enabled = true;
        assert_eq!(scope(&inner).0, 0);
        inner.settings.onboarding_completed = true;
        inner.session_phase = SessionPhase::Active;
        inner.overlay_visible = true;
        let record = SessionRecord::new(ModelMode::Local);
        let sid = record.session_id.clone();
        inner.current_session = Some(record);
        for _ in 0..2 {
            inner.calls.observe(3, Some(&sid), Some((1, 1)));
        }
        for _ in 0..QUIET_POLLS {
            inner.calls.observe(3, Some(&sid), Some((0, 0)));
        }
        assert!(inline_id(&inner).is_some());
        assert_eq!(inner.session_phase, SessionPhase::Active);
        inner.overlay_mode = "pill".into();
        assert!(inline_id(&inner).is_none() && current(&inner).is_some());
        inner.current_session = Some(SessionRecord::new(ModelMode::Local));
        assert!(current(&inner).is_none());
    }
}
