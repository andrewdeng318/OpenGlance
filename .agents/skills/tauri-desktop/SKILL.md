---
name: tauri-desktop
description: Design, implement or review OpenGlance Tauri 2 command/event IPC, windows/overlay, capability permissions, native app boundaries or packaging settings. Use when TS and Rust cross the desktop boundary.
---

# Tauri desktop

Read the current Tauri config, capability files, command registration, callers and relevant platform adapter. OpenGlance uses a Vite/TypeScript renderer, not React. Preserve macOS 13+ and isolate OS-specific behavior in platform modules.

- Make IPC an explicit typed contract: map argument names and serde output to TypeScript, validate input in Rust, return actionable structured errors, and treat renderer input as untrusted. Check the command allowlist and capability scope for the intended window. Do not widen permissions, weaken CSP or add shell access as a workaround.
- Match command lifetimes to real windows and sessions. Register each event listener once, dispose on teardown/reload, guard stale async responses, and separate durable settings from transient UI state. Test primary window and overlay lifecycle, shortcuts and recovery.
- Keep credential access in the native boundary, using existing Keychain handling. Never expose keys in logs, DOM, telemetry or fixtures. Preserve consent and local-only behavior; external destinations remain explicit.
- Respect the UI mockup gate; don't replace the framework or introduce new dependencies unnecessarily. Test IPC success/failure shape and UI behavior using the existing Node tests and Rust tests. For future native desktop regression use the official WebdriverIO Tauri service in an isolated test-only build, without enabling test plugins/embedded driver in distributed builds.
- Release-only: verify exact artifact identity, macOS signing/entitlements and rollback using native-release-check. A mock renderer or dev process cannot establish packaged-app behavior or system audio permission acceptance.

References: [RTAS routing approach](https://github.com/the-long-ride/rtas), [Tauri v2 IPC](https://v2.tauri.app/develop/calling-rust/), [Capabilities](https://v2.tauri.app/security/capabilities/), [Desktop WebDriver](https://v2.tauri.app/develop/tests/webdriver/). Inspect official docs for the project's installed version before adopting changes.
