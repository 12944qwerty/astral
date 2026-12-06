package app.astral.android

import android.app.Activity
import android.graphics.Rect
import android.os.Build
import android.view.View
import android.view.WindowInsets
import org.json.JSONArray
import org.json.JSONObject

object ScreenGeometry {
    fun screen(activity: Activity): String {
        val decor = activity.window.decorView
        val density = activity.resources.displayMetrics.density
        val insets = decor.rootWindowInsets?.let(::edges) ?: Rect()
        return JSONObject()
            .put("width", decor.width / density)
            .put("height", decor.height / density)
            .put(
                "insets",
                JSONObject()
                    .put("top", insets.top / density)
                    .put("left", insets.left / density)
                    .put("bottom", insets.bottom / density)
                    .put("right", insets.right / density),
            )
            .put("regions", frames(regions(decor), density))
            .toString()
    }

    private fun edges(insets: WindowInsets): Rect {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            val edges = insets.getInsets(WindowInsets.Type.systemBars() or WindowInsets.Type.displayCutout())
            return Rect(edges.left, edges.top, edges.right, edges.bottom)
        }
        @Suppress("DEPRECATION")
        return Rect(insets.systemWindowInsetLeft, insets.systemWindowInsetTop, insets.systemWindowInsetRight, insets.systemWindowInsetBottom)
    }

    private fun regions(decor: View): List<Rect> = decor.rootWindowInsets?.displayCutout?.boundingRects.orEmpty()

    private fun frame(bounds: Rect, density: Float): JSONObject = JSONObject()
        .put("x", bounds.left / density)
        .put("y", bounds.top / density)
        .put("width", bounds.width() / density)
        .put("height", bounds.height() / density)

    private fun frames(rects: List<Rect>, density: Float) = JSONArray(rects.map { frame(it, density) })
}
