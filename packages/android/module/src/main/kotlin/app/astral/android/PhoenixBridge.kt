package app.astral.android

import android.app.Activity
import android.os.Handler
import android.os.Looper

object PhoenixBridge {
    private val mainHandler = Handler(Looper.getMainLooper())

    private fun activeActivity(): Activity? = Native.mainActivity() as? Activity

    @JvmStatic
    fun openSheet(sheet: Long, spec: String) {
        val options = runCatching { org.json.JSONObject(spec) }.getOrNull()
        mainHandler.post {
            val activity = activeActivity()
            if (options == null || activity == null) {
                Native.sheetEvent(sheet, "", "", true)
                return@post
            }
            PluginSheet.open(activity, sheet, options) { action, value, closed -> Native.sheetEvent(sheet, action, value, closed) }
        }
    }

    @JvmStatic
    fun updateSheet(sheet: Long, spec: String) {
        val options = runCatching { org.json.JSONObject(spec) }.getOrNull() ?: return
        mainHandler.post { PluginSheet.update(sheet, options) }
    }

    @JvmStatic
    fun closeSheet(sheet: Long) {
        mainHandler.post { PluginSheet.close(sheet) }
    }

    @JvmStatic
    fun refreshEmoji() {
        EmojiComposer.refresh()
    }
}
