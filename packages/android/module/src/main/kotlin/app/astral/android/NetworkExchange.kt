package app.astral.android

object NetworkExchange {
    const val BLOCK = 1
    const val MARK_STAFF = 1 shl 1
    const val INTERCEPT = 1 shl 2
    const val PLAIN_GATEWAY = 1 shl 5
    const val OKHTTP_STAGES = BLOCK or MARK_STAFF or INTERCEPT
    private const val NO_EXCHANGE = 0L
    private val PASS = Decision(false, null, null, NO_EXCHANGE)

    class Plain(val method: String, val url: String, val status: Int, val headers: Array<String>, val body: ByteArray) {
        fun header(name: String): String? =
            headers.toList().chunked(2).firstOrNull { it.size == 2 && it[0].equals(name, ignoreCase = true) }?.get(1)
    }

    class Decision(val block: Boolean, val respond: Plain?, val request: Plain?, val exchange: Long)

    fun plan(method: String, url: String): Int = runCatching { Native.networkPlan(method, url) }.getOrDefault(0)

    fun needsExchange(flags: Int): Boolean = flags and (MARK_STAFF or INTERCEPT) != 0

    fun begin(method: String, url: String, headers: Array<String>, body: ByteArray, stages: Int = OKHTTP_STAGES): Decision =
        Native.networkBegin(method, url, headers, body, stages) ?: PASS

    fun finish(exchange: Long, status: Int, headers: Array<String>, body: ByteArray): Plain? {
        if (exchange == NO_EXCHANGE) return null
        return Native.networkFinish(exchange, status, headers, body)
    }

    fun abandon(exchange: Long) {
        if (exchange != NO_EXCHANGE) runCatching { Native.networkAbandon(exchange) }
    }
}
