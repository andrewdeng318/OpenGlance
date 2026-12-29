#import <AppKit/AppKit.h>
#import <CoreGraphics/CoreGraphics.h>
#import <CoreMedia/CoreMedia.h>
#import <CoreVideo/CoreVideo.h>
#import <Foundation/Foundation.h>
#import <ImageIO/ImageIO.h>
#import <ScreenCaptureKit/ScreenCaptureKit.h>
#import <UniformTypeIdentifiers/UniformTypeIdentifiers.h>
#import <VideoToolbox/VideoToolbox.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

/* clang emits ___isPlatformVersionAtLeast for @available, and rustc links with -nodefaultlibs. */
int32_t __isPlatformVersionAtLeast(uint32_t platform, uint32_t major, uint32_t minor, uint32_t patch) {
    if (platform != 1) {
        return 0;
    }
    NSOperatingSystemVersion current = [[NSProcessInfo processInfo] operatingSystemVersion];
    if (current.majorVersion != major) {
        return current.majorVersion > major;
    }
    if (current.minorVersion != minor) {
        return current.minorVersion > minor;
    }
    return current.patchVersion >= patch;
}


static void write_cstr(char *dst, size_t cap, NSString *src) {
    if (!dst || cap == 0) {
        return;
    }
    if (!src) {
        dst[0] = '\0';
        return;
    }
    const char *utf8 = [src UTF8String];
    if (!utf8) {
        dst[0] = '\0';
        return;
    }
    strlcpy(dst, utf8, cap);
}

static void write_err(char *dst, size_t cap, NSString *msg) {
    write_cstr(dst, cap, msg);
}

@interface OGSingleFrameOutput : NSObject <SCStreamOutput, SCStreamDelegate>
@property (nonatomic, strong) dispatch_semaphore_t semaphore;
@property (nonatomic, assign) CGImageRef capturedImage;
@property (nonatomic, copy) NSString *errorMessage;
@property (nonatomic, assign) BOOL finished;
@end

@implementation OGSingleFrameOutput

- (instancetype)initWithSemaphore:(dispatch_semaphore_t)semaphore {
    self = [super init];
    if (self) {
        _semaphore = semaphore;
        _capturedImage = NULL;
        _errorMessage = nil;
        _finished = NO;
    }
    return self;
}

- (void)dealloc {
    if (_capturedImage) {
        CGImageRelease(_capturedImage);
        _capturedImage = NULL;
    }
}

- (void)stream:(SCStream *)stream
    didOutputSampleBuffer:(CMSampleBufferRef)sampleBuffer
                   ofType:(SCStreamOutputType)type {
    if (type != SCStreamOutputTypeScreen || !sampleBuffer || !CMSampleBufferIsValid(sampleBuffer)) {
        return;
    }

    @synchronized(self) {
        if (self.finished) {
            return;
        }
    }

    CFArrayRef attachments = CMSampleBufferGetSampleAttachmentsArray(sampleBuffer, false);
    if (attachments && CFArrayGetCount(attachments) > 0) {
        CFDictionaryRef attachment = (CFDictionaryRef)CFArrayGetValueAtIndex(attachments, 0);
        CFTypeRef statusRef = CFDictionaryGetValue(attachment, (__bridge const void *)SCStreamFrameInfoStatus);
        if (statusRef && CFGetTypeID(statusRef) == CFNumberGetTypeID()) {
            NSInteger statusVal = [(__bridge NSNumber *)statusRef integerValue];
            if (statusVal != SCFrameStatusComplete) {
                return;
            }
        }
    }

    CVImageBufferRef pixelBuffer = CMSampleBufferGetImageBuffer(sampleBuffer);
    if (!pixelBuffer) {
        return;
    }

    CGImageRef image = NULL;
    OSStatus vtStatus = VTCreateCGImageFromCVPixelBuffer(pixelBuffer, NULL, &image);
    if (vtStatus != noErr || !image) {
        if (image) {
            CGImageRelease(image);
        }
        return;
    }

    BOOL shouldSignal = NO;
    @synchronized(self) {
        if (!self.finished) {
            self.finished = YES;
            self.capturedImage = image;
            shouldSignal = YES;
        } else {
            CGImageRelease(image);
        }
    }

    if (shouldSignal) {
        [stream stopCaptureWithCompletionHandler:^(__unused NSError *err) {}];
        dispatch_semaphore_signal(self.semaphore);
    }
}

- (void)stream:(SCStream *)stream didStopWithError:(NSError *)error {
    BOOL shouldSignal = NO;
    @synchronized(self) {
        if (!self.finished) {
            self.finished = YES;
            self.errorMessage = error ? error.localizedDescription : @"ScreenCaptureKit stream stopped before delivering a frame.";
            shouldSignal = YES;
        }
    }
    if (shouldSignal) {
        dispatch_semaphore_signal(self.semaphore);
    }
}

@end

@interface OGScreenshotBox : NSObject
@property (nonatomic, assign) CGImageRef image;
@property (nonatomic, copy) NSError *error;
@property (nonatomic, assign) BOOL timedOut;
@end

@implementation OGScreenshotBox
- (void)dealloc {
    if (_image) {
        CGImageRelease(_image);
        _image = NULL;
    }
}
@end

static BOOL is_ignored_owner(NSString *ownerName) {
    if (!ownerName) {
        return NO;
    }
    static NSSet<NSString *> *ignored = nil;
    static dispatch_once_t onceToken;
    dispatch_once(&onceToken, ^{
        ignored = [NSSet setWithArray:@[
            @"Window Server",
            @"Control Center",
            @"Notification Center",
            @"Dock",
            @"Spotlight",
            @"ScreenSaverEngine",
            @"SystemUIServer",
            @"TextInputMenuAgent",
            @"UserNotificationCenter"
        ]];
    });
    return [ignored containsObject:ownerName];
}

static NSDictionary<NSNumber *, NSNumber *> *front_to_back_window_order(void) {
    NSMutableDictionary<NSNumber *, NSNumber *> *order = [NSMutableDictionary dictionary];
    CFArrayRef infoList = CGWindowListCopyWindowInfo(
        kCGWindowListOptionOnScreenOnly | kCGWindowListExcludeDesktopElements,
        kCGNullWindowID
    );
    if (!infoList) {
        return order;
    }
    NSArray *windows = CFBridgingRelease(infoList);
    NSUInteger rank = 0;
    for (NSDictionary *entry in windows) {
        NSNumber *winNum = entry[(NSString *)kCGWindowNumber];
        NSNumber *layer = entry[(NSString *)kCGWindowLayer];
        if (!winNum || (layer && [layer integerValue] != 0)) {
            continue;
        }
        if (!order[winNum]) {
            order[winNum] = @(rank);
            rank += 1;
        }
    }
    return order;
}

static SCWindow *select_target_window(NSArray<SCWindow *> *windows, pid_t excludePid) {
    NSDictionary<NSNumber *, NSNumber *> *order = front_to_back_window_order();
    SCWindow *best = nil;
    NSUInteger bestRank = NSUIntegerMax;

    for (SCWindow *win in windows) {
        if (win.windowLayer != 0 || !win.isOnScreen) {
            continue;
        }
        if (win.owningApplication && win.owningApplication.processID == excludePid) {
            continue;
        }
        if (win.frame.size.width < 120.0 || win.frame.size.height < 80.0) {
            continue;
        }
        NSString *appName = win.owningApplication ? win.owningApplication.applicationName : nil;
        if (is_ignored_owner(appName)) {
            continue;
        }
        NSNumber *rankNum = order[@(win.windowID)];
        if (!rankNum) {
            continue;
        }
        NSUInteger rank = [rankNum unsignedIntegerValue];
        if (rank < bestRank) {
            bestRank = rank;
            best = win;
        }
    }
    return best;
}

static CGImageRef capture_window_image(
    SCWindow *targetWindow,
    NSString **outError
) {
    SCContentFilter *filter = [[SCContentFilter alloc] initWithDesktopIndependentWindow:targetWindow];
    SCStreamConfiguration *config = [[SCStreamConfiguration alloc] init];
    config.showsCursor = NO;
    if (@available(macOS 13.0, *)) {
        config.capturesAudio = NO;
    }
    config.pixelFormat = kCVPixelFormatType_32BGRA;

    CGFloat srcW = MAX(targetWindow.frame.size.width, 2.0);
    CGFloat srcH = MAX(targetWindow.frame.size.height, 2.0);
    CGFloat maxEdge = 1600.0;
    CGFloat scale = MIN(1.0, maxEdge / MAX(srcW, srcH));
    size_t outW = MAX((size_t)llround(srcW * scale), (size_t)2);
    size_t outH = MAX((size_t)llround(srcH * scale), (size_t)2);
    if (outW % 2 == 1) outW += 1;
    if (outH % 2 == 1) outH += 1;
    config.width = outW;
    config.height = outH;

    if (@available(macOS 14.0, *)) {
        dispatch_semaphore_t sem = dispatch_semaphore_create(0);
        OGScreenshotBox *box = [[OGScreenshotBox alloc] init];
        [SCScreenshotManager captureImageWithFilter:filter
                                      configuration:config
                                  completionHandler:^(CGImageRef sampleImage, NSError *error) {
            @synchronized(box) {
                if (!box.timedOut) {
                    if (sampleImage) {
                        box.image = CGImageRetain(sampleImage);
                    }
                    box.error = error;
                }
            }
            dispatch_semaphore_signal(sem);
        }];
        long waited = dispatch_semaphore_wait(sem, dispatch_time(DISPATCH_TIME_NOW, (int64_t)(5 * NSEC_PER_SEC)));
        if (waited != 0) {
            @synchronized(box) {
                box.timedOut = YES;
            }
            if (outError) *outError = @"Timed out while capturing the frontmost window.";
            return NULL;
        }
        CGImageRef captured = NULL;
        NSError *capErr = nil;
        @synchronized(box) {
            captured = box.image;
            box.image = NULL;
            capErr = box.error;
        }
        if (!captured) {
            if (outError) {
                *outError = capErr ? capErr.localizedDescription : @"Failed to capture window image.";
            }
            return NULL;
        }
        return captured;
    } else {
        dispatch_semaphore_t sem = dispatch_semaphore_create(0);
        OGSingleFrameOutput *output = [[OGSingleFrameOutput alloc] initWithSemaphore:sem];
        SCStream *stream = [[SCStream alloc] initWithFilter:filter configuration:config delegate:output];
        dispatch_queue_t sampleQueue = dispatch_queue_create("org.openglance.snapshot.capture", DISPATCH_QUEUE_SERIAL);
        NSError *addErr = nil;
        if (![stream addStreamOutput:output type:SCStreamOutputTypeScreen sampleHandlerQueue:sampleQueue error:&addErr]) {
            if (outError) {
                *outError = addErr ? addErr.localizedDescription : @"Failed to attach ScreenCaptureKit output.";
            }
            return NULL;
        }
        __block NSError *startErr = nil;
        dispatch_semaphore_t startSem = dispatch_semaphore_create(0);
        [stream startCaptureWithCompletionHandler:^(NSError *error) {
            startErr = error;
            dispatch_semaphore_signal(startSem);
        }];
        if (dispatch_semaphore_wait(startSem, dispatch_time(DISPATCH_TIME_NOW, (int64_t)(5 * NSEC_PER_SEC))) != 0 || startErr) {
            [stream stopCaptureWithCompletionHandler:^(__unused NSError *err) {}];
            if (outError) {
                *outError = startErr ? startErr.localizedDescription : @"Timed out starting single-frame capture stream.";
            }
            return NULL;
        }
        long waited = dispatch_semaphore_wait(sem, dispatch_time(DISPATCH_TIME_NOW, (int64_t)(5 * NSEC_PER_SEC)));
        if (waited != 0) {
            [stream stopCaptureWithCompletionHandler:^(__unused NSError *err) {}];
            if (outError) *outError = @"Timed out waiting for the window frame.";
            return NULL;
        }
        CGImageRef img = NULL;
        @synchronized(output) {
            if (output.capturedImage) {
                img = CGImageRetain(output.capturedImage);
            }
            if (!img && outError) {
                *outError = output.errorMessage ?: @"No frame delivered for the target window.";
            }
        }
        return img;
    }
}

static NSData *encode_png(CGImageRef image) {
    NSMutableData *data = [NSMutableData data];
    CGImageDestinationRef dest = CGImageDestinationCreateWithData(
        (__bridge CFMutableDataRef)data,
        (__bridge CFStringRef)UTTypePNG.identifier,
        1,
        NULL
    );
    if (!dest) {
        return nil;
    }
    CGImageDestinationAddImage(dest, image, NULL);
    BOOL ok = CGImageDestinationFinalize(dest);
    CFRelease(dest);
    return ok ? data : nil;
}

int og_capture_frontmost_window(
    uint32_t exclude_pid,
    uint32_t *out_window_id,
    char *out_app_name,
    size_t app_cap,
    char *out_window_title,
    size_t title_cap,
    uint32_t *out_width,
    uint32_t *out_height,
    uint8_t **out_png,
    size_t *out_png_len,
    char *out_err,
    size_t err_cap
) {
    @autoreleasepool {
        if (!CGPreflightScreenCaptureAccess()) {
            write_err(out_err, err_cap, @"Screen Recording permission is not granted. Enable it in System Settings -> Privacy & Security first.");
            return 1;
        }

        dispatch_semaphore_t contentSem = dispatch_semaphore_create(0);
        __block SCShareableContent *shareable = nil;
        __block NSError *contentErr = nil;

        [SCShareableContent getShareableContentExcludingDesktopWindows:YES
                                                   onScreenWindowsOnly:YES
                                                     completionHandler:^(SCShareableContent *content, NSError *error) {
            shareable = content;
            contentErr = error;
            dispatch_semaphore_signal(contentSem);
        }];

        long waited = dispatch_semaphore_wait(contentSem, dispatch_time(DISPATCH_TIME_NOW, (int64_t)(5 * NSEC_PER_SEC)));
        if (waited != 0) {
            write_err(out_err, err_cap, @"Timed out listing shareable windows.");
            return 3;
        }
        if (!shareable) {
            write_err(out_err, err_cap, contentErr ? contentErr.localizedDescription : @"Unable to list shareable windows.");
            return 3;
        }

        SCWindow *target = select_target_window(shareable.windows, (pid_t)exclude_pid);
        if (!target) {
            write_err(out_err, err_cap, @"No capturable foreground window found (OpenGlance itself is excluded and full-screen fallback is disabled).");
            return 2;
        }

        NSString *capError = nil;
        CGImageRef image = capture_window_image(target, &capError);
        if (!image) {
            write_err(out_err, err_cap, capError ?: @"Failed to capture target window.");
            return 4;
        }

        NSData *png = encode_png(image);
        uint32_t width = (uint32_t)CGImageGetWidth(image);
        uint32_t height = (uint32_t)CGImageGetHeight(image);
        CGImageRelease(image);

        if (!png || png.length == 0) {
            write_err(out_err, err_cap, @"Failed to encode captured window as PNG.");
            return 5;
        }

        uint8_t *buf = (uint8_t *)malloc(png.length);
        if (!buf) {
            write_err(out_err, err_cap, @"Out of memory encoding captured screenshot.");
            return 6;
        }
        memcpy(buf, png.bytes, png.length);

        if (out_window_id) *out_window_id = (uint32_t)target.windowID;
        NSString *appName = (target.owningApplication && target.owningApplication.applicationName.length > 0)
            ? target.owningApplication.applicationName
            : @"Unknown App";
        NSString *title = target.title.length > 0 ? target.title : @"Untitled Window";
        write_cstr(out_app_name, app_cap, appName);
        write_cstr(out_window_title, title_cap, title);
        if (out_width) *out_width = width;
        if (out_height) *out_height = height;
        if (out_png) *out_png = buf;
        else free(buf);
        if (out_png_len) *out_png_len = png.length;
        return 0;
    }
}

void og_free_buffer(uint8_t *ptr) {
    if (ptr) {
        free(ptr);
    }
}
