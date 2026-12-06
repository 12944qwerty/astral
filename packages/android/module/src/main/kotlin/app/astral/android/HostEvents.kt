package app.astral.android

import android.app.Activity
import android.content.ComponentCallbacks2
import android.content.Context
import android.content.res.Configuration
import android.net.ConnectivityManager
import android.net.Network
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.view.View
import java.util.Collections
import java.util.WeakHashMap

object HostEvents {
    private const val SCREEN_SETTLE_MS = 800L
    private var installed = false
    private var online: Boolean? = null
    private val watchedActivities = Collections.newSetFromMap(WeakHashMap<Activity, Boolean>())
    private val watchedScreens = Collections.newSetFromMap(WeakHashMap<View, Boolean>())
    private val main = Handler(Looper.getMainLooper())
    private val screenChanged = Runnable { Native.emitEvent("screen.change") }

    fun attach(activity: Activity) {
        watchScreenshots(activity)
        watchScreen(activity)
        FpsOverlay.attach(activity)
        if (installed) return
        installed = true
        val context = activity.applicationContext
        watchMemory(context)
        watchNetwork(context)
    }

    private fun watchMemory(context: Context) {
        context.registerComponentCallbacks(object : ComponentCallbacks2 {
            override fun onTrimMemory(level: Int) {
                @Suppress("DEPRECATION")
                if (level == ComponentCallbacks2.TRIM_MEMORY_RUNNING_LOW || level == ComponentCallbacks2.TRIM_MEMORY_RUNNING_CRITICAL) {
                    Native.emitEvent("app.memory_warning")
                }
            }

            override fun onConfigurationChanged(configuration: Configuration) {}

            @Deprecated("Deprecated in Java")
            override fun onLowMemory() {
                Native.emitEvent("app.memory_warning")
            }
        })
    }

    private fun watchNetwork(context: Context) {
        val manager = context.getSystemService(ConnectivityManager::class.java) ?: return
        runCatching {
            manager.registerDefaultNetworkCallback(object : ConnectivityManager.NetworkCallback() {
                override fun onAvailable(network: Network) = changed(true)

                override fun onLost(network: Network) = changed(false)
            })
        }.onFailure { Log.error("Failed to watch network changes", it) }
    }

    private fun changed(now: Boolean) {
        val previous = online
        online = now
        if (previous != null && previous != now) Native.emitEvent(if (now) "network.online" else "network.offline")
    }

    private fun watchScreen(activity: Activity) {
        val decor = activity.window.decorView
        if (!watchedScreens.add(decor)) return
        decor.addOnLayoutChangeListener { _, left, top, right, bottom, oldLeft, oldTop, oldRight, oldBottom ->
            val (width, height) = right - left to bottom - top
            val (oldWidth, oldHeight) = oldRight - oldLeft to oldBottom - oldTop
            if (oldWidth == 0 || oldHeight == 0 || (width == oldWidth && height == oldHeight)) return@addOnLayoutChangeListener
            main.removeCallbacks(screenChanged)
            main.postDelayed(screenChanged, SCREEN_SETTLE_MS)
        }
    }

    private fun watchScreenshots(activity: Activity) {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.UPSIDE_DOWN_CAKE) return
        if (!watchedActivities.add(activity)) return
        runCatching {
            activity.registerScreenCaptureCallback(activity.mainExecutor) { Native.emitEvent("app.screenshot") }
        }.onFailure { Log.info("Screenshot events need DETECT_SCREEN_CAPTURE: ${it.message}") }
    }
}
