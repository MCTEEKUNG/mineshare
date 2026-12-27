package com.mineshare.mobile

import android.content.ContentValues
import android.content.Context
import android.net.Uri
import android.os.Environment
import android.provider.MediaStore
import android.provider.OpenableColumns
import android.webkit.MimeTypeMap
import java.io.File

object FileTransferBridge {
    fun guessMimeType(displayName: String): String {
        val ext = displayName.substringAfterLast('.', "").lowercase()
        if (ext.isEmpty()) return "application/octet-stream"
        return MimeTypeMap.getSingleton().getMimeTypeFromExtension(ext) ?: "application/octet-stream"
    }

    fun saveToDownloads(context: Context, tempPath: String, displayName: String): String? {
        return saveMediaOrDownload(context, tempPath, displayName)?.toString()
    }

    /**
     * Saves incoming images into MediaStore.Images, videos into MediaStore.Video, and other files
     * into MediaStore.Downloads so Android chat apps (LINE, Messenger, Discord, X, WhatsApp, etc.)
     * can directly paste the returned content:// URI from the system clipboard.
     */
    fun saveMediaOrDownload(context: Context, tempPath: String, displayName: String): Uri? {
        val source = File(tempPath)
        if (!source.isFile) return null
        val mime = guessMimeType(displayName)
        val (collection, relativePath) = when {
            mime.startsWith("image/") -> MediaStore.Images.Media.EXTERNAL_CONTENT_URI to "${Environment.DIRECTORY_PICTURES}/MineShare"
            mime.startsWith("video/") -> MediaStore.Video.Media.EXTERNAL_CONTENT_URI to "${Environment.DIRECTORY_MOVIES}/MineShare"
            else -> MediaStore.Downloads.EXTERNAL_CONTENT_URI to "${Environment.DIRECTORY_DOWNLOADS}/MineShare"
        }
        val values = ContentValues().apply {
            put(MediaStore.MediaColumns.DISPLAY_NAME, displayName)
            put(MediaStore.MediaColumns.MIME_TYPE, mime)
            put(MediaStore.MediaColumns.RELATIVE_PATH, relativePath)
            put(MediaStore.MediaColumns.IS_PENDING, 1)
        }
        val resolver = context.contentResolver
        val uri = resolver.insert(collection, values) ?: return null
        return runCatching {
            resolver.openOutputStream(uri)?.use { out ->
                source.inputStream().use { input -> input.copyTo(out) }
            } ?: error("cannot open MediaStore output")
            values.clear()
            values.put(MediaStore.MediaColumns.IS_PENDING, 0)
            resolver.update(uri, values, null, null)
            source.delete()
            uri
        }.onFailure {
            resolver.delete(uri, null, null)
        }.getOrNull()
    }

    fun stageUriForUpload(context: Context, uri: Uri): File? {
        val resolver = context.contentResolver
        val name = resolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use { cursor ->
            if (cursor.moveToFirst()) cursor.getString(0) else null
        }?.replace(Regex("[/\\\\]"), "_") ?: "upload.bin"
        val outDir = File(context.cacheDir, "outgoing").apply { mkdirs() }
        val staged = File(outDir, "${System.currentTimeMillis()}_$name")
        return runCatching {
            resolver.openInputStream(uri)?.use { input ->
                staged.outputStream().use { output -> input.copyTo(output) }
            } ?: return null
            staged
        }.getOrNull()
    }
}
