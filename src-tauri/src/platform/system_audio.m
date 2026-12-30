#import <CoreGraphics/CoreGraphics.h>
#import <CoreAudio/CoreAudio.h>
#import <CoreAudio/AudioHardwareTapping.h>
#import <CoreAudio/CATapDescription.h>
#import <CoreMedia/CoreMedia.h>
#import <Foundation/Foundation.h>
#import <ScreenCaptureKit/ScreenCaptureKit.h>
#include <math.h>
#include <stdatomic.h>
#include <unistd.h>

extern bool og_audio_cancelled(const void *token);
extern void og_audio_release_token(const void *token);

@interface OGCaptureGate : NSObject {
@public
    const void *token;
}
@end
@implementation OGCaptureGate
- (void)dealloc {
    if (token) og_audio_release_token(token);
}
@end

static bool OGCancelled(OGCaptureGate *__unsafe_unretained gate) {
    return gate && gate->token && og_audio_cancelled(gate->token);
}

// The HAL writes mono samples on its real-time thread. Only the worker reads.
// Keep the storage alive with the IO block, independently of stream teardown.
enum { OGTapCapacity = 1 << 17 };
@interface OGTapBuffer : NSObject {
@public
    _Atomic uint64_t written, consumed, lost, lastWriteNs, generation;
    _Atomic bool invalid, formatDirty;
    OGCaptureGate *gate;
    float samples[OGTapCapacity];
}
@end
@implementation OGTapBuffer
@end

static void OGWriteTap(OGTapBuffer *__unsafe_unretained ring, const AudioBufferList *input) {
    if (OGCancelled(ring->gate) || atomic_load(&ring->formatDirty) ||
        !input || !input->mNumberBuffers) return;
    const AudioBuffer *buf = &input->mBuffers[0];
    if (input->mNumberBuffers != 1 || buf->mNumberChannels != 1 ||
        buf->mDataByteSize % sizeof(float) != 0) {
        atomic_store(&ring->invalid, true);
        return;
    }
    if (!buf->mData || !buf->mDataByteSize) return;
    size_t n = buf->mDataByteSize / sizeof(float);
    uint64_t write = atomic_load(&ring->written);
    if (write - atomic_load(&ring->consumed) + n > OGTapCapacity) {
        atomic_fetch_add(&ring->lost, 1);
        return;
    }
    const float *pcm = buf->mData;
    for (size_t i = 0; i < n; i++) {
        float v = pcm[i];
        ring->samples[(write + i) % OGTapCapacity] = isfinite(v) ? fminf(1, fmaxf(-1, v)) : 0;
    }
    if (!OGCancelled(ring->gate)) {
        // The single writer publishes the timestamp and cursor as one generation.
        atomic_fetch_add(&ring->generation, 1);
        atomic_store(&ring->lastWriteNs, clock_gettime_nsec_np(CLOCK_UPTIME_RAW));
        atomic_store(&ring->written, write + n);
        atomic_fetch_add(&ring->generation, 1);
    }
}

static UInt32 OGInputRate(AudioStreamBasicDescription format) {
    if (format.mFormatID != kAudioFormatLinearPCM ||
        !(format.mFormatFlags & kAudioFormatFlagIsFloat) ||
        (format.mFormatFlags & kAudioFormatFlagIsBigEndian) ||
        format.mBitsPerChannel != 32 || format.mBytesPerFrame != sizeof(float) ||
        format.mChannelsPerFrame != 1 || !isfinite(format.mSampleRate) ||
        format.mSampleRate < 8000 || format.mSampleRate > 192000 ||
        trunc(format.mSampleRate) != format.mSampleRate) return 0;
    return (UInt32)format.mSampleRate;
}

// ScreenCaptureKit is configured for 48 kHz float PCM. Accept mono, stereo
// interleaved and stereo planar layouts. Do not read a mismatched buffer.
static NSData *OGMonoPCM(const AudioStreamBasicDescription *format,
                          const AudioBufferList *list, size_t frames) {
    if (!format || !list || !frames || frames > 48000 ||
        format->mFormatID != kAudioFormatLinearPCM ||
        !(format->mFormatFlags & kAudioFormatFlagIsFloat) ||
        (format->mFormatFlags & kAudioFormatFlagIsBigEndian) ||
        format->mBitsPerChannel != 32 || format->mSampleRate != 48000 ||
        (format->mChannelsPerFrame != 1 && format->mChannelsPerFrame != 2)) return nil;
    BOOL planar = (format->mFormatFlags & kAudioFormatFlagIsNonInterleaved) != 0;
    uint32_t channels = format->mChannelsPerFrame;
    uint32_t stride = planar ? 1 : channels;
    if (list->mNumberBuffers != (planar ? channels : 1) ||
        format->mBytesPerFrame != stride * sizeof(float)) return nil;
    for (uint32_t i = 0; i < list->mNumberBuffers; i++) {
        const AudioBuffer *buf = &list->mBuffers[i];
        if (!buf->mData || buf->mNumberChannels != stride ||
            buf->mDataByteSize < frames * stride * sizeof(float)) return nil;
    }
    const float *left = list->mBuffers[0].mData;
    const float *right = channels == 1 ? left : planar ? list->mBuffers[1].mData : left + 1;
    NSMutableData *result = [NSMutableData dataWithLength:frames * sizeof(float)];
    float *out = result.mutableBytes;
    for (size_t i = 0; i < frames; i++) {
        float value = (left[i * stride] + right[i * stride]) * 0.5f;
        out[i] = isfinite(value) ? fminf(1, fmaxf(-1, value)) : 0;
    }
    return result;
}

static const AudioObjectPropertyAddress OGInputFormat = { kAudioDevicePropertyStreamFormat,
    kAudioObjectPropertyScopeInput, kAudioObjectPropertyElementMain };

static UInt32 OGDeviceRate(AudioObjectID device) {
    AudioStreamBasicDescription format = {0};
    UInt32 size = sizeof(format);
    if (AudioObjectGetPropertyData(device, &OGInputFormat, 0, NULL, &size, &format) != noErr ||
        size != sizeof(format)) return 0;
    return OGInputRate(format);
}

@interface OGSystemAudio : NSObject <SCStreamOutput, SCStreamDelegate>
@property(nonatomic, strong) OGCaptureGate *gate;
@property(nonatomic, copy) AudioObjectPropertyListenerBlock formatListener;
@property(nonatomic, strong) OGTapBuffer *ring;
@property(nonatomic) AudioObjectID tap;
@property(nonatomic) AudioObjectID device;
@property(nonatomic) AudioDeviceIOProcID io;
@property(nonatomic) UInt32 rate;
@property(nonatomic, strong) SCStream *stream;
@property(nonatomic, strong) NSMutableArray<NSData *> *queue;
@property(nonatomic, strong) NSMutableArray<NSNumber *> *arrivalNs;
@property(nonatomic) uint64_t chunkEndNs;
@property(nonatomic) BOOL stopped;
@property(nonatomic) int status;
@property(nonatomic) uint64_t drops;
@end

@implementation OGSystemAudio
- (void)stream:(SCStream *)stream didStopWithError:(NSError *)error {
    @synchronized(self) { if (!self.stopped) self.status = -2; }
}

- (void)stream:(SCStream *)stream didOutputSampleBuffer:(CMSampleBufferRef)sample
        ofType:(SCStreamOutputType)type {
    if (OGCancelled(_gate) || type != SCStreamOutputTypeAudio || !sample ||
        !CMSampleBufferDataIsReady(sample)) return;
    @autoreleasepool {
        CMItemCount frames = CMSampleBufferGetNumSamples(sample);
        if (frames <= 0) return;
        CMAudioFormatDescriptionRef desc = CMSampleBufferGetFormatDescription(sample);
        if (!desc) return;
        const AudioStreamBasicDescription *fmt = CMAudioFormatDescriptionGetStreamBasicDescription(desc);
        struct { AudioBufferList list; AudioBuffer extra; } buffers = {0};
        CMBlockBufferRef retained = NULL;
        // CoreMedia can reject a larger list even when the storage is sufficient.
        // Query the exact size and keep the allocation bounded to two buffers.
        size_t needed = 0;
        const uint32_t flags = kCMSampleBufferFlag_AudioBufferList_Assure16ByteAlignment;
        OSStatus rc = CMSampleBufferGetAudioBufferListWithRetainedBlockBuffer(
            sample, &needed, NULL, 0, NULL, NULL, flags, NULL);
        NSData *chunk = nil;
        if (rc == noErr && needed >= sizeof(AudioBufferList) && needed <= sizeof(buffers)) {
            rc = CMSampleBufferGetAudioBufferListWithRetainedBlockBuffer(
                sample, NULL, &buffers.list, needed, NULL, NULL, flags, &retained);
            if (rc == noErr) chunk = OGMonoPCM(fmt, &buffers.list, (size_t)frames);
        }
        if (retained) CFRelease(retained);
        @synchronized(self) {
            if (self.stopped || OGCancelled(_gate) || self.status < 0) return;
            if (!chunk) { self.status = -3; return; }
            if (self.queue.count >= 64) {
                [self.queue removeObjectAtIndex:0];
                [self.arrivalNs removeObjectAtIndex:0];
                self.drops++;
            }
            [self.queue addObject:chunk];
            [self.arrivalNs addObject:@(clock_gettime_nsec_np(CLOCK_UPTIME_RAW))];
        }
    }
}

- (void)startLegacyStream:(BOOL)exclude {
    if (!CGPreflightScreenCaptureAccess()) { self.status = -1; return; }
    self.rate = 48000;
    [SCShareableContent getShareableContentExcludingDesktopWindows:YES onScreenWindowsOnly:YES
        completionHandler:^(SCShareableContent *content, NSError *error) {
        @synchronized(self) {
            if (self.stopped || OGCancelled(self.gate)) return;
            SCDisplay *display = content.displays.firstObject;
            if (error || !display) { self.status = -2; return; }
            SCContentFilter *filter = [[SCContentFilter alloc] initWithDisplay:display excludingWindows:@[]];
            SCStreamConfiguration *cfg = [SCStreamConfiguration new];
            cfg.capturesAudio = YES;
            cfg.sampleRate = 48000;
            cfg.channelCount = 1;
            cfg.excludesCurrentProcessAudio = exclude;
            cfg.showsCursor = NO;
            cfg.width = 2;
            cfg.height = 2;
            cfg.minimumFrameInterval = CMTimeMake(1, 1);
            SCStream *stream = [[SCStream alloc] initWithFilter:filter configuration:cfg delegate:self];
            dispatch_queue_t queue = dispatch_queue_create("org.openglance.system-audio", DISPATCH_QUEUE_SERIAL);
            // No screen or microphone output is attached to this stream.
            if (![stream addStreamOutput:self type:SCStreamOutputTypeAudio sampleHandlerQueue:queue error:NULL]) {
                self.status = -2;
                return;
            }
            if (OGCancelled(self.gate)) return;
            self.stream = stream;
            [stream startCaptureWithCompletionHandler:^(NSError *startError) {
                @synchronized(self) {
                    if (self.stopped || OGCancelled(self.gate)) {
                        if (!startError) [stream stopCaptureWithCompletionHandler:nil];
                    } else if (self.status == 0) {
                        self.status = startError ? -2 : 1;
                    }
                }
            }];
        }
    }];
}

- (void)startTap:(CATapDescription *)description API_AVAILABLE(macos(14.2)) {
    self.status = -4;
    description.name = @"OpenGlance System Audio";
    description.privateTap = YES;
    description.muteBehavior = CATapUnmuted;
    if (OGCancelled(_gate)) return;
    OSStatus rc = AudioHardwareCreateProcessTap(description, &_tap);
    if (rc != noErr || !_tap || OGCancelled(_gate)) return;

    // Only the tap is an input. Never attach a microphone or a display.
    NSDictionary *composition = @{
        @kAudioAggregateDeviceNameKey: description.name,
        @kAudioAggregateDeviceUIDKey: NSUUID.UUID.UUIDString,
        @kAudioAggregateDeviceIsPrivateKey: @YES,
        @kAudioAggregateDeviceTapAutoStartKey: @NO,
        @kAudioAggregateDeviceTapListKey: @[@{ @kAudioSubTapUIDKey: description.UUID.UUIDString }]
    };
    rc = AudioHardwareCreateAggregateDevice((__bridge CFDictionaryRef)composition, &_device);
    if (rc != noErr || !_device || OGCancelled(_gate)) return;
    OGTapBuffer *ring = [OGTapBuffer new];
    ring->gate = _gate;
    self.ring = ring;
    AudioObjectPropertyListenerBlock listener = ^(UInt32 n, const AudioObjectPropertyAddress *addresses) {
        atomic_store(&ring->formatDirty, true);
    };
    if (AudioObjectAddPropertyListenerBlock(_device, &OGInputFormat, NULL, listener) != noErr) return;
    self.formatListener = listener;
    self.rate = OGDeviceRate(_device);
    if (!self.rate) { self.status = -3; return; }
    rc = AudioDeviceCreateIOProcIDWithBlock(&_io, _device, NULL,
        ^(const AudioTimeStamp *now, const AudioBufferList *input, const AudioTimeStamp *inputTime,
          AudioBufferList *output, const AudioTimeStamp *outputTime) {
            OGWriteTap(ring, input);
        });
    if (rc != noErr || !_io || OGCancelled(_gate)) return;
    if (AudioDeviceStart(_device, _io) == noErr) self.status = 1;
}

- (void)startExcludingSelf:(BOOL)exclude {
    if (@available(macOS 14.2, *)) {
        NSArray<NSNumber *> *excluded = @[];
        if (exclude) {
            pid_t pid = getpid();
            AudioObjectID process = kAudioObjectUnknown;
            UInt32 size = sizeof(process);
            AudioObjectPropertyAddress address = { kAudioHardwarePropertyTranslatePIDToProcessObject,
                kAudioObjectPropertyScopeGlobal, kAudioObjectPropertyElementMain };
            if (AudioObjectGetPropertyData(kAudioObjectSystemObject, &address, sizeof(pid), &pid,
                                           &size, &process) != noErr || !process) {
                self.status = -4;
                return;
            }
            excluded = @[@(process)];
        }
        [self startTap:[[CATapDescription alloc] initMonoGlobalTapButExcludeProcesses:excluded]];
    } else {
        [self startLegacyStream:exclude];
    }
}
@end

void *og_audio_open(bool exclude, const void *token) {
    @autoreleasepool {
        OGSystemAudio *audio = [OGSystemAudio new];
        OGCaptureGate *gate = [OGCaptureGate new];
        gate->token = token;
        audio.gate = gate;
        audio.queue = [NSMutableArray array];
        audio.arrivalNs = [NSMutableArray array];
        if (!OGCancelled(gate)) [audio startExcludingSelf:exclude];
        return (__bridge_retained void *)audio;
    }
}

UInt32 og_audio_rate(void *handle) {
    return ((__bridge OGSystemAudio *)handle).rate;
}

// Called only by the polling worker. Account for samples still queued behind
// the returned chunk so worker delays do not shift replay relative to the mic.
uint64_t og_audio_age_ns(void *handle) {
    uint64_t end = ((__bridge OGSystemAudio *)handle).chunkEndNs;
    uint64_t now = clock_gettime_nsec_np(CLOCK_UPTIME_RAW);
    return end && now > end ? now - end : 0;
}

// Zero means starting, one means ready. Negative codes are terminal.
static int OGReadAudio(void *handle, float *out, size_t cap, size_t *count, uint64_t *drops, bool drain) {
    @autoreleasepool {
        OGSystemAudio *audio = (__bridge OGSystemAudio *)handle;
        @synchronized(audio) {
            *count = 0;
            // Draining is allowed only after callbacks have closed their input gate.
            if (OGCancelled(audio.gate) != drain) return -2;
            OGTapBuffer *ring = audio.ring;
            if (ring) {
                *drops = atomic_load(&ring->lost);
                // A route can flip twice before polling. Never reuse this generation,
                // even if the current format happens to match the original one.
                if (audio.status == 1 && atomic_load(&ring->formatDirty)) return -5;
                if (atomic_load(&ring->invalid)) return -3;
                if (!out || audio.status != 1) return audio.status;
                uint64_t read = atomic_load(&ring->consumed);
                uint64_t generation = atomic_load(&ring->generation);
                size_t available = atomic_load(&ring->written) - read;
                uint64_t end = atomic_load(&ring->lastWriteNs);
                if ((generation & 1) || generation != atomic_load(&ring->generation)) return 1;
                size_t n = MIN(cap, available);
                for (size_t i = 0; i < n; i++) out[i] = ring->samples[(read + i) % OGTapCapacity];
                if (atomic_load(&ring->formatDirty) || (!drain && OGCancelled(audio.gate))) return 1;
                uint64_t behind = audio.rate ? (available - n) * 1000000000ULL / audio.rate : 0;
                audio.chunkEndNs = end > behind ? end - behind : 0;
                *count = n;
                atomic_store(&ring->consumed, read + n);
                return 1;
            }
            *drops = audio.drops;
            if (!out || audio.status != 1 || audio.queue.count == 0) return audio.status;
            NSData *chunk = audio.queue.firstObject;
            if (chunk.length > cap * sizeof(float)) return -3;
            memcpy(out, chunk.bytes, chunk.length);
            *count = chunk.length / sizeof(float);
            audio.chunkEndNs = audio.arrivalNs.firstObject.unsignedLongLongValue;
            if (audio.arrivalNs.count) [audio.arrivalNs removeObjectAtIndex:0];
            [audio.queue removeObjectAtIndex:0];
            return 1;
        }
    }
}

int og_audio_poll(void *handle, float *out, size_t cap, size_t *count, uint64_t *drops) {
    return OGReadAudio(handle, out, cap, count, drops, false);
}

int og_audio_drain(void *handle, float *out, size_t cap, size_t *count, uint64_t *drops) {
    return OGReadAudio(handle, out, cap, count, drops, true);
}

void og_audio_close(void *handle) {
    @autoreleasepool {
        OGSystemAudio *audio = (__bridge_transfer OGSystemAudio *)handle;
        SCStream *stream;
        @synchronized(audio) {
            audio.stopped = YES;
            stream = audio.stream;
            audio.stream = nil;
            [audio.queue removeAllObjects];
            [audio.arrivalNs removeAllObjects];
        }
        if (@available(macOS 14.2, *)) {
            if (audio.io) {
                if (audio.status == 1) AudioDeviceStop(audio.device, audio.io);
                AudioDeviceDestroyIOProcID(audio.device, audio.io);
            }
            if (audio.formatListener) {
                AudioObjectRemovePropertyListenerBlock(audio.device, &OGInputFormat, NULL, audio.formatListener);
            }
            if (audio.device) AudioHardwareDestroyAggregateDevice(audio.device);
            if (audio.tap) AudioHardwareDestroyProcessTap(audio.tap);
        }
        if (stream) {
            [stream removeStreamOutput:audio type:SCStreamOutputTypeAudio error:NULL];
            [stream stopCaptureWithCompletionHandler:nil];
        }
    }
}
