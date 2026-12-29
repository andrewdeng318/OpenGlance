# Meeting workflows and product gaps

This backlog distinguishes the desktop candidate in [PR #1](https://github.com/andrewdeng318/OpenGlance/pull/1) from designs and planned work. Use synthetic data for all acceptance checks. Verify capabilities against a tagged build before advertising them.

## P0

- [ ] **Merge past meetings into one series brief.** Design preview available. Select ten saved meetings once. Extract decisions, unfinished work with explicit owners and dates, unresolved questions and source references. Coalesce duplicates, retain superseded decisions for inspection and keep contradictions open. Exclude unrelated meetings even when their titles match. [Fellow](https://help.fellow.ai/en/articles/2477293-fellow-glossary) groups recurring notes and offers a prior-instance brief. [Granola](https://www.granola.ai/updates/say-hello-to-team-folders) supports asking questions about a folder.
- [ ] **Carry the series forward.** Select one series at setup, independently of the assistance template. Offer a specific follow-up as additional focus, or associate without injecting context. Propose an editable change set after saving. Confirm once, deduplicate a repeated save, invalidate changed or deleted evidence and keep the previous version recoverable. Keep the model input bounded as history grows. [Meeting Memory MCP](https://github.com/coolsheng/meeting-memory-mcp) describes a maintained project wiki. Study the approach without adopting its model or permissions.
- [x] **Reduce premature replies.** The candidate filters exact conversation checks, waits on selected fragment cues and joins at most one same-capture fragment. Verify both languages, expired fragments, pauses, manual requests and duplicate delivery. This is a heuristic. More nuanced turn completion and recovery controls remain open. Compare [Final Round AI](https://docs.finalroundai.com/docs/core-concepts/turn-gate).
- [x] **Navigate from notes to evidence.** The candidate links model-supplied references in eligible JSON reviews to the corresponding transcript rows. Verify keyboard navigation, missing or stale references and scope isolation. Link validity does not establish factual support. Compare [Granola](https://docs.granola.ai/help-center/taking-notes/ai-enhanced-notes).
- [ ] **Validate on hardware.** Check bilingual and interrupted speech, input-device switches, permissions after upgrade, overlay recovery, manual override and deletion with controlled test audio. Report real latency and failure rates separately from synthetic checks.

## P1

- [ ] **Scoped search and follow-up questions.** Retrieve selected meetings locally. Return source links and exclude other series. Require explicit scope and destination consent before any remote request. Compare [Fireflies](https://guide.fireflies.ai/articles/1512776728-global-askfred-get-answers-from-past-meetings-and-web-searches) and [NexQ](https://github.com/naxhq/NexQ/blob/main/docs/user-guide/workspace-chat.md).
- [ ] **Action tracking and drafts.** Track open, blocked and closed actions. Do not infer owners from an audio channel. Draft a follow-up for inspection without sending it. Compare [Fathom](https://help.fathom.video/en/articles/640768).
- [ ] **Repeat meeting suggestions.** Offer a suggested series using opt-in calendar metadata. Confirm the selected customer before loading any brief. Never start capture or grant permissions automatically.
- [ ] **Agent access.** Provide revocable read-only access to explicitly selected series briefs. Exclude transcripts, audio, screenshots, credentials and private drafts by default. Test removal and revocation. Compare [Granola MCP](https://docs.granola.ai/help-center/sharing/integrations/mcp).

## Series acceptance example

Given ten meetings for one account and an unrelated weekly meeting, choose the ten once. A pilot discussed as one team, then three, then confirmed as two must show two as the current decision. The same delivery commitment mentioned three times must appear once with all sources. Two incompatible retention periods must remain unresolved. Opening meeting eleven should require one series selection and no transcript upload.

When meeting eleven closes a task and changes the confirmed scope to three teams, preview both changes. Skipping the update leaves the current brief intact. Applying the update twice must produce one revision. A follow-up on meeting nine can revisit its open questions without replacing newer decisions. Removing a source must make affected claims unavailable until reviewed. No selection or access should carry over between customers.
