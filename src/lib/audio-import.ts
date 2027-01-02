import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import type { ArchiveOutcome } from './types';

export interface AudioSource {
  id: string;
  name: string;
  durationMs: number;
  captions?: { candidate: Candidate; names: AudioApproval['names']; startedAt?: string };
}
interface SpeechRequest { endpoint: string; model: string; separateSpeakers: boolean }
interface Turn { startMs: number; endMs: number; text: string; cluster: number | null }
export interface Candidate { id: string; turns: Turn[] }
export interface AudioApproval {
  id: string;
  revision: string;
  startedAt: string;
  seriesId: string | null;
  title: string;
  names: Record<number, string>;
}

export function localMinute(instant: string) {
  const date = new Date(instant);
  return new Date(date.getTime() - date.getTimezoneOffset() * 60000).toISOString().slice(0,16);
}

// The picker shows whole minutes. An unchanged value must also retain the original
// seconds, fractional part and offset during the repeated hour at the end of DST.
export function meetingStart(value: string, original?: string) {
  return original && localMinute(original) === value ? original : new Date(value).toISOString();
}

// A cluster has meaning only within this candidate, and is never an identity by itself.
export function assignSpeaker(candidate: Candidate, names: AudioApproval['names'], index: number, name: string, wholeGroup: boolean) {
  const turn = candidate.turns[index];
  if (!turn) throw new Error('stale');
  const result = { ...names };
  candidate.turns.forEach((item, i) => {
    if (i !== index && !(wholeGroup && turn.cluster !== null && turn.cluster === item.cluster)) return;
    if (name.trim()) result[i] = name.trim();
    else delete result[i];
  });
  return result;
}

export const audioImport = {
  choose: () => invoke<AudioSource | null>('choose_audio'),
  transcribe: (id: string, request: SpeechRequest) =>
    invoke<Candidate>('transcribe_audio', { id, request }),
  progress: (cb: (data: { id: string; percent: number }) => void) =>
    listen<{ id: string; percent: number }>('audio-import-progress', event => cb(event.payload)),
  cancel: (id: string) => invoke<void>('discard_audio', { id, cancelOnly: true }),
  discard: (id: string) => invoke<void>('discard_audio', { id, cancelOnly: false }),
  preview: (id: string, revision: string, index: number) =>
    invoke<ArrayBuffer>('preview_turn', { id, revision, index }),
  save: (approval: AudioApproval) => invoke<ArchiveOutcome>('save_audio_transcript', { approval }),
};
