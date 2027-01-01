---
name: typescript-quality
description: Implement or review OpenGlance TypeScript/Vite frontend changes, typed IPC contracts, UI state and Node tests. Use for src and tests JavaScript/TypeScript; not React/Next.js migration.
---

# TypeScript quality

Read package.json, tsconfig.json, current Vite config, actual DOM and IPC callers. The desktop renderer uses framework-free TypeScript; preserve it. Respect approved UI mockups and existing CSS and DOM structure.

- Use concrete types and discriminated unions for session/recording/model states. Narrow `unknown` at external boundaries; reject invalid IPC or HTTP payloads. Avoid unsafe assertions, `any`, non-null assertions or duplicate hand-maintained contracts when a shared typed adapter exists.
- Keep state transitions explicit. Make event subscriptions idempotent, clean up listeners/timers and cancel or ignore stale asynchronous actions. Test loading/error/empty/retry, repeated user actions, offline/local-only behavior and out-of-order responses.
- Keep rendering separate from side effects. Don't expose actual meeting text, API keys or local user data in tests and logs.
- Run `pnpm typecheck`, the relevant existing `node --test tests/<name>.test.mjs` or `node --test tests/*.test.mjs`, and `pnpm build` when relevant and installed deps suffice. Keep the lockfile unchanged; missing dependencies must be reported, not installed without need. Preserve existing runners and config. Consider Vitest only for a demonstrated testing gap; no blanket framework or hook migration.
- For a fix, verify a behavior regression that fails before the fix when feasible; no snapshots alone to prove functionality. Native capture and permission checks require the separate exact-candidate release gate.

References: [Node Skills](https://github.com/paldom/node-skills), [TypeScript strictness](https://www.typescriptlang.org/tsconfig/#strict), [Node test runner](https://nodejs.org/api/test.html). Adopt principles, not a new toolchain.
