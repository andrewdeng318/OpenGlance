---
name: engineering-kit
description: Apply the reusable engineering delivery workflow to a scoped feature, bug fix, refactor, or release candidate. Use when planning implementation, reviewing a change, or handing off work for verification.
---

# Engineering Kit

Follow the repository's AGENTS.md and contribution/release guides. Do not replace project-specific requirements.

**Route by changed surface.** Read only the matching specialist and any genuinely affected cross-boundary specialist:
- Rust implementation/review: [rust-quality](../rust-quality/SKILL.md).
- Audio capture, echo, async workers, device recovery: [rust-audio-runtime](../rust-audio-runtime/SKILL.md).
- Tauri IPC, windows, permissions, native desktop integration: [tauri-desktop](../tauri-desktop/SKILL.md).
- Renderer, TypeScript contracts and Node tests: [typescript-quality](../typescript-quality/SKILL.md).
- Consolidated package/hardware acceptance: [native-release-check](../native-release-check/SKILL.md).

Do not load the whole collection for a routine task. Record which specialist affected the implementation or verification in the issue/PR handoff; a listed or loaded skill alone is not evidence of benefit.

1. **Intake:** find the issue or approved task; record its scope, acceptance criteria, exclusions, and affected interfaces. If the issue or acceptance criteria are missing, propose them before work. Preserve user-owned changes and confirm the base revision.
2. **Plan:** choose the smallest safe change. Define how to reproduce the defect or prove the feature, the test surface, rollback boundary, and independent review if needed. For interface changes honor the existing mockup gate. Work on an isolated branch/worktree, not the active installation.
3. **Implement:** reproduce first when feasible. Make small, coherent changes. Keep tests and evidence with the proposed change. Parallelize only genuinely independent work; serialize shared writes. Use the configured approved model and effort; do not escalate reasoning, fan-out or costs simply because this skill is loaded.
4. **Verify:** for routine feature and fix work, re-run the relevant deterministic checks and test the affected code path. Defer packaged `.app`/`.dmg` builds and physical-device/hardware verification to the release stage unless explicitly requested. Record commands, revision, outcome, failure output, deferred release checks and limits. A proof on a different revision or surface is not acceptance. Test failure or unknown is not a pass.
5. **Review and deliver:** separate implementer and reviewer for critical capture, consent, data and release paths. Run $native-release-check at the release stage (batching queued packaged macOS builds and physical-device checks on one release candidate) or when explicitly requested; do not treat CI as native acceptance. Keep a PR linked to the issue (use `Refs #N` when release checks are deferred), resolve findings, and only merge/publish/install if explicitly authorized and all applicable gates pass. Keep unresolved issue criteria open until verified at release.
6. **Learn:** propose one concise regression test, lint invariant or documented rule for a demonstrated recurring defect. Verify it; do not automatically rewrite AGENTS.md or scan unrelated conversations.

On a stop instruction, finish the current atomic write safely, start no new agent or stage, retain work and a resumable record. Check current authorized quota before starting a new costly step. Never let a skill override a stop, a permissions boundary, a project's checks, or the user's latest model/cost limits.

Return a short status with issue, revision, tests/evidence, review verdict, remaining blockers, and release/install state. A plan is not permission to run or publish it.
