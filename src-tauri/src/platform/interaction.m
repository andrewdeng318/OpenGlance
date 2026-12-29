#import <AppKit/AppKit.h>
#import <objc/runtime.h>

// A separate hit target keeps the existing toolbar button clickable while the
// parent ignores mouse events. No global event tap or mouse polling is needed.
@interface OGRecoveryButton : NSButton
@end

@implementation OGRecoveryButton
- (BOOL)acceptsFirstMouse:(NSEvent *)event { return YES; }
@end

@interface OGRecoveryPanel : NSPanel
@property (copy) void (^resume)(void);
@end

@implementation OGRecoveryPanel
- (void)restore:(id)sender {
    if (self.resume) self.resume();
}
- (BOOL)canBecomeKeyWindow { return NO; }
- (BOOL)canBecomeMainWindow { return NO; }
@end

static char recoveryKey;

BOOL og_pointer_mode(NSWindow *parent, BOOL enabled, double right, double top,
                     double width, double height, void (^resume)(void)) {
    if (!parent || !NSThread.isMainThread) return NO;
    NSRect bounds = parent.contentView.bounds;
    NSRect hit = NSMakeRect(bounds.size.width - right - width,
                            bounds.size.height - top - height, width, height);
    if (enabled && (!parent.visible || !resume || !isfinite(right + top + width + height) ||
                    right < 0 || right > 150 || top < 0 || top > 40 ||
                    width < 12 || width > 144 || height < 12 || height > 48 ||
                    !NSContainsRect(bounds, hit))) return NO;

    OGRecoveryPanel *old = objc_getAssociatedObject(parent, &recoveryKey);
    if (old) {
        old.resume = nil;
        [parent removeChildWindow:old];
        [old orderOut:nil];
        objc_setAssociatedObject(parent, &recoveryKey, nil, OBJC_ASSOCIATION_RETAIN_NONATOMIC);
    }
    parent.ignoresMouseEvents = NO;
    if (!enabled) return YES;

    NSRect content = [parent contentRectForFrameRect:parent.frame];
    NSRect frame = NSOffsetRect(hit, content.origin.x, content.origin.y);
    // AppKit expands fractional window edges outwards. Align the origin only
    // to preserve the button size without adding a one-point interception strip.
    frame.origin.x = round(frame.origin.x);
    frame.origin.y = round(frame.origin.y);
    OGRecoveryPanel *panel = [[OGRecoveryPanel alloc]
        initWithContentRect:frame
        styleMask:NSWindowStyleMaskBorderless | NSWindowStyleMaskNonactivatingPanel
        backing:NSBackingStoreBuffered defer:NO];
    if (!panel) return NO;
    panel.opaque = NO;
    panel.hasShadow = NO;
    panel.releasedWhenClosed = NO;
    panel.hidesOnDeactivate = NO;
    panel.excludedFromWindowsMenu = YES;
    panel.sharingType = parent.sharingType;
    panel.collectionBehavior = parent.collectionBehavior;
    panel.level = parent.level;
    // Fully transparent pixels are skipped by WindowServer during hit testing.
    panel.backgroundColor = [NSColor colorWithWhite:0.5 alpha:0.02];
    panel.resume = resume;
    NSButton *button = [OGRecoveryButton new];
    button.title = @"";
    button.target = panel;
    button.action = @selector(restore:);
    button.transparent = YES;
    button.bordered = NO;
    button.frame = NSMakeRect(0, 0, width, height);
    button.autoresizingMask = NSViewWidthSizable | NSViewHeightSizable;
    [button setAccessibilityElement:NO];
    [panel.contentView addSubview:button];
    objc_setAssociatedObject(parent, &recoveryKey, panel, OBJC_ASSOCIATION_RETAIN_NONATOMIC);
    [parent addChildWindow:panel ordered:NSWindowAbove];
    parent.ignoresMouseEvents = YES;
    return YES;
}

// Use AppKit points throughout. Adjacent displays can have different scale
// factors and negative origins. Keep the top left corner stable when possible.
NSRect og_fit_overlay(NSRect frame, NSSize requested, NSSize minimum, NSRect work) {
    if (NSIsEmptyRect(work)) return frame;
    CGFloat width = MAX(minimum.width, MIN(requested.width, NSWidth(work)));
    CGFloat height = MAX(minimum.height, MIN(requested.height, NSHeight(work)));
    CGFloat x = MAX(NSMinX(work), MIN(NSMinX(frame), NSMaxX(work) - width));
    CGFloat top = MIN(NSMaxY(work), MAX(NSMaxY(frame), NSMinY(work) + height));
    return NSMakeRect(x, top - height, width, height);
}

@interface OGOverlayLayout : NSObject
@property (weak) NSWindow *window;
@property NSSize expanded;
@end

@implementation OGOverlayLayout
- (void)fit:(NSSize)size {
    NSWindow *window = self.window;
    NSScreen *screen = window.screen ?: NSScreen.mainScreen;
    if (!screen) return;
    NSRect next = og_fit_overlay(window.frame, size, window.minSize, screen.visibleFrame);
    if (!NSEqualRects(window.frame, next)) [window setFrame:next display:YES];
}
- (void)screensChanged:(NSNotification *)notification {
    [self fit:self.window.frame.size];
}
@end

static char layoutKey;

BOOL og_layout_overlay(NSWindow *window, BOOL collapsed) {
    if (!window || !NSThread.isMainThread) return NO;
    OGOverlayLayout *layout = objc_getAssociatedObject(window, &layoutKey);
    if (!layout) {
        layout = [OGOverlayLayout new];
        layout.window = window;
        objc_setAssociatedObject(window, &layoutKey, layout, OBJC_ASSOCIATION_RETAIN_NONATOMIC);
        [NSNotificationCenter.defaultCenter addObserver:layout selector:@selector(screensChanged:)
            name:NSApplicationDidChangeScreenParametersNotification object:nil];
    }
    NSSize size = window.frame.size;
    if (collapsed) {
        if (NSEqualSizes(layout.expanded, NSZeroSize)) layout.expanded = size;
        size = NSMakeSize(340, 56);
    } else if (!NSEqualSizes(layout.expanded, NSZeroSize)) {
        size = layout.expanded;
        layout.expanded = NSZeroSize;
    }
    window.minSize = NSMakeSize(340, collapsed ? 56 : 320);
    [layout fit:size];
    return YES;
}
