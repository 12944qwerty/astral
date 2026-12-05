package app.astral.android

import android.content.ContentUris
import android.content.ContentValues
import android.content.Context
import android.os.Build
import android.os.Environment
import android.provider.MediaStore

object SavedMediaAlbum {
    private const val RECENT_WINDOW_SECONDS = 15L
    private const val FIRST_LOOK_MS = 600L
    private const val LOOK_INTERVAL_MS = 500L
    private const val LOOKS = 12
    private const val MILLIS_PER_SECOND = 1000L

    private data class SavedItem(val id: Long, val relativePath: String, val video: Boolean)

    fun file(context: Context, album: String, sinceMs: Long) {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.Q) return
        Thread.sleep(FIRST_LOOK_MS)
        repeat(LOOKS) {
            val item = newestSavedItem(context, sinceMs)
            if (item != null && move(context, item, album)) return
            Thread.sleep(LOOK_INTERVAL_MS)
        }
        Log.warning("Failed to file saved media into album $album: found no newly saved item")
    }

    private fun newestSavedItem(context: Context, sinceMs: Long): SavedItem? {
        val earliest = sinceMs / MILLIS_PER_SECOND - RECENT_WINDOW_SECONDS
        val projection = arrayOf(MediaStore.MediaColumns._ID, MediaStore.MediaColumns.RELATIVE_PATH, MediaStore.Files.FileColumns.MEDIA_TYPE)
        val selection = "${MediaStore.MediaColumns.DATE_ADDED} >= ? AND ${MediaStore.MediaColumns.OWNER_PACKAGE_NAME} = ? AND " +
            "${MediaStore.Files.FileColumns.MEDIA_TYPE} IN (${MediaStore.Files.FileColumns.MEDIA_TYPE_IMAGE}, ${MediaStore.Files.FileColumns.MEDIA_TYPE_VIDEO})"
        val arguments = arrayOf(earliest.toString(), context.packageName)
        val order = "${MediaStore.MediaColumns.DATE_ADDED} DESC"
        return runCatching {
            context.contentResolver.query(files(), projection, selection, arguments, order)?.use { cursor ->
                if (!cursor.moveToFirst()) return@use null
                SavedItem(cursor.getLong(0), cursor.getString(1).orEmpty(), cursor.getInt(2) == MediaStore.Files.FileColumns.MEDIA_TYPE_VIDEO)
            }
        }.onFailure { Log.error("Failed to find media saved since $sinceMs", it) }.getOrNull()
    }

    private fun move(context: Context, item: SavedItem, album: String): Boolean {
        val root = if (item.video) Environment.DIRECTORY_MOVIES else Environment.DIRECTORY_PICTURES
        val target = "$root/$album/"
        if (item.relativePath == target) return true
        val values = ContentValues().apply { put(MediaStore.MediaColumns.RELATIVE_PATH, target) }
        val uri = ContentUris.withAppendedId(collection(item.video), item.id)
        return runCatching { context.contentResolver.update(uri, values, null, null) > 0 }
            .onFailure { Log.error("Failed to move saved media ${item.id} into album $album", it) }
            .getOrDefault(false)
    }

    private fun files() = MediaStore.Files.getContentUri(MediaStore.VOLUME_EXTERNAL)

    private fun collection(video: Boolean) = if (video) {
        MediaStore.Video.Media.getContentUri(MediaStore.VOLUME_EXTERNAL)
    } else {
        MediaStore.Images.Media.getContentUri(MediaStore.VOLUME_EXTERNAL)
    }
}
