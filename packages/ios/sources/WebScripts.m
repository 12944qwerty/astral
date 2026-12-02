#import "WebScripts.h"

#import <WebKit/WebKit.h>
#import <objc/runtime.h>

#import "AstralCore.h"

typedef WKWebView *(*WebViewInit)(WKWebView *, SEL, CGRect, WKWebViewConfiguration *);

static WebViewInit gOriginalInit;

static void AddDocumentScript(WKWebViewConfiguration *configuration)
{
    NSString *source = AstralTakeString(astral_ios_web_script());
    if (!source.length || !configuration) return;
    WKUserScript *script = [[WKUserScript alloc] initWithSource:source
                                                  injectionTime:WKUserScriptInjectionTimeAtDocumentStart
                                               forMainFrameOnly:NO];
    if (!configuration.userContentController) configuration.userContentController = [WKUserContentController new];
    [configuration.userContentController addUserScript:script];
}

static WKWebView *InitWithScripts(WKWebView *self, SEL selector, CGRect frame, WKWebViewConfiguration *configuration)
{
    AddDocumentScript(configuration);
    return gOriginalInit(self, selector, frame, configuration);
}

void AstralInstallWebScripts(void)
{
    Method init = class_getInstanceMethod(WKWebView.class, @selector(initWithFrame:configuration:));
    if (init) gOriginalInit = (WebViewInit)method_setImplementation(init, (IMP)InitWithScripts);
}
