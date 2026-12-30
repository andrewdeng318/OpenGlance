// swift-tools-version: 6.2
import PackageDescription

let package = Package(
    name: "OpenGlanceSpeakers",
    platforms: [.macOS(.v14)],
    dependencies: [
        .package(url: "https://github.com/FluidInference/FluidAudio.git",
                 revision: "07346bf506b60968f88054d58d21e2e0fd66417a", traits: ["Diarizer"])
    ],
    targets: [
        .executableTarget(name: "OpenGlanceSpeakers", dependencies: ["FluidAudio"], path: "Sources")
    ]
)
