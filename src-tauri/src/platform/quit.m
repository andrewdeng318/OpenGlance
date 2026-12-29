#import <AppKit/AppKit.h>
#import <objc/runtime.h>

// AppKit sends Command-Q and Dock Quit to terminate: before Tao signals loop destruction.
// Supply only the optional delegate method that Tao leaves unimplemented.
BOOL og_install_quit_guard(BOOL (^keepOpen)(void)) {
    id delegate = NSApp.delegate;
    SEL selector = @selector(applicationShouldTerminate:);
    if (![NSThread isMainThread] || !delegate || [delegate respondsToSelector:selector]) return NO;
    struct objc_method_description entry =
        protocol_getMethodDescription(@protocol(NSApplicationDelegate), selector, NO, YES);
    if (!entry.types) return NO;
    IMP callback = imp_implementationWithBlock(^NSApplicationTerminateReply(id self, NSApplication *app) {
        return keepOpen() ? NSTerminateCancel : NSTerminateNow;
    });
    if (!class_addMethod([delegate class], selector, callback, entry.types)) {
        imp_removeBlock(callback);
        return NO;
    }
    return YES;
}
