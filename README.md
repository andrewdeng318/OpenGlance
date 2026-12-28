# OpenGlance

A lightweight, local-first desktop AI meeting assistant built with **Tauri 2 + Rust** and a web frontend. No account or login is required.

## Goals

- **Small footprint**: Keep the desktop shell slim by connecting to local or bring-your-own speech, translation, and LLM services instead of bundling large model weights.
- **macOS-first floating overlay**: Non-activating floating window with optional click-through (paired with a verified recovery path) and best-effort screen-share exclusion (`NSWindowSharingNone`). Actual visibility in screen sharing depends on macOS version and the capturing application — OpenGlance does **not** guarantee invisibility.
- **Dual-channel audio capture**: Explicit user-started capture of Microphone input and System Audio (`ScreenCaptureKit` on macOS 13+, or a user-configured virtual loopback device) with best-effort exclusion of current-process playback.
- **Explicit data flow & local-first defaults**: Local-only processing by default. Optional cloud BYOK and hybrid modes clearly disclose where audio, transcripts, context, and answers are sent, with no silent fallback from local to cloud.
- **Portable session archive**: Versioned JSON session storage in the app data directory, optional Markdown export, and optional user-selected mirror folder (sync status reports local write success only, not remote cloud completion).

## Planned Stack

- **Desktop shell & native layer**: Tauri 2 + Rust (`edition = "2024"`)
- **macOS native APIs**: `objc2-app-kit` (`NSPanel`, `NSWindowSharingNone` best-effort request), `screencapturekit` (system audio, macOS 13+), `cpal` (microphone)
- **STT / translation / LLM**: Configurable local HTTP services (Whisper, Ollama, TTS) and optional BYOK cloud endpoints with Keychain-stored, origin-scoped credentials
- **UI**: Web frontend (design preview must be approved before application UI code; see [AGENTS.md](AGENTS.md))

## Status

Pre-Phase 2 architecture & native validation. See [docs/architecture.md](docs/architecture.md) for the revised architecture, privacy/security boundaries, and phased acceptance matrix.

## Native Verification Spikes

- `spikes/macos-capture-check/`: Zero-dependency Swift probe verifying `NSPanel` flags, `CGWindowList` sharing state, audio device enumeration, and read-only TCC / `ScreenCaptureKit` availability on the host macOS version.

## Local Prerequisites

- macOS 13.0+ with Xcode Command Line Tools (or full Xcode)
- Rust 1.92+ and Cargo
- Node.js and pnpm

## Contributing

Contributions are welcome — see [CONTRIBUTING.md](CONTRIBUTING.md) for guidelines and our lightweight contribution licensing terms.

## License

The OpenGlance core in this repository is licensed under the **MIT License** — see [LICENSE](LICENSE).

- **Open-Core direction**: The desktop core, local-first workflows, and BYOK support remain MIT. Optional future hosted cloud services or commercial Pro extensions may be offered separately under commercial terms.
- **Brand & name**: The **OpenGlance** name and official branding are covered by [TRADEMARKS.md](TRADEMARKS.md) rather than the MIT License.
