# OpenGlance roadmap

OpenGlance helps people follow a live conversation, check what was decided and start the next meeting with the right context. The first priority is a reliable recording that stays under the user's control.

[Project board](https://github.com/users/andrewdeng318/projects/5/views/1) · [Open issues](https://github.com/andrewdeng318/OpenGlance/issues?q=is%3Aissue%20is%3Aopen) · [Core workflows (P0)](https://github.com/andrewdeng318/OpenGlance/issues?q=is%3Aissue%20is%3Aopen%20label%3AP0) · [Improvements (P1)](https://github.com/andrewdeng318/OpenGlance/issues?q=is%3Aissue%20is%3Aopen%20label%3AP1) · [Milestones](https://github.com/andrewdeng318/OpenGlance/milestones) · [Releases](https://github.com/andrewdeng318/OpenGlance/releases)


## Engineering workflow

[#234](https://github.com/andrewdeng318/OpenGlance/issues/234) · Adopt the [repository-local Engineering Kit](docs/engineering-kit/README.md) and scoped Rust, Tauri and TypeScript quality checks. Main remains the only long-lived product-development branch; review and merge Kit updates through short-lived documentation branches. Native acceptance still requires exact-candidate evidence.

## Where to start

Try a call with synthetic audio on a Mac. Can you record both sides without sharing a screen, switch headsets without losing the conversation, and find the saved notes after the call? The capture work below should make each step predictable. [Report hardware results #42](https://github.com/andrewdeng318/OpenGlance/issues/42) with the macOS version, device type and observed behavior. Leave out recordings and identifying information.

## Verification in progress

- **[Bilingual recovery #42](docs/audio-validation.md)** The default microphone follows macOS input changes. A named microphone stays pinned. Two generated tracks isolate local and remote speech. A physical headset switch and a post-update check are still needed.

- **[Native system audio #31](https://github.com/andrewdeng318/OpenGlance/issues/31)** The [audio guide](docs/guide.md#system-audio-on-macos) explains the macOS 14.2+ tap, legacy capture and how to verify them. Synthetic tests cover permission failure and playback recovery. The screen-access-off test call still needs hardware evidence.

- **[Cross-source deduplication #112](https://github.com/andrewdeng318/OpenGlance/issues/112)** Combines conservative waveform-domain echo suppression before speech recognition with overlapping cross-source text deduplication before turns enter the overlay, archive, captions, or speaker hints, while preserving single-source automatic-answer filtering. Each dual-source capture owns a bounded, timestamped system-audio reference; whole-utterance suppression applies only when echo reduction is strong and every residual block stays below VAD, while uncertain residuals, loud double-talk, dropped frames, dictation diverts, and stream gaps pass through to preserve user speech. Raw audio tracks stay untouched. A live dual-source call with speakers still needs hardware verification.

## Call reminders

[#86](https://github.com/andrewdeng318/OpenGlance/issues/86) · [Keep speaker labels through one meeting](docs/guide.md#live-speakers) on macOS 14 or later. Provisional numbers stay out of the archive until confirmed, and macOS 13 or a missing local model keeps the normal transcript. [#43](https://github.com/andrewdeng318/OpenGlance/issues/43) covers review on a shared input.

[#180](https://github.com/andrewdeng318/OpenGlance/issues/180) · [Find who spoke about a topic](docs/live-catch-up.md#find-who-spoke-about-a-topic) in the current call or [one saved transcript](docs/guide.md#search-this-transcript). Group matching turns by confirmed label and check a recent quote for each. [#211](https://github.com/andrewdeng318/OpenGlance/issues/211) includes turn shares, question counts and a citation for the latest possible missed reply per speaker.

[#194](https://github.com/andrewdeng318/OpenGlance/issues/194) · [Find local commands](docs/live-catch-up.md#find-local-commands) with `/help` or `/帮助` in a live, paused or saved meeting. Read examples without sending or saving a question.

[#191](https://github.com/andrewdeng318/OpenGlance/issues/191) · [Catch up locally](docs/live-catch-up.md#catch-up-locally) on the last few minutes of a call or [review the closing discussion](docs/guide.md#search-this-transcript) in a saved meeting. Use `/wrapup last:5m` for time-stamped quotes without a model.

[#196](https://github.com/andrewdeng318/OpenGlance/issues/196) · [Check the response to a request](docs/live-catch-up.md#find-follow-up-requests) with separate citations during a meeting or in a saved transcript. A direct refusal can answer a question without assigning work.

[#189](https://github.com/andrewdeng318/OpenGlance/issues/189) · [Find spoken follow-up requests](docs/live-catch-up.md#find-follow-up-requests) by speaker or topic during a call or [in a saved transcript](docs/guide.md#search-this-transcript). Keep them separate from offers to do the work.

[#176](https://github.com/andrewdeng318/OpenGlance/issues/176) · [Find risks and objections](docs/live-catch-up.md#find-risks-and-objections) in a live or [saved meeting](docs/guide.md#search-this-transcript). Use `/risks` to check a customer concern by speaker and topic even after a hint expires.

[#167](https://github.com/andrewdeng318/OpenGlance/issues/167) · [Wrap up a call](docs/live-catch-up.md#wrap-up-a-call) or [check a saved meeting](docs/guide.md#search-this-transcript) with `/wrapup`. Review cited decisions, offers, risks and possibly unanswered questions together on this device.

[#160](https://github.com/andrewdeng318/OpenGlance/issues/160) · [Check spoken decisions](docs/live-catch-up.md#check-spoken-decisions) in the current call or [a saved transcript](docs/guide.md#search-this-transcript). Use `/decisions` to check possible agreements by speaker or topic against the original words.

[#157](https://github.com/andrewdeng318/OpenGlance/issues/157) · [Check spoken commitments](docs/live-catch-up.md#check-spoken-commitments) by topic or confirmed speaker in the current call or [a saved meeting](docs/guide.md#search-this-transcript). Use `/promises` to verify the original words locally before creating tasks. [Open actions #172](https://github.com/andrewdeng318/OpenGlance/issues/172) includes these offers from the last five minutes alongside spoken task cues.

[#173](https://github.com/andrewdeng318/OpenGlance/issues/173) · [Find a question and its reply](docs/live-catch-up.md#find-a-question-and-its-reply) in a live or [saved meeting](docs/guide.md#search-this-transcript). Use `/replies` to check both sources, even across two brief pauses.

[#185](https://github.com/andrewdeng318/OpenGlance/issues/185) · [Find a question split across captions](docs/live-catch-up.md#find-a-question-and-its-reply) in a call or [saved transcript](docs/guide.md#search-this-transcript). Check the original sources and the reply. [#202](https://github.com/andrewdeng318/OpenGlance/issues/202) also matches a topic between two pauses and keeps three separate citations. The same reply clears the opt-in question hint.

[#162](https://github.com/andrewdeng318/OpenGlance/issues/162) · [Check for missed questions](docs/live-catch-up.md#check-for-missed-questions) with `/unanswered` in a live or [saved meeting](docs/guide.md#search-this-transcript). The same reply check also filters opt-in question hints. Use `/questions` for the unfiltered search.

[#155](https://github.com/andrewdeng318/OpenGlance/issues/155) · [Review earlier questions](docs/live-catch-up.md#review-earlier-questions) during the call or in [one saved transcript](docs/guide.md#search-this-transcript). Use `/questions` alone or narrow by speaker and topic. Check the original turns to see which questions still need an answer.

[#150](https://github.com/andrewdeng318/OpenGlance/issues/150) · Filter [live](docs/live-catch-up.md#find-an-earlier-statement) and [saved](docs/guide.md#search-this-transcript) transcript searches by a confirmed speaker label. Review their last three statements or narrow by topic while keeping original references.

[#158](https://github.com/andrewdeng318/OpenGlance/issues/158) · Keep [saved meeting reviews](docs/guide.md#meeting-review) stable across reads when multiple turns have confirmed speaker labels. Changed labels still invalidate the source.

[#141](https://github.com/andrewdeng318/OpenGlance/issues/141) · [Find an earlier statement](docs/live-catch-up.md#find-an-earlier-statement) with `/recall`. Compare matching turns with their offsets and confirmed speaker names or channels, using only the current call. [Search the saved transcript #144](docs/guide.md#search-this-transcript) from the same meeting’s review without sending text to a model. [#145](https://github.com/andrewdeng318/OpenGlance/issues/145) adds original turn numbers to Markdown search results, recaps and transcript-based answers.

[#140](https://github.com/andrewdeng318/OpenGlance/issues/140) · [Search attached materials during a call](docs/live-catch-up.md#search-attached-materials) with `/find`. Compare up to three local excerpts with their titles and line numbers, even when the transcript is off.

[#152](https://github.com/andrewdeng318/OpenGlance/issues/152) · [Match bilingual hints](docs/live-catch-up.md#opt-in-proactive-hints) about pilots, launches and budgets to an attached decision or open question with the original quotes in each language.

[#133](https://github.com/andrewdeng318/OpenGlance/issues/133) · [Match a follow-up to the conversation](docs/live-catch-up.md#match-a-follow-up-to-the-conversation) using the latest included caption and a locally matched excerpt with its attached title and line number. Common topics match across English and Chinese.

[#38](https://github.com/andrewdeng318/OpenGlance/issues/38) · [Use the in-call shortcuts](docs/live-catch-up.md) for a five-minute recap, a suggested question or open actions with separate call and project excerpts.

[#87](https://github.com/andrewdeng318/OpenGlance/issues/87) · [Opt-in live hints](docs/live-catch-up.md#opt-in-proactive-hints) for possible contradictions against approved decision lines, objections and open questions. Off by default per meeting, local rule matching only, with dismiss, 5-minute snooze, disable, and immediate clear on scope or transcript changes. Never calls a model, speaks, posts, or modifies the brief.

[Prepare a meeting #32](https://github.com/andrewdeng318/OpenGlance/issues/32) and [protect a recording #33](https://github.com/andrewdeng318/OpenGlance/issues/33) share one [opt-in setting](docs/guide.md#call-reminders). A local activity check offers a choice at each end of a call. Recording and saving always require a user action. See the issues for verification and supported apps.

## Meeting preparation and record ownership

[#88](https://github.com/andrewdeng318/OpenGlance/issues/88) · [Upcoming meeting brief](docs/meeting-series.md#prepare-from-calendar). Match project names locally with explicit choice on ambiguity, show bounded attendee display names locally, inspect dated approved decisions/commitments with verified citations, and edit or dismiss a private suggested agenda without auto-attaching, joining, recording, or uploading. Live macOS EventKit verification stays batched for release.

[#44](https://github.com/andrewdeng318/OpenGlance/issues/44) · [Prepare from Calendar](docs/meeting-series.md#prepare-from-calendar) with an on-demand event picker, a checked joining link and a separate recording action.

[#37](https://github.com/andrewdeng318/OpenGlance/issues/37) · [Prepare from a meeting title](docs/meeting-series.md#choose-what-the-next-meeting-needs). Confirm a suggested project, inspect dated changes and open a citation when needed.

[#36](https://github.com/andrewdeng318/OpenGlance/issues/36) · [Review a saved recap](docs/meeting-series.md#review-a-saved-recap) before applying changes to a project brief. Disputed updates require explicit selection.

[#34](https://github.com/andrewdeng318/OpenGlance/issues/34) · [Prepare the next meeting](docs/meeting-series.md#organize-existing-meetings-once) with the approved brief and selected materials. Open a flagged record to prepare missing notes.

[#52](https://github.com/andrewdeng318/OpenGlance/issues/52) · [Correct an assignment](docs/meeting-series.md#correct-a-meeting-assignment) without deleting the local record. Permanent deletion stays in the archive.

[#81](https://github.com/andrewdeng318/OpenGlance/issues/81) · [Record a voice note](docs/guide.md#voice-notes) outside a meeting. Search the text, keep audio locally, and attach the reviewed words to one project only.

### Follow-ups

[#46](https://github.com/andrewdeng318/OpenGlance/issues/46) · [Track commitments](docs/meeting-series.md#track-commitments) with linked evidence and a local follow-up draft. Closing an action excludes its linked mentions from the next meeting without hiding a later request.

## Context sharing

[Manual cloud approval #41](docs/guide.md#manual-cloud-approval) can remember one reviewed pack revision for one endpoint and model. Reuse is optional and never enables automatic answers.

## Project sources

[Synced cloud files #50](docs/project-sources.md#synced-cloud-files) · Select a single locally synced file from Google Drive, OneDrive or SharePoint. Approve changes before reuse and revoke the project copy independently.

[#40](https://github.com/andrewdeng318/OpenGlance/issues/40) · [Preview one Notion page](docs/project-sources.md#notion) with read-only access. Recheck and approve changes on demand.

[#39](https://github.com/andrewdeng318/OpenGlance/issues/39) · [Link a Markdown note](docs/project-sources.md#obsidian-and-markdown), review new versions and remove the project copy without editing the original.

## Reviewed exports

[#47](https://github.com/andrewdeng318/OpenGlance/issues/47) · [Export reviewed notes to Notion](docs/guide.md#export-reviewed-notes-to-notion) with a separate single-use write confirmation and one dedicated destination paragraph.

## Planned outcomes

Each link opens a public issue with a user scenario, acceptance criteria and data boundaries. GitHub Issues holds the current status. Milestones group proposed work and may change. Check Releases for what has shipped.

| Milestone | What a user should be able to do | Related issues |
| --- | --- | --- |
| [v0.2.0 · Validation](https://github.com/andrewdeng318/OpenGlance/milestone/1) | Keep captions and recording working across language and device changes. | [Verify bilingual audio on hardware #42](https://github.com/andrewdeng318/OpenGlance/issues/42) |
| [v0.3.0 · Smart Meeting](https://github.com/andrewdeng318/OpenGlance/milestone/2) | Start or finish a call with one prompt and keep a recoverable recording. | [Audio-only capture #31](https://github.com/andrewdeng318/OpenGlance/issues/31) · [Call detection #32](https://github.com/andrewdeng318/OpenGlance/issues/32) · [Safe stop #33](https://github.com/andrewdeng318/OpenGlance/issues/33) |
| [v0.4.0 · Project Memory](https://github.com/andrewdeng318/OpenGlance/milestone/3) | Bring a project into the next meeting, ask what changed and inspect the evidence. | [Project selection #34](https://github.com/andrewdeng318/OpenGlance/issues/34) · [Cross-source answers #35](https://github.com/andrewdeng318/OpenGlance/issues/35) · [Review updates #36](https://github.com/andrewdeng318/OpenGlance/issues/36) · [Meeting prep #37](https://github.com/andrewdeng318/OpenGlance/issues/37) |
| [v0.4.0 · User control](https://github.com/andrewdeng318/OpenGlance/milestone/3) | See which model receives each source and control what stays in a project. | [Consent #41](https://github.com/andrewdeng318/OpenGlance/issues/41) · [Remove or move a meeting #52](https://github.com/andrewdeng318/OpenGlance/issues/52) · [Model discovery #53](https://github.com/andrewdeng318/OpenGlance/issues/53) |
| [v0.5.0 · Knowledge Hub](https://github.com/andrewdeng318/OpenGlance/milestone/4) | Select reference material and review source changes before reuse. | [Obsidian #39](https://github.com/andrewdeng318/OpenGlance/issues/39) · [Notion read access #40](https://github.com/andrewdeng318/OpenGlance/issues/40) · [Cloud files #50](https://github.com/andrewdeng318/OpenGlance/issues/50) |
| [v0.6.0 · AI Copilot](https://github.com/andrewdeng318/OpenGlance/milestone/5) | Catch up during a call and follow commitments across meetings. | [In-call assistance #38](https://github.com/andrewdeng318/OpenGlance/issues/38) · [Speakers #43](https://github.com/andrewdeng318/OpenGlance/issues/43) · [Follow-ups #46](https://github.com/andrewdeng318/OpenGlance/issues/46) · [Overlay recovery #54](https://github.com/andrewdeng318/OpenGlance/issues/54) |
| [v0.6.0 · Meeting setup](https://github.com/andrewdeng318/OpenGlance/milestone/5) | Prepare with the right contacts, meeting link and summary format. | [Calendar #44](https://github.com/andrewdeng318/OpenGlance/issues/44) · [Contacts #45](https://github.com/andrewdeng318/OpenGlance/issues/45) · [Templates #51](https://github.com/andrewdeng318/OpenGlance/issues/51) |
| [v0.7.0 · Agent Integration](https://github.com/andrewdeng318/OpenGlance/milestone/6) | Choose which approved information to share with another tool and revoke access later. | [Notion export #47](https://github.com/andrewdeng318/OpenGlance/issues/47) · [Read-only MCP #48](https://github.com/andrewdeng318/OpenGlance/issues/48) · [Local tools and webhooks #49](https://github.com/andrewdeng318/OpenGlance/issues/49) |

### Model choice

- [DeepSeek and Qwen #101](https://github.com/andrewdeng318/OpenGlance/issues/101) · [Choose a hosted text provider](docs/guide.md#deepseek-and-qwen-answers) independently of speech recognition. [Verify the proposed destination #105](https://github.com/andrewdeng318/OpenGlance/issues/105) before confirming.

[Model discovery #53](https://github.com/andrewdeng318/OpenGlance/issues/53) keeps custom IDs separate by provider and explains local excerpt mode. See [Select a model](docs/guide.md#select-a-model).

For v1.0, the aim is a stable installation and upgrade path, dependable capture and clear user documentation. Longer-term ideas include cross-device sync, shared team spaces, enterprise controls and role-specific interview practice. These ideas have no assigned release.

## Project defaults

[#51](https://github.com/andrewdeng318/OpenGlance/issues/51) · [Set recap headings and a glossary](docs/meeting-series.md#project-recap-headings-and-glossary) for later meetings. Keep the original speech in saved transcripts.

## Project questions

- **[Automatic evidence #84](https://github.com/andrewdeng318/OpenGlance/issues/84)** [Find and verify passages](docs/meeting-series.md#compare-meeting-notes-and-files) with project terms, pinned selections, exclusions and revision-linked citations.

- **[Cross-source answers #35](https://github.com/andrewdeng318/OpenGlance/issues/35)** [Compare meeting notes and files](docs/meeting-series.md#compare-meeting-notes-and-files) using selected excerpts, dated meetings and approved file revisions. [Material overviews #30](https://github.com/andrewdeng318/OpenGlance/pull/30) also support general questions about files.

## Contacts

[#45](https://github.com/andrewdeng318/OpenGlance/issues/45) · [Review project aliases](docs/meeting-series.md#project-contacts) against approved references. Links stay local to one project and can be removed without modifying meeting records.

## How to read progress

Follow the [board](https://github.com/users/andrewdeng318/projects/5/views/1) from Backlog to Ready, In progress, In review and Done. Use [open issues](https://github.com/andrewdeng318/OpenGlance/issues?q=is%3Aissue%20is%3Aopen) to find remaining work, [pull requests](https://github.com/andrewdeng318/OpenGlance/pulls) for reviews and [completed issues](https://github.com/andrewdeng318/OpenGlance/issues?q=is%3Aissue%20is%3Aclosed%20reason%3Acompleted) for accepted outcomes. Each issue records its checks, limitations and implementation links. Look at the linked guide for current behavior. Only [published releases](https://github.com/andrewdeng318/OpenGlance/releases) describe distributed versions.

### During a conversation

[#80](https://github.com/andrewdeng318/OpenGlance/issues/80) · [Dictate a question](docs/guide.md#dictate-a-question) in the overlay or project Q&A. Review the local transcript before sending. Cancel preserves the existing draft.

[#85](https://github.com/andrewdeng318/OpenGlance/issues/85) · [Take private notes and mark moments](docs/guide.md#private-meeting-notes). Revisit a turn and choose personal additions to a local recap preview.

[#83](https://github.com/andrewdeng318/OpenGlance/issues/83) · [Recover unfinished meeting drafts](docs/guide.md#recover-unfinished-drafts) after an unexpected exit with retention-scoped atomic checkpoints, gap indicators, and local-only preview/recover/discard controls.

[#82](https://github.com/andrewdeng318/OpenGlance/issues/82) · [Replay meeting audio](docs/guide.md#replay-meeting-audio) from a turn or recap citation. Keep a recording only when explicitly selected and delete it independently of the text.

[#54](https://github.com/andrewdeng318/OpenGlance/issues/54) · [Interrupted questions and overlay recovery](docs/guide.md#automatic-answers). A short hesitation keeps the question open. A delayed caption cannot repeat the same manual question during the echo window.

### Window & settings usability

[#108](https://github.com/andrewdeng318/OpenGlance/issues/108) · [Compact setup and segmented Audio & AI settings](docs/guide.md#compact-setup-and-audio--ai-settings). First-run setup opens at `740 × 540` with four Audio & AI substeps; daily Settings opens at `880 × 590` with three keyboard-accessible segments, a sticky Save footer, wrapped 2×2 data-flow URLs, and consent redirect on save.

## Local agent access

[Local tools #49](docs/guide.md#local-automation) share the grant for CLI and JSON reads. Metadata is the default. A signed, one-time review notification to a loopback receiver is optional.

The [read-only MCP resource](docs/guide.md#local-agent-access) (#48) exposes one reviewed project brief with source numbers. Replacing or revoking a key affects the next request on an open client.

## Product website

[Bilingual product website #120](website/README.md) · Static Chinese/English site in `website/index.html` deployed on Vercel (`https://openglance.zczy318.com`) presenting OpenGlance as a local-first AI meeting assistant with project syncs, client calls, technical reviews, and interview practice/follow-ups as built-in templates. Reuses `docs/brand/` and `docs/screenshots/`, uses synthetic demo text with no microphone or model calls, and separates source status from pending PRs (`#119`) and signed releases (`#98`).

## Contribute

1. Find or open an issue and check existing PRs before starting. Describe a missing use case in a [feature request](https://github.com/andrewdeng318/OpenGlance/issues/new?template=feature.yml).
2. Discuss the proposed behavior on the issue. For a visual change, share a mockup using fictional data before implementation. Keep the decision, its rationale and a reproducible example accessible to everyone on GitHub. No private workspace is required.
3. Follow the [contribution guide](CONTRIBUTING.md). When a requirement is met, update its entry here with the outcome and a link to the change. Update the affected guide and record the verification result on the issue. Link partial work with `Refs #N`. Use `Closes #N` only when merging to the default branch will satisfy the issue, including any required hardware validation.

See the [meeting workflow examples](docs/competitive-gaps.md) for additional acceptance scenarios. Keep personal information, private links, meeting content and credentials out of issues and screenshots.
