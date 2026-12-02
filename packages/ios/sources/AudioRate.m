#import "AudioRate.h"

#import <AVFoundation/AVFoundation.h>
#import <objc/runtime.h>

static float gRate = 1;
static NSHashTable<AVAudioPlayer *> *gPlayers;
static BOOL (*originalPrepare)(AVAudioPlayer *, SEL);
static BOOL (*originalPlay)(AVAudioPlayer *, SEL);

static BOOL Follows(AVAudioPlayer *player)
{
    NSString *path = player.url.URLByStandardizingPath.path;
    return path.length && ![path hasPrefix:NSBundle.mainBundle.bundlePath];
}

static void Apply(AVAudioPlayer *player)
{
    if (!Follows(player)) return;
    player.enableRate = YES;
    player.rate = gRate;
    @synchronized(gPlayers) {
        [gPlayers addObject:player];
    }
}

static BOOL Prepare(AVAudioPlayer *self, SEL selector)
{
    if (Follows(self)) self.enableRate = YES;
    return originalPrepare(self, selector);
}

static BOOL Play(AVAudioPlayer *self, SEL selector)
{
    Apply(self);
    return originalPlay(self, selector);
}

BOOL AstralSetAudioRate(float rate)
{
    gRate = rate;
    NSArray<AVAudioPlayer *> *players;
    @synchronized(gPlayers) {
        players = gPlayers.allObjects;
    }
    dispatch_async(dispatch_get_main_queue(), ^{
        for (AVAudioPlayer *player in players) player.rate = rate;
    });
    return YES;
}

void AstralInstallAudioRate(void)
{
    static dispatch_once_t once;
    dispatch_once(&once, ^{
        gPlayers = [NSHashTable weakObjectsHashTable];
        Method prepare = class_getInstanceMethod(AVAudioPlayer.class, @selector(prepareToPlay));
        originalPrepare = (BOOL (*)(AVAudioPlayer *, SEL))method_setImplementation(prepare, (IMP)Prepare);
        Method play = class_getInstanceMethod(AVAudioPlayer.class, @selector(play));
        originalPlay = (BOOL (*)(AVAudioPlayer *, SEL))method_setImplementation(play, (IMP)Play);
    });
}
