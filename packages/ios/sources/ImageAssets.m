#import "ImageAssets.h"

#import <UIKit/UIKit.h>
#import <objc/runtime.h>

#import "AstralCore.h"
#import "IconPacks.h"

static NSString *const kAssetPrefix = @"astral_";
static const CGFloat kIconPoints = 24;
static const CGFloat kAssetScale = 3;

static UIImage *(*originalNamedInBundleTraits)(id, SEL, NSString *, NSBundle *, UITraitCollection *);
static UIImage *(*originalNamedInBundleConfiguration)(id, SEL, NSString *, NSBundle *, UIImageConfiguration *);
static NSCache<NSString *, UIImage *> *gImages;
static NSString *const kTintedPrefix = @"astral_tinted_";

static UITraitCollection *gAppTraits;

static UITraitCollection *AppTraits(void)
{
    if (NSThread.isMainThread) {
        for (UIScene *scene in UIApplication.sharedApplication.connectedScenes) {
            if (![scene isKindOfClass:UIWindowScene.class]) continue;
            for (UIWindow *window in ((UIWindowScene *)scene).windows) {
                if (window.isKeyWindow || !gAppTraits) gAppTraits = window.traitCollection;
            }
        }
    }
    return gAppTraits ?: [UITraitCollection traitCollectionWithUserInterfaceStyle:UIUserInterfaceStyleDark];
}

static UIImage *RenderedAsset(NSString *name)
{
    BOOL dark = AppTraits().userInterfaceStyle != UIUserInterfaceStyleLight;
    AstralAssetImage asset = astral_ios_asset_image(AstralTextOf(name), (uint32_t)ceil(kIconPoints * kAssetScale), dark);
    if (!asset.png.bytes) return nil;
    NSData *data = [NSData dataWithBytes:asset.png.bytes length:asset.png.length];
    astral_ios_free(asset.png);
    UIImage *decoded = [UIImage imageWithData:data];
    if (!decoded.CGImage) return nil;
    CGFloat scale = MAX(CGImageGetWidth(decoded.CGImage) / kIconPoints, 1);
    UIImage *image = [UIImage imageWithCGImage:decoded.CGImage scale:scale orientation:UIImageOrientationUp];
    return [image imageWithRenderingMode:asset.keeps_colors ? UIImageRenderingModeAlwaysOriginal : UIImageRenderingModeAlwaysTemplate];
}

static UIImage *AstralImage(NSString *name)
{
    if (![name hasPrefix:kAssetPrefix]) return AstralIconPackImage(name);
    if (![name hasPrefix:kTintedPrefix]) {
        UIImage *packed = AstralIconPackImage(name);
        if (packed) return packed;
    }
    UIImage *cached = [gImages objectForKey:name];
    if (cached) return cached;
    UIImage *image = RenderedAsset(name);
    if (image) [gImages setObject:image forKey:name];
    return image;
}

static NSBundle *PhoenixBundle(void)
{
    static NSBundle *bundle;
    static dispatch_once_t once;
    dispatch_once(&once, ^{
        NSString *path = [NSBundle.mainBundle.privateFrameworksPath stringByAppendingPathComponent:@"PhoenixFatClient.framework"];
        bundle = [NSBundle bundleWithPath:path];
    });
    return bundle;
}

static NSDictionary<NSString *, NSString *> *SharedImagePaths(void)
{
    static NSDictionary<NSString *, NSString *> *paths;
    static dispatch_once_t once;
    dispatch_once(&once, ^{
        NSString *index = [PhoenixBundle() pathForResource:@"rn_shared_images" ofType:@"txt"];
        NSString *text = index ? [NSString stringWithContentsOfFile:index encoding:NSUTF8StringEncoding error:nil] : nil;
        NSMutableDictionary<NSString *, NSString *> *found = [NSMutableDictionary dictionary];
        for (NSString *line in [text componentsSeparatedByString:@"\n"]) {
            NSArray<NSString *> *fields = [line componentsSeparatedByString:@"\t"];
            if (fields.count >= 2) found[fields[0]] = fields[1];
        }
        paths = found;
    });
    return paths;
}

static UIImage *SharedImage(NSString *name)
{
    NSString *relative = SharedImagePaths()[name];
    return relative ? [UIImage imageNamed:AstralTakeString(astral_ios_catalog_name(AstralTextOf(relative)))] : nil;
}

UIImage *AstralDiscordIcon(NSString *uri)
{
    NSString *name = [uri hasPrefix:@"res://"] ? [uri substringFromIndex:6] : uri;
    if (!name.length) return nil;
    UIImage *image = AstralImage(name) ?: [UIImage imageNamed:name];
    if (!image) image = SharedImage(name);
    return image;
}

NSString *AstralRegisterIconSVG(NSString *name, NSString *svg)
{
    AstralRegisteredIcon icon = astral_ios_register_icon_svg(AstralTextOf(name), AstralTextOf(svg));
    NSString *uri = AstralTakeString(icon.uri);
    if (icon.changed && [uri hasPrefix:@"res://"]) [gImages removeObjectForKey:[uri substringFromIndex:6]];
    return uri;
}

static NSString *WithoutGeneration(NSString *name)
{
    NSRange mark = [name rangeOfString:@"#"];
    return mark.location == NSNotFound ? name : [name substringToIndex:mark.location];
}

static UIImage *NamedInBundleTraits(id self, SEL selector, NSString *name, NSBundle *bundle, UITraitCollection *traits)
{
    name = WithoutGeneration(name);
    return AstralImage(name) ?: originalNamedInBundleTraits(self, selector, name, bundle, traits);
}

static UIImage *NamedInBundleConfiguration(id self, SEL selector, NSString *name, NSBundle *bundle, UIImageConfiguration *configuration)
{
    name = WithoutGeneration(name);
    return AstralImage(name) ?: originalNamedInBundleConfiguration(self, selector, name, bundle, configuration);
}

static void Replace(SEL selector, IMP replacement, IMP *original)
{
    Method method = class_getClassMethod(UIImage.class, selector);
    if (method) *original = method_setImplementation(method, replacement);
}

void AstralInstallImageAssets(void)
{
    if (gImages) return;
    gImages = [NSCache new];
    Replace(@selector(imageNamed:inBundle:compatibleWithTraitCollection:), (IMP)NamedInBundleTraits, (IMP *)&originalNamedInBundleTraits);
    Replace(@selector(imageNamed:inBundle:withConfiguration:), (IMP)NamedInBundleConfiguration, (IMP *)&originalNamedInBundleConfiguration);
}
