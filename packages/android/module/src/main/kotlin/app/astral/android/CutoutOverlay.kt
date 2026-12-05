package app.astral.android

import android.app.Activity
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Color
import android.graphics.PixelFormat
import android.graphics.Rect
import android.graphics.RectF
import android.graphics.drawable.GradientDrawable
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.view.DisplayCutout
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.view.WindowManager
import android.widget.FrameLayout
import android.widget.ImageView
import io.github.libxposed.api.XposedInterface.ExceptionMode
import io.github.libxposed.api.XposedModule
import java.io.File
import java.lang.ref.WeakReference
import java.util.WeakHashMap

object CutoutOverlay {
    private const val REVEAL_DELAY_MS = 1000L
    private const val REVEAL_MS = 200L
    private const val SETTLE_MS = 800L
    private val main = Handler(Looper.getMainLooper())
    private val SETTLE_TOKEN = Any()
    private var active = WeakReference<Activity>(null)
    private var owner = WeakReference<Activity>(null)
    private var overlay: View? = null
    private var overlayManager: WindowManager? = null
    private var shownRect: Rect? = null
    private val watchedDecors = WeakHashMap<View, Boolean>()
    private lateinit var logo: File
    @Volatile private var enabled = false

    fun install(module: XposedModule, resources: File) {
        logo = File(resources, "assets/logo.svg")
        val resume = Activity::class.java.getDeclaredMethod("onResume")
        module.hook(resume).setExceptionMode(ExceptionMode.PROTECTIVE).intercept { chain ->
            val result = chain.proceed()
            val activity = chain.thisObject as Activity
            active = WeakReference(activity)
            main.postDelayed({ show(activity) }, REVEAL_DELAY_MS)
            result
        }
        val pause = Activity::class.java.getDeclaredMethod("onPause")
        module.hook(pause).setExceptionMode(ExceptionMode.PROTECTIVE).intercept { chain ->
            val activity = chain.thisObject as Activity
            if (active.get() === activity) active.clear()
            main.post { hide(activity) }
            chain.proceed()
        }
    }

    fun setEnabled(visible: Boolean): Boolean {
        main.post {
            enabled = visible
            val activity = active.get()
            if (visible) {
                if (activity != null) show(activity)
            } else {
                owner.get()?.let { hide(it) }
            }
        }
        return true
    }

    private fun show(activity: Activity) {
        if (!enabled || active.get() !== activity || activity.isFinishing || Build.VERSION.SDK_INT < 28) return
        val decor = activity.window.decorView as? ViewGroup ?: return
        watchCutout(activity, decor)
        val rect = cutoutRect(decor)
        if (rect == null) {
            shownRect = null
            hide(activity)
            return
        }
        val reshaped = shownRect != rect
        shownRect = rect
        val shape = Native.cutoutShape(rect.left.toDouble(), rect.top.toDouble(), rect.width().toDouble(), rect.height().toDouble())
        if (shape == null) {
            shownRect = null
            hide(activity)
            return
        }
        val corner = shape[1].toFloat()
        val logoWidth = shape[4].toInt().coerceAtLeast(1)
        val logoHeight = shape[5].toInt().coerceAtLeast(1)
        val logoFrame = FrameLayout.LayoutParams(logoWidth, logoHeight, android.view.Gravity.CENTER)
        val token = decor.windowToken ?: return
        val params = panelParams(rect, token)
        val container = if (owner.get() === activity) overlay else null
        if (container == null || reshaped) {
            removeOverlay()
            val root = FrameLayout(activity)
            root.isClickable = false
            root.isFocusable = false
            root.importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
            root.background = GradientDrawable().apply {
                setColor(Color.BLACK)
                val top = if (rect.top <= 0) 0f else corner
                cornerRadii = floatArrayOf(top, top, top, top, corner, corner, corner, corner)
            }
            val bitmap = readLogo(logoWidth, logoHeight) ?: return
            val image = ImageView(activity).apply {
                scaleType = ImageView.ScaleType.FIT_CENTER
                isClickable = false
                isFocusable = false
                setImageBitmap(bitmap)
            }
            root.addView(image, logoFrame)
            root.alpha = 0f
            val manager = activity.windowManager
            val added = runCatching { manager.addView(root, params) }
            if (added.isFailure) {
                Log.error("Failed to add the display cutout overlay", added.exceptionOrNull())
                return
            }
            owner = WeakReference(activity)
            overlay = root
            overlayManager = manager
        } else {
            runCatching { activity.windowManager.updateViewLayout(container, params) }
        }
        val current = overlay ?: return
        current.visibility = View.VISIBLE
        current.animate().cancel()
        current.animate().alpha(1f).setDuration(REVEAL_MS).start()
    }

    private fun panelParams(rect: Rect, token: android.os.IBinder) = WindowManager.LayoutParams(
        rect.width(),
        rect.height(),
        WindowManager.LayoutParams.TYPE_APPLICATION_PANEL,
        WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE or
            WindowManager.LayoutParams.FLAG_NOT_TOUCHABLE or
            WindowManager.LayoutParams.FLAG_LAYOUT_IN_SCREEN or
            WindowManager.LayoutParams.FLAG_LAYOUT_NO_LIMITS,
        PixelFormat.TRANSLUCENT,
    ).apply {
        gravity = Gravity.TOP or Gravity.START
        x = rect.left
        y = rect.top
        this.token = token
        layoutInDisplayCutoutMode = WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_SHORT_EDGES
        title = "astral cutout"
    }

    private fun removeOverlay() {
        val current = overlay ?: return
        val manager = overlayManager
        overlay = null
        overlayManager = null
        owner.clear()
        if (manager != null) runCatching { manager.removeViewImmediate(current) }
    }

    private fun watchCutout(activity: Activity, decor: View) {
        if (watchedDecors.put(decor, true) != null) return
        decor.addOnLayoutChangeListener { _, _, _, _, _, _, _, _, _ ->
            if (active.get() !== activity || cutoutRect(decor) == shownRect) return@addOnLayoutChangeListener
            main.removeCallbacksAndMessages(SETTLE_TOKEN)
            main.postAtTime({ show(activity) }, SETTLE_TOKEN, android.os.SystemClock.uptimeMillis() + SETTLE_MS)
        }
    }

    private fun cutoutRect(decor: View): Rect? {
        if (Build.VERSION.SDK_INT < 28) return null
        val cutout = decor.rootWindowInsets?.displayCutout ?: return null
        return cutoutShape(cutout) ?: cutout.boundingRects.firstOrNull { it.width() > 0 && it.height() > 0 }
    }

    private fun cutoutShape(cutout: DisplayCutout): Rect? {
        if (Build.VERSION.SDK_INT < 31) return null
        val path = cutout.cutoutPath ?: return null
        val bounds = RectF()
        path.computeBounds(bounds, true)
        val shape = Rect()
        bounds.roundOut(shape)
        return shape.takeIf { it.width() > 0 && it.height() > 0 }
    }

    private fun readLogo(width: Int, height: Int): Bitmap? = runCatching {
        val png = Native.renderSvg(logo.readBytes(), width, height) ?: return@runCatching null
        BitmapFactory.decodeByteArray(png, 0, png.size)
    }.getOrNull()

    private fun hide(activity: Activity) {
        if (owner.get() !== activity) return
        overlay?.animate()?.cancel()
        overlay?.alpha = 0f
        overlay?.visibility = View.GONE
    }
}
