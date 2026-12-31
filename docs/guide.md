# Using OpenGlance on macOS

[OpenGlance](../README.md) · [Meeting series](meeting-series.md) · [Architecture](architecture.md)

## DeepSeek and Qwen answers

Under **Models & Audio**, choose **Hybrid** for local transcription with hosted answers. In the cloud language model picker, select [DeepSeek](https://api-docs.deepseek.com/) or [Qwen (Beijing)](https://help.aliyun.com/zh/model-studio/compatibility-of-openai-with-dashscope). Store the matching key in Keychain and choose a model ID. Examples include `deepseek-flash` and `qwen-plus`. Check the proposed provider and full endpoint next to the confirmation box. The data flow preview reflects unsaved settings. Confirm the disclosure before saving. Changing providers clears that confirmation. No existing key moves to the new provider.

**Test connection** requests a model list. Examples do not imply account access. If discovery is unavailable, enter an ID supported by your account. For another Model Studio region or a workspace-specific base URL, use **Custom OpenAI-compatible** with the matching regional key. These presets support text answers and recap requests. They do not change speech recognition, send screenshots or enable cloud inference for local-only project search.

## System audio on macOS

In **Models & Audio**, select native macOS system audio and save. Start or resume a meeting to capture playback. Other apps may be audible. Get consent before recording and check the configured speech service.

- **macOS 14.2 or later** uses a private Core Audio tap. Allow system audio when macOS asks. The Screen Recording badge refers to snapshots and can stay off. A failed tap never switches to screen capture.
- **macOS 13 through 14.1** uses the audio output of ScreenCaptureKit. Check Screen Recording access under Permissions. Finish or save an active meeting before restarting the app.
- **Microphone** access is separate. A meeting that needs only system playback can run without it. A window snapshot always requires a separate action and preview.

Choose **System Default** to follow macOS microphone changes during a meeting. The app checks for a change about four times a second and tries up to three times to open the new input. A brief gap is possible. Pick a named device to keep the meeting on that input. If it disconnects or the new microphone stays unavailable, check the device and permissions, then pause and resume. Neither meter reports an active signal until audio arrives.

The system meter waits for actual playback before showing an active signal. Six seconds without a signal can mean silence, muted playback or missing access. When a headset switch changes the sample rate, OpenGlance reopens the tap. A short gap is possible. If the input stays silent, play a known sound, check Privacy & Security and the output device, then pause and resume. A virtual loopback input can be selected between meetings.

When both microphone and system audio are active (for example, on speakers without headphones), OpenGlance first runs conservative acoustic echo suppression on the microphone speech buffer using a bounded, timestamped system-audio reference owned by that capture session. It drops an utterance before speech recognition only when echo reduction is strong and every 16 ms residual block stays below the voice-activity threshold. Mild nonlinear residuals, loud double-talk, brief barge-ins, dropped frames, dictation diverts, and stream gaps are preserved (attenuated or passed through) so local speech is not lost. Overlapping utterances that still arrive from opposite inputs are then deduplicated before adding them to the transcript, captions, or speaker hints: exact normalized matches are removed, and longer Chinese lines are also removed when they are at least 86% the same after script folding, stay within the same timing window, and do not change digits or Chinese numerals. The eligible input can still trigger an automatic answer if it finishes second. Raw audio tracks are kept untouched, and different speech, non-overlapping repeats, same-input repeats, and later repetitions remain separate. Tighter start alignment is required for short replies such as “ok” or “好的” so quick back-and-forth exchanges stay intact.

To verify audio-only capture, use a test Mac on 14.2 or later with screen access off. Start a system-only meeting and play a fictional phrase from a second process. Check that the system meter reacts and the system transcript contains the phrase. Pause, resume and repeat. Confirm that the microphone is inactive and that screen access remains off. Record the OS, outcome and any gaps on [issue #31](https://github.com/andrewdeng318/OpenGlance/issues/31). Do not attach recordings or device identifiers.

See [Bilingual call verification](audio-validation.md) for generated audio and the hardware results template. File recognition alone cannot verify either input.

## Call reminders

On macOS 14.2 or later, open **Models & Audio → Call reminders**, enable the switch, select desktop apps and save settings. Reminders are off by default. The available apps are Zoom, Microsoft Teams and FaceTime. Browser tabs and unrecognized helper processes are outside the allowlist.

OpenGlance checks local audio activity flags every two seconds while enabled. It does not read audio samples, window titles, attendees or calendar details for detection. It does not send activity to a model or keep a history of detected calls. An app testing its microphone can also trigger a reminder.

- After two consecutive microphone checks, **Prepare meeting** opens the normal picker. Choose the template, sources and context before starting. **Ignore** suppresses another prompt until the tracked apps have been idle for about 25 seconds.
- During an audio meeting, a sustained stop in both microphone and playback activity offers **Keep recording** or **Save and end**. Continuing suppresses further end reminders for this recording. Resumed playback dismisses a stale reminder even if the microphone stays muted. A brief device switch or a failed activity check does not end a meeting. An app that keeps audio active can delay the reminder. The manual End button stays available.
- A hidden, collapsed or click-through overlay uses a small non-activating panel without meeting text. A live-only meeting offers a return to the meeting instead of saving or discarding it. A failed archive write leaves the meeting paused. Use **Retry save** or **Return to meeting**. A successful save opens the existing review with its back action.

## Mouse interaction

Click the pointer icon in the macOS overlay toolbar to let clicks reach the window behind it. Click that same icon again to restore interaction. You can also use Resume Interaction in the menu bar, the configured recovery shortcut (Command-Shift-I by default), or Open Overlay in Preferences. Resizing, changing display scale or reopening the overlay restores interaction. On macOS, collapsing and expanding keeps your custom window size within the available desktop area. None of these actions ends the recording.

The blue **Hide Overlay** button in Preferences and the crossed-eye icon in the expanded or compact overlay hide the window. The meeting keeps running. Choose **Open Overlay** or press the registered toggle shortcut (Command-Shift-O by default) to restore it.

## Live speakers

Click a transcript source to confirm, rename, split or merge that turn. Choose **Unlabeled** to clear it. Only confirmed names are written into the saved transcript and shown beside playback. They do not assign tasks or identify a person outside this meeting.

On macOS 14 or later, **Speakers** can keep a provisional number across clips from the same input. The microphone and system audio are separate sources: the same provisional number is not reused across them, and a room microphone can still contain more than one person. Suggestions show a question mark. Overlapping or low-confidence speech stays unknown. A manual correction is kept if a later result arrives. Turning suggestions off clears provisional matches and keeps confirmed names. A later helper start does not reuse a number already confirmed in this meeting. A clip with more than one voice, and no separate word times, stays unlabeled.

The local helper and Sortformer weights are optional and are not stored in git. Run `scripts/prepare-speakers.sh` before packaging when this Mac should include them. macOS 13, cloud-only transcription, or a missing helper keeps the normal transcript and does not invent speaker numbers. Ending or discarding the meeting drops the helper process and its temporary state.

## Speech language

In Models & Audio, choose automatic detection for speakers who switch languages between turns. Local and hybrid modes request detection on every segment, even when whisper.cpp starts with a fixed default. If a local service rejects the language field with a validation error, OpenGlance can retry once without it on the same loopback endpoint. Cloud detection omits the language field. For local automatic detection, a pause of 550 ms after at least 1.5 seconds of speech can start a new segment. Set English or Chinese explicitly for short utterances or a single-language meeting. Detection does not translate speech and may miss language switches within a sentence.

## Meeting templates

Choose New meeting in the main window, Start in the overlay, or the session shortcut while idle. Opening the picker and trying a sample capture no audio and make no model request. Use current settings bypasses the presets and retains your saved routing and mounted context.

Internal meetings and technical reviews use both channels and wait for a manual question. Interview and client presets use system playback only, which may include other applications. Candidate mode reacts to likely questions, interviewer mode suggests follow-ups after substantive responses, and client mode also flags potential commitments. Detection uses speech segments and local language cues. It can miss a short question or split a long turn. Only use assistance where permitted.

Select local processing or explicitly confirm a cloud answer destination for this meeting. Presets use local transcription. Choose the exact reference packs to include, up to 4,000 estimated tokens total. Check those materials before enabling automatic cloud replies. Editing or deleting a selected pack removes that pack from the reviewed set, cancels an answer using it and clears cloud consent. Other selected packs and the approved series brief remain available. Content already transmitted cannot be recalled. Custom templates store rules locally and never remember selected packs or cloud consent.

Live only disables meeting archives and snapshot persistence. It cannot revoke any text already sent to a confirmed service. Otherwise, meeting records follow the saved content and format preferences and stay out of the mirror folder. Local automatic notes require saved answers and automatic local summaries. Cloud recaps require separate confirmation. Reusing a template from a JSON record starts a fresh selection.

While a meeting is active or paused, select **+ Materials** in the overlay to review, add or remove packs. The approved series brief stays attached. The combined limit is 12 items and 4,000 estimated tokens, including the brief. Confirm changes for future answers in this meeting only. For a cloud destination, review the endpoint and model and confirm again when changing the selection. Removing everything requires no cloud access. Cancel to keep the previous selection.

## Manual cloud approval

In **Models & Audio**, choose a cloud model, review its destination and save. To avoid approving the same material on each manual mount, enable the option to remember approval and save again. This option starts off. In **Context Packs**, review the pack text, endpoint and model, confirm and mount. Mounting alone sends no data.

OpenGlance remembers one pack revision and destination on this device. You must still choose the pack and mount it each time. Edits, another pack or a different destination require new approval. Automatic answers and materials for a template meeting have separate controls. To revoke reuse, turn the option off and save. You can also choose local processing.

During a meeting, turning off remembered approval takes effect immediately. It detaches the manual cloud pack and cancels pending work using it. This cannot retract text a provider has already received. Other settings remain locked.

## Dictate a question

Allow microphone access in macOS and configure a local speech service. Select the microphone next to the question in the overlay, project search or approved materials. Speak for up to 30 seconds, then choose **Stop**. The text replaces your selection or appears at the caret. Review it and use the existing send or search button. Press **Escape** or **Cancel** to keep your original draft. Tab and Space work with all microphone controls.

During an active microphone meeting, the same input supplies the question instead of adding those samples to the transcript or triggering automatic answers. System audio continues independently. Outside a microphone meeting, dictation opens only the selected microphone. Dictation audio stays in memory and goes only to the configured loopback speech service, even with a cloud answering model. No speech, unavailable permission or a failed service leaves the draft unchanged. Switching projects or closing a panel cancels the pending result.

## Voice notes

In **Archive**, choose **Voice note** after a call when you want to keep a thought without starting another meeting. The panel shows the local speech service before capture. Recording uses the microphone only: it does not start system audio, a meeting, or an automatic answer. Pause, resume, stop, or cancel while the elapsed time is visible. Closing the panel asks before discarding an unsaved take.

Stopping opens an editable title, date, duration, and transcript. A failed transcription keeps the take so you can retry or discard it. **Save text** stores the reviewed words. **Save and keep audio** also stores a local recording, and the duration must match that recording. Later edits do not trim the saved audio. Turning off **Save transcripts** blocks saving until you turn it back on.

Search by title or transcript. Saved notes remain after the app restarts. Play, seek, or remove retained audio. Deleting a note removes its audio and its search entry. A project can be selected, but **Attach text to project** is a separate action: it copies the reviewed text into that project only. It does not copy audio, count the note as a meeting, update the project brief, or expose the note to another project. The attached text is not included in the next meeting until you check it with the other materials. Saved audio stays out of mirrors, exports, and agent access.

## Automatic answers

With automatic answers enabled, the selected input can trigger a question. If another question arrives during an automatic reply or its 2.5-second cooldown, only the newest distinct follow-up waits. It expires after ten seconds. Repeated questions across inputs are suppressed for ten seconds, including changes in case, spacing and trailing punctuation. A manual request, pause, cancellation, failure, settings change or meeting end clears the waiting question.

Automatic requests include the detected question and only explicitly permitted context packs. They omit previous transcript lines and snapshots.

Template sessions ignore common greetings and audio checks. A likely unfinished question can be joined with the next fragment on the same input within six seconds. A hesitation such as “um” or “嗯” does not restart the timer. Pause, capture changes and manual questions prevent reuse across turns.

Sending a question manually clears pending fragments and starts the same cooldown and ten-second echo suppression for automatic answers. You can still explicitly ask again. Reopen the overlay from the main window to restore pointer input. The divider keeps its position while the app stays open. Focus it and press the up or down arrow to adjust it.

## Meeting review

Closing a window hides it. Use the Dock icon to return to the meeting or preferences. During an active or paused meeting, Command-Q restores the interactive overlay. Press Escape to cancel, save and end to review the local record, or confirm discard twice. OpenGlance stays open for review. Quit again when the meeting is closed.

**Save** writes the current meeting and keeps it open. **Save & End** opens the saved record in Archive & Privacy. Use **Back to meetings** to reopen a different record. A failed local write leaves the meeting paused for retry.

## Recover unfinished drafts

While a meeting is active or paused, OpenGlance atomically checkpoints only the content permitted by your retention controls into private local storage (`drafts/` inside the app data directory, owner-only permissions). Live-only meetings and meetings with archiving disabled leave no draft. Audio recordings and snapshot images are never implicitly saved into a draft.

After an unexpected exit, the next launch shows a recovery banner and a **Recoverable Drafts** card in Archive & Privacy so you can **Preview**, **Recover & save**, or **Discard** each draft. Recovery keeps the original meeting ID and timestamp, notes any gaps, never mirrors or uploads implicitly, and never restarts capture or runs a summary automatically. Normal save and discard delete stale checkpoints.

**Pause** stops both inputs immediately. With transcript saving enabled, audio already collected can finish transcription using the configured speech service. You can resume without waiting. Late text stays in the original meeting in speech order and does not trigger a new automatic answer. Saving while paused waits up to eight seconds for pending speech. If a paused save times out, its copy is marked incomplete and a later save can include the remaining text.

If an input disconnects, the other input keeps running. OpenGlance transcribes the last buffered speech from the stopped input without generating a new automatic answer. When transcript saving is enabled, the archive flags the interruption and skips automatic notes. Check the selected device, then pause and resume to reconnect. Silence alone does not mark a recording as incomplete.

When you save and end a meeting with transcript saving enabled, capture stops immediately. OpenGlance waits up to eight seconds for the last speech requests. A timeout or transcription failure marks the archive as incomplete and skips automatic notes. You can still inspect the available text and request notes manually. Discarding a meeting cancels pending work.

If an answer is cut short, the overlay keeps the text received and marks it incomplete. Incomplete answers are excluded from AI meeting notes. A model service error does not copy the service's error body into a meeting record.

New archives use the full meeting ID. Older short filenames still open without migration. OpenGlance writes new files with owner-only permissions on macOS. A mirror service may apply its own permissions. Turning off AI question and answer storage also omits snapshot questions and observations from new exports. Deleting local history leaves mirror copies and independent context packs untouched.

In Local Only mode, configure an OpenAI-compatible loopback model to generate notes automatically after a successful Save & End. Disable this in Archive & Privacy if preferred. Creating notes and follow-ups requires saving AI questions and answers. Opening history never starts inference. Cloud and Hybrid requests require a separate confirmation for each review action.

For local notes or follow-ups over 60,000 input characters, OpenGlance groups the selected evidence into up to 12 ordered sections. A follow-up looks for evidence relevant to the same question in each section, then combines the results into a single answer. Each request must fit the configured model. Section drafts stay in memory. Cancelling or failing a section leaves the existing notes and answers intact. Cloud requests retain the single-request limit.

Choose notes only, transcript only, or the available meeting text for a follow-up. The model receives no image files or audio. Markdown-only archives support transcript extraction from standard OpenGlance entries. Review results live beside the local archive in a private `.review` file and stay out of the optional mirror. Removing the local record also removes its review. A separate context pack you saved from that record remains in your library.

In **Ask about this meeting**, enter `/actions` to request a checklist of commitments, blockers and proposals, or `/followup` to draft an email. Add a focus after the command, for example `/actions launch blockers`. Both use the selected evidence and normal confirmation settings. Check names, dates and sources before sharing. Drafts stay in the review and OpenGlance never sends email.

Enter `/agenda` or `/agenda rollout blockers` in **Ask about this meeting** to draft the next agenda from the selected evidence. In a live meeting, use the same command in the overlay with an attached [series brief](meeting-series.md) or context pack. Turn off **Transcript** to use just the attachment. With **Transcript** on, the request also includes up to 18 recent turns. A focus guides the answer without filtering which evidence is sent. The command uses the normal model destination and consent settings. It never schedules a meeting.

Choose **Draft context from notes** to inspect and edit the draft. Save it, then use **Mount to Session** when you want to use it in another meeting.

In a new review, select a transcript reference such as [T3] to check the original statement. JSON links show local time. For Markdown reviews with numbered evidence, the link uses the UTC clock printed in the file and highlights the matching line. When a turn has a confirmed speaker, the reference also shows the saved name. Markdown requires a label next to the printed time. OpenGlance adds the name locally for display. The saved summary, model request and exported recap stay unchanged. Verify the wording before relying on a claim. Changing the archive or turning off transcript saving disables these links. Legacy notes and notes-only follow-ups keep their original text without new links.

## Private meeting notes

During an active or paused meeting, select **Note** or press **⌘⌥N** in the focused overlay. Type a note and choose **Add** or press Return. Choose **☆** or press **⌘⌥B** to mark the current time without sending a question. The marker links to the latest visible transcript turn. **‹ AI** returns to your question draft. Record a note before ending the meeting. Drafts are temporary.

Save the meeting to keep its notes locally. Select the time beside a note or star to revisit the original turn in a saved JSON or Markdown transcript. New Markdown-only saves link to the exact line, even when two turns have the same timestamp. Older Markdown notes, missing turns and lines that have moved or changed show the time without a link. After the meeting, edit a row and choose **Save**, or confirm deletion. Check **Include in preview** and save to display a personal addition alongside the recap. These unverified additions survive recap regeneration and never enter model input, shared summaries, project briefs, archive mirrors or agent tools.

Live-only meetings leave no saved notes. Discarding a meeting clears unsaved notes. As with transcripts, an earlier manual save remains until you delete that saved meeting.

## Replay meeting audio

In **New meeting**, choose **Keep audio for this meeting** after obtaining consent. It starts unchecked each time, including when reusing a template. This option requires saved transcripts and JSON archives. It is unavailable in live-only and typing modes. The overlay indicates when audio is being kept. Capture uses only the selected sources. Private question dictation is excluded from the meeting microphone track.

Choose **Save & End** to finish the recording. Saving during a meeting only saves the current text and selected attachments. Opening a saved meeting loads the timing index. Use the play button beside a turn to hear it. A recap citation selects the original turn and seeks to its position. The player supports pause, five-second arrow-key steps and 0.75× to 2× speed. Pauses are excluded from the timeline. Recording gaps indicate missing input on a track. An older, deleted or incomplete recording cannot be played.

Audio is a separate local file, about 115 MB per hour, with extra temporary space needed while saving. It is excluded from text exports, archive mirrors, project context and agent access. **Delete recording, keep text** removes the local recording after confirmation. Deleting the session also removes its recording. Imported originals are outside this workflow.

## Export reviewed notes to Notion

Add a top-level plain paragraph with only the word `OpenGlance` to a Notion page. Copy the paragraph link from its block menu. Use a separate integration with read and update access to that page. In saved meeting notes, select **Export to Notion**, paste the block link and a one-time token, and review the exact outgoing text. Close and edit the notes first if anything should stay private. Automatic masking is incomplete.

Confirm one write. The first line identifies the meeting. Keep it intact and reserve the whole paragraph for OpenGlance. Updates overwrite that paragraph, including manual edits. The app never creates pages or appends blocks. If the response is lost, check the page, reenter the token and confirm a retry. Matching content skips the write. Closing the dialog discards the token. Local deletion does not delete exported notes.

## Compact setup and Audio & AI settings

First-run setup opens at `740 × 540` logical pixels (clamped to smaller displays with a 40px margin when space permits). Step 3 (**Audio & AI**) splits into four focused substeps: run mode, audio devices, model services, and data-flow confirmation. Progress dots and stepper buttons let you revisit substeps, and finishing in cloud or hybrid mode always returns to the data-flow confirmation checkbox until accepted.

Daily Settings opens at `880 × 590` logical pixels and stays resizable down to `700 × 500` (or smaller on compact screens). **Models & Audio** uses three segmented tabs — **Mode & Privacy**, **Audio Devices**, and **Speech & Models** — with arrow-key, Home, and End navigation. The **Save** footer stays visible while scrolling. Call reminders live in **Settings → Audio Devices** rather than first-run setup. When saving cloud or hybrid mode without confirmed consent, settings are saved with cloud consent unset and the view navigates to **Mode & Privacy** with the confirmation checkbox focused.

## Select a model

Use **Test & load models** to refresh the configured service's catalog. Discovery sends no meeting text. OpenGlance reads up to 50 pages within ten seconds, removes duplicates and keeps your current selection. If a page fails or a cursor repeats, reload the list or enter the ID manually. A listed model may still lack a required capability, such as image input.

The local field uses a loopback service. Cloud and hybrid language model requests use the selected hosted provider. Switching providers restores the ID you typed for that provider while the app is open. For a new provider, select or enter an ID. Choosing a provider never starts inference.

Project questions use a local model only. Without a valid local model you can search excerpts instead. Turning off **Save answers** disables briefs and meeting note search. You can still search the original text of linked materials. Neither case sends a cloud request.

## Import a recording

In **Archive & Privacy**, choose **Import audio** while no meeting is running. Select a WAV, M4A, MP3, AIFF, CAF or FLAC file up to two hours and 1 GB. The app decodes audio in memory. Check the displayed local service and speech model before choosing **Transcribe**. The service must accept OpenAI-compatible audio requests. Check its own forwarding and retention settings.

The standard path sends 25-second chunks. **Group speakers** sends the whole recording in one request and requires a local service supporting `diarized_json`. Play up to 15 seconds from a segment, enter a name, then optionally apply it to that group. Check individual turns for mistakes. Group numbers have meaning only within a single transcription.

Set the meeting start time and optionally choose a series. **Save as new** requires transcript saving and JSON export. It creates a separate local record with your reviewed names and leaves the source file untouched. The mirror folder is skipped. To compare another pass with the saved version, change the model and transcribe again before closing. Leaving the workspace discards unsaved revisions.

## Local agent access

Open a project, then choose **Manage → Local agent access**. Check the exact text, remove sensitive details from the source before approving, name the client and choose **Authorize**. The preview uses the same local redaction as context packs. Redaction cannot recognize every secret. The label is for your reference. The key is a bearer credential, so use a trusted client and clear the clipboard after copying.

Set `OPENGLANCE_GRANT` in that client's private environment. Launch the executable inside the app bundle with `--mcp` using MCP stdio (2025-11-25). List resources and read `openglance://project/brief` for the approved Markdown and inline [M1] citations. There are no meeting, transcript, draft, credential or write tools. Running the helper does not start the desktop app or capture audio.

Keep the desktop app running. Each read checks the grant, current approved revision and saving preference through a private Unix socket. No network port is opened. Changes to the approved text require a new grant. Reissuing replaces the single active key for the project. **Revoke access** blocks subsequent reads, including on an existing client. Quitting ends all grants. A client may retain text it has already read.

## Local automation

With the same private `OPENGLANCE_GRANT` environment variable, run the app executable with `--brief` for one JSON object containing `apiVersion`, opaque `project` ID and `revision`. Add `--text` to request the approved Markdown with inline references. A denied read exits with status 1. No helper scans your saved sessions.

For repeated reads, use `--brief-api`. Write one JSON object per line on stdin. The default request is `{"apiVersion":1}`. Only `{"apiVersion":1,"includeText":true}` includes the `text` field. Read one JSON reply per line. Errors are `denied` or `invalid_request`. A key cannot select another project. Revocation applies to each request.

To receive a one-time notification, reopen **Manage → Local agent access** after copying your grant. Enter a trusted loopback port (1024–65535), enable one notification and give the separate signing key to the receiver. The next approval of a different revision consumes the subscription. A POST goes to `http://127.0.0.1:<port>/openglance/review` with `apiVersion`, `event` (`brief.approved`), `project` and `revision` only. Verify the lower-case hex HMAC-SHA256 of the raw body in `X-OpenGlance-Signature` with the signing key as UTF-8. Deduplicate by project and revision. No redirects, proxies, automatic retries or inbound network listener. A failed attempt does not undo approval. Disable the webhook, revoke the grant or quit to cancel a pending notification. Reauthorize before reading a new revision.

## Stack

- **Desktop shell & native layer**: Tauri 2 + Rust (`edition = "2024"`)
- **macOS native APIs**: `objc2-app-kit` (`NSPanel`, `NSWindowSharingNone` best-effort request), Core Audio taps (system audio, macOS 14.2+), ScreenCaptureKit (legacy audio and snapshots), `cpal` (microphone)
- **STT / translation / LLM**: Local speech recognition and language models, with optional cloud endpoints and origin-scoped credentials in Keychain
- **UI**: Web frontend (design preview must be approved before application UI code; see [AGENTS.md](../AGENTS.md))

## Status

The macOS app is in active development. See [docs/architecture.md](architecture.md) for the architecture, privacy boundaries, and native acceptance matrix. Capture and sharing behavior must be validated with the target macOS version and meeting client.

## Native Verification Spikes

- `spikes/macos-capture-check/`: Zero-dependency Swift probe verifying `NSPanel` flags, `CGWindowList` sharing state, audio device enumeration, and read-only TCC / `ScreenCaptureKit` availability on the host macOS version.

## Local Prerequisites

- macOS 13.0+ with Xcode Command Line Tools (or full Xcode)
- Rust 1.94+ and Cargo
- Node.js and pnpm (CI uses Node.js 24 and pnpm 11.0.3)

### Build and test locally

Run these checks from the repository root on macOS. The default tests use synthetic meetings and do not need a model key.

```sh
pnpm install --frozen-lockfile
pnpm build
node --test tests/*.test.mjs
cargo test --locked --manifest-path src-tauri/Cargo.toml --lib
```

Use `pnpm tauri dev` to run a development build. The [desktop workflow](../.github/workflows/desktop.yml) also tests native boundaries and packages a development app without distribution credentials.

## Export reviewed minutes

Open a saved meeting and check the recap. Save any edits, select **Notes only** under **Ask about this meeting**, enter `/minutes` or `/导出纪要` and choose **Send**. Pick a new `.md` file. Canceling leaves the command in place. Both JSON and OpenGlance Markdown archives support this local export.

The UTF-8 file contains the recap body with its headings and lists. OpenGlance applies the same secret and local path filtering as the Notion export. It adds no transcript, Q&A log, private notes, attachments or meeting identifiers. Read the file before sharing it. The recap itself may contain names, quotations or other sensitive details.

Keep transcript and answer saving enabled. If the meeting or recap changed, reopen it and check the current version. A recap based on an older transcript must be regenerated and reviewed first. No model or network request is made by the export.

## Export a timed transcript

In an ended meeting, select **Transcript only** under **Ask about this meeting**, enter `/txt` or `/导出转写稿` and choose **Send**. Save a new UTF-8 `.txt` file. The [same local export controls](#export-subtitles) apply to both saved JSON and OpenGlance Markdown. This includes the transcript and saved speaker names. Review the file before sharing it.

Open the file in a text editor. Each row holds elapsed time (`HH:MM:SS.mmm`), speaker and speech, separated by tabs. An empty speaker column means no saved name. Simultaneous turns stay separate. Tabs and line breaks within a field become spaces. The clock uses meeting time even when audio capture paused. Markdown has whole-second precision.

With [timed TXT import](https://github.com/andrewdeng318/OpenGlance/pull/210), select the edited file, set the original meeting start and review names before saving a separate record. Import accepts up to 4 MB, 5,000 turns and starts below two hours. Split longer transcripts and adjust their offsets before importing. The file omits audio and meeting metadata, including the exact end time.

## Export subtitles

Open an ended meeting with a saved JSON or OpenGlance Markdown transcript. In **Ask about this meeting**, select **Transcript only**, enter `/srt` for SubRip or `/vtt` for WebVTT and choose **Send**. Chinese commands include `/导出字幕 srt` and `/导出字幕 vtt`. Choose a new filename in the save dialog. Canceling keeps the command in the field. Existing files stay intact. Reopen the meeting if its transcript changed.

Both **Save transcripts** and **Save answers** must be enabled. The command runs locally and leaves no follow-up. The UTF-8 file contains speech and saved speaker names. It omits notes, questions and answers, screenshots and audio. Anyone with access to the file can read the speech. Deleting a meeting does not delete exported copies.

Timing is approximate. Each cue uses a retained playback position when available, otherwise elapsed transcript time. Markdown times have one-second precision. Turns starting together share a cue. Cues end at the next start, the known end when later than the start, or six seconds, whichever comes first. Review synchronization in your editor before sharing.

## Topic chapters

Open an ended meeting with a saved transcript in JSON or OpenGlance Markdown. Choose **Generate chapters** to split the transcript locally at long pauses, English or Chinese agenda cues and changes in repeated topic words. Continuous speech with no clear changes falls back to length. Titles use words from the discussion. The short excerpt pairs the opening with a closing turn so you can check what changed. The rules can miss a topic or split one too early. Use **Edit** to rename a chapter or change its first and last turns. Click the time to find the transcript and seek retained audio when available. A recording is optional.

In **Ask about this meeting**, choose **Transcript only** and send `/chapters` to list the saved chapters. Try `/chapters test devices` or `/查章节 测试设备`. Each result links to the first turn in that chapter containing all the words, or to its opening if only the title and summary match. The search runs locally, skips broken boundaries and does not save a follow-up. Changing the chapters updates the results. The question field requires **Save answers**.

Star a turn during the call to start a chapter there the next time you choose **Generate chapters**. The opening and up to 59 distinct later starred turns take priority over automatic boundaries. Repeated stars on one turn count once. Only exact links qualify, even when two turns share a timestamp. Ordinary notes and unlinked stars have no effect. Chapter text comes from the transcript. Deleting a star does not change chapters already saved.

When you choose **Merge previous** during a call, notes and stars follow the combined turn, including when you later save only Markdown. In an existing JSON meeting, the same action keeps chapter boundaries, notes and stars linked across consecutive merges. It stores the removed and remaining turn IDs in the transcript without identifying private notes or stars. Chapter titles and summaries stay as written. Earlier merges without these IDs cannot be reconstructed from timestamps.

For a Markdown-only archive, chapter times match the UTC clock printed in the file. Select a time to jump to the original line. The line stays highlighted while it has focus. Only timestamped turns in the initial **Transcript** section are eligible. Quoted transcripts in answers and screenshots are excluded. Changing a line outside OpenGlance can invalidate its chapter link. Edit the boundaries or regenerate the chapters to relink them.

Generating, adding or editing chapters requires **Save transcripts** and **Save answers**. Existing chapters remain readable and removable when either setting is off. Regenerating replaces all chapter edits after a second click. Separate highlights, the transcript and the recording stay intact. Chapters stay local and are removed with the meeting.
