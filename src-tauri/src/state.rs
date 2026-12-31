use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Instant;
use tokio::sync::{Mutex, Notify};
use uuid::Uuid;

pub const SCHEMA_VERSION: u32 = 1;

pub struct CancelHandle {
    flag: AtomicBool,
    notify: Notify,
}

impl CancelHandle {
    pub fn new() -> Self {
        Self {
            flag: AtomicBool::new(false),
            notify: Notify::new(),
        }
    }

    pub fn cancel(&self) {
        self.flag.store(true, Ordering::SeqCst);
        self.notify.notify_waiters();
    }

    pub fn is_cancelled(&self) -> bool {
        self.flag.load(Ordering::SeqCst)
    }

    pub async fn cancelled(&self) {
        if self.is_cancelled() {
            return;
        }
        let notified = self.notify.notified();
        if self.is_cancelled() {
            return;
        }
        notified.await;
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Language {
    En,
    Zh,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Appearance {
    System,
    Dark,
    Light,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ModelMode {
    Local,
    Cloud,
    Hybrid,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum CloudProvider {
    Openai,
    Anthropic,
    Gemini,
    Deepseek,
    Qwen,
    Custom,
}

impl CloudProvider {
    pub fn display_name(&self) -> &'static str {
        match self {
            Self::Openai => "OpenAI",
            Self::Anthropic => "Anthropic",
            Self::Gemini => "Gemini",
            Self::Deepseek => "DeepSeek",
            Self::Qwen => "Qwen (Beijing)",
            Self::Custom => "Custom",
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            CloudProvider::Openai => "openai",
            CloudProvider::Anthropic => "anthropic",
            CloudProvider::Gemini => "gemini",
            CloudProvider::Deepseek => "deepseek",
            CloudProvider::Qwen => "qwen",
            CloudProvider::Custom => "custom",
        }
    }

    pub fn default_url(&self) -> &'static str {
        match self {
            CloudProvider::Openai => "https://api.openai.com/v1",
            CloudProvider::Anthropic => "https://api.anthropic.com/v1",
            CloudProvider::Gemini => "https://generativelanguage.googleapis.com/v1beta",
            CloudProvider::Deepseek => "https://api.deepseek.com",
            CloudProvider::Qwen => "https://dashscope.aliyuncs.com/compatible-mode/v1",
            CloudProvider::Custom => "",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SystemAudioMode {
    ScreenCaptureKit,
    Loopback,
    Disabled,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum AutoAnswerSource {
    All,
    SystemAudio,
    #[default]
    Microphone,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShortcutConfig {
    pub toggle_overlay: String,
    pub resume_interaction: String,
    pub toggle_session: String,
    #[serde(default = "default_snapshot_shortcut")]
    pub snapshot_ask: String,
}

fn default_snapshot_shortcut() -> String {
    "CommandOrControl+Shift+S".into()
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum SnapshotArchiveMode {
    #[default]
    ImageAndSummary,
    SummaryOnly,
    Disabled,
}

impl Default for ShortcutConfig {
    fn default() -> Self {
        Self {
            toggle_overlay: "CommandOrControl+Shift+O".into(),
            resume_interaction: "CommandOrControl+Shift+I".into(),
            toggle_session: "CommandOrControl+Shift+L".into(),
            snapshot_ask: default_snapshot_shortcut(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ManualApproval {
    pub pack_id: String,
    pub updated_at: String,
    pub destination_key: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    pub schema_version: u32,
    pub onboarding_completed: bool,
    pub language: Language,
    pub appearance: Appearance,
    pub model_mode: ModelMode,
    pub cloud_disclosure_accepted: bool,
    #[serde(default)]
    pub remember_manual_mount: bool,
    #[serde(default)]
    pub manual_approval: Option<ManualApproval>,

    // Speech-to-text (local or cloud)
    pub stt_url: String,
    pub stt_model: String,
    pub stt_language: String,
    pub cloud_stt_url: String,
    pub cloud_stt_model: String,
    pub cloud_stt_provider: CloudProvider,

    // Local LLM
    pub local_llm_url: String,
    pub local_llm_model: String,

    // Cloud / BYOK LLM
    pub cloud_provider: CloudProvider,
    pub cloud_custom_url: String,
    pub cloud_model: String,

    // Audio devices
    pub mic_device: Option<String>,
    pub system_audio_mode: SystemAudioMode,
    pub loopback_device: Option<String>,
    pub exclude_current_process_audio: bool,
    #[serde(default)]
    pub call_reminders: crate::calls::Preferences,

    // Overlay behavior
    pub request_screen_share_exclusion: bool,
    pub overlay_opacity: u8,
    pub show_menu_bar_icon: bool,
    pub launch_at_login: bool,
    pub shortcuts: ShortcutConfig,

    // Archive
    pub export_json: bool,
    pub export_markdown: bool,
    pub mirror_folder: Option<String>,
    pub save_transcripts: bool,
    pub save_answers: bool,
    #[serde(default = "default_true")]
    pub auto_local_summary: bool,
    #[serde(default = "default_true")]
    pub snapshot_confirm_before_send: bool,
    #[serde(default)]
    pub snapshot_archive_mode: SnapshotArchiveMode,

    // Prompt instructions
    pub system_prompt: String,
    #[serde(default)]
    pub auto_answer: bool,
    #[serde(default)]
    pub auto_answer_source: AutoAnswerSource,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            schema_version: SCHEMA_VERSION,
            onboarding_completed: false,
            language: Language::En,
            appearance: Appearance::Light,
            // Local-first default per architecture review (never default to Hybrid)
            model_mode: ModelMode::Local,
            cloud_disclosure_accepted: false,
            remember_manual_mount: false,
            manual_approval: None,

            stt_url: "http://127.0.0.1:8178/v1".into(),
            stt_model: "whisper-large-v3-turbo".into(),
            stt_language: "auto".into(),
            cloud_stt_url: "https://api.openai.com/v1".into(),
            cloud_stt_model: "whisper-1".into(),
            cloud_stt_provider: CloudProvider::Openai,

            local_llm_url: "http://127.0.0.1:11434/v1".into(),
            local_llm_model: String::new(),

            cloud_provider: CloudProvider::Openai,
            cloud_custom_url: String::new(),
            cloud_model: "gpt-4.1-mini".into(),

            mic_device: None,
            system_audio_mode: SystemAudioMode::Disabled,
            loopback_device: None,
            exclude_current_process_audio: true,
            call_reminders: Default::default(),

            request_screen_share_exclusion: true,
            overlay_opacity: 92,
            show_menu_bar_icon: true,
            launch_at_login: false,
            shortcuts: ShortcutConfig::default(),

            export_json: true,
            export_markdown: false,
            mirror_folder: None,
            save_transcripts: true,
            save_answers: true,
            auto_local_summary: true,
            snapshot_confirm_before_send: true,
            snapshot_archive_mode: SnapshotArchiveMode::ImageAndSummary,

            system_prompt: "You are a concise meeting assistant. Answer the user's question directly using short bullet points. If meeting transcript context is provided, ground your answer in it and say when something is uncertain.".into(),
            auto_answer: false,
            auto_answer_source: AutoAnswerSource::Microphone,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SessionPhase {
    Idle,
    Starting,
    Active,
    Paused,
    Stopping,
    Ended,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ChannelStatus {
    Unavailable,
    Starting,
    Active,
    Muted,
    NoSignal,
    Disconnected,
    Failed,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AiRequestStatus {
    Idle,
    Queued,
    Streaming,
    Completed,
    Cancelled,
    Timeout,
    Failed,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ArchiveStatus {
    Unsaved,
    Saving,
    Saved,
    PartialFailure,
    Failed,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TranscriptSegment {
    pub segment_id: String,
    pub channel: String, // "microphone" | "system_audio"
    pub text: String,
    pub timestamp: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnswerRecord {
    pub answer_id: String,
    pub question_id: String,
    pub request_id: String,
    pub question: String,
    pub content: String,
    pub provider_label: String,
    pub model: String,
    pub status: AiRequestStatus,
    pub error: Option<String>,
    pub pinned: bool,
    #[serde(default)]
    pub context_pack_title: Option<String>,
    #[serde(default)]
    pub snapshot_id: Option<String>,
    #[serde(default)]
    pub snapshot_source_label: Option<String>,
    #[serde(default)]
    pub snapshot_archived_path: Option<String>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SnapshotRecord {
    pub snapshot_id: String,
    pub captured_at: DateTime<Utc>,
    pub app_name: String,
    pub window_title: String,
    #[serde(default)]
    pub image_rel_path: Option<String>,
    pub question: String,
    #[serde(default)]
    pub answer_id: Option<String>,
    #[serde(default)]
    pub request_id: Option<String>,
    #[serde(default)]
    pub observations: String,
    pub provider_label: String,
    pub model: String,
    pub status: AiRequestStatus,
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default)]
    pub archived: bool,
    #[serde(default)]
    pub archived_path: Option<String>,
}

#[derive(Debug, Clone)]
pub struct PendingSnapshot {
    pub snapshot_id: String,
    pub session_id: Option<String>,
    pub captured_at: DateTime<Utc>,
    pub app_name: String,
    pub window_title: String,
    pub window_id: u32,
    pub width: u32,
    pub height: u32,
    pub png_bytes: Vec<u8>,
    pub destination_key: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingSnapshotPreview {
    pub snapshot_id: String,
    pub session_id: Option<String>,
    pub captured_at: DateTime<Utc>,
    pub app_name: String,
    pub window_title: String,
    pub window_id: u32,
    pub width: u32,
    pub height: u32,
    pub preview_data_url: String,
    pub destination_key: String,
    pub destination_label: String,
    pub destination_changed: bool,
    pub vision_supported: bool,
    pub vision_reason: Option<String>,
    pub context_pack_title: Option<String>,
    pub archive_mode: SnapshotArchiveMode,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContextPack {
    pub id: String,
    pub title: String,
    pub source_kind: String,
    pub source_label: String,
    pub content: String,
    pub redacted_count: usize,
    pub estimated_tokens: usize,
    pub over_budget: bool,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveContextPackInput {
    pub id: Option<String>,
    pub title: String,
    pub source_label: Option<String>,
    pub content: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContextPreview {
    pub redacted_content: String,
    pub redacted_count: usize,
    pub estimated_tokens: usize,
    pub budget: usize,
    pub over_budget: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LlmDestination {
    pub is_cloud: bool,
    pub provider: String,
    pub endpoint: String,
    pub model: String,
    pub label: String,
    pub key: String,
    pub configured: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MountedContextMeta {
    pub pack_id: String,
    pub pack_updated_at: String,
    pub title: String,
    pub source_label: String,
    pub estimated_tokens: usize,
    pub redacted_count: usize,
    pub allow_auto_answer: bool,
    pub cloud_consent_required: bool,
    pub cloud_consent_granted: bool,
    pub destination_label: String,
    pub destination: LlmDestination,
}

#[derive(Debug, Clone)]
pub struct MountedContext {
    pub parts: Vec<ContextPack>,
    // Runtime-only provenance for the reviewed set. Direct mounts use pack_id.
    pub source_ids: Vec<String>,
    pub in_flight: std::sync::Weak<CancelHandle>,
    pub pack_id: String,
    pub pack_updated_at: String,
    pub title: String,
    pub source_label: String,
    pub content: String,
    pub estimated_tokens: usize,
    pub redacted_count: usize,
    pub allow_auto_answer: bool,
    pub cloud_consent_destination: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionRecord {
    #[serde(skip)]
    pub annotations: Vec<crate::annotations::Note>,
    // Preserve raw speech only when the live glossary changed a displayed segment.
    #[serde(skip)]
    pub original_speech: HashMap<String, String>,
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    pub speaker_names: HashMap<String, String>,
    #[serde(skip)]
    pub live_speakers: crate::speakers::Live,
    #[serde(default,skip_serializing_if = "Option::is_none")]
    pub template: Option<crate::meeting::Template>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transcription_issue: Option<TranscriptionIssue>,
    pub schema_version: u32,
    pub session_id: String,
    pub started_at: DateTime<Utc>,
    pub ended_at: Option<DateTime<Utc>>,
    pub mode: ModelMode,
    pub segments: Vec<TranscriptSegment>,
    // Saved merges redirect old turn IDs without exposing which turns have private attachments.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub merged_turns: std::collections::BTreeMap<String, String>,
    pub answers: Vec<AnswerRecord>,
    #[serde(default)]
    pub snapshots: Vec<SnapshotRecord>,
}

impl SessionRecord {
    pub(crate) fn resolve_turn(&self, id: &mut String) {
        if let Some(target) = self.merged_turns.get(id)
            && !self.segments.iter().any(|s| s.segment_id == *id)
            && self.segments.iter().any(|s| &s.segment_id == target)
        {
            id.clone_from(target);
        }
    }

    pub fn new(mode: ModelMode) -> Self {
        Self {
            speaker_names: HashMap::new(),
            live_speakers: Default::default(),
            annotations: Vec::new(),
            original_speech: HashMap::new(),
            merged_turns: Default::default(),
            schema_version: SCHEMA_VERSION,
            session_id: Uuid::new_v4().to_string(),
            template: None,
            transcription_issue: None,
            started_at: Utc::now(),
            ended_at: None,
            mode,
            segments: Vec::new(),
            answers: Vec::new(),
            snapshots: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionSummary {
    pub session_id: String,
    pub started_at: DateTime<Utc>,
    pub ended_at: Option<DateTime<Utc>>,
    pub mode: ModelMode,
    pub segment_count: usize,
    pub answer_count: usize,
    #[serde(default)]
    pub snapshot_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioLevels {
    pub mic_level: f32,
    pub mic_status: ChannelStatus,
    pub mic_drops: u64,
    pub mic_error: Option<String>,
    pub sys_level: f32,
    pub sys_status: ChannelStatus,
    pub sys_drops: u64,
    pub sys_error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProtectionStatus {
    pub requested: bool,
    pub readback_sharing_none: Option<bool>,
    pub error: Option<String>,
    pub caveat: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShortcutRegistration {
    pub id: String,
    pub accelerator: String,
    pub registered: bool,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSnapshot {
    pub local_speech: bool,
    pub speaker_mode: bool,
    pub speaker_helper_available: bool,
    pub speaker_hints: HashMap<String,u8>,
    pub speaker_overlaps: Vec<String>,
    pub speaker_names: HashMap<String,String>,
    pub caption_epoch: u32,
    pub question_scope: crate::ai::QuestionScope,
    pub template: Option<crate::meeting::Template>,
    pub local_destination: LlmDestination,
    pub version: String,
    pub settings: Settings,
    pub session_phase: SessionPhase,
    pub session_id: Option<String>,
    pub recording_elapsed_ms: u64,
    pub keeping_audio: bool,
    pub segments: Vec<TranscriptSegment>,
    pub answers: Vec<AnswerRecord>,
    pub ai_status: AiRequestStatus,
    pub active_request_id: Option<String>,
    pub archive_status: ArchiveStatus,
    pub archive_message: Option<String>,
    #[serde(default)]
    pub archive_outcome: Option<ArchiveOutcome>,
    pub click_through: bool,
    pub overlay_visible: bool,
    pub overlay_mode: String, // "expanded" | "pill"
    pub call_end_id: Option<u32>,
    pub retry_end_id: Option<u32>,
    pub protection: ProtectionStatus,
    pub shortcuts: Vec<ShortcutRegistration>,
    pub mic_status: ChannelStatus,
    pub sys_status: ChannelStatus,
    pub default_archive_dir: String,
    pub llm_destination: LlmDestination,
    pub mounted_context: Option<MountedContextMeta>,
    pub pending_snapshot_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PermissionReport {
    pub screen_recording: String, // "granted" | "not_granted" | "denied" | "not_determined" | "restricted" | "unknown"
    pub microphone: String,
    pub platform_note: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CredentialStatus {
    pub provider: String,
    pub origin: String,
    pub configured: bool,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionTestResult {
    pub service: String,
    pub ok: bool,
    pub latency_ms: u64,
    pub status_code: Option<u16>,
    pub is_lan_http: bool,
    pub message: String,
    pub models: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioDeviceInfo {
    pub name: String,
    pub is_default: bool,
    pub looks_like_loopback: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TranscriptionIssue {
    Interrupted,
    Timeout,
    Failed,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArchiveOutcome {
    pub series_id: Option<uuid::Uuid>,
    #[serde(default)]
    pub series_link_failed: bool,
    #[serde(default)]
    pub audio_failed: bool,
    #[serde(default)]
    pub transcription_issue: Option<TranscriptionIssue>,
    pub status: ArchiveStatus,
    pub session_id: String,
    pub local_path: Option<String>,
    pub mirror_path: Option<String>,
    pub message: String,
    #[serde(default)]
    pub mirror_copied: bool,
    #[serde(default)]
    pub mirror_excluded_snapshots: bool,
    #[serde(default)]
    pub mirror_error: Option<String>,
    #[serde(default)]
    pub snapshot_error: Option<String>,
    #[serde(default)]
    pub missing_format: bool,
    #[serde(default)]
    pub local_write_error: Option<String>,
}

#[derive(Default, Clone)]
pub struct RecordingClock {
    accumulated: std::time::Duration,
    running_since: Option<Instant>,
}

impl RecordingClock {
    pub fn resume(&mut self) {
        self.running_since.get_or_insert_with(Instant::now);
    }

    pub fn pause(&mut self) {
        if let Some(start) = self.running_since.take() {
            self.accumulated += start.elapsed();
        }
    }

    pub fn elapsed_ms(&self) -> u64 {
        self.elapsed_at(Instant::now())
    }

    pub fn elapsed_at(&self, captured: Instant) -> u64 {
        let active = self.running_since.map(|start| captured.saturating_duration_since(start)).unwrap_or_default();
        (self.accumulated + active).as_millis() as u64
    }
}

#[test]
fn recording_clock_excludes_pauses() {
    let mut clock = RecordingClock::default();
    assert_eq!(clock.elapsed_ms(), 0);
    clock.running_since = Some(Instant::now() - std::time::Duration::from_secs(3));
    clock.resume();
    clock.pause();
    let paused = clock.elapsed_ms();
    assert!(paused >= 3000);
    clock.pause();
    assert_eq!(clock.elapsed_ms(), paused);
    clock.resume();
    assert!(clock.elapsed_ms() >= paused);
}

// A stopped reader can still have speech in flight. Retain only its identity and
// cancellation scope, never audio buffers or device handles.
pub struct PendingCapture {
    pub flags: HashMap<String, Arc<AtomicBool>>,
    pub tasks: tokio::sync::watch::Sender<()>,
}

pub struct RuntimeInner {
    pub calls: crate::calls::Detector,
    pub retry_end_id: Option<u32>,
    pub captions: Option<crate::captions::Stream>,
    pub caption_epoch: u32,
    pub series_link: Option<(uuid::Uuid, String)>,
    pub vocabulary: crate::series::vocabulary::Rules,
    pub meeting_settings: Option<Settings>,
    pub settings: Settings,
    pub recording_clock: RecordingClock,
    pub playback: Option<crate::playback::Capture>,
    pub session_phase: SessionPhase,
    pub current_session: Option<SessionRecord>,
    pub ai_status: AiRequestStatus,
    pub active_request_id: Option<String>,
    pub active_cancel: Option<Arc<CancelHandle>>,
    pub archive_status: ArchiveStatus,
    pub archive_message: Option<String>,
    pub archive_outcome: Option<ArchiveOutcome>,
    pub last_draft_key: Option<String>,
    pub click_through: bool,
    pub overlay_visible: bool,
    pub overlay_mode: String,
    pub protection: ProtectionStatus,
    pub shortcuts: Vec<ShortcutRegistration>,
    pub mic_status: ChannelStatus,
    pub sys_status: ChannelStatus,
    pub mic_stop_flags: HashMap<String, Arc<AtomicBool>>,
    pub capture_tasks: Option<tokio::sync::watch::Sender<()>>,
    pub device_readers: Option<tokio::sync::watch::Sender<()>>,
    pub pending_captures: Vec<PendingCapture>,
    pub stt_warned: bool,
    pub recent_turns: VecDeque<crate::audio::RecentTurn>,
    pub recent_auto: Vec<(Instant, String)>,
    pub latest_auto_at: Option<DateTime<Utc>>,
    pub pending_auto: Option<crate::ai::PendingAuto>,
    pub partial_turn: Option<crate::ai::PendingAuto>,
    pub active_is_auto: bool,
    pub mounted_context: Option<MountedContext>,
    pub pending_snapshot: Option<PendingSnapshot>,
    pub snapshot_blobs: HashMap<String, Vec<u8>>,
}

pub struct ModelClients {
    local: reqwest::Client,
    remote: reqwest::Client,
}

impl ModelClients {
    fn new() -> Self {
        let builder = || {
            reqwest::Client::builder()
                .redirect(reqwest::redirect::Policy::none())
                .timeout(std::time::Duration::from_secs(90))
        };
        Self {
            local: builder()
                .no_proxy()
                .resolve_to_addrs(
                    "localhost",
                    &[
                        std::net::SocketAddr::from(([127, 0, 0, 1], 0)),
                        std::net::SocketAddr::from((std::net::Ipv6Addr::LOCALHOST, 0)),
                    ],
                )
                .build()
                .expect("local HTTP client"),
            remote: builder().build().expect("remote HTTP client"),
        }
    }

    // Use the validated destination even when a custom provider points at localhost.
    pub fn for_endpoint(&self, base: &str) -> &reqwest::Client {
        if crate::ai::validate_local_endpoint(base).is_ok() {
            &self.local
        } else {
            &self.remote
        }
    }
}

#[derive(Default)]
pub struct ReviewJobs {
    pub active: HashMap<String, (String, Arc<CancelHandle>)>,
    // A stop command can arrive before the corresponding IPC request.
    pub early_stops: VecDeque<(Uuid, Uuid)>,
}

pub struct AppState {
    pub dictation: Arc<crate::dictation::Tap>,
    pub notes: Arc<crate::notes::Desk>,
    pub audio_import: Mutex<Option<crate::imports::Recording>>,
    pub inner: Mutex<RuntimeInner>,
    pub context_lock: Mutex<()>,
    // Only material mutations and material questions share this lease. Recording,
    // archive operations and library reads must remain available during inference.
    pub material_access: tokio::sync::RwLock<()>,
    pub material_change: tokio::sync::Notify,
    pub pointer_lock: Mutex<()>,
    pub auto_worker: Mutex<()>,
    pub archive_lock: Mutex<()>,
    pub draft_lock: Mutex<()>,
    pub review_jobs: Mutex<ReviewJobs>,
    pub http: ModelClients,
}

impl AppState {
    pub async fn edit_materials(&self) -> tokio::sync::RwLockWriteGuard<'_, ()> {
        self.material_change.notify_waiters();
        self.material_access.write().await
    }

    pub fn new(settings: Settings) -> Self {
        let protection = ProtectionStatus {
            requested: settings.request_screen_share_exclusion,
            readback_sharing_none: None,
            error: None,
            caveat: "Best-effort exclusion only; visibility varies by macOS version and capture client.".into(),
        };

        Self {
            inner: Mutex::new(RuntimeInner {
                calls: Default::default(),
                retry_end_id: None,
                captions: None,
                caption_epoch: 0,
                series_link: None,
                vocabulary: Default::default(),
                meeting_settings: None,
                settings,
                recording_clock: RecordingClock::default(),
                playback: None,
                session_phase: SessionPhase::Idle,
                current_session: None,
                ai_status: AiRequestStatus::Idle,
                active_request_id: None,
                active_cancel: None,
                archive_status: ArchiveStatus::Unsaved,
                archive_message: None,
                archive_outcome: None,
                last_draft_key: None,
                click_through: false,
                overlay_visible: false,
                overlay_mode: "expanded".into(),
                protection,
                shortcuts: Vec::new(),
                mic_status: ChannelStatus::Unavailable,
                sys_status: ChannelStatus::Unavailable,
                mic_stop_flags: HashMap::new(),
                capture_tasks: None,
                device_readers: None,
                pending_captures: Vec::new(),
                stt_warned: false,
                recent_turns: VecDeque::new(),
                recent_auto: Vec::new(),
                latest_auto_at: None,
                pending_auto: None,
                partial_turn: None,
                active_is_auto: false,
                mounted_context: None,
                pending_snapshot: None,
                snapshot_blobs: HashMap::new(),
            }),
            context_lock: Mutex::new(()),
            material_access: Default::default(),
            material_change: Default::default(),
            pointer_lock: Mutex::new(()),
            auto_worker: Mutex::new(()),
            archive_lock: Mutex::new(()),
            draft_lock: Mutex::new(()),
            dictation: Default::default(),
            notes: Default::default(),
            audio_import: Mutex::new(None),
            review_jobs: Mutex::default(),
            http: ModelClients::new(),
        }
    }
}
