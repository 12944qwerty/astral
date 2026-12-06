package app.astral.android

import java.lang.reflect.InvocationHandler
import java.lang.reflect.Method

class NativeHandler(private val handle: Long) : InvocationHandler {
    override fun invoke(proxy: Any?, method: Method, arguments: Array<out Any?>?): Any? =
        Native.invokeHandler(handle, proxy, method, arguments)

    protected fun finalize() {
        Native.releaseHandler(handle)
    }
}
