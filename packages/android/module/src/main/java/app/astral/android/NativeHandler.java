package app.astral.android;

import java.lang.reflect.InvocationHandler;
import java.lang.reflect.Method;

final class NativeHandler implements InvocationHandler {
    private final long handle;

    NativeHandler(long handle) {
        this.handle = handle;
    }

    @Override
    public Object invoke(Object proxy, Method method, Object[] arguments) {
        return Native.invokeHandler(handle, proxy, method, arguments);
    }

    @Override
    protected void finalize() {
        Native.releaseHandler(handle);
    }
}
