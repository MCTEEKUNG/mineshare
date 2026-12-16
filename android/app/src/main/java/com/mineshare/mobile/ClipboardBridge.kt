package com.mineshare.mobile

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.os.Handler
import android.os.Looper
import org.json.JSONObject

class ClipboardBridge(
    context: Context,
    private val sendCommand: (JSONObject) -> Unit,
) {
    private val manager = context.getSystemService(ClipboardManager::class.java)
    private val mainHandler = Handler(Looper.getMainLooper())
    @Volatile
    private var lastAppliedText: String? = null

    private val listener = ClipboardManager.OnPrimaryClipChangedListener {
        val text = currentText() ?: return@OnPrimaryClipChangedListener
        if (text == lastAppliedText) return@OnPrimaryClipChangedListener
        lastAppliedText = text
        if (text.toByteArray(Charsets.UTF_8).size <= 60 * 1024) {
            sendCommand(JSONObject().put("type", "clipboard_text").put("text", text))
        }
    }

    fun start() {
        mainHandler.post { runCatching { manager.addPrimaryClipChangedListener(listener) } }
    }

    fun stop() {
        mainHandler.post { runCatching { manager.removePrimaryClipChangedListener(listener) } }
    }

    fun applyFromPeer(text: String) {
        if (text == lastAppliedText) return
        lastAppliedText = text
        mainHandler.post {
            runCatching {
                manager.setPrimaryClip(ClipData.newPlainText("MineShare", text))
            }
        }
    }

    fun pushLocalNow(): Boolean {
        val text = currentText() ?: return false
        if (text.toByteArray(Charsets.UTF_8).size > 60 * 1024) return false
        lastAppliedText = text
        sendCommand(JSONObject().put("type", "clipboard_text").put("text", text))
        return true
    }

    private fun currentText(): String? = runCatching {
        val clip = manager.primaryClip ?: return@runCatching null
        if (clip.itemCount == 0) return@runCatching null
        clip.getItemAt(0).text?.toString()?.takeIf { it.isNotEmpty() }
    }.getOrNull()
}
