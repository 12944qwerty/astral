package app.astral.android

import android.graphics.Rect
import android.view.View
import android.view.ViewGroup

object PressedNode {
    private val NOTED_PREFIXES = listOf("navigation.channel:", "message.sticker:")
    private const val MAX_VISITED = 4096

    fun note(root: View, x: Float, y: Float) {
        val identifier = identifierAt(root, x.toInt(), y.toInt()) ?: return
        runCatching { Native.notePressedIdentifier(identifier) }
            .onFailure { Log.warning("Failed to note pressed node $identifier: ${it.javaClass.simpleName}") }
    }

    private fun identifierAt(root: View, x: Int, y: Int): String? {
        val bounds = Rect()
        val pending = ArrayDeque<View>().apply { add(root) }
        var visited = 0
        while (pending.isNotEmpty() && visited < MAX_VISITED) {
            val view = pending.removeLast()
            visited++
            if (!view.isShown || !view.getGlobalVisibleRect(bounds) || !bounds.contains(x, y)) continue
            val identifier = runCatching { view.createAccessibilityNodeInfo().viewIdResourceName }.getOrNull()
            if (identifier != null && NOTED_PREFIXES.any(identifier::startsWith)) return identifier
            val group = view as? ViewGroup ?: continue
            for (index in 0 until group.childCount) pending.addLast(group.getChildAt(index))
        }
        return null
    }
}
