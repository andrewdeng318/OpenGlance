export function esc(str: string): string {
  return String(str)
    .replaceAll('&', '&amp;')
    .replaceAll('<', '&lt;')
    .replaceAll('>', '&gt;')
    .replaceAll('"', '&quot;')
    .replaceAll("'", '&#39;');
}

/**
 * Renders model output safely as plain DOM nodes plus fenced code blocks.
 * Never parses or injects raw HTML from model responses.
 */
export function renderSafeMarkdown(container: HTMLElement, text: string): void {
  container.textContent = '';
  const parts = text.split(/(```[\s\S]*?```)/g);
  for (const part of parts) {
    if (part.startsWith('```') && part.endsWith('```') && part.length >= 6) {
      const inner = part.slice(3, -3);
      const nl = inner.indexOf('\n');
      const codeBody = nl >= 0 && /^[a-zA-Z0-9_+-]+$/.test(inner.slice(0, nl).trim())
        ? inner.slice(nl + 1)
        : inner;
      const pre = document.createElement('pre');
      pre.className = 'code-card';
      const code = document.createElement('code');
      code.textContent = codeBody.replace(/\n$/, '');
      pre.appendChild(code);
      container.appendChild(pre);
    } else if (part.length > 0) {
      const span = document.createElement('div');
      span.className = 'answer-content';
      span.textContent = part;
      container.appendChild(span);
    }
  }
}

export function applyAppearance(pref: 'system' | 'dark' | 'light'): void {
  const target = pref === 'system'
    ? (window.matchMedia('(prefers-color-scheme: light)').matches ? 'light' : 'dark')
    : pref;
  document.documentElement.setAttribute('data-theme', target);
}
