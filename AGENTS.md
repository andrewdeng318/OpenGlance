# Repository Guidelines

## Issue-first delivery

- Before any feature, fix, design, documentation or maintenance work, find the matching open GitHub issue or file one. Check the [roadmap](ROADMAP.md), linked PRs and acceptance criteria. Keep the change within the agreed scope. Propose new ideas in separate issues for prioritization.
- Link the issue in the PR. Update the corresponding ROADMAP.md entry and any affected guide in the same change. Use the issue to track progress, review findings and remaining checks.
- Before closing an issue, reconcile its acceptance checklist with the evidence. Link the PR and documentation, state what passed and what remains unverified, and distinguish merged code from a verified local build or published release. Keep incomplete issues open. Follow [the contribution guide](CONTRIBUTING.md).

## Engineering Kit

For feature, fix, or code-review work, use the [Engineering Kit](.agents/skills/engineering-kit/SKILL.md) and only the specialists that own the affected surface. Record the selected skill, its concrete check or decision, source revision and actual result in the issue/PR handoff. A skill merely being installed is not evidence of usage.

Perform scoped automated checks and required review for each change; batch packaged-app and physical-device evidence at release unless earlier verification is explicitly requested. Keep issues with deferred checks open. See the [engineering guide](docs/engineering-kit/README.md). This workflow does not authorize resuming paused work, publishing releases, or adding dependency/tooling changes outside an approved task.

## Repository standards

- Write new code, comments, and documentation in English.
- Keep implementations minimal, modular, and free of secrets, local paths, personal hostnames, or meeting transcripts.
- **Platform scope**: Target macOS 13.0+ first; isolate OS-specific code under `src-tauri/src/platform/` behind clean traits so Windows support can be added later.
- **UI design gate**: Complete and approve the UI mockup before writing application UI code.
- **Single-build rule**: After building and verifying a new packaged `.app` or `.dmg`, remove the previous packaged build artifact so only the latest verified build remains (do not delete user data or external model files).
- **Commits**: Use concise Conventional Commits without AI attribution trailers.
