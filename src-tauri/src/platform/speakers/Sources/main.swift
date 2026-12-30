import CoreML
import FluidAudio
import Foundation

// A process belongs to one meeting. Share model weights, never speaker state, across inputs.
let config = SortformerConfig.fastV2_1
let frameSize = 1_280 // 80 ms of mono 16 kHz audio

final class Channel {
    let engine: SortformerDiarizer
    var nextFrame = 0

    init(_ models: SortformerModels) {
        var timeline = DiarizerTimelineConfig.sortformerDefault
        timeline.storeSegments = false
        timeline.maxStoredFrames = 512
        engine = SortformerDiarizer(config: config, timelineConfig: timeline)
        engine.initialize(models: models)
    }

    func classify(_ pcm: Data) throws -> Data {
        var samples = pcm.withUnsafeBytes { raw in
            stride(from: 0, to: raw.count, by: 2).map {
                Float(raw.loadUnaligned(fromByteOffset: $0, as: Int16.self)) / 32768
            }
        }
        let count = (samples.count + frameSize - 1) / frameSize
        // Pad each VAD cut to finalize its last frame without resetting the speaker cache.
        let padded = count + 16
        samples.append(contentsOf: repeatElement(0, count: padded * frameSize - samples.count))
        var labels = Data(repeating: 0, count: count)
        defer { nextFrame += padded }
        guard let result = try engine.process(samples: samples).map({ $0.chunkResult }) else { return labels }
        for i in 0..<count {
            let frame = nextFrame + i - result.startFrame
            guard frame >= 0, frame < result.finalizedFrameCount else { continue }
            let scores = (0..<4).map { result.probability(speaker: $0, frame: frame, numSpeakers: 4) }
            let active = scores.indices.filter { scores[$0] >= 0.45 }
            if active.count > 1 { labels[i] = 5 }
            else if let slot = active.first, scores[slot] >= 0.72 { labels[i] = UInt8(slot + 1) }
        }
        return labels
    }
}

func readExactly(_ size: Int) throws -> Data? {
    var bytes = Data()
    while bytes.count < size {
        guard let chunk = try FileHandle.standardInput.read(upToCount: size - bytes.count),
              !chunk.isEmpty else { return nil }
        bytes.append(chunk)
    }
    return bytes
}

func run() throws {
    guard CommandLine.arguments.count == 2 else { exit(2) }
    let url = URL(fileURLWithPath: CommandLine.arguments[1])
    let model = try MLModel(contentsOf: url, configuration: MLModelConfiguration())
    let models = try SortformerModels(config: config, main: model)
    let channels = [Channel(models), Channel(models)]
    while let header = try readExactly(5) {
        let source = Int(header[0])
        let size = Int(header.withUnsafeBytes { $0.loadUnaligned(fromByteOffset: 1, as: UInt32.self) })
        guard source < 2, size > 0, size <= 16 * 32_000, size.isMultiple(of: 2),
              let pcm = try readExactly(size) else { exit(2) }
        let labels = try autoreleasepool { try channels[source].classify(pcm) }
        try FileHandle.standardOutput.write(contentsOf: labels)
    }
}

do { try run() } catch { exit(1) }
