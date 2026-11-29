#import <Foundation/Foundation.h>

@class UIView;

#ifdef __cplusplus
extern "C" {
#endif

void AstralInstallMessageMenu(void);
void AstralTrackOverflowAction(UIView *view);
void AstralDismissMessageMenu(dispatch_block_t completion);

#ifdef __cplusplus
}
#endif
