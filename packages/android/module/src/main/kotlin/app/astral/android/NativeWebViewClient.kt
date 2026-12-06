package app.astral.android

import android.webkit.WebResourceRequest
import android.webkit.WebView
import android.webkit.WebViewClient

class NativeWebViewClient(private val handle: Long) : WebViewClient() {
    override fun shouldOverrideUrlLoading(view: WebView, request: WebResourceRequest): Boolean =
        Native.invokeNamed(handle, this, "shouldOverrideUrlLoading", arrayOf(view, request)) as? Boolean ?: false

    protected fun finalize() {
        Native.releaseHandler(handle)
    }
}
