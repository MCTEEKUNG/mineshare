package com.mineshare.mobile

import android.accessibilityservice.AccessibilityService
import android.accessibilityservice.GestureDescription
import android.content.res.Configuration
import android.graphics.Path
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.view.Gravity
import android.view.Choreographer
import android.view.KeyEvent
import android.view.View
import android.view.WindowManager
import android.view.accessibility.AccessibilityEvent
import android.widget.FrameLayout
import org.json.JSONObject

/** Explicitly enabled by the phone owner; only authenticated native sessions reach accept(). */
class MineShareAccessibility : AccessibilityService(), PhoneInputController {
    companion object { @Volatile var instance: MineShareAccessibility? = null }
    override val backend: InputBackend = InputBackend.ACCESSIBILITY
    override val isReady: Boolean get() = instance != null
    private val handler = Handler(Looper.getMainLooper())
    private lateinit var windows: WindowManager
    private lateinit var cursorOverlay: CursorOverlayController
    private var options = PointerOptions()
    private var visualX = 0f
    private var visualY = 0f
    private var framePending = false
    private var framePostedAt = 0L
    private var lastFrame = 0L
    private val moveLock = Any()
    private var pendingMoveDx = 0f
    private var pendingMoveDy = 0f
    private var moveScheduled = false
    private val flushMoveRunnable = Runnable { drainPendingMove() }

    private fun drainPendingMove() {
        val dx: Float
        val dy: Float
        synchronized(moveLock) {
            dx = pendingMoveDx
            dy = pendingMoveDy
            pendingMoveDx = 0f
            pendingMoveDy = 0f
            moveScheduled = false
        }
        if (!controlled || (dx == 0f && dy == 0f)) return
        applyMoveDelta(dx * options.sensitivity, dy * options.sensitivity)
    }

    private fun applyMoveDelta(sdx: Float, sdy: Float) {
        val nextX = x + sdx
        val nextY = y + sdy
        x = nextX.coerceIn(0f, width - 1f)
        y = nextY.coerceIn(0f, height - 1f)
        showCursor()
        if (down) {
            dragPoints.add(PointerPoint(x, y))
            dirty = true
            continueDrag()
        }
        val pastGrace = android.os.SystemClock.uptimeMillis() - controlStartedAt >= 180L
        val pushed = when (returnEdge) {
            "left" -> if (nextX < 0f) -nextX else 0f
            "right" -> if (nextX > width - 1f) nextX - (width - 1f) else 0f
            "top" -> if (nextY < 0f) -nextY else 0f
            "bottom" -> if (nextY > height - 1f) nextY - (height - 1f) else 0f
            else -> 0f
        }
        if (pushed > 0f && pastGrace && !down) {
            edgeOvershoot += pushed
        } else {
            edgeOvershoot = 0f
        }
        if (!down && pastGrace && edgeOvershoot >= 48f) {
            android.util.Log.i("MineShareInput", "return_edge=$returnEdge position=$x,$y overshoot=$edgeOvershoot")
            edgeOvershoot = 0f
            BridgeState.command("release_input")
            release()
        }
    }
    private val scrollMotion = ScrollMotion()
    private val dragPoints = DragMotion()
    private var gestureGeneration = 0L
    private val cursorFrame = object : Choreographer.FrameCallback {
        override fun doFrame(frameTimeNanos: Long) {
            framePending = false
            if (!controlled) return
            val elapsed = if (lastFrame == 0L) 1f / 60 else (frameTimeNanos - lastFrame) / 1_000_000_000f
            lastFrame = frameTimeNanos
            visualX = smoothPointer(visualX, x, elapsed, options.motionSmoothing)
            visualY = smoothPointer(visualY, y, elapsed, options.motionSmoothing)
            renderCursor()
            if (visualX != x || visualY != y) showCursor()
        }
    }
    private var width = 1
    private var height = 1
    private var x = 0f
    private var y = 0f
    private var controlled = false
    private var controlStartedAt = 0L
    private var edgeOvershoot = 0f
    private var flipLanguage = false
    private var down = false
    private var stroke: GestureDescription.StrokeDescription? = null
    private var dispatching = false
    private var sentX = 0f
    private var sentY = 0f
    private var dirty = false
    private var meta = 0
    private val heldKeys = mutableSetOf<Int>()
    private val shortcuts = PhoneShortcuts()
    private var shortcutGeneration = 0L
    private val peerSides = mutableMapOf<String, String>()
    private var returnEdge = "left"
    private lateinit var search: AppSearchOverlay
    private val cursorHealth = object : Runnable {
        override fun run() {
            if (controlled) {
                val now = android.os.SystemClock.uptimeMillis()
                if (framePending && now - framePostedAt > 250) {
                    android.util.Log.w("MineShareInput", "cursor frame request stalled ${now - framePostedAt} ms; reposting")
                    Choreographer.getInstance().removeFrameCallback(cursorFrame)
                    framePending = false
                }
                // Attach directly: the window must not depend on a frame callback arriving.
                if (::cursorOverlay.isInitialized && !cursorOverlay.isAttached) {
                    cursorOverlay.detachImmediate()
                    renderCursor()
                }
                showCursor()
            }
            handler.postDelayed(this, 500)
        }
    }

    override fun onServiceConnected() {
        instance = this
        windows = getSystemService(WindowManager::class.java)
        cursorOverlay = CursorOverlayController(this, windows, WindowManager.LayoutParams.TYPE_ACCESSIBILITY_OVERLAY)
        search = AppSearchOverlay(this, ::rebuildCursor)
        PointerPreferences.initialize(this)
        options = PointerPreferences.state.value
        cursorOverlay.updateOptions(options)
        peerSides.putAll(BridgeState.peerSides)
        refreshBounds()
        handler.post(cursorHealth)
        if (BridgeState.service?.isShizukuReady() != true) {
            BridgeState.state.value.peers.firstOrNull { it.inputActive && it.connected }?.let {
                accept(JSONObject().put("kind", "take_control").put("device_id", it.id))
            }
        }
        BridgeState.refreshInputState(accessibility = true)
    }

    override fun updatePointerOptions(value: PointerOptions) {
        handler.post {
            options = value.normalized()
            if (::cursorOverlay.isInitialized) cursorOverlay.updateOptions(options)
            showCursor()
        }
    }

    fun shutdownForBankingMode() {
        handler.post {
            releaseNow()
            if (::cursorOverlay.isInitialized) cursorOverlay.detachImmediate()
            runCatching { disableSelf() }
        }
    }

    fun openAppSearch() = handler.post { search.show() }

    override fun refreshBounds() {
        handler.post {
            val bounds = windows.maximumWindowMetrics.bounds
            val changed = width != bounds.width() || height != bounds.height()
            if (controlled && changed) endContact()
            val horizontal = if (width > 1) x / (width - 1) else 0.5f
            val vertical = if (height > 1) y / (height - 1) else 0.5f
            width = bounds.width()
            height = bounds.height()
            x = (horizontal * (width - 1)).coerceIn(0f, (width - 1).toFloat())
            y = (vertical * (height - 1)).coerceIn(0f, (height - 1).toFloat())
            visualX = x; visualY = y
            if (::search.isInitialized) search.resize()
            showCursor()
            BridgeState.command("display") { put("width", width).put("height", height) }
        }
    }

    override fun onConfigurationChanged(newConfig: Configuration) {
        super.onConfigurationChanged(newConfig)
        refreshBounds()
    }

    override fun acceptMove(dx: Float, dy: Float) {
        val shouldPost: Boolean
        synchronized(moveLock) {
            pendingMoveDx += dx
            pendingMoveDy += dy
            shouldPost = !moveScheduled
            if (shouldPost) moveScheduled = true
        }
        if (shouldPost) handler.post(flushMoveRunnable)
    }

    override fun accept(event: JSONObject) {
        handler.post {
            drainPendingMove()
        when (event.optString("kind")) {
            "peer_side" -> peerSides[event.optString("device_id")] = event.optString("side", event.optString("peer_side", "left")).lowercase()
            "take_control" -> {
                android.util.Log.i("MineShareInput", "take_control peer=${event.optString("device_id")}")
                if (controlled) { endContact(); releaseKeys(); search.dismiss(); shortcuts.reset() }
                controlled = true
                controlStartedAt = android.os.SystemClock.uptimeMillis()
                edgeOvershoot = 0f
                returnEdge = peerSides[event.optString("device_id")] ?: "left"
                val entryX = when (returnEdge) { "left" -> 12.0; "right" -> width - 13.0; else -> width / 2.0 }
                val entryY = when (returnEdge) { "top" -> 12.0; "bottom" -> height - 13.0; else -> height / 2.0 }
                x = event.optDouble("x", entryX).toFloat().coerceIn(0f, width - 1f)
                y = event.optDouble("y", entryY).toFloat().coerceIn(0f, height - 1f)
                visualX = x; visualY = y; lastFrame = 0L
                renderCursor()
                showCursor()
            }
            "release" -> { android.util.Log.i("MineShareInput", "release peer=${event.optString("device_id")}"); release() }
            "move" -> if (controlled) {
                applyMoveDelta(
                    event.optDouble("dx").toFloat() * options.sensitivity,
                    event.optDouble("dy").toFloat() * options.sensitivity,
                )
            }
            "button" -> if (controlled) button(event.optString("button"), event.optBoolean("down"))
            "scroll" -> if (controlled && !down) {
                val hSign = if (options.invertScrollX) -1f else 1f
                val vSign = if (options.invertScrollY) -1f else 1f
                val dx = event.optDouble("dx").toFloat() * hSign
                val dy = event.optDouble("dy").toFloat() * vSign
                scrollMotion.add(dx, dy, options, width, height)
                continueScroll()
            }
            "text" -> if (controlled) {
                val raw = event.optString("text")
                val text = if (flipLanguage) ThaiKedmanee.flip(raw) else raw
                if (!search.text(text)) {
                    inputMethod?.currentInputConnection?.commitText(text, 1, null)
                }
            }
            "key" -> if (controlled) key(event.optInt("code"), event.optBoolean("down"))
            "touchpad" -> if (controlled) handleTouchpadAction(event.optString("action"))
        }
    }
    }

    private fun handleTouchpadAction(action: String) {
        when (action) {
            "recents" -> { search.arm(); performGlobalAction(GLOBAL_ACTION_RECENTS) }
            "home" -> performGlobalAction(GLOBAL_ACTION_HOME)
            "back" -> performGlobalAction(GLOBAL_ACTION_BACK)
            "notifications" -> performGlobalAction(GLOBAL_ACTION_NOTIFICATIONS)
            "switch_app" -> {
                val generation = ++shortcutGeneration
                if (performGlobalAction(GLOBAL_ACTION_RECENTS)) handler.postDelayed({
                    if (controlled && shortcutGeneration == generation) performGlobalAction(GLOBAL_ACTION_RECENTS)
                }, 180)
            }
        }
    }

    fun triggerPaste() {
        handler.post {
            if (controlled) {
                val now = android.os.SystemClock.uptimeMillis()
                inputMethod?.currentInputConnection?.sendKeyEvent(KeyEvent(now, now, KeyEvent.ACTION_DOWN, KeyEvent.KEYCODE_PASTE, 0, 0))
                inputMethod?.currentInputConnection?.sendKeyEvent(KeyEvent(now, now, KeyEvent.ACTION_UP, KeyEvent.KEYCODE_PASTE, 0, 0))
            }
        }
    }

    private fun button(button: String, pressed: Boolean) {
        if (pressed) search.disarmOnPointer()
        when (button.lowercase()) {
            "right" -> if (!pressed) performGlobalAction(GLOBAL_ACTION_BACK)
            "middle" -> if (!pressed) performGlobalAction(GLOBAL_ACTION_HOME)
            "x1" -> if (!pressed) performGlobalAction(GLOBAL_ACTION_RECENTS)
            "left" -> {
                if (down == pressed) return
                down = pressed
                visualX = x; visualY = y
                showCursor()
                if (pressed) { dragPoints.clear(); dragPoints.add(PointerPoint(x, y)) }
                dirty = true
                continueDrag()
            }
        }
    }

    private fun continueDrag() {
        if (dispatching || !dirty) return
        dirty = false
        val previous = stroke
        if (previous == null && !down && dragPoints.isEmpty) { continueScroll(); return }
        val points = dragPoints.drain()
        val path = Path().apply {
            val start = if (previous == null) points.firstOrNull() ?: PointerPoint(x, y) else PointerPoint(sentX, sentY)
            moveTo(start.x, start.y)
            for (point in points) lineTo(point.x, point.y)
            lineTo(x, y)
        }
        val next = previous?.continueStroke(path, 0, options.dragDuration, down)
            ?: GestureDescription.StrokeDescription(path, 0, options.dragDuration, down)
        sentX = x
        sentY = y
        stroke = if (down) next else null
        dispatch(next)
    }

    private fun continueScroll() {
        if (dispatching || down || stroke != null || !controlled || width < 16 || height < 16) return
        val delta = scrollMotion.take(width - 8, height - 8) ?: return
        val startX = if (delta.x >= 0) x.coerceIn(4f, width - 5f - delta.x) else x.coerceIn(4f - delta.x, width - 5f)
        val startY = if (delta.y >= 0) y.coerceIn(4f, height - 5f - delta.y) else y.coerceIn(4f - delta.y, height - 5f)
        val path = Path().apply { moveTo(startX, startY); lineTo(startX + delta.x, startY + delta.y) }
        dispatch(GestureDescription.StrokeDescription(path, 0, options.scrollDuration))
    }

    private fun dispatch(next: GestureDescription.StrokeDescription) {
        dispatching = true
        val generation = gestureGeneration
        val accepted = dispatchGesture(GestureDescription.Builder().addStroke(next).build(),
            object : GestureResultCallback() {
                override fun onCompleted(gesture: GestureDescription?) {
                    if (generation != gestureGeneration) return
                    dispatching = false
                    if (down || stroke != null || dirty) continueDrag()
                    continueScroll()
                }
                override fun onCancelled(gesture: GestureDescription?) {
                    if (generation != gestureGeneration) return
                    dispatching = false
                    stroke = null
                    down = false
                    dirty = false
                    dragPoints.clear()
                    scrollMotion.clear()
                }
            }, handler)
        if (!accepted) { dispatching = false; stroke = null; down = false; dirty = false; dragPoints.clear(); scrollMotion.clear() }
    }

    private fun key(scan: Int, pressed: Boolean) {
        if (search.key(scan, pressed)) return
        val shortcut = shortcuts.key(scan, pressed)
        if (shortcut.consumed) {
            shortcut.action?.let { action ->
                val generation = ++shortcutGeneration
                releaseKeys()
                if (action != PhoneAction.RECENTS) search.dismiss()
                when (action) {
                    PhoneAction.RECENTS -> { search.arm(); performGlobalAction(GLOBAL_ACTION_RECENTS) }
                    PhoneAction.HOME -> performGlobalAction(GLOBAL_ACTION_HOME)
                    PhoneAction.BACK -> performGlobalAction(GLOBAL_ACTION_BACK)
                    PhoneAction.ROTATE -> PhoneRotation.apply(this)
                    PhoneAction.AUTO_ROTATE -> PhoneRotation.apply(this, automatic = true)
                    PhoneAction.SWITCH_LANGUAGE -> {
                        flipLanguage = !flipLanguage
                        val now = android.os.SystemClock.uptimeMillis()
                        inputMethod?.currentInputConnection?.sendKeyEvent(KeyEvent(now, now, KeyEvent.ACTION_DOWN, KeyEvent.KEYCODE_LANGUAGE_SWITCH, 0, 0))
                        inputMethod?.currentInputConnection?.sendKeyEvent(KeyEvent(now, now, KeyEvent.ACTION_UP, KeyEvent.KEYCODE_LANGUAGE_SWITCH, 0, 0))
                        android.widget.Toast.makeText(
                            this,
                            if (flipLanguage) "สลับภาษาคีย์บอร์ด (TH ↔ EN)" else "ภาษาคีย์บอร์ดตามคอมพิวเตอร์",
                            android.widget.Toast.LENGTH_SHORT,
                        ).show()
                    }
                    PhoneAction.SEARCH_APPS -> {
                        runCatching {
                            startActivity(
                                android.content.Intent()
                                    .setClassName("com.sec.android.app.launcher", "com.sec.android.app.launcher.search.SearchActivity")
                                    .addFlags(android.content.Intent.FLAG_ACTIVITY_NEW_TASK or android.content.Intent.FLAG_ACTIVITY_CLEAR_TOP),
                            )
                        }
                    }
                    PhoneAction.RECOVER_POINTER -> { endContact(); x = width / 2f; y = height / 2f; visualX = x; visualY = y; rebuildCursor() }
                    PhoneAction.SWITCH_APP -> {
                        if (performGlobalAction(GLOBAL_ACTION_RECENTS)) handler.postDelayed({
                            if (controlled && shortcutGeneration == generation) performGlobalAction(GLOBAL_ACTION_RECENTS)
                        }, 180)
                    }
                }
            }
            return
        }
        val code = if (pressed) {
            ScanCodeMapper.mapScanCode(scan, meta)
        } else {
            ScanCodeMapper.mapScanCodeForRelease(scan, meta, heldKeys)
        } ?: return
        if (code == KeyEvent.KEYCODE_V && pressed && (meta and KeyEvent.META_CTRL_ON) != 0) {
            val bridge = BridgeState.service?.clipboardBridge()
            val offer = bridge?.pendingFileOffer
            if (bridge != null && offer != null) {
                bridge.pendingFileOffer = null
                bridge.pasteFileOnArrival = true
                BridgeState.command("request_clipboard_file") {
                    put("device_id", offer.first)
                    put("offer", offer.second)
                }
                return
            }
        }
        meta = ScanCodeMapper.updateMeta(meta, code, pressed)
        if (pressed) heldKeys.add(code) else heldKeys.remove(code)
        val now = android.os.SystemClock.uptimeMillis()
        inputMethod?.currentInputConnection?.sendKeyEvent(KeyEvent(now, now,
            if (pressed) KeyEvent.ACTION_DOWN else KeyEvent.ACTION_UP, code, 0, meta))
    }

    // The overlay uses physical display coordinates regardless of text direction.
    @android.annotation.SuppressLint("RtlHardcoded")
    private fun showCursor() {
        if (!controlled) return
        if (!framePending) { framePending = true; framePostedAt = android.os.SystemClock.uptimeMillis(); Choreographer.getInstance().postFrameCallback(cursorFrame) }
    }

    private fun rebuildCursor() {
        if (::cursorOverlay.isInitialized) cursorOverlay.detachImmediate()
        showCursor()
    }

    private fun renderCursor() {
        if (::cursorOverlay.isInitialized) cursorOverlay.render(visualX, visualY)
    }

    override fun release() {
        // Do not enqueue a second cleanup behind a newer take_control event.
        if (Looper.myLooper() == handler.looper) releaseNow() else handler.post { releaseNow() }
    }

    private fun endContact() {
        gestureGeneration++
        dispatching = false; down = false; dirty = false
        scrollMotion.clear(); dragPoints.clear()
        stroke?.let {
            val path = Path().apply { moveTo(sentX, sentY) }
            runCatching { dispatchGesture(GestureDescription.Builder().addStroke(it.continueStroke(path, 0, 1, false)).build(), null, handler) }
        }
        stroke = null
    }

    private fun releaseNow() {
        controlled = false
        synchronized(moveLock) {
            pendingMoveDx = 0f
            pendingMoveDy = 0f
            moveScheduled = false
        }
        handler.removeCallbacks(flushMoveRunnable)
        endContact()
        if (::search.isInitialized) search.dismiss()
        Choreographer.getInstance().removeFrameCallback(cursorFrame)
        framePending = false
        shortcutGeneration++
        shortcuts.reset()
        releaseKeys()
        if (::cursorOverlay.isInitialized) cursorOverlay.hide()
    }

    private fun releaseKeys() {
        val now = android.os.SystemClock.uptimeMillis()
        heldKeys.forEach { code -> inputMethod?.currentInputConnection?.sendKeyEvent(KeyEvent(now, now, KeyEvent.ACTION_UP, code, 0)) }
        heldKeys.clear()
        meta = 0
    }

    override fun onAccessibilityEvent(event: AccessibilityEvent?) {
        if (event?.eventType != AccessibilityEvent.TYPE_WINDOW_STATE_CHANGED) return
        if (controlled) showCursor()
        // Learn which apps were used lately for the search overlay's "used recently" grid (package names only, kept on this phone).
        event.packageName?.toString()?.let { RecentApps.record(this, it) }
    }
    override fun onKeyEvent(event: KeyEvent): Boolean = BridgeState.service?.handleVolumeKey(event) == true
    override fun onInterrupt() { BridgeState.command("release_input"); release() }
    override fun onDestroy() {
        handler.removeCallbacks(cursorHealth)
        BridgeState.command("release_input")
        release()
        if (::search.isInitialized) search.close()
        if (::cursorOverlay.isInitialized) cursorOverlay.detachImmediate()
        instance = null
        BridgeState.refreshInputState(accessibility = false)
        super.onDestroy()
    }

}
