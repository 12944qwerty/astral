#import "FontPacks.h"

#import "AstralCore.h"
#import <CoreText/CoreText.h>
#import <UIKit/UIKit.h>
#import <objc/runtime.h>

static UIFont *(*originalFontWithNameSize)(id, SEL, NSString *, CGFloat);
static NSMutableSet<NSString *> *gRegistered;
static NSLock *gLock;

static void RegisterOnce(NSString *file)
{
    [gLock lock];
    BOOL fresh = ![gRegistered containsObject:file];
    if (fresh) [gRegistered addObject:file];
    [gLock unlock];
    if (fresh) CTFontManagerRegisterFontsForURL((__bridge CFURLRef)[NSURL fileURLWithPath:file], kCTFontManagerScopeProcess, NULL);
}

static NSString *ReplacementName(NSString *name)
{
    if (![name hasPrefix:@"ggsans-"]) return nil;
    NSArray<NSString *> *fields = [AstralTakeString(astral_ios_font_replacement(AstralTextOf(name))) componentsSeparatedByString:@"\t"];
    if (fields.count < 2 || !fields[0].length) return nil;
    if (fields[1].length) RegisterOnce(fields[1]);
    return fields[0];
}

static UIFont *FontWithNameSize(id self, SEL selector, NSString *name, CGFloat size)
{
    NSString *replacement = ReplacementName(name);
    UIFont *font = replacement ? originalFontWithNameSize(self, selector, replacement, size) : nil;
    return font ?: originalFontWithNameSize(self, selector, name, size);
}

void AstralInstallFontPacks(void)
{
    if (gLock) return;
    gLock = [NSLock new];
    gRegistered = [NSMutableSet set];
    Method method = class_getClassMethod(UIFont.class, @selector(fontWithName:size:));
    if (method)
        originalFontWithNameSize = (UIFont * (*)(id, SEL, NSString *, CGFloat)) method_setImplementation(method, (IMP)FontWithNameSize);
}
