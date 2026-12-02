package app.astral.android

import android.app.Activity
import android.graphics.Color
import android.graphics.Typeface
import android.graphics.drawable.GradientDrawable
import android.os.Handler
import android.os.Looper
import android.util.TypedValue
import android.view.Choreographer
import android.view.Gravity
import android.view.ViewGroup
import android.widget.FrameLayout
import android.widget.TextView
import java.lang.ref.WeakReference
import java.util.Locale

object FpsOverlay {
    private const val SAMPLE_NANOS = 500_000_000L
    private const val NANOS_PER_SECOND = 1_000_000_000.0
    private val mainHandler = Handler(Looper.getMainLooper())
    private var wanted = false
    private var label: WeakReference<TextView>? = null
    private var frames = 0
    private var sampleStart = 0L

    private val frameCallback = object : Choreographer.FrameCallback {
        override fun doFrame(frameTimeNanos: Long) {
            val view = label?.get() ?: return
            if (sampleStart == 0L) sampleStart = frameTimeNanos
            frames++
            val elapsed = frameTimeNanos - sampleStart
            if (elapsed >= SAMPLE_NANOS) {
                view.text = String.format(Locale.ROOT, "%.0f FPS", frames * NANOS_PER_SECOND / elapsed)
                frames = 0
                sampleStart = frameTimeNanos
            }
            Choreographer.getInstance().postFrameCallback(this)
        }
    }

    fun show(activity: Activity?, on: Boolean): Boolean {
        wanted = on
        mainHandler.post { if (on && activity != null) attach(activity) else detach() }
        return true
    }

    fun attach(activity: Activity) {
        if (!wanted) return
        val decor = activity.window.decorView as? ViewGroup ?: return
        val existing = label?.get()
        if (existing != null && existing.parent === decor) return
        detach()
        val view = TextView(activity).apply {
            text = "-- FPS"
            setTextColor(Color.WHITE)
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 12f)
            typeface = Typeface.create(Typeface.MONOSPACE, Typeface.BOLD)
            gravity = Gravity.CENTER
            val padding = dp(activity, 6f)
            setPadding(padding, dp(activity, 2f), padding, dp(activity, 2f))
            background = GradientDrawable().apply {
                setColor(Color.argb(153, 0, 0, 0))
                cornerRadius = dp(activity, 6f).toFloat()
            }
            isClickable = false
            isFocusable = false
            elevation = Float.MAX_VALUE
        }
        val params = FrameLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT, Gravity.TOP or Gravity.END)
        params.topMargin = statusBarHeight(activity) + dp(activity, 4f)
        params.rightMargin = dp(activity, 8f)
        decor.addView(view, params)
        label = WeakReference(view)
        frames = 0
        sampleStart = 0L
        Choreographer.getInstance().postFrameCallback(frameCallback)
    }

    private fun detach() {
        Choreographer.getInstance().removeFrameCallback(frameCallback)
        val view = label?.get()
        (view?.parent as? ViewGroup)?.removeView(view)
        label = null
    }

    private fun dp(activity: Activity, value: Float): Int =
        TypedValue.applyDimension(TypedValue.COMPLEX_UNIT_DIP, value, activity.resources.displayMetrics).toInt()

    private fun statusBarHeight(activity: Activity): Int {
        val insets = activity.window.decorView.rootWindowInsets ?: return dp(activity, 24f)
        return insets.getInsets(android.view.WindowInsets.Type.statusBars()).top
    }
}
