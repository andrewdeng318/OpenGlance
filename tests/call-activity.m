#import <AppKit/AppKit.h>
#import <CoreAudio/CoreAudio.h>
#include <assert.h>

// Do not look at the host process list, open audio IO or put a panel on screen.
static bool changed;
static OSStatus readSignal(AudioObjectID object, const AudioObjectPropertyAddress *key,
                           UInt32 qualifierSize, const void *qualifier, UInt32 *size, void *out) {
    assert(!qualifierSize && !qualifier);
    switch (key->mSelector) {
        case kAudioHardwarePropertyProcessObjectList: {
            AudioObjectID list[] = {101, 102, 103, 104, 105};
            assert(object == kAudioObjectSystemObject && *size >= sizeof(list));
            memcpy(out, list, sizeof(list));
            *size = sizeof(list);
            return noErr;
        }
        case kAudioProcessPropertyBundleID: {
            NSArray *names = @[@"us.zoom.xos", @"com.microsoft.teams2", @"com.apple.FaceTime",
                               @"us.zoom.xos.other", @"com.browser"];
            assert(*size == sizeof(CFStringRef));
            *(CFStringRef *)out = CFBridgingRetain(names[object-101]);
            return noErr;
        }
        case kAudioProcessPropertyIsRunningInput:
        case kAudioProcessPropertyIsRunningOutput:
            assert(object == 101 || object == 102);
            if (changed) return kAudioHardwareBadObjectError;
            *(UInt32 *)out = (key->mSelector == kAudioProcessPropertyIsRunningInput) == (object == 101);
            return noErr;
        default:
            abort();
    }
}

#define AudioObjectGetPropertyData readSignal
#import "../src-tauri/src/platform/call_activity.m"

static void checkPanel(void) {
    [NSApplication sharedApplication];
    [NSApp setActivationPolicy:NSApplicationActivationPolicyProhibited];
    for (int i = 0; i < 2; ++i) {
        __block int answer = -1;
        OGPreparePanel(i ? 2 : 1, !i, i + 1, false, false, ^(BOOL choice) { answer = choice; });
        assert(reminder && !reminder.isVisible && !reminder.canBecomeKeyWindow && !reminder.canBecomeMainWindow);
        assert(reminder.styleMask & NSWindowStyleMaskNonactivatingPanel);
        NSArray *views = reminder.contentView.subviews;
        for (NSView *view in views) {
            if ([view isKindOfClass:NSButton.class] && view.tag == i) {
                assert(answer == -1);
                [(NSButton *)view performClick:nil];
            }
        }
        assert(answer == i && !reminder);
    }
    puts("Offscreen panel dismissal and explicit preparation passed");
}

int main(void) {
    @autoreleasepool {
        checkPanel();
        if (@available(macOS 14.2, *)) {
            UInt32 mic = 0, playback = 0;
            assert(!og_call_activity(0, &mic, &playback));
            assert(og_call_activity(3, &mic, &playback));
            assert(mic == 1 && playback == 2);
            changed = true;
            assert(!og_call_activity(3, &mic, &playback));
            assert(OGCallApp(@"com.microsoft.teams") == 2 && OGCallApp(@"com.apple.FaceTime") == 4);
            assert(!OGCallApp(nil) && !OGCallApp(@"us.zoom.xos.helper"));
            puts("Call activity allowlist, exclusions, input/output distinction and unknown sample passed");
        }
    }
    return 0;
}
