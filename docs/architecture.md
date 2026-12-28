# Architecture & Roadmap

## Why Tauri 2 + Rust

Evaluating active open-source AI meeting assistants shows Tauri 2 + Rust is the most proven lightweight alternative to Electron for native audio capture and screen-share exclusion, while keeping web UI iteration fast.

Reference patterns:
- `NSWindowSharingNone` (`NSWindowSharingType(0)`) with non-activating floating levels and `CanJoinAllSpaces | FullScreenAuxiliary | IgnoresCycle` behavior.
- Main-thread AppKit dispatch wrapper with a timeout guard to prevent deadlocks.
- `ScreenCaptureKit` system audio capture at 48 kHz resampled to 16 kHz mono, with `set_excludes_current_process_audio(true)` to prevent TTS feedback loops.
- Optional virtual loopback fallback (e.g., BlackHole) when Screen Recording permission is unavailable.
- `build.rs` Swift library search path configuration so macOS builds work with Xcode Command Line Tools alone.

## Tradeoffs & Constraints

- **Private API flag**: `macOSPrivateApi: true` enables transparent overlay features but targets direct DMG distribution rather than the Mac App Store.
- **Compile times & disk cache**: First full Debug build and Release LTO builds take minutes, and `target/` can grow to multiple GB. Incremental Rust builds stay fast, and frontend changes hot-reload in seconds.
- **No bundled models**: Whisper and LLM runtimes stay external/configurable so the installer remains small (single-digit MB target).

## Phased Plan

1. **Phase 0 — Repository & architecture (current)**
   - Initialize standalone GitHub repo, ignore rules, and guidelines.
2. **Phase 1 — UI design preview**
   - Produce and approve the overlay and settings design (light and dark modes, waiting/streaming/failed answer states).
3. **Phase 2 — Minimal macOS native core (Tauri 2 + Rust)**
   - Stealth overlay (`NSWindowSharingNone`, non-activating drag, click-through toggle).
   - Permission checks (`Screen Recording`, `Microphone`) with System Settings deep links.
   - Dual-channel audio capture (`ScreenCaptureKit` + `cpal`) normalized to 16 kHz mono.
   - Benchmark cold/warm compile times and final `.app` / `.dmg` size.
4. **Phase 3 — Local AI & session archive**
   - Connect configurable local Whisper, translation, Ollama/BYOK answer streaming, and optional TTS playback.
   - Persist versioned session JSON locally and sync Markdown/JSON archives to a user-selected directory (e.g., Google Drive desktop mount).
5. **Phase 4 — Hardening & future Windows backend**
   - Test multi-display, sleep/wake recovery, and long meetings.
   - Add `platform/windows/` behind the same Rust traits.
