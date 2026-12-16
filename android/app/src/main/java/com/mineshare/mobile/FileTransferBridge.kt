package com.mineshare.mobile

import android.content.ContentValues
import android.content.Context
import android.net.Uri
import android.os.Environment
import android.provider.MediaStore
import android.provider.OpenableColumns
import java.io.File

object FileTransferBridge {
    fun saveToDownloads(context: Context, tempPath: String, displayName: String): String? {
        val source = File(tempPath)
        if (!source.isFile) return null
        val values = ContentValues().apply {
            put(MediaStore.Downloads.DISPLAY_NAME, displayName)
            put(MediaStore.Downloads.RELATIVE_PATH, "${Environment.DIRECTORY_DOWNLOADS}/MineShare")
            put(MediaStore.Downloads.IS_PENDING, 1)
        }
        val resolver = context.contentResolver
        val uri = resolver.insert(MediaStore.Downloads.EXTERNAL_CONTENT_URI, values) ?: return null
        return runCatching {
            resolver.openOutputStream(uri)?.use { out ->
                source.inputStream().use { input -> input.copyTo(out) }
            } ?: error("cannot open MediaStore output")
            values.clear()
            values.put(MediaStore.Downloads.IS_PENDING, 0)
            resolver.update(uri, values, null, null)
            source.delete()
            uri.toString()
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
