# Windows meeting preview

This development target uses the existing OpenGlance desktop views. Start with a local speech service and fictional audio. The Windows build has no release signature, automatic updater or published download.

## Choose the sources

- In **Models & Audio**, select the microphone. Windows controls microphone access for desktop apps under **Settings → Privacy & security → Microphone**. OpenGlance cannot grant access or confirm it from a macOS permission badge.
- System audio starts off. Select **WASAPI · system playback** and choose a playback device to include the mix from all apps on that output. **Enable for this meeting** uses the default output for just that session. A microphone-only meeting skips playback. A system-only meeting skips the microphone.
- Get consent before capturing. Check the speech destination and level meters. Recording does not silently switch to the microphone if a playback device is missing. Pause and resume to reopen the default endpoint after a device change. Recheck named devices in settings if a route has disappeared.
- API keys use Windows Credential Manager. Meeting records and optional audio stay under the app data directory. The configured speech and answer services still receive the material described by the selected mode.

## Voice notes and in-app dictation

Choose **Record** in [Voice notes](guide.md#voice-notes) or use [dictation](guide.md#dictate-a-question) in the composer. These actions use local speech. Neither turns on system playback. If the meeting already uses the microphone, dictation diverts the question from that stream. Otherwise, a new request uses the selected input. For an unavailable microphone, check the device and [Windows desktop microphone access](https://support.microsoft.com/en-us/windows/privacy/turn-on-app-permissions-for-your-microphone-in-windows). OpenGlance cannot change the Windows privacy setting.

## Build and verify

Use a Windows x64 development machine with the Tauri prerequisites, WebView2, stable Rust, Node 24 and pnpm 11.0.3. Run in Git Bash from the repository root.

```bash
pnpm install --frozen-lockfile
node node_modules/@tauri-apps/cli/tauri.js build --ci --debug --no-sign --bundles nsis -- --locked
```

CI installs the unsigned NSIS output from `src-tauri/target/debug/bundle/nsis/` in a temporary directory on a disposable Windows runner. It compares every installed executable byte with the development build after accounting for [Tauri’s NSIS bundle marker](https://github.com/tauri-apps/tauri/blob/dev/crates/tauri-bundler/src/bundle.rs). It then starts the installed CLI to verify that a missing project grant denies access. The job does not publish artifacts or start a recording.

For acceptance, install in an isolated test profile, then record a fictional two-source call. Show and hide the overlay, pause for a distinct phrase, resume and save. Reopen after restart and check both speakers and the missing paused phrase. Try a microphone-only session with playback running, then a system-only session with microphone access off. Record results and Windows version in [#97](https://github.com/andrewdeng318/OpenGlance/issues/97) without personal data.

## Limits

No local Unix socket grants for the brief CLI, macOS-only calendar, app reminders, single-window snapshots, linked file notes, Core ML speaker helper, local media import or automatic input switching. Overlay protection depends on the capture client. Keep sensitive windows out of shared content. The runner check does not establish audio routing or interactive desktop behavior on a user device.
