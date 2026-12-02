package app.astral.android

import android.app.Activity
import android.content.ContentValues
import android.content.Intent
import android.net.Uri
import android.os.Environment
import android.provider.MediaStore
import java.net.HttpURLConnection
import java.net.URL

object MediaEditor {
    private const val MAX_BYTES = 32 * 1024 * 1024
    private const val TIMEOUT_MS = 15_000

    fun saveAndEdit(activity: Activity, address: String): Boolean {
        if (!address.startsWith("https://")) return false
        val (bytes, type) = download(address) ?: return false
        val uri = store(activity, bytes, type) ?: return false
        val edit = Intent(Intent.ACTION_EDIT)
            .setDataAndType(uri, type)
            .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_WRITE_URI_PERMISSION)
        activity.runOnUiThread {
            runCatching { activity.startActivity(Intent.createChooser(edit, null)) }
                .onFailure { Log.error("Failed to open the image editor for $uri", it) }
        }
        return true
    }

    private fun download(address: String): Pair<ByteArray, String>? = runCatching {
        val connection = URL(address).openConnection() as HttpURLConnection
        connection.connectTimeout = TIMEOUT_MS
        connection.readTimeout = TIMEOUT_MS
        try {
            if (connection.responseCode !in 200..299) return@runCatching null
            val type = connection.contentType?.substringBefore(';')?.takeIf { it.startsWith("image/") } ?: "image/png"
            val bytes = connection.inputStream.use(::readBounded)
            if (bytes.size > MAX_BYTES) null else bytes to type
        } finally {
            connection.disconnect()
        }
    }.onFailure { Log.error("Failed to download the image to edit from $address", it) }.getOrNull()

    private fun readBounded(input: java.io.InputStream): ByteArray {
        val output = java.io.ByteArrayOutputStream()
        val buffer = ByteArray(64 * 1024)
        while (output.size() <= MAX_BYTES) {
            val read = input.read(buffer)
            if (read < 0) break
            output.write(buffer, 0, read)
        }
        return output.toByteArray()
    }

    private fun store(activity: Activity, bytes: ByteArray, type: String): Uri? = runCatching {
        val extension = type.substringAfter('/').substringBefore('+')
        val values = ContentValues().apply {
            put(MediaStore.Images.Media.DISPLAY_NAME, "astral-${System.currentTimeMillis()}.$extension")
            put(MediaStore.Images.Media.MIME_TYPE, type)
            put(MediaStore.Images.Media.RELATIVE_PATH, "${Environment.DIRECTORY_PICTURES}/Discord")
        }
        val resolver = activity.contentResolver
        val uri = resolver.insert(MediaStore.Images.Media.EXTERNAL_CONTENT_URI, values) ?: return@runCatching null
        resolver.openOutputStream(uri)?.use { it.write(bytes) } ?: return@runCatching null
        uri
    }.onFailure { Log.error("Failed to save the image to edit", it) }.getOrNull()
}
