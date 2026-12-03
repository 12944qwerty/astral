package app.astral.android

import java.io.File

object JavaCrashTrace {
    private const val FILE_NAME = "files/astral/java-crash.txt"
    private const val MAXIMUM_TRACE_CHARS = 8192
    private const val MATCH_WINDOW_MS = 60_000L

    @Volatile private var file: File? = null

    fun install(dataDirectory: String) {
        val target = File(dataDirectory, FILE_NAME)
        file = target
        val previous = Thread.getDefaultUncaughtExceptionHandler()
        Thread.setDefaultUncaughtExceptionHandler { thread, error ->
            runCatching {
                target.parentFile?.mkdirs()
                val trace = "${thread.name}: ${error.stackTraceToString()}".take(MAXIMUM_TRACE_CHARS)
                target.writeText("${System.currentTimeMillis()}\n$trace")
            }
            previous?.uncaughtException(thread, error)
        }
    }

    fun take(exitTimestampMs: Long): String {
        val target = file ?: return ""
        if (!target.isFile) return ""
        val text = runCatching { target.readText() }.getOrDefault("")
        val written = text.substringBefore('\n').toLongOrNull() ?: return ""
        if (kotlin.math.abs(written - exitTimestampMs) > MATCH_WINDOW_MS) return ""
        target.delete()
        return text.substringAfter('\n')
    }
}
