// Decode user-selected audio into bounded PCM blocks without writing a temporary recording.
#import <AudioToolbox/AudioToolbox.h>
#import <Foundation/Foundation.h>
#include <fcntl.h>
#include <sys/stat.h>
#include <unistd.h>

typedef bool (*ReceiveAudio)(void *context, const int16_t *samples, size_t count);
typedef struct { int fd; off_t size; } AudioInput;

static SInt64 input_size(void *ctx) {
    return ((AudioInput *)ctx)->size;
}

static OSStatus read_input(void *ctx, SInt64 offset, UInt32 count, void *buffer, UInt32 *used) {
    AudioInput *input = ctx;
    *used = 0;
    if (offset < 0) return kAudio_ParamError;
    if (offset >= input->size) return noErr;
    ssize_t n = pread(input->fd, buffer, MIN(count, input->size - offset), offset);
    if (n < 0) return kAudioFileUnspecifiedError;
    *used = (UInt32)n;
    return noErr;
}

bool og_decode_audio(const char *path, void *context, ReceiveAudio receive) {
    @autoreleasepool {
        // Validate and decode the same open file. AudioToolbox never reopens a path.
        int fd = open(path, O_RDONLY | O_CLOEXEC | O_NOFOLLOW | O_NONBLOCK);
        if (fd < 0) return false;
        struct stat before, after;
        if (fstat(fd, &before) != 0 || !S_ISREG(before.st_mode) ||
            before.st_size <= 0 || before.st_size > 1073741824) {
            close(fd);
            return false;
        }
        AudioInput input = { fd, before.st_size };
        AudioFileID source = NULL;
        ExtAudioFileRef file = NULL;
        if (AudioFileOpenWithCallbacks(&input, read_input, NULL, input_size, NULL, 0, &source) != noErr) {
            close(fd);
            return false;
        }
        if (ExtAudioFileWrapAudioFileID(source, false, &file) != noErr) {
            AudioFileClose(source);
            close(fd);
            return false;
        }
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
        AudioFileClose(source);
        bool unchanged = fstat(fd, &after) == 0 && before.st_size == after.st_size &&
            before.st_mtimespec.tv_sec == after.st_mtimespec.tv_sec &&
            before.st_mtimespec.tv_nsec == after.st_mtimespec.tv_nsec;
        close(fd);
        return status == noErr && unchanged;
    }
}
