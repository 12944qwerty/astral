package app.astral.android;

import android.net.ConnectivityManager;
import android.net.Network;

final class NativeNetworkCallback extends ConnectivityManager.NetworkCallback {
    private final long handle;

    NativeNetworkCallback(long handle) {
        this.handle = handle;
    }

    @Override
    public void onAvailable(Network network) {
        Native.invokeNamed(handle, this, "onAvailable", new Object[] {network});
    }

    @Override
    public void onLost(Network network) {
        Native.invokeNamed(handle, this, "onLost", new Object[] {network});
    }

    @Override
    protected void finalize() {
        Native.releaseHandler(handle);
    }
}
