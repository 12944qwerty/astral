package app.astral.android

import android.app.ActivityManager
import android.app.ApplicationExitInfo
import android.content.Context
import android.os.Build
import java.util.concurrent.atomic.AtomicBoolean

object ExitDiagnostics {
    private const val DISCORD_PACKAGE = "com.discord"
    private const val MAXIMUM_EXITS = 20
    private const val MAXIMUM_TRACE_BYTES = 8192
    private val recorded = AtomicBoolean(false)

    private const val MINIMUM_TOMBSTONE_TEXT = 6
    private const val MAXIMUM_TOMBSTONE_LINES = 40

    private fun anrTrace(exit: ApplicationExitInfo): String =
        runCatching { exit.traceInputStream?.use { input -> input.readNBytes(MAXIMUM_TRACE_BYTES).toString(Charsets.UTF_8) } }
            .getOrNull().orEmpty()

    private fun tombstoneText(exit: ApplicationExitInfo): String {
        val bytes = runCatching { exit.traceInputStream?.use { input -> input.readNBytes(MAXIMUM_TRACE_BYTES * 4) } }.getOrNull() ?: return ""
        val lines = mutableListOf<String>()
        val run = StringBuilder()
        for (byte in bytes) {
            val character = byte.toInt() and 0xFF
            if (character in 0x20..0x7E) {
                run.append(character.toChar())
                continue
            }
            if (run.length >= MINIMUM_TOMBSTONE_TEXT) lines.add(run.toString())
            run.setLength(0)
            if (lines.size >= MAXIMUM_TOMBSTONE_LINES) break
        }
        return lines.joinToString("\n").take(MAXIMUM_TRACE_BYTES)
    }

    private fun trace(exit: ApplicationExitInfo): String = when (exit.reason) {
        ApplicationExitInfo.REASON_ANR -> anrTrace(exit)
        ApplicationExitInfo.REASON_CRASH_NATIVE -> tombstoneText(exit)
        else -> Native.takeJavaCrash(exit.timestamp).orEmpty()
    }

    fun record(context: Context) {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.R || !recorded.compareAndSet(false, true)) return
        val manager = context.getSystemService(ActivityManager::class.java) ?: return
        val exits = runCatching { manager.getHistoricalProcessExitReasons(DISCORD_PACKAGE, 0, MAXIMUM_EXITS) }
            .onFailure { Log.error("Failed to read Discord's exit history", it) }
            .getOrNull().orEmpty()
        for (exit in exits) {
            val kind = when (exit.reason) {
                ApplicationExitInfo.REASON_CRASH, ApplicationExitInfo.REASON_CRASH_NATIVE -> "crash"
                ApplicationExitInfo.REASON_ANR -> "hang"
                else -> continue
            }
            Native.recordExitReport(kind, exit.timestamp / 1000, exit.reason, exit.description.orEmpty(), trace(exit))
        }
    }
}
