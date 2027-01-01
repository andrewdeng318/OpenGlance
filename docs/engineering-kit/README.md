# Engineering Kit: OpenGlance development workflow

This repository-local workflow is promoted from the validated pilot under [#234](https://github.com/andrewdeng318/OpenGlance/issues/234). Its normal development entrypoint is AGENTS.md. Maintain the Kit through reviewed short-lived documentation branches, not a divergent product branch. The existing [AGENTS.md](../../AGENTS.md), [contribution rules](../../CONTRIBUTING.md), [release checks](../releasing.md), and [audio validation](../audio-validation.md) remain authoritative. No global plugin, hook, provider credentials, CI change, automatic PR merge, or application deployment is introduced by this workflow.

In a Codex session rooted at this repository, invoke `$engineering-kit` with a scoped issue and `$native-release-check` for a native candidate. Repository skill support follows the [Codex skills documentation](https://developers.openai.com/codex/skills). Verify discovery in the actual client before treating the skill as installed.

Pilot check (2026-12-31): Codex CLI 0.177.3 app-server `skills/list` discovered both skills as enabled with repo scope in an isolated metadata-only session. No model turn was run. Verify discovery again in the target project/client when promoting this pilot.

The common workflow is intake → plan → implement → relevant tests → independent review → actual delivery verification → learning. Each stage hands off the issue, exact SHA, accepted scope, evidence, and remaining risks. A short read-only investigation does not need to run the full release workflow.

Routine feature and fix PRs verify with automated checks and required review only. Packaged `.app`/`.dmg` builds and physical-device/hardware checks are batched into the consolidated release stage via `$native-release-check` on a single release candidate SHA, unless explicitly requested earlier. Keep issues with deferred release checks open until that release pass verifies them.

## Specialist routes (v0.3 adoption)

| Change surface | Skill | Evidence to capture |
| --- | --- | --- |
| Rust domain logic, errors, ownership | [rust-quality](../../.agents/skills/rust-quality/SKILL.md) | scoped Rust regression and lint delta |
| Capture, concurrency, device recovery | [rust-audio-runtime](../../.agents/skills/rust-audio-runtime/SKILL.md) | synthetic regression and deferred real-device evidence |
| IPC, overlay, native windows and permission scopes | [tauri-desktop](../../.agents/skills/tauri-desktop/SKILL.md) | typed contract, error case, window lifecycle |
| Vite/TypeScript renderer | [typescript-quality](../../.agents/skills/typescript-quality/SKILL.md) | typecheck, existing Node tests, build if relevant |

Use the root entry point and only the matching specialist(s). This is original, compact guidance informed by public repository and official documentation links, including the pinned BeautifulRust rules in rust-quality; no third-party installer, hook, package, linter config or source code is imported. The repository's existing package/lockfiles and CI remain intact. WebdriverIO is a potential local desktop test layer, not an installed capability or substitute for hardware acceptance.

The December 31 pilot was genuinely used: exact-candidate offline Rust verification passed 174 tests (5 ignored), separate review passed, and an isolated package launched. The gate remained blocked at 3 of 7 because real physical capture evidence was missing. The original trial branch is retained as history. This adoption branch is based on current main and makes the six skills available to normal contributors after its PR is merged. See [adoption validation](adoption-20270101.md) for actual scoped checks; new specialties need continuing real-task evidence. Do not run synthetic agent turns solely to inflate skill-use counts.

Validation (2027-01-01): all six skill manifests passed the local skill validator, all twenty local Markdown references resolved, and Codex CLI 0.177.3 returned all six enabled with repo scope from a metadata-only isolated app-server. The nine native gate tests passed and replay of the unchanged historical isolated report remained blocked at 3/7. No model turn, product build or hardware test was run for this documentation upgrade.

## First pilot: #112 audio echo

The issue [#112](https://github.com/andrewdeng318/OpenGlance/issues/112) is open for release-stage live physical verification. The existing [PR #116](https://github.com/andrewdeng318/OpenGlance/pull/116) reports 174 Rust tests passing, 5 ignored; a later independent rerun recorded automated and code-review passes in `pilot-112-evidence-20261231.json`, while packaged-app and hardware checks remain deferred to release. The candidate is distinct from the previously reported local RC16.

Run the deterministic gate from the repository root:

```sh
python3 -B .agents/skills/native-release-check/scripts/test_gate.py
python3 -B .agents/skills/native-release-check/scripts/gate.py --plan docs/engineering-kit/pilot-112-plan.json --report docs/engineering-kit/pilot-112-evidence.json
```

The historical dry-run report is expected to be blocked. Use a new dated report for real validation rather than changing the historical snapshot to green. A native test must use an authorized isolated candidate and private synthetic call, preserve the daily application and rollback, and record the exact artifact plus permission states, cue counts, recovery and failure behavior. A separate reviewer checks that evidence. Keep raw audio, application data and local identifiers off GitHub. Do not close #112 before the hardware criteria pass.

The deterministic gate checks input consistency, not the truth of a claimed observation. CI and physical tests still need to produce the linked evidence. Passing the gate is not an authorization to merge, install or publish.

## Reuse

After a second project successfully uses the same evidence format, extract the shared entrypoint and gate into a versioned company plugin/marketplace; keep each project's surface-specific instructions and tests in that project. No upstream code has been copied; the concept is inspired by [pstack](https://github.com/cursor/plugins/tree/main/pstack) and [Cursor Team Kit](https://github.com/cursor/plugins/tree/main/cursor-team-kit).
