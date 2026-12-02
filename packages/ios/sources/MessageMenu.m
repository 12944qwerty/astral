#import "MessageMenu.h"

#import <UIKit/UIKit.h>
#import <objc/runtime.h>

#import "AstralCore.h"
#import "FilePicker.h"
#import "PhoenixImage.h"
#import "Tooltips.h"
#include "PhoenixWire.h"

static void (*gOriginalSendEvent)(UIWindow *, SEL, UIEvent *);
static NSArray<NSString *> *gMessagePrefixes;
static UIView *(*gOriginalHitTest)(UIWindow *, SEL, CGPoint, UIEvent *);
static NSHashTable<UIView *> *gOverflowActions;
static NSString *const kOverflowActionPrefix = @"astral.tap.overflow.";

void AstralTrackOverflowAction(UIView *view)
{
    if (![view.accessibilityIdentifier hasPrefix:kOverflowActionPrefix]) return;
    if (!gOverflowActions) gOverflowActions = [NSHashTable weakObjectsHashTable];
    [gOverflowActions addObject:view];
}

static BOOL VisibleAtPoint(UIView *view, UIWindow *window, CGPoint point)
{
    for (UIView *ancestor = view; ancestor && ancestor != window; ancestor = ancestor.superview) {
        if (ancestor.hidden || ancestor.alpha < 0.01 || !ancestor.userInteractionEnabled) return NO;
        if (ancestor != view && ancestor.clipsToBounds &&
            !CGRectContainsPoint(ancestor.bounds, [ancestor convertPoint:point fromView:window]))
            return NO;
    }
    return YES;
}

static UIView *HitTest(UIWindow *window, SEL selector, CGPoint point, UIEvent *event)
{
    if (event.type == UIEventTypeTouches && gOverflowActions.count && window.isKeyWindow) {
        UIViewController *active = window.rootViewController;
        while (active.presentedViewController) active = active.presentedViewController;
        for (UIView *view in gOverflowActions) {
            if (view.window != window || ![view.accessibilityIdentifier hasPrefix:kOverflowActionPrefix]) continue;
            if (![view isDescendantOfView:active.view] || !VisibleAtPoint(view, window, point)) continue;
            CGPoint local = [view convertPoint:point fromView:window];
            UIView *hit = [view hitTest:local withEvent:event];
            if (hit) return hit;
        }
    }
    return gOriginalHitTest(window, selector, point, event);
}

static uint64_t MessageIn(UIView *view, int depth)
{
    NSString *identifier = view.accessibilityIdentifier;
    for (NSString *prefix in gMessagePrefixes) {
        if (![identifier hasPrefix:prefix]) continue;
        unsigned long long message = strtoull([identifier substringFromIndex:prefix.length].UTF8String, NULL, 10);
        if (message) return message;
    }
    if (depth > 12) return 0;
    for (UIView *child in view.subviews) {
        uint64_t message = MessageIn(child, depth + 1);
        if (message) return message;
    }
    return 0;
}

static uint64_t MessageAt(UIView *view)
{
    for (UIView *current = view; current; current = current.superview) {
        if ([current.accessibilityIdentifier isEqualToString:@"message-row"]) return MessageIn(current, 0);
        if ([current.accessibilityIdentifier hasPrefix:@"message.content:"]) return MessageIn(current, 0);
    }
    return 0;
}

static void NotePressedChannel(UIView *view)
{
    for (UIView *current = view; current; current = current.superview) {
        NSString *identifier = current.accessibilityIdentifier;
        if (![identifier hasPrefix:@"navigation.channel:"]) continue;
        const char *text = identifier.UTF8String;
        astral_wire_note_pressed_identifier((const uint8_t *)text, strlen(text));
        return;
    }
}

static uint64_t MessageAtRow(UIView *view)
{
    UICollectionViewCell *cell = nil;
    for (UIView *current = view; current; current = current.superview) {
        if ([current isKindOfClass:UICollectionViewCell.class]) {
            cell = (UICollectionViewCell *)current;
            break;
        }
    }
    UIView *list = cell.superview;
    while (list && ![list isKindOfClass:UICollectionView.class]) list = list.superview;
    NSIndexPath *path = [(UICollectionView *)list indexPathForCell:cell];
    return path ? astral_wire_message_at_row(path.item) : 0;
}

static void SendEvent(UIWindow *self, SEL selector, UIEvent *event)
{
    if (event.type == UIEventTypeTouches) {
        for (UITouch *touch in event.allTouches) AstralNoteTouch(touch);
        for (UITouch *touch in event.allTouches) {
            if (touch.phase != UITouchPhaseBegan || !touch.view) continue;
            NotePressedChannel(touch.view);
            uint64_t message = MessageAt(touch.view);
            if (!message) message = MessageAtRow(touch.view);
            if (message) astral_ios_set_menu_message(astral_wire_current_channel(), message);
            break;
        }
    }
    gOriginalSendEvent(self, selector, event);
}

static UIViewController *TopController(void)
{
    for (UIScene *scene in UIApplication.sharedApplication.connectedScenes) {
        if (![scene isKindOfClass:UIWindowScene.class]) continue;
        for (UIWindow *window in ((UIWindowScene *)scene).windows) {
            if (!window.isKeyWindow) continue;
            UIViewController *controller = window.rootViewController;
            while (controller.presentedViewController) controller = controller.presentedViewController;
            return controller;
        }
    }
    return nil;
}

static const NSTimeInterval kOverlayEscapeSeconds = 0.3;

static BOOL EscapeOverlay(UIViewController *overlay)
{
    return overlay && ([overlay accessibilityPerformEscape] || [overlay.view accessibilityPerformEscape]);
}

void AstralDismissMessageMenu(dispatch_block_t completion)
{
    dispatch_async(dispatch_get_main_queue(), ^{
        UIViewController *top = TopController();
        if (top.presentingViewController) {
            [top dismissViewControllerAnimated:YES completion:completion];
        } else if (top.view.window != AstralPhoenixWindow() && EscapeOverlay(top)) {
            dispatch_after(dispatch_time(DISPATCH_TIME_NOW, (int64_t)(kOverlayEscapeSeconds * NSEC_PER_SEC)), dispatch_get_main_queue(),
                           completion);
        } else {
            completion();
        }
    });
}

void AstralInstallMessageMenu(void)
{
    static dispatch_once_t once;
    dispatch_once(&once, ^{
        gMessagePrefixes = @[ @"message.content:", @"message.author:", @"message.avatar:", @"message.timestamp:" ];
        SEL hitTest = @selector(hitTest:withEvent:);
        Method hitTestMethod = class_getInstanceMethod(UIWindow.class, hitTest);
        gOriginalHitTest = (UIView * (*)(UIWindow *, SEL, CGPoint, UIEvent *)) method_getImplementation(hitTestMethod);
        class_replaceMethod(UIWindow.class, hitTest, (IMP)HitTest, method_getTypeEncoding(hitTestMethod));
        Method method = class_getInstanceMethod(UIWindow.class, @selector(sendEvent:));
        gOriginalSendEvent = (void (*)(UIWindow *, SEL, UIEvent *))method_setImplementation(method, (IMP)SendEvent);
    });
}
