#import <CoreAudio/CoreAudio.h>
#import <CoreAudio/AudioHardwareTapping.h>
#import <CoreAudio/CATapDescription.h>
#import <ScreenCaptureKit/ScreenCaptureKit.h>
#include <assert.h>

// Exercise the production routing and IO block without opening an actual device.
static AudioDeviceIOBlock callback;
static AudioObjectPropertyListenerBlock notifyFormat;
static int stage;
static BOOL denyStart;
static bool stopped, pauseDuringInstall, started;
static UInt32 deviceRate = 44100;
static int released;
bool og_audio_cancelled(const void *token) {
    assert(token == &stopped);
    return stopped;
}
void og_audio_release_token(const void *token) {
    assert(token == &stopped);
    released++;
}
static OSStatus createTap(CATapDescription *tap, AudioObjectID *out) {
    assert(stage == 0 && tap.privateTap && tap.mono && tap.exclusive && tap.mixdown);
    assert(tap.muteBehavior == CATapUnmuted && tap.processes.count == 1);
    assert([tap.processes.firstObject isEqual:@101]);
    *out = 102;
    stage++;
    return noErr;
}
static OSStatus createDevice(CFDictionaryRef config, AudioObjectID *out) {
    NSDictionary *d = (__bridge NSDictionary *)config;
    assert(stage == 1 && [d[@kAudioAggregateDeviceIsPrivateKey] boolValue]);
    assert([d[@kAudioAggregateDeviceTapListKey] count] == 1);
    assert(!d[@kAudioAggregateDeviceSubDeviceListKey]);
    *out = 103;
    stage++;
    return noErr;
}
static OSStatus readProperty(AudioObjectID id, const AudioObjectPropertyAddress *address,
                             UInt32 qualifierSize, const void *qualifier, UInt32 *size, void *out) {
    if (address->mSelector == kAudioHardwarePropertyTranslatePIDToProcessObject) {
        assert(id == kAudioObjectSystemObject && qualifierSize == sizeof(pid_t));
        *(AudioObjectID *)out = 101;
    } else {
        assert(id == 103 && address->mSelector == kAudioDevicePropertyStreamFormat);
        assert(address->mScope == kAudioObjectPropertyScopeInput && *size == sizeof(AudioStreamBasicDescription));
        *(AudioStreamBasicDescription *)out = (AudioStreamBasicDescription) {
            .mSampleRate = deviceRate, .mFormatID = kAudioFormatLinearPCM, .mFormatFlags = kAudioFormatFlagIsFloat,
            .mBitsPerChannel = 32, .mChannelsPerFrame = 1, .mBytesPerFrame = 4 };
    }
    return noErr;
}
static OSStatus installIO(AudioDeviceIOProcID *out, AudioObjectID device, dispatch_queue_t queue, AudioDeviceIOBlock block) {
    assert(stage == 2 && device == 103);
    callback = block;
    if (pauseDuringInstall) stopped = true;
    *out = (AudioDeviceIOProcID)1;
    stage++;
    return noErr;
}
#define AudioHardwareCreateProcessTap createTap
#define AudioHardwareCreateAggregateDevice createDevice
#define AudioObjectGetPropertyData readProperty
#define AudioDeviceCreateIOProcIDWithBlock installIO
#define AudioObjectAddPropertyListenerBlock(d, a, q, fn) (notifyFormat = (fn), noErr)
#define AudioObjectRemovePropertyListenerBlock(d, a, q, fn) (assert((fn) == notifyFormat), notifyFormat = nil)
#define AudioDeviceStart(d, io) (assert(!stopped), denyStart ? kAudioDevicePermissionsError : (started = true, noErr))
#define AudioDeviceStop(d, io) (assert(started), started = false)
#define AudioDeviceDestroyIOProcID(d, io) (assert(!started && stage-- == 3), callback = nil)
#define AudioHardwareDestroyAggregateDevice(d) assert(!notifyFormat && stage-- == 2)
#define AudioHardwareDestroyProcessTap(t) assert(stage-- == 1)
#define CGPreflightScreenCaptureAccess() (abort(), false)
#import "../src-tauri/src/platform/system_audio.m"

static void checkTap(void) {
    float pcm[5] = {0};
    size_t n = 0;
    uint64_t drops = 0;
    denyStart = YES;
    void *handle = og_audio_open(true, &stopped);
    assert(og_audio_poll(handle, pcm, 5, &n, &drops) == -4 && n == 0);
    og_audio_close(handle);
    assert(!stage && !callback);
    denyStart = NO;
    pauseDuringInstall = true;
    handle = og_audio_open(true, &stopped);
    assert(!started && og_audio_poll(handle, pcm, 5, &n, &drops) < 0 && !n);
    og_audio_close(handle);
    assert(!stage && !callback && released == 2);
    stopped = pauseDuringInstall = false;
    handle = og_audio_open(true, &stopped);
    assert(og_audio_rate(handle) == 44100);
    OGSystemAudio *audio = (__bridge OGSystemAudio *)handle;
    OGTapBuffer *ring = audio.ring;
    atomic_store(&ring->written, OGTapCapacity - 1);
    atomic_store(&ring->consumed, OGTapCapacity - 1);
    float data[] = {0.25, 2, -2, NAN, -0.75};
    AudioBufferList list = {1, {{1, sizeof(data), data}}};
    AudioTimeStamp now = {0};
    AudioBufferList out = {0};
    callback(&now, &list, &now, &out, &now);
    assert(og_audio_poll(handle, NULL, 0, &n, &drops) == 1 && n == 0);
    assert(og_audio_poll(handle, pcm, 2, &n, &drops) == 1 && n == 2);
    assert(og_audio_age_ns(handle) > 0);
    assert(pcm[0] == 0.25f && pcm[1] == 1);
    assert(og_audio_poll(handle, pcm, 5, &n, &drops) == 1 && n == 3);
    assert(pcm[0] == -1 && pcm[1] == 0 && pcm[2] == -0.75f);
    callback(&now, &list, &now, &out, &now);
    deviceRate = 48000;
    notifyFormat(1, &OGInputFormat);
    assert(og_audio_poll(handle, pcm, 5, &n, &drops) == -5 && !n);
    og_audio_close(handle);
    handle = og_audio_open(true, &stopped);
    assert(og_audio_rate(handle) == 48000);
    deviceRate = 44100;
    callback(&now, &list, &now, &out, &now);
    notifyFormat(1, &OGInputFormat);
    deviceRate = 48000;
    notifyFormat(1, &OGInputFormat);
    assert(og_audio_poll(handle, pcm, 5, &n, &drops) == -5 && !n);
    og_audio_close(handle);
    handle = og_audio_open(true, &stopped);
    ring = ((__bridge OGSystemAudio *)handle).ring;
    assert(og_audio_poll(handle, pcm, 5, &n, &drops) == 1 && !n);
    callback(&now, &list, &now, &out, &now);
    assert(og_audio_drain(handle, pcm, 5, &n, &drops) < 0 && !n);
    stopped = true;
    callback(&now, &list, &now, &out, &now);
    assert(atomic_load(&ring->written) == 5 && og_audio_poll(handle, pcm, 5, &n, &drops) < 0 && !n);
    assert(og_audio_drain(handle, pcm, 5, &n, &drops) == 1 && n == 5);
    assert(og_audio_drain(handle, pcm, 5, &n, &drops) == 1 && !n);
    og_audio_close(handle);
    stopped = false;
    handle = og_audio_open(true, &stopped);
    ring = ((__bridge OGSystemAudio *)handle).ring;
    atomic_fetch_add(&ring->written, OGTapCapacity);
    callback(&now, &list, &now, &out, &now);
    assert(og_audio_poll(handle, NULL, 0, &n, &drops) == 1 && drops == 1);
    list.mBuffers[0].mNumberChannels = 2;
    callback(&now, &list, &now, &out, &now);
    assert(og_audio_poll(handle, pcm, 5, &n, &drops) == -3 && n == 0);
    og_audio_close(handle);
    assert(!stage && !callback);
    puts("Private tap routing, permission failure, pause, rate change, wrap, bounds, drops and teardown passed");
}

// Exercise the CoreMedia boundary without opening a stream or requesting access.
static void checkAudioPacket(uint32_t channels, BOOL planar) {
    uint32_t stride = planar ? 1 : channels;
    AudioStreamBasicDescription format = {
        .mFormatID = kAudioFormatLinearPCM, .mSampleRate = 48000,
        .mFormatFlags = kAudioFormatFlagIsFloat | kAudioFormatFlagIsPacked |
                        (planar ? kAudioFormatFlagIsNonInterleaved : 0),
        .mBitsPerChannel = 32, .mChannelsPerFrame = channels, .mFramesPerPacket = 1,
        .mBytesPerFrame = stride * sizeof(float), .mBytesPerPacket = stride * sizeof(float)
    };
    float data[] = { 1, -1, .5f, 0 };
    size_t size = channels * 2 * sizeof(float);
    CMBlockBufferRef block = NULL;
    CMAudioFormatDescriptionRef desc = NULL;
    CMSampleBufferRef packet = NULL;
    assert(CMAudioFormatDescriptionCreate(NULL, &format, 0, NULL, 0, NULL, NULL, &desc) == noErr);
    assert(CMBlockBufferCreateWithMemoryBlock(NULL, data, size, kCFAllocatorNull, NULL,
                                             0, size, 0, &block) == noErr);
    assert(CMAudioSampleBufferCreateReadyWithPacketDescriptions(
               NULL, block, desc, 2, kCMTimeZero, NULL, &packet) == noErr);
    OGSystemAudio *audio = [OGSystemAudio new];
    audio.queue = [NSMutableArray array];
    audio.arrivalNs = [NSMutableArray array];
    audio.status = 1;
    void *handle = (__bridge_retained void *)audio;
    SCStream *sender = (SCStream *)(id)[NSObject new];
    [audio stream:sender didOutputSampleBuffer:packet ofType:SCStreamOutputTypeScreen];
    assert(audio.queue.count == 0);
    [audio stream:sender didOutputSampleBuffer:packet ofType:SCStreamOutputTypeAudio];
    CFRelease(packet);
    CFRelease(block);
    CFRelease(desc);
    float pcm[2];
    size_t n = 0;
    uint64_t drops = 0;
    assert(og_audio_poll(handle, pcm, 2, &n, &drops) == 1 && n == 2 && !drops);
    assert(audio.chunkEndNs && audio.arrivalNs.count == 0);
    if (channels == 1) assert(pcm[0] == 1 && pcm[1] == -1);
    else if (planar) assert(pcm[0] == .75f && pcm[1] == -.5f);
    else assert(pcm[0] == 0 && pcm[1] == .25f);
    og_audio_close(handle);
}

int main(void) {
    @autoreleasepool {
        if (@available(macOS 14.2, *)) checkTap();
        checkAudioPacket(1, NO);
        checkAudioPacket(2, NO);
        checkAudioPacket(2, YES);
        AudioStreamBasicDescription format = { .mFormatID = kAudioFormatLinearPCM,
            .mFormatFlags = kAudioFormatFlagIsFloat, .mBitsPerChannel = 32,
            .mSampleRate = 48000, .mChannelsPerFrame = 2, .mBytesPerFrame = 8 };
        struct { AudioBufferList list; AudioBuffer extra; } buffers = {0};
        AudioBufferList *list = &buffers.list;
        list->mNumberBuffers = 1;
        float interleaved[] = {1, -1, 0.5f, 1, NAN, 1};
        list->mBuffers[0] = (AudioBuffer){2, sizeof(interleaved), interleaved};
        NSData *result = OGMonoPCM(&format, list, 3);
        assert(result.length == 3*sizeof(float));
        const float *out = result.bytes;
        assert(out[0] == 0 && out[1] == .75f && out[2] == 0);
        assert(!OGMonoPCM(&format, list, 4));
        float l[] = {1,-1}, r[] = {0,1};
        format.mFormatFlags |= kAudioFormatFlagIsNonInterleaved;
        format.mBytesPerFrame=4;
        list->mNumberBuffers=2;
        list->mBuffers[0]=(AudioBuffer){1,sizeof(l),l};
        list->mBuffers[1]=(AudioBuffer){1,sizeof(r),r};
        result=OGMonoPCM(&format,list,2);
        assert(result.length == 2*sizeof(float));
        out=result.bytes;
        assert(out[0] == .5f && out[1] == 0);
        format.mChannelsPerFrame=1;
        list->mNumberBuffers=1;
        result=OGMonoPCM(&format,list,2);
        assert(result.length == 2*sizeof(float) && ((const float *)result.bytes)[1]==-1);
        format.mSampleRate=16000;
        assert(!OGMonoPCM(&format,list,2));

        OGSystemAudio *fake=[OGSystemAudio new];
        fake.queue=[NSMutableArray arrayWithObject:result];
        void *handle=(__bridge_retained void *)fake;
        float pcm[4]={0}; size_t n=0; uint64_t drops=0;
        assert(og_audio_poll(handle,pcm,4,&n,&drops)==0 && n==0);
        fake.status=1;
        assert(og_audio_poll(handle,NULL,0,&n,&drops)==1 && !n && fake.queue.count==1);
        assert(og_audio_poll(handle,pcm,4,&n,&drops)==1 && n==2 && pcm[0]==1 && pcm[1]==-1);
        assert(og_audio_poll(handle,pcm,4,&n,&drops)==1 && !n);
        fake.status=-2;
        assert(og_audio_poll(handle,pcm,4,&n,&drops)==-2);
        og_audio_close(handle);
        assert(fake.stopped);
        puts("Synthetic mono, planar and interleaved stereo, bounds, invalid formats and lifecycle passed");
    }
    return 0;
}
