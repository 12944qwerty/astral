#import "AppExtensions.h"

#import "FilePicker.h"

static NSArray<NSString *> *ExpectedExtensions(void)
{
    NSString *manifest = [NSBundle.mainBundle pathForResource:@"AstralExtensions" ofType:@"json"];
    if (manifest) {
        NSData *data = [NSData dataWithContentsOfFile:manifest];
        id parsed = data ? [NSJSONSerialization JSONObjectWithData:data options:0 error:nil] : nil;
        NSArray *extensions = [parsed isKindOfClass:NSDictionary.class] ? parsed[@"extensions"] : nil;
        if (![extensions isKindOfClass:NSArray.class]) return @[ @"AstralExtensions.json" ];
        NSMutableArray<NSString *> *validated = [NSMutableArray array];
        for (id item in extensions) {
            if (![item isKindOfClass:NSString.class]) return @[ @"AstralExtensions.json" ];
            NSString *name = item;
            if (![name hasSuffix:@".appex"] || [name containsString:@"/"] || [validated containsObject:name]) {
                return @[ @"AstralExtensions.json" ];
            }
            [validated addObject:name];
        }
        return validated;
    }

    NSArray *urlTypes = NSBundle.mainBundle.infoDictionary[@"CFBundleURLTypes"];
    for (NSDictionary *type in urlTypes) {
        if ([type[@"CFBundleURLSchemes"] containsObject:@"astral"]) return @[ @"OpenInAstral.appex", @"Share.appex" ];
    }
    return @[];
}

NSArray<NSString *> *AstralMissingAppExtensions(void)
{
    NSArray<NSString *> *expected = ExpectedExtensions();
    if (expected.count == 0) return @[];

    NSString *plugins = NSBundle.mainBundle.builtInPlugInsPath;
    NSMutableArray<NSString *> *missing = [NSMutableArray array];
    for (NSString *extension in expected) {
        NSString *path = [plugins stringByAppendingPathComponent:extension];
        if (!plugins || ![NSFileManager.defaultManager fileExistsAtPath:path]) [missing addObject:extension];
    }
    return missing;
}

static NSDictionary<NSString *, id> *InstallIdentity(NSBundle *bundle)
{
    NSString *executable = bundle.executablePath ?: bundle.bundlePath;
    NSDictionary *file = [NSFileManager.defaultManager attributesOfItemAtPath:executable error:nil];
    return @{
        @"path" : bundle.bundlePath,
        @"build" : bundle.infoDictionary[@"CFBundleVersion"] ?: @"",
        @"inode" : file[NSFileSystemFileNumber] ?: @0,
        @"created" : file[NSFileCreationDate] ?: [NSDate dateWithTimeIntervalSince1970:0],
    };
}

static NSString *MissingExtensionsMessage(NSArray<NSString *> *missing)
{
    if ([missing containsObject:@"AstralExtensions.json"]) {
        return @"This installation has an unreadable app extension list. Reinstall the IPA with extensions enabled.";
    }
    NSMutableArray<NSString *> *names = [NSMutableArray arrayWithCapacity:missing.count];
    for (NSString *extension in missing) [names addObject:extension.stringByDeletingPathExtension];
    return [NSString stringWithFormat:@"This installation is missing the following app extensions.\n\n%@\n\nTo restore them, reinstall the "
                                      @"IPA with extensions enabled.",
                                      [names componentsJoinedByString:@"\n"]];
}

void AstralReportMissingAppExtensions(void)
{
    NSArray<NSString *> *missing = AstralMissingAppExtensions();
    if (missing.count == 0) return;
    NSBundle *bundle = NSBundle.mainBundle;
    NSString *key = [NSString stringWithFormat:@"app.astral.missing-extensions.%@", bundle.bundleIdentifier ?: @"unknown"];
    NSDictionary *install = InstallIdentity(bundle);
    dispatch_async(dispatch_get_main_queue(), ^{
        static BOOL presenting;
        NSUserDefaults *defaults = NSUserDefaults.standardUserDefaults;
        if (presenting || [[defaults dictionaryForKey:key] isEqualToDictionary:install]) return;
        presenting = YES;
        AstralShowAlertWithPresentation(@"Your installer removed some features", MissingExtensionsMessage(missing), ^(BOOL shown) {
            if (shown) [defaults setObject:install forKey:key];
            presenting = NO;
        });
    });
}
