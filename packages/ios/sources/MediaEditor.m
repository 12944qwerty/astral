#import "MediaEditor.h"

#import <Photos/Photos.h>
#import <QuickLook/QuickLook.h>
#import <UIKit/UIKit.h>

#import "PhoenixImage.h"

@interface AstralMediaEditor : NSObject <QLPreviewControllerDataSource, QLPreviewControllerDelegate>
@property (nonatomic, strong) NSURL *file;
@property (nonatomic, copy) void (^completion)(BOOL saved);
@property (nonatomic) BOOL saving;
@end

static AstralMediaEditor *gEditor;

static void Finish(AstralMediaEditor *editor, BOOL saved)
{
    void (^completion)(BOOL) = editor.completion;
    editor.completion = nil;
    [NSFileManager.defaultManager removeItemAtURL:editor.file error:nil];
    if (gEditor == editor) gEditor = nil;
    if (completion) completion(saved);
}

static void SaveToPhotos(NSURL *edited, void (^done)(BOOL saved))
{
    [PHPhotoLibrary.sharedPhotoLibrary
        performChanges:^{
            [PHAssetChangeRequest creationRequestForAssetFromImageAtFileURL:edited];
        }
        completionHandler:^(BOOL success, __unused NSError *error) {
            done(success);
        }];
}

@implementation AstralMediaEditor

- (NSInteger)numberOfPreviewItemsInPreviewController:(__unused QLPreviewController *)controller
{
    return 1;
}

- (id<QLPreviewItem>)previewController:(__unused QLPreviewController *)controller previewItemAtIndex:(__unused NSInteger)index
{
    return self.file;
}

- (QLPreviewItemEditingMode)previewController:(__unused QLPreviewController *)controller
                    editingModeForPreviewItem:(__unused id<QLPreviewItem>)previewItem
{
    return QLPreviewItemEditingModeCreateCopy;
}

- (void)previewController:(__unused QLPreviewController *)controller
    didSaveEditedCopyOfPreviewItem:(__unused id<QLPreviewItem>)previewItem
                             atURL:(NSURL *)modifiedContentsURL
{
    self.saving = YES;
    SaveToPhotos(modifiedContentsURL, ^(BOOL saved) {
        [NSFileManager.defaultManager removeItemAtURL:modifiedContentsURL error:nil];
        Finish(self, saved);
    });
}

- (void)previewControllerDidDismiss:(__unused QLPreviewController *)controller
{
    if (!self.saving) Finish(self, NO);
}

@end

static UIViewController *Presenter(void)
{
    UIViewController *top = AstralPhoenixWindow().rootViewController;
    while (top.presentedViewController && !top.presentedViewController.isBeingDismissed) top = top.presentedViewController;
    return top;
}

static NSURL *LocalCopy(NSURL *downloaded, NSURLResponse *response)
{
    NSString *extension = response.URL.pathExtension.length ? response.URL.pathExtension : @"png";
    NSString *name = [NSString stringWithFormat:@"astral-edit-%@.%@", NSUUID.UUID.UUIDString, extension];
    NSURL *target = [NSURL fileURLWithPath:[NSTemporaryDirectory() stringByAppendingPathComponent:name]];
    return [NSFileManager.defaultManager moveItemAtURL:downloaded toURL:target error:nil] ? target : nil;
}

void AstralEditMedia(NSURL *url, void (^completion)(BOOL saved))
{
    NSURLSessionDownloadTask *task =
        [NSURLSession.sharedSession downloadTaskWithURL:url
                                      completionHandler:^(NSURL *downloaded, NSURLResponse *response, NSError *error) {
                                          NSURL *file = error || !downloaded ? nil : LocalCopy(downloaded, response);
                                          dispatch_async(dispatch_get_main_queue(), ^{
                                              UIViewController *presenter = Presenter();
                                              if (!file || !presenter || gEditor) {
                                                  if (file) [NSFileManager.defaultManager removeItemAtURL:file error:nil];
                                                  completion(NO);
                                                  return;
                                              }
                                              AstralMediaEditor *editor = [AstralMediaEditor new];
                                              editor.file = file;
                                              editor.completion = completion;
                                              gEditor = editor;
                                              QLPreviewController *preview = [QLPreviewController new];
                                              preview.dataSource = editor;
                                              preview.delegate = editor;
                                              [presenter presentViewController:preview animated:YES completion:nil];
                                          });
                                      }];
    [task resume];
}
