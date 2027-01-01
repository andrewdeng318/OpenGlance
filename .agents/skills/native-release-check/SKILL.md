---
name: native-release-check
description: Reconcile evidence for an exact native desktop release candidate, especially physical audio capture, permission, device-switch and packaging changes. Use to decide whether an issue can pass native acceptance; never substitute CI for physical-device checks.
---

# Native release check

Run this gate at the consolidated **release** stage (batching queued packaged-app and hardware items on a single release candidate SHA), not on every individual feature or fix PR, unless explicitly requested earlier. Use a read-only evidence reconciliation by default. The user may separately authorize building or testing a candidate. Do not install over the daily app, merge, close an issue, publish or alter device permissions just by invoking this skill.

- Read the linked issue checklist, relevant repository guide and exact commit. Identify the proposed SHA separately from the installed app and any public tag.
- Before testing, freeze a plan with one row per required criterion, naming the lowest sufficient surface (`automated`, `review`, `packaged_app`, `hardware`). Use synthetic data; preserve the previous known-good release and user data.
- Record observations for the same SHA, including actual command/result or manual observation, evidence location, checks not run, and reviewer role. For packaged-app/hardware passes include the exact previously identified artifact SHA-256. Independent review requires a reviewer different from the implementer.
- Run the check script with the plan and evidence report; examples and instructions are in [the pilot guide](../../../docs/engineering-kit/README.md). If source or artifact identity differs, leave the affected check pending. Never fill missing evidence with inference. A report from the implementer is historical evidence, not a new independent pass.
- For OpenGlance audio, follow [the existing hardware checklist](../../../docs/audio-validation.md). #112 also requires remote-only speaker echo, distinguishable near/remote simultaneous speech, microphone-only and pause/resume controls. Record expected vs observed cue counts, recovery time and permission states, without sharing actual meeting audio or transcripts. A browser renderer or synthetic Rust test cannot establish live capture.
- For desktop UI smoke tests, prefer existing native checks and, where separately adopted, the [official Tauri WebdriverIO service](https://v2.tauri.app/develop/tests/webdriver/) on an isolated test-only build. Keep embedded WebDriver and mock IPC plugins out of release builds. A mock service or automated window test cannot attest to real microphone/system audio capture, OS permission grants, or signing. Record each verification surface separately; no new test dependency, paid driver, or build is installed by this skill.
- Show the gate verdict and each outstanding criterion. A blocked result is useful; do not change the acceptance plan just to make it green. A passing reconciliation does not authorize release.

Run `python3 .agents/skills/native-release-check/scripts/gate.py --plan <plan.json> --report <report.json>` from the repository root. Exit 0 = complete evidence, 1 = blocked, 2 = invalid input.
