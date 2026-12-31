# Mobile voice notes

[Issue #92](https://github.com/andrewdeng318/OpenGlance/issues/92) targets a standalone, local web recorder. This is the initial support plan. Neither a mobile app nor a hosted recording page is available in this revision. The [desktop voice note workflow](guide.md#voice-notes) remains separate.

## Initial support matrix

| Device and browser | First target | Interruption behavior to verify | Evidence |
| --- | --- | --- | --- |
| iPhone with iOS Safari | Foreground tab, then Home Screen launch from the same origin | An incoming call or backgrounding can suspend the microphone. Reopen in the original browsing context and review the last saved audio. | Pending |
| Android phone with Chrome | Foreground tab, then installed web app | Locking the screen can delay audio delivery. Unlock, reopen and check the latest playable draft. | Pending |

Check capabilities at runtime. Support requires a secure origin, microphone access on an explicit recording action, local database writes and audio playback. Offline relaunch also requires an initial successful load and cached app files. Keep recordings in the storage context that created them. Do not assume two browsers or a tab and an installed app share storage.

## What to keep on the phone

- Request only the microphone. Opening, searching and reviewing notes must work without requesting capture. No camera, screen capture, speech service, account or sync is required.
- Save local audio and optional title and notes. Search the typed text. Playback, seeking and editing should work offline without a transcript.
- Aim to checkpoint every two seconds. Show the last committed audio time separately from elapsed time. Confirm that the saved prefix can play after an interruption. Never count a timer tick or uncommitted buffer as saved audio. Do not resume the microphone on relaunch.
- If storage fills up, stop recording and preserve the readable draft. Explain any unsaved tail. Cancel can keep a draft or discard it explicitly. Confirm deletion and remove both the audio and searchable text. Clearing site data or browser eviction can remove all local copies.

## One acceptance note per platform

After a successful first load, go offline. Record a fictional note, pause and resume, then interrupt capture. Reopen, play the recovered portion, add the title “North launch” and a short note, save and search for “launch”. Check cancellation on a new recording. Delete the saved note and confirm it stays absent after reopening. Record the device, OS, browser, launch mode and outcome in #92 without attaching audio or personal data. A desktop viewport preview is design evidence only.

## Platform references

- [Microphone access and secure contexts](https://developer.mozilla.org/en-US/docs/Web/API/MediaDevices/getUserMedia) and [WebKit recording capability checks](https://webkit.org/blog/11353/mediarecorder-api/).
- [Audio delivery timing on Safari and Android Chrome](https://developer.mozilla.org/en-US/docs/Web/API/MediaRecorder/dataavailable_event). The [recording specification](https://www.w3.org/TR/mediastream-recording/) allows individual chunks that cannot play independently.
- [Browser storage limits and eviction](https://developer.mozilla.org/en-US/docs/Web/API/Storage_API/Storage_quotas_and_eviction_criteria).
