#import <Foundation/Foundation.h>

#ifdef __cplusplus
extern "C" {
#endif

NSString *_Nonnull AstralPhoenixRoute(void);
NSString *_Nullable AstralStartPhoenixRoute(void);
void AstralStartPhoenixRouteWhenLoaded(void (^_Nonnull started)(void));
NSDictionary<NSString *, NSNumber *> *_Nonnull AstralPhoenixTimings(void);
void AstralPhoenixRecordMoment(NSString *_Nonnull key);
void AstralPhoenixPluginsReady(void);
void AstralOnPhoenixRouteChange(void (^_Nonnull changed)(void));
NSString *_Nullable AstralInstallPhoenixSettings(void);
void AstralPhoenixRefreshDecorations(void);
void AstralPhoenixDeliver(const uint8_t *_Nullable bytes, size_t length);
void AstralPhoenixLockWire(void);
void AstralPhoenixUnlockWire(void);
void astral_ios_start_wire_tracking(void);

#ifdef __cplusplus
}
#endif
