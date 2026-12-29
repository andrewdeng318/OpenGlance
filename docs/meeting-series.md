# Prepare a meeting from a series

This guide covers the desktop candidate in [meeting series](https://github.com/andrewdeng318/OpenGlance/pull/7) and [focused follow-ups](https://github.com/andrewdeng318/OpenGlance/pull/8). Check those pull requests for availability in your build.

A series groups related conversations across dates and meeting templates. A template controls how the assistant responds during a single meeting. You can change the template while keeping the same series.

## Organize existing meetings once

1. Open **Meeting series** and choose **New series**. Use a project, customer or topic as the name.
2. In **Add meetings**, select the completed meetings that belong together. If a meeting already belongs to another series, use **Move** in its current series.
3. Check the meeting list for missing or outdated notes. Open those meetings to prepare their notes. Missing notes stay out of the brief.
4. Review the grouped items. Numbered links show where a statement came from. You can classify items manually or ask the configured local model for suggestions. Confirm the destination before using the model.
5. Choose **Review changes** and **Approve brief**. Check that older proposals are marked closed or superseded. Unverified and closed items remain available for inspection and are excluded from future prompts.

When otherwise matching decisions or action items cite different dates, amounts, percentages or durations across meetings, look under **Disputed**. Compare the source links before choosing a category for each statement. For example, if one meeting specified 30 days and a later meeting specified 90 days, keep both disputed until you know which applies. Then mark the old term as superseded and the agreed term as current.

The comparison runs locally when a draft opens and after local organization. It checks explicit values in matching text under the same heading. Different wording or units can still require manual comparison. A suggestion never changes an approved brief on its own.

## Choose what the next meeting needs

| Choice | What the assistant receives from the series |
| --- | --- |
| Entire series | Current decisions, open work and unresolved disagreements from the approved brief. |
| Follow up | Current series decisions plus open work and disagreements from one selected meeting. Only meetings with approved unresolved items are eligible. |
| Link only | No series content. Saving and ending still associates the new record with the series. |
| Standalone meeting | No series content or series association. |

Choose **Continue series** or select a series in **New meeting**. Inspect the exact context, including source references, before applying. Selecting a source opens its notes locally. This does not add the full notes to the request. Other materials selected separately also count toward the combined limit of 4,000 estimated tokens. Cloud answers require confirmation for this meeting.

The change preview counts each item once, including a repeated commitment with new sources. After approval, changed items appear first within their sections. **Earlier evidence added** indicates a backfilled source. **Mentioned again** adds evidence without changing the status. **Reopened** flags a previously closed item that needs attention again. These labels and the discussion questions are local reading aids. Inspect the exact context to see what will be shared.

For example, a first call proposed one pilot team and left a delivery date open. A later review approved two teams and raised a separate budget question. After confirming the updated classifications, follow up on the first call to revisit the delivery date while retaining the two-team decision. The unrelated budget question stays in the full brief.

## After the meeting

Use **Save & End**, then **Update series brief** in the saved record. Wait for current notes, review the suggested changes and approve the next brief. Until approval, newly linked notes stay out of the earlier brief. If a source is edited, removed or moved, the affected brief may need fresh approval.

A series stores its membership, names, optional meeting titles and review decisions locally. Deleting a series leaves the original meetings and their notes intact. Live-only meetings cannot be linked.
