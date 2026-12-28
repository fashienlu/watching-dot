package dev.watchingdot.wd_android

import android.content.*
import android.database.Cursor
import android.database.MatrixCursor
import android.net.Uri
import android.os.Handler
import android.os.Looper
import android.os.ParcelFileDescriptor
import android.provider.OpenableColumns
import java.io.FileNotFoundException
import java.util.UUID

/** One expiring image in memory. Android grants only the exact clipboard URI to a reader. */
class WdClipboardProvider : ContentProvider() {
    private class Image(val uri: Uri, val mime: String, val bytes: ByteArray, val expiry: Long, val epoch: Long)
    companion object {
        @Volatile private var image: Image? = null

        internal fun clear(c: Context) {
            val old = image ?: return
            image = null
            runCatching { c.revokeUriPermission(old.uri, Intent.FLAG_GRANT_READ_URI_PERMISSION) }
        }

        internal fun publish(c: Context, mime: String, bytes: ByteArray, expiry: Long): Uri {
            clear(c)
            val uri = Uri.Builder().scheme("content").authority(c.packageName + ".wdclipboard")
                .appendPath(UUID.randomUUID().toString()).build()
            val app = c.applicationContext
            val ttl = (expiry - System.currentTimeMillis() / 1000).coerceIn(1L, 600L)
            image = Image(uri, mime, bytes, expiry, WdPower.ticket(c))
            Handler(Looper.getMainLooper()).postDelayed({ if (image?.uri == uri) clear(app) }, ttl * 1000)
            return uri
        }
    }

    private fun current(uri: Uri) = image?.takeIf {
        it.uri == uri && it.expiry > System.currentTimeMillis() / 1000 &&
            runCatching { WdPower.requireCurrent(checkNotNull(context), it.epoch) }.isSuccess
    }
    override fun onCreate() = true
    override fun getType(uri: Uri) = current(uri)?.mime
    override fun openFile(uri: Uri, mode: String): ParcelFileDescriptor {
        val item = current(uri)?.takeIf { mode == "r" } ?: throw FileNotFoundException()
        return openPipeHelper(uri, item.mime, null, item.bytes) { output, _, _, _, bytes ->
            runCatching {
                ParcelFileDescriptor.AutoCloseOutputStream(output).use { stream ->
                    if (current(uri) === item) stream.write(bytes)
                }
            }
        }
    }
    override fun query(uri: Uri, projection: Array<out String>?, selection: String?,
                       selectionArgs: Array<out String>?, sortOrder: String?): Cursor? {
        val item = current(uri) ?: return null
        val fields = listOf(OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE)
            .filter { projection == null || it in projection }
        return MatrixCursor(fields.toTypedArray()).apply {
            val row = newRow()
            for (column in fields) row.add(if (column == OpenableColumns.SIZE) item.bytes.size
                                           else "WD." + item.mime.substringAfter('/'))
        }
    }
    override fun delete(uri: Uri, selection: String?, selectionArgs: Array<out String>?) = 0
    override fun insert(uri: Uri, values: ContentValues?): Uri? = null
    override fun update(uri: Uri, values: ContentValues?, selection: String?, selectionArgs: Array<out String>?) = 0
}
