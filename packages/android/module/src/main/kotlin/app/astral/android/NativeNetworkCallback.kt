package app.astral.android

import android.net.ConnectivityManager
import android.net.Network

class NativeNetworkCallback(private val handle: Long) : ConnectivityManager.NetworkCallback() {
    override fun onAvailable(network: Network) {
        Native.invokeNamed(handle, this, "onAvailable", arrayOf(network))
    }

    override fun onLost(network: Network) {
        Native.invokeNamed(handle, this, "onLost", arrayOf(network))
    }

    protected fun finalize() {
        Native.releaseHandler(handle)
    }
}
