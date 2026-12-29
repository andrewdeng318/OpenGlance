// Decode user-selected audio into bounded PCM blocks without writing a temporary recording.
#import <AudioToolbox/AudioToolbox.h>
#import <Foundation/Foundation.h>

typedef bool (*ReceiveAudio)(void *context, const int16_t *samples, size_t count);

bool og_decode_audio(const char *path, void *context, ReceiveAudio receive) {
    @autoreleasepool {
        NSURL *url = [NSURL fileURLWithFileSystemRepresentation:path isDirectory:NO relativeToURL:nil];
        ExtAudioFileRef file = NULL;
        if (!url || ExtAudioFileOpenURL((__bridge CFURLRef)url, &file) != noErr) return false;
        AudioStreamBasicDescription format = {
            .mSampleRate = 16000,
            .mFormatID = kAudioFormatLinearPCM,
            .mFormatFlags = kLinearPCMFormatFlagIsSignedInteger | kAudioFormatFlagIsPacked,
            .mBytesPerPacket = 2, .mFramesPerPacket = 1, .mBytesPerFrame = 2,
            .mChannelsPerFrame = 1, .mBitsPerChannel = 16,
        };
        OSStatus status = ExtAudioFileSetProperty(file, kExtAudioFileProperty_ClientDataFormat,
                                                   sizeof(format), &format);
        int16_t samples[8192];
        while (status == noErr) {
            UInt32 frames = sizeof(samples) / sizeof(samples[0]);
            AudioBufferList buffers = { .mNumberBuffers = 1, .mBuffers = {{1, sizeof(samples), samples}} };
            status = ExtAudioFileRead(file, &frames, &buffers);
            if (status != noErr || !frames) break;
            if (!receive(context, samples, frames)) {
                status = kAudio_ParamError;
                break;
            }
        }
        ExtAudioFileDispose(file);
        return status == noErr;
    }
}
