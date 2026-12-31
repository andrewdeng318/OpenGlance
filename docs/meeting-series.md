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

For a delivery change, compare “Ship on March 5 [T3]” with “Ship on Mar 12 [T7]”. The draft also recognizes dates such as `5 March 2027`, `2027-03-05` and `3月5日`, plus full English weekdays and Chinese weekdays such as `周五` or `星期五`. Yearless dates compare only with other yearless dates. Weekdays compare as written, without assuming a specific week.

Matching claims with different values from separate meetings can appear as one unchecked update. Expand **Check source** to inspect both recaps. Skip the update to keep the approved decision. Select it and approve to keep the alternatives linked as disputed, so later project reports and calendar suggestions can show both. To settle it instead, mark the old version superseded and the agreed version current before approval.

The comparison runs locally when a draft opens and after local organization. It checks explicit values in matching text under the same heading. Different wording or units can still require manual comparison. A suggestion never changes an approved brief on its own.

For example, if one recap says `Pilot covers two teams [T3]` and another says `Pilot covers 5 teams [T11]`, both appear as disputed. The comparison ignores transcript numbers but keeps the original citations visible. It recognizes common English and Chinese team counts and day counts, dates and budget amounts. Equivalent amounts such as `$50k` and `$50,000` do not trigger a dispute. Disputed changes start unchecked in **Review changes**.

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

If the same request comes up again, **From notes** shows the meetings that have no action for that request yet. Selecting the note links all the meetings shown beside it. Check the M numbers before saving. Editing an existing action keeps its original meetings for that note. A new action has its own owner and status, so you can track the repeat without reopening the first action.

Classify the source notes as open work and approve the brief to carry them forward. Open and blocked mentions stay in the next meeting. Marking an action **Done** removes its linked mentions from the brief, agenda and follow-up picker. Reopen the action to restore them. Existing notes and decisions stay intact. If a new meeting repeats the same request, it can appear again once you approve that meeting's notes. Repair missing links before relying on an action to close related work.

## Recurring materials

Open **Meeting series → Materials → Link from library**. Review a context pack and link it to this series. When preparing a meeting, the approved brief and current linked packs are selected together. Uncheck individual packs for this meeting, or choose **Link only** to skip the brief, recurring packs and glossary. Additional packs selected under **Meeting materials** apply only to this meeting.

Editing a linked pack excludes it from automatic selection until you compare the revisions in **Materials** and approve the new one for this series. The local library retains the redacted text of an older revision only while a series references it. Unlinking keeps the original pack. Deleting the pack removes its links and retained revisions.

### Compare meeting notes and files

In **Search & ask**, filter by meeting notes or approved files. Both filters start on. Type a question to suggest up to four matching passages on this device. Ranking uses keywords, common English and Chinese meeting terms and this project's glossary. Pin an excerpt to keep it selected as the question changes, or exclude a suggestion until you restore it. Turn off **Auto-suggest** to use just your manual selections. **Clear** resets pins and exclusions and switches to manual mode. Filters hide pins from the selection until you restore the scope.

Ask “How has the pilot changed?” or “试点后来有什么变化？” to compare the earliest and latest matching meetings. When space permits, suggestions also include statements you marked as current or conflicting in the approved brief. A newer proposal does not replace a confirmed decision. A statement repeated across meetings uses one slot. File revisions can match the question but do not set the meeting dates. Use specific terms such as “pilot budget” to narrow the comparison. If the wording varies, add an alias to the glossary or select the excerpts yourself.

To find the original notes behind a tracked action, enter `owner:"Alex Lee" status:blocked pilot` or `负责人:李明 状态:受阻 试点` in the search box. Use the full saved owner name, with double quotes for spaces. You can also search for `status:overdue` or `状态:逾期` to find unfinished actions due before today in local time. Combine the filters with a meeting range, for example `owner:Alex status:overdue last meeting`. These filters use current action values. A meeting date limits the cited notes, not the due date.

By default, only approved open mentions linked to the matching actions qualify. A repeated note in an unrelated meeting stays out, as do closed actions and links awaiting repair. Open **Actions** for current owner, date and blocker details. The filter does not add those fields to a local model question. If an action changes, reopen the search to refresh its links.

To check for gaps in approved open work, try these searches.

- `status:untracked pilot` or `状态:未跟踪 试点` finds mentions without an action. Ask “Which commitments are untracked?” or “哪些待办还没建任务？” to see them across the project. Deferred mentions and sources reserved by an action awaiting repair stay out.
- `status:unassigned` or `状态:未分配` finds open or blocked actions with no saved owner. Ask “Which tasks have no owner?” or “哪些任务没人负责？” to see their notes. Combine filters such as `status:unassigned status:blocked last meeting` to narrow the list.

Find the approved notes behind completed work with `status:done` or `状态:已完成`. Combine filters such as `owner:"Alex Lee" status:done pilot` or `负责人:李明 完成:本周 试点`. The **Done** label applies only to the occurrences covered by the completed action. An open repeat in another meeting stays separate.

Use `completed:today`, `completed:yesterday`, `completed:this-week`, `completed:last-week` or `completed:2027-01-15` for the local day an action was marked done. This uses the completion date recorded by [project reports](https://github.com/andrewdeng318/OpenGlance/pull/123). Older actions without a date still match `status:done`. Combine `meeting:2026-12-08 completed:2027-01-15` for work discussed on December 8 and marked done on January 15. A reopened action no longer qualifies.

With **Auto-suggest** on, try “What did we complete this week?” or “昨天完成了哪些任务？”. If you choose **Ask locally**, the request identifies the selected occurrences as completed. The cited dates are meeting dates. The app does not append the action’s owner, deadline, completion date or external link to your question.

Find upcoming work with `due:today`, `due:tomorrow`, `due:this-week`, `due:next-week` or `due:2027-01-15`. For example, use `owner:"Alex Lee" due:next-week status:blocked pilot` or `负责人:李明 截止:下周 状态:受阻 试点`. Weeks run from Monday through Sunday in local time, including earlier days of the current week. Undated and completed actions stay out. Combine `meeting:2026-12-08 due:2027-01-15` to find work discussed on December 8 and due on January 15.

With **Auto-suggest** on, ask “What's due this week?” or “明天有哪些任务到期？” to see the original notes. Your search and question narrow the results together. Only the question you type and the selected evidence go to the local model if you choose to ask. It cannot see a due date stored only in **Actions**. Check that date there before sharing an answer.

To check the approved project state, search for `status:open`, `status:current` or `status:conflicting`. The Chinese equivalents are `状态:待办`, `状态:决定` and `状态:分歧`. Add a topic or meeting filter, such as `status:open budget` or `status:current last meeting`. These filters show the current status of original notes from those meetings. They do not reconstruct a past version of the brief.

With **Auto-suggest** enabled, ask “What is still open?”, “What are our current decisions?”, “What are the unresolved disagreements?” or “还有哪些待办？” to see matching evidence before submitting. Only approved mentions qualify. These three filters exclude closed occurrences, deferred sources, project files and notes awaiting review. A completed task can still appear in a regular text search. Clear the status filter or turn off automatic suggestions for a broader search.

To narrow the search, enter `last meeting pilot`, `last week's meetings` or `meeting:2026-12-08` in the search field. With **Auto-suggest** on, you can also ask “What did we decide in the last meeting?” or “上周会议的试点预算是多少？” The search and question filters apply together. Last week runs from Monday through Sunday in local time. A date on its own still searches the text.

A meeting filter hides files and out-of-range pins. It keeps the original E and M numbers and limits repeated excerpts to the matching meetings, including in the local model request. If the last meeting has no usable notes, review the gaps or clear the filter to see older meetings.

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
