package app.astral.android

import android.app.Activity
import android.graphics.Color
import android.graphics.drawable.GradientDrawable
import android.os.Handler
import android.os.Looper
import android.util.TypedValue
import android.view.Gravity
import android.view.MotionEvent
import android.view.View
import android.widget.PopupWindow
import android.widget.TextView
import io.github.libxposed.api.XposedInterface.ExceptionMode
import io.github.libxposed.api.XposedModule
import java.lang.ref.WeakReference

object Tooltips {
    private const val BACKGROUND = 0xFA121214.toInt()
    private val main = Handler(Looper.getMainLooper())
    private var lastX = 0f
    private var lastY = 0f
    private var lastActivity = WeakReference<Activity>(null)
    private var shown: PopupWindow? = null

    fun install(module: XposedModule) {
        val dispatch = Activity::class.java.getDeclaredMethod("dispatchTouchEvent", MotionEvent::class.java)
        module.hook(dispatch).setExceptionMode(ExceptionMode.PROTECTIVE).intercept { chain ->
            val event = chain.getArg(0) as? MotionEvent
            if (event?.actionMasked == MotionEvent.ACTION_DOWN) {
                lastX = event.rawX
                lastY = event.rawY
                lastActivity = WeakReference(chain.thisObject as Activity)
                (chain.thisObject as Activity).window?.decorView?.let { PressedNode.note(it, event.rawX, event.rawY) }
            }
            chain.proceed()
        }
    }

    fun show(text: String) {
        main.post {
            val activity = lastActivity.get() ?: return@post
            if (activity.isFinishing) return@post
            shown?.dismiss()
            val density = activity.resources.displayMetrics.density
            val style = Native.tooltipStyle() ?: return@post
            val (maxTextWidth, paddingX, paddingY, arrowHeight, radius) = style
            val label = TextView(activity).apply {
                this.text = text
                setTextColor(Color.WHITE)
                setTextSize(TypedValue.COMPLEX_UNIT_SP, 14f)
                paint.isFakeBoldText = true
                maxLines = 3
                maxWidth = (maxTextWidth * density).toInt()
                gravity = Gravity.CENTER
                background = GradientDrawable().apply {
                    setColor(BACKGROUND)
                    cornerRadius = (radius * density).toFloat()
                }
            }
            label.measure(View.MeasureSpec.UNSPECIFIED, View.MeasureSpec.UNSPECIFIED)
            val screen = activity.resources.displayMetrics.widthPixels
            val safeTop = activity.window.decorView.rootWindowInsets?.systemWindowInsetTop ?: 0
            val placed = Native.tooltipPlace(
                (lastX / density).toDouble(),
                (lastY / density).toDouble(),
                (label.measuredWidth / density).toDouble(),
                (label.measuredHeight / density).toDouble(),
                (screen / density).toDouble(),
                (safeTop / density).toDouble(),
            ) ?: return@post
            val (x, y, width, height) = placed
            val below = placed[5] != 0.0
            label.setPadding((paddingX * density).toInt(), (paddingY * density).toInt(), (paddingX * density).toInt(), (paddingY * density).toInt())
            val bodyTop = if (below) arrowHeight else 0.0
            val popup = PopupWindow(label, (width * density).toInt(), ((height - arrowHeight) * density).toInt(), false).apply {
                isTouchable = false
                animationStyle = android.R.style.Animation_Toast
            }
            popup.showAtLocation(activity.window.decorView, Gravity.TOP or Gravity.START, (x * density).toInt(), ((y + bodyTop) * density).toInt())
            shown = popup
            main.postDelayed({
                if (shown === popup) {
                    popup.dismiss()
                    shown = null
                }
            }, style[5].toLong())
        }
    }
}
