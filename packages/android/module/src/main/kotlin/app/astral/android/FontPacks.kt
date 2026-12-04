package app.astral.android

import android.content.res.AssetManager
import android.graphics.fonts.Font
import android.graphics.fonts.FontStyle
import io.github.libxposed.api.XposedInterface.ExceptionMode
import io.github.libxposed.api.XposedModule
import java.io.File
import java.util.Collections
import java.util.WeakHashMap

object FontPacks {
    private const val GG_SANS = "fonts/ggsans-"

    private val assetPaths = Collections.synchronizedMap(WeakHashMap<Font.Builder, String>())

    fun install(module: XposedModule) {
        val fromAsset = Font.Builder::class.java.getDeclaredConstructor(AssetManager::class.java, String::class.java)
        module.hook(fromAsset).setExceptionMode(ExceptionMode.PROTECTIVE).intercept { chain ->
            val result = chain.proceed()
            val builder = chain.thisObject as? Font.Builder
            val path = chain.getArg(1) as? String
            if (builder != null && path != null && path.startsWith(GG_SANS)) assetPaths[builder] = path
            result
        }
        val build = Font.Builder::class.java.getDeclaredMethod("build")
        module.hook(build).setExceptionMode(ExceptionMode.PROTECTIVE).intercept { chain ->
            replacement(assetPaths[chain.thisObject as? Font.Builder]) ?: chain.proceed()
        }
    }

    private fun replacement(path: String?): Font? {
        if (path == null) return null
        val fields = runCatching { Native.fontReplacement(path) }.getOrNull()?.split('\t') ?: return null
        if (fields.size < 4) return null
        val file = File(fields[1]).takeIf { fields[1].isNotEmpty() && it.isFile } ?: return null
        val weight = fields[2].toIntOrNull() ?: FontStyle.FONT_WEIGHT_NORMAL
        val slant = if (fields[3] == "1") FontStyle.FONT_SLANT_ITALIC else FontStyle.FONT_SLANT_UPRIGHT
        return runCatching { Font.Builder(file).setWeight(weight).setSlant(slant).build() }
            .onFailure { Log.warning("Failed to load font pack face $weight from ${file.name}: ${it.javaClass.simpleName}") }
            .getOrNull()
    }
}
