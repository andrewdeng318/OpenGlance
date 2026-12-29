# Catch up during a meeting

In the overlay, leave **Transcript** enabled and enter `/catchup 5` in the question field. Use a whole number from 1 to 30. The shorter `/catchup` and “Catch me up” both request five minutes. The Chinese equivalents include “快速回顾” and “回顾最近 5 分钟”.

The request uses the current meeting's configured model. If it is a cloud model, the selected text goes to that provider. Only transcribed speech in the requested wall-clock interval is included. Time keeps passing while paused. Earlier meetings, attached notes, images and previous answers are excluded. This command applies to manual text questions only.

The model is asked to distinguish decisions from proposals, identify explicit commitments and flag an open question. Check its time references against the transcript. They are offsets from the start of the meeting, not guarantees of accuracy. If the interval exceeds the input budget, choose a shorter one. Empty intervals do not initiate a model request.
