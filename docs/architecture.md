# Architecture & Roadmap

## Why Tauri 2 + Rust

Tauri 2 + Rust provides a lightweight alternative to Electron for native macOS audio capture, Keychain credential isolation, and low-overhead overlay management while keeping web UI iteration fast.

Reference patterns:
- `NSPanel` with non-activating floating level and `CanJoinAllSpaces | FullScreenAuxiliary | IgnoresCycle` behavior.
- Best-effort `NSWindowSharingNone` (`NSWindowSharingType(0)`) request, surfacing actual API error and explicit UI limitations rather than claiming guaranteed invisibility.
- Main-thread check with async reply channels for AppKit operations (never blindly blocking the main thread on a synchronous dispatch wait).
- On macOS 14.2 and later, a private Core Audio process tap feeds a tap-only aggregate device. The worker reads mono Float32 at the input rate and resamples to 16 kHz for transcription. The real-time callback writes to a bounded ring. Exclusion of the current process fails closed if its audio object cannot be resolved.
- On older supported systems, ScreenCaptureKit delivers audio only at 48 kHz. The persisted `screen_capture_kit` setting selects native audio on both paths. The OS version determines the path before capture begins. A failed tap never triggers a request for wider access.
- User-configurable virtual loopback device (e.g., BlackHole) when Screen Recording / system audio capture is unavailable or declined.
- `build.rs` Swift library search path verified in a clean environment (CLT-only and full Xcode).

## Non-Guarantees & Product Honesty

- **Screen-share exclusion is best-effort**: Starting with macOS 15.4+, `NSWindowSharingNone` does not reliably block modern `ScreenCaptureKit`-based capture across all clients. Even when `set_content_protected(true)` returns `Ok(())`, the UI must display `"Exclusion requested"` with a caveat — never `"Verified hidden"`.
- **Screen Recording permission != window stealth**: System audio, microphone and snapshot permissions are independent on recent macOS versions. Window content protection is a separate mechanism.
- **Process audio exclusion != zero echo**: Excluding the current process does not stop speaker-to-microphone acoustic feedback, external players, or WebKit helper processes.
- **Local write != cloud sync**: Writing to a Google Drive / iCloud Drive folder confirms only local filesystem write success, not remote upload completion.

## Data Flow & Security Boundaries

Every processing stage is modeled and disclosed separately:

```text
Microphone / System Audio
          ↓
         STT (local or configured cloud)
          ↓
Transcript / Translation
          ↓
   Question / Context
          ↓
         LLM (local or configured cloud)
          ↓
    Answer / TTS
          ↓
   Archive / Export
```

Core rules:

- **Local-first default**: Default mode is unconfigured or Local Only (loopback endpoints). LAN endpoints are flagged explicitly; local outages never silently fall back to cloud services.
- **Cloud mode completeness**: Cloud mode must specify STT as well as LLM. Hybrid mode must disclose exactly what transcript/context text leaves the device before first cloud call.
- **Credential isolation**: API keys live in macOS Keychain via Rust, scoped per provider **and** target origin. Switching providers or custom endpoints immediately decouples prior credentials. Saved keys are never returned to the WebView (only status metadata such as `configured` / `error`).
- **HTTP & redirect safety**: Cloud endpoints require HTTPS by default. Rust executes authenticated requests and blocks cross-origin redirects carrying Authorization headers.
- **IPC & WebView hardening**: Separate Tauri capabilities for Preferences vs. Overlay windows; strict CSP; render model output as plain text or sanitized Markdown (no raw HTML injection).
- **Redacted logging**: Exclude API keys, Authorization headers, raw audio, transcripts, and full prompts/responses from logs and error messages by default.
- **Click-through recovery**: Entering click-through requires an active recovery mechanism (visible menu bar control or verified native global shortcut). If global shortcut registration fails, block entering an unrecoverable state. Separate **Show/Hide**, **Resume Interaction**, and **Emergency Stop**.

## Decoupled State Model & Audio Pipeline

Replace single boolean flags with independent state machines and stable IDs (`sessionId`, `segmentId`, `questionId`, `answerId`, `requestId`, `schemaVersion`):

- **Session**: `idle -> starting -> active -> paused -> stopping -> ended`
- **Audio channel** (per source: `microphone`, `system_audio`): `unavailable | starting | active | muted | no_signal | disconnected | failed`
- **AI request**: `idle | queued | streaming | completed | cancelled | timeout | failed`
- **Archive**: `unsaved | saving | saved | partial_failure | failed`

Real-time audio rules:

- Never perform blocking network I/O, disk writes, or frequent UI IPC inside audio capture callbacks.
- Keep PCM processing and resampling inside Rust using bounded queues with explicit drop counters, backpressure warnings, and recovery behavior.
- Emit only low-frequency level meters and state transitions to the WebView.
- Preserve separate channel timestamps and labels (`Microphone`, `System Audio`) until true diarization exists — do not invent participant names.

## Storage & Archive Model

- Default internal archive lives in the OS app data directory (not `~/Documents`, which may silently sync via iCloud Drive).
- Versioned JSON is the canonical session record; Markdown is an optional export format.
- Require at least one valid storage/export option when saving, support per-session deletion and discard-on-end, and report exact partial failures (e.g., local write succeeded while mirror copy failed).

## Tradeoffs & Constraints

- **Private API flag**: `macOSPrivateApi: true` enables transparent overlay features but targets direct DMG distribution rather than the Mac App Store.
- **Signing & notarization**: Direct DMG distribution still requires Developer ID signing, Hardened Runtime, audio entitlements, notarization, and Gatekeeper checks. Fixed Bundle ID and signing identity are required for consistent TCC behavior.
- **Compile times & disk cache**: First full Debug build and Release LTO builds take minutes, and `target/` can grow to multiple GB. Incremental Rust builds stay fast, and frontend changes hot-reload in seconds.
- **No bundled models**: Whisper and LLM runtimes stay external/configurable so the installer remains small (single-digit MB target).

## Licensing & Open-Core Boundary

- **Repository core (MIT)**: The desktop shell, floating overlay, dual-channel audio pipeline, local Whisper/Ollama/TTS integration, BYOK cloud connectors, and local JSON/Markdown archive stay under the standard [MIT License](../LICENSE) to maximize trust, adoption, and community reach.
- **Brand separation**: Product name and logo are governed by [TRADEMARKS.md](../TRADEMARKS.md), preventing confusing re-uploads while keeping code reuse friction-free.
- **Contribution terms**: Lightweight inbound terms in [CONTRIBUTING.md](../CONTRIBUTING.md) preserve the maintainer's ability to offer optional commercial editions or hosted services without heavy CLA tooling.
- **Future commercial boundary**: Any future paid features (e.g., managed cloud transcription/inference, team collaboration, automated CRM/workflow connectors, hosted sync) should live in separate packages or private repositories with clean interfaces so the MIT core remains independently buildable and usable.

## Phased Plan

1. **Phase 0 — Repository & architecture (done)**
   - Initialize standalone GitHub repo, ignore rules, and guidelines.
2. **Phase 0.5 — Native macOS spike & Architecture review (current)**
   - Run standalone macOS probe (`spikes/macos-capture-check/`) on the target macOS version.
   - Resolve review P0/P1 findings in docs and design prototype.
3. **Phase 1 — UI design preview & approval**
   - Approve revised onboarding, permissions, audio devices, data-flow disclosure, click-through recovery, overlay/pill states, light/dark modes, EN/ZH, contrast, and keyboard/VoiceOver semantics.
4. **Phase 2 — Minimal macOS native core (Tauri 2 + Rust)**
   - Floating `NSPanel` overlay (best-effort `NSWindowSharingNone`, non-activating drag, click-through with verified recovery).
   - Real permission probing (granted, denied, restricted, restart-required, mid-session revocation, single-channel fallback) with System Settings guidance.
   - Dual-channel Rust audio pipeline (native playback + `cpal` + optional loopback) with bounded queues, timestamps, and device hot-plug handling.
   - Benchmark cold/warm compile times, final `.app` / `.dmg` size, and 2-hour memory/drift stability.
5. **Phase 3 — Local AI, BYOK & session archive**
   - Connect configurable local Whisper, translation, Ollama/BYOK answer streaming, and optional TTS playback.
   - Keychain credential isolation, HTTPS/origin checks, cancellation, and partial-answer retention.
   - Persist versioned session JSON in app data directory with optional Markdown export and mirror directory status.
6. **Phase 4 — Hardening & future Windows backend**
   - Complete release acceptance matrix and add `platform/windows/` behind the same Rust traits.

## Phase 2+ Acceptance Matrix

| Area | Minimum Verification |
|---|---|
| macOS versions | 13, 14, 15.4+, and current supported release |
| Capture clients | Zoom, Teams, browser Meet, macOS screen recording (full display and single window) |
| Windowing | Full-screen Spaces, multi-display, display unplug, click-through recovery, follow-up IME input |
| Permissions | First prompt, denied, restricted, mid-session revocation, app relaunch |
| Audio | Dual channel, single channel, Bluetooth route change, device swap, no-signal, sleep/wake |
| Endurance | 2+ hour continuous session (memory, CPU, clock drift, bounded queue drops) |
| Distribution | Clean-machine launch of signed & notarized DMG/app (TCC and Gatekeeper) |
| Accessibility | VoiceOver, keyboard-only navigation, Reduce Transparency, Increase Contrast, text zoom |
