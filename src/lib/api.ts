import { invoke } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import { open } from '@tauri-apps/plugin-dialog';
import type { SeriesQuote } from './series-speech';
import { getCurrentWindow } from '@tauri-apps/api/window';
import type {
  AnswerRecord,
  AppSnapshot,
  ArchiveOutcome,
  AudioDeviceInfo,
  AudioLevels,
  CloudProvider,
  ConnectionTestResult,
  ContextPack,
  ContextPreview,
  CredentialStatus,
  DraftPreview,
  DraftSummary,
  MountedContextMeta,
  PendingSnapshotPreview,
  PermissionReport,
  SaveContextPackInput,
  SaveContextPackResult,
  SessionSummary,
  SavedDetail,
  MeetingReview,
  MeetingStart,
  ReviewAction,
  Settings,
  TranscriptSegment,
} from './types';

export type SpeakerEditAction =
  | { op: 'confirm'; segmentId: string }
  | { op: 'setLabel'; segmentId: string; name: string | null }
  | { op: 'renameGroup'; from: string; to: string }
  | { op: 'split'; segmentId: string; splitAt: number }
  | { op: 'mergePrevious'; segmentId: string };

export interface SpeakerEditResult {
  changed: number;
  segmentId: string | null;
  record: Extract<SavedDetail, { format: 'json' }>['data'] | null;
  markdownError?: string | null;
}

export type CaptionMode = 'auto' | 'chinese' | 'english';
export interface LiveCaption {
  sessionId: string;
  streamId: string;
  segmentId: string;
  translation: string | null;
}

export type SuggestionKind = 'contradiction' | 'objection' | 'open_question';
export interface Suggestion {
  id: string;
  expiresAt: number | null;
  kind: SuggestionKind;
  callRef: string | null;
  callQuote: string | null;
  sourceRef: string | null;
  sourceQuote: string | null;
  uncertain: boolean;
}

export const api = {
  liveSpeaker: (sessionId: string, enabled: boolean | null, segmentId: string | null, number: number | null) =>
    invoke<void>('live_speaker', { sessionId, enabled, segmentId, number }),
  editSpeaker: (sessionId: string, saved: boolean, action: SpeakerEditAction) =>
    invoke<SpeakerEditResult>('edit_speaker', { sessionId, saved, action }),
  setLiveCaptions: (sessionId: string, mode: CaptionMode | null, destinationKey: string, epoch: number) =>
    invoke<string | null>('set_live_captions', {sessionId, mode, destinationKey, epoch}),
  onLiveCaption: (cb: (caption: LiveCaption) => void) =>
    listen<LiveCaption>('live-caption', event => cb(event.payload)),
  getSnapshot: () => invoke<AppSnapshot>('get_snapshot'),
  calendarEvents: (openId: string | null) =>
    invoke<{ id:string; title:string; calendar:string; start:number; end:number; host:string|null; attendees:string[]; attendeeCount:number }[]>('calendar_events',{openId}),
  saveSettings: (settings: Settings) => invoke<AppSnapshot>('save_settings', { settings }),
  setScreenShareExclusion: (exclude: boolean) => invoke<AppSnapshot>('set_screen_share_exclusion', { exclude }),
  revokeManualApproval: () => invoke<AppSnapshot>('revoke_manual_approval'),
  checkPermissions: () => invoke<PermissionReport>('check_permissions'),
  requestScreenPermission: () => invoke<PermissionReport>('request_screen_permission'),
  requestMicPermission: () => invoke<PermissionReport>('request_mic_permission'),
  openSystemSettings: (pane: 'screen_recording' | 'microphone') =>
    invoke<void>('open_system_settings', { pane }),
  listAudioDevices: () => invoke<AudioDeviceInfo[]>('list_audio_devices'),
  getCredentialStatus: (provider: string, url: string) =>
    invoke<CredentialStatus>('get_credential_status', { provider, url }),
  saveApiKey: (provider: string, url: string, secret: string) =>
    invoke<CredentialStatus>('save_api_key', { provider, url, secret }),
  deleteApiKey: (provider: string, url: string) =>
    invoke<CredentialStatus>('delete_api_key', { provider, url }),
  testConnection: (service: string, url: string, provider: CloudProvider | null, isCloud: boolean) =>
    invoke<ConnectionTestResult>('test_connection', { service, url, provider, isCloud }),
  showOverlay: () => invoke<void>('show_overlay'),
  hideOverlay: () => invoke<void>('hide_overlay'),
  setOverlayMode: (mode: 'expanded' | 'pill') => invoke<void>('set_overlay_mode', { mode }),
  setClickThrough: (enabled: boolean) => {
    const rect = document.querySelector('[data-action="click-through"]')?.getBoundingClientRect();
    const area = enabled && rect ? [window.innerWidth - rect.right, rect.top, rect.width, rect.height] : null;
    return invoke<boolean>('set_click_through', { enabled, area });
  },
  openPreferences: () => invoke<void>('open_preferences'),
  setMainWindowMode: (onboarding: boolean) => invoke<void>('set_main_window_mode', { onboarding }),
  chooseMeeting: () => invoke<void>('choose_meeting'),
  answerCallReminder: (id: number, accept: boolean) => invoke<void>('answer_call_reminder', { id, accept }),
  onChooseMeeting: (cb: () => void) => listen('choose-meeting', cb),
  startSession: (request: MeetingStart | null) => invoke<void>('start_session', { request }),
  pauseSession: () => invoke<void>('pause_session'),
  resumeSession: () => invoke<void>('resume_session'),
  endSession: (save: boolean, sessionId: string) => invoke<ArchiveOutcome | null>('end_session', { save, sessionId }),
  askQuestion: (question: string, includeTranscript: boolean, scope: AppSnapshot['questionScope']) =>
    invoke<AnswerRecord>('ask_question', { question, includeTranscript, scope }),
  liveCues: (tasks:boolean, includeTranscript:boolean, scope:AppSnapshot['questionScope']) =>
    invoke<{project:boolean; reference:string; quote:string}[]>('live_cues', {tasks,includeTranscript,scope}),
  liveSuggestions: (includeTranscript: boolean, scope: AppSnapshot['questionScope'], hidden: string[]) =>
    invoke<Suggestion[]>('live_suggestions', { includeTranscript, scope, hidden }),
  captureSnapshot: () => invoke<PendingSnapshotPreview>('capture_snapshot'),
  getPendingSnapshot: () => invoke<PendingSnapshotPreview | null>('get_pending_snapshot'),
  discardPendingSnapshot: () => invoke<void>('discard_pending_snapshot'),
  askSnapshotQuestion: (params: {
    snapshotId: string;
    expectedDestinationKey: string;
    question: string;
    includeTranscript: boolean;
  }) => invoke<AnswerRecord>('ask_snapshot_question', params),
  setAutoAnswer: (enabled: boolean) => invoke<void>('set_auto_answer', { enabled }),
  cancelAiRequest: () => invoke<void>('cancel_ai_request'),
  togglePinAnswer: (answerId: string) => invoke<boolean>('toggle_pin_answer', { answerId }),
  saveCurrentSession: () => invoke<ArchiveOutcome>('save_current_session'),
  listSavedSessions: () => invoke<SessionSummary[]>('list_saved_sessions'),
  listDrafts: () => invoke<DraftSummary[]>('list_drafts'),
  previewDraft: (sessionId: string) => invoke<DraftPreview>('preview_draft', { sessionId }),
  recoverDraft: (sessionId: string) => invoke<ArchiveOutcome>('recover_draft', { sessionId }),
  discardDraft: (sessionId: string) => invoke<boolean>('discard_draft', { sessionId }),
  readSavedSession: (sessionId: string, quote?: SeriesQuote) =>
    invoke<SavedDetail>('read_saved_session', { sessionId, quote }),
  exportMinutes: (sessionId: string, fingerprint: string, revision: string) =>
    invoke<number | null>('export_minutes', { sessionId, fingerprint, revision }),
  exportSubtitles: (sessionId: string, subtitleKey: string, format: 'srt' | 'vtt' | 'txt') =>
    invoke<number | null>('export_subtitles', { sessionId, subtitleKey, format }),
  notionExport: (request: {
    sessionId:string; revision:string; fingerprint:string;
    write:{page:string;block:string;token:string;confirmed:boolean;text:string}|null;
  }) => invoke<string>('notion_export',{request}),
  updateReview: (request: {
    sessionId: string; requestId: string; fingerprint: string; revision: string;
    destinationKey: string; cloudConfirmed: boolean; action: ReviewAction;
  }) => invoke<MeetingReview>('update_review', { request }),
  cancelReview: (sessionId: string, requestId: string) => invoke<void>('cancel_review', { sessionId, requestId }),
  deleteSavedSession: (sessionId: string) => invoke<boolean>('delete_saved_session', { sessionId }),
  listContextPacks: () => invoke<ContextPack[]>('list_context_packs'),
  previewContextPack: (content: string) => invoke<ContextPreview>('preview_context_pack', { content }),
  saveContextPack: (input: SaveContextPackInput) => invoke<SaveContextPackResult>('save_context_pack', { input }),
  deleteContextPack: (id: string) => invoke<ContextPack[]>('delete_context_pack', { id }),
  mountContextPack: (params: {
    packId: string;
    expectedUpdatedAt: string;
    allowAutoAnswer: boolean;
    confirmCloudDestinationKey: string | null;
    reuseManualDestinationKey: string | null;
  }) => invoke<MountedContextMeta>('mount_context_pack', params),
  detachContextPack: () => invoke<void>('detach_context_pack'),
  pickFolder: async (): Promise<string | null> => {
    const res = await open({ directory: true, multiple: false });
    return typeof res === 'string' ? res : null;
  },
  startDragging: () => getCurrentWindow().startDragging(),
  onMeetingQuit: (cb: (sessionId: string) => void): Promise<UnlistenFn> =>
    listen<string>('meeting-quit-requested', (e) => cb(e.payload)),
  onSnapshot: (cb: (snap: AppSnapshot) => void): Promise<UnlistenFn> =>
    listen<AppSnapshot>('app-snapshot', (e) => cb(e.payload)),
  onAudioLevels: (cb: (levels: AudioLevels) => void): Promise<UnlistenFn> =>
    listen<AudioLevels>('audio-levels', (e) => cb(e.payload)),
  onAudioNotice: (cb: (note: { channel: string; message: string }) => void): Promise<UnlistenFn> =>
    listen('audio-notice', (e) => cb(e.payload as { channel: string; message: string })),
  onTranscriptSegment: (cb: (seg: TranscriptSegment, sessionId: string, hint?: number | null, overlap?: boolean) => void): Promise<UnlistenFn> =>
    listen<{ segment: TranscriptSegment; sessionId: string; speakerHint?: number | null; speakerOverlap?: boolean }>('transcript-segment',
      ({ payload }) => cb(payload.segment, payload.sessionId, payload.speakerHint, payload.speakerOverlap)),
  onAiState: (
    cb: (payload: {
      requestId: string;
      answerId: string;
      sessionId?: string | null;
      status: string;
      delta?: string;
      error?: string | null;
      record?: AnswerRecord;
    }) => void
  ): Promise<UnlistenFn> => listen('ai-state', (e) => cb(e.payload as never)),
  onSnapshotPreviewReady: (cb: (payload: { snapshotId: string }) => void): Promise<UnlistenFn> =>
    listen<{ snapshotId: string }>('snapshot-preview-ready', (e) => cb(e.payload)),
  onSnapshotError: (cb: (payload: { message: string }) => void): Promise<UnlistenFn> =>
    listen<{ message: string }>('snapshot-error', (e) => cb(e.payload)),
};
