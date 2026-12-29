# Catch up during a meeting

Use the buttons below the transcript divider in an active or paused meeting. They leave your typed question intact. Nothing is posted to the call.

| Shortcut | Sources | Processing |
| --- | --- | --- |
| Last 5 min | Current call only, with **Transcript** selected | Same as `/catchup 5`. The button shows Local or Cloud. |
| Next question | A recent caption and a selected material excerpt when available | Local question templates. Review each excerpt separately. |
| Open actions | Recent action phrases and selected task lines, including open work from the attached brief | Local candidates for review. Check the owner, date and completion status. |

The last two tools show up to three excerpts per source group. Call times are offsets from the meeting start. Project references use the mounted title and may include the original meeting markers. Turning off **Transcript** clears the local result and leaves only attached material available. Choose the active shortcut again to return to the previous answer. These tools do not search the archive, infer missing commitments or modify the task list.

In the overlay, leave **Transcript** enabled and enter `/catchup 5` in the question field. Use a whole number from 1 to 30. The shorter `/catchup` and “Catch me up” both request five minutes. The Chinese equivalents include “快速回顾” and “回顾最近 5 分钟”.

The request uses the current meeting's configured model. If it is a cloud model, the selected text goes to that provider. Only transcribed speech in the requested wall-clock interval is included. Time keeps passing while paused. Earlier meetings, attached notes, images and previous answers are excluded. This command applies to manual text questions only.

The model is asked to distinguish decisions from proposals, identify explicit commitments and flag an open question. Check its time references against the transcript. They are offsets from the start of the meeting, not guarantees of accuracy. If the interval exceeds the input budget, choose a shorter one. Empty intervals do not initiate a model request.
