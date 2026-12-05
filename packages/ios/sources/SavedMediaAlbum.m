#import "SavedMediaAlbum.h"

#import <Photos/Photos.h>

static const NSTimeInterval kRecentWindow = 15;
static const NSTimeInterval kFirstLook = 0.6;
static const NSTimeInterval kLookInterval = 0.5;
static const NSInteger kLooks = 12;

static PHAssetCollection *ExistingAlbum(NSString *title)
{
    PHFetchResult<PHAssetCollection *> *albums = [PHAssetCollection fetchAssetCollectionsWithType:PHAssetCollectionTypeAlbum
                                                                                          subtype:PHAssetCollectionSubtypeAlbumRegular
                                                                                          options:nil];
    for (PHAssetCollection *album in albums) {
        if ([album.localizedTitle isEqualToString:title]) return album;
    }
    return nil;
}

static PHAssetCollection *AlbumNamed(NSString *title)
{
    PHAssetCollection *existing = ExistingAlbum(title);
    if (existing) return existing;
    [PHPhotoLibrary.sharedPhotoLibrary
        performChangesAndWait:^{
            [PHAssetCollectionChangeRequest creationRequestForAssetCollectionWithTitle:title];
        }
                        error:nil];
    return ExistingAlbum(title);
}

static PHAsset *NewestAsset(NSDate *since)
{
    PHFetchOptions *options = [PHFetchOptions new];
    options.sortDescriptors = @[ [NSSortDescriptor sortDescriptorWithKey:@"creationDate" ascending:NO] ];
    options.fetchLimit = 1;
    PHAsset *asset = [PHAsset fetchAssetsWithOptions:options].firstObject;
    NSDate *earliest = [since dateByAddingTimeInterval:-kRecentWindow];
    return asset && [asset.creationDate compare:earliest] != NSOrderedAscending ? asset : nil;
}

static BOOL AlbumHolds(PHAssetCollection *album, PHAsset *asset)
{
    PHFetchOptions *options = [PHFetchOptions new];
    options.predicate = [NSPredicate predicateWithFormat:@"localIdentifier == %@", asset.localIdentifier];
    return [PHAsset fetchAssetsInAssetCollection:album options:options].count > 0;
}

static BOOL FileAsset(PHAsset *asset, NSString *title)
{
    PHAssetCollection *album = AlbumNamed(title);
    if (!album) return NO;
    if (AlbumHolds(album, asset)) return YES;
    return [PHPhotoLibrary.sharedPhotoLibrary
        performChangesAndWait:^{
            [[PHAssetCollectionChangeRequest changeRequestForAssetCollection:album] addAssets:@[ asset ]];
        }
                        error:nil];
}

static void Look(NSString *title, NSDate *since, NSInteger remaining)
{
    PHAsset *asset = NewestAsset(since);
    if (asset && FileAsset(asset, title)) return;
    if (remaining <= 1) {
        NSLog(@"astral Failed to file saved media into album %@: found no newly saved item", title);
        return;
    }
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW, (int64_t)(kLookInterval * NSEC_PER_SEC)),
                   dispatch_get_global_queue(QOS_CLASS_UTILITY, 0), ^{
                       Look(title, since, remaining - 1);
                   });
}

static BOOL CanRead(PHAuthorizationStatus status)
{
    return status == PHAuthorizationStatusAuthorized || status == PHAuthorizationStatusLimited;
}

void AstralFileSavedMedia(NSString *album, NSDate *since)
{
    [PHPhotoLibrary
        requestAuthorizationForAccessLevel:PHAccessLevelReadWrite
                                   handler:^(PHAuthorizationStatus status) {
                                       if (!CanRead(status)) {
                                           NSLog(@"astral Failed to file saved media into album %@: Photos access was not granted", album);
                                           return;
                                       }
                                       dispatch_after(dispatch_time(DISPATCH_TIME_NOW, (int64_t)(kFirstLook * NSEC_PER_SEC)),
                                                      dispatch_get_global_queue(QOS_CLASS_UTILITY, 0), ^{
                                                          Look(album, since, kLooks);
                                                      });
                                   }];
}
