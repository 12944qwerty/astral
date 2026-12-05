#import "Tooltips.h"

#import <objc/runtime.h>

#import "AstralCore.h"
#import "PhoenixImage.h"

static NSString *const kTapPrefix = @"astral.tap.";
static NSString *const kTagPrefix = @"astral.tag.";
static const NSTimeInterval kKeyboardGuard = 0.6;
static const CGFloat kNearbySlop = 16;
static const NSUInteger kNearbySearchLimit = 400;

static CGPoint gLastTouch;
static __weak UIView *gAnchor;
static UIView *gTooltipView;
static UITouch *gOpeningTouch;
static CFAbsoluteTime gKeepKeyboardUntil;
static BOOL (*gTextViewResign)(id, SEL);
static BOOL (*gTextFieldResign)(id, SEL);
static BOOL (*gEndEditing)(id, SEL, BOOL);

static BOOL IsPressable(UIView *view)
{
    NSString *identifier = view.accessibilityIdentifier;
    return [identifier hasPrefix:kTapPrefix] || [identifier hasPrefix:kTagPrefix];
}

static UIView *TapAnchor(UIView *view)
{
    for (UIView *current = view; current; current = current.superview) {
        if (IsPressable(current)) return current;
    }
    return nil;
}

static UIView *NearbyTapView(UIView *touched, CGPoint point)
{
    if (!touched) return nil;
    UIView *root = touched;
    for (int level = 0; level < 3 && root.superview; level++) root = root.superview;
    NSMutableArray<UIView *> *pending = [NSMutableArray arrayWithObject:root];
    UIView *best = nil;
    CGFloat bestArea = CGFLOAT_MAX;
    NSUInteger visited = 0;
    while (pending.count && visited < kNearbySearchLimit) {
        UIView *view = pending.firstObject;
        [pending removeObjectAtIndex:0];
        visited++;
        if (!view.hidden && IsPressable(view)) {
            CGRect frame = [view convertRect:view.bounds toView:nil];
            CGFloat area = frame.size.width * frame.size.height;
            if (CGRectContainsPoint(CGRectInset(frame, -kNearbySlop, -kNearbySlop), point) && area < bestArea) {
                best = view;
                bestArea = area;
            }
        }
        [pending addObjectsFromArray:view.subviews];
    }
    return best;
}

static void DismissTooltip(void)
{
    UIView *shown = gTooltipView;
    gTooltipView = nil;
    if (!shown) return;
    [UIView animateWithDuration:0.15
        animations:^{
            shown.alpha = 0;
        }
        completion:^(__unused BOOL finished) {
            [shown removeFromSuperview];
        }];
}

void AstralNoteTouch(UITouch *touch)
{
    if (touch.phase == UITouchPhaseBegan) {
        if (gTooltipView && touch != gOpeningTouch) DismissTooltip();
        gLastTouch = [touch locationInView:nil];
        gAnchor = TapAnchor(touch.view) ?: NearbyTapView(touch.view, gLastTouch);
        gOpeningTouch = touch;
    }
    if (gAnchor && touch == gOpeningTouch) {
        gKeepKeyboardUntil = CFAbsoluteTimeGetCurrent() + kKeyboardGuard;
    }
}

static BOOL KeepingKeyboard(void)
{
    return CFAbsoluteTimeGetCurrent() < gKeepKeyboardUntil;
}

static BOOL TextViewResign(id self, SEL selector)
{
    if (KeepingKeyboard()) return NO;
    return gTextViewResign(self, selector);
}

static BOOL TextFieldResign(id self, SEL selector)
{
    if (KeepingKeyboard()) return NO;
    return gTextFieldResign(self, selector);
}

static BOOL EndEditing(id self, SEL selector, BOOL force)
{
    if (KeepingKeyboard()) return NO;
    return gEndEditing(self, selector, force);
}

void AstralInstallTooltips(void)
{
    static dispatch_once_t once;
    dispatch_once(&once, ^{
        Method textView = class_getInstanceMethod(UITextView.class, @selector(resignFirstResponder));
        gTextViewResign = (BOOL (*)(id, SEL))method_setImplementation(textView, (IMP)TextViewResign);
        Method textField = class_getInstanceMethod(UITextField.class, @selector(resignFirstResponder));
        gTextFieldResign = (BOOL (*)(id, SEL))method_setImplementation(textField, (IMP)TextFieldResign);
        Method endEditing = class_getInstanceMethod(UIView.class, @selector(endEditing:));
        gEndEditing = (BOOL (*)(id, SEL, BOOL))method_setImplementation(endEditing, (IMP)EndEditing);
    });
}

static UIColor *BubbleColor(UIView *window)
{
    BOOL dark = window.traitCollection.userInterfaceStyle != UIUserInterfaceStyleLight;
    return dark ? [UIColor colorWithRed:0x3A / 255.0 green:0x3B / 255.0 blue:0x41 / 255.0 alpha:1]
                : [UIColor colorWithRed:0xFF / 255.0 green:0xFF / 255.0 blue:0xFF / 255.0 alpha:1];
}

static UIColor *TextColor(UIView *window)
{
    BOOL dark = window.traitCollection.userInterfaceStyle != UIUserInterfaceStyleLight;
    return dark ? [UIColor colorWithRed:0xDB / 255.0 green:0xDE / 255.0 blue:0xE1 / 255.0 alpha:1]
                : [UIColor colorWithRed:0x31 / 255.0 green:0x33 / 255.0 blue:0x38 / 255.0 alpha:1];
}

static UIBezierPath *BubblePath(CGSize body, CGFloat arrowX, BOOL arrowUp)
{
    AstralTooltipStyle style = astral_ios_tooltip_style();
    CGFloat arrowHeight = style.arrow_height;
    CGFloat arrowHalfWidth = style.arrow_half_width;
    CGFloat radius = style.radius;
    CGFloat top = arrowUp ? arrowHeight : 0;
    CGFloat bottom = top + body.height;
    CGFloat right = body.width;
    UIBezierPath *path = [UIBezierPath bezierPath];
    [path moveToPoint:CGPointMake(radius, top)];
    if (arrowUp) {
        [path addLineToPoint:CGPointMake(arrowX - arrowHalfWidth, top)];
        [path addLineToPoint:CGPointMake(arrowX, 0)];
        [path addLineToPoint:CGPointMake(arrowX + arrowHalfWidth, top)];
    }
    [path addLineToPoint:CGPointMake(right - radius, top)];
    [path addArcWithCenter:CGPointMake(right - radius, top + radius) radius:radius startAngle:-M_PI_2 endAngle:0 clockwise:YES];
    [path addLineToPoint:CGPointMake(right, bottom - radius)];
    [path addArcWithCenter:CGPointMake(right - radius, bottom - radius) radius:radius startAngle:0 endAngle:M_PI_2 clockwise:YES];
    if (!arrowUp) {
        [path addLineToPoint:CGPointMake(arrowX + arrowHalfWidth, bottom)];
        [path addLineToPoint:CGPointMake(arrowX, bottom + arrowHeight)];
        [path addLineToPoint:CGPointMake(arrowX - arrowHalfWidth, bottom)];
    }
    [path addLineToPoint:CGPointMake(radius, bottom)];
    [path addArcWithCenter:CGPointMake(radius, bottom - radius) radius:radius startAngle:M_PI_2 endAngle:M_PI clockwise:YES];
    [path addLineToPoint:CGPointMake(0, top + radius)];
    [path addArcWithCenter:CGPointMake(radius, top + radius) radius:radius startAngle:M_PI endAngle:-M_PI_2 clockwise:YES];
    [path closePath];
    return path;
}

static CGRect AnchorFrame(UIWindow *window)
{
    UIView *anchor = gAnchor;
    if (anchor.window == window) return [anchor convertRect:anchor.bounds toView:window];
    return CGRectMake(gLastTouch.x, gLastTouch.y, 0, 0);
}

static UIView *TooltipView(NSString *text, UIWindow *window)
{
    UILabel *label = [UILabel new];
    label.text = text;
    label.textColor = TextColor(window);
    label.font = [UIFont systemFontOfSize:13 weight:UIFontWeightMedium];
    label.numberOfLines = 0;
    AstralTooltipStyle style = astral_ios_tooltip_style();
    CGSize fitted = [label sizeThatFits:CGSizeMake(style.max_text_width, CGFLOAT_MAX)];
    CGRect anchor = AnchorFrame(window);
    AstralTooltipFrame placed =
        astral_ios_tooltip_place((AstralRect){anchor.origin.x, anchor.origin.y, anchor.size.width, anchor.size.height}, fitted.width,
                                 fitted.height, window.bounds.size.width, window.safeAreaInsets.top);
    CGSize body = CGSizeMake(placed.frame.width, placed.frame.height - style.arrow_height);
    BOOL below = placed.below;
    UIView *bubble = [[UIView alloc] initWithFrame:CGRectMake(placed.frame.x, placed.frame.y, placed.frame.width, placed.frame.height)];
    bubble.userInteractionEnabled = NO;
    bubble.isAccessibilityElement = YES;
    bubble.accessibilityLabel = text;
    CAShapeLayer *shape = [CAShapeLayer layer];
    shape.path = BubblePath(body, placed.arrow_x, below).CGPath;
    shape.fillColor = BubbleColor(window).CGColor;
    shape.shadowColor = UIColor.blackColor.CGColor;
    shape.shadowOpacity = 0.24;
    shape.shadowRadius = 6;
    shape.shadowOffset = CGSizeMake(0, 2);
    [bubble.layer addSublayer:shape];
    label.frame = CGRectMake(style.padding_x, (below ? style.arrow_height : 0) + style.padding_y, ceil(fitted.width), ceil(fitted.height));
    [bubble addSubview:label];
    return bubble;
}

void AstralShowTooltip(NSString *text)
{
    dispatch_async(dispatch_get_main_queue(), ^{
        UIWindow *window = AstralPhoenixWindow();
        if (!window) return;
        [gTooltipView removeFromSuperview];
        UIView *bubble = TooltipView(text, window);
        bubble.alpha = 0;
        [window addSubview:bubble];
        gTooltipView = bubble;
        [UIView animateWithDuration:0.15
                         animations:^{
                             bubble.alpha = 1;
                         }];
        dispatch_after(dispatch_time(DISPATCH_TIME_NOW, (int64_t)(astral_ios_tooltip_style().visible_seconds * NSEC_PER_SEC)),
                       dispatch_get_main_queue(), ^{
                           if (gTooltipView == bubble) DismissTooltip();
                       });
    });
}
