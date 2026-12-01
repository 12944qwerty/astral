package app.astral.android

import android.graphics.Rect
import android.view.View
import android.view.ViewGroup

object PressedChannel {
    private const val CHANNEL_PREFIX = "navigation.channel:"
    private const val MAX_VISITED = 4096

    fun note(root: View, x: Float, y: Float) {
        val identifier = channelAt(root, x.toInt(), y.toInt()) ?: return
        runCatching { Native.notePressedIdentifier(identifier) }
            .onFailure { Log.warning("Failed to note pressed channel $identifier: ${it.javaClass.simpleName}") }
    }

    private fun channelAt(root: View, x: Int, y: Int): String? {
        val bounds = Rect()
        val pending = ArrayDeque<View>().apply { add(root) }
        var visited = 0
        while (pending.isNotEmpty() && visited < MAX_VISITED) {
            val view = pending.removeLast()
            visited++
            if (!view.isShown || !view.getGlobalVisibleRect(bounds) || !bounds.contains(x, y)) continue
            val identifier = runCatching { view.createAccessibilityNodeInfo().viewIdResourceName }.getOrNull()
            if (identifier != null && identifier.startsWith(CHANNEL_PREFIX)) return identifier
            val group = view as? ViewGroup ?: continue
            for (index in 0 until group.childCount) pending.addLast(group.getChildAt(index))
        }
        return null
    }
}
