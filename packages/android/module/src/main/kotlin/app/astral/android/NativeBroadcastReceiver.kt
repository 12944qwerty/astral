package app.astral.android

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent

class NativeBroadcastReceiver(private val handle: Long) : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        Native.invokeNamed(handle, this, "onReceive", arrayOf(context, intent))
    }

    protected fun finalize() {
        Native.releaseHandler(handle)
    }
}
