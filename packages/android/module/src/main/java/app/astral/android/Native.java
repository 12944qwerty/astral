package app.astral.android;

final class Native {
    private Native() {}

    static native Object invokeHandler(long handle, Object proxy, Object method, Object arguments);
    static native Object invokeNamed(long handle, Object receiver, String method, Object arguments);
    static native void releaseHandler(long handle);
    static native void start(Object module, Object param, Class<?> handler);
}
