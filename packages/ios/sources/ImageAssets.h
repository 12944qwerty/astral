#import <UIKit/UIKit.h>

#ifdef __cplusplus
extern "C" {
#endif

void AstralInstallImageAssets(void);
NSString *_Nonnull AstralRegisterIconSVG(NSString *_Nonnull name, NSString *_Nonnull svg);
UIImage *_Nullable AstralDiscordIcon(NSString *_Nonnull uri);

#ifdef __cplusplus
}
#endif
