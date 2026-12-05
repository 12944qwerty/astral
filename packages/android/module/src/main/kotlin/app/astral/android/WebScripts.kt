package app.astral.android

import android.graphics.Bitmap
import android.webkit.WebView
import android.webkit.WebViewClient
import io.github.libxposed.api.XposedInterface.ExceptionMode
import io.github.libxposed.api.XposedModule
import java.lang.reflect.Method
import java.util.Collections

object WebScripts {
    private val hooked = Collections.synchronizedSet(HashSet<Method>())

    fun install(module: XposedModule) {
        val setClient = WebView::class.java.getDeclaredMethod("setWebViewClient", WebViewClient::class.java)
        module.hook(setClient).setExceptionMode(ExceptionMode.PROTECTIVE).intercept { chain ->
            (chain.getArg(0) as? WebViewClient)?.let { hookPageStart(module, it.javaClass) }
            chain.proceed()
        }
    }

    private fun pageStarted(type: Class<*>): Method? {
        var current: Class<*>? = type
        while (current != null) {
            runCatching {
                return current.getDeclaredMethod("onPageStarted", WebView::class.java, String::class.java, Bitmap::class.java)
            }
            current = current.superclass
        }
        return null
    }

    private fun hookPageStart(module: XposedModule, type: Class<*>) {
        val method = pageStarted(type) ?: return
        if (!hooked.add(method)) return
        module.hook(method).setExceptionMode(ExceptionMode.PROTECTIVE).intercept { chain ->
            val result = chain.proceed()
            val view = chain.getArg(0) as? WebView
            val script = runCatching { Native.webScript().orEmpty() }.getOrDefault("")
            if (view != null && script.isNotEmpty()) view.evaluateJavascript(script, null)
            result
        }
    }
}
