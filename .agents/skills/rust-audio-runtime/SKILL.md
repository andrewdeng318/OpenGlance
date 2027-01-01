---
name: rust-audio-runtime
description: Diagnose or implement OpenGlance audio capture, duplicate transcription, async cancellation, device changes, and realtime Rust/Tokio/CPAL/native audio lifetime. Use on audio and capture regressions, not ordinary Rust API changes.
---

# Rust audio runtime

Read the affected capture path, platform adapter and [hardware checklist](../../../docs/audio-validation.md). Identify input stream ownership, clocks/timestamps, buffer boundaries, session IDs, cancellation and backpressure before changing behavior.

- Keep realtime callbacks bounded: avoid blocking I/O, locks with unbounded waits, UI operations, network calls and avoidable allocation. Relay work to a bounded worker queue using existing architecture. Define what happens under queue saturation and record drop/overflow metrics without content.
- Never hold a blocking lock across `.await`. Own worker handles; cancel and join on stop, drop, device switch or session replacement. Guard stale events using session/generation identity. Verify channel closure, timeout, duplicate starts/stops and errors; do not detach tasks to hide hangs.
- Preserve system and mic channel identity, monotonic timestamps and valid sample format/rate. Do not suppress near speech or silence genuine simultaneous speech merely to remove duplicates. Compare cue counts, ordering and recovery latency; distinguish echo, duplicate delivery and ASR hallucination.
- Add deterministic fixtures for remote-only, near-only, overlapping speech, pause/resume, disconnect/reconnect, permission denial and repeated session start/stop as applicable. Use synthetic data; keep real meeting content local. For #112 follow the frozen acceptance plan, not fabricated observations.
- Run scoped locked offline Rust tests and existing synthetic native checks as applicable. A fixture passing or app launching is not physical capture proof. Use native-release-check for the authorized batch on the exact candidate, including actual device switching and permission states.

References: [production Rust async and Send/Sync skills](https://github.com/po4yka/rust-skills), [Tokio cancellation safety](https://docs.rs/tokio/latest/tokio/macro.select.html), [CPAL](https://github.com/RustAudio/cpal). Verify against locked versions.
