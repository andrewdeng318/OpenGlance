# Bilingual call verification

For #31 and #42, use a private test call with two isolated endpoints, synthetic speech and no other participants or desktop audio. Test only with permission. Use a dedicated Mac or test account. Never upload audio, screenshots, app data, paths, account names or device identifiers to the issue.

## Prepare two tracks

On macOS with Python 3 and the Samantha and Tingting system voices already installed, run from the repository root.

```sh
work=$(mktemp -d)
python3 tests/bilingual-call.py "$work/tracks"
```

The script writes to a new directory, without playback, microphone access or network calls. Each WAV is mono PCM16 at 16 kHz. The remote endpoint sends `remote.wav` into the call. Use a separate player positioned near the microphone for `near.wav`, so local speech does not enter system playback. Start both together. Each track lasts 56 seconds. Single-turn files are for offline recognition checks only.

| Start (s) | Source | Language | Cue |
| --- | --- | --- | --- |
| 0 | Remote | English | Train |
| 7 | Near | Mandarin | Station |
| 14 | Remote | Mandarin | Boxes |
| 21 | Near | English | Tickets |
| 28 | Remote | English | Map |
| 35 | Near | Mandarin | Tickets |
| 42 | Remote | Mandarin | Park |
| 49 | Near | English | Last stop |

## Hardware pass

Set the microphone to **System Default** for the switch test. Change both macOS Sound settings, not just the output. A named microphone stays pinned. Check that a freshly opened input waits for a signal before showing active. If the system keeps switching, record whether a manual pause and resume was needed.

1. On macOS 14.2 or later, confirm Screen Recording is off for the tested app. Record system audio and microphone permission states separately. Use native system audio, a local speech service with automatic language detection, a local translation endpoint and no automatic answers. Use the same app identity before and after the test update.
2. Capture the two tracks through the test call. Compare each input meter with its expected cues. Switch from the physical headset to the built-in input and output at 18 seconds. Switch back at 39 seconds. Record the elapsed time until the first valid signal for each input, missed turns, repeats and any pause or resume needed. Silence between turns is expected.
3. Repeat with an unavailable isolated local translation endpoint. Do not stop a shared service. Confirm original captions continue even when translations fail. Check both channels and compare the saved timestamps with the cue order before and after each switch. Note a missing cue explicitly rather than estimating its time.
4. After updating the test build, repeat with permissions unchanged. Check actual input activity against the indicators. Stop if a broader permission is required. Record untested cases as pending.

## Report on the issues

| Field | Observed value |
| --- | --- |
| macOS and app versions before / after | Pending |
| Input / output classes and permission states | Pending |
| Both sides captured with screen permission off (#31) | Pending |
| Headset to built-in and back, recovery seconds per input | Pending |
| Cue gaps, duplicates and timestamp order | Pending |
| Original speech with translator unavailable | Pending |
| Input indicators after update | Pending |
| Speaker echo suppression: remote-only single line, barge-in kept, mic-only unchanged (#112) | Pending |

## Speaker echo check (#112)

On a Mac without headphones (built-in speakers and microphone), use synthetic speech only and confirm all three outcomes in one dual-source session:

1. **Remote speech only**: play a synthetic phrase through system output while the microphone is open; verify the overlay and saved transcript show one line rather than two.
2. **Double-talk barge-in**: play remote synthetic speech while speaking a short interjection near the microphone (including brief words); verify the local interjection is preserved in the transcript.
3. **Microphone only and pause/resume**: mute system playback, speak into the microphone, then pause and resume; verify normal local transcription continues without stale echo suppression.

Attach only anonymous observations. Generated files, automated tests, offline recognition, virtual devices and a successful build cannot independently qualify as a hardware pass.
