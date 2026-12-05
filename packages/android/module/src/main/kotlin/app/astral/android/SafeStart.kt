package app.astral.android

import android.app.Activity
import android.os.SystemClock
import android.view.KeyEvent
import io.github.libxposed.api.XposedInterface.ExceptionMode
import io.github.libxposed.api.XposedModule

object SafeStart {
    private const val LAUNCH_WINDOW_MS = 10_000L
    private var requested = false

    fun install(module: XposedModule) {
        val launchedAt = SystemClock.uptimeMillis()
        val dispatch = Activity::class.java.getDeclaredMethod("dispatchKeyEvent", KeyEvent::class.java)
        module.hook(dispatch).setExceptionMode(ExceptionMode.PROTECTIVE).intercept { chain ->
            val event = chain.getArg(0) as KeyEvent
            if (requested || !isVolumeDown(event) || SystemClock.uptimeMillis() - launchedAt > LAUNCH_WINDOW_MS) {
                return@intercept chain.proceed()
            }
            requested = true
            Log.info("Volume down pressed during launch; pausing plugins")
            Native.safeStart()
            true
        }
    }

    private fun isVolumeDown(event: KeyEvent): Boolean =
        event.keyCode == KeyEvent.KEYCODE_VOLUME_DOWN && event.action == KeyEvent.ACTION_DOWN
}
