# macOS Capture & Sharing-State Spike

Zero-dependency Swift probe to check what the host macOS version actually reports for:

- `CGPreflightScreenCaptureAccess()` (read-only, no prompt)
- `AVCaptureDevice.authorizationStatus(for: .audio)` and audio input device enumeration
- `NSPanel` `.nonactivatingPanel`, `collectionBehavior`, and `sharingType = .none` readback
- WindowServer `kCGWindowSharingState` for `.none` vs `.readOnly`
- When Screen Recording access is already granted to the caller, whether a distinctive magenta marker panel with `sharingType = .none` still appears in `SCShareableContent` or `SCScreenshotManager.captureImage`

## Run

```bash
swiftc -parse-as-library -O -o /tmp/openglance-capture-check \
  spikes/macos-capture-check/main.swift \
  -framework AppKit -framework AVFoundation -framework CoreGraphics -framework ScreenCaptureKit
/tmp/openglance-capture-check
```

## Limits

- Does not test Zoom, Teams, browser Meet, or QuickTime directly.
- Does not replace testing a signed, notarized `.app` bundle with its final Bundle ID and Hardened Runtime entitlements.
