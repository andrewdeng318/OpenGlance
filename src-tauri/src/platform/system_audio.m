#import <CoreGraphics/CoreGraphics.h>
#import <CoreMedia/CoreMedia.h>
#import <Foundation/Foundation.h>
#import <ScreenCaptureKit/ScreenCaptureKit.h>
#include <math.h>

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

@interface OGSystemAudio : NSObject <SCStreamOutput, SCStreamDelegate>
@property(nonatomic, strong) SCStream *stream;
@property(nonatomic, strong) NSMutableArray<NSData *> *queue;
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
    if (type != SCStreamOutputTypeAudio || !sample || !CMSampleBufferDataIsReady(sample)) return;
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
            if (self.stopped || self.status < 0) return;
            if (!chunk) { self.status = -3; return; }
            if (self.queue.count >= 64) {
                [self.queue removeObjectAtIndex:0];
                self.drops++;
            }
            [self.queue addObject:chunk];
        }
    }
}

- (void)startExcludingSelf:(BOOL)exclude {
    if (!CGPreflightScreenCaptureAccess()) { self.status = -1; return; }
    [SCShareableContent getShareableContentExcludingDesktopWindows:YES onScreenWindowsOnly:YES
        completionHandler:^(SCShareableContent *content, NSError *error) {
        @synchronized(self) {
            if (self.stopped) return;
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
            self.stream = stream;
            [stream startCaptureWithCompletionHandler:^(NSError *startError) {
                @synchronized(self) {
                    if (self.stopped) {
                        if (!startError) [stream stopCaptureWithCompletionHandler:nil];
                    } else if (self.status == 0) {
                        self.status = startError ? -2 : 1;
                    }
                }
            }];
        }
    }];
}
@end

void *og_audio_open(bool exclude) {
    @autoreleasepool {
        OGSystemAudio *audio = [OGSystemAudio new];
        audio.queue = [NSMutableArray array];
        [audio startExcludingSelf:exclude];
        return (__bridge_retained void *)audio;
    }
}

// Zero means starting, one means ready. Negative codes are terminal.
int og_audio_poll(void *handle, float *out, size_t cap, size_t *count, uint64_t *drops) {
    @autoreleasepool {
        OGSystemAudio *audio = (__bridge OGSystemAudio *)handle;
        @synchronized(audio) {
            *count = 0;
            *drops = audio.drops;
            if (!out || audio.status != 1 || audio.queue.count == 0) return audio.status;
            NSData *chunk = audio.queue.firstObject;
            if (chunk.length > cap * sizeof(float)) return -3;
            memcpy(out, chunk.bytes, chunk.length);
            *count = chunk.length / sizeof(float);
            [audio.queue removeObjectAtIndex:0];
            return 1;
        }
    }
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
        }
        if (stream) {
            [stream removeStreamOutput:audio type:SCStreamOutputTypeAudio error:NULL];
            [stream stopCaptureWithCompletionHandler:nil];
        }
    }
}
