# Repository Guidelines

- Write new code, comments, and documentation in English.
- Keep implementations minimal, modular, and free of secrets, local paths, personal hostnames, or meeting transcripts.
- **Platform scope**: Target macOS 13.0+ first; isolate OS-specific code under `src-tauri/src/platform/` behind clean traits so Windows support can be added later.
- **UI design gate**: Complete and approve the UI mockup before writing application UI code.
- **Single-build rule**: After building and verifying a new packaged `.app` or `.dmg`, remove the previous packaged build artifact so only the latest verified build remains (do not delete user data or external model files).
- **Commits**: Use concise Conventional Commits without AI attribution trailers.
