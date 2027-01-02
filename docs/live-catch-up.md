# Catch up during a meeting

Use the buttons below the transcript divider in an active or paused meeting. They leave your typed question intact. Nothing is posted to the call.

| Shortcut | Sources | Processing |
| --- | --- | --- |
| Last 5 min | Current call only, with **Transcript** selected | Same as `/catchup 5`. The button shows Local or Cloud. |
| Next question | A recent caption and a selected material excerpt when available | Local question templates. Review each excerpt separately. |
| Open actions | Recent action phrases and selected task lines, including open work from the attached brief | Local candidates for review. Check the owner, date and completion status. |
| Hints | Recent call turns (when **Transcript** is enabled) and approved decision or open-work lines from mounted materials | Local rule matching only (off by default per meeting). Verify every quote. |

**Next question** and **Open actions** show up to three excerpts per source group. Call times are offsets from the meeting start. Project references use the mounted title and may include the original meeting markers. Turning off **Transcript** clears the local result and leaves only attached material available. Choose the active shortcut again to return to the previous answer. These tools do not search the archive, infer missing commitments or modify the task list.

## Opt-in proactive hints

Choose **Hints** in the shortcut bar to turn on quiet, per-meeting hints for possible contradictions against approved decision lines, objections or risks, and open questions. **Hints** starts turned off for every meeting and stays strictly local: it does not invoke a model, send outbound data, speak into the call, post messages, or modify the project brief.

Because matching uses bounded local rules (last 5 minutes, up to 30 turns, and capped material scans), contradictions are always marked **Verify**, and unlinked objections or questions are marked **Unverified** or **No match**. Dismissing a hint keeps it hidden for the rest of the meeting. Snoozing hides a hint for 5 minutes and re-checks whether it is still valid when the timer expires. Changing mounted materials, unchecking **Transcript**, switching meetings, or ending the call clears stale cards immediately and drops outdated responses.

Only the first two unhidden hints of each kind appear. Material matches use consecutive dash bullets under recognized decision or open-work headings, not general notes. A snoozed remark outside the five-minute window does not return unless it comes up again. A matching weekday or equivalent amount (for example, $50k and $50,000) alone is not a conflict.

When someone proposes moving the launch from January 12 to January 25, the hint compares January 25 with the approved launch date. It keeps the original quote and the matching decision for review. Clear English and Chinese change phrases work for dates, weekdays, percentages and budgets. Explicit yuan amounts such as 5.5万元 and 55,000元 are equivalent. Dollar and yuan values are compared separately.

For budgets, say the currency with each amount. For example, “Raise the pilot budget from $50.5k to $51.5k” compares the proposal with an approved $50,500. The matcher also reads USD, dollars, thousand, million and explicit yuan amounts. It treats $1.25m and $1,250,000 as equal. A bare count such as 50k users has no currency. Discounts work with decimal percentages such as 12.5%, 12.5 percent and 百分之12.5. The hint skips a comparison when either side offers several different prices in the same currency or multiple rates. Check both quotes before acting.

The same check covers pilot size and data retention. If the brief approves two teams, “expand the pilot from two teams to three teams” asks you to verify the change. “数据保留从30天延长到90天” checks the proposed 90 days against the approved retention period. Day counts need a retention cue on both sides, so a delivery estimate alone does not count. Use digits for complex quantities. The matcher also recognizes common English and Chinese number words.

If the approved demo is at 14:00, “move the demo from 2 pm to 3 pm” can flag the new start time even on the same day. For Chinese, try “评审从下午两点改到下午三点半”. Use a 24-hour clock or make the morning or afternoon explicit for both times. A single time can be compared with one scheduled time. Multiple alternatives and ranges need manual review. Times use the clock as spoken, without time zone conversion. Check both quotes before updating a calendar.

For a short pause, “Move the launch from Friday” followed by “to Monday” can produce one hint. The same applies to “数据保留从30天” followed by “延长到90天”. Check both captions and the time range against the quoted decision. The transcript still contains two separate turns.

Only adjacent captions on the same channel up to six seconds apart qualify. The app skips pairs with mismatched speaker labels or detected overlap. A shared channel alone cannot establish who spoke. The hint expires five minutes after the first caption. A time range alone does not select a new date. Ambiguous alternatives, longer interruptions and unsupported units can still hide a change.

## Catch-up command

In the overlay, leave **Transcript** enabled and enter `/catchup 5` in the question field. Use a whole number from 1 to 30. The shorter `/catchup` and “Catch me up” both request five minutes. The Chinese equivalents include “快速回顾” and “回顾最近 5 分钟”.

The request uses the current meeting's configured model. If it is a cloud model, the selected text goes to that provider. Only transcribed speech in the requested wall-clock interval is included. Time keeps passing while paused. Earlier meetings, attached notes, images and previous answers are excluded. This command applies to manual text questions only.

The model is asked to distinguish decisions from proposals, identify explicit commitments and flag an open question. Check its time references against the transcript. They are offsets from the start of the meeting, not guarantees of accuracy. If the interval exceeds the input budget, choose a shorter one. Empty intervals do not initiate a model request.
