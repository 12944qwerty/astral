package app.astral.android;

import android.webkit.WebResourceRequest;
import android.webkit.WebView;
import android.webkit.WebViewClient;

final class NativeWebViewClient extends WebViewClient {
    private final long handle;

    NativeWebViewClient(long handle) {
        this.handle = handle;
    }

    @Override
    public boolean shouldOverrideUrlLoading(WebView view, WebResourceRequest request) {
        return Boolean.TRUE.equals(Native.invokeNamed(handle, this, "shouldOverrideUrlLoading", new Object[] {view, request}));
    }

    @Override
    protected void finalize() {
        Native.releaseHandler(handle);
    }
}
