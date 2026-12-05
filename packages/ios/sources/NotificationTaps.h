#import <Foundation/Foundation.h>

#ifdef __cplusplus
extern "C" {
#endif

#define AstralNotificationLinkKey @"astral_link"
#define AstralNotificationReplyKey @"astral_reply"

void AstralRouteNotificationTaps(void);
void AstralWithReplyCategory(NSDictionary *_Nonnull reply, void (^_Nonnull ready)(NSString *_Nonnull category));

#ifdef __cplusplus
}
#endif
