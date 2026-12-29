#import <AppKit/AppKit.h>
#include <assert.h>
#include <stdio.h>

extern NSRect og_fit_overlay(NSRect frame, NSSize requested, NSSize minimum, NSRect work);
extern BOOL og_layout_overlay(NSWindow *window, BOOL collapsed);
extern BOOL og_pointer_mode(NSWindow *parent, BOOL enabled, double right, double top,
                            double width, double height, void (^resume)(void));

static NSEvent *mouse(NSWindow *window, NSEventType type) {
    return [NSEvent mouseEventWithType:type location:NSMakePoint(14, 14)
        modifierFlags:0 timestamp:NSProcessInfo.processInfo.systemUptime
        windowNumber:window.windowNumber context:nil eventNumber:1 clickCount:1 pressure:1];
}

int main(void) {
    @autoreleasepool {
        [NSApplication sharedApplication];
        [NSApp setActivationPolicy:NSApplicationActivationPolicyProhibited];
        NSRect desk = NSMakeRect(-1580, -200, 1560, 860);
        NSSize minimum = NSMakeSize(340, 320);
        NSSize custom = NSMakeSize(610, 469);
        NSRect frame = NSMakeRect(-900, 10, 610, 469);
        assert(NSEqualRects(og_fit_overlay(frame, custom, minimum, desk), frame));
        assert(NSEqualRects(og_fit_overlay(NSMakeRect(0, 0, 340, 56), custom, minimum, desk),
                            NSMakeRect(-630, -200, 610, 469)));
        assert(NSEqualRects(og_fit_overlay(frame, NSMakeSize(3000, 1400), minimum, desk), desk));
        assert(NSEqualRects(og_fit_overlay(frame, custom, minimum, NSMakeRect(30, 10, 1000, 440)),
                            NSMakeRect(30, 10, 610, 440)));

        NSWindow *parent = [[NSWindow alloc] initWithContentRect:NSMakeRect(100, 100, 610, 469)
            styleMask:NSWindowStyleMaskBorderless | NSWindowStyleMaskResizable
            backing:NSBackingStoreBuffered defer:NO];
        parent.alphaValue = 0;
        assert(og_layout_overlay(parent, NO));
        NSRect before = parent.frame;
        assert(og_layout_overlay(parent, YES));
        assert(og_layout_overlay(parent, YES));
        assert(NSEqualSizes(parent.frame.size, NSMakeSize(340, 56)));
        assert(og_layout_overlay(parent, NO));
        assert(NSEqualRects(parent.frame, before));
        assert(og_layout_overlay(parent, NO));
        assert(NSEqualRects(parent.frame, before));
        assert(!og_pointer_mode(parent, YES, 83, 11.5, 28, 28, ^{}));
        [parent orderFront:nil];
        __block int clicks = 0;
        for (NSNumber *width in @[@520, @400, @340]) {
            CGFloat right = width.intValue == 520 ? 83 : width.intValue == 400 ? 77 : 73;
            [parent setFrame:NSMakeRect(-12000, -12000, width.doubleValue, 360) display:NO];
            assert(og_pointer_mode(parent, YES, right, 11.5, 28, 28, ^{ clicks++; }));
            assert(parent.ignoresMouseEvents && parent.childWindows.count == 1);
            NSWindow *panel = parent.childWindows.firstObject;
            assert(!panel.canBecomeKeyWindow && !panel.ignoresMouseEvents && !panel.hidesOnDeactivate);
            assert(NSEqualSizes(panel.frame.size, NSMakeSize(28, 28)));
            assert(NSMaxX(parent.frame) - NSMaxX(panel.frame) == right);
            assert(fabs(NSMaxY(parent.frame) - NSMaxY(panel.frame) - 11.5) <= 0.5);
            NSView *hit = [panel.contentView hitTest:NSMakePoint(14, 14)];
            NSEvent *down = mouse(panel, NSEventTypeLeftMouseDown);
            assert([hit acceptsFirstMouse:down]);
            int previous = clicks;
            // Dispatch only within this isolated test application.
            [NSApp postEvent:mouse(panel, NSEventTypeLeftMouseUp) atStart:YES];
            [panel sendEvent:down];
            assert(clicks == previous + 1);
            assert(og_pointer_mode(parent, NO, 0, 0, 0, 0, nil));
            assert(!parent.ignoresMouseEvents && parent.childWindows.count == 0);
            [parent orderOut:nil];
            [parent orderFront:nil];
            assert(!parent.ignoresMouseEvents && parent.childWindows.count == 0);
        }
        [parent orderOut:nil];
        puts("PASS desktop bounds, collapse/expand and inactive first clicks at 520/400/340 pt");
    }
    return 0;
}
