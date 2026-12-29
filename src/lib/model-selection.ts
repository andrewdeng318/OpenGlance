import type { CloudProvider, LlmDestination, Settings } from './types';

// Draft IDs stay in memory. A provider's examples are never a routing decision.
export function switchProvider(s: Settings, provider: CloudProvider, drafts: Map<CloudProvider, string>) {
  drafts.set(s.cloudProvider, s.cloudModel);
  s.cloudProvider = provider;
  s.cloudModel = drafts.get(provider) ?? '';
  s.cloudDisclosureAccepted = false;
}

export function searchReason(local: LlmDestination | undefined, tr: (zh: string, en: string) => string) {
  if (!local) return tr('仅显示原文 · 已关闭“保存回答”', 'Excerpts only · Save answers is off');
  if (local.isCloud || !local.configured) {
    return tr('仅显示原文 · 请配置本机模型，不会转发到云端', 'Excerpts only · Configure a local model. No cloud fallback.');
  }
  return '';
}
