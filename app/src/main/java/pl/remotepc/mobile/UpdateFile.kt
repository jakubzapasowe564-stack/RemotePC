package pl.remotepc.mobile

import android.content.ContentProvider
import android.content.ContentValues
import android.content.Context
import android.database.Cursor
import android.database.MatrixCursor
import android.net.Uri
import android.os.ParcelFileDescriptor
import android.provider.OpenableColumns
import java.io.File
import java.io.FileNotFoundException

class UpdateFile : ContentProvider() {
    override fun onCreate() = true

    override fun getType(uri: Uri): String? = MIME.takeIf { uri == URI }

    @Throws(FileNotFoundException::class)
    override fun openFile(uri: Uri, mode: String): ParcelFileDescriptor {
        val owner = context ?: throw FileNotFoundException()
        if (uri != URI || mode != "r") throw FileNotFoundException()
        return ParcelFileDescriptor.open(file(owner), ParcelFileDescriptor.MODE_READ_ONLY)
    }

    override fun query(
        uri: Uri,
        projection: Array<out String>?,
        selection: String?,
        selectionArgs: Array<out String>?,
        sortOrder: String?,
    ): Cursor? {
        val owner = context ?: return null
        if (uri != URI) return null
        val columns = projection ?: arrayOf(OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE)
        return MatrixCursor(columns).apply {
            val row = newRow()
            for (column in columns) {
                row.add(
                    when (column) {
                        OpenableColumns.SIZE -> file(owner).length()
                        OpenableColumns.DISPLAY_NAME -> "RemotePC.apk"
                        else -> null
                    },
                )
            }
        }
    }

    override fun delete(uri: Uri, selection: String?, selectionArgs: Array<out String>?): Int =
        throw UnsupportedOperationException()

    override fun update(
        uri: Uri,
        values: ContentValues?,
        selection: String?,
        selectionArgs: Array<out String>?,
    ): Int = throw UnsupportedOperationException()

    override fun insert(uri: Uri, values: ContentValues?): Uri =
        throw UnsupportedOperationException()

    companion object {
        @JvmField
        val URI: Uri = Uri.parse("content://pl.remotepc.mobile.updates/update.apk")
        const val MIME = "application/vnd.android.package-archive"

        @JvmStatic
        fun file(context: Context): File = File(context.cacheDir, "verified-release.apk")
    }
}
