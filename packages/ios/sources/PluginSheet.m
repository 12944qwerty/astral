#import "PluginSheet.h"

#import <UIKit/UIKit.h>
#import <WebKit/WebKit.h>
#import <objc/runtime.h>
#import <AVFoundation/AVFoundation.h>
#import <ImageIO/ImageIO.h>

#import "AstralCore.h"
#import "PhoenixImage.h"

static const CGFloat kInset = 16;
static const CGFloat kFillMinimumHeight = 140;
static const CGFloat kCornerRadius = 8;
static const NSUInteger kMaximumInput = 4000;

static NSMutableDictionary<NSNumber *, id> *gSheets;
static NSCache<NSString *, UIImage *> *gImages;

static UIImage *PreviewImage(NSData *data)
{
    if (data.length > 10 * 1024 * 1024) return [UIImage imageWithData:data];
    CGImageSourceRef source = CGImageSourceCreateWithData((__bridge CFDataRef)data, NULL);
    if (!source) return [UIImage imageWithData:data];
    size_t count = CGImageSourceGetCount(source);
    if (count < 2 || count > 100) {
        CFRelease(source);
        return [UIImage imageWithData:data];
    }

    NSMutableArray<UIImage *> *frames = [NSMutableArray arrayWithCapacity:count];
    NSTimeInterval duration = 0;
    for (size_t index = 0; index < count; index++) {
        CGImageRef frame = CGImageSourceCreateImageAtIndex(source, index, NULL);
        if (!frame) continue;
        [frames addObject:[UIImage imageWithCGImage:frame]];
        CGImageRelease(frame);
        NSDictionary *properties = CFBridgingRelease(CGImageSourceCopyPropertiesAtIndex(source, index, NULL));
        NSDictionary *gif = properties[(__bridge NSString *)kCGImagePropertyGIFDictionary];
        NSNumber *delay =
            gif[(__bridge NSString *)kCGImagePropertyGIFUnclampedDelayTime] ?: gif[(__bridge NSString *)kCGImagePropertyGIFDelayTime];
        duration += MAX(delay.doubleValue, 0.02);
    }
    CFRelease(source);
    if (frames.count < 2) return [UIImage imageWithData:data];
    return [UIImage animatedImageWithImages:frames duration:duration] ?: frames.firstObject;
}

@interface AstralSheetVideoView : UIView
@property (nonatomic) AVPlayer *player;
@property (nonatomic) id endObserver;
- (instancetype)initWithAddress:(NSString *)address;
@end

@implementation AstralSheetVideoView

+ (Class)layerClass
{
    return AVPlayerLayer.class;
}

- (instancetype)initWithAddress:(NSString *)address
{
    self = [super initWithFrame:CGRectZero];
    if (!self) return nil;
    NSURL *url = [address hasPrefix:@"https://"] ? [NSURL URLWithString:address] : nil;
    if (!url) return self;
    self.player = [AVPlayer playerWithURL:url];
    self.player.muted = YES;
    AVPlayerLayer *layer = (AVPlayerLayer *)self.layer;
    layer.player = self.player;
    layer.videoGravity = AVLayerVideoGravityResizeAspect;
    __weak AstralSheetVideoView *weakView = self;
    self.endObserver = [NSNotificationCenter.defaultCenter addObserverForName:AVPlayerItemDidPlayToEndTimeNotification
                                                                       object:self.player.currentItem
                                                                        queue:NSOperationQueue.mainQueue
                                                                   usingBlock:^(__unused NSNotification *notification) {
                                                                       [weakView.player seekToTime:kCMTimeZero
                                                                                 completionHandler:^(__unused BOOL finished) {
                                                                                     [weakView.player play];
                                                                                 }];
                                                                   }];
    [self.player play];
    return self;
}

- (void)dealloc
{
    if (self.endObserver) [NSNotificationCenter.defaultCenter removeObserver:self.endObserver];
    [self.player pause];
}

@end

static char kBaseFontKey;

static NSRange UTF8Range(NSString *text, NSInteger start, NSInteger length)
{
    NSData *data = [text dataUsingEncoding:NSUTF8StringEncoding];
    NSUInteger offset = start > 0 ? (NSUInteger)start - 1 : NSUIntegerMax;
    if (offset >= data.length || length <= 0 || (NSUInteger)length > data.length - offset) return NSMakeRange(NSNotFound, 0);
    NSString *prefix = [[NSString alloc] initWithData:[data subdataWithRange:NSMakeRange(0, offset)] encoding:NSUTF8StringEncoding];
    NSString *segment = [[NSString alloc] initWithData:[data subdataWithRange:NSMakeRange(offset, (NSUInteger)length)]
                                              encoding:NSUTF8StringEncoding];
    if (!prefix || !segment) return NSMakeRange(NSNotFound, 0);
    return NSMakeRange(prefix.length, segment.length);
}

static UIFont *DiscordFont(CGFloat size, UIFontWeight weight)
{
    NSString *name = weight >= UIFontWeightBold ? @"ggsans-Bold" : weight >= UIFontWeightSemibold ? @"ggsans-Semibold" : @"ggsans-Normal";
    return [UIFont fontWithName:name size:size] ?: [UIFont systemFontOfSize:size weight:weight];
}

static UIFont *DiscordMonoFont(CGFloat size)
{
    return [UIFont fontWithName:@"ggmono-Normal" size:size] ?: [UIFont monospacedSystemFontOfSize:size weight:UIFontWeightRegular];
}

static UIColor *RGB(uint32_t rgb)
{
    return [UIColor colorWithRed:((rgb >> 16) & 0xFF) / 255.0 green:((rgb >> 8) & 0xFF) / 255.0 blue:(rgb & 0xFF) / 255.0 alpha:1];
}

static UIColor *Themed(uint32_t dark, uint32_t light)
{
    return [UIColor colorWithDynamicProvider:^UIColor *(UITraitCollection *traits) {
        return RGB(traits.userInterfaceStyle == UIUserInterfaceStyleLight ? light : dark);
    }];
}

static UIColor *SheetBackground(void)
{
    return Themed(0x232428, 0xF2F3F5);
}

static UIColor *SurfaceColor(void)
{
    return Themed(0x2B2D31, 0xFFFFFF);
}

static UIColor *CodeBackground(void)
{
    return Themed(0x1E1F22, 0xE3E5E8);
}

static UIColor *PrimaryText(void)
{
    return Themed(0xF2F3F5, 0x060607);
}

static UIColor *MutedText(void)
{
    return Themed(0xB5BAC1, 0x4E5058);
}

static UIColor *DividerColor(void)
{
    return Themed(0x3F4147, 0xD4D7DC);
}

static UIColor *ColorValue(id value, UIColor *fallback)
{
    if ([value isKindOfClass:NSNumber.class]) {
        uint32_t argb = [value unsignedIntValue];
        UIColor *color = RGB(argb & 0xFFFFFF);
        uint32_t alpha = argb >> 24;
        return alpha ? [color colorWithAlphaComponent:alpha / 255.0] : color;
    }
    if ([value isKindOfClass:NSString.class]) {
        NSString *text = value;
        if ([text isEqualToString:@"muted"]) return MutedText();
        if ([text isEqualToString:@"primary"]) return PrimaryText();
        if ([text isEqualToString:@"link"]) return Themed(0x00A8FC, 0x006CE7);
        if ([text isEqualToString:@"positive"]) return Themed(0x23A55A, 0x1F8B4C);
        if ([text isEqualToString:@"danger"]) return Themed(0xF23F43, 0xDA373C);
        if ([text hasPrefix:@"#"]) text = [text substringFromIndex:1];
        unsigned int parsed = 0;
        if ((text.length == 6 || text.length == 8) && [[NSScanner scannerWithString:text] scanHexInt:&parsed])
            return text.length == 6 ? RGB(parsed) : [RGB(parsed & 0xFFFFFF) colorWithAlphaComponent:(parsed >> 24) / 255.0];
    }
    return fallback;
}

static CGFloat NumberValue(NSDictionary *item, NSString *key, CGFloat fallback)
{
    id value = item[key];
    return [value isKindOfClass:NSNumber.class] ? [value doubleValue] : fallback;
}

static NSString *TextValue(NSDictionary *item, NSString *key)
{
    id value = item[key];
    if ([value isKindOfClass:NSString.class]) return value;
    if ([value isKindOfClass:NSNumber.class]) return [value stringValue];
    return @"";
}

static id ShapeOf(id value)
{
    if ([value isKindOfClass:NSArray.class]) {
        NSMutableArray *shape = [NSMutableArray array];
        for (id child in value) [shape addObject:ShapeOf(child)];
        return shape;
    }
    if (![value isKindOfClass:NSDictionary.class]) return value ?: NSNull.null;
    NSMutableDictionary *shape = [NSMutableDictionary dictionary];
    NSString *type = [value[@"type"] isKindOfClass:NSString.class] ? value[@"type"] : @"";
    BOOL label = [type isEqualToString:@"text"] || [type isEqualToString:@"heading"];
    for (NSString *key in value) {
        if (label && ([key isEqualToString:@"text"] || [key isEqualToString:@"color"])) continue;
        if ([type isEqualToString:@"input"] && [key isEqualToString:@"value"]) continue;
        shape[key] = ShapeOf(value[key]);
    }
    return shape;
}

static NSArray<NSDictionary *> *ItemList(id value)
{
    NSMutableArray *items = [NSMutableArray array];
    if (![value isKindOfClass:NSArray.class]) return items;
    for (id item in value)
        if ([item isKindOfClass:NSDictionary.class]) [items addObject:item];
    return items;
}

@interface AstralPluginSheet : UIViewController <UIAdaptivePresentationControllerDelegate, UITextViewDelegate>
@property (nonatomic) uint64_t sheet;
@property (nonatomic, copy) NSDictionary *spec;
@property (nonatomic, copy) AstralSheetEvent event;
@property (nonatomic) UIStackView *stack;
@property (nonatomic) UIStackView *headerStack;
@property (nonatomic) NSLayoutConstraint *headerGap;
@property (nonatomic) UIStackView *footerStack;
@property (nonatomic) NSLayoutConstraint *footerGap;
@property (nonatomic) UILabel *titleLabel;
@property (nonatomic) UILabel *subtitleLabel;
@property (nonatomic) NSMutableDictionary<NSValue *, NSString *> *longActions;
@property (nonatomic) NSMutableDictionary<NSValue *, NSString *> *actions;
@property (nonatomic) NSMutableDictionary<NSValue *, UITextView *> *inputs;
@property (nonatomic) NSMutableDictionary<NSString *, UITextView *> *keyedInputs;
@property (nonatomic) NSMutableArray<UILabel *> *itemLabels;
@property (nonatomic, copy) NSArray *renderedShape;
@property (nonatomic, copy) NSDictionary<NSString *, NSString *> *keptTexts;
@property (nonatomic) BOOL finished;
@property (nonatomic) NSLayoutConstraint *fillHeight;
@property (nonatomic) UIScrollView *scroll;
@property (nonatomic) CGFloat compactHeight;
@end

@implementation AstralPluginSheet

- (void)viewDidLoad
{
    [super viewDidLoad];
    self.view.backgroundColor = SheetBackground();
    self.titleLabel = [UILabel new];
    self.titleLabel.font = DiscordFont(18, UIFontWeightBold);
    self.titleLabel.textColor = PrimaryText();
    self.titleLabel.textAlignment = NSTextAlignmentCenter;
    self.titleLabel.numberOfLines = 2;
    self.titleLabel.translatesAutoresizingMaskIntoConstraints = NO;
    self.subtitleLabel = [UILabel new];
    self.subtitleLabel.font = DiscordFont(13, UIFontWeightMedium);
    self.subtitleLabel.textColor = MutedText();
    self.subtitleLabel.textAlignment = NSTextAlignmentCenter;
    self.subtitleLabel.translatesAutoresizingMaskIntoConstraints = NO;
    UIScrollView *scroll = [UIScrollView new];
    scroll.translatesAutoresizingMaskIntoConstraints = NO;
    scroll.alwaysBounceVertical = YES;
    scroll.keyboardDismissMode = UIScrollViewKeyboardDismissModeInteractive;
    self.stack = [UIStackView new];
    self.stack.axis = UILayoutConstraintAxisVertical;
    self.stack.spacing = 12;
    self.stack.translatesAutoresizingMaskIntoConstraints = NO;
    [scroll addSubview:self.stack];
    self.scroll = scroll;
    self.headerStack = [UIStackView new];
    self.headerStack.axis = UILayoutConstraintAxisVertical;
    self.headerStack.spacing = 12;
    self.headerStack.translatesAutoresizingMaskIntoConstraints = NO;
    [self.view addSubview:self.titleLabel];
    [self.view addSubview:self.subtitleLabel];
    [self.view addSubview:self.headerStack];
    self.footerStack = [UIStackView new];
    self.footerStack.axis = UILayoutConstraintAxisVertical;
    self.footerStack.spacing = 12;
    self.footerStack.translatesAutoresizingMaskIntoConstraints = NO;
    [self.view addSubview:self.footerStack];
    [self.view addSubview:scroll];
    UILayoutGuide *safe = self.view.safeAreaLayoutGuide;
    [NSLayoutConstraint activateConstraints:@[
        [self.titleLabel.topAnchor constraintEqualToAnchor:safe.topAnchor constant:22],
        [self.titleLabel.leadingAnchor constraintEqualToAnchor:safe.leadingAnchor constant:kInset],
        [self.titleLabel.trailingAnchor constraintEqualToAnchor:safe.trailingAnchor constant:-kInset],
        [self.subtitleLabel.topAnchor constraintEqualToAnchor:self.titleLabel.bottomAnchor constant:2],
        [self.subtitleLabel.leadingAnchor constraintEqualToAnchor:safe.leadingAnchor constant:kInset],
        [self.subtitleLabel.trailingAnchor constraintEqualToAnchor:safe.trailingAnchor constant:-kInset],
        [self.headerStack.topAnchor constraintEqualToAnchor:self.subtitleLabel.bottomAnchor constant:14],
        [self.headerStack.leadingAnchor constraintEqualToAnchor:safe.leadingAnchor constant:kInset],
        [self.headerStack.trailingAnchor constraintEqualToAnchor:safe.trailingAnchor constant:-kInset],
        [scroll.leadingAnchor constraintEqualToAnchor:safe.leadingAnchor],
        [scroll.trailingAnchor constraintEqualToAnchor:safe.trailingAnchor],
        [self.footerStack.leadingAnchor constraintEqualToAnchor:safe.leadingAnchor constant:kInset],
        [self.footerStack.trailingAnchor constraintEqualToAnchor:safe.trailingAnchor constant:-kInset],
        [self.footerStack.bottomAnchor constraintEqualToAnchor:self.view.keyboardLayoutGuide.topAnchor constant:-kInset],
        [self.stack.topAnchor constraintEqualToAnchor:scroll.contentLayoutGuide.topAnchor],
        [self.stack.bottomAnchor constraintEqualToAnchor:scroll.contentLayoutGuide.bottomAnchor constant:-kInset],
        [self.stack.leadingAnchor constraintEqualToAnchor:scroll.frameLayoutGuide.leadingAnchor constant:kInset],
        [self.stack.trailingAnchor constraintEqualToAnchor:scroll.frameLayoutGuide.trailingAnchor constant:-kInset],
    ]];
    self.headerGap = [scroll.topAnchor constraintEqualToAnchor:self.headerStack.bottomAnchor];
    self.headerGap.active = YES;
    self.footerGap = [scroll.bottomAnchor constraintEqualToAnchor:self.footerStack.topAnchor];
    self.footerGap.active = YES;
    self.fillHeight = [self.stack.heightAnchor constraintGreaterThanOrEqualToAnchor:scroll.frameLayoutGuide.heightAnchor constant:-kInset];
    [self render];
}

- (void)viewDidLayoutSubviews
{
    [super viewDidLayoutSubviews];
    if (![self.spec[@"compact"] boolValue]) return;
    CGFloat chrome = CGRectGetHeight(self.view.bounds) - CGRectGetHeight(self.scroll.frame) - self.view.safeAreaInsets.bottom;
    CGFloat fitting = ceil(chrome + self.scroll.contentSize.height);
    if (fabs(fitting - self.compactHeight) < 1) return;
    self.compactHeight = fitting;
    UISheetPresentationController *presentation = self.sheetPresentationController;
    [presentation animateChanges:^{
        [presentation invalidateDetents];
    }];
}

- (void)collectLabelItems:(NSArray *)items into:(NSMutableArray<NSDictionary *> *)labels
{
    for (NSDictionary *item in ItemList(items)) {
        NSString *type = TextValue(item, @"type");
        if ([type isEqualToString:@"text"] || [type isEqualToString:@"heading"]) [labels addObject:item];
        [self collectLabelItems:item[@"items"] into:labels];
    }
}

- (BOOL)updateInPlace
{
    NSArray *shape = @[ ShapeOf(self.spec[@"header"]), ShapeOf(self.spec[@"items"]), ShapeOf(self.spec[@"footer"]) ];
    if (!self.renderedShape || ![self.renderedShape isEqual:shape]) {
        self.renderedShape = shape;
        return NO;
    }
    NSMutableArray<NSDictionary *> *labels = [NSMutableArray array];
    [self collectLabelItems:self.spec[@"header"] into:labels];
    [self collectLabelItems:self.spec[@"items"] into:labels];
    [self collectLabelItems:self.spec[@"footer"] into:labels];
    if (labels.count != self.itemLabels.count) return NO;
    self.titleLabel.text = TextValue(self.spec, @"title");
    self.subtitleLabel.text = TextValue(self.spec, @"subtitle");
    [labels enumerateObjectsUsingBlock:^(NSDictionary *item, NSUInteger index, __unused BOOL *stop) {
        UILabel *label = self.itemLabels[index];
        BOOL heading = [TextValue(item, @"type") isEqualToString:@"heading"];
        label.textColor = ColorValue(item[@"color"], heading ? MutedText() : PrimaryText());
        label.attributedText = [self richText:item label:label];
    }];
    return YES;
}

- (void)render
{
    if ([self updateInPlace]) return;
    self.itemLabels = [NSMutableArray array];
    self.actions = [NSMutableDictionary dictionary];
    self.inputs = [NSMutableDictionary dictionary];
    NSMutableDictionary<NSString *, NSString *> *kept = [NSMutableDictionary dictionary];
    NSString *focusedKey = nil;
    NSRange focusedSelection = NSMakeRange(0, 0);
    for (NSString *key in self.keyedInputs) {
        UITextView *existing = self.keyedInputs[key];
        kept[key] = existing.text ?: @"";
        if (!existing.isFirstResponder) continue;
        focusedKey = key;
        focusedSelection = existing.selectedRange;
    }
    self.keptTexts = kept;
    self.keyedInputs = [NSMutableDictionary dictionary];
    self.longActions = [NSMutableDictionary dictionary];
    self.titleLabel.text = TextValue(self.spec, @"title");
    self.subtitleLabel.text = TextValue(self.spec, @"subtitle");
    for (UIView *view in self.headerStack.arrangedSubviews) [view removeFromSuperview];
    for (NSDictionary *item in ItemList(self.spec[@"header"])) {
        UIView *view = [self viewForItem:item];
        if (view) [self.headerStack addArrangedSubview:view];
    }
    self.headerGap.constant = self.headerStack.arrangedSubviews.count ? 14 : 0;
    for (UIView *view in self.footerStack.arrangedSubviews) [view removeFromSuperview];
    for (NSDictionary *item in ItemList(self.spec[@"footer"])) {
        UIView *view = [self viewForItem:item];
        if (view) [self.footerStack addArrangedSubview:view];
    }
    self.footerGap.constant = self.footerStack.arrangedSubviews.count ? -12 : kInset;
    for (UIView *view in self.stack.arrangedSubviews) [view removeFromSuperview];
    BOOL fills = NO;
    for (NSDictionary *item in ItemList(self.spec[@"items"])) {
        UIView *view = [self viewForItem:item];
        if (view) [self.stack addArrangedSubview:view];
        fills = fills || [item[@"fill"] boolValue];
    }
    self.fillHeight.active = fills;
    self.keptTexts = nil;
    UITextView *refocus = focusedKey ? self.keyedInputs[focusedKey] : nil;
    if (!refocus) return;
    [refocus becomeFirstResponder];
    refocus.selectedRange = NSMakeRange(MIN(focusedSelection.location, refocus.text.length), 0);
}

- (void)send:(NSString *)action value:(NSString *)value
{
    if (action.length) self.event(action, value ?: @"", NO);
}

- (void)finish
{
    if (self.finished) return;
    self.finished = YES;
    [gSheets removeObjectForKey:@(self.sheet)];
    self.event(@"", @"", YES);
}

- (void)presentationControllerDidDismiss:(__unused UIPresentationController *)presentationController
{
    [self finish];
}

- (void)viewDidDisappear:(BOOL)animated
{
    [super viewDidDisappear:animated];
    if (self.isBeingDismissed || !self.presentingViewController) [self finish];
}

- (void)tapped:(UITapGestureRecognizer *)recognizer
{
    [self send:self.actions[[NSValue valueWithNonretainedObject:recognizer.view]] value:@""];
}

- (void)held:(UILongPressGestureRecognizer *)recognizer
{
    if (recognizer.state != UIGestureRecognizerStateBegan) return;
    [self send:self.longActions[[NSValue valueWithNonretainedObject:recognizer.view]] value:@""];
}

- (void)pressed:(UIButton *)button
{
    [self send:self.actions[[NSValue valueWithNonretainedObject:button]] value:@""];
}

- (void)submitted:(UIButton *)button
{
    NSValue *key = [NSValue valueWithNonretainedObject:button];
    UITextView *input = self.inputs[key];
    NSString *text = [input.text stringByTrimmingCharactersInSet:NSCharacterSet.whitespaceAndNewlineCharacterSet];
    if (!text.length) return;
    [self send:self.actions[key] value:text];
    input.text = @"";
    [input resignFirstResponder];
}

- (BOOL)textView:(UITextView *)textView shouldChangeTextInRange:(NSRange)range replacementText:(NSString *)text
{
    return textView.text.length - range.length + text.length <= kMaximumInput;
}

- (void)attachAction:(NSDictionary *)item toView:(UIView *)view
{
    NSString *longAction = TextValue(item, @"long_action");
    if (longAction.length) {
        self.longActions[[NSValue valueWithNonretainedObject:view]] = longAction;
        view.userInteractionEnabled = YES;
        UILongPressGestureRecognizer *hold = [[UILongPressGestureRecognizer alloc] initWithTarget:self action:@selector(held:)];
        hold.minimumPressDuration = 0.35;
        [view addGestureRecognizer:hold];
    }
    NSString *action = TextValue(item, @"action");
    if (!action.length) return;
    self.actions[[NSValue valueWithNonretainedObject:view]] = action;
    view.userInteractionEnabled = YES;
    [view addGestureRecognizer:[[UITapGestureRecognizer alloc] initWithTarget:self action:@selector(tapped:)]];
}

- (UIView *)viewForItem:(NSDictionary *)item
{
    NSString *type = TextValue(item, @"type");
    UIView *view = nil;
    if ([type isEqualToString:@"heading"]) {
        view = [self label:item size:NumberValue(item, @"size", 13) weight:UIFontWeightBold color:MutedText()];
        [self.itemLabels addObject:(UILabel *)view];
    } else if ([type isEqualToString:@"text"]) {
        view = [self label:item
                      size:NumberValue(item, @"size", 15)
                    weight:[item[@"bold"] boolValue] ? UIFontWeightSemibold : UIFontWeightRegular
                     color:PrimaryText()];
        [self.itemLabels addObject:(UILabel *)view];
    } else if ([type isEqualToString:@"message"])
        view = [self message:item];
    else if ([type isEqualToString:@"attachment"])
        view = [self attachment:item];
    else if ([type isEqualToString:@"code"])
        view = [self code:item];
    else if ([type isEqualToString:@"image"])
        view = [self image:item];
    else if ([type isEqualToString:@"video"])
        view = [self video:item];
    else if ([type isEqualToString:@"icon"])
        view = [self icon:item];
    else if ([type isEqualToString:@"row"] || [type isEqualToString:@"column"])
        view = [self group:item horizontal:[type isEqualToString:@"row"]];
    else if ([type isEqualToString:@"buttons"])
        view = [self buttons:item];
    else if ([type isEqualToString:@"input"])
        view = [self input:item];
    else if ([type isEqualToString:@"divider"])
        view = [self divider];
    else if ([type isEqualToString:@"spacer"])
        view = [self spacer:NumberValue(item, @"size", 8)];
    else if ([type isEqualToString:@"web"])
        view = [self web:item];
    if (!view) return nil;
    if (item[@"background"] || item[@"border"]) view = [self card:view item:item];
    view.translatesAutoresizingMaskIntoConstraints = NO;
    if (![type isEqualToString:@"buttons"] && ![type isEqualToString:@"input"]) [self attachAction:item toView:view];
    if (item[@"opacity"]) view.alpha = NumberValue(item, @"opacity", 1);
    return view;
}

- (UILabel *)label:(NSDictionary *)item size:(CGFloat)size weight:(UIFontWeight)weight color:(UIColor *)fallback
{
    UILabel *label = [UILabel new];
    label.font = [item[@"mono"] boolValue] ? [UIFont monospacedSystemFontOfSize:size weight:weight] : DiscordFont(size, weight);
    objc_setAssociatedObject(label, &kBaseFontKey, label.font, OBJC_ASSOCIATION_RETAIN_NONATOMIC);
    label.textColor = ColorValue(item[@"color"], fallback);
    label.attributedText = [self richText:item label:label];
    label.numberOfLines = (NSInteger)NumberValue(item, @"lines", 0);
    NSString *align = TextValue(item, @"align");
    label.textAlignment = [align isEqualToString:@"center"]
                              ? NSTextAlignmentCenter
                              : ([align isEqualToString:@"end"] ? NSTextAlignmentRight : NSTextAlignmentNatural);
    [label setContentCompressionResistancePriority:UILayoutPriorityDefaultLow forAxis:UILayoutConstraintAxisHorizontal];
    return label;
}

- (UIView *)message:(NSDictionary *)item
{
    NSDictionary *author = [item[@"author"] isKindOfClass:NSDictionary.class] ? item[@"author"] : @{};
    NSMutableArray<NSDictionary *> *authorItems = [NSMutableArray array];
    NSMutableDictionary *name = [@{
        @"type" : @"text",
        @"text" : TextValue(author, @"name"),
        @"bold" : @YES,
    } mutableCopy];
    if (author[@"color"]) name[@"color"] = author[@"color"];
    [authorItems addObject:name];
    NSString *badge = TextValue(author, @"guild_badge_url");
    NSString *tag = TextValue(author, @"guild_tag");
    if (badge.length && tag.length) [authorItems addObject:@{@"type" : @"image", @"url" : badge, @"size" : @16, @"alt" : tag}];
    if (tag.length) [authorItems addObject:@{@"type" : @"text", @"text" : tag, @"size" : @12, @"color" : @"muted"}];

    NSMutableArray<NSDictionary *> *bodyItems = [NSMutableArray arrayWithObject:@{
        @"type" : @"row",
        @"spacing" : @4,
        @"align" : @"center",
        @"items" : authorItems,
    }];
    NSString *content = TextValue(item, @"content");
    if (content.length || [item[@"runs"] isKindOfClass:NSArray.class]) {
        NSMutableDictionary *text = [@{@"type" : @"text", @"text" : content} mutableCopy];
        if (item[@"runs"]) text[@"runs"] = item[@"runs"];
        [bodyItems addObject:text];
    }
    [bodyItems addObjectsFromArray:ItemList(item[@"attachments"])];
    NSDictionary *body = @{@"type" : @"column", @"spacing" : @6, @"items" : bodyItems};

    NSMutableArray<NSDictionary *> *rowItems = [NSMutableArray array];
    NSString *avatarURL = TextValue(author, @"avatar_url");
    if (avatarURL.length) {
        NSMutableDictionary *avatar = [@{@"type" : @"image", @"url" : avatarURL, @"round" : @YES, @"size" : @40} mutableCopy];
        NSString *decoration = TextValue(author, @"decoration_url");
        if (decoration.length) avatar[@"decoration_url"] = decoration;
        [rowItems addObject:avatar];
    }
    [rowItems addObject:body];
    return [self group:@{@"type" : @"row", @"spacing" : @12, @"align" : @"top", @"items" : rowItems} horizontal:YES];
}

- (UIView *)attachment:(NSDictionary *)item
{
    NSString *filename = TextValue(item, @"filename");
    if (!filename.length) filename = TextValue(item, @"url");
    UIView *icon = [self icon:@{@"name" : @"file", @"size" : @18, @"color" : @"muted"}];
    UILabel *label = [self label:@{@"text" : filename, @"size" : @14, @"bold" : @YES}
                            size:14
                          weight:UIFontWeightSemibold
                           color:PrimaryText()];
    UIStackView *row = [UIStackView new];
    row.axis = UILayoutConstraintAxisHorizontal;
    row.alignment = UIStackViewAlignmentCenter;
    row.spacing = 10;
    [row addArrangedSubview:icon];
    [row addArrangedSubview:label];
    [label setContentCompressionResistancePriority:UILayoutPriorityDefaultLow forAxis:UILayoutConstraintAxisHorizontal];
    return [self card:row item:@{@"padding" : @10, @"radius" : @8}];
}

- (void)loadImage:(NSString *)address completion:(void (^)(UIImage *))completion
{
    UIImage *cached = [gImages objectForKey:address];
    if (cached) {
        completion(cached);
        return;
    }
    NSURL *url = [address hasPrefix:@"https://"] ? [NSURL URLWithString:address] : nil;
    if (!url) return;
    void (^deliver)(NSData *) = ^(NSData *data) {
        UIImage *image = data ? PreviewImage(data) : nil;
        if (!image) return;
        [gImages setObject:image forKey:address];
        dispatch_async(dispatch_get_main_queue(), ^{
            completion(image);
        });
    };
    dispatch_async(dispatch_get_global_queue(QOS_CLASS_USER_INITIATED, 0), ^{
        AstralOwned owned = astral_ios_cached_image(AstralTextOf(address));
        if (owned.bytes) {
            NSData *data = [NSData dataWithBytes:owned.bytes length:owned.length];
            astral_ios_free(owned);
            deliver(data);
            return;
        }
        [[NSURLSession.sharedSession dataTaskWithURL:url
                                   completionHandler:^(NSData *data, __unused NSURLResponse *response, __unused NSError *error) {
                                       deliver(data);
                                   }] resume];
    });
}

- (NSAttributedString *)richText:(NSDictionary *)item label:(UILabel *)label
{
    NSString *text = TextValue(item, @"text");
    UIColor *color = ColorValue(item[@"color"], label.textColor ?: PrimaryText());
    UIFont *base = objc_getAssociatedObject(label, &kBaseFontKey) ?: label.font;
    objc_setAssociatedObject(label, &kBaseFontKey, base, OBJC_ASSOCIATION_RETAIN_NONATOMIC);
    NSMutableAttributedString *result =
        [[NSMutableAttributedString alloc] initWithString:text
                                               attributes:@{NSFontAttributeName : base, NSForegroundColorAttributeName : color}];
    NSArray<NSDictionary *> *runs = [item[@"runs"] isKindOfClass:NSArray.class] ? item[@"runs"] : @[];
    runs = [runs sortedArrayUsingComparator:^NSComparisonResult(NSDictionary *first, NSDictionary *second) {
        return [second[@"start"] compare:first[@"start"]];
    }];
    __weak UILabel *weakLabel = label;
    NSMutableArray<NSDictionary *> *replacements = [NSMutableArray array];
    for (NSDictionary *run in runs) {
        NSRange range = UTF8Range(text, NumberValue(run, @"start", 0), NumberValue(run, @"length", 0));
        if (range.location == NSNotFound || NSMaxRange(range) > result.length) continue;
        NSString *style = TextValue(run, @"style");
        UIFont *font = base;
        UIFontDescriptorSymbolicTraits traits = font.fontDescriptor.symbolicTraits;
        if ([style isEqualToString:@"bold"] || [style hasPrefix:@"heading"]) traits |= UIFontDescriptorTraitBold;
        if ([style isEqualToString:@"italic"]) traits |= UIFontDescriptorTraitItalic;
        if (([style isEqualToString:@"bold"] || [style isEqualToString:@"italic"] || [style hasPrefix:@"heading"]) &&
            [font.fontDescriptor fontDescriptorWithSymbolicTraits:traits])
            [result addAttribute:NSFontAttributeName
                           value:[UIFont fontWithDescriptor:[font.fontDescriptor fontDescriptorWithSymbolicTraits:traits]
                                                       size:font.pointSize]
                           range:range];
        if ([style isEqualToString:@"spoiler"])
            [result addAttribute:NSForegroundColorAttributeName value:UIColor.clearColor range:range];
        else if ([style isEqualToString:@"quote"] || [style isEqualToString:@"subtext"])
            [result addAttribute:NSForegroundColorAttributeName value:MutedText() range:range];
        if ([style isEqualToString:@"underline"])
            [result addAttribute:NSUnderlineStyleAttributeName value:@(NSUnderlineStyleSingle) range:range];
        if ([style isEqualToString:@"strike"])
            [result addAttribute:NSStrikethroughStyleAttributeName value:@(NSUnderlineStyleSingle) range:range];
        if ([style isEqualToString:@"spoiler"]) [result addAttribute:NSBackgroundColorAttributeName value:MutedText() range:range];
        if ([style isEqualToString:@"code"]) {
            [result addAttribute:NSFontAttributeName value:DiscordMonoFont(font.pointSize) range:range];
            [result addAttribute:NSBackgroundColorAttributeName value:CodeBackground() range:range];
        }
        if ([style isEqualToString:@"subtext"])
            [result addAttribute:NSFontAttributeName value:DiscordFont(font.pointSize * 0.85, UIFontWeightRegular) range:range];
        if ([style isEqualToString:@"heading1"] || [style isEqualToString:@"heading2"] || [style isEqualToString:@"heading3"]) {
            CGFloat factor = [style isEqualToString:@"heading1"] ? 1.3 : [style isEqualToString:@"heading2"] ? 1.15 : 1.05;
            [result addAttribute:NSFontAttributeName value:DiscordFont(font.pointSize * factor, UIFontWeightBold) range:range];
        }
        if ([style isEqualToString:@"marker"] || [style isEqualToString:@"image"]) [replacements addObject:run];
    }
    for (NSDictionary *run in replacements) {
        NSRange range = UTF8Range(text, NumberValue(run, @"start", 0), NumberValue(run, @"length", 0));
        if (range.location == NSNotFound || NSMaxRange(range) > result.length) continue;
        if ([TextValue(run, @"style") isEqualToString:@"marker"]) {
            [result deleteCharactersInRange:range];
            continue;
        }
        NSString *address = TextValue(run, @"image");
        UIImage *image = [gImages objectForKey:address];
        NSTextAttachment *attachment = [NSTextAttachment new];
        attachment.image = image;
        attachment.bounds = CGRectMake(0, -3, 18, 18);
        [result replaceCharactersInRange:range withAttributedString:[NSAttributedString attributedStringWithAttachment:attachment]];
        if (!image) {
            [self loadImage:address
                 completion:^(__unused UIImage *loaded) {
                     UILabel *target = weakLabel;
                     if (target) target.attributedText = [self richText:item label:target];
                 }];
        }
    }
    return result;
}

- (UIView *)code:(NSDictionary *)item
{
    UITextView *text = [UITextView new];
    text.text = TextValue(item, @"text");
    text.editable = NO;
    text.selectable = YES;
    text.font = DiscordMonoFont(NumberValue(item, @"size", 12));
    text.textColor = PrimaryText();
    text.backgroundColor = CodeBackground();
    text.layer.cornerRadius = kCornerRadius;
    text.textContainerInset = UIEdgeInsetsMake(10, 8, 10, 8);
    CGFloat height = NumberValue(item, @"height", 0);
    if ([item[@"fill"] boolValue]) {
        [text.heightAnchor constraintGreaterThanOrEqualToConstant:height > 0 ? height : kFillMinimumHeight].active = YES;
        [text setContentHuggingPriority:1 forAxis:UILayoutConstraintAxisVertical];
        [text setContentCompressionResistancePriority:UILayoutPriorityDefaultLow forAxis:UILayoutConstraintAxisVertical];
    } else if (height > 0) {
        [text.heightAnchor constraintEqualToConstant:height].active = YES;
    } else {
        text.scrollEnabled = NO;
    }
    return text;
}

- (UIView *)image:(NSDictionary *)item
{
    CGFloat size = NumberValue(item, @"size", 40);
    CGFloat width = NumberValue(item, @"width", size), height = NumberValue(item, @"height", size);
    NSString *address = TextValue(item, @"url");
    NSString *decorationAddress = TextValue(item, @"decoration_url");
    UIImageView *view = [UIImageView new];
    view.translatesAutoresizingMaskIntoConstraints = NO;
    view.contentMode =
        [TextValue(item, @"fit") isEqualToString:@"cover"] ? UIViewContentModeScaleAspectFill : UIViewContentModeScaleAspectFit;
    view.clipsToBounds = YES;
    view.layer.cornerRadius = [item[@"round"] boolValue] ? MIN(width, height) / 2 : NumberValue(item, @"radius", 0);
    [self loadImage:address
         completion:^(UIImage *image) {
             view.image = image;
         }];
    if (!decorationAddress.length) {
        [view.widthAnchor constraintEqualToConstant:width].active = YES;
        [view.heightAnchor constraintEqualToConstant:height].active = YES;
        return view;
    }
    UIView *container = [UIView new];
    container.translatesAutoresizingMaskIntoConstraints = NO;
    [container.widthAnchor constraintEqualToConstant:width].active = YES;
    [container.heightAnchor constraintEqualToConstant:height].active = YES;
    [container addSubview:view];
    CGFloat avatarWidth = width * 0.78, avatarHeight = height * 0.78;
    [NSLayoutConstraint activateConstraints:@[
        [view.centerXAnchor constraintEqualToAnchor:container.centerXAnchor],
        [view.centerYAnchor constraintEqualToAnchor:container.centerYAnchor],
        [view.widthAnchor constraintEqualToConstant:avatarWidth],
        [view.heightAnchor constraintEqualToConstant:avatarHeight],
    ]];
    UIImageView *decoration = [UIImageView new];
    decoration.translatesAutoresizingMaskIntoConstraints = NO;
    decoration.contentMode = UIViewContentModeScaleAspectFit;
    [container addSubview:decoration];
    [NSLayoutConstraint activateConstraints:@[
        [decoration.leadingAnchor constraintEqualToAnchor:container.leadingAnchor],
        [decoration.trailingAnchor constraintEqualToAnchor:container.trailingAnchor],
        [decoration.topAnchor constraintEqualToAnchor:container.topAnchor],
        [decoration.bottomAnchor constraintEqualToAnchor:container.bottomAnchor],
    ]];
    [self loadImage:decorationAddress
         completion:^(UIImage *image) {
             decoration.image = image;
         }];
    return container;
}

- (UIView *)video:(NSDictionary *)item
{
    AstralSheetVideoView *view = [[AstralSheetVideoView alloc] initWithAddress:TextValue(item, @"url")];
    view.translatesAutoresizingMaskIntoConstraints = NO;
    [view.widthAnchor constraintEqualToConstant:NumberValue(item, @"width", 240)].active = YES;
    [view.heightAnchor constraintEqualToConstant:NumberValue(item, @"height", 160)].active = YES;
    view.layer.cornerRadius = NumberValue(item, @"radius", 8);
    view.clipsToBounds = YES;
    return view;
}

- (UIView *)web:(NSDictionary *)item
{
    WKWebViewConfiguration *configuration = [WKWebViewConfiguration new];
    configuration.websiteDataStore = WKWebsiteDataStore.nonPersistentDataStore;
    configuration.allowsInlineMediaPlayback = YES;
    WKWebView *view = [[WKWebView alloc] initWithFrame:CGRectZero configuration:configuration];
    view.opaque = NO;
    view.backgroundColor = UIColor.clearColor;
    view.translatesAutoresizingMaskIntoConstraints = NO;
    [view.heightAnchor constraintEqualToConstant:NumberValue(item, @"height", 240)].active = YES;
    view.layer.cornerRadius = NumberValue(item, @"radius", 8);
    view.clipsToBounds = YES;
    NSString *html = TextValue(item, @"html");
    NSURL *url = [NSURL URLWithString:TextValue(item, @"url")];
    if (html.length)
        [view loadHTMLString:html baseURL:nil];
    else if ([url.scheme isEqualToString:@"https"])
        [view loadRequest:[NSURLRequest requestWithURL:url]];
    return view;
}

- (UIView *)icon:(NSDictionary *)item
{
    static NSDictionary<NSString *, NSString *> *symbols;
    static dispatch_once_t once;
    dispatch_once(&once, ^{
        symbols = @{
            @"thumbs_up" : @"hand.thumbsup.fill",
            @"thumbs_down" : @"hand.thumbsdown.fill",
            @"star" : @"star.fill",
            @"star_outline" : @"star",
            @"voice_normal" : @"speaker.wave.2.fill",
            @"chevron_right" : @"chevron.right",
            @"flag" : @"flag.fill",
            @"deny" : @"nosign",
            @"trash" : @"trash.fill",
            @"info" : @"info.circle.fill",
            @"link" : @"link",
            @"file" : @"doc.fill",
            @"warning" : @"exclamationmark.triangle.fill",
        };
    });
    CGFloat size = NumberValue(item, @"size", 16);
    UIImageSymbolConfiguration *configuration = [UIImageSymbolConfiguration configurationWithPointSize:size
                                                                                                weight:UIImageSymbolWeightSemibold];
    UIImageView *view = [[UIImageView alloc] initWithImage:[UIImage systemImageNamed:symbols[TextValue(item, @"name")] ?: @"questionmark"
                                                                   withConfiguration:configuration]];
    view.tintColor = ColorValue(item[@"color"], MutedText());
    view.contentMode = UIViewContentModeCenter;
    [view.widthAnchor constraintEqualToConstant:size + 4].active = YES;
    [view.heightAnchor constraintEqualToConstant:size + 4].active = YES;
    return view;
}

- (UIView *)group:(NSDictionary *)item horizontal:(BOOL)horizontal
{
    UIStackView *stack = [UIStackView new];
    stack.axis = horizontal ? UILayoutConstraintAxisHorizontal : UILayoutConstraintAxisVertical;
    stack.spacing = NumberValue(item, @"spacing", horizontal ? 10 : 4);
    stack.alignment = horizontal
                          ? ([TextValue(item, @"align") isEqualToString:@"top"] ? UIStackViewAlignmentTop : UIStackViewAlignmentCenter)
                          : UIStackViewAlignmentFill;
    BOOL stretches = NO;
    for (NSDictionary *child in ItemList(item[@"items"])) {
        UIView *view = [self viewForItem:child];
        if (!view) continue;
        NSString *type = TextValue(child, @"type");
        stretches |= [type isEqualToString:@"column"] || [child[@"grow"] boolValue];
        if (horizontal && ![type isEqualToString:@"column"] && ![child[@"grow"] boolValue])
            [view setContentHuggingPriority:UILayoutPriorityRequired forAxis:UILayoutConstraintAxisHorizontal];
        [stack addArrangedSubview:view];
    }
    if (horizontal && !stretches) {
        UIView *spacer = [UIView new];
        [spacer setContentHuggingPriority:1 forAxis:UILayoutConstraintAxisHorizontal];
        [spacer setContentCompressionResistancePriority:1 forAxis:UILayoutConstraintAxisHorizontal];
        [stack addArrangedSubview:spacer];
    }
    return stack;
}

- (UIButton *)button:(NSDictionary *)item
{
    NSString *style = TextValue(item, @"style");
    UIButtonConfiguration *configuration = UIButtonConfiguration.filledButtonConfiguration;
    configuration.title = TextValue(item, @"label");
    configuration.cornerStyle = UIButtonConfigurationCornerStyleFixed;
    configuration.background.cornerRadius = kCornerRadius;
    configuration.baseForegroundColor = UIColor.whiteColor;
    configuration.baseBackgroundColor = [style isEqualToString:@"danger"]    ? RGB(0xDA373C)
                                        : [style isEqualToString:@"primary"] ? RGB(0x5865F2)
                                                                             : Themed(0x4E5058, 0x6D6F78);
    configuration.titleTextAttributesTransformer = ^NSDictionary *(NSDictionary *attributes) {
        NSMutableDictionary *updated = [attributes mutableCopy];
        updated[NSFontAttributeName] = DiscordFont(15, UIFontWeightSemibold);
        return updated;
    };
    UIButton *button = [UIButton buttonWithConfiguration:configuration primaryAction:nil];
    button.enabled = ![item[@"disabled"] boolValue];
    [button.heightAnchor constraintEqualToConstant:NumberValue(item, @"height", 40)].active = YES;
    self.actions[[NSValue valueWithNonretainedObject:button]] = TextValue(item, @"action");
    [button addTarget:self action:@selector(pressed:) forControlEvents:UIControlEventTouchUpInside];
    return button;
}

- (UIView *)buttons:(NSDictionary *)item
{
    UIStackView *stack = [UIStackView new];
    stack.axis =
        [TextValue(item, @"direction") isEqualToString:@"column"] ? UILayoutConstraintAxisVertical : UILayoutConstraintAxisHorizontal;
    stack.spacing = 8;
    stack.distribution = UIStackViewDistributionFillEqually;
    for (NSDictionary *child in ItemList(item[@"buttons"])) [stack addArrangedSubview:[self button:child]];
    return stack;
}

- (NSString *)initialTextFor:(NSDictionary *)item
{
    NSString *key = TextValue(item, @"key");
    NSString *kept = key.length ? self.keptTexts[key] : nil;
    return kept ?: TextValue(item, @"value");
}

- (void)track:(UITextView *)text item:(NSDictionary *)item
{
    NSString *key = TextValue(item, @"key");
    if (key.length) self.keyedInputs[key] = text;
}

- (UIView *)labelledInput:(NSDictionary *)item
{
    UITextView *text = [UITextView new];
    text.font = DiscordFont(16, UIFontWeightRegular);
    text.textColor = PrimaryText();
    text.backgroundColor = SurfaceColor();
    text.layer.cornerRadius = kCornerRadius;
    text.textContainerInset = UIEdgeInsetsMake(12, 8, 12, 8);
    text.scrollEnabled = NO;
    text.delegate = self;
    text.text = [self initialTextFor:item];
    [self track:text item:item];
    [text.heightAnchor constraintGreaterThanOrEqualToConstant:NumberValue(item, @"height", 96)].active = YES;
    UILabel *placeholder = [UILabel new];
    placeholder.text = TextValue(item, @"placeholder");
    placeholder.font = text.font;
    placeholder.textColor = MutedText();
    placeholder.translatesAutoresizingMaskIntoConstraints = NO;
    placeholder.hidden = text.text.length > 0;
    [text addSubview:placeholder];
    [NSLayoutConstraint activateConstraints:@[
        [placeholder.leadingAnchor constraintEqualToAnchor:text.leadingAnchor constant:13],
        [placeholder.topAnchor constraintEqualToAnchor:text.topAnchor constant:12],
    ]];
    __weak typeof(self) weakSelf = self;
    NSString *changeAction = TextValue(item, @"change_action");
    [NSNotificationCenter.defaultCenter addObserverForName:UITextViewTextDidChangeNotification
                                                    object:text
                                                     queue:NSOperationQueue.mainQueue
                                                usingBlock:^(__unused NSNotification *note) {
                                                    placeholder.hidden = text.text.length > 0;
                                                    [weakSelf send:changeAction value:text.text];
                                                }];
    UIButton *submit = [self button:@{@"label" : TextValue(item, @"submit_label"), @"style" : @"primary", @"action" : @""}];
    [submit removeTarget:self action:@selector(pressed:) forControlEvents:UIControlEventTouchUpInside];
    NSValue *key = [NSValue valueWithNonretainedObject:submit];
    self.actions[key] = TextValue(item, @"action");
    self.inputs[key] = text;
    [submit addTarget:self action:@selector(submitted:) forControlEvents:UIControlEventTouchUpInside];
    UIStackView *stack = [[UIStackView alloc] initWithArrangedSubviews:@[ text, submit ]];
    stack.axis = UILayoutConstraintAxisVertical;
    stack.spacing = 8;
    return stack;
}

- (UIView *)input:(NSDictionary *)item
{
    if (TextValue(item, @"submit_label").length) return [self labelledInput:item];
    UIView *container = [UIView new];
    container.backgroundColor = SurfaceColor();
    container.layer.cornerRadius = 20;
    UITextView *text = [UITextView new];
    text.font = DiscordFont(16, UIFontWeightRegular);
    text.textColor = PrimaryText();
    text.backgroundColor = UIColor.clearColor;
    text.scrollEnabled = NO;
    text.delegate = self;
    text.text = [self initialTextFor:item];
    [self track:text item:item];
    text.translatesAutoresizingMaskIntoConstraints = NO;
    UILabel *placeholder = [UILabel new];
    placeholder.text = TextValue(item, @"placeholder");
    placeholder.font = text.font;
    placeholder.textColor = MutedText();
    placeholder.translatesAutoresizingMaskIntoConstraints = NO;
    placeholder.hidden = text.text.length > 0;
    __weak typeof(self) weakSelf = self;
    NSString *changeAction = TextValue(item, @"change_action");
    [NSNotificationCenter.defaultCenter addObserverForName:UITextViewTextDidChangeNotification
                                                    object:text
                                                     queue:NSOperationQueue.mainQueue
                                                usingBlock:^(__unused NSNotification *note) {
                                                    placeholder.hidden = text.text.length > 0;
                                                    [weakSelf send:changeAction value:text.text];
                                                }];
    UIButtonConfiguration *configuration = UIButtonConfiguration.filledButtonConfiguration;
    configuration.image = [UIImage systemImageNamed:@"paperplane.fill"];
    configuration.cornerStyle = UIButtonConfigurationCornerStyleCapsule;
    configuration.baseBackgroundColor = RGB(0x5865F2);
    configuration.baseForegroundColor = UIColor.whiteColor;
    UIButton *send = [UIButton buttonWithConfiguration:configuration primaryAction:nil];
    send.translatesAutoresizingMaskIntoConstraints = NO;
    NSValue *key = [NSValue valueWithNonretainedObject:send];
    self.actions[key] = TextValue(item, @"action");
    self.inputs[key] = text;
    [send addTarget:self action:@selector(submitted:) forControlEvents:UIControlEventTouchUpInside];
    [container addSubview:text];
    [container addSubview:placeholder];
    [container addSubview:send];
    [NSLayoutConstraint activateConstraints:@[
        [text.topAnchor constraintEqualToAnchor:container.topAnchor constant:4],
        [text.bottomAnchor constraintEqualToAnchor:container.bottomAnchor constant:-4],
        [text.leadingAnchor constraintEqualToAnchor:container.leadingAnchor constant:10],
        [text.trailingAnchor constraintEqualToAnchor:send.leadingAnchor constant:-6],
        [text.heightAnchor constraintGreaterThanOrEqualToConstant:36],
        [placeholder.leadingAnchor constraintEqualToAnchor:text.leadingAnchor constant:5],
        [placeholder.centerYAnchor constraintEqualToAnchor:text.centerYAnchor],
        [send.trailingAnchor constraintEqualToAnchor:container.trailingAnchor constant:-6],
        [send.bottomAnchor constraintEqualToAnchor:container.bottomAnchor constant:-6],
        [send.widthAnchor constraintEqualToConstant:TextValue(item, @"action").length ? 32 : 0],
        [send.heightAnchor constraintEqualToConstant:32],
    ]];
    send.hidden = TextValue(item, @"action").length == 0;
    return container;
}

- (UIView *)divider
{
    UIView *line = [UIView new];
    line.backgroundColor = DividerColor();
    [line.heightAnchor constraintEqualToConstant:1 / UIScreen.mainScreen.scale].active = YES;
    return line;
}

- (UIView *)spacer:(CGFloat)size
{
    UIView *space = [UIView new];
    [space.heightAnchor constraintEqualToConstant:size].active = YES;
    return space;
}

- (UIView *)card:(UIView *)content item:(NSDictionary *)item
{
    UIView *card = [UIView new];
    card.backgroundColor = item[@"background"] ? ColorValue(item[@"background"], SurfaceColor()) : UIColor.clearColor;
    card.layer.cornerRadius = NumberValue(item, @"radius", kCornerRadius);
    if (item[@"border"]) {
        card.layer.borderColor = ColorValue(item[@"border"], MutedText()).CGColor;
        card.layer.borderWidth = NumberValue(item, @"border_width", 1);
    }
    CGFloat padding = NumberValue(item, @"padding", 12);
    content.translatesAutoresizingMaskIntoConstraints = NO;
    [card addSubview:content];
    [NSLayoutConstraint activateConstraints:@[
        [content.topAnchor constraintEqualToAnchor:card.topAnchor constant:padding],
        [content.bottomAnchor constraintEqualToAnchor:card.bottomAnchor constant:-padding],
        [content.leadingAnchor constraintEqualToAnchor:card.leadingAnchor constant:padding],
        [content.trailingAnchor constraintEqualToAnchor:card.trailingAnchor constant:-padding],
    ]];
    return card;
}

@end

static UIViewController *Presenter(void)
{
    UIViewController *top = AstralPhoenixWindow().rootViewController;
    while (top.presentedViewController && !top.presentedViewController.isBeingDismissed) top = top.presentedViewController;
    return top;
}

static BOOL SpecFlag(NSDictionary *spec, NSString *key, BOOL fallback)
{
    id value = spec[key];
    return [value isKindOfClass:NSNumber.class] ? [value boolValue] : fallback;
}

static void ApplySheetChrome(UIViewController *controller, NSDictionary *spec)
{
    controller.modalInPresentation = !SpecFlag(spec, @"dismissable", YES);
    controller.sheetPresentationController.prefersGrabberVisible = SpecFlag(spec, @"grabber", YES);
}

static const CGFloat kCompactPlaceholderHeight = 320;

static UISheetPresentationControllerDetent *CompactDetent(AstralPluginSheet *controller)
{
    __weak AstralPluginSheet *weakController = controller;
    return [UISheetPresentationControllerDetent
        customDetentWithIdentifier:@"astral.compact"
                          resolver:^CGFloat(id<UISheetPresentationControllerDetentResolutionContext> context) {
                              CGFloat height = weakController.compactHeight ?: kCompactPlaceholderHeight;
                              return MIN(height, context.maximumDetentValue);
                          }];
}

BOOL AstralOpenSheet(uint64_t sheet, NSDictionary *spec, AstralSheetEvent event)
{
    dispatch_async(dispatch_get_main_queue(), ^{
        if (!gSheets) gSheets = [NSMutableDictionary dictionary];
        if (!gImages) gImages = [NSCache new];
        UIViewController *presenter = Presenter();
        if (!presenter) {
            event(@"", @"", YES);
            return;
        }
        AstralPluginSheet *controller = [AstralPluginSheet new];
        controller.sheet = sheet;
        controller.spec = spec;
        controller.event = event;
        controller.modalPresentationStyle = UIModalPresentationPageSheet;
        UISheetPresentationController *presentation = controller.sheetPresentationController;
        BOOL expanded = [spec[@"expanded"] boolValue];
        presentation.detents = expanded
                                   ? @[ UISheetPresentationControllerDetent.largeDetent ]
                                   : @[ UISheetPresentationControllerDetent.mediumDetent, UISheetPresentationControllerDetent.largeDetent ];
        if ([spec[@"compact"] boolValue]) presentation.detents = @[ CompactDetent(controller) ];
        ApplySheetChrome(controller, spec);
        presentation.preferredCornerRadius = 16;
        controller.presentationController.delegate = controller;
        gSheets[@(sheet)] = controller;
        [presenter presentViewController:controller animated:YES completion:nil];
    });
    return YES;
}

void AstralUpdateSheet(uint64_t sheet, NSDictionary *spec)
{
    dispatch_async(dispatch_get_main_queue(), ^{
        AstralPluginSheet *controller = gSheets[@(sheet)];
        if (!controller) return;
        controller.spec = spec;
        ApplySheetChrome(controller, spec);
        if (controller.isViewLoaded) [controller render];
    });
}

void AstralCloseSheet(uint64_t sheet)
{
    dispatch_async(dispatch_get_main_queue(), ^{
        AstralPluginSheet *controller = gSheets[@(sheet)];
        if (!controller) return;
        [controller dismissViewControllerAnimated:YES
                                       completion:^{
                                           [controller finish];
                                       }];
    });
}
