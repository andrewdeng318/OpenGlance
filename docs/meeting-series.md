# Prepare a meeting from a series

This guide covers the desktop candidate in [meeting series](https://github.com/andrewdeng318/OpenGlance/pull/7) and [focused follow-ups](https://github.com/andrewdeng318/OpenGlance/pull/8). Check those pull requests for availability in your build.

A series groups related conversations across dates and meeting templates. A template controls how the assistant responds during a single meeting. You can change the template while keeping the same series.

## Organize existing meetings once

1. Open **Meeting series** and choose **New series**. Use a project, customer or topic as the name.
2. In **Add meetings**, select the completed meetings that belong together. For a meeting in another series, use **Unlink or move** in its current series.
3. For a single meeting with missing or outdated notes, choose **Open meeting to prepare notes**. If several need attention, open the flagged records under **Meetings**. Review the destination and choose whether to generate notes. Opening a record does not call a model. Return to the series to review the updated brief.
4. Review the grouped items. Numbered links show where a statement came from. You can classify items manually or ask the configured local model for suggestions. Confirm the destination before using the model.
5. Choose **Review changes** and **Approve brief**. Check that older proposals are marked closed or superseded. Unverified and closed items remain available for inspection and are excluded from future prompts.

### Review a saved recap

From a saved meeting in a series, choose **Update series brief**. The review shows new or reclassified decisions, actions and conflicts. Expand a source and choose its meeting to check the original notes. Related merge or dispute choices stay together. Conflicts start unchecked.

Approval applies only checked changes. Unchecked existing items keep their previous classification. New unchecked items remain unverified. When a later meeting repeats a decision, **New source** lets you review the extra citation separately from other changes in that meeting. Leave it unchecked to keep the original citations until a later review.

Cancel to leave the previous brief untouched. Reviewing a recap does not request a new summary or send notes to a model. To reconsider an unverified item, change its category in the series brief.

When otherwise matching decisions or action items cite different headcounts, dates, amounts, percentages or durations across meetings, look under **Disputed**. For example, if “Invite 20 desktop users” changes to “Invite 30 desktop users,” open both source links to see which figure the team agreed on. Mark the old plan as superseded and the agreed plan as current. A separate mobile pilot stays in its own group.

The comparison runs locally when a draft opens and after local organization. It checks explicit values in matching text under the same heading. Different wording or units can still require manual comparison. A suggestion never changes an approved brief on its own.

Under **Similar decisions**, open the numbered sources to compare the original claims. **Merge** keeps the first wording and combines the citations in the brief and agenda. It requires two current decisions. **Keep separate** leaves both items visible with their existing categories. **Mark disputed** places both in the unresolved section. Use **Review changes** and **Approve brief** to apply the draft. Search still returns both original excerpts.

Suggestions use shared wording or matching quantity patterns. If you choose **Organize locally**, the same request can also suggest paraphrases within each batch. The model cannot merge notes. Unrelated statements can look similar, and some paraphrases may go undetected.

## Prepare from Calendar

**Upcoming meeting brief (#88):** In **New meeting → Calendar → Read events now**, OpenGlance shows bounded attendee display names (skipping rooms/resources, emails, and URLs; kept strictly local and never sent to models) and lists matching projects with the match reason (**Exact title match** or **Title contains project name**). Selecting **Prepare meeting** opens the brief preview without auto-attaching a project, even for a single match; ambiguous matches require an explicit choice. After you select a project, dated approved decisions, changes, disagreements, and open commitments appear with clickable source dates that verify the revision before showing excerpts. Up to three private agenda suggestions prioritize disagreements, then open work, then decisions; you can edit, add, or dismiss individual lines or dismiss the whole brief. Edits stay in the preview session only and never modify the approved brief, calendar invitation, or model context. When you continue to **Prepare meeting**, only remaining brief-derived agenda keys carry into the preparation scope. Live macOS EventKit permission and calendar tests are batched for release.

Use the source calendar to distinguish similar invitations. If the time, title, source calendar and service are identical but the links differ, direct joining is disabled. Check the organizer and join from the original invitation in Calendar.

Open **New meeting → Calendar → Read events now**. To read invitations macOS requires calendar access. OpenGlance looks locally for ongoing and upcoming timed events within two hours. It checks the event URL, location and notes for a supported HTTPS link to Google Meet, Zoom or Teams. It does not edit events, monitor the calendar, or upload invitations.

Select one event, even when calls overlap. **Open meeting link** rechecks that invitation and sends the checked URL to macOS. **Prepare meeting** opens the local brief preview for that event (with **Other project** available to copy the editable title into the full project picker). Review the title before saving it with a meeting. Choosing a project, attaching materials and starting recording are separate actions. If access is unavailable, enter the title manually instead.

## Choose what the next meeting needs

In **New meeting → Choose series**, enter an optional meeting title. A unique project name in the title produces a local suggestion. For example, “North weekly review” can suggest “North”. Ambiguous matches leave the choice to you. **Dismiss** keeps your current selection. No model receives the title for matching.

**Use project** opens a preview. Review the dated decisions, outstanding items, changes and a suggested question. Click a date to verify the source or expand **Earlier evidence** for older mentions. OpenGlance checks local notes to validate the approved version. It returns the requested source notes for inspection only when you open that citation. They do not enlarge the context sent with questions.

Choose **Apply** to attach the selected brief and materials. Cancel to keep the prior selection. Cloud confirmation remains separate.

| Choice | What the assistant receives from the series |
| --- | --- |
| Entire series | Current decisions, open work and unresolved disagreements from the approved brief. |
| Follow up | Current series decisions plus open work and disagreements from one selected meeting. Only meetings with approved unresolved items are eligible. |
| Link only | No series content. Saving and ending still associates the new record with the series. |
| Standalone meeting | No series content or series association. |

Choose **Continue series** or select a series in **New meeting**. Inspect the exact context, including source references, before applying. Selecting a source opens its notes locally. This does not add the full notes to the request. Other materials selected separately also count toward the combined limit of 4,000 estimated tokens. Cloud answers require confirmation for this meeting.

The change preview counts each item once, including a repeated commitment with new sources. After approval, changed items appear first within their sections. **Earlier evidence added** indicates a backfilled source. **Mentioned again** adds evidence without changing the status. **Reopened** flags a previously closed item that needs attention again. These labels and the discussion questions are local reading aids. Inspect the exact context to see what will be shared.

For example, a first call proposed one pilot team and left a delivery date open. A later review approved two teams and raised a separate budget question. After confirming the updated classifications, follow up on the first call to revisit the delivery date while retaining the two-team decision. The unrelated budget question stays in the full brief.

## Track commitments

In **Actions → From notes**, select the mentions of one commitment across meetings. Save one action with its owner, due date and any blocker. Leave unknown details blank. **Draft follow-up** prepares a local draft with numbered references. Review it before copying it elsewhere. OpenGlance does not send the draft.

Classify the source notes as open work and approve the brief to carry them forward. Open and blocked mentions stay in the next meeting. Marking an action **Done** removes its linked mentions from the brief, agenda and follow-up picker. Reopen the action to restore them. Existing notes and decisions stay intact. If a new meeting repeats the same request, it can appear again once you approve that meeting's notes. Repair missing links before relying on an action to close related work.

When creating an action, try selecting a line such as `Send the revised quote · Owner: Sam Lee · Due: 2027-02-08 [T4]`. The first selected note supplies an editable title. OpenGlance checks the selected lines locally for explicit English or Chinese owner and due date labels. It accepts full dates with a year, including `2027/2/8` and `2027年2月8日`. A relative date such as Friday needs manual entry. Verify the fields against the original notes, especially for proposed work.

Conflicting values leave that suggestion blank. Selecting or removing notes updates suggestions until you edit or clear a field yourself. Confirm the owner again after changing the evidence, or leave it blank. Choose **Save action** to record your choice. Existing actions keep their saved fields when you change links. This step never contacts a task tracker.

## Link an action to GitHub

Save the action and verify its sources. Select **GitHub** in the action footer.

**Link an existing issue.** Paste a full issue URL such as `https://github.com/owner/repo/issues/42` into **Destination or existing issue URL**. Check the URL, leave the token blank for a public issue or enter a scoped read token for a private repository, then choose **Confirm and link existing issue**. OpenGlance reads the issue once and saves the verified link and status locally. No action fields are sent. A pull request, a redirect or an unverified issue leaves the action unlinked. An existing link or pending creation must be handled through its own refresh flow.

**Create a new issue.** Enter only `owner/repo`. Check the destination repository and visibility, title, owner, due date and random recovery reference. Only the saved title and displayed body are submitted. Edit sensitive text in the saved action first. Owner and date are plain text, with no assignment or notification settings changed by OpenGlance. Normal GitHub notifications may still apply.

Use a [fine-grained token](https://docs.github.com/en/rest/issues/issues) for just the intended repository. Creating requires Issues write access. A [public issue](https://docs.github.com/en/rest/issues/issues#get-an-issue) can be linked or refreshed without a token. An empty field sends one read request for the chosen repository and issue number without an authorization header. If that fails, check the link, wait or provide a token with Issues read access. OpenGlance never retries a failed token request anonymously. Private reads and recovery of an unconfirmed creation require a read token. The token is cleared after use and never stored with the project. Confirm once to create an issue on github.com. The link remains with the local action. Deleting a local record does not delete anything on GitHub.

Refresh reads the issue state and [closure reason](https://docs.github.com/en/rest/issues/issues#update-an-issue). Choose **Keep local** to leave the action unchanged. **Adopt GitHub status** can reopen a completed action or mark an action done when GitHub explicitly reports completion. A duplicate, a closure marked *not planned* or a missing reason keeps the blocker and local status intact. Refresh older links to check the reason or review the issue and edit the action manually.

Adopting updates only the local action, and closing a blocked action clears its local blocker. The saved issue link stays in place. Adoption makes no further GitHub request. If the local action changed while the dialog was open, reload it before trying again. When you reopen the dialog, **GitHub last known** identifies the saved state. Refresh successfully in this dialog before adopting a change. Trying another refresh invalidates the earlier result, including when the network or permission check fails. The saved link and local blocker stay intact. No background sync runs.

If GitHub rejects creation or a connection cannot be established, the dialog keeps your destination and refreshes the preview. Check the saved details, correct the problem, enter the token again and confirm. OpenGlance never retries creation automatically.

If the result is unknown, leave the number empty and select **Refresh status**. OpenGlance [searches issue bodies](https://docs.github.com/en/rest/search/search#search-issues-and-pull-requests) in the selected repository using the random reference. This read sends no action title or notes. The app requires one complete result and verifies the repository, issue URL and exact reference before linking. Indexing can take time. If the result is missing or ambiguous, the action stays pending. Refresh later or enter the verified issue number for a direct check. Do not recreate the action to retry.

For Jira or Asana, a future connector would use the same reviewed action fields, provider-specific project and task identifiers, a scoped grant and a durable reference before sending. It must verify the destination and recover uncertain results before permitting another write. Neither provider is enabled.

## Recurring materials

Open **Meeting series → Materials → Link from library**. Review a context pack and link it to this series. When preparing a meeting, the approved brief and current linked packs are selected together. Uncheck individual packs for this meeting, or choose **Link only** to skip the brief, recurring packs and glossary. Additional packs selected under **Meeting materials** apply only to this meeting.

Editing a linked pack excludes it from automatic selection until you compare the revisions in **Materials** and approve the new one for this series. The local library retains the redacted text of an older revision only while a series references it. Unlinking keeps the original pack. Deleting the pack removes its links and retained revisions.

### Compare meeting notes and files

In **Search & ask**, filter by meeting notes or approved files. Both filters start on. Type a question to suggest up to four matching passages on this device. Ranking uses keywords, common English and Chinese meeting terms and this project's glossary. Pin an excerpt to keep it selected as the question changes, or exclude a suggestion until you restore it. Turn off **Auto-suggest** to use just your manual selections. **Clear** resets pins and exclusions and switches to manual mode. Filters hide pins from the selection until you restore the scope.

Review up to eight checked excerpts, the local model and its endpoint before choosing **Ask locally**. Typing sends nothing. Multiple numeric dates trigger a reminder to check the timeline. The reminder does not determine which date is correct. Verify any disputed or superseded items against the original passages. A file must belong to this project and its current revision must be approved.

Select an E number to inspect the exact text. Meeting links show the date and a short revision identifier even for renamed meetings. File rows show the revision date with the exact timestamp on hover. A changed source invalidates the request. If no local model is configured, search still shows original excerpts. This lookup never uses a cloud fallback.

### Ask your materials

Open **Meeting series → Materials → Ask materials**. The left column lists the current approved revisions in this series. Select a title to read its full text. A numbered citation opens the matching excerpt and its revision date. Hover over the date for the exact revision timestamp.

**Search** finds matching English words and adjacent Chinese characters on this device. For a general question such as “What did we discuss?”, OpenGlance samples the approved sources in order, taking one excerpt from each before returning to longer documents. Search shows up to four verbatim excerpts. A question about a specific topic still needs matching text.

**Ask model** appears when a local loopback model is configured and saving answers is enabled. Submitting sends the question and up to eight excerpts of at most 420 characters each to that local endpoint. The answer may not cover every document or the end of a long note. No cloud model is used. Questions and results stay out of the OpenGlance archive. Switching series clears the panel.

If no model is available or its response cannot be validated, check the matching passages directly. The app validates each reference against the selected revision. It cannot guarantee that the model interpreted the excerpt correctly. Keywords may miss synonyms or another language. Review the source before relying on a claim.

## Project contacts

The alias must occur in at least one approved reference for this project.

In **Meeting series → Contacts**, enter a name and one alias, mark an organization if appropriate and choose **Preview match**. Check the excerpts and open the source meetings before choosing **Confirm match**. A preview alone saves nothing. **Dismiss** rejects the proposal.

Expand a saved link to find literal mentions of either spelling in the current approved brief. These are possible references, never proof of identity or task ownership. Only the name, alias and contact type are stored in this project. Another project requires its own confirmation. **Unlink** removes the match without changing meeting records.

## Correct a meeting assignment

Choose **Meetings → Unlink or move**. Keep the first option to remove the link, or select another series. Confirm the change. The original record and notes remain in **Archive & Privacy**. Review the original brief again and check actions with missing sources. The destination keeps its existing approved content until you approve the new notes.

Use **Delete** in **Archive & Privacy** only to permanently remove the local record, its saved screenshots, notes and follow-ups. This also removes its series link. Check separate exports and mirror copies independently.

## Project recap headings and glossary

Choose **Meeting series → Glossary & recap**. Enter up to six distinct headings, one per line, review the next meeting preview and choose **Save format**. For example, a project review might use “Decisions”, “Blockers” and “Next steps”. Choose **Reset to template** to remove the override. A glossary entry has its own **Add term** action.

Preparing another meeting in the project selects the headings by default. Uncheck them to keep the meeting template for this call. **Link only** excludes both headings and glossary. Live spelling corrections are opt-in. They can affect questions and live captions, while saved transcripts retain the original recognition text. Only the headings selected at the start follow that meeting into its recap. Changes to the project leave previous meetings and other projects alone.

## After the meeting

Use **Save & End**, then **Update series brief** in the saved record. Wait for current notes, review the suggested changes and approve the next brief. Until approval, newly linked notes stay out of the earlier brief. If a source is edited, removed or moved, the affected brief may need fresh approval.

A series stores its membership, names, optional meeting titles and review decisions locally. Deleting a series leaves the original meetings and their notes intact. Live-only meetings cannot be linked.
