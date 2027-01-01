import { invoke } from '@tauri-apps/api/core';

export interface SeriesQuote {
  seriesId: string;
  line: number;
  digest: string;
}

interface SpeechHit {
  sessionId: string;
  line: number;
  digest: string;
  excerpt: string;
  speaker: string | null;
  timestamp: string;
  markdown: boolean;
}

export function speechQuery(value: string) {
  return /^\s*(?:transcript|原话|转写)\s*[:：]([\s\S]*)$/i.exec(value)?.[1].trim();
}

export function searchSpeech(seriesId: string, sourceIds: string[], query: string) {
  return invoke<SpeechHit[]>('search_series_speech', { seriesId, sourceIds, query });
}
