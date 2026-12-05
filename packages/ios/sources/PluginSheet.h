#import <Foundation/Foundation.h>

#ifdef __cplusplus
extern "C" {
#endif

BOOL AstralOpenSheet(uint64_t sheet, NSDictionary *_Nonnull spec);
void AstralUpdateSheet(uint64_t sheet, NSDictionary *_Nonnull spec);
void AstralCloseSheet(uint64_t sheet);

#ifdef __cplusplus
}
#endif
