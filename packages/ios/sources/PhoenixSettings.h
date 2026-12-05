#import <Foundation/Foundation.h>

#ifdef __cplusplus
extern "C" {
#endif

void AstralPhoenixRefreshDecorations(void);
void AstralPhoenixDeliver(const uint8_t *_Nullable bytes, size_t length);
void AstralPhoenixLockWire(void);
void AstralPhoenixUnlockWire(void);

#ifdef __cplusplus
}
#endif
