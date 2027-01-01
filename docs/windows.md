# Windows meeting preview

This development target uses the existing OpenGlance desktop views. Start with a local speech service and fictional audio. The Windows build has no release signature, automatic updater or published download.

## Choose the sources

- In **Models & Audio**, select the microphone. Windows controls microphone access for desktop apps under **Settings → Privacy & security → Microphone**. OpenGlance cannot grant access or confirm it from a macOS permission badge.
- System audio starts off. Select **WASAPI · system playback** and choose a playback device to include the mix from all apps on that output. **Enable for this meeting** uses the default output for just that session. A microphone-only meeting skips playback. A system-only meeting skips the microphone.
- Get consent before capturing. Check the speech destination and level meters. Recording does not silently switch to the microphone if a playback device is missing. If you select **System Default**, the active call follows changes to that Windows endpoint. The microphone and enabled playback stream follow their own defaults. A named device stays pinned.
- API keys use Windows Credential Manager. Meeting records and optional audio stay under the app data directory. The configured speech and answer services still receive the material described by the selected mode.

When you switch headsets, check both level meters. A switch can leave a brief gap. The app finishes the previous utterance before processing audio at the new rate. If the new endpoint cannot open after bounded retries, check Windows settings and pause and resume the meeting. Pausing or ending stops further retries.

## Prepare from an invitation

Save an invitation to a local fixed or removable drive. Open **New meeting → Calendar → Choose .ics file**. Pick one UTF-8 [iCalendar](https://www.rfc-editor.org/rfc/rfc5545) file up to 1 MB. Choose a meeting and select **Prepare meeting**. Check the suggested project and [preview its brief](meeting-series.md#prepare-from-calendar). You can also enter a title manually.

OpenGlance reads up to 100 ongoing and upcoming meetings starting within two hours. Include both `DTSTART` and `DTEND` in UTC, floating local time or a supported named time zone. All-day events, unknown zones, ambiguous or nonexistent local times and cancellations are skipped. If the file has no supported meetings, check the invitation in your calendar app. Choose the file again to refresh it.

A daily stand-up or weekly review can use one [recurrence rule](https://www.rfc-editor.org/rfc/rfc5545#section-3.3.10) and a unique `UID`. For example, `RRULE:FREQ=WEEKLY;BYDAY=MO,TU,WE,TH,FR` schedules weekdays. The first start must match the rule. Local start times follow seasonal clock changes. The duration stays the same as the first meeting, up to 12 hours.

- Use `DAILY` or `WEEKLY` with optional `INTERVAL`, plain weekday codes in `BYDAY` and a week start in `WKST`. End with either `COUNT` or an inclusive `UNTIL`. Use a UTC cutoff for named zones and UTC meetings, or a floating cutoff for floating times.
- A timed `EXDATE` skips an occurrence without extending the count. Other rules, additional dates and series with separate overrides or duplicate IDs are skipped. Check moved meetings in the original calendar.
- The file reader checks up to 100,000 calendar days across all rules. Long series with a count can reach that limit. Select a smaller invitation if needed.

For `TZID`, use an IANA region such as `Asia/Shanghai` or `America/New_York`. OpenGlance converts the start and end separately with the [bundled time zone data](https://docs.rs/chrono-tz/0.10.4/chrono_tz/). It does not load custom `VTIMEZONE` rules or fetch time zone URLs. Do not combine `TZID` with a UTC `Z` suffix.

These Outlook names use [Unicode CLDR world mappings](https://github.com/unicode-org/cldr/blob/main/common/supplemental/windowsZones.xml). Each entry ends with `Standard Time`, including dates during daylight saving time.

- Asia and Australia support China, Singapore, Taipei, Tokyo, Korea and AUS Eastern.
- Europe supports GMT and W. Europe.
- North America supports Eastern, Central, Mountain and Pacific.

Only the title, times and available attendee display names are used for preparation. Check the title before saving a meeting. The reader ignores invitation notes, attachments and links. Join from the original invitation. Choosing a file never changes the calendar or starts recording. No Windows calendar permission or account connection is required.

## Private notes and highlights

Focus the overlay during an active or paused meeting. Press **Ctrl+Shift+N** to open [private notes](guide.md#private-meeting-notes) and **Ctrl+Shift+B** to star the current moment. Press Enter to add a note or Escape to return to the question. These shortcuts work only in the overlay. Close a snapshot preview or dialog first.

## Voice notes and in-app dictation

Choose **Record** in [Voice notes](guide.md#voice-notes) or use [dictation](guide.md#dictate-a-question) in the composer. These actions use local speech. Neither turns on system playback. If the meeting already uses the microphone, dictation diverts the question from that stream. Otherwise, a new request uses the selected input. For an unavailable microphone, check the device and [Windows desktop microphone access](https://support.microsoft.com/en-us/windows/privacy/turn-on-app-permissions-for-your-microphone-in-windows). OpenGlance cannot change the Windows privacy setting.

## Import a recording

Open **Archive & Privacy → Import audio** outside a meeting. Choose a local WAV, AIFF, CAF, M4A, MP3 or FLAC file. The Windows reader uses [Symphonia](https://crates.io/crates/symphonia) to decode common PCM, AAC, ALAC, MP3 and FLAC audio. Container support depends on the codec. Use an unprotected PCM WAV if a file cannot be read. Files are limited to 1 GiB and two hours. The decoder accepts one to eight channels at a fixed sample rate between 8 and 384 kHz.

The reader mixes channels to mono and converts to 16 kHz in memory. It leaves the original untouched and starts neither capture nor transcription. Check the local speech destination, then [transcribe and review the recording](guide.md#import-a-recording). Saving another pass creates a separate record. The Windows job checks a generated stereo WAV and the saved revision workflow. The interactive picker and a live speech service still need release verification.

## Link a project note

Choose **Materials → Add source → Choose note** and select a local Markdown brief. Use **Choose synced file** for a regular file already available locally under a provider label. [Compare and approve changes](project-sources.md#obsidian-and-markdown) before using them in a meeting. **Revoke** drops the project copy and leaves the original file in place.

Select a UTF-8 file up to 200 KB on a local fixed or removable drive. Network shares, mapped network drives, alternate streams, symbolic links, directory junctions and cloud placeholders are unsupported. Some sync clients mark even downloaded files or folders as reparse points. In that case, save a separate ordinary local copy and select it. Updating the original will not change that copy.

The Windows job exercises temporary project notes, provider labels, approval, refresh, removal and a folder replaced by a junction. Native picker interaction and specific sync clients still need manual verification.

## Read an approved project brief

Open the project and use [Manage → Local agent access](guide.md#local-agent-access). Review the exact brief, name your local client and authorize it. Keep OpenGlance running. Give only that client the current grant in its private `OPENGLANCE_GRANT` environment. Never paste a key into a command, log or issue.

Use the installed `openglance.exe` with `--brief` for the project ID and revision. Add `--text` to read the approved brief with its inline citations. Use [`--brief-api`](guide.md#local-automation) for JSON lines or `--mcp` for the read-only resource `openglance://project/brief`. Neither client opens an archive or starts a meeting.

Each lookup uses a fresh local [Windows named pipe](https://learn.microsoft.com/en-us/windows/win32/ipc/named-pipe-security-and-access-rights) connection. The desktop checks the key, approved revision and saving preference. No TCP port is opened. Revoke or reissue access to invalidate the previous key, including for a running client. A changed brief needs a new grant. Copies already read by a client remain with it.

## Build and verify

Use a Windows x64 development machine with the Tauri prerequisites, WebView2, stable Rust, Node 24 and pnpm 11.0.3. Run in Git Bash from the repository root.

```bash
pnpm install --frozen-lockfile
node node_modules/@tauri-apps/cli/tauri.js build --ci --debug --no-sign --bundles nsis -- --locked
```

CI installs the unsigned NSIS output from `src-tauri/target/debug/bundle/nsis/` in a temporary directory on a disposable Windows runner. It compares every installed executable byte with the development build after accounting for [Tauri’s NSIS bundle marker](https://github.com/tauri-apps/tauri/blob/dev/crates/tauri-bundler/src/bundle.rs). It then starts the installed CLI to verify that a missing project grant denies access. The job does not publish artifacts or start a recording.

For acceptance, install in an isolated test profile, then record a fictional two-source call. Show and hide the overlay, pause for a distinct phrase, resume and save. Reopen after restart and check both speakers and the missing paused phrase. Change the default microphone and output separately, keeping the other route active. Repeat with a named device and confirm it stays pinned. Try a microphone-only session with playback running, then a system-only session with microphone access off. Record results and Windows version in [#97](https://github.com/andrewdeng318/OpenGlance/issues/97) without personal data.

## Limits

Direct calendar account access, joining from the calendar, app reminders, single-window snapshots and the Core ML speaker helper remain macOS-only. Overlay protection depends on the capture client. Keep sensitive windows out of shared content. The runner check does not establish audio routing or interactive desktop behavior on a user device.
