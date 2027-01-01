# OpenGlance maintenance and releases

## Main and short-lived branches

Follow [GitHub flow](https://docs.github.com/en/get-started/using-github/github-flow). Keep `main` releasable and use it as the only long-lived development branch. Every change goes through a pull request, including maintainer fixes and documentation.

- Maintainers branch from the latest `origin/main`. Use `feat/`, `fix/`, `docs/` or `ci/` followed by a short description. Keep unrelated work in separate PRs.
- Contributors without write access [work from forks](../CONTRIBUTING.md). Review changes to workflow files and build scripts before running them. Never expose credentials or private meeting data to fork code.
- The [main ruleset](https://github.com/andrewdeng318/OpenGlance/rules) requires a PR and resolved review conversations. It blocks force pushes and deletion of `main`. GitHub removes merged branches in this repository. Fork owners manage their own branches.

Push each independently verifiable change while it is fresh. On active development days, aim for three or more useful checkpoints when there is enough work. Never split a coherent change, add empty commits, backdate work or push a failing release to meet a count. Share partial work in a draft pull request. Keep unfinished behavior off by default.

Before requesting review, inspect the full diff, test the affected workflow, scan all proposed commits for secrets, and disclose any skipped checks. Use only synthetic meeting examples. Keep identifiers, local paths, customer data, signing credentials and build products out of Git. A secret found in published history needs rotation and a separate remediation plan.

## Engineering Kit

Use the [repository-local Engineering Kit](engineering-kit/README.md) to route each actual implementation and review task. Review findings and test evidence are recorded with the exact revision. For native acceptance, use the existing release checklist and the fail-closed evidence reconciliation in native-release-check. Do not require a new packaged local build for every routine PR; queued physical checks are performed together for the candidate. CI development bundles do not replace physical acceptance.

## Merge decisions

A maintainer reviews each external contribution. With a single maintainer, the ruleset has no universal approval count. The following checks are maintainer responsibilities.

- Verify the proposed revision. For documentation, check syntax, references and consistency. For code, run the relevant tests and builds. Recheck affected behavior when the diff changes.
- Require an independent review for capture, consent, data handling or release credentials. Record the outcome in the PR. Leave the PR open until that review is complete.
- Resolve outstanding feedback and check the final diff against `main` before merging.

Preserve useful commits with a merge commit. Squash only noisy fixups. Avoid rewriting shared history. Revert a faulty change with a new pull request.

## Release checklist

Refresh all five README versions together when the product overview, setup or main workflow changes. Replace affected screenshots with examples using fictional data in English and Chinese. Keep smaller changes and individual fixes in the release notes.

Review the release queue weekly. Ship when ready. A merged pull request changes source code. A signed installer and release notes are separate deliverables.

1. Pick a reviewed main commit. Prepare one version change across `package.json`, `src-tauri/tauri.conf.json`, `src-tauri/Cargo.toml` and the application entry in `src-tauri/Cargo.lock`. Use patch versions for compatible fixes and minor versions for feature sets. Mark incompatible behavior explicitly while the project is pre-1.0.
2. Test a clean checkout with pinned dependencies. Run the frontend build, Node tests, Rust tests and native checks on macOS. Verify the production bundle on a Mac. Use synthetic sessions to check permission failures, recording and pause, overlay recovery, save and reopen, local-only scope and update from the previous build. Preserve the bundle ID and data. Check rollback before replacing an active installation.
3. Record the source SHA, OS and CPU, minimum supported system, dependency versions, test evidence and limitations. Verify the identity and entitlements. For public macOS distribution, require signing, notarization and Gatekeeper validation for the actual download. Do not distribute local development signatures. Missing credentials or paid steps block distribution until separately authorized.
4. After approval, tag the tested commit with an annotated `vX.Y.Z-rc.1` for a pre-release or `vX.Y.Z` for stable. Never move an existing tag. Draft the GitHub release from that tag. Use [generated notes](https://docs.github.com/en/repositories/releasing-projects-on-github/automatically-generated-release-notes) and edit them to include upgrade steps, privacy changes, known issues and rollback instructions. Attach the exact verified assets and SHA-256 checksums. Download, verify and smoke-test the candidate before publication.
5. If a shipped version needs a hotfix and main has moved ahead, branch from the affected tag, apply the smallest fix, retest, and publish a new patch version. Port the fix back to main. Keep a `release/x.y` branch only while maintaining that line. This adapts the [VS Code release process](https://github.com/microsoft/vscode/wiki/Release-Process) to a single supported line.

The desktop workflow checks a development bundle without access to publishing credentials. It does not create releases, replace installations or grant capture permissions.
