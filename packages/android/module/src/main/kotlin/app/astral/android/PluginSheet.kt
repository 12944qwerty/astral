package app.astral.android

import android.app.Activity
import android.app.Dialog
import android.net.Uri
import android.graphics.BitmapFactory
import android.graphics.Color
import android.graphics.ImageDecoder
import android.graphics.Typeface
import android.graphics.drawable.Animatable
import android.graphics.drawable.BitmapDrawable
import android.graphics.drawable.ColorDrawable
import android.graphics.drawable.Drawable
import android.graphics.drawable.GradientDrawable
import android.text.SpannableString
import android.text.Spanned
import android.text.InputFilter
import android.text.style.BackgroundColorSpan
import android.text.style.ForegroundColorSpan
import android.text.style.ImageSpan
import android.text.style.RelativeSizeSpan
import android.text.style.StrikethroughSpan
import android.text.style.StyleSpan
import android.text.style.TypefaceSpan
import android.text.style.UnderlineSpan
import android.util.LruCache
import android.util.TypedValue
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.view.WindowManager
import android.widget.Button
import android.widget.EditText
import android.widget.FrameLayout
import android.widget.HorizontalScrollView
import android.widget.ImageButton
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import android.widget.VideoView
import org.json.JSONArray
import org.json.JSONObject
import java.net.URL
import java.nio.ByteBuffer
import java.util.concurrent.ConcurrentHashMap

object PluginSheet {
    private const val INSET_DP = 16
    private const val CORNER_DP = 8
    private const val DISABLED_ALPHA = 0.5f
    private const val FILL_MINIMUM_DP = 140
    private const val MAXIMUM_INPUT = 4000
    private val sheets = ConcurrentHashMap<Long, Rendered>()
    private val images = LruCache<String, android.graphics.Bitmap>(64)
    private val animatedImages = LruCache<String, Drawable.ConstantState>(16)

    private class Palette(dark: Boolean) {
        val background = if (dark) 0xFF232428.toInt() else 0xFFF2F3F5.toInt()
        val surface = if (dark) 0xFF2B2D31.toInt() else 0xFFFFFFFF.toInt()
        val code = if (dark) 0xFF1E1F22.toInt() else 0xFFE3E5E8.toInt()
        val primary = if (dark) 0xFFF2F3F5.toInt() else 0xFF060607.toInt()
        val muted = if (dark) 0xFFB5BAC1.toInt() else 0xFF4E5058.toInt()
        val divider = if (dark) 0xFF3F4147.toInt() else 0xFFD4D7DC.toInt()
        val secondaryButton = if (dark) 0xFF4E5058.toInt() else 0xFF6D6F78.toInt()
    }

    private class Rendered(
        val activity: Activity,
        val dialog: Dialog,
        val grabber: View,
        val title: TextView,
        val subtitle: TextView,
        val header: LinearLayout,
        val footer: LinearLayout,
        val content: LinearLayout,
        val event: (String, String, Boolean) -> Unit,
    ) {
        var finished = false
        var keyedInputs = mutableMapOf<String, EditText>()
        var keptTexts = emptyMap<String, String>()
        var itemLabels = mutableListOf<TextView>()
        var renderedShape: String? = null
    }

    fun open(activity: Activity, sheet: Long, spec: JSONObject, event: (String, String, Boolean) -> Unit) {
        val palette = palette(activity)
        val dialog = Dialog(activity)
        val root = LinearLayout(activity).apply {
            orientation = LinearLayout.VERTICAL
            background = rounded(palette.background, dp(activity, 16).toFloat(), topOnly = true)
        }
        val grabber = View(activity).apply {
            background = rounded(palette.divider, dp(activity, 3).toFloat())
            layoutParams = LinearLayout.LayoutParams(dp(activity, 36), dp(activity, 5)).apply {
                gravity = Gravity.CENTER_HORIZONTAL
                topMargin = dp(activity, 8)
            }
        }
        val title = TextView(activity).apply {
            setTextColor(palette.primary)
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 18f)
            typeface = Typeface.DEFAULT_BOLD
            gravity = Gravity.CENTER
            setPadding(dp(activity, INSET_DP), dp(activity, 14), dp(activity, INSET_DP), dp(activity, 12))
        }
        val subtitle = TextView(activity).apply {
            setTextColor(palette.muted)
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 13f)
            gravity = Gravity.CENTER
            setPadding(dp(activity, INSET_DP), 0, dp(activity, INSET_DP), dp(activity, 10))
        }
        val header = LinearLayout(activity).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(dp(activity, INSET_DP), 0, dp(activity, INSET_DP), 0)
        }
        val footer = LinearLayout(activity).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(dp(activity, INSET_DP), 0, dp(activity, INSET_DP), dp(activity, INSET_DP))
        }
        val content = LinearLayout(activity).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(dp(activity, INSET_DP), 0, dp(activity, INSET_DP), dp(activity, INSET_DP))
        }
        val scroll = ScrollView(activity).apply {
            isFillViewport = true
            addView(content)
        }
        root.addView(grabber)
        root.addView(title)
        root.addView(subtitle)
        root.addView(header)
        val compact = spec.optBoolean("compact")
        val scrollParams = if (compact) {
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT)
        } else {
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f)
        }
        root.addView(scroll, scrollParams)
        root.addView(footer)
        dialog.setContentView(root)
        dialog.window?.apply {
            setBackgroundDrawable(ColorDrawable(Color.TRANSPARENT))
            setGravity(Gravity.BOTTOM)
            val height = activity.resources.displayMetrics.heightPixels
            val fraction = if (spec.optBoolean("expanded")) 0.9 else 0.6
            setLayout(ViewGroup.LayoutParams.MATCH_PARENT, if (compact) ViewGroup.LayoutParams.WRAP_CONTENT else (height * fraction).toInt())
            setSoftInputMode(WindowManager.LayoutParams.SOFT_INPUT_ADJUST_RESIZE)
        }
        val rendered = Rendered(activity, dialog, grabber, title, subtitle, header, footer, content, event)
        applyChrome(rendered, spec)
        dialog.setOnDismissListener { finish(sheet, rendered) }
        sheets[sheet] = rendered
        render(rendered, spec)
        dialog.show()
    }

    fun update(sheet: Long, spec: JSONObject) {
        val rendered = sheets[sheet] ?: return
        applyChrome(rendered, spec)
        render(rendered, spec)
    }

    private fun applyChrome(rendered: Rendered, spec: JSONObject) {
        val dismissable = spec.optBoolean("dismissable", true)
        rendered.dialog.setCancelable(dismissable)
        rendered.dialog.setCanceledOnTouchOutside(dismissable)
        rendered.grabber.visibility = if (spec.optBoolean("grabber", true)) View.VISIBLE else View.GONE
    }

    fun close(sheet: Long) {
        val rendered = sheets[sheet] ?: return
        rendered.dialog.dismiss()
    }

    private fun finish(sheet: Long, rendered: Rendered) {
        if (rendered.finished) return
        rendered.finished = true
        sheets.remove(sheet)
        rendered.event("", "", true)
    }

    private fun shapeOf(value: Any?): Any? = when (value) {
        is JSONArray -> JSONArray().also { shape -> (0 until value.length()).forEach { shape.put(shapeOf(value.opt(it))) } }
        is JSONObject -> JSONObject().also { shape ->
            val type = value.optString("type")
            val label = type == "text" || type == "heading"
            value.keys().asSequence().sorted().forEach { key ->
                val skipped = (label && (key == "text" || key == "color")) || (type == "input" && key == "value")
                if (!skipped) shape.put(key, shapeOf(value.opt(key)))
            }
        }
        else -> value
    }

    private fun labelItems(array: JSONArray?, into: MutableList<JSONObject>) {
        items(array).forEach { item ->
            val type = item.optString("type")
            if (type == "text" || type == "heading") into.add(item)
            labelItems(item.optJSONArray("items"), into)
        }
    }

    private fun updateInPlace(rendered: Rendered, spec: JSONObject): Boolean {
        val shape = JSONArray().put(shapeOf(spec.optJSONArray("header"))).put(shapeOf(spec.optJSONArray("items"))).put(shapeOf(spec.optJSONArray("footer"))).toString()
        if (rendered.renderedShape != shape) {
            rendered.renderedShape = shape
            return false
        }
        val labels = mutableListOf<JSONObject>()
        labelItems(spec.optJSONArray("header"), labels)
        labelItems(spec.optJSONArray("items"), labels)
        labelItems(spec.optJSONArray("footer"), labels)
        if (labels.size != rendered.itemLabels.size) return false
        val palette = palette(rendered.activity)
        rendered.title.text = spec.optString("title")
        rendered.subtitle.text = spec.optString("subtitle")
        labels.forEachIndexed { index, item ->
            val label = rendered.itemLabels[index]
            val fallback = if (item.optString("type") == "heading") palette.muted else palette.primary
            label.text = item.optString("text")
            label.setTextColor(color(item.opt("color"), fallback, rendered.activity))
        }
        return true
    }

    private fun render(rendered: Rendered, spec: JSONObject) {
        if (updateInPlace(rendered, spec)) return
        rendered.itemLabels = mutableListOf()
        rendered.keptTexts = rendered.keyedInputs.mapValues { it.value.text.toString() }
        val focused = rendered.keyedInputs.entries.firstOrNull { it.value.hasFocus() }
        val focusedKey = focused?.key
        val selection = focused?.value?.selectionStart ?: 0
        rendered.keyedInputs = mutableMapOf()
        rendered.title.text = spec.optString("title")
        rendered.subtitle.text = spec.optString("subtitle")
        rendered.title.visibility = if (spec.optString("title").isEmpty()) View.GONE else View.VISIBLE
        rendered.subtitle.visibility = if (spec.optString("subtitle").isEmpty()) View.GONE else View.VISIBLE
        fillStack(rendered, rendered.header, spec.optJSONArray("header"), allowFill = false)
        rendered.header.visibility = if (rendered.header.childCount == 0) View.GONE else View.VISIBLE
        fillStack(rendered, rendered.content, spec.optJSONArray("items"), allowFill = true)
        fillStack(rendered, rendered.footer, spec.optJSONArray("footer"), allowFill = false)
        rendered.footer.visibility = if (rendered.footer.childCount == 0) View.GONE else View.VISIBLE
        rendered.keptTexts = emptyMap()
        val refocus = focusedKey?.let { rendered.keyedInputs[it] } ?: return
        refocus.requestFocus()
        refocus.setSelection(selection.coerceIn(0, refocus.text.length))
    }

    private fun track(rendered: Rendered, field: EditText, item: JSONObject) {
        val key = item.optString("key")
        field.setText(rendered.keptTexts[key] ?: item.optString("value"))
        if (key.isNotEmpty()) rendered.keyedInputs[key] = field
        val changeAction = item.optString("change_action")
        if (changeAction.isEmpty()) return
        field.addTextChangedListener(object : android.text.TextWatcher {
            override fun beforeTextChanged(text: CharSequence?, start: Int, count: Int, after: Int) = Unit
            override fun onTextChanged(text: CharSequence?, start: Int, before: Int, count: Int) = Unit
            override fun afterTextChanged(text: android.text.Editable?) {
                rendered.event(changeAction, text?.toString().orEmpty(), false)
            }
        })
    }

    private fun fillStack(rendered: Rendered, stack: LinearLayout, array: JSONArray?, allowFill: Boolean) {
        val activity = rendered.activity
        stack.removeAllViews()
        items(array).forEach { item ->
            val view = viewFor(rendered, item) ?: return@forEach
            val fills = allowFill && item.optBoolean("fill")
            val height = if (fills) 0 else ViewGroup.LayoutParams.WRAP_CONTENT
            stack.addView(view, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, height, if (fills) 1f else 0f).apply {
                topMargin = dp(activity, 12)
            })
        }
    }

    private fun items(array: JSONArray?): List<JSONObject> =
        (0 until (array?.length() ?: 0)).mapNotNull { array?.optJSONObject(it) }

    private fun viewFor(rendered: Rendered, item: JSONObject): View? {
        val activity = rendered.activity
        val palette = palette(activity)
        val view: View = when (item.optString("type")) {
            "heading" -> label(activity, item, 13f, true, palette.muted).also { rendered.itemLabels.add(it) }
            "text" -> label(activity, item, 15f, item.optBoolean("bold"), palette.primary).also {
                if (item.has("runs")) it.text = richText(activity, item, it)
                rendered.itemLabels.add(it)
            }
            "message" -> message(rendered, item)
            "attachment" -> attachment(activity, item, palette)
            "code" -> code(activity, item, palette)
            "image" -> image(activity, item)
            "video" -> video(activity, item)
            "web" -> web(activity, item)
            "icon" -> icon(activity, item, palette)
            "row", "column" -> group(rendered, item, item.optString("type") == "row")
            "buttons" -> buttons(rendered, item, palette)
            "input" -> input(rendered, item, palette)
            "divider" -> View(activity).apply {
                setBackgroundColor(palette.divider)
                layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 1)
            }
            "spacer" -> View(activity).apply {
                layoutParams = LinearLayout.LayoutParams(1, dp(activity, item.optInt("size", 8)))
            }
            else -> return null
        }
        val wrapped = if (item.has("background") || item.has("border")) card(activity, view, item, palette) else view
        val action = item.optString("action")
        if (action.isNotEmpty() && item.optString("type") != "buttons" && item.optString("type") != "input") {
            wrapped.isClickable = true
            wrapped.setOnClickListener { rendered.event(action, "", false) }
        }
        val longAction = item.optString("long_action")
        if (longAction.isNotEmpty()) {
            wrapped.isLongClickable = true
            wrapped.setOnLongClickListener {
                rendered.event(longAction, "", false)
                true
            }
        }
        if (item.has("opacity")) wrapped.alpha = item.optDouble("opacity", 1.0).toFloat()
        return wrapped
    }

    private fun message(rendered: Rendered, item: JSONObject): View {
        val author = item.optJSONObject("author") ?: JSONObject()
        val authorItems = JSONArray()
        authorItems.put(JSONObject().put("type", "text").put("text", author.optString("name")).put("bold", true).apply {
            if (author.has("color")) put("color", author.opt("color"))
        })
        val tag = author.optString("guild_tag")
        val badge = author.optString("guild_badge_url")
        if (tag.isNotEmpty() && badge.isNotEmpty()) {
            authorItems.put(JSONObject().put("type", "image").put("url", badge).put("size", 16).put("alt", tag))
        }
        if (tag.isNotEmpty()) {
            authorItems.put(JSONObject().put("type", "text").put("text", tag).put("size", 12).put("color", "muted"))
        }

        val bodyItems = JSONArray().put(
            JSONObject()
                .put("type", "row")
                .put("spacing", 4)
                .put("align", "center")
                .put("items", authorItems),
        )
        val content = item.optString("content")
        if (content.isNotEmpty() || item.has("runs")) {
            bodyItems.put(JSONObject().put("type", "text").put("text", content).apply {
                if (item.has("runs")) put("runs", item.optJSONArray("runs"))
            })
        }
        items(item.optJSONArray("attachments")).forEach(bodyItems::put)
        val body = JSONObject().put("type", "column").put("spacing", 6).put("items", bodyItems)

        val rowItems = JSONArray()
        val avatarUrl = author.optString("avatar_url")
        if (avatarUrl.isNotEmpty()) {
            rowItems.put(JSONObject().put("type", "image").put("url", avatarUrl).put("round", true).put("size", 40).apply {
                val decoration = author.optString("decoration_url")
                if (decoration.isNotEmpty()) put("decoration_url", decoration)
            })
        }
        rowItems.put(body)
        return group(
            rendered,
            JSONObject().put("type", "row").put("spacing", 12).put("align", "top").put("items", rowItems),
            horizontal = true,
        )
    }

    private fun attachment(activity: Activity, item: JSONObject, palette: Palette): View {
        val filename = item.optString("filename").ifEmpty { item.optString("url") }
        return LinearLayout(activity).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            background = rounded(palette.surface, dp(activity, CORNER_DP).toFloat())
            setPadding(dp(activity, 10), dp(activity, 10), dp(activity, 10), dp(activity, 10))
            addView(icon(activity, JSONObject().put("name", "file").put("size", 18).put("color", "muted"), palette))
            addView(TextView(activity).apply {
                text = filename
                setTextColor(palette.primary)
                setTextSize(TypedValue.COMPLEX_UNIT_SP, 14f)
                typeface = Typeface.DEFAULT_BOLD
                maxLines = 2
                ellipsize = android.text.TextUtils.TruncateAt.END
            }, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply {
                marginStart = dp(activity, 10)
            })
        }
    }

    private fun label(activity: Activity, item: JSONObject, size: Float, bold: Boolean, fallback: Int) = TextView(activity).apply {
        text = item.optString("text")
        setTextSize(TypedValue.COMPLEX_UNIT_SP, item.optDouble("size", size.toDouble()).toFloat())
        setTextColor(color(item.opt("color"), fallback, activity))
        typeface = when {
            item.optBoolean("mono") -> Typeface.MONOSPACE
            bold -> Typeface.DEFAULT_BOLD
            else -> Typeface.DEFAULT
        }
        val lines = item.optInt("lines", 0)
        if (lines > 0) maxLines = lines
        gravity = when (item.optString("align")) {
            "center" -> Gravity.CENTER_HORIZONTAL
            "end" -> Gravity.END
            else -> Gravity.START
        }
    }

    private fun code(activity: Activity, item: JSONObject, palette: Palette): View {
        val text = TextView(activity).apply {
            text = item.optString("text")
            typeface = Typeface.MONOSPACE
            setTextSize(TypedValue.COMPLEX_UNIT_SP, item.optDouble("size", 12.0).toFloat())
            setTextColor(palette.primary)
            setTextIsSelectable(true)
            setPadding(dp(activity, 10), dp(activity, 10), dp(activity, 10), dp(activity, 10))
        }
        val height = item.optInt("height", 0)
        val fills = item.optBoolean("fill")
        val container = if (fills) ScrollView(activity).apply {
            addView(HorizontalScrollView(activity).apply { addView(text) })
            minimumHeight = dp(activity, if (height > 0) height else FILL_MINIMUM_DP)
        } else if (height > 0) ScrollView(activity).apply {
            addView(HorizontalScrollView(activity).apply { addView(text) })
            layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, dp(activity, height))
        } else text
        container.background = rounded(palette.code, dp(activity, CORNER_DP).toFloat())
        return container
    }

    private fun image(activity: Activity, item: JSONObject): View {
        val size = item.optInt("size", 40)
        val width = dp(activity, item.optInt("width", size))
        val height = dp(activity, item.optInt("height", size))
        val address = item.optString("url")
        val decorationAddress = item.optString("decoration_url")
        val view = ImageView(activity).apply {
            scaleType = if (item.optString("fit") == "cover") ImageView.ScaleType.CENTER_CROP else ImageView.ScaleType.FIT_CENTER
            layoutParams = LinearLayout.LayoutParams(width, height)
            clipToOutline = true
            val radius = if (item.optBoolean("round")) minOf(width, height) / 2f else dp(activity, item.optInt("radius", 0)).toFloat()
            background = rounded(Color.TRANSPARENT, radius)
        }
        if (address.substringBefore('?').endsWith(".gif", ignoreCase = true)) {
            loadAnimatedImage(address, view, width, height)
        } else {
            loadImage(address) { bitmap -> view.post { view.setImageBitmap(bitmap) } }
        }
        if (decorationAddress.isEmpty()) return view
        val container = FrameLayout(activity).apply {
            layoutParams = LinearLayout.LayoutParams(width, height)
        }
        val avatarWidth = (width * 0.78f).toInt()
        val avatarHeight = (height * 0.78f).toInt()
        view.layoutParams = FrameLayout.LayoutParams(avatarWidth, avatarHeight, Gravity.CENTER)
        val decoration = ImageView(activity).apply {
            scaleType = ImageView.ScaleType.FIT_CENTER
            layoutParams = FrameLayout.LayoutParams(width, height)
        }
        container.addView(view)
        container.addView(decoration)
        loadImage(decorationAddress) { bitmap -> decoration.post { decoration.setImageBitmap(bitmap) } }
        return container
    }

    private fun loadImage(address: String, loaded: (android.graphics.Bitmap) -> Unit) {
        if (!address.startsWith("https://")) return
        images.get(address)?.let {
            loaded(it)
            return
        }
        Thread {
            val cached = runCatching { Native.cachedImage(address) }.getOrNull()?.let { BitmapFactory.decodeByteArray(it, 0, it.size) }
            val bitmap = cached ?: runCatching { URL(address).openStream().use { BitmapFactory.decodeStream(it) } }.getOrNull() ?: return@Thread
            images.put(address, bitmap)
            loaded(bitmap)
        }.start()
    }

    private fun loadAnimatedImage(address: String, view: ImageView, maxWidth: Int, maxHeight: Int) {
        animatedImages.get(address)?.newDrawable(view.resources)?.mutate()?.let { drawable ->
            view.setImageDrawable(drawable)
            (drawable as? Animatable)?.start()
            return
        }
        Thread {
            val bytes = runCatching { Native.cachedImage(address) }.getOrNull()
                ?: runCatching { URL(address).openStream().use { it.readBytes() } }.getOrNull() ?: return@Thread
            val drawable = runCatching {
                ImageDecoder.decodeDrawable(ImageDecoder.createSource(ByteBuffer.wrap(bytes))) { decoder, info, _ ->
                    val scale = minOf(
                        maxWidth.toFloat() / info.size.width,
                        maxHeight.toFloat() / info.size.height,
                        1f,
                    )
                    decoder.setTargetSize(
                        (info.size.width * scale).toInt().coerceAtLeast(1),
                        (info.size.height * scale).toInt().coerceAtLeast(1),
                    )
                }
            }.getOrNull() ?: return@Thread
            drawable.constantState?.let { animatedImages.put(address, it) }
            view.post {
                view.setImageDrawable(drawable)
                (drawable as? Animatable)?.start()
            }
        }.start()
    }

    private fun richText(activity: Activity, item: JSONObject, target: TextView): CharSequence {
        val text = item.optString("text")
        val bytes = text.toByteArray(Charsets.UTF_8)
        val result = android.text.SpannableStringBuilder(text)
        val runs = item.optJSONArray("runs") ?: return result
        val markers = mutableListOf<Pair<Int, Int>>()
        for (index in 0 until runs.length()) {
            val run = runs.optJSONObject(index) ?: continue
            val startByte = run.optInt("start", 0) - 1
            val endByte = startByte + run.optInt("length", 0)
            if (startByte < 0 || endByte > bytes.size || endByte <= startByte) continue
            val start = String(bytes, 0, startByte, Charsets.UTF_8).length
            val length = String(bytes, startByte, endByte - startByte, Charsets.UTF_8).length
            if (length == 0 || start + length > result.length) continue
            val style = run.optString("style")
            when (style) {
                "marker" -> markers.add(start to start + length)
                "bold" -> result.setSpan(StyleSpan(Typeface.BOLD), start, start + length, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
                "italic" -> result.setSpan(StyleSpan(Typeface.ITALIC), start, start + length, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
                "underline" -> result.setSpan(UnderlineSpan(), start, start + length, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
                "strike" -> result.setSpan(StrikethroughSpan(), start, start + length, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
                "code" -> {
                    result.setSpan(TypefaceSpan("monospace"), start, start + length, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
                    result.setSpan(BackgroundColorSpan(0x33222222), start, start + length, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
                }
                "spoiler" -> {
                    result.setSpan(ForegroundColorSpan(Color.TRANSPARENT), start, start + length, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
                    result.setSpan(BackgroundColorSpan(0xFF4E5058.toInt()), start, start + length, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
                }
                "heading1", "heading2", "heading3" -> {
                    result.setSpan(StyleSpan(Typeface.BOLD), start, start + length, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
                    result.setSpan(RelativeSizeSpan(if (style == "heading1") 1.3f else if (style == "heading2") 1.15f else 1.05f), start, start + length, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
                }
                "quote" -> result.setSpan(ForegroundColorSpan(0xFFB5BAC1.toInt()), start, start + length, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
                "subtext" -> {
                    result.setSpan(ForegroundColorSpan(0xFFB5BAC1.toInt()), start, start + length, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
                    result.setSpan(RelativeSizeSpan(0.85f), start, start + length, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
                }
                "image" -> {
                    val address = run.optString("image")
                    val bitmap = images.get(address)
                    if (bitmap != null) {
                        val drawable = BitmapDrawable(activity.resources, bitmap).apply {
                            val size = dp(activity, 18)
                            setBounds(0, 0, size, size)
                        }
                        result.setSpan(ImageSpan(drawable, ImageSpan.ALIGN_BASELINE), start, start + length, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
                    } else {
                        loadImage(address) { target.post { target.text = richText(activity, item, target) } }
                    }
                }
            }
        }
        for ((start, end) in markers.sortedByDescending { it.first }) result.delete(start, end)
        return result
    }

    private fun video(activity: Activity, item: JSONObject): View {
        val width = dp(activity, item.optInt("width", 240))
        val height = dp(activity, item.optInt("height", 160))
        return VideoView(activity).apply {
            layoutParams = LinearLayout.LayoutParams(width, height)
            val address = item.optString("url")
            if (address.startsWith("https://")) {
                setVideoURI(Uri.parse(address))
                setOnPreparedListener {
                    it.isLooping = true
                    it.setVolume(0f, 0f)
                    start()
                }
            }
        }
    }

    @android.annotation.SuppressLint("SetJavaScriptEnabled")
    private fun web(activity: Activity, item: JSONObject): View {
        val height = dp(activity, item.optInt("height", 240))
        return android.webkit.WebView(activity).apply {
            layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, height)
            setBackgroundColor(Color.TRANSPARENT)
            settings.javaScriptEnabled = true
            settings.allowFileAccess = false
            settings.allowContentAccess = false
            settings.mediaPlaybackRequiresUserGesture = true
            clipToOutline = true
            outlineProvider = object : android.view.ViewOutlineProvider() {
                override fun getOutline(view: View, outline: android.graphics.Outline) {
                    outline.setRoundRect(0, 0, view.width, view.height, dp(activity, item.optInt("radius", 8)).toFloat())
                }
            }
            val html = item.optString("html")
            val address = item.optString("url")
            if (html.isNotEmpty()) {
                loadDataWithBaseURL(null, html, "text/html", "utf-8", null)
            } else if (address.startsWith("https://")) {
                loadUrl(address)
            }
        }
    }

    private val iconGlyphs = mapOf(
        "thumbs_up" to "👍", "thumbs_down" to "👎", "star" to "★", "chevron_right" to "›",
        "flag" to "⚑", "deny" to "⊘", "trash" to "🗑", "info" to "ⓘ", "link" to "🔗", "file" to "📎",
    )

    private fun icon(activity: Activity, item: JSONObject, palette: Palette): View {
        val name = item.optString("name")
        val size = dp(activity, item.optInt("size", 16) + 4)
        val tint = color(item.opt("color"), palette.muted, activity)
        val drawable = activity.resources.getIdentifier("ic_mana_$name", "drawable", activity.packageName)
        if (drawable != 0) {
            return ImageView(activity).apply {
                setImageResource(drawable)
                setColorFilter(tint)
                layoutParams = LinearLayout.LayoutParams(size, size)
            }
        }
        return TextView(activity).apply {
            text = iconGlyphs[name] ?: "•"
            setTextColor(tint)
            setTextSize(TypedValue.COMPLEX_UNIT_SP, item.optInt("size", 16).toFloat())
            gravity = Gravity.CENTER
        }
    }

    private fun group(rendered: Rendered, item: JSONObject, horizontal: Boolean): View {
        val activity = rendered.activity
        val spacing = dp(activity, item.optInt("spacing", if (horizontal) 10 else 4))
        val layout = LinearLayout(activity).apply {
            orientation = if (horizontal) LinearLayout.HORIZONTAL else LinearLayout.VERTICAL
            gravity = if (horizontal && item.optString("align") != "top") Gravity.CENTER_VERTICAL else Gravity.TOP
        }
        items(item.optJSONArray("items")).forEachIndexed { index, child ->
            val view = viewFor(rendered, child) ?: return@forEachIndexed
            val params = (view.layoutParams as? LinearLayout.LayoutParams)
                ?: LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT)
            if (horizontal && (child.optString("type") == "column" || child.optBoolean("grow"))) {
                params.width = 0
                params.weight = 1f
            }
            if (index > 0) {
                if (horizontal) params.marginStart = spacing else params.topMargin = spacing
            }
            layout.addView(view, params)
        }
        return layout
    }

    private fun buttons(rendered: Rendered, item: JSONObject, palette: Palette): View {
        val activity = rendered.activity
        val column = item.optString("direction") == "column"
        val layout = LinearLayout(activity).apply { orientation = if (column) LinearLayout.VERTICAL else LinearLayout.HORIZONTAL }
        items(item.optJSONArray("buttons")).forEachIndexed { index, spec ->
            val button = Button(activity).apply {
                text = spec.optString("label")
                isAllCaps = false
                setTextColor(Color.WHITE)
                setTextSize(TypedValue.COMPLEX_UNIT_SP, 15f)
                typeface = Typeface.DEFAULT_BOLD
                stateListAnimator = null
                val fill = when (spec.optString("style")) {
                    "primary" -> 0xFF5865F2.toInt()
                    "danger" -> 0xFFDA373C.toInt()
                    else -> palette.secondaryButton
                }
                background = rounded(fill, dp(activity, CORNER_DP).toFloat())
                isEnabled = !spec.optBoolean("disabled")
                alpha = if (isEnabled) 1f else DISABLED_ALPHA
                val action = spec.optString("action")
                setOnClickListener { if (action.isNotEmpty()) rendered.event(action, "", false) }
            }
            val params = if (column) {
                LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, dp(activity, 40))
            } else {
                LinearLayout.LayoutParams(0, dp(activity, 40), 1f)
            }
            if (index > 0) {
                if (column) params.topMargin = dp(activity, 8) else params.marginStart = dp(activity, 8)
            }
            layout.addView(button, params)
        }
        return layout
    }

    private fun labelledInput(rendered: Rendered, item: JSONObject, palette: Palette): View {
        val activity = rendered.activity
        val layout = LinearLayout(activity).apply { orientation = LinearLayout.VERTICAL }
        val field = EditText(activity).apply {
            hint = item.optString("placeholder")
            setTextColor(palette.primary)
            setHintTextColor(palette.muted)
            background = rounded(palette.surface, dp(activity, CORNER_DP).toFloat())
            setPadding(dp(activity, 12), dp(activity, 12), dp(activity, 12), dp(activity, 12))
            minHeight = dp(activity, item.optInt("height", 96))
            gravity = Gravity.TOP or Gravity.START
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 16f)
            filters = arrayOf(InputFilter.LengthFilter(MAXIMUM_INPUT))
        }
        track(rendered, field, item)
        val submit = Button(activity).apply {
            text = item.optString("submit_label")
            isAllCaps = false
            setTextColor(Color.WHITE)
            typeface = Typeface.DEFAULT_BOLD
            stateListAnimator = null
            background = rounded(0xFF5865F2.toInt(), dp(activity, CORNER_DP).toFloat())
            val action = item.optString("action")
            setOnClickListener {
                val value = field.text.toString().trim()
                if (value.isEmpty() || action.isEmpty()) return@setOnClickListener
                rendered.event(action, value, false)
                field.setText("")
            }
        }
        layout.addView(field, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        layout.addView(submit, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, dp(activity, 40)).apply { topMargin = dp(activity, 8) })
        return layout
    }

    private fun input(rendered: Rendered, item: JSONObject, palette: Palette): View {
        if (item.optString("submit_label").isNotEmpty()) return labelledInput(rendered, item, palette)
        val activity = rendered.activity
        val container = LinearLayout(activity).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.BOTTOM
            background = rounded(palette.surface, dp(activity, 20).toFloat())
            setPadding(dp(activity, 14), dp(activity, 4), dp(activity, 6), dp(activity, 6))
        }
        val text = EditText(activity).apply {
            hint = item.optString("placeholder")
            setTextColor(palette.primary)
            setHintTextColor(palette.muted)
            background = null
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 16f)
            filters = arrayOf(InputFilter.LengthFilter(MAXIMUM_INPUT))
        }
        track(rendered, text, item)
        val send = ImageButton(activity).apply {
            setImageResource(android.R.drawable.ic_menu_send)
            setColorFilter(Color.WHITE)
            background = rounded(0xFF5865F2.toInt(), dp(activity, 16).toFloat())
            val action = item.optString("action")
            setOnClickListener {
                val value = text.text.toString().trim()
                if (value.isEmpty() || action.isEmpty()) return@setOnClickListener
                rendered.event(action, value, false)
                text.setText("")
            }
        }
        container.addView(text, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
        if (item.optString("action").isNotEmpty()) container.addView(send, LinearLayout.LayoutParams(dp(activity, 32), dp(activity, 32)))
        return container
    }

    private fun card(activity: Activity, content: View, item: JSONObject, palette: Palette): View {
        val padding = dp(activity, item.optInt("padding", 12))
        return LinearLayout(activity).apply {
            orientation = LinearLayout.VERTICAL
            background = rounded(
                if (item.has("background")) color(item.opt("background"), palette.surface, activity) else Color.TRANSPARENT,
                dp(activity, item.optInt("radius", CORNER_DP)).toFloat(),
            ).apply {
                if (item.has("border")) setStroke(dp(activity, item.optInt("border_width", 1)), color(item.opt("border"), palette.muted, activity))
            }
            setPadding(padding, padding, padding, padding)
            addView(content)
        }
    }

    private fun color(value: Any?, fallback: Int, activity: Activity): Int = when (value) {
        is Number -> value.toLong().let { argb -> if (argb ushr 24 == 0L) (argb or 0xFF000000).toInt() else argb.toInt() }
        is String -> when {
            value == "muted" -> palette(activity).muted
            value == "primary" -> palette(activity).primary
            value == "link" -> 0xFF00A8FC.toInt()
            value == "positive" -> 0xFF23A55A.toInt()
            value == "danger" -> 0xFFF23F43.toInt()
            else -> runCatching { Color.parseColor(if (value.startsWith("#")) value else "#$value") }.getOrDefault(fallback)
        }
        else -> fallback
    }

    private fun palette(activity: Activity) = Palette(DiscordTheme.dark(activity))

    private fun rounded(fill: Int, radius: Float, topOnly: Boolean = false) = GradientDrawable().apply {
        setColor(fill)
        if (topOnly) cornerRadii = floatArrayOf(radius, radius, radius, radius, 0f, 0f, 0f, 0f) else cornerRadius = radius
    }

    private fun dp(activity: Activity, value: Int) = (value * activity.resources.displayMetrics.density).toInt()
}
