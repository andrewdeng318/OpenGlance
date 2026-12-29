#import "../src-tauri/src/platform/system_audio.m"
#include <assert.h>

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
    if (channels == 1) assert(pcm[0] == 1 && pcm[1] == -1);
    else if (planar) assert(pcm[0] == .75f && pcm[1] == -.5f);
    else assert(pcm[0] == 0 && pcm[1] == .25f);
    og_audio_close(handle);
}

int main(void) {
    @autoreleasepool {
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
