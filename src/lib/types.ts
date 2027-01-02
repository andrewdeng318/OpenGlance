export type Language = 'en' | 'zh';
export type MeetingAnswerLanguage = 'english' | 'chinese' | 'bilingual';
export type Appearance = 'system' | 'dark' | 'light';
export type ModelMode = 'local' | 'cloud' | 'hybrid';
export type CloudProvider = 'openai' | 'anthropic' | 'gemini' | 'deepseek' | 'qwen' | 'custom';
export type SystemAudioMode = 'screen_capture_kit' | 'loopback' | 'disabled';
export type AutoAnswerSource = 'all' | 'system_audio' | 'microphone';
export type SessionPhase = 'idle' | 'starting' | 'active' | 'paused' | 'stopping' | 'ended';
export type ChannelStatus = 'unavailable' | 'starting' | 'active' | 'muted' | 'no_signal' | 'disconnected' | 'failed';
export type AiRequestStatus = 'idle' | 'queued' | 'streaming' | 'completed' | 'cancelled' | 'timeout' | 'failed';
export type ArchiveStatus = 'unsaved' | 'saving' | 'saved' | 'partial_failure' | 'failed';
export type SnapshotArchiveMode = 'image_and_summary' | 'summary_only' | 'disabled';

export interface MeetingTemplate {
  id: 'interview' | 'interviewer' | 'client' | 'review' | 'team' | 'custom';
  name: string;
  source: AutoAnswerSource;
  trigger: 'manual' | 'question' | 'response' | 'client';
  sections: string[];
  manual: boolean;
  ephemeral: boolean;
  cloud: boolean;
}

export interface MeetingStart {
  series?: {id: string; title: string; version: string | null; focusId?: string; agendaKeys?: string[]; vocabularyVersion?: string; formatVersion?: string; cloudConfirmed: boolean};
  template: MeetingTemplate;
  instruction: string;
  audioSource?: AutoAnswerSource;
  automaticAnswers?: boolean;
  packs: Pick<ContextPack, 'id' | 'updatedAt'>[];
  recurringIds?: string[];
  destinationKey: string;
  expectedSystemMode: SystemAudioMode;
  enableSystem: boolean;
  keepAudio?: boolean;
}

export interface ShortcutConfig {
  toggleOverlay: string;
  resumeInteraction: string;
  toggleSession: string;
  snapshotAsk: string;
}

export interface Settings {
  schemaVersion: number;
  onboardingCompleted: boolean;
  language: Language;
  appearance: Appearance;
  modelMode: ModelMode;
  cloudDisclosureAccepted: boolean;

  sttUrl: string;
  sttModel: string;
  sttLanguage: string;
  cloudSttUrl: string;
  cloudSttModel: string;
  cloudSttProvider: CloudProvider;

  localLlmUrl: string;
  localLlmModel: string;

  cloudProvider: CloudProvider;
  cloudCustomUrl: string;
  cloudModel: string;

  micDevice: string | null;
  systemAudioMode: SystemAudioMode;
  loopbackDevice: string | null;
  excludeCurrentProcessAudio: boolean;
  callReminders: { enabled: boolean; zoom: boolean; teams: boolean; facetime: boolean };

  requestScreenShareExclusion: boolean;
  overlayOpacity: number;
  showMenuBarIcon: boolean;
  launchAtLogin: boolean;
  shortcuts: ShortcutConfig;

  exportJson: boolean;
  exportMarkdown: boolean;
  mirrorFolder: string | null;
  saveTranscripts: boolean;
  saveAnswers: boolean;
  autoLocalSummary: boolean;
  snapshotConfirmBeforeSend: boolean;
  snapshotArchiveMode: SnapshotArchiveMode;

  systemPrompt: string;
  autoAnswer: boolean;
  autoAnswerSource: AutoAnswerSource;
}

export interface TranscriptSegment {
  segmentId: string;
  channel: string;
  text: string;
  timestamp: string;
}

export interface AnswerRecord {
  answerId: string;
  questionId: string;
  requestId: string;
  question: string;
  content: string;
  providerLabel: string;
  model: string;
  status: AiRequestStatus;
  error: string | null;
  pinned: boolean;
  contextPackTitle?: string | null;
  snapshotId?: string | null;
  snapshotSourceLabel?: string | null;
  snapshotArchivedPath?: string | null;
  createdAt: string;
}

export interface PendingSnapshotPreview {
  snapshotId: string;
  sessionId: string | null;
  capturedAt: string;
  appName: string;
  windowTitle: string;
  windowId: number;
  width: number;
  height: number;
  previewDataUrl: string;
  destinationKey: string;
  destinationLabel: string;
  destinationChanged: boolean;
  visionSupported: boolean;
  visionReason: string | null;
  contextPackTitle: string | null;
  archiveMode: SnapshotArchiveMode;
}

export interface ContextPack {
  id: string;
  title: string;
  sourceKind: string;
  sourceLabel: string;
  content: string;
  redactedCount: number;
  estimatedTokens: number;
  overBudget: boolean;
  updatedAt: string;
}

export interface SaveContextPackInput {
  id: string | null;
  title: string;
  sourceLabel: string | null;
  content: string;
}

export interface SaveContextPackResult {
  packs: ContextPack[];
  pack: ContextPack;
}

export interface ContextPreview {
  redactedContent: string;
  redactedCount: number;
  estimatedTokens: number;
  budget: number;
  overBudget: boolean;
}

export interface LlmDestination {
  isCloud: boolean;
  provider: string;
  endpoint: string;
  model: string;
  label: string;
  key: string;
  configured: boolean;
}

export interface MountedContextMeta {
  packId: string;
  packUpdatedAt: string;
  title: string;
  sourceLabel: string;
  estimatedTokens: number;
  redactedCount: number;
  allowAutoAnswer: boolean;
  cloudConsentRequired: boolean;
  cloudConsentGranted: boolean;
  destinationLabel: string;
  destination: LlmDestination;
}

export interface ProtectionStatus {
  requested: boolean;
  readbackSharingNone: boolean | null;
  error: string | null;
  caveat: string;
}

export interface ShortcutRegistration {
  id: string;
  accelerator: string;
  registered: boolean;
  error: string | null;
}

export interface AppSnapshot {
  answerLanguage: MeetingAnswerLanguage | null;
  automaticAnswers: boolean;
  automaticTranscript: boolean;
  captionEpoch: number;
  localSpeech: boolean;
  speakerMode: boolean;
  speakerHelperAvailable: boolean;
  speakerNames: Record<string, string>;
  speakerHints: Record<string, number>;
  speakerOverlaps: string[];
  questionScope: { sessionId: string | null; destinationKey: string; pack: [string, string] | null };
  template?: MeetingTemplate | null;
  localDestination: LlmDestination;
  version: string;
  settings: Settings;
  sessionPhase: SessionPhase;
  sessionId: string | null;
  recordingElapsedMs: number;
  keepingAudio?: boolean;
  segments: TranscriptSegment[];
  answers: AnswerRecord[];
  aiStatus: AiRequestStatus;
  activeRequestId: string | null;
  archiveStatus: ArchiveStatus;
  archiveMessage: string | null;
  archiveOutcome?: ArchiveOutcome | null;
  clickThrough: boolean;
  overlayVisible: boolean;
  overlayMode: 'expanded' | 'pill';
  callEndId: number | null;
  retryEndId: number | null;
  protection: ProtectionStatus;
  shortcuts: ShortcutRegistration[];
  micStatus: ChannelStatus;
  sysStatus: ChannelStatus;
  defaultArchiveDir: string;
  llmDestination: LlmDestination;
  mountedContext: MountedContextMeta | null;
  pendingSnapshotId?: string | null;
}

export interface PermissionReport {
  screenRecording: string;
  microphone: string;
  platformNote: string;
}

export interface AudioDeviceInfo {
  name: string;
  isDefault: boolean;
  looksLikeLoopback: boolean;
}

export interface AudioLevels {
  micLevel: number;
  micStatus: ChannelStatus;
  micDrops: number;
  micError: string | null;
  sysLevel: number;
  sysStatus: ChannelStatus;
  sysDrops: number;
  sysError: string | null;
}

export interface CredentialStatus {
  provider: string;
  origin: string;
  configured: boolean;
  error: string | null;
}

export interface ConnectionTestResult {
  service: string;
  ok: boolean;
  latencyMs: number;
  statusCode: number | null;
  isLanHttp: boolean;
  message: string;
  models: string[];
}

export type EndProcessing = { kind: 'archive' } | { kind: 'recap'; destinationKey: string };

export interface ArchiveOutcome {
  endProcessing?: EndProcessing;
  seriesId?: string | null;
  seriesLinkFailed?: boolean;
  audioFailed?: boolean;
  status: ArchiveStatus;
  sessionId: string;
  localPath: string | null;
  mirrorPath: string | null;
  message: string;
  mirrorCopied?: boolean;
  mirrorExcludedSnapshots?: boolean;
  mirrorError?: string | null;
  snapshotError?: string | null;
  transcriptionIssue?: 'timeout' | 'failed' | 'interrupted' | null;
  missingFormat?: boolean;
  localWriteError?: string | null;
}

export type ReviewScope = 'summary' | 'transcript' | 'all';
export type ReviewAction =
  | { kind: 'summarize'; automatic: boolean }
  | { kind: 'ask'; scope: ReviewScope; question: string }
  | { kind: 'edit'; text: string };

export interface MeetingReview {
  summaryFingerprint?: string | null;
  sessionId: string;
  revision: string;
  summary: string;
  model: string;
  edited: boolean;
  sourceFingerprint?: string | null;
  followups: { sourceFingerprint?: string | null; question: string; answer: string; scope: ReviewScope; model: string }[];
}

export type SavedDetail = { fingerprint: string; review: MeetingReview | null } & (
  | { format: 'markdown'; data: string }
  | { format: 'json'; data: {
      template?: MeetingTemplate;
      mode: ModelMode;
      sessionId: string;
      startedAt: string;
      endedAt: string | null;
      transcriptionIssue?: ArchiveOutcome['transcriptionIssue'];
      speakerNames?: Record<string, string>;
      segments: TranscriptSegment[];
      answers: AnswerRecord[];
      snapshots: { capturedAt: string; appName: string; windowTitle: string; question: string; observations: string }[];
    } });

export interface SessionSummary {
  sessionId: string;
  startedAt: string;
  endedAt: string | null;
  mode: ModelMode;
  segmentCount: number;
  answerCount: number;
  snapshotCount?: number;
}

export type DraftGap =
  | 'interrupted'
  | 'audio_not_retained'
  | 'transcripts_omitted'
  | 'answers_omitted'
  | 'snapshots_omitted'
  | 'snapshot_images_omitted'
  | 'transcription_timeout';

export interface DraftSummary {
  sessionId: string;
  startedAt: string;
  checkpointedAt: string;
  templateName: string | null;
  seriesTitle: string | null;
  mountedContextTitle: string | null;
  segmentCount: number;
  answerCount: number;
  snapshotCount: number;
  annotationCount: number;
  gaps: DraftGap[];
}

export interface DraftSnapshot {
  snapshotId: string;
  capturedAt: string;
  appName: string;
  windowTitle: string;
  question: string;
  observations: string;
}

export interface DraftPreview {
  summary: DraftSummary;
  segments: TranscriptSegment[];
  answers: AnswerRecord[];
  snapshots: DraftSnapshot[];
  annotations: Array<{ id: string; at: string; segmentId: string | null; text: string; star: boolean; included?: boolean }>;
}

export const PROVIDER_CATALOG: Record<CloudProvider, { label: string; defaultUrl: string; models: string[] }> = {
  openai: {
    label: 'OpenAI',
    defaultUrl: 'https://api.openai.com/v1',
    models: ['gpt-4.1-mini', 'gpt-4.1', 'o4-mini'],
  },
  anthropic: {
    label: 'Anthropic',
    defaultUrl: 'https://api.anthropic.com/v1',
    models: ['claude-sonnet-4-20250514', 'claude-3-5-haiku-latest'],
  },
  gemini: {
    label: 'Gemini',
    defaultUrl: 'https://generativelanguage.googleapis.com/v1beta',
    models: ['gemini-2.5-flash', 'gemini-2.5-pro'],
  },
  deepseek: {
    label: 'DeepSeek',
    defaultUrl: 'https://api.deepseek.com',
    models: ['deepseek-flash', 'deepseek-v4-pro'],
  },
  qwen: {
    label: 'Qwen (Beijing)',
    defaultUrl: 'https://dashscope.aliyuncs.com/compatible-mode/v1',
    models: ['qwen-plus', 'qwen-flash', 'qwen-max'],
  },
  custom: {
    label: 'Custom OpenAI-compatible',
    defaultUrl: '',
    models: [],
  },
};
