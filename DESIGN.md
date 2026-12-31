# OpenGlance desktop design

OpenGlance helps people follow a conversation, ask a question, and revisit a saved meeting. Follow [Apple Human Interface Guidelines](https://developer.apple.com/design/human-interface-guidelines/) for macOS window conventions and keyboard controls. The dimensions here are project decisions for a compact Tauri window. The reference concept and the December 29 Helium design brief inform the layout.

## Visual system

- Use the existing theme in `src/styles/tokens.css`. Light is the initial preference. Support dark and system appearance. Use `--font-sans` for 13px body text at 1.5 line height, 11–12px metadata, and tabular time. Use `--font-mono` for technical identifiers.
- Use `--overlay-text-bg`, `--surface-1`, `--win-divider`, `--text-1` and `--text-2` for surfaces, rules and type. Use accent for primary actions, emerald for live recording, amber for paused or incomplete, and rose for errors. Pair color with text or icons.
- Use a 16px window radius, 6–8px controls, 4–8px gaps, 10–12px gutters and the existing overlay shadow. Keep 24px buttons and visible keyboard focus. Respect reduced motion, contrast and transparency preferences.

## Interactions

- At 520×440, use a 42px status row and 34px action row. Preserve the 10px keyboard-operable splitter. Keep both panes visible down to 340px. Hide secondary labels before losing controls. Show elapsed active time and both channel indicators. Keep a visible restore action in the collapsed window.
- Keep the last answer readable under a waiting indicator. Distinguish streaming, cancellation and failure. Preserve input, transcript inclusion choice and scroll position through updates. Keep the snapshot destination, scope and confirmation accessible in a short window.
- Protect open meetings from accidental quit. Restore an interactive overlay, focus Cancel in the existing end row and let Escape dismiss it. Confirm discarding separately. Never present a second prompt while saving.
- Saving keeps the meeting open. Save and end opens the exact local record. An unsuccessful write preserves the paused session. Reading history and drafting a context pack must not invoke a model. Show a back action and require explicit confirmation before removing a saved session.
- Keep the provider catalog separate from manually entered model IDs. Support keyboard selection, empty discovery, slow connections and stale responses.
- Refresh permission indicators on focus without requesting access. Preserve the last known indicators on check failure and offer a retry. Keep microphone access separate from system audio and snapshots. Only show the request action when access is missing.
- In a saved meeting, show the back action, time, archive result, editable notes, scoped follow-ups and original evidence in that order. Place the model and scope next to the action. Require one-time confirmation for each cloud request and never restore that confirmation from a draft. Keep unsaved edits with the corresponding meeting in memory only.

## Question dictation

Place a 26px microphone between the question field and its existing controls. Use the same row in the overlay and both project composers, including the series shadow root. On start, replace the controls with an emerald listening indicator, elapsed seconds, Stop and Cancel. Show the live meeting label when sharing its input. Keep Cancel available while transcribing and bind Escape to this row first. An amber inline message returns the user to their unchanged draft on failure. Preserve the selection across overlay updates. Never send on Stop.

## GitHub issue sheet

Keep the saved action visible beneath a 565px series dialog. Use a read-only title, destination, exact body preview and one-use token input. Keep the only create action in the footer. Use text with the existing notice style for pending and conflicting states. Refresh is read-only. Adopting a status requires a separate button in both themes.

## Meeting setup

Use a two-column chooser with a preset rail, explicit interview role, four behavior cards and a persistent action row. Present the input source, trigger, reply style and recap sections before capture. Keep the meeting-only system audio control separate from the saved device setting. Synthetic trials never activate the microphone or send a prompt. A new selection resets materials and cloud permission. The overlay preserves the active trigger and live-only indicator at narrow widths.

## Meeting series

Use the existing meeting dialog with a 188px series rail (164px at 800px and below), a 20px heading, and a scrollable brief or meeting list. Blue marks the active series, primary action and numbered source links. Always pair status colors with text. Open cited notes in a side drawer. Keep archived records, draft labels and the approved brief distinct. Preview exactly what the next meeting will receive and offer a link-only option.

In meeting setup, use the existing segmented control for the entire series or a single follow-up. Show eligible meetings newest first. The follow-up card puts open work and disputes first, then current decisions. Its numbered references open the source notes locally. A separate link-only checkbox removes the brief from the next request. Keep the selection action visible while long notes scroll.

In **Ask materials**, keep the series selector and numbered approved sources in the rail. Show the answer above the selected excerpt, with a timestamp and a text badge for its status. Keep the question field and destination visible while scrolling. Blue citation buttons select an exact passage. Amber flags incomplete evidence or keyword-only matches. Clear the question and answer when switching series.

In **Search & ask**, rank passages as the question changes. Keep pins first, explicit exclusions visible, and the question, checked references and local destination together. Use a text warning for date discrepancies or missing support. Keep a manual mode.

## Acceptance

Use synthetic sessions with distinct IDs and long labels. Exercise 340, 400 and 520px overlays, light and dark, plus the 760px minimum preferences window. Verify keyboard and pointer resizing, pending requests, archive navigation, empty states and failures. Browser results do not establish macOS capture permissions, microphone behavior or native signing.

## Private notes

Switch the overlay composer in place. Distinguish a private draft from an AI question with a warm background, a private placeholder and a return button. Keep the add and highlight actions reachable at 340px. In saved meetings, show time links and editable notes separately from the AI output. Label opted-in additions as personal and unverified.

## Meeting playback

Keep the opt-in beside the per-meeting storage controls. Show the active choice in the overlay. In saved sessions, use a compact player above the recap, a time link beside each indexed turn, and the existing accent for the current row. Expose channel gaps as text. Keep confirmation inline and name exactly what deletion preserves.
