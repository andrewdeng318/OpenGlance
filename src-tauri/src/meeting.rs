//! Per-meeting policy. Never serialize consent, attachment bodies or live settings to an archive.
use crate::{ai, context, state::*};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Trigger {
    Manual,
    Question,
    Response,
    Client,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AnswerLanguage {
    English,
    Chinese,
    Bilingual,
}

impl AnswerLanguage {
    pub fn instruction(self) -> &'static str {
        match self {
            Self::English => "Write the answer in English.",
            Self::Chinese => "Write the answer in Simplified Chinese.",
            Self::Bilingual => "Write one answer in two sections: English first, then the equivalent Simplified Chinese. Keep facts and citations consistent across both sections.",
        }
    }
}

impl RuntimeInner {
    pub fn set_meeting_answer_language(
        &mut self,
        session_id: &str,
        language: Option<AnswerLanguage>,
    ) -> Result<(), String> {
        if !matches!(self.session_phase, SessionPhase::Active | SessionPhase::Paused)
            || self.current_session.as_ref().map(|s| s.session_id.as_str()) != Some(session_id)
        {
            return Err("The meeting is no longer active or has changed.".into());
        }
        self.answer_language = language;
        Ok(())
    }
    pub fn automatic_answers_enabled(&self) -> bool {
        self.meeting_auto_answer.unwrap_or(self.live().auto_answer)
    }

    pub fn set_meeting_automatic_answers(
        &mut self, session_id: &str, enabled: bool, include_transcript: bool,
    ) -> Result<(), String> {
        if !matches!(self.session_phase, SessionPhase::Active | SessionPhase::Paused)
            || self.current_session.as_ref().map(|s| s.session_id.as_str()) != Some(session_id)
            || self.template().is_some_and(|t| t.manual)
        {
            return Err("The meeting no longer accepts automatic answers.".into());
        }
        self.meeting_auto_answer = Some(enabled);
        self.automatic_transcript = enabled && include_transcript;
        self.clear_automatic();
        if !enabled && self.active_is_auto {
            if let Some(cancel) = &self.active_cancel { cancel.cancel(); }
        }
        Ok(())
    }

}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Template {
    pub id: String,
    pub name: String,
    pub source: AutoAnswerSource,
    pub trigger: Trigger,
    pub sections: Vec<String>,
    pub manual: bool,
    pub ephemeral: bool,
    pub cloud: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Attachment {
    pub id: String,
    pub updated_at: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Start {
    pub series: Option<crate::series::edition::Selection>,
    pub template: Template,
    pub instruction: String,
    pub audio_source: Option<AutoAnswerSource>,
    pub automatic_answers: Option<bool>,
    pub packs: Vec<Attachment>,
    #[serde(default)]
    pub recurring_ids: Vec<String>,
    pub destination_key: String,
    pub expected_system_mode: SystemAudioMode,
    pub enable_system: bool,
    #[serde(default)]
    pub keep_audio: bool,
}

pub struct Plan {
    pub vocabulary: crate::series::vocabulary::Rules,
    pub settings: Settings,
    pub template: Template,
    pub mounted: Option<MountedContext>,
}

impl Template {
    pub fn microphone(&self) -> bool {
        !self.manual && self.source != AutoAnswerSource::SystemAudio
    }
    pub fn system(&self) -> bool {
        !self.manual && self.source != AutoAnswerSource::Microphone
    }
    pub fn should_answer(&self, text: &str) -> bool {
        self.should_answer_with(text, self.trigger)
    }
    pub fn should_answer_with(&self, text: &str, trigger: Trigger) -> bool {
        let phrase = text.trim().to_lowercase();
        let line = phrase.trim_end_matches(['.', '。', '!', '！']);
        if self.manual
            || trigger == Trigger::Manual
            || line.ends_with([',', '，', '、', ':', '：'])
        {
            return false;
        }
        if trigger == Trigger::Response {
            let n = line.chars().filter(|c| c.is_alphanumeric()).count();
            return !line.ends_with(['?', '？'])
                && (n >= 10 && line.contains(|c: char| !c.is_ascii())
                    || line.split_whitespace().count() >= 5);
        }
        if ai::should_auto_answer(line) {
            return true;
        }
        if trigger == Trigger::Client {
            return [
                "承诺",
                "交付",
                "保证",
                "上线日期",
                "最晚",
                "deadline",
                "guarantee",
                "commit to",
                "deliver by",
                "by friday",
            ]
            .iter()
            .any(|s| line.contains(s));
        }
        self.id == "interview"
            && line.chars().count() >= 5
            && [
                "介绍一下",
                "介绍下",
                "讲一下",
                "讲讲",
                "谈谈",
                "说说",
                "举个",
                "描述一下",
                "你如何",
                "你会怎么",
                "如何",
                "describe ",
                "please describe ",
                "give me ",
                "take me through ",
                "share an example",
                "introduce yourself",
                "please tell me ",
            ]
            .iter()
            .any(|p| line.starts_with(p))
    }
}

impl Start {
    pub fn with_series(mut self, dir: &std::path::Path, defaults: &Settings, mut packs: Vec<ContextPack>) -> Result<Plan, String> {
        let mut sources = Vec::new();
        let mut vocabulary = Default::default();
        if let Some(series) = &self.series {
            if self.template.ephemeral { return Err("private".into()); }
            if let Some(version) = &series.format_version {
                self.template.sections = crate::series::vocabulary::headings_for_meeting(dir, series.id, version)?;
            }
            if let Some(version) = &series.vocabulary_version {
                vocabulary = crate::series::vocabulary::for_meeting(dir, series.id, version)?;
            }
            if let Some((pack, ids)) = series.resolve(dir, self.template.cloud, defaults.save_answers)? {
                sources = ids;
                self.packs.push(Attachment {id: pack.id.clone(), updated_at: pack.updated_at.clone()});
                packs.push(pack);
            }
        }
        let mut plan = self.prepare(defaults, &packs)?;
        plan.vocabulary = vocabulary;
        if let Some(mounted) = &mut plan.mounted {
            mounted.source_ids.extend(sources.iter().map(|id| format!("review:{id}")));
        }
        Ok(plan)
    }

    pub fn prepare(self, defaults: &Settings, packs: &[ContextPack]) -> Result<Plan, String> {
        let mut t = self.template;
        if self.keep_audio && (t.manual || t.ephemeral || !defaults.save_transcripts || !defaults.export_json) {
            return Err("recording".into());
        }
        let valid = |s: &str, limit| {
            !s.trim().is_empty() && s.chars().count() <= limit && !s.contains(char::is_control)
        };
        if !valid(&t.name, 60)
            || t.sections.is_empty()
            || t.sections.len() > 6
            || t.sections.iter().any(|s| !valid(s, 64))
            || self.instruction.chars().count() > 480
            || !matches!(
                t.id.as_str(),
                "interview" | "interviewer" | "team" | "client" | "review" | "custom"
            )
        {
            return Err("template".into());
        }
        let (trigger, source, role) = match t.id.as_str() {
            "interview" => (
                Trigger::Question,
                AutoAnswerSource::SystemAudio,
                "Draft a concise, first-person interview answer. Use selected evidence only for personal claims. Without evidence give a framework with placeholders. Never invent experience, employers or metrics.",
            ),
            "interviewer" => (
                Trigger::Response,
                AutoAnswerSource::SystemAudio,
                "Suggest one or two precise follow-up questions grounded in the candidate's statement. Distinguish claims from evidence. Do not score or recommend a hiring outcome.",
            ),
            "client" => (
                Trigger::Client,
                AutoAnswerSource::SystemAudio,
                "Identify scope and unconfirmed commitments. Suggest a clarification. Do not promise dates, money or deliverables.",
            ),
            "review" => (
                Trigger::Manual,
                AutoAnswerSource::All,
                "Compare options, assumptions, risks, and a concrete validation plan.",
            ),
            "team" => (
                Trigger::Manual,
                AutoAnswerSource::All,
                "Separate decisions, disagreements, unresolved items, deadlines and owners. Never invent assignments.",
            ),
            _ if !self.instruction.trim().is_empty() => {
                (t.trigger, t.source.clone(), self.instruction.as_str())
            }
            _ => return Err("template".into()),
        };
        if t.trigger != trigger || t.source != source {
            return Err("template".into());
        }
        if let Some(audio_source) = self.audio_source {
            t.source = audio_source;
        }
        let mut s = defaults.clone();
        s.model_mode = if t.cloud {
            ModelMode::Hybrid
        } else {
            ModelMode::Local
        };
        if t.cloud
            && (defaults.model_mode == ModelMode::Local || !defaults.cloud_disclosure_accepted)
        {
            return Err("consent".into());
        }
        let dest = context::current_llm_destination(&s);
        if !dest.configured || self.destination_key != dest.key {
            return Err("destination".into());
        }
        if !t.manual {
            ai::validate_local_endpoint(&s.stt_url).map_err(|_| "stt")?;
        }
        if self.enable_system
            && s.system_audio_mode == SystemAudioMode::Disabled
            && self.expected_system_mode == SystemAudioMode::ScreenCaptureKit
            && t.system()
        {
            s.system_audio_mode = SystemAudioMode::ScreenCaptureKit;
        }
        if !t.system() {
            s.system_audio_mode = SystemAudioMode::Disabled;
        } else if s.system_audio_mode == SystemAudioMode::Disabled
            || s.system_audio_mode != self.expected_system_mode
            || (s.system_audio_mode == SystemAudioMode::Loopback
                && s.loopback_device
                    .as_deref()
                    .is_none_or(|d| d.trim().is_empty()))
        {
            return Err("system".into());
        }
        s.auto_answer = !t.manual && self.automatic_answers.unwrap_or(t.trigger != Trigger::Manual);
        s.auto_answer_source = t.source.clone();
        s.system_prompt.push_str("\nMeeting instructions: ");
        s.system_prompt.push_str(role);
        s.mirror_folder = None;
        if t.ephemeral {
            s.save_transcripts = false;
            s.save_answers = false;
            s.snapshot_archive_mode = SnapshotArchiveMode::Disabled;
        }
        let mounted = assemble(self.packs, packs, s.auto_answer, t.cloud.then_some(dest.key))?;
        Ok(Plan {
            vocabulary: Default::default(),
            settings: s,
            template: t,
            mounted,
        })
    }
}

pub(super) fn assemble(
    selected: Vec<Attachment>, packs: &[ContextPack], allow_auto_answer: bool, consent: Option<String>,
) -> Result<Option<MountedContext>, String> {
    let mut parts = Vec::new();
    let mut titles = Vec::new();
    let mut body = Vec::new();
    let mut redacted_count = 0;
    if selected.len() > 12 {
        return Err("materials".into());
    }
    let mut source_ids = Vec::with_capacity(selected.len());
    for wanted in selected {
        if source_ids.contains(&wanted.id) {
            return Err("materials".into());
        }
        let p = packs
            .iter()
            .find(|p| p.id == wanted.id && p.updated_at == wanted.updated_at && !p.over_budget)
            .ok_or("materials")?;
        source_ids.push(wanted.id);
        parts.push(p.clone());
        titles.push(p.title.clone());
        body.push(p.content.as_str());
        redacted_count += p.redacted_count;
    }
    let mounted = if body.is_empty() {
        None
    } else {
        let content = body.join("\n\n---\n\n");
        let estimated_tokens = context::estimate_tokens(&content);
        if estimated_tokens > context::CONTEXT_TOKEN_BUDGET {
            return Err("materials".into());
        }
        Some(MountedContext {
            parts,
            source_ids,
            in_flight: Default::default(),
            pack_id: uuid::Uuid::new_v4().to_string(),
            pack_updated_at: String::new(),
            title: titles.join(" · "),
            source_label: "Meeting materials".into(),
            content,
            estimated_tokens,
            redacted_count,
            allow_auto_answer,
            cloud_consent_destination: consent,
        })
    };
    Ok(mounted)
}

impl RuntimeInner {
    pub fn clear_automatic(&mut self) {
        self.partial_turn = None;
        self.pending_auto = None;
    }
    pub fn live(&self) -> &Settings {
        self.meeting_settings.as_ref().unwrap_or(&self.settings)
    }
    pub fn template(&self) -> Option<&Template> {
        self.current_session.as_ref()?.template.as_ref()
    }
    pub fn ephemeral(&self) -> bool {
        self.template().is_some_and(|t| t.ephemeral)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::archive;
    use std::sync::{Arc, atomic::AtomicBool};

    fn settings() -> Settings {
        Settings {
            local_llm_model: "unit-test".into(),
            mirror_folder: Some("unused".into()),
            ..Settings::default()
        }
    }
    fn interview() -> Start {
        serde_json::from_value(serde_json::json!({
            "template":{"id":"interview","name":"Interview","source":"system_audio","trigger":"question",
                "sections":["Questions","Evidence"],"manual":false,"ephemeral":false,"cloud":false},
            "destinationKey":context::current_llm_destination(&settings()).key,
            "instruction":"","packs":[],"expectedSystemMode":"screen_capture_kit","enableSystem":true
        })).unwrap()
    }

    #[test]
    fn meeting_audio_and_automatic_answers_override_only_the_current_plan() {
        let defaults = settings();
        let mut req = interview();
        req.template.id = "team".into();
        req.template.source = AutoAnswerSource::All;
        req.template.trigger = Trigger::Manual;
        req.audio_source = Some(AutoAnswerSource::Microphone);
        req.automatic_answers = Some(true);
        let plan = req.prepare(&defaults, &[]).unwrap();
        assert!(plan.template.microphone() && !plan.template.system());
        assert_eq!(plan.template.trigger, Trigger::Manual);
        assert!(plan.settings.auto_answer);
        assert_eq!(plan.settings.system_audio_mode, SystemAudioMode::Disabled);
        assert_eq!(defaults.system_audio_mode, SystemAudioMode::Disabled);

        let mut req = interview();
        req.automatic_answers = Some(false);
        let plan = req.prepare(&defaults, &[]).unwrap();
        assert!(!plan.settings.auto_answer);
        assert!(plan.template.system() && !plan.template.microphone());
    }

    #[test]
    fn audio_is_never_inherited_by_private_or_manual_meetings() {
        assert!(!interview().keep_audio);
        for mode in ["manual", "live", "no-transcript", "no-json"] {
            let mut req = interview();
            req.keep_audio = true;
            req.template.manual = mode == "manual";
            req.template.ephemeral = mode == "live";
            let mut s = settings();
            s.save_transcripts = mode != "no-transcript";
            s.export_json = mode != "no-json";
            assert_eq!(req.prepare(&s, &[]).err().as_deref(), Some("recording"));
        }
    }

    #[tokio::test]
    async fn interview_routes_complete_questions_only_to_the_current_system_capture() {
        let defaults = settings();
        let plan = interview().prepare(&defaults, &[]).unwrap();
        assert_eq!(defaults.system_audio_mode, SystemAudioMode::Disabled);
        assert!(plan.settings.system_prompt.contains("Never invent"));
        assert!(!plan.template.microphone() && plan.template.system());
        let state = AppState::new(defaults);
        let mut g = state.inner.lock().await;
        let mut session = SessionRecord::new(ModelMode::Local);
        let sid = session.session_id.clone();
        session.template = Some(plan.template);
        g.meeting_settings = Some(plan.settings);
        g.current_session = Some(session);
        g.session_phase = SessionPhase::Active;
        let flag = Arc::new(AtomicBool::new(false));
        let mut seg = TranscriptSegment {
            segment_id: "1".into(),
            timestamp: chrono::Utc::now(),
            channel: "microphone".into(),
            text: "Could you describe a cache failure?".into(),
        };
        g.mic_stop_flags.insert(seg.channel.clone(), flag.clone());
        assert!(!ai::queue_auto_answer(&mut g, &seg, &sid, flag.clone()));
        seg.channel = "system_audio".into();
        g.mic_stop_flags.insert(seg.channel.clone(), flag.clone());
        for line in ["Thank you.", "Could you describe,", "我们先聊聊项目背景。"] {
            seg.text = line.into();
            assert!(!ai::queue_auto_answer(&mut g, &seg, &sid, flag.clone()));
        }
        for line in [
            "Describe a cache failure.",
            "讲讲你负责过的项目",
            "你为什么选择这个方案？",
        ] {
            seg.text = line.into();
            assert!(ai::queue_auto_answer(&mut g, &seg, &sid, flag.clone()));
            assert!(!ai::queue_auto_answer(&mut g, &seg, &sid, flag.clone()));
            g.pending_auto = None;
        }
        g.meeting_settings = None;
        g.current_session = None;
        assert_eq!(g.live().system_audio_mode, SystemAudioMode::Disabled);
        assert_eq!(g.live().mirror_folder.as_deref(), Some("unused"));
    }

    #[test]
    fn roles_distinguish_responses_commitments_and_on_demand_work() {
        for (id, trigger, source) in [
            ("team", Trigger::Manual, AutoAnswerSource::All),
            ("review", Trigger::Manual, AutoAnswerSource::All),
            (
                "interviewer",
                Trigger::Response,
                AutoAnswerSource::SystemAudio,
            ),
            ("client", Trigger::Client, AutoAnswerSource::SystemAudio),
        ] {
            let mut req = interview();
            req.template.id = id.into();
            req.template.trigger = trigger;
            req.template.source = source;
            let plan = req.prepare(&settings(), &[]).unwrap();
            assert_eq!(plan.settings.auto_answer, trigger != Trigger::Manual);
            assert_eq!(
                plan.template
                    .should_answer("I built a cache for order processing."),
                id == "interviewer"
            );
            assert_eq!(plan.template.should_answer("周五交付。"), id == "client");
            assert_eq!(
                plan.template.should_answer("When is the launch?"),
                id == "client"
            );
            assert!(!plan.template.should_answer("好的"));
        }
    }

    #[test]
    fn template_start_reuses_cloud_disclosure_with_one_meeting_audio_override() {
        let mut defaults = settings();
        defaults.model_mode = ModelMode::Hybrid;
        let cloud_start = |defaults: &Settings| {
            let mut req = interview();
            req.template.cloud = true;
            req.destination_key = context::current_llm_destination(defaults).key;
            req
        };
        assert_eq!(
            cloud_start(&defaults).prepare(&defaults, &[]).err().as_deref(),
            Some("consent"),
        );
        defaults.cloud_disclosure_accepted = true;
        let req = cloud_start(&defaults);
        let plan = cloud_start(&defaults).prepare(&defaults, &[]).unwrap();
        assert_eq!(plan.settings.system_audio_mode, SystemAudioMode::ScreenCaptureKit);
        assert_eq!(defaults.system_audio_mode, SystemAudioMode::Disabled);
        assert!(plan.settings.cloud_disclosure_accepted);
        defaults.cloud_model = "different-model".into();
        assert_eq!(req.prepare(&defaults, &[]).err().as_deref(), Some("destination"));
    }

    #[test]
    fn reject_wrong_scope_and_disable_both_channels_in_text_mode() {
        let mut req = interview();
        req.enable_system = false;
        assert!(matches!(req.prepare(&settings(),&[]),Err(e) if e=="system"));
        let mut req = interview();
        req.template.cloud = true;
        assert!(matches!(req.prepare(&settings(),&[]),Err(e) if e=="consent"));
        let mut req = interview();
        req.template.cloud = true;
        let mut cloud = settings();
        cloud.model_mode = ModelMode::Hybrid;
        cloud.cloud_disclosure_accepted = true;
        assert!(matches!(req.prepare(&cloud,&[]),Err(e) if e=="destination"));
        let mut req = interview();
        req.template.manual = true;
        req.template.ephemeral = true;
        let plan = req.prepare(&cloud, &[]).unwrap();
        assert!(
            !plan.template.microphone() && !plan.template.system() && !plan.settings.auto_answer
        );
        assert!(!plan.settings.save_transcripts && !plan.settings.save_answers);
        assert_eq!(
            plan.settings.snapshot_archive_mode,
            SnapshotArchiveMode::Disabled
        );
        assert_eq!(plan.settings.model_mode, ModelMode::Local);
        let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let mut session = SessionRecord::new(ModelMode::Local);
        session.template = Some(plan.template);
        assert_eq!(
            archive::persist_session_in_dir(&dir, &session, &plan.settings, &Default::default())
                .0
                .status,
            ArchiveStatus::Failed
        );
        assert!(!dir.exists());
    }

    #[test]
    fn attach_only_reviewed_versions_and_do_not_archive_the_originals() {
        let pack = ContextPack {
            id: "p".into(),
            title: "Selected".into(),
            content: "Unique private reference".into(),
            source_label: String::new(),
            source_kind: String::new(),
            updated_at: "v2".into(),
            estimated_tokens: 6,
            redacted_count: 0,
            over_budget: false,
        };
        let mut stale = interview();
        stale.packs.push(Attachment {
            id: "p".into(),
            updated_at: "v1".into(),
        });
        assert!(
            stale
                .prepare(&settings(), std::slice::from_ref(&pack))
                .is_err()
        );
        let mut req = interview();
        req.packs.push(Attachment {
            id: "p".into(),
            updated_at: "v2".into(),
        });
        let plan = req.prepare(&settings(), &[pack]).unwrap();
        assert!(plan.mounted.unwrap().allow_auto_answer);
        assert!(plan.settings.mirror_folder.is_none());
        let mut session = SessionRecord::new(ModelMode::Local);
        session.template = Some(plan.template);
        let json = serde_json::to_string(&session).unwrap();
        assert!(!json.contains("Unique private reference") && !json.contains("destinationKey"));
        assert!(
            interview()
                .prepare(&settings(), &[])
                .unwrap()
                .mounted
                .is_none()
        );
    }

    #[tokio::test]
    async fn session_automatic_answers_toggle_without_mutating_template_or_manual_requests() {
        let defaults = settings();
        let mut req = interview();
        req.template.id = "team".into();
        req.template.source = AutoAnswerSource::All;
        req.template.trigger = Trigger::Manual;
        req.audio_source = Some(AutoAnswerSource::All);
        req.automatic_answers = Some(false);
        let plan = req.prepare(&defaults, &[]).unwrap();
        assert!(!plan.settings.auto_answer);
        assert_eq!(plan.template.trigger, Trigger::Manual);

        let state = AppState::new(defaults);
        let mut g = state.inner.lock().await;
        let mut session = SessionRecord::new(ModelMode::Local);
        let sid = session.session_id.clone();
        session.template = Some(plan.template);
        g.meeting_settings = Some(plan.settings);
        g.current_session = Some(session);

        assert!(g.set_meeting_automatic_answers(&sid, true, false).is_err());
        g.session_phase = SessionPhase::Active;
        assert!(g.set_meeting_automatic_answers("stale", true, false).is_err());
        assert!(!g.automatic_answers_enabled());

        let flag = Arc::new(AtomicBool::new(false));
        g.mic_stop_flags.insert("system_audio".into(), flag.clone());
        let seg = TranscriptSegment {
            segment_id: "1".into(),
            timestamp: chrono::Utc::now(),
            channel: "system_audio".into(),
            text: "How does caching work?".into(),
        };
        assert!(!ai::queue_auto_answer(&mut g, &seg, &sid, flag.clone()));

        g.set_meeting_automatic_answers(&sid, true, true).unwrap();
        assert!(g.automatic_answers_enabled() && g.automatic_transcript);
        assert!(!g.settings.auto_answer);
        assert!(ai::queue_auto_answer(&mut g, &seg, &sid, flag.clone()));
        assert!(g.pending_auto.is_some());

        // Pausing clears pending candidates while preserving the session toggle.
        g.clear_automatic();
        g.session_phase = SessionPhase::Paused;
        assert!(g.pending_auto.is_none());
        assert!(g.automatic_answers_enabled() && g.automatic_transcript);

        let manual_cancel = Arc::new(CancelHandle::new());
        g.active_cancel = Some(manual_cancel.clone());
        g.active_is_auto = false;
        g.set_meeting_automatic_answers(&sid, false, true).unwrap();
        assert!(!g.automatic_answers_enabled() && !g.automatic_transcript);
        assert!(!manual_cancel.is_cancelled());

        let auto_cancel = Arc::new(CancelHandle::new());
        g.active_cancel = Some(auto_cancel.clone());
        g.active_is_auto = true;
        g.set_meeting_automatic_answers(&sid, false, false).unwrap();
        assert!(auto_cancel.is_cancelled());

        g.current_session.as_mut().unwrap().template.as_mut().unwrap().manual = true;
        assert!(g.set_meeting_automatic_answers(&sid, true, false).is_err());
    }
}
