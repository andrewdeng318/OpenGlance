# Catch up during a meeting

Use the buttons below the transcript divider in an active or paused meeting. They leave your typed question intact. Nothing is posted to the call.

| Shortcut | Sources | Processing |
| --- | --- | --- |
| Last 5 min | Current call only, with **Transcript** selected | Same as `/catchup 5`. The button shows Local or Cloud. |
| Next question | Latest caption in the last five minutes and one matching excerpt from attached materials | Local question templates. Review each excerpt separately. |
| Open actions | Recent action phrases and selected task lines, including open work from the attached brief | Local candidates for review. Check the owner, date and completion status. |
| Hints | Recent call turns (when **Transcript** is enabled) and approved decision or open-work lines from mounted materials | Local rule matching only (off by default per meeting). Verify every quote. |

**Open actions** shows up to three excerpts per source group. For the last five minutes of speech it checks task phrases and the same first-person offers as [`/promises`](#check-spoken-commitments), such as “I’ll send the budget” or “我来整理试点反馈”. It skips direct questions, common refusals and explicit completions. Check the original words and time before treating an offer as assigned work.

Call times are offsets from the meeting start. Turning off **Transcript** clears the local result and leaves only attached material available. Choose the active shortcut again to return to the previous answer. These tools do not search the archive, infer missing commitments or modify the task list.

## Match a follow-up to the conversation

Choose **Next question** after someone asks about a topic such as the pilot budget. The shortcut looks for shared English words or Chinese character pairs in the latest displayed excerpt and up to 200 eligible lines per attached source. It also uses the built-in project search vocabulary for common topics such as releases, costs and risks. A question about the pilot budget can find “试点预算” in Chinese notes and vice versa. Matching both topics takes priority over a line about pilot travel. This is a short vocabulary, so it cannot translate arbitrary speech. Ties follow attachment and line order.

Check the title and line number against the attached version. For example, “Brief · L3” means the third line of the selected brief. A marker such as [M2] in the excerpt refers to a meeting in that brief. Verify the claim before relying on a keyword match.

If nothing matches, only the call excerpt is shown. Without a recent caption or with **Transcript** off, the shortcut uses the first eligible attached line alone. Only materials attached to this meeting participate. No question, excerpt or result goes to a model.

## Search attached materials

In an active or paused meeting, type `/find pilot budget` or `/查资料 试点预算` in the ordinary overlay question field. Close any screenshot preview first. The command searches your own topic even when the speaker has moved on or **Transcript** is off. Use up to 200 characters after the command.

The answer shows up to three excerpts with the attached title and line number. Check each quote against its source. A brief marker such as [M2] belongs to that brief. Lookups can include completed work. The search checks up to 200 eligible lines per attachment, including decision and task bullets in a selected series brief. Exact wording takes priority, followed by shared words and the built-in English and Chinese topics. Long lines show a matching excerpt. A missing result can mean different wording or a passage beyond the scan limit.

The lookup runs locally, including when a cloud model is selected. It reads no speech, other projects, screenshots or prior answers. An empty search or missing match never starts a model request. Regular questions without this command still use the configured destination.

The question and quoted text enter the usual answer history. If you save answers, copies may remain in drafts, saved meetings, exports and later reviews that include answers. Detaching a source stops future lookups without removing earlier answers. For a temporary suggestion based on the current caption, use **Next question** instead.

## Find an earlier statement

Turn on **Transcript** and type `/recall pilot budget` or `/查发言 试点预算` in the ordinary overlay question field. This works in an active or paused meeting. You can look up a specific topic beyond the last five minutes. No attachment is required.

The local search returns up to three matching excerpts from the latest 1,200 nonempty turns in this call. It reports when that limit applies. Exact wording takes priority, then shared words and English or Chinese topics. A newer turn wins a tie. Check the wording in the live transcript. The displayed text can reflect active glossary corrections. A missing result does not establish that nobody mentioned the topic.

To narrow results to one confirmed label, type `/recall @Sam Lee: pilot budget` or `/查发言 @李明：试点预算`. Use `/recall @Sam Lee` for that speaker’s latest three turns in the search window. The full label must match, ignoring capitalization. A channel, a provisional number or a name mentioned by someone else cannot match on its own. Confirm or correct the label before searching. A name with a colon cannot be used as a filter.

Each time is a wall-clock offset from meeting start, including pauses. The label uses the confirmed speaker name when available and the input channel otherwise. Provisional identities are excluded. The lookup reads no attached materials, prior answers, screenshots or earlier meetings. It does not start a model request.

Results stay in the answer history during the meeting. Archiving or checkpointing a transcript lookup requires both transcript and answer saving, even if you pin it. Later reviews use the original speech under its own transcript setting and omit duplicate lookup quotes. Existing saved copies are unaffected by later changes to your settings.

## Find local commands

Type `/help` or `/帮助` in the question field during a call or while paused. Type it again to return to the previous answer. Help displays examples on this device without searching the meeting, contacting a model or saving a question.

Try one command at a time. For a local review of the last five minutes, enable **Transcript** and use `/wrapup last:5m`. The separate [model recap](#catch-up-command) uses `/catchup 5` and can send speech to the configured provider. [Saved meetings](guide.md#search-this-transcript) have their own command list.

## Catch up locally

Use `/wrapup last:5m` or `/收尾 最近5分钟` to check the past five minutes on this device. The result groups time-stamped quotes about possible decisions, commitments, requests, risks and unanswered questions. For the three latest excerpts regardless of category, use `/recall last:5m`. Neither command contacts the configured model. The separate [catch-up command](#catch-up-command) uses that model to write a summary.

Put the interval first, before any speaker or topic. Try `/promises last:10m @Sam Lee: pilot`, `/查问题 最近3分钟 预算` or `/speakers last:5m`. All local transcript searches accept 1 to 30 whole minutes. The clock keeps running while paused. Only speech inside the interval counts, so a question just outside it cannot be paired with a reply inside. The existing turn and result limits still apply. Omit the interval for the ordinary search window.

## Find who spoke about a topic

With **Transcript** enabled, enter `/speakers` or `/发言人` during a call or while paused. Try `/speakers budget` or `/发言人 预算` to count only turns containing that phrase, ignoring case. The search runs locally on the latest 1,200 nonempty transcript turns. Each confirmed label has a count, a timestamp and a short quote from the last match. Use `/recall @Sam Lee: budget` to read more from that speaker.

The list shows up to 12 labels in order of most recent match. Identical labels share a count. Unlabeled turns are counted separately. A channel, suggested identity or name mentioned in speech cannot establish who spoke. Counts depend on how speech was segmented and do not measure speaking time or indicate task ownership.

Try `/speakers last:10m budget` after discussing costs. Two of four matching turns give that speaker a 50% share even if one of the other turns has no name. The denominator includes matches beyond the 12 displayed names. Percentages are rounded to one decimal place.

The question count uses the same local rules as question lookup. If a question spans multiple matching turns, each turn contributes to the share but the question counts once. The reply can omit the topic. Each speaker's most recent possible gap includes the source quotation. Check the original exchange before following up. A later answer can be missed, and a brief reply may be incomplete.

## Wrap up a call

With **Transcript** enabled, type `/wrapup` or `/收尾` before ending a call or while paused. Review possible decisions, commitments, follow-up requests, risks and questions that may still need an answer together. Each matching section includes up to three original excerpts with times and speakers or channels. Try `/wrapup @Sam Lee: budget` for one speaker and topic, or `/收尾 试点` for a topic alone.

This local check uses the same transcript window and saving rules as `/recall`. The [reply check](#check-for-missed-questions) skips up to two short pauses. Missing sections mean the rules found no matches. Verify the original statements and later changes. No model, attached documents or other meetings are involved. The check leaves the recap and action list unchanged.

## Find follow-up requests

With **Transcript** enabled, enter `/requests` or `/查请求` during a call or while paused. Try `/requests @Sam Lee: quote` or `/查请求 @李明：报价` to filter by the confirmed speaker who asked and by topic. Check up to three original requests with their times. The same commands work in [a saved transcript](guide.md#search-this-transcript).

For “Could you send the quote by Friday?”, a direct response such as “I’ll send it tomorrow” or “I can’t take this on” can appear below the request. Each quote has its own time. The filter applies to the requester, so the reply can come from someone else. A refusal counts as a reply. Check who took the work before recording an owner. A first-person offer can also appear under [commitments](#check-spoken-commitments).

The local search checks the next substantive turn within 30 seconds, skipping up to two short pauses. It looks for distinct confirmed names or, when a name is missing, different audio channels. Channel changes alone cannot prove a change of speaker. Uncertain responses, indirect wording and replies outside the selected window may be missed. The request remains visible. For requests phrased as questions, the same check applies to replies, unanswered questions and opt-in question hints. Transcript and retention controls still apply. No model runs or task changes.

## Find risks and objections

With **Transcript** on, type `/risks` or `/查风险` in an active or paused meeting. Try `/risks @Sam Lee: pilot` or `/查风险 @李明：试点` to check one confirmed speaker and topic. Each of up to three results gives the time, speaker or channel and original words. You can also [search the saved transcript](guide.md#search-this-transcript).

The search uses the same English and Chinese cues as live hints, including “too expensive”, “blocked” and “来不及”. It skips common denials and audio checks. It works with hints off and can retrieve a statement after a hint expires. Like `/recall`, it only searches the current transcript window and runs without a model. The words may describe a concern that someone later addressed. Check the surrounding turns before acting. No tasks or project records change.

## Check spoken decisions

With **Transcript** enabled, type `/decisions` or `/查决定` to find up to three possible agreements in the current meeting. Try `/decisions budget`, `/decisions @Sam Lee` or `/查决定 @李明：预算`. The alias `/查决策` works too. Each result has the original wording, a time from meeting start and the confirmed speaker or channel.

The search looks for explicit phrases such as “We agreed to run a pilot” and “我们决定周五上线”. It uses the same local transcript window and saving rules as `/recall`. Other wording may be missed. Check later turns for a change of plan. A match cannot update an approved brief. You can also [search the saved transcript](guide.md#search-this-transcript).

## Check spoken commitments

With **Transcript** enabled, enter `/promises` or `/查承诺` to review up to three possible commitments. Narrow the results with `/promises budget`, `/promises @Sam Lee` or `/查承诺 @李明：预算`. Only a confirmed speaker label can match a name filter. The search uses the same local transcript window, time offsets and retention settings as `/recall`.

The lookup recognizes common first-person statements such as “I’ll send the pilot budget on Friday” and “我来整理试点反馈”. Other wording may be missed, and an offer can be conditional or withdrawn. Read the surrounding turns before relying on it. No task is assigned or updated. You can also [check a saved transcript](guide.md#search-this-transcript).

## Review earlier questions

With **Transcript** on, enter `/questions` or `/查问题` to see the latest three likely questions in this call. Try `/questions budget` for a topic, `/questions @Sam Lee` for one confirmed speaker or `/查问题 @李明：预算` for both. Each result keeps the original wording, speaker or channel and time from meeting start.

The search uses the same local transcript window and saving rules as `/recall`. It looks for question marks and common English and Chinese prompts and skips familiar audio checks. It can miss incomplete or unpunctuated questions. Read the following turns to check whether someone already answered. You can also [search a saved meeting](guide.md#search-this-transcript).

## Find a question and its reply

With **Transcript** on, use `/replies` or `/查问答` to check up to three likely pairs in the current call. For example, `/replies @Sam Lee: pilot` can find “When does the pilot start?” and a teammate’s “Next Friday”, even though the reply does not repeat “pilot”. The name and topic apply to the question. Anyone can answer.

If Sam says “How many” and then “pilot seats are left?”, `/replies pilot` can return both times and a teammate’s “12”. The search recognizes short openers such as “How many”, “Can we” and “什么时候” when the next caption ends in a question mark. Both captions must have the same confirmed name and audio input and be at most six seconds apart. Each part keeps its own wording and source. The question counts once in `/questions`, `/replies`, `/unanswered` and `/wrapup`. With **Hints** on, a question split this way shows both times until a likely direct reply clears the prompt.

If the topic is a separate middle caption, as in “How many” / “pilot seats” / “are left?”, the same search keeps all three times. The six seconds start at the first caption. A short unfinished middle caption can also connect an interview example to its outcome. Try `/questions outage` for “Tell me about a time when” / “you fixed an outage and” / “how did you measure recovery?”. These rules look for specific openings and a final question mark, so other phrasings may appear separately.

Check the separate time and speaker on each excerpt. The [same local rules](#check-for-missed-questions) apply to live hints and wrap-up. A match does not establish agreement. No model is involved. The search uses the transcript window and retention settings of `/recall`.

## Check for missed questions

Enter `/unanswered` or `/查漏答` before wrapping up. Try `/unanswered @Sam Lee: pilot` or `/查漏答 @李明：试点` to see up to three questions with their original times. The speaker filter applies to the question. Anyone can reply.

The local search checks the next nonempty turn for a direct reply. It can skip up to two standalone pauses such as “Um”, “Let me check” or “我看一下”. Another question or an uncertain statement stops the check. It recognizes common English and Chinese dates, quantities, short confirmations and explicit offers to take ownership. The same check removes likely answered questions from live **Hints** without changing attached materials. It never marks a task or decision complete.

Results are suggestions. A delayed answer can still leave a question in the list, and an unrelated reply can hide one. Use `/questions` to include questions regardless of reply, then verify the surrounding turns. Both commands use the same transcript limits and saving rules.

## Opt-in proactive hints

Choose **Hints** in the shortcut bar to turn on quiet, per-meeting hints for possible contradictions against approved decision lines, objections or risks, and open questions. **Hints** starts turned off for every meeting and stays strictly local: it does not invoke a model, send outbound data, speak into the call, post messages, or modify the project brief.

If the brief and the call use different languages, hints can also match common English and Chinese terms for a pilot, launch or budget. For example, “上线改到 2027-01-25” can bring up “Launch scheduled for 2027-01-12 [M1]” for comparison. The original quotes stay in their own languages. If both a travel budget and a pilot budget appear, ask about the pilot budget specifically. When there is no direct match, the vocabulary lookup requires a single eligible line covering the recognized topics. Check the source before relying on a suggestion.

Because matching uses bounded local rules (last 5 minutes, up to 30 turns, and capped material scans), contradictions are always marked **Verify**, and unlinked objections or questions are marked **Unverified** or **No match**. Dismissing a hint keeps it hidden for the rest of the meeting. Snoozing hides a hint for 5 minutes and re-checks whether it is still valid when the timer expires. Changing mounted materials, unchecking **Transcript**, switching meetings, or ending the call clears stale cards immediately and drops outdated responses.

Only the first two unhidden hints of each kind appear. Material matches use consecutive dash bullets under recognized decision or open-work headings, not general notes. A snoozed remark outside the five-minute window does not return unless it comes up again. A matching weekday or equivalent amount (for example, $50k and $50,000) alone is not a conflict.

## Catch-up command

In the overlay, leave **Transcript** enabled and enter `/catchup 5` in the question field. Use a whole number from 1 to 30. The shorter `/catchup` and “Catch me up” both request five minutes. The Chinese equivalents include “快速回顾” and “回顾最近 5 分钟”.

The request uses the current meeting's configured model. If it is a cloud model, the selected text goes to that provider. Only transcribed speech in the requested wall-clock interval is included. Time keeps passing while paused. Earlier meetings, attached notes, images and previous answers are excluded. This command applies to manual text questions only.

The model is asked to distinguish decisions from proposals, identify explicit commitments and flag an open question. Check its time references against the transcript. They are offsets from the start of the meeting, not guarantees of accuracy. If the interval exceeds the input budget, choose a shorter one. Empty intervals do not initiate a model request.
