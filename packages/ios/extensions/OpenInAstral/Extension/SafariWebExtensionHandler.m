#import <Foundation/Foundation.h>
#import <SafariServices/SafariServices.h>
#import <os/log.h>

@interface SafariWebExtensionHandler : NSObject <NSExtensionRequestHandling>
@end

@implementation SafariWebExtensionHandler

- (void)beginRequestWithExtensionContext:(NSExtensionContext *)context
{
    static NSSet<NSString *> *stages;
    static dispatch_once_t once;
    dispatch_once(&once, ^{
        stages = [NSSet setWithArray:@[
            @"handoff-captured", @"reader-loaded", @"reader-failed", @"token-unavailable", @"handoff-created", @"handoff-failed"
        ]];
    });
    NSExtensionItem *request = context.inputItems.firstObject;
    NSUUID *profile = nil;
    if (@available(iOS 17.0, *))
        profile = request.userInfo[SFExtensionProfileKey];
    else
        profile = request.userInfo[@"profile"];
    id message = request.userInfo[SFExtensionMessageKey];
    NSString *stage = [message isKindOfClass:NSDictionary.class] ? message[@"browserLoginStage"] : nil;
    BOOL accepted = [stage isKindOfClass:NSString.class] && [stages containsObject:stage];
    if (accepted)
        os_log(OS_LOG_DEFAULT, "Received browser login stage %{public}@ (profile: %{public}@)", stage, profile.UUIDString ?: @"none");
    NSExtensionItem *response = [NSExtensionItem new];
    response.userInfo = @{SFExtensionMessageKey : @{@"accepted" : @(accepted)}};
    [context completeRequestReturningItems:@[ response ] completionHandler:nil];
}

@end
