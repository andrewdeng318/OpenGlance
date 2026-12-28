# OpenGlance

A lightweight, local-first desktop AI meeting assistant built with **Tauri 2 + Rust** and a web frontend.

## Goals

- **Small footprint**: Keep the desktop shell slim by connecting to local or bring-your-own speech, translation, and LLM services instead of bundling large model weights.
- **macOS-first stealth overlay**: Non-activating, click-through floating window excluded from screen sharing (`NSWindowSharingNone`).
- **Dual-channel audio capture**: Microphone input plus macOS system audio via `ScreenCaptureKit` with current-process audio exclusion to avoid capturing local TTS playback.
- **Portable session archive**: Structured JSON session history with optional Markdown export and user-selected folder sync (e.g., Google Drive desktop mount).

## Planned Stack

- **Desktop shell & native layer**: Tauri 2 + Rust (`edition = "2024"`)
- **macOS native APIs**: `objc2-app-kit` (`NSWindowSharingNone`), `screencapturekit` (system audio, macOS 13+), `cpal` (microphone)
- **STT / translation / LLM**: Configurable local HTTP services (Whisper, Ollama, TTS) and optional BYOK cloud endpoints
- **UI**: Web frontend (designed before implementation; see `AGENTS.md`)

## Status

Initial repository setup. See [docs/architecture.md](docs/architecture.md) for the phased roadmap and design constraints.

## Local Prerequisites

- macOS 13.0+ with Xcode Command Line Tools
- Rust 1.92+ and Cargo
- Node.js and pnpm

## License

MIT — see [LICENSE](LICENSE).
