package app.astral.android

import android.app.Activity
import android.content.pm.ActivityInfo
import android.content.res.Configuration
import android.graphics.Rect
import android.os.Build
import android.provider.Settings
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
            .put("orientation", orientation(activity))
            .put("orientation_locked", orientationLocked(activity))
            .toString()
    }

    private fun orientation(activity: Activity): Any = when (activity.resources.configuration.orientation) {
        Configuration.ORIENTATION_PORTRAIT -> "portrait"
        Configuration.ORIENTATION_LANDSCAPE -> "landscape"
        else -> JSONObject.NULL
    }

    private val FREE_ORIENTATIONS = setOf(
        ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED,
        ActivityInfo.SCREEN_ORIENTATION_USER,
        ActivityInfo.SCREEN_ORIENTATION_SENSOR,
        ActivityInfo.SCREEN_ORIENTATION_FULL_SENSOR,
        ActivityInfo.SCREEN_ORIENTATION_FULL_USER,
    )

    private fun orientationLocked(activity: Activity): Boolean {
        val rotation = Settings.System.getInt(activity.contentResolver, Settings.System.ACCELEROMETER_ROTATION, 1)
        return rotation == 0 || activity.requestedOrientation !in FREE_ORIENTATIONS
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
