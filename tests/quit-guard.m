#import <AppKit/AppKit.h>
#include <assert.h>
#include <stdio.h>

extern BOOL og_install_quit_guard(BOOL (^keepOpen)(void));

@interface TestDelegate : NSObject <NSApplicationDelegate>
@end
@implementation TestDelegate
@end

int main(void) {
    @autoreleasepool {
        [NSApplication sharedApplication];
        [NSApp setActivationPolicy:NSApplicationActivationPolicyProhibited];
        TestDelegate *delegate = [TestDelegate new];
        NSApp.delegate = delegate;
        __block int calls = 0;
        __block BOOL active = YES;
        assert(og_install_quit_guard(^BOOL { calls++; return active; }));
        assert(!og_install_quit_guard(^BOOL { return NO; }));
        [NSApp terminate:nil];
        assert(calls == 1);
        active = NO;
        assert([delegate applicationShouldTerminate:NSApp] == NSTerminateNow);
        assert(calls == 2);
        puts("AppKit intercepted terminate, preserved the delegate and allowed an idle exit.");
        NSApp.delegate = nil;
    }
    return 0;
}
