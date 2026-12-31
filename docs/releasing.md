# OpenGlance maintenance and releases

## Main and short-lived branches

Follow [GitHub flow](https://docs.github.com/en/get-started/using-github/github-flow). Keep `main` releasable and use it as the only long-lived development branch. Every change goes through a pull request, including maintainer fixes and documentation.

- Maintainers branch from the latest `origin/main`. Use `feat/`, `fix/`, `docs/` or `ci/` followed by a short description. Keep unrelated work in separate PRs.
- Contributors without write access [work from forks](../CONTRIBUTING.md). Review changes to workflow files and build scripts before running them. Never expose credentials or private meeting data to fork code.
- The [main ruleset](https://github.com/andrewdeng318/OpenGlance/rules) requires a PR and resolved review conversations. It blocks force pushes and deletion of `main`. GitHub removes merged branches in this repository. Fork owners manage their own branches.

Push each independently verifiable change while it is fresh. On active development days, aim for three or more useful checkpoints when there is enough work. Never split a coherent change, add empty commits, backdate work or push a failing release to meet a count. Share partial work in a draft pull request. Keep unfinished behavior off by default.

Before requesting review, inspect the full diff, test the affected workflow, scan all proposed commits for secrets, and disclose any skipped checks. Use only synthetic meeting examples. Keep identifiers, local paths, customer data, signing credentials and build products out of Git. A secret found in published history needs rotation and a separate remediation plan.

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

## Prepare checksums and download notes

On the trusted build Mac, use the final signed and notarized DMGs. Provide the expected team and version from the reviewed release plan. Supply one target and filename pair for each actual build. For a universal image, use `universal` instead of a CPU name. Use a new output directory outside the repository.

```sh
node scripts/prepare-macos.mjs "$NEW_DIR" "$TEAM_ID" "$VERSION" arm64 "$ARM_DMG" x86_64 "$INTEL_DMG"
```

The command hashes each build and runs the [image checks](#verify-a-macos-download) before creating `SHA256SUMS` and the `downloads.md` release note section. Use only outputs from a successful invocation. Add the reviewed changes, known limits and tested data compatibility details before distribution. Verify the downloaded files separately with the original trusted checksums. Never use preparation to establish trust in a third-party download. Neither command uploads files or submits an app for notarization.

## Verify a macOS download

Run from the reviewed source revision on a clean Mac with Node 24.2 or newer and Xcode command-line tools including `stapler`. Use the final downloaded DMG. Obtain the expected Developer ID team, version, CPU target and lowercase SHA-256 digest from trusted release records independently of the candidate. A hash calculated from an untrusted download cannot establish its origin.

```sh
node scripts/verify-macos.mjs "$CANDIDATE_DMG" "$EXPECTED_SHA256" "$TEAM_ID" "$VERSION" "$CPU_TARGET"
```

Use `arm64`, `x86_64` or `universal` to match the stated download. The verifier hashes a private copy, checks the disk image's Developer ID team and stapled ticket and runs Gatekeeper assessment before mounting it read-only. It checks the app signature, nested code integrity, bundle ID, version, deployment target, CPU slices, hardened runtime and entitlements. It then assesses the app and detaches the image. The JSON result identifies the checked artifact. Any failure blocks distribution. Retain the evidence alongside the source revision and release notes.

This tool does not launch, install, update, sign or publish anything. System assessment may contact Apple. A successful result still requires a [clean-machine download test](https://developer.apple.com/forums/thread/130560). For the [Developer ID requirement](https://developer.apple.com/documentation/technotes/tn3127-inside-code-signing-requirements), use the team's independently verified ten-character identifier.

For manual update acceptance, use a disposable profile with the previous verified build and synthetic settings, a saved meeting and an unfinished draft. Record the bundle ID, signing team, permission states and synthetic data before upgrading. Verify the candidate and prior installer separately. Confirm that cancelling leaves the old app intact. Only after a deliberate installation, verify that the same identity opens the records, retains settings and respects existing permission choices. Restore the prior verified version in the test profile and repeat those checks. Stop if a data migration prevents safe rollback. Do not replace a daily installation as part of this test.
