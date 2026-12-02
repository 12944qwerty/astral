#import <Foundation/Foundation.h>
#import <CoreGraphics/CoreGraphics.h>

#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

void AstralPickFile(NSArray<NSString *> *_Nonnull extensions,
                    void (^_Nonnull completion)(NSData *_Nullable data, NSString *_Nullable name));
BOOL AstralPickPluginFile(uint64_t request, NSArray<NSString *> *_Nonnull extensions,
                          void (^_Nonnull completion)(uint64_t request, NSString *_Nullable path, NSString *_Nullable name,
                                                      NSString *_Nullable error));
void AstralCancelPluginFile(uint64_t request);
void AstralShowAlert(NSString *_Nonnull title, NSString *_Nonnull message);
void AstralShowAlertWithPresentation(NSString *_Nonnull title, NSString *_Nonnull message, void (^_Nullable completion)(BOOL));
void AstralEditText(NSString *_Nonnull title, NSString *_Nonnull value, NSUInteger maximumLength,
                    void (^_Nonnull completion)(NSString *_Nullable value));

#ifdef __cplusplus
}
#endif
