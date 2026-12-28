import AppKit
import AVFoundation
import CoreGraphics
import Foundation
import ScreenCaptureKit

struct ProbeReport: Codable {
    let macosVersion: String
    let architecture: String
    let screenCapturePreflight: Bool
    let microphoneAuthStatus: String
    let audioInputDevices: [String]
    let panelSharingNoneRequested: Int
    let panelSharingNoneReadback: Int
    let windowServerSharingStateNone: Int?
    let windowServerSharingStateReadOnly: Int?
    let nonActivatingFlagSet: Bool
    let collectionBehaviorRaw: UInt
    let sckQueryStatus: String
    let sckWindowCount: Int?
    let sckPanelNonePresentInList: Bool?
    let sckPanelReadOnlyPresentInList: Bool?
    let sckCaptureNoneDetectedMarker: Bool?
    let sckCaptureReadOnlyDetectedMarker: Bool?
    let notes: [String]
}

func authStatusLabel(_ status: AVAuthorizationStatus) -> String {
    switch status {
    case .notDetermined: return "not_determined"
    case .restricted: return "restricted"
    case .denied: return "denied"
    case .authorized: return "authorized"
    @unknown default: return "unknown"
    }
}

func windowServerSharingState(windowID: CGWindowID) -> Int? {
    guard let list = CGWindowListCopyWindowInfo([.optionIncludingWindow], windowID) as? [[String: Any]],
          let entry = list.first,
          let state = entry[kCGWindowSharingState as String] as? NSNumber else {
        return nil
    }
    return state.intValue
}

func imageContainsMagentaMarker(_ image: CGImage) -> Bool {
    guard let provider = image.dataProvider, let data = provider.data, let ptr = CFDataGetBytePtr(data) else {
        return false
    }
    let bytesPerPixel = image.bitsPerPixel / 8
    if bytesPerPixel < 3 {
        return false
    }
    let width = image.width
    let height = image.height
    let bytesPerRow = image.bytesPerRow
    let isBGRA = image.bitmapInfo.contains(.byteOrder32Little)
    var hits = 0
    let stepX = max(1, width / 120)
    let stepY = max(1, height / 120)
    var y = 0
    while y < height {
        var x = 0
        while x < width {
            let offset = y * bytesPerRow + x * bytesPerPixel
            let r: UInt8
            let g: UInt8
            let b: UInt8
            if isBGRA {
                b = ptr[offset]
                g = ptr[offset + 1]
                r = ptr[offset + 2]
            } else {
                r = ptr[offset]
                g = ptr[offset + 1]
                b = ptr[offset + 2]
            }
            if r > 220 && g < 40 && b > 170 {
                hits += 1
                if hits >= 8 {
                    return true
                }
            }
            x += stepX
        }
        y += stepY
    }
    return false
}

@MainActor
func makeProbePanel(sharingType: NSWindow.SharingType, origin: NSPoint) -> NSPanel {
    let rect = NSRect(origin: origin, size: NSSize(width: 140, height: 60))
    let panel = NSPanel(
        contentRect: rect,
        styleMask: [.borderless, .nonactivatingPanel],
        backing: .buffered,
        defer: false
    )
    panel.isFloatingPanel = true
    panel.level = .floating
    panel.backgroundColor = NSColor(srgbRed: 1.0, green: 0.0, blue: 0.8, alpha: 1.0)
    panel.isOpaque = true
    panel.hasShadow = false
    panel.ignoresMouseEvents = true
    panel.sharingType = sharingType
    panel.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .ignoresCycle]
    panel.orderFrontRegardless()
    return panel
}

@MainActor
func runProbe() async -> ProbeReport {
    let app = NSApplication.shared
    app.setActivationPolicy(.prohibited)

    let macosVersion = ProcessInfo.processInfo.operatingSystemVersionString
    #if arch(arm64)
    let arch = "arm64"
    #else
    let arch = "x86_64"
    #endif

    let screenPreflight = CGPreflightScreenCaptureAccess()
    let micStatus = authStatusLabel(AVCaptureDevice.authorizationStatus(for: .audio))
    let discovery = AVCaptureDevice.DiscoverySession(
        deviceTypes: [.microphone, .external],
        mediaType: .audio,
        position: .unspecified
    )
    let audioDevices = discovery.devices.map { $0.localizedName }

    let origin = NSPoint(x: 40, y: 40)
    let panelNone = makeProbePanel(sharingType: .none, origin: origin)
    let panelReadOnly = makeProbePanel(sharingType: .readOnly, origin: NSPoint(x: 200, y: 40))
    try? await Task.sleep(nanoseconds: 250_000_000)

    let idNone = CGWindowID(panelNone.windowNumber)
    let idReadOnly = CGWindowID(panelReadOnly.windowNumber)
    let wsNone = windowServerSharingState(windowID: idNone)
    let wsReadOnly = windowServerSharingState(windowID: idReadOnly)
    let readbackNone = panelNone.sharingType.rawValue
    let nonActivating = panelNone.styleMask.contains(.nonactivatingPanel)
    let behaviorRaw = panelNone.collectionBehavior.rawValue

    var sckStatus = "skipped_no_permission"
    var sckWindowCount: Int? = nil
    var sckNoneListed: Bool? = nil
    var sckReadOnlyListed: Bool? = nil
    var sckNoneCaptured: Bool? = nil
    var sckReadOnlyCaptured: Bool? = nil
    var notes: [String] = [
        "Read-only probe: does not request TCC prompts or steal focus.",
        "Even if ScreenCaptureKit omits or blurs a panel here, third-party clients (Zoom, Teams, Chrome) must be verified separately."
    ]

    if screenPreflight {
        do {
            let content = try await SCShareableContent.excludingDesktopWindows(false, onScreenWindowsOnly: false)
            sckStatus = "ok"
            sckWindowCount = content.windows.count
            sckNoneListed = content.windows.contains { $0.windowID == idNone }
            sckReadOnlyListed = content.windows.contains { $0.windowID == idReadOnly }

            if let display = content.displays.first {
                let filterAll = SCContentFilter(display: display, excludingWindows: [])
                let cfg = SCStreamConfiguration()
                cfg.width = 480
                cfg.height = 180
                cfg.sourceRect = CGRect(x: 0, y: display.height - 180, width: 480, height: 180)
                cfg.showsCursor = false

                panelReadOnly.orderOut(nil)
                panelNone.orderFrontRegardless()
                try? await Task.sleep(nanoseconds: 150_000_000)
                let imgNone = try await SCScreenshotManager.captureImage(contentFilter: filterAll, configuration: cfg)
                sckNoneCaptured = imageContainsMagentaMarker(imgNone)

                panelNone.orderOut(nil)
                panelReadOnly.orderFrontRegardless()
                try? await Task.sleep(nanoseconds: 150_000_000)
                let imgRO = try await SCScreenshotManager.captureImage(contentFilter: filterAll, configuration: cfg)
                sckReadOnlyCaptured = imageContainsMagentaMarker(imgRO)
            } else {
                notes.append("No active SCDisplay returned by ScreenCaptureKit.")
            }
        } catch {
            sckStatus = "error: \(error.localizedDescription)"
        }
    } else {
        notes.append("Screen Recording permission not granted to this process; pixel capture comparison skipped.")
    }

    panelNone.close()
    panelReadOnly.close()

    return ProbeReport(
        macosVersion: macosVersion,
        architecture: arch,
        screenCapturePreflight: screenPreflight,
        microphoneAuthStatus: micStatus,
        audioInputDevices: audioDevices,
        panelSharingNoneRequested: Int(NSWindow.SharingType.none.rawValue),
        panelSharingNoneReadback: Int(readbackNone),
        windowServerSharingStateNone: wsNone,
        windowServerSharingStateReadOnly: wsReadOnly,
        nonActivatingFlagSet: nonActivating,
        collectionBehaviorRaw: behaviorRaw,
        sckQueryStatus: sckStatus,
        sckWindowCount: sckWindowCount,
        sckPanelNonePresentInList: sckNoneListed,
        sckPanelReadOnlyPresentInList: sckReadOnlyListed,
        sckCaptureNoneDetectedMarker: sckNoneCaptured,
        sckCaptureReadOnlyDetectedMarker: sckReadOnlyCaptured,
        notes: notes
    )
}

@main
struct MacOSCaptureCheck {
    static func main() async {
        let report = await runProbe()
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.prettyPrinted, .sortedKeys]
        if let data = try? encoder.encode(report), let text = String(data: data, encoding: .utf8) {
            print(text)
        } else {
            fputs("Failed to encode probe report\n", stderr)
            exit(1)
        }
    }
}
