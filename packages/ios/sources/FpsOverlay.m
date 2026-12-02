#import "FpsOverlay.h"

#import <QuartzCore/QuartzCore.h>
#import <UIKit/UIKit.h>

#import "PhoenixImage.h"

static const CFTimeInterval kSampleSeconds = 0.5;

@interface AstralFpsCounter : NSObject
@property (nonatomic, strong) CADisplayLink *link;
@property (nonatomic, strong) UILabel *label;
@property (nonatomic) NSUInteger frames;
@property (nonatomic) CFTimeInterval sampleStart;
@end

@implementation AstralFpsCounter

- (void)startIn:(UIWindow *)window
{
    UILabel *label = [UILabel new];
    label.font = [UIFont monospacedDigitSystemFontOfSize:12 weight:UIFontWeightSemibold];
    label.textColor = UIColor.whiteColor;
    label.backgroundColor = [UIColor colorWithWhite:0 alpha:0.6];
    label.textAlignment = NSTextAlignmentCenter;
    label.layer.cornerRadius = 6;
    label.layer.masksToBounds = YES;
    label.layer.zPosition = CGFLOAT_MAX;
    label.userInteractionEnabled = NO;
    label.text = @"-- FPS";
    label.translatesAutoresizingMaskIntoConstraints = NO;
    [window addSubview:label];
    [NSLayoutConstraint activateConstraints:@[
        [label.trailingAnchor constraintEqualToAnchor:window.safeAreaLayoutGuide.trailingAnchor constant:-8],
        [label.topAnchor constraintEqualToAnchor:window.safeAreaLayoutGuide.topAnchor constant:4],
        [label.widthAnchor constraintEqualToConstant:64],
        [label.heightAnchor constraintEqualToConstant:20],
    ]];
    self.label = label;
    self.link = [CADisplayLink displayLinkWithTarget:self selector:@selector(tick:)];
    [self.link addToRunLoop:NSRunLoop.mainRunLoop forMode:NSRunLoopCommonModes];
}

- (void)tick:(CADisplayLink *)link
{
    if (self.sampleStart == 0) self.sampleStart = link.timestamp;
    self.frames++;
    CFTimeInterval elapsed = link.timestamp - self.sampleStart;
    if (elapsed < kSampleSeconds) return;
    self.label.text = [NSString stringWithFormat:@"%.0f FPS", self.frames / elapsed];
    self.frames = 0;
    self.sampleStart = link.timestamp;
    [self.label.superview bringSubviewToFront:self.label];
}

- (void)stop
{
    [self.link invalidate];
    [self.label removeFromSuperview];
}

@end

static AstralFpsCounter *gCounter;

void AstralShowFpsOverlay(BOOL on)
{
    dispatch_async(dispatch_get_main_queue(), ^{
        [gCounter stop];
        gCounter = nil;
        UIWindow *window = AstralPhoenixWindow();
        if (!on || !window) return;
        gCounter = [AstralFpsCounter new];
        [gCounter startIn:window];
    });
}
