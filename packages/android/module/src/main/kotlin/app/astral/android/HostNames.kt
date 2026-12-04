package app.astral.android

import android.content.pm.ApplicationInfo
import dalvik.system.DexFile
import java.io.File
import java.lang.reflect.Modifier

object HostNames {
    private const val CACHE = "files/astral/host-name-tables"
    private const val BREAK = "\u0000"
    private const val MINIMUM_SIZE = 8
    private val OBFUSCATED = Regex("^[a-z][a-z0-9]{0,2}\\.[a-z][a-z0-9]{0,2}$")
    private val KINDS = listOf(
        setOf("Networking.request", "Linking.openURL"),
        setOf("Networking", "Linking"),
        setOf("@http", "@timer"),
        setOf("url", "headers", "status"),
    )

    fun install(app: ApplicationInfo, loader: ClassLoader) {
        val tables = tables(app, loader)
        if (tables.isEmpty()) return Log.warning("Phoenix's host name tables were not found; astral cannot send host calls")
        val joined = tables.flatMapIndexed { index, table -> if (index == 0) table.toList() else listOf(BREAK) + table }
        val count = Native.installHostNames(joined.toTypedArray())
        Log.info("Resolved $count Phoenix host names from ${tables.size} table(s)")
    }

    private fun tables(app: ApplicationInfo, loader: ClassLoader): List<Array<String>> {
        val cache = File(app.dataDir, CACHE)
        val apk = File(app.sourceDir)
        val key = "${apk.lastModified()}-${apk.length()}"
        val cached = runCatching { cache.readText().split(' ') }.getOrNull()
        if (cached != null && cached.size >= 2 && cached[0] == key) {
            val tables = cached.drop(1).mapNotNull { location -> read(loader, location) }
            if (tables.size == cached.size - 1) return tables
        }
        val found = search(apk, loader)
        runCatching {
            cache.parentFile?.mkdirs()
            cache.writeText((listOf(key) + found.map { it.first }).joinToString(" "))
        }
        return found.map { it.second }
    }

    @Suppress("DEPRECATION")
    private fun search(apk: File, loader: ClassLoader): List<Pair<String, Array<String>>> {
        val found = linkedMapOf<Int, Pair<String, Array<String>>>()
        val dex = DexFile(apk)
        try {
            for (name in dex.entries()) {
                if (!OBFUSCATED.matches(name)) continue
                for ((location, table) in candidates(loader, name)) {
                    val kind = KINDS.indexOfFirst { anchors -> table.toSet().containsAll(anchors) }
                    if (kind >= 0 && kind !in found) found[kind] = location to table
                }
                if (found.size == KINDS.size) break
            }
        } finally {
            dex.close()
        }
        return found.toSortedMap().values.toList()
    }

    private fun candidates(loader: ClassLoader, name: String): List<Pair<String, Array<String>>> {
        val type = runCatching { Class.forName(name, false, loader) }.getOrNull() ?: return emptyList()
        return type.declaredFields
            .filter { Modifier.isStatic(it.modifiers) && it.type == Array<String>::class.java }
            .map { field -> "$name#${field.name}" }
            .mapNotNull { location -> read(loader, location)?.let { table -> location to table } }
    }

    @Suppress("UNCHECKED_CAST")
    private fun read(loader: ClassLoader, location: String): Array<String>? {
        val (name, fieldName) = location.split('#').takeIf { it.size == 2 } ?: return null
        val field = runCatching { Class.forName(name, true, loader).getDeclaredField(fieldName) }.getOrNull() ?: return null
        field.isAccessible = true
        val table = runCatching { field.get(null) as? Array<String?> }.getOrNull() ?: return null
        return table.takeIf { it.size >= MINIMUM_SIZE }?.map { name -> name.orEmpty() }?.toTypedArray()
    }
}
