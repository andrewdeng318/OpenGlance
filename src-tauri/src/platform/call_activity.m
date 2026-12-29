#import <AppKit/AppKit.h>
#import <CoreAudio/CoreAudio.h>

// Match exact application IDs. No process names, titles or audio leave this function.
static UInt32 OGCallApp(NSString *bundle) {
    if ([bundle isEqualToString:@"us.zoom.xos"]) return 1;
    if ([bundle isEqualToString:@"com.microsoft.teams2"] ||
        [bundle isEqualToString:@"com.microsoft.teams"]) return 2;
    if ([bundle isEqualToString:@"com.apple.FaceTime"]) return 4;
    return 0;
}

static bool OGRead(AudioObjectID object, AudioObjectPropertySelector selector, UInt32 bytes, void *out) {
    AudioObjectPropertyAddress address = {selector, kAudioObjectPropertyScopeGlobal,
                                          kAudioObjectPropertyElementMain};
    UInt32 size = bytes;
    return AudioObjectGetPropertyData(object, &address, 0, NULL, &size, out) == noErr && size == bytes;
}

// A failed read is unknown, never a hang-up. The list is transient and bounded.
bool og_call_activity(UInt32 allowed, UInt32 *inputs, UInt32 *outputs) {
    if (@available(macOS 14.2, *)) {
        @autoreleasepool {
            AudioObjectPropertyAddress address = {kAudioHardwarePropertyProcessObjectList,
                kAudioObjectPropertyScopeGlobal, kAudioObjectPropertyElementMain};
            AudioObjectID processes[1024];
            UInt32 size = sizeof(processes);
            if (!allowed || AudioObjectGetPropertyData(kAudioObjectSystemObject, &address,
                    0, NULL, &size, processes) != noErr || size >= sizeof(processes) ||
                    size % sizeof(AudioObjectID)) return false;
            *inputs = *outputs = 0;
            for (size_t i = 0; i < size / sizeof(AudioObjectID); ++i) {
                AudioObjectID pid = processes[i];
                CFStringRef bundle = NULL;
                if (!OGRead(pid, kAudioProcessPropertyBundleID, sizeof(bundle), &bundle)) return false;
                UInt32 app = OGCallApp(CFBridgingRelease(bundle)) & allowed;
                if (!app) continue;
                UInt32 mic = 0, speaker = 0;
                if (!OGRead(pid, kAudioProcessPropertyIsRunningInput, sizeof(mic), &mic) ||
                    !OGRead(pid, kAudioProcessPropertyIsRunningOutput, sizeof(speaker), &speaker)) return false;
                if (mic) *inputs |= app;
                if (speaker) *outputs |= app;
            }
            return true;
        }
    }
    return false;
}

@interface OGCallPanel : NSPanel
@property(copy) void (^choice)(BOOL);
@end

static OGCallPanel *reminder;

void og_hide_call_panel(void) {
    reminder.choice = nil;
    [reminder orderOut:nil];
    reminder = nil;
}

@implementation OGCallPanel
- (BOOL)canBecomeKeyWindow { return NO; }
- (BOOL)canBecomeMainWindow { return NO; }
- (void)choose:(NSButton *)sender {
    void (^callback)(BOOL) = self.choice;
    if (!callback || self != reminder) return;
    og_hide_call_panel();
    callback(sender.tag == 1);
}
@end

static void OGText(NSString *text, NSRect frame, CGFloat size, BOOL strong, NSColor *color) {
    NSTextField *field = [NSTextField labelWithString:text];
    field.frame = frame;
    field.font = [NSFont systemFontOfSize:size weight:strong ? NSFontWeightSemibold : NSFontWeightRegular];
    field.textColor = color;
    [reminder.contentView addSubview:field];
}

// A non-activating panel never displays private meeting content. Use it for
// preparation and when the regular overlay cannot accept an end action.
static void OGPreparePanel(UInt32 app, bool zh, UInt32 theme, bool liveOnly, bool paused,
                   void (^callback)(BOOL)) {
    og_hide_call_panel();
    NSScreen *screen = NSScreen.mainScreen;
    if (!screen) return;
    NSRect area = screen.visibleFrame;
    NSRect frame = NSMakeRect(NSMaxX(area) - 368, NSMaxY(area) - 172, 348, 148);
    reminder = [[OGCallPanel alloc] initWithContentRect:frame
        styleMask:NSWindowStyleMaskBorderless | NSWindowStyleMaskNonactivatingPanel
        backing:NSBackingStoreBuffered defer:NO];
    reminder.choice = callback;
    reminder.releasedWhenClosed = NO;
    reminder.hidesOnDeactivate = NO;
    reminder.excludedFromWindowsMenu = YES;
    reminder.level = NSFloatingWindowLevel;
    reminder.collectionBehavior = NSWindowCollectionBehaviorCanJoinAllSpaces | NSWindowCollectionBehaviorFullScreenAuxiliary;
    reminder.sharingType = NSWindowSharingNone;
    reminder.opaque = NO;
    reminder.backgroundColor = NSColor.clearColor;
    reminder.hasShadow = YES;
    reminder.movableByWindowBackground = YES;
    if (theme) reminder.appearance = [NSAppearance appearanceNamed:
        theme == 2 ? NSAppearanceNameDarkAqua : NSAppearanceNameAqua];
    NSVisualEffectView *card = [[NSVisualEffectView alloc] initWithFrame:reminder.contentView.bounds];
    card.material = NSVisualEffectMaterialPopover;
    card.state = NSVisualEffectStateActive;
    card.wantsLayer = YES;
    card.layer.cornerRadius = 16;
    card.layer.masksToBounds = YES;
    reminder.contentView = card;
    NSString *name = app == 1 ? @"Zoom" : app == 2 ? @"Microsoft Teams" : @"FaceTime";
    NSString *title = app ? [NSString stringWithFormat:zh ? @"检测到 %@ 正在使用麦克风" :
        @"%@ is using the microphone", name] : (zh ? @"通话可能已结束" : @"The call may have ended");
    NSString *status = app ? (zh ? @"未录音" : @"Not recording") :
        paused ? (zh ? @"已暂停" : @"Paused") : (zh ? @"录音中" : @"Recording");
    NSString *info = app ? (zh ? @"只打开准备页，不自动录音。" : @"Opens setup. Recording stays off.") :
        liveOnly ? (zh ? @"不留档，请返回会议手动结束。" : @"Live only. Return to the meeting to end it.") :
        paused ? (zh ? @"录音已暂停。" : @"Recording is paused.") :
        (zh ? @"录音仍在继续。" : @"Recording is still running.");
    OGText(@"OpenGlance", NSMakeRect(16,111,160,21), 13, YES, NSColor.labelColor);
    OGText(status, NSMakeRect(233,111,102,21), 12, NO, NSColor.secondaryLabelColor);
    NSBox *line = [[NSBox alloc] initWithFrame:NSMakeRect(16,105,316,1)];
    line.boxType = NSBoxSeparator;
    [card addSubview:line];
    OGText(title, NSMakeRect(16,74,318,23), 14, YES, app ? NSColor.labelColor : NSColor.systemOrangeColor);
    OGText(info, NSMakeRect(16,50,318,22), 12, NO, NSColor.secondaryLabelColor);
    NSString *secondary = app ? (zh ? @"忽略本次" : @"Ignore") : paused ?
        (zh ? @"保持暂停" : @"Stay paused") : (zh ? @"继续录音" : @"Keep recording");
    NSString *primary = app ? (zh ? @"准备会议" : @"Prepare meeting") : liveOnly ?
        (zh ? @"返回会议" : @"Return to meeting") : (zh ? @"保存并结束" : @"Save and end");
    for (NSInteger i = 1, right = 332; i >= 0; --i) {
        NSButton *button = [NSButton buttonWithTitle:i ? primary : secondary target:reminder action:@selector(choose:)];
        button.tag = i;
        button.controlSize = NSControlSizeRegular;
        [button sizeToFit];
        CGFloat w = MAX(80, NSWidth(button.frame) + 4);
        button.frame = NSMakeRect(right - w, 12, w, 28);
        if (i) button.bezelColor = [NSColor colorWithSRGBRed:0.13 green:0.325 blue:0.867 alpha:1];
        [card addSubview:button];
        right -= w + 6;
    }
}

void og_call_panel(UInt32 app, bool zh, UInt32 theme, bool liveOnly, bool paused,
                   void (^callback)(BOOL)) {
    OGPreparePanel(app, zh, theme, liveOnly, paused, callback);
    [reminder orderFrontRegardless];
}
