# Meeting workflows and product gaps

Start with one series of related conversations. A person preparing for the next meeting should be able to find a decision, see what changed and pick up an unfinished commitment without selecting each past meeting again.

The [meeting series guide](meeting-series.md) covers existing workflows. Use the [public roadmap](../ROADMAP.md) and its linked issues for priorities, scope and current status. The scenarios below describe user outcomes and acceptance examples for contributors, including workflows already present in the source tree. A linked pull request may cover only part of the work. Check its status before starting a related change. Product references illustrate a workflow. The acceptance criteria are specific to OpenGlance.

## Find decisions and follow through

| Workflow | How to check it | Related work and references |
| --- | --- | --- |
| Search and ask across a series | Ask which meeting changed a date. Open its source note and exclude a same-titled meeting from a different series. Show the selected evidence and destination before making a request. | [Search foundation](https://github.com/andrewdeng318/OpenGlance/pull/11) · [Granola folder chat](https://www.granola.ai/updates/say-hello-to-team-folders) |
| Track commitments | Show one action with all its references, an explicit owner and due date when known, and a reason when blocked. Carry only unfinished work forward. Let the user review a follow-up draft without sending it. | [Action tracking foundation](https://github.com/andrewdeng318/OpenGlance/pull/12) · [Fellow action items](https://help.fellow.ai/en/articles/4144380-action-item-page) |
| Prepare the next agenda | Compare with the previous approval, distinguish backfilled evidence from new decisions and show open questions. Let the user choose individual source-linked items for this meeting's agenda. | [Brief changes](https://github.com/andrewdeng318/OpenGlance/pull/14) · [Fellow meeting briefs](https://help.fellow.ai/en/articles/9773836-meeting-briefs) |
| Show live bilingual captions | Keep the original turn and an optional translation together when speakers switch languages. Transcription must continue if translation stalls. | [Notta bilingual transcription](https://www.notta.ai/en/features/bilingual-transcription) · [Real-time translation](https://support.notta.ai/hc/en-us/articles/58936409945243-Use-Real-Time-Translation-with-Bot-Free-Recording) |
| Distinguish speakers | Label two people sharing the same audio channel separately. Allow corrections. Never assign an action based solely on an inferred speaker. | [Otter speaker identification](https://help.otter.ai/hc/en-us/articles/21665587209367-Speaker-Identification-Overview) |

## Make context easier to reuse

| Workflow | How to check it | Reference |
| --- | --- | --- |
| Reconcile similar claims | Suggest a merge for equivalent wording. Show incompatible dates or amounts side by side with their sources. Preserve the previous decision until the user resolves the conflict. | [Granola folder chat](https://www.granola.ai/updates/say-hello-to-team-folders) |
| Suggest a series from the calendar | With opt-in access, explain a suggested match. Wait for confirmation before loading any context. Never start recording from a calendar match. | [Granola calendar](https://www.granola.ai/integrations/google-calendar) |
| Remember project vocabulary | Correct a name or acronym once and reuse it for later transcription in that series. Keep a separate customer's terminology unchanged. | [Otter vocabulary](https://otter.ai/features) |
| Cite materials during a meeting | Use [Next question](live-catch-up.md#match-a-follow-up-to-the-conversation) to compare the latest caption with an attached excerpt. Verify its line reference and per-meeting exclusions. Type [a different topic](live-catch-up.md#search-attached-materials) to compare up to three attached passages independently of the caption. For a model-generated answer from reviewed passages, use [project material questions](meeting-series.md#ask-your-materials). | [Fireflies Sales Assist](https://guide.fireflies.ai/articles/7857491198-sales-assist-how-to-use-live-assist-for-sales-teams-during-customer-calls) |
| Give agents read-only access | Grant access to the approved brief of one series. Exclude raw transcripts, audio, screenshots, private drafts and credentials. Verify that revocation stops the next query. | [Granola MCP](https://docs.granola.ai/help-center/sharing/integrations/mcp) |
| Export to Notion | Review the destination and sanitized notes before export. Exporting edited notes again should update the same record. | [Granola integrations](https://docs.granola.ai/help-center/integrations-api-it-admin-guide) |
| Import and retranscribe audio | Import an existing recording locally, review the transcript and associate it with a series. Keep the last approved text available when trying another model. | [Meetily audio import](https://meetily.ai/blog/meetily-v0-3-0-import-audio-retranscribe) |

## P2 — Specialized workflows

- **Interview practice profiles.** Keep materials, practice questions and feedback for each role separate. Compare [Final Round AI goals](https://docs.finalroundai.com/docs/core-concepts/goals-sessions-library).
- **Team spaces.** Share a series brief with a read-only member while keeping its sources private. Revoke access and verify that further reads fail. Compare [Granola spaces and folders](https://docs.granola.ai/help-center/sharing/folders/spaces-and-folders).

## Available in the source tree

- [Meeting templates and saved reviews](https://github.com/andrewdeng318/OpenGlance/pull/1) provide the starting point for individual calls. The [series workspace](https://github.com/andrewdeng318/OpenGlance/pull/7) groups related meetings. [Focused follow-ups](https://github.com/andrewdeng318/OpenGlance/pull/8) keep current decisions in view while revisiting unresolved items from one meeting. Users can also link a meeting without bringing in its history.
- [Live catch-up](live-catch-up.md) summarizes a time range of the current meeting. [Topic lookup](live-catch-up.md#find-an-earlier-statement) searches earlier speech on this device. Neither command reads prior meetings.

## Candidate and verification

Use a short synthetic workflow for each feature and run the relevant project checks. Keep hardware checks and [release verification](releasing.md) distinct from the feature backlog. The current bilingual and pause checks used controlled audio. Live microphone behavior still needs confirmation.

- [x] **Reduce premature replies.** The candidate filters exact conversation checks, waits on selected fragment cues and joins at most one same-capture fragment. Verify both languages, expired fragments, pauses, manual requests and duplicate delivery. This is a heuristic. More nuanced turn completion and recovery controls remain open. Compare [Final Round AI](https://docs.finalroundai.com/docs/core-concepts/turn-gate).
- [x] **Navigate from notes to evidence.** The candidate links model-supplied references in eligible JSON reviews to the corresponding transcript rows. Verify keyboard navigation, missing or stale references and scope isolation. Link validity does not establish factual support. Compare [Granola](https://docs.granola.ai/help-center/taking-notes/ai-enhanced-notes).
- [ ] **Validate on hardware.** Check bilingual and interrupted speech, input-device switches, permissions after upgrade, overlay recovery, manual override and deletion with controlled test audio. Report real latency and failure rates separately from synthetic checks.

## What belongs to a series

A series is a user-defined collection with a stable ID. A recurring team meeting, intermittent customer discussions and a two-part workshop all use the same mechanism. A template controls how to assist during one call. It never determines series membership. A live catch-up covers a time interval in one meeting and never defines the series scope.

- **Organize once.** Let the user assign older meetings in bulk, select a series at the start of a new meeting or keep it standalone. A matching title, customer name or calendar entry may suggest a series but cannot attach one. Selecting a series for the next meeting requires no individual history selection.
- **Keep the whole history.** Preserve the original records and a navigable source for each decision, action and disagreement. The index covers all members. If a source lacks a usable review, show it as pending or unavailable. Never label partial coverage complete.
- **Keep the prompt bounded.** Derive a compact brief from current decisions, open work and unresolved questions across the series. Older evidence remains retrievable. Do not concatenate every transcript, silently drop older meetings, or carry consent across sessions. Association alone must not inject content into a prompt.
- **Update deliberately.** Show the proposed changes when a meeting is saved. Applying them is idempotent. Recompute affected claims after edits, removals or reassignment. Importing an older meeting must not overwrite a newer confirmed decision merely because the import happened later. Only the explicitly selected series may supply evidence.

## Series acceptance examples

Create three series with 24 irregular project calls across multiple quarters, seven weekly meetings and two workshops. Include meetings with identical titles across series and different titles within one series. Resume the project with one selection. Its oldest open commitment must remain visible. Save one follow-up and add one previously unassigned historical meeting. The series counts become 26, seven and two. Check the oldest source, a new citation and the absence of cross-series results. Repeat with enough meetings to exceed one model request. The example counts are fixtures, never product limits.


Given ten meetings for one account and an unrelated weekly meeting, choose the ten once. A pilot discussed as one team, then three, then confirmed as two must show two as the current decision. The same delivery commitment mentioned three times must appear once with all sources. Two incompatible retention periods must remain unresolved. Opening meeting eleven should require one series selection and no transcript upload.

When meeting eleven closes a task and changes the confirmed scope to three teams, preview both changes. Skipping the update leaves the current brief intact. Applying the update twice must produce one revision. A follow-up on meeting nine can revisit its open questions without replacing newer decisions. Removing a source must make affected claims unavailable until reviewed. No selection or access should carry over between customers.
