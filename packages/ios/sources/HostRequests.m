#import "AudioRate.h"
#import "HostRequests.h"
#import "PictureInPicture.h"

#import "AstralRequestKinds.h"

#import <AVFoundation/AVFoundation.h>
#import <Security/Security.h>
#import <UIKit/UIKit.h>
#import <UserNotifications/UserNotifications.h>
#import <objc/message.h>
#import <objc/runtime.h>

#import "AstralCore.h"
#import "SyncFolder.h"
#import "BrowserAuth.h"
#import "ConfirmSheet.h"
#import "EmojiComposer.h"
#import "EnvironmentReport.h"
#import "AstralDynamicCutout.h"
#import "FilePicker.h"
#import "FpsOverlay.h"
#import "MediaEditor.h"
#import "LuaComposer.h"
#import "NetworkFilter.h"
#import "NotificationTaps.h"
#import "PhoenixImage.h"
#import "PhoenixSettings.h"
#import "PickOffer.h"
#import "PickedMedia.h"
#import "PluginSheet.h"
#import "SavedMediaAlbum.h"
#import "Tooltips.h"

static const double kPermille = 1000;
static const uint32_t kSilenceSampleRate = 8000;

static UIView *IdentifiedView(UIView *view, NSString *identifier, BOOL prefix)
{
    if (view.hidden || view.alpha < 0.01) return nil;
    NSString *own = view.accessibilityIdentifier;
    if (own && (prefix ? [own hasPrefix:identifier] : [own isEqualToString:identifier])) return view;
    for (UIView *child in view.subviews.reverseObjectEnumerator) {
        UIView *found = IdentifiedView(child, identifier, prefix);
        if (found) return found;
    }
    return nil;
}

static BOOL FireTapRecognizer(UIView *view, BOOL ancestors)
{
    for (UIView *current = view; current; current = ancestors ? current.superview : nil) {
        for (UIGestureRecognizer *recognizer in current.gestureRecognizers) {
            if (![recognizer isKindOfClass:UITapGestureRecognizer.class] || !recognizer.enabled) continue;
            Ivar targetsIvar = class_getInstanceVariable(UIGestureRecognizer.class, "_targets");
            NSArray *targets = targetsIvar ? object_getIvar(recognizer, targetsIvar) : nil;
            BOOL fired = NO;
            for (id entry in targets) {
                Ivar targetIvar = class_getInstanceVariable([entry class], "_target");
                Ivar actionIvar = class_getInstanceVariable([entry class], "_action");
                if (!targetIvar || !actionIvar) continue;
                id target = object_getIvar(entry, targetIvar);
                SEL action = ((SEL (*)(id, Ivar))object_getIvar)(entry, actionIvar);
                if (!target || !action || ![target respondsToSelector:action]) continue;
                SEL setState = NSSelectorFromString(@"setState:");
                BOOL settable = [recognizer respondsToSelector:setState];
                @try {
                    if (settable) ((void (*)(id, SEL, NSInteger))objc_msgSend)(recognizer, setState, UIGestureRecognizerStateEnded);
                    ((void (*)(id, SEL, id))objc_msgSend)(target, action, recognizer);
                    fired = YES;
                } @catch (NSException *exception) {
                    AstralDevAppendLog(
                        [NSString stringWithFormat:@"press: %@ refused the tap: %@", NSStringFromClass([target class]), exception.reason]);
                }
                if (settable) ((void (*)(id, SEL, NSInteger))objc_msgSend)(recognizer, setState, UIGestureRecognizerStatePossible);
            }
            if (fired) return YES;
        }
    }
    return NO;
}

static BOOL Pressable(UIView *view)
{
    if ([view isKindOfClass:UIControl.class]) return YES;
    if (view.isAccessibilityElement && (view.accessibilityTraits & UIAccessibilityTraitButton)) return YES;
    for (UIGestureRecognizer *recognizer in view.gestureRecognizers) {
        if ([recognizer isKindOfClass:UITapGestureRecognizer.class] && recognizer.enabled) return YES;
    }
    return NO;
}

static void CollectPressable(UIView *view, UIView *anchor, NSMutableArray<UIView *> *out)
{
    if (view.hidden || view.alpha < 0.01) return;
    if (view == anchor || Pressable(view)) [out addObject:view];
    for (UIView *child in view.subviews) CollectPressable(child, anchor, out);
}

static UIView *PressableAfter(UIWindow *window, UIView *anchor, NSInteger after)
{
    NSMutableArray<UIView *> *pressable = [NSMutableArray array];
    CollectPressable(window, anchor, pressable);
    NSUInteger index = [pressable indexOfObjectIdenticalTo:anchor];
    if (index == NSNotFound || index + after >= pressable.count) return nil;
    return pressable[index + after];
}

static BOOL PressIdentifiedView(NSString *identifier, BOOL prefix, NSInteger after)
{
    for (UIScene *scene in UIApplication.sharedApplication.connectedScenes) {
        if (![scene isKindOfClass:UIWindowScene.class]) continue;
        for (UIWindow *window in ((UIWindowScene *)scene).windows.reverseObjectEnumerator) {
            UIView *view = IdentifiedView(window, identifier, prefix);
            if (!view) continue;
            if (after > 0) view = PressableAfter(window, view, after);
            if (!view) return NO;
            if (FireTapRecognizer(view, NO) || [view accessibilityActivate] || FireTapRecognizer(view, YES)) return YES;
            if ([view isKindOfClass:UIControl.class]) {
                [(UIControl *)view sendActionsForControlEvents:UIControlEventTouchUpInside];
                return YES;
            }
            return NO;
        }
    }
    return NO;
}

static NSData *SilentAudio(void)
{
    const uint32_t samples = kSilenceSampleRate;
    NSMutableData *wave = [NSMutableData data];
    void (^append32)(uint32_t) = ^(uint32_t value) {
        [wave appendBytes:&value length:sizeof value];
    };
    void (^append16)(uint16_t) = ^(uint16_t value) {
        [wave appendBytes:&value length:sizeof value];
    };
    [wave appendBytes:"RIFF" length:4];
    append32(36 + samples * 2);
    [wave appendBytes:"WAVEfmt " length:8];
    append32(16);
    append16(1);
    append16(1);
    append32(kSilenceSampleRate);
    append32(kSilenceSampleRate * 2);
    append16(2);
    append16(16);
    [wave appendBytes:"data" length:4];
    append32(samples * 2);
    [wave increaseLengthBy:samples * 2];
    return wave;
}

static AVAudioPlayer *gKeepAlivePlayer;
static BOOL gKeepAliveWanted;

static BOOL PlaySilence(void)
{
    AVAudioSession *session = AVAudioSession.sharedInstance;
    if (session.category != AVAudioSessionCategoryPlayback || !(session.categoryOptions & AVAudioSessionCategoryOptionMixWithOthers))
        [session setCategory:AVAudioSessionCategoryPlayback withOptions:AVAudioSessionCategoryOptionMixWithOthers error:nil];
    [session setActive:YES error:nil];
    if (!gKeepAlivePlayer) {
        gKeepAlivePlayer = [[AVAudioPlayer alloc] initWithData:SilentAudio() error:nil];
        gKeepAlivePlayer.numberOfLoops = -1;
        gKeepAlivePlayer.volume = 0;
    }
    return gKeepAlivePlayer.playing || [gKeepAlivePlayer play];
}

static void WatchAudioSession(void)
{
    static dispatch_once_t once;
    dispatch_once(&once, ^{
        for (NSNotificationName name in @[
                 UIApplicationDidEnterBackgroundNotification, AVAudioSessionInterruptionNotification,
                 AVAudioSessionMediaServicesWereResetNotification
             ])
            [NSNotificationCenter.defaultCenter
                addObserverForName:name
                            object:nil
                             queue:NSOperationQueue.mainQueue
                        usingBlock:^(NSNotification *note) {
                            if ([note.name isEqualToString:AVAudioSessionMediaServicesWereResetNotification]) gKeepAlivePlayer = nil;
                            dispatch_after(dispatch_time(DISPATCH_TIME_NOW, NSEC_PER_SEC), dispatch_get_main_queue(), ^{
                                if (gKeepAliveWanted) PlaySilence();
                            });
                        }];
    });
}

static BOOL SetKeepAlive(BOOL on)
{
    gKeepAliveWanted = on;
    if (!on) {
        [gKeepAlivePlayer stop];
        gKeepAlivePlayer = nil;
        return YES;
    }
    WatchAudioSession();
    return PlaySilence();
}

static void PostNotification(UNNotificationRequest *request)
{
    [UNUserNotificationCenter.currentNotificationCenter
        addNotificationRequest:request
         withCompletionHandler:^(NSError *error) {
             if (error)
                 AstralDevAppendLog(
                     [NSString stringWithFormat:@"Failed to post notification %@: %@", request.identifier, error.localizedDescription]);
         }];
}

static void PostNotificationWhenAuthorized(UNNotificationRequest *request)
{
    UNUserNotificationCenter *center = UNUserNotificationCenter.currentNotificationCenter;
    [center getNotificationSettingsWithCompletionHandler:^(UNNotificationSettings *settings) {
        if (settings.authorizationStatus != UNAuthorizationStatusNotDetermined) {
            PostNotification(request);
            return;
        }
        UNAuthorizationOptions options = UNAuthorizationOptionAlert | UNAuthorizationOptionSound | UNAuthorizationOptionBadge;
        [center requestAuthorizationWithOptions:options
                              completionHandler:^(BOOL granted, NSError *error) {
                                  if (granted)
                                      PostNotification(request);
                                  else
                                      AstralDevAppendLog([NSString stringWithFormat:@"Failed to get notification permission for %@: %@",
                                                                                    request.identifier,
                                                                                    error.localizedDescription ?: @"denied"]);
                              }];
    }];
}

static NSString *AppLink(NSString *url)
{
    static NSString *const kChannels = @"https://discord.com/channels/";
    if (![url hasPrefix:kChannels]) return url;
    return [@"discord://-/channels/" stringByAppendingString:[url substringFromIndex:kChannels.length]];
}

static AVSpeechSynthesizer *Speech(void)
{
    static AVSpeechSynthesizer *synthesizer;
    static dispatch_once_t once;
    dispatch_once(&once, ^{
        synthesizer = [AVSpeechSynthesizer new];
    });
    return synthesizer;
}

static void KeepPlayer(AVAudioPlayer *player)
{
    static AVAudioPlayer *current;
    [current stop];
    current = player;
}

static id OnMain(id (^work)(void))
{
    if (NSThread.isMainThread) return work();
    __block id result = nil;
    dispatch_sync(dispatch_get_main_queue(), ^{
        result = work();
    });
    return result;
}

static id JSONOf(AstralText text)
{
    NSData *data = AstralDataOfText(text);
    return data.length ? [NSJSONSerialization JSONObjectWithData:data options:0 error:nil] : nil;
}

static NSDictionary *DictionaryOf(AstralText text)
{
    id value = JSONOf(text);
    return [value isKindOfClass:NSDictionary.class] ? value : nil;
}

static AstralReply Reply(AstralReplyKind kind, BOOL flag, NSData *data)
{
    AstralReply reply = {kind, (bool)flag, NULL, 0};
    if (!data) return reply;
    reply.bytes = (uint8_t *)malloc(data.length ? data.length : 1);
    if (!reply.bytes) return reply;
    memcpy(reply.bytes, data.bytes, data.length);
    reply.length = data.length;
    return reply;
}

static AstralReply Done(void)
{
    return Reply(AstralReplyKind_Done, NO, nil);
}

static AstralReply Flag(BOOL flag)
{
    return Reply(AstralReplyKind_Flag, flag, nil);
}

static AstralReply Text(NSString *text)
{
    return Reply(AstralReplyKind_Text, NO, [text dataUsingEncoding:NSUTF8StringEncoding]);
}

static AstralReply Unsupported(void)
{
    return Reply(AstralReplyKind_Unsupported, NO, nil);
}

static AstralReply Haptic(NSString *strength)
{
    NSDictionary<NSString *, NSNumber *> *styles = @{
        @"light" : @(UIImpactFeedbackStyleLight),
        @"medium" : @(UIImpactFeedbackStyleMedium),
        @"heavy" : @(UIImpactFeedbackStyleHeavy),
    };
    NSNumber *style = styles[strength];
    if (!style) return Flag(NO);
    dispatch_async(dispatch_get_main_queue(), ^{
        UIImpactFeedbackGenerator *generator = [[UIImpactFeedbackGenerator alloc] initWithStyle:(UIImpactFeedbackStyle)style.integerValue];
        [generator prepare];
        [generator impactOccurred];
    });
    return Flag(YES);
}

static AstralReply ReadClipboard(void)
{
    __block NSString *value = nil;
    if (NSThread.isMainThread) {
        value = UIPasteboard.generalPasteboard.string;
    } else {
        dispatch_semaphore_t read = dispatch_semaphore_create(0);
        dispatch_async(dispatch_get_main_queue(), ^{
            value = UIPasteboard.generalPasteboard.string;
            dispatch_semaphore_signal(read);
        });
        if (dispatch_semaphore_wait(read, dispatch_time(DISPATCH_TIME_NOW, NSEC_PER_SEC))) return Text(nil);
    }
    return Text(value);
}

static AstralReply OpenLink(NSString *url)
{
    NSURL *link = [NSURL URLWithString:AppLink(url)];
    if (!link) return Flag(NO);
    dispatch_async(dispatch_get_main_queue(), ^{
        [UIApplication.sharedApplication openURL:link options:@{} completionHandler:nil];
    });
    return Flag(YES);
}

static AstralReply Notify(const AstralRequest *request)
{
    NSDictionary *payload = DictionaryOf(request->second) ?: @{};
    UNMutableNotificationContent *content = [UNMutableNotificationContent new];
    content.title = AstralStringOfText(request->first);
    content.body = [payload[@"body"] isKindOfClass:NSString.class] ? payload[@"body"] : @"";
    content.sound = UNNotificationSound.defaultSound;
    NSString *link = [payload[@"link"] isKindOfClass:NSString.class] ? payload[@"link"] : @"";
    NSDictionary *reply = [payload[@"reply"] isKindOfClass:NSDictionary.class] ? payload[@"reply"] : nil;
    NSMutableDictionary *info = [NSMutableDictionary dictionary];
    if (link.length) info[AstralNotificationLinkKey] = AppLink(link);
    if (reply) info[AstralNotificationReplyKey] = reply;
    if (info.count) {
        content.userInfo = info;
        AstralRouteNotificationTaps();
    }
    double delay = request->number / kPermille;
    UNTimeIntervalNotificationTrigger *trigger =
        delay >= 1 ? [UNTimeIntervalNotificationTrigger triggerWithTimeInterval:delay repeats:NO] : nil;
    if (!reply) {
        PostNotificationWhenAuthorized([UNNotificationRequest requestWithIdentifier:NSUUID.UUID.UUIDString
                                                                            content:content
                                                                            trigger:trigger]);
        return Flag(YES);
    }
    AstralWithReplyCategory(reply, ^(NSString *category) {
        content.categoryIdentifier = category;
        PostNotificationWhenAuthorized([UNNotificationRequest requestWithIdentifier:NSUUID.UUID.UUIDString
                                                                            content:content
                                                                            trigger:trigger]);
    });
    return Flag(YES);
}

static AstralReply Speak(const AstralRequest *request)
{
    AVSpeechUtterance *utterance = [AVSpeechUtterance speechUtteranceWithString:AstralStringOfText(request->first)];
    double rate = request->number / kPermille;
    utterance.rate = AVSpeechUtteranceMinimumSpeechRate + (AVSpeechUtteranceMaximumSpeechRate - AVSpeechUtteranceMinimumSpeechRate) * rate;
    NSString *language = AstralStringOfText(request->second);
    if (language.length) utterance.voice = [AVSpeechSynthesisVoice voiceWithLanguage:language];
    dispatch_async(dispatch_get_main_queue(), ^{
        [Speech() speakUtterance:utterance];
    });
    return Flag(YES);
}

static AstralReply PlaySound(const AstralRequest *request)
{
    NSURL *file = [NSURL fileURLWithPath:AstralStringOfText(request->first)];
    float volume = request->number / kPermille;
    dispatch_async(dispatch_get_main_queue(), ^{
        NSError *error = nil;
        AVAudioPlayer *player = [[AVAudioPlayer alloc] initWithContentsOfURL:file error:&error];
        if (!player) {
            AstralDevAppendLog([NSString stringWithFormat:@"Failed to play %@: %@", file.lastPathComponent, error.localizedDescription]);
            return;
        }
        player.volume = volume;
        KeepPlayer(player);
        [player play];
    });
    return Flag(YES);
}

static AstralReply StopAudio(void)
{
    dispatch_async(dispatch_get_main_queue(), ^{
        [Speech() stopSpeakingAtBoundary:AVSpeechBoundaryImmediate];
        KeepPlayer(nil);
    });
    return Done();
}

static AstralReply WebAuth(const AstralRequest *request)
{
    BOOL opened =
        AstralOpenPluginWebAuth(request->identifier, AstralStringOfText(request->first), AstralStringOfText(request->second),
                                ^(uint64_t completed, NSString *url, NSString *cookies, NSString *error) {
                                    astral_ios_complete_web_auth(completed, AstralTextOf(url), AstralTextOf(cookies), AstralTextOf(error));
                                });
    return Flag(opened);
}

static NSString *TextField(NSDictionary *spec, NSString *key, NSString *fallback)
{
    id value = spec[key];
    return [value isKindOfClass:NSString.class] ? value : fallback;
}

static AstralReply Confirm(const AstralRequest *request)
{
    NSDictionary *spec = DictionaryOf(request->first) ?: @{};
    NSDictionary *options = @{
        @"title" : TextField(spec, @"title", @""),
        @"message" : TextField(spec, @"message", @""),
        @"image" : TextField(spec, @"image", @""),
        @"icon" : TextField(spec, @"icon", @""),
        @"subtitle" : TextField(spec, @"subtitle", @""),
        @"details" : [spec[@"details"] isKindOfClass:NSArray.class] ? spec[@"details"] : @[],
        @"confirm" : TextField(spec, @"confirm", @"OK"),
        @"cancel" : TextField(spec, @"cancel", @"Cancel"),
        @"destructive" : @([spec[@"destructive"] boolValue]),
    };
    uint64_t identifier = request->identifier;
    return Flag(AstralShowConfirm(options, ^(BOOL accepted) {
        dispatch_async(dispatch_get_global_queue(QOS_CLASS_USER_INITIATED, 0), ^{
            astral_ios_complete_confirm(identifier, accepted);
        });
    }));
}

static AstralReply OpenSheet(const AstralRequest *request)
{
    NSDictionary *spec = DictionaryOf(request->first);
    if (!spec) return Flag(NO);
    uint64_t sheet = request->identifier;
    return Flag(AstralOpenSheet(sheet, spec, ^(NSString *action, NSString *value, BOOL closed) {
        astral_ios_sheet_event(sheet, AstralTextOf(action), AstralTextOf(value), closed);
    }));
}

static AstralReply UpdateSheet(const AstralRequest *request)
{
    NSDictionary *spec = DictionaryOf(request->first);
    if (spec) AstralUpdateSheet(request->identifier, spec);
    return Done();
}

static AstralReply PickFile(const AstralRequest *request)
{
    NSMutableArray<NSString *> *types = [NSMutableArray array];
    for (NSString *extension in [AstralStringOfText(request->first) componentsSeparatedByString:@"\n"]) {
        if (extension.length) [types addObject:extension];
    }
    return Flag(AstralPickPluginFile(request->identifier, types, ^(uint64_t completed, NSString *path, NSString *name, NSString *error) {
        if (path)
            astral_ios_complete_file_pick_at(completed, AstralTextOf(name), AstralTextOf(path));
        else
            astral_ios_complete_file_pick(completed, AstralTextOf(nil), AstralTextOf(nil), AstralTextOf(error));
    }));
}

static AstralReply PressNode(const AstralRequest *request)
{
    NSString *identifier = AstralStringOfText(request->first);
    BOOL prefix = request->flag;
    NSInteger after = (NSInteger)request->number;
    NSNumber *pressed = OnMain(^id {
        return @(PressIdentifiedView(identifier, prefix, after));
    });
    return Flag(pressed.boolValue);
}

static AstralReply InsertComposerText(const AstralRequest *request)
{
    NSString *text = AstralStringOfText(request->first);
    BOOL replace = request->flag;
    dispatch_async(dispatch_get_main_queue(), ^{
        AstralInsertComposerText(text, replace);
    });
    return Flag(YES);
}

static AstralReply OpenReport(const AstralRequest *request)
{
    NSString *text = AstralStringOfText(request->first);
    NSURL *issue = [NSURL URLWithString:AstralStringOfText(request->second)];
    dispatch_async(dispatch_get_main_queue(), ^{
        UIPasteboard.generalPasteboard.string = text;
        if (issue) [UIApplication.sharedApplication openURL:issue options:@{} completionHandler:nil];
    });
    return Done();
}

static UIViewController *TopController(void)
{
    UIViewController *controller = AstralPhoenixWindow().rootViewController;
    while (controller.presentedViewController) controller = controller.presentedViewController;
    return controller;
}

static AstralReply ExportBackup(void)
{
    NSString *text = AstralTakeString(astral_ios_export_backup()) ?: @"";
    NSString *path = [NSTemporaryDirectory() stringByAppendingPathComponent:@"astral-backup.toml"];
    if (![text writeToFile:path atomically:YES encoding:NSUTF8StringEncoding error:nil]) return Flag(NO);
    dispatch_async(dispatch_get_main_queue(), ^{
        UIActivityViewController *sheet = [[UIActivityViewController alloc] initWithActivityItems:@[ [NSURL fileURLWithPath:path] ]
                                                                            applicationActivities:nil];
        UIViewController *top = TopController();
        sheet.popoverPresentationController.sourceView = top.view;
        [top presentViewController:sheet animated:YES completion:nil];
    });
    return Done();
}

static AstralReply ImportBackup(void)
{
    dispatch_async(dispatch_get_main_queue(), ^{
        AstralPickFile(@[ @"toml" ], ^(NSData *data, NSString *name) {
            NSString *failure = data ? AstralTakeString(astral_ios_apply_backup(AstralTextOfData(data))) : @"could not read the file";
            AstralShowAlert(failure ? @"Import failed" : @"Settings imported",
                            failure ?: @"Missing marketplace addons are being installed.");
        });
    });
    return Done();
}

static AstralReply EditText(const AstralRequest *request)
{
    uint64_t identifier = request->identifier;
    NSString *title = AstralStringOfText(request->first);
    NSString *value = AstralStringOfText(request->second);
    NSUInteger maximum = request->number > 0 ? (NSUInteger)request->number : 0;
    dispatch_async(dispatch_get_main_queue(), ^{
        AstralEditText(title, value, maximum, ^(NSString *edited) {
            astral_ios_complete_text_edit(identifier, AstralTextOf(edited));
        });
    });
    return Flag(YES);
}

static BOOL gPushRegistered;

static BOOL PushRegistered(void)
{
    if (NSThread.isMainThread) {
        gPushRegistered = UIApplication.sharedApplication.isRegisteredForRemoteNotifications;
    } else {
        dispatch_async(dispatch_get_main_queue(), ^{
            gPushRegistered = UIApplication.sharedApplication.isRegisteredForRemoteNotifications;
        });
    }
    return gPushRegistered;
}

static AstralReply EnvironmentFacts(void)
{
    NSMutableDictionary *facts = AstralEnvironmentFacts();
    facts[@"push"] = @{@"registered" : @(PushRegistered())};
    facts[@"compatibility"] = AstralPhoenixCompatibility() ?: @"";
    facts[@"phoenix"] = AstralPhoenixUUID() ?: @"";
    NSData *json = [NSJSONSerialization dataWithJSONObject:facts options:0 error:nil];
    return Text(json ? [[NSString alloc] initWithData:json encoding:NSUTF8StringEncoding] : nil);
}

static AstralReply DismissSheets(void)
{
    dispatch_async(dispatch_get_main_queue(), ^{
        for (UIScene *scene in UIApplication.sharedApplication.connectedScenes) {
            if (![scene isKindOfClass:UIWindowScene.class]) continue;
            for (UIWindow *window in ((UIWindowScene *)scene).windows) {
                if (window.isKeyWindow && window.rootViewController.presentedViewController)
                    [window.rootViewController dismissViewControllerAnimated:YES completion:nil];
            }
        }
    });
    return Flag(YES);
}

static AstralReply KeepAlive(BOOL on)
{
    NSNumber *kept = OnMain(^id {
        return @(SetKeepAlive(on));
    });
    return Flag(kept.boolValue);
}

static AstralReply HandleShowAlert(const AstralRequest *request)
{
    AstralShowAlert(AstralStringOfText(request->first), AstralStringOfText(request->second));
    return Done();
}

static AstralReply HandleShowTooltip(const AstralRequest *request)
{
    AstralShowTooltip(AstralStringOfText(request->first));
    return Done();
}

static AstralReply HandleTriggerHaptic(const AstralRequest *request)
{
    return Haptic(AstralStringOfText(request->first));
}

static AstralReply HandleAnnounce(const AstralRequest *request)
{
    NSString *text = AstralStringOfText(request->first);
    dispatch_async(dispatch_get_main_queue(), ^{
        UIAccessibilityPostNotification(UIAccessibilityAnnouncementNotification, text);
    });
    return Flag(YES);
}

static NSString *const kPluginSecretsService = @"app.astral.plugin-secrets";

static NSMutableDictionary *SecretQuery(NSString *name)
{
    return [@{
        (__bridge id)kSecClass : (__bridge id)kSecClassGenericPassword,
        (__bridge id)kSecAttrService : kPluginSecretsService,
        (__bridge id)kSecAttrAccount : name,
    } mutableCopy];
}

static AstralReply HandleReadSecret(const AstralRequest *request)
{
    NSMutableDictionary *query = SecretQuery(AstralStringOfText(request->first));
    query[(__bridge id)kSecReturnData] = @YES;
    query[(__bridge id)kSecMatchLimit] = (__bridge id)kSecMatchLimitOne;
    CFTypeRef found = NULL;
    if (SecItemCopyMatching((__bridge CFDictionaryRef)query, &found) != errSecSuccess || !found) return Text(nil);
    NSData *data = (__bridge_transfer NSData *)found;
    return Text([[NSString alloc] initWithData:data encoding:NSUTF8StringEncoding]);
}

static AstralReply HandleWriteSecret(const AstralRequest *request)
{
    NSMutableDictionary *query = SecretQuery(AstralStringOfText(request->first));
    NSString *value = AstralStringOfText(request->second);
    SecItemDelete((__bridge CFDictionaryRef)query);
    if (value.length == 0) return Flag(YES);
    query[(__bridge id)kSecValueData] = [value dataUsingEncoding:NSUTF8StringEncoding];
    query[(__bridge id)kSecAttrAccessible] = (__bridge id)kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly;
    return Flag(SecItemAdd((__bridge CFDictionaryRef)query, NULL) == errSecSuccess);
}

static AstralReply HandleWriteClipboard(const AstralRequest *request)
{
    NSString *text = AstralStringOfText(request->first);
    dispatch_async(dispatch_get_main_queue(), ^{
        UIPasteboard.generalPasteboard.string = text;
    });
    return Flag(YES);
}

static AstralReply HandleReadClipboard(__unused const AstralRequest *request)
{
    return ReadClipboard();
}

static AstralReply HandleOpenUrl(const AstralRequest *request)
{
    return OpenLink(AstralStringOfText(request->first));
}

static AstralReply HandleNotify(const AstralRequest *request)
{
    return Notify(request);
}

static AstralReply HandleSpeak(const AstralRequest *request)
{
    return Speak(request);
}

static AstralReply HandlePlaySound(const AstralRequest *request)
{
    return PlaySound(request);
}

static AstralReply HandleStopAudio(__unused const AstralRequest *request)
{
    return StopAudio();
}

static AstralReply HandleWebAuth(const AstralRequest *request)
{
    return WebAuth(request);
}

static AstralReply HandleCancelWebAuth(const AstralRequest *request)
{
    AstralCancelPluginWebAuth(request->identifier);
    return Done();
}

static AstralReply HandleConfirm(const AstralRequest *request)
{
    return Confirm(request);
}

static AstralReply HandleOpenSheet(const AstralRequest *request)
{
    return OpenSheet(request);
}

static AstralReply HandleUpdateSheet(const AstralRequest *request)
{
    return UpdateSheet(request);
}

static AstralReply HandleCloseSheet(const AstralRequest *request)
{
    AstralCloseSheet(request->identifier);
    return Done();
}

static AstralReply HandlePickFile(const AstralRequest *request)
{
    return PickFile(request);
}

static AstralReply HandleCancelFilePick(const AstralRequest *request)
{
    AstralCancelPluginFile(request->identifier);
    return Done();
}

static AstralReply HandleFetchPickedMedia(const AstralRequest *request)
{
    AstralFetchPickedMedia((NSUInteger)request->identifier);
    return Done();
}

static AstralReply HandlePressNode(const AstralRequest *request)
{
    return PressNode(request);
}

static AstralReply HandleInsertComposerText(const AstralRequest *request)
{
    return InsertComposerText(request);
}

static AstralReply HandleDispatchGateway(const AstralRequest *request)
{
    return Flag(AstralDispatchLocalGatewayEvent(AstralStringOfText(request->first)));
}

static AstralReply HandleSendGateway(const AstralRequest *request)
{
    return Flag(AstralSendGatewayFrame(AstralStringOfText(request->first)));
}

static AstralReply HandleRefreshEmoji(__unused const AstralRequest *request)
{
    dispatch_async(dispatch_get_main_queue(), ^{
        AstralRepaintEmojiComposers();
    });
    AstralPhoenixRefreshDecorations();
    return Done();
}

static AstralReply HandleOpenReport(const AstralRequest *request)
{
    return OpenReport(request);
}

static AstralReply HandleExportBackup(__unused const AstralRequest *request)
{
    return ExportBackup();
}

static AstralReply HandleImportBackup(__unused const AstralRequest *request)
{
    return ImportBackup();
}

static AstralReply HandleRestartGatewaySession(__unused const AstralRequest *request)
{
    AstralRestartGatewaySession();
    return Done();
}

static AstralReply HandleEditText(const AstralRequest *request)
{
    return EditText(request);
}

static AstralReply HandleEnvironmentFacts(__unused const AstralRequest *request)
{
    return EnvironmentFacts();
}

static AstralReply HandleDiscordRequest(const AstralRequest *request)
{
    AstralSendDiscordRequest(request->identifier, AstralStringOfText(request->first), AstralStringOfText(request->second),
                             AstralStringOfText(request->third));
    return Done();
}

static AstralReply HandleKeepAlive(const AstralRequest *request)
{
    return KeepAlive(request->flag);
}

static AstralReply HandleOfferPick(const AstralRequest *request)
{
    return Flag(AstralOfferPick(AstralDataOfText(request->second), AstralStringOfText(request->first)));
}

static NSDate *DateOf(id value)
{
    return [value isKindOfClass:NSNumber.class] ? [NSDate dateWithTimeIntervalSince1970:[value doubleValue] / 1000.0] : nil;
}

static AstralReply HandleEditMedia(const AstralRequest *request)
{
    NSURL *url = [NSURL URLWithString:AstralStringOfText(request->first) ?: @""];
    if (![url.scheme isEqualToString:@"https"]) return Flag(NO);
    uint64_t identifier = request->identifier;
    AstralEditMedia(url, ^(BOOL saved) {
        dispatch_async(dispatch_get_global_queue(QOS_CLASS_USER_INITIATED, 0), ^{
            astral_ios_complete_media_edit(identifier, saved);
        });
    });
    return Flag(YES);
}

static AstralReply HandlePickDate(const AstralRequest *request)
{
    NSDictionary *spec = DictionaryOf(request->first) ?: @{};
    uint64_t identifier = request->identifier;
    void (^finish)(NSDate *) = ^(NSDate *date) {
        dispatch_async(dispatch_get_global_queue(QOS_CLASS_USER_INITIATED, 0), ^{
            astral_ios_complete_date(identifier, date ? (int64_t)llround(date.timeIntervalSince1970 * 1000.0) : 0, date != nil);
        });
    };
    dispatch_async(dispatch_get_main_queue(), ^{
        UIViewController *top = TopController();
        if (!top) {
            finish(nil);
            return;
        }
        NSString *mode = TextField(spec, @"mode", @"date");
        UIDatePicker *picker = [UIDatePicker new];
        picker.preferredDatePickerStyle = UIDatePickerStyleWheels;
        picker.datePickerMode = [mode isEqualToString:@"time"]       ? UIDatePickerModeTime
                                : [mode isEqualToString:@"datetime"] ? UIDatePickerModeDateAndTime
                                                                     : UIDatePickerModeDate;
        picker.date = DateOf(spec[@"initial"]) ?: NSDate.date;
        picker.minimumDate = DateOf(spec[@"minimum"]);
        picker.maximumDate = DateOf(spec[@"maximum"]);
        UIViewController *content = [UIViewController new];
        content.view = picker;
        content.preferredContentSize = CGSizeMake(0, 216);
        NSString *title = TextField(spec, @"title", @"");
        UIAlertController *alert = [UIAlertController alertControllerWithTitle:title.length ? title : nil
                                                                       message:nil
                                                                preferredStyle:UIAlertControllerStyleActionSheet];
        [alert setValue:content forKey:@"contentViewController"];
        [alert addAction:[UIAlertAction actionWithTitle:@"Done"
                                                  style:UIAlertActionStyleDefault
                                                handler:^(__unused UIAlertAction *action) {
                                                    finish(picker.date);
                                                }]];
        [alert addAction:[UIAlertAction actionWithTitle:@"Cancel"
                                                  style:UIAlertActionStyleCancel
                                                handler:^(__unused UIAlertAction *action) {
                                                    finish(nil);
                                                }]];
        alert.popoverPresentationController.sourceView = top.view;
        [top presentViewController:alert animated:YES completion:nil];
    });
    return Flag(YES);
}

static AstralReply HandleKeepAwake(const AstralRequest *request)
{
    BOOL on = request->flag;
    dispatch_async(dispatch_get_main_queue(), ^{
        UIApplication.sharedApplication.idleTimerDisabled = on;
    });
    return Flag(YES);
}

static AstralReply HandleFpsOverlay(const AstralRequest *request)
{
    AstralShowFpsOverlay(request->flag);
    return Flag(YES);
}

static AstralReply HandleSetCutout(const AstralRequest *request)
{
    AstralSetDynamicCutoutEnabled(request->flag);
    return Flag(YES);
}

static AstralReply HandleShareText(const AstralRequest *request)
{
    NSString *text = AstralStringOfText(request->first);
    if (!text.length) return Flag(NO);
    NSURL *file = [text hasPrefix:@"file://"] ? [NSURL fileURLWithPath:[text substringFromIndex:7]] : nil;
    if (file && ![NSFileManager.defaultManager fileExistsAtPath:file.path]) return Flag(NO);
    id item = file ?: text;
    dispatch_async(dispatch_get_main_queue(), ^{
        UIActivityViewController *sheet = [[UIActivityViewController alloc] initWithActivityItems:@[ item ] applicationActivities:nil];
        UIViewController *top = TopController();
        sheet.popoverPresentationController.sourceView = top.view;
        [top presentViewController:sheet animated:YES completion:nil];
    });
    return Flag(YES);
}

static AstralReply HandleFileSavedMedia(const AstralRequest *request)
{
    NSString *album = AstralStringOfText(request->first);
    if (!album.length) return Flag(NO);
    AstralFileSavedMedia(album, [NSDate dateWithTimeIntervalSince1970:(double)request->number / kPermille]);
    return Flag(YES);
}

static UIFontWeight FontWeightOf(uint64_t weight)
{
    if (weight >= 800) return UIFontWeightHeavy;
    if (weight >= 700) return UIFontWeightBold;
    if (weight >= 600) return UIFontWeightSemibold;
    if (weight >= 500) return UIFontWeightMedium;
    if (weight <= 300) return UIFontWeightLight;
    return UIFontWeightRegular;
}

static AstralReply HandleMeasureText(const AstralRequest *request)
{
    NSString *text = AstralStringOfText(request->first) ?: @"";
    uint64_t packed = (uint64_t)request->number;
    CGFloat size = (CGFloat)(packed >> 32) / 1000.0;
    UIFont *font = [UIFont systemFontOfSize:size weight:FontWeightOf(packed & 0xffffffffu)];
    CGFloat width = ceil([text sizeWithAttributes:@{NSFontAttributeName : font}].width);
    return Text([NSString stringWithFormat:@"%.2f", width]);
}

static AstralReply HandleSetAudioRate(const AstralRequest *request)
{
    return Flag(AstralSetAudioRate((float)request->number / 1000.0f));
}

static AstralReply HandlePictureInPicture(const AstralRequest *request)
{
    uint64_t packed = (uint64_t)request->number;
    return Flag(AstralStartPictureInPicture((CGFloat)(packed >> 32), (CGFloat)(packed & 0xffffffffu)));
}

static AstralReply HandleDismissSheets(__unused const AstralRequest *request)
{
    return DismissSheets();
}

static AstralReply HandleRefreshDecorations(__unused const AstralRequest *request)
{
    AstralPhoenixRefreshDecorations();
    dispatch_async(dispatch_get_main_queue(), ^{
        AstralRepaintLuaComposers();
    });
    return Done();
}

static AstralReply HandleRefreshSettings(__unused const AstralRequest *request)
{
    return Done();
}

static NSString *const kAstralIconPrefix = @"Astral";

static NSArray<NSString *> *AstralAppIcons(void)
{
    NSDictionary *icons = [NSBundle.mainBundle objectForInfoDictionaryKey:@"CFBundleIcons"];
    NSDictionary *alternates = [icons isKindOfClass:NSDictionary.class] ? icons[@"CFBundleAlternateIcons"] : nil;
    if (![alternates isKindOfClass:NSDictionary.class]) return @[];
    NSPredicate *astral = [NSPredicate predicateWithFormat:@"SELF BEGINSWITH %@", kAstralIconPrefix];
    return [[alternates.allKeys filteredArrayUsingPredicate:astral] sortedArrayUsingSelector:@selector(compare:)];
}

static AstralReply HandleAppIcons(__unused const AstralRequest *request)
{
    __block NSString *current = nil;
    __block BOOL supported = NO;
    void (^read)(void) = ^{
        supported = UIApplication.sharedApplication.supportsAlternateIcons;
        current = UIApplication.sharedApplication.alternateIconName;
    };
    if (NSThread.isMainThread) {
        read();
    } else {
        dispatch_semaphore_t done = dispatch_semaphore_create(0);
        dispatch_async(dispatch_get_main_queue(), ^{
            read();
            dispatch_semaphore_signal(done);
        });
        if (dispatch_semaphore_wait(done, dispatch_time(DISPATCH_TIME_NOW, NSEC_PER_SEC))) return Text(nil);
    }
    NSDictionary *state = @{@"supported" : @(supported), @"current" : current ?: @"", @"icons" : AstralAppIcons()};
    NSData *json = [NSJSONSerialization dataWithJSONObject:state options:0 error:nil];
    return Text(json ? [[NSString alloc] initWithData:json encoding:NSUTF8StringEncoding] : nil);
}

static AstralReply HandleSetAppIcon(const AstralRequest *request)
{
    NSString *name = AstralStringOfText(request->first);
    if (name.length && ![AstralAppIcons() containsObject:name]) return Flag(NO);
    dispatch_async(dispatch_get_main_queue(), ^{
        [UIApplication.sharedApplication setAlternateIconName:name.length ? name : nil
                                            completionHandler:^(__unused NSError *error) {
                                                dispatch_async(dispatch_get_global_queue(QOS_CLASS_USER_INITIATED, 0), ^{
                                                    astral_ios_refresh_settings();
                                                });
                                            }];
    });
    return Flag(YES);
}

static AstralReply HandleSyncFolderName(__unused const AstralRequest *request)
{
    return Text(AstralSyncFolderName());
}

static AstralReply HandleSyncChooseFolder(__unused const AstralRequest *request)
{
    AstralChooseSyncFolder();
    return Done();
}

static AstralReply HandleSyncForgetFolder(__unused const AstralRequest *request)
{
    AstralForgetSyncFolder();
    return Done();
}

static AstralReply HandleSyncRead(__unused const AstralRequest *request)
{
    return Text(AstralReadSyncFile());
}

static AstralReply HandleSyncWrite(const AstralRequest *request)
{
    return Flag(AstralWriteSyncFile(AstralStringOfText(request->first)));
}

static AstralReply HandleInjectGateway(const AstralRequest *request)
{
    return Flag(AstralInjectGatewayMessage(AstralStringOfText(request->first)));
}

#define ASTRAL_REQUEST_HANDLER(kind) [AstralRequestKind_##kind] = Handle##kind,
static AstralReply (*const kHandlers[])(const AstralRequest *) = {ASTRAL_REQUEST_KINDS(ASTRAL_REQUEST_HANDLER)};
#undef ASTRAL_REQUEST_HANDLER

static AstralReply Answer(const AstralRequest *request)
{
    if ((size_t)request->kind >= sizeof(kHandlers) / sizeof(kHandlers[0])) return Unsupported();
    return kHandlers[request->kind](request);
}

static AstralReply HandleRequest(const AstralRequest *request)
{
    @autoreleasepool {
        return Answer(request);
    }
}

static void Log(AstralText line)
{
    NSString *text = AstralStringOfText(line);
    NSLog(@"astral %@", text);
    AstralDevAppendLog(text);
}

void AstralAttachBridge(void)
{
    dispatch_async(dispatch_get_main_queue(), ^{
        PushRegistered();
    });
    astral_ios_attach((AstralBridge){AstralPhoenixDeliver, HandleRequest, Log, AstralPhoenixLockWire, AstralPhoenixUnlockWire});
}
