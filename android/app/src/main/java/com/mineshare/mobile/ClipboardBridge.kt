package com.mineshare.mobile

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.net.Uri
import android.os.Handler
import android.os.Looper
import org.json.JSONObject

class ClipboardBridge(
    private val context: Context,
    private val sendCommand: (JSONObject) -> Unit,
) {
    private val manager = context.getSystemService(ClipboardManager::class.java)
    private val mainHandler = Handler(Looper.getMainLooper())
    @Volatile
    private var lastAppliedText: String? = null
    @Volatile
    var pendingFileOffer: Pair<String, Long>? = null
    @Volatile
    var pasteFileOnArrival: Boolean = false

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
        pendingFileOffer = null
        pasteFileOnArrival = false
        if (text == lastAppliedText) return
        lastAppliedText = text
        mainHandler.post {
            runCatching {
                manager.setPrimaryClip(ClipData.newPlainText("MineShare", text))
            }
        }
    }

    /** Places a received image, video, or file URI onto Android's system clipboard for Ctrl+V paste. */
    fun applyUriFromPeer(uri: Uri, label: String, onApplied: (() -> Unit)? = null) {
        mainHandler.post {
            runCatching {
                manager.setPrimaryClip(ClipData.newUri(context.contentResolver, label, uri))
            }.onSuccess {
                onApplied?.invoke()
            }
        }
    }

    /**
     * Temporarily places [text] on the clipboard to paste non-ASCII / Thai text without echoing it
     * back to the paired PC, then restores the previous text clip after the target app finishes pasting.
     */
    fun pasteTransient(text: String, onReadyToPaste: () -> Unit) {
        mainHandler.post {
            val previous = currentText()
            lastAppliedText = text
            runCatching {
                manager.setPrimaryClip(ClipData.newPlainText("MineShareInput", text))
            }.onSuccess {
                onReadyToPaste()
                if (previous != null && previous != text) {
                    mainHandler.postDelayed({
                        if (currentText() == text) {
                            lastAppliedText = previous
                            runCatching { manager.setPrimaryClip(ClipData.newPlainText("MineShare", previous)) }
                        }
                    }, 180)
                }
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
