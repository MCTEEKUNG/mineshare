package com.mineshare.mobile

import android.content.ComponentName
import android.content.Context
import android.content.ServiceConnection
import android.content.pm.PackageManager
import android.os.Handler
import android.os.HandlerThread
import android.os.IBinder
import android.os.Looper
import android.os.Process
import android.os.SystemClock
import android.provider.Settings
import android.util.Log
import android.view.Choreographer
import android.view.InputDevice
import android.view.KeyEvent
import android.view.MotionEvent
import android.view.WindowManager
import org.json.JSONObject
import rikka.shizuku.Shizuku

/**
 * Primary zero-Accessibility input backend backed by Shizuku (INJECT_EVENTS) and a keep-alive
 * TYPE_APPLICATION_OVERLAY cursor. Banking apps see no enabled AccessibilityService.
 */
class ShizukuInputController(
    private val context: Context,
    private val clipboard: () -> ClipboardBridge?,
    private val onStateChanged: () -> Unit,
) : PhoneInputController {
    companion object {
        private const val TAG = "MineShareShizuku"
        const val PERMISSION_REQUEST_CODE = 4201
        private const val EXIT_OVERSHOOT_PX = 48f
        private const val ENTRY_GRACE_MS = 180L
    }

    override val backend: InputBackend = InputBackend.SHIZUKU

    private val mainHandler = Handler(Looper.getMainLooper())
    private val inputThread = HandlerThread("MineShareShizukuInput", Process.THREAD_PRIORITY_URGENT_DISPLAY).apply { start() }
    private val handler = Handler(inputThread.looper)
    private val windows = context.getSystemService(WindowManager::class.java)
    private val overlay = CursorOverlayController(
        context = context,
        windows = windows,
        windowType = WindowManager.LayoutParams.TYPE_APPLICATION_OVERLAY,
    )

    @Volatile private var remote: IShizukuInputService? = null
    @Volatile private var useUhidMouse = false
    @Volatile private var binderAlive = false
    @Volatile private var bound = false

    override val isReady: Boolean get() = remote != null && binderAlive && hasPermission()

    private var options = PointerOptions()
    private var width = 1
    private var height = 1
    private var x = 0f
    private var y = 0f
    private var visualX = 0f
    private var visualY = 0f
    private var controlled = false
    private var controlStartedAt = 0L
    private var edgeOvershoot = 0f
    private var down = false
    private var downTime = 0L
    private var uhidButtons = 0
    private var uhidFracX = 0f
    private var uhidFracY = 0f
    private var uhidScrollV = 0f
    private var uhidScrollH = 0f
    private var lastAppliedPointerSpeed: Int? = null
    private var flipLanguage = false
    private var meta = 0
    private val heldKeys = mutableSetOf<Int>()
    private val shortcuts = PhoneShortcuts()
    private var shortcutGeneration = 0L
    private val peerSides = mutableMapOf<String, String>()
    private var returnEdge = "left"
    private var framePending = false
    private var framePostedAt = 0L
    private var lastFrame = 0L
    private val cursorHealth = object : Runnable {
        override fun run() {
            if (controlled && !useUhidMouse) {
                val now = SystemClock.uptimeMillis()
                if (framePending && now - framePostedAt > 250) {
                    Log.w(TAG, "cursor frame stalled ${now - framePostedAt} ms; reposting")
                    mainHandler.post { Choreographer.getInstance().removeFrameCallback(cursorFrame) }
                    framePending = false
                }
                mainHandler.post {
                    if (!overlay.isAttached) {
                        overlay.detachImmediate()
                        overlay.render(visualX, visualY)
                    }
                }
                showCursor()
            }
            mainHandler.postDelayed(this, 500)
        }
    }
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
        val logicalScale = if (useUhidMouse) effectiveUhidScale() else options.sensitivity
        val sdx = dx * logicalScale
        val sdy = dy * logicalScale
        val nextX = x + sdx
        val nextY = y + sdy
        x = nextX.coerceIn(0f, width - 1f)
        y = nextY.coerceIn(0f, height - 1f)
        if (useUhidMouse) {
            // Send raw un-quantized deltas to /dev/uhid so low DPI never drops 1px frames
            // to 0 (which halves cursor refresh rate). Sensitivity is applied in floating-point
            // inside Android InputFlinger via Settings.System.POINTER_SPEED.
            sendUhidMove(dx, dy)
        } else {
            showCursor()
            if (down) {
                injectMotion(MotionEvent.ACTION_MOVE, x, y, InputDevice.SOURCE_TOUCHSCREEN)
            }
        }
        val pastGrace = SystemClock.uptimeMillis() - controlStartedAt >= ENTRY_GRACE_MS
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
        if (!down && pastGrace && edgeOvershoot >= EXIT_OVERSHOOT_PX) {
            Log.i(TAG, "return_edge=$returnEdge position=$x,$y overshoot=$edgeOvershoot")
            edgeOvershoot = 0f
            BridgeState.command("release_input")
            releaseNow()
        }
    }

    private val cursorFrame = object : Choreographer.FrameCallback {
        override fun doFrame(frameTimeNanos: Long) {
            framePending = false
            if (!controlled) return
            val elapsed = if (lastFrame == 0L) 1f / 60f else (frameTimeNanos - lastFrame) / 1_000_000_000f
            lastFrame = frameTimeNanos
            visualX = smoothPointer(visualX, x, elapsed, options.motionSmoothing)
            visualY = smoothPointer(visualY, y, elapsed, options.motionSmoothing)
            overlay.render(visualX, visualY)
            if (visualX != x || visualY != y) showCursor()
        }
    }

    private val serviceArgs by lazy {
        Shizuku.UserServiceArgs(ComponentName(context.packageName, ShizukuInputService::class.java.name))
            .daemon(false)
            .processNameSuffix("shizuku_input")
            .debuggable(false)
            .version(7)
    }

    private val connection = object : ServiceConnection {
        override fun onServiceConnected(name: ComponentName?, binder: IBinder?) {
            if (binder != null && binder.pingBinder()) {
                val svc = IShizukuInputService.Stub.asInterface(binder)
                remote = svc
                val uhid = runCatching { svc.supportsUhidMouse() }.getOrDefault(false)
                useUhidMouse = uhid
                Log.i(TAG, "Bound ShizukuInputService uhidMouse=$uhid")
                if (uhid) {
                    mainHandler.post { overlay.detachImmediate() }
                    lastAppliedPointerSpeed = null
                    applyEffectiveUhidPointerSpeed(svc, options)
                }
                onStateChanged()
            }
        }

        override fun onServiceDisconnected(name: ComponentName?) {
            remote = null
            useUhidMouse = false
            bound = false
            Log.i(TAG, "ShizukuInputService disconnected")
            release()
            onStateChanged()
        }
    }

    private val binderReceived = Shizuku.OnBinderReceivedListener {
        binderAlive = true
        if (hasPermission()) bindIfNeeded()
        onStateChanged()
    }

    private val binderDead = Shizuku.OnBinderDeadListener {
        binderAlive = false
        remote = null
        bound = false
        release()
        onStateChanged()
    }

    private val permissionListener = Shizuku.OnRequestPermissionResultListener { code, result ->
        if (code == PERMISSION_REQUEST_CODE) {
            if (result == PackageManager.PERMISSION_GRANTED) bindIfNeeded()
            onStateChanged()
        }
    }

    fun start() {
        PointerPreferences.initialize(context)
        options = PointerPreferences.state.value
        overlay.updateOptions(options)
        peerSides.putAll(BridgeState.peerSides)
        refreshBounds()
        mainHandler.post(cursorHealth)
        runCatching {
            Shizuku.addBinderReceivedListenerSticky(binderReceived)
            Shizuku.addBinderDeadListener(binderDead)
            Shizuku.addRequestPermissionResultListener(permissionListener)
            if (Shizuku.pingBinder()) {
                binderAlive = true
                if (hasPermission()) bindIfNeeded()
            }
        }.onFailure { Log.w(TAG, "Shizuku init failed: ${it.message}") }
        onStateChanged()
    }

    fun isShizukuAvailable(): Boolean = binderAlive && runCatching { Shizuku.pingBinder() }.getOrDefault(false)

    fun hasPermission(): Boolean = isShizukuAvailable() && runCatching {
        !Shizuku.isPreV11() && Shizuku.checkSelfPermission() == PackageManager.PERMISSION_GRANTED
    }.getOrDefault(false)

    fun hasOverlayPermission(): Boolean = Settings.canDrawOverlays(context)

    fun requestPermission(): Boolean {
        if (!isShizukuAvailable()) return false
        if (hasPermission()) {
            bindIfNeeded()
            onStateChanged()
            return true
        }
        return runCatching {
            Shizuku.requestPermission(PERMISSION_REQUEST_CODE)
            true
        }.getOrDefault(false)
    }

    fun bindIfNeeded() {
        if (bound || !hasPermission()) return
        runCatching {
            Shizuku.bindUserService(serviceArgs, connection)
            bound = true
        }.onFailure {
            bound = false
            Log.w(TAG, "bindUserService failed: ${it.message}")
        }
    }

    fun stop() {
        mainHandler.removeCallbacks(cursorHealth)
        release()
        mainHandler.post { overlay.detachImmediate() }
        runCatching {
            Shizuku.removeBinderReceivedListener(binderReceived)
            Shizuku.removeBinderDeadListener(binderDead)
            Shizuku.removeRequestPermissionResultListener(permissionListener)
        }
        if (bound) {
            runCatching { remote?.setSystemPointerSpeed(options.systemPointerSpeed) }
            runCatching { remote?.uhidClose() }
            runCatching { remote?.destroy() }
            runCatching { Shizuku.unbindUserService(serviceArgs, connection, true) }
            bound = false
        }
        remote = null
        useUhidMouse = false
        lastAppliedPointerSpeed = null
        inputThread.quitSafely()
        onStateChanged()
    }

    override fun updatePointerOptions(value: PointerOptions) {
        handler.post {
            options = value.normalized()
            mainHandler.post { overlay.updateOptions(options) }
            if (useUhidMouse) {
                remote?.let { applyEffectiveUhidPointerSpeed(it, options) }
            }
            if (!useUhidMouse) showCursor()
        }
    }

    override fun refreshBounds() {
        handler.post {
            val bounds = windows.maximumWindowMetrics.bounds
            val changed = width != bounds.width() || height != bounds.height()
            if (controlled && changed) endTouchContact()
            val horizontal = if (width > 1) x / (width - 1) else 0.5f
            val vertical = if (height > 1) y / (height - 1) else 0.5f
            width = bounds.width()
            height = bounds.height()
            x = (horizontal * (width - 1)).coerceIn(0f, (width - 1).toFloat())
            y = (vertical * (height - 1)).coerceIn(0f, (height - 1).toFloat())
            visualX = x
            visualY = y
            showCursor()
            BridgeState.command("display") { put("width", width).put("height", height) }
        }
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
            // Preserve strict ordering: flush any coalesced move before click/key/release.
            drainPendingMove()
            when (event.optString("kind")) {
                "peer_side" -> peerSides[event.optString("device_id")] =
                    event.optString("side", event.optString("peer_side", "left")).lowercase()
                "take_control" -> {
                    Log.i(TAG, "take_control peer=${event.optString("device_id")}")
                    if (controlled) {
                        endTouchContact()
                        releaseKeys()
                        shortcuts.reset()
                    }
                    controlled = true
                    controlStartedAt = SystemClock.uptimeMillis()
                    edgeOvershoot = 0f
                    returnEdge = peerSides[event.optString("device_id")] ?: "left"
                    val entryX = when (returnEdge) { "left" -> 12.0; "right" -> width - 13.0; else -> width / 2.0 }
                    val entryY = when (returnEdge) { "top" -> 12.0; "bottom" -> height - 13.0; else -> height / 2.0 }
                    x = event.optDouble("x", entryX).toFloat().coerceIn(0f, width - 1f)
                    y = event.optDouble("y", entryY).toFloat().coerceIn(0f, height - 1f)
                    visualX = x
                    visualY = y
                    lastFrame = 0L
                    uhidButtons = 0
                    uhidFracX = 0f
                    uhidFracY = 0f
                    uhidScrollV = 0f
                    uhidScrollH = 0f
                    if (useUhidMouse) {
                        runCatching { remote?.uhidOpen(width, height, x.toInt(), y.toInt()) }
                            .onFailure {
                                Log.w(TAG, "uhidOpen failed; falling back to overlay: ${it.message}")
                                useUhidMouse = false
                                mainHandler.post { overlay.render(visualX, visualY) }
                                showCursor()
                            }
                    } else {
                        mainHandler.post { overlay.render(visualX, visualY) }
                        showCursor()
                    }
                }
                "release" -> {
                    Log.i(TAG, "release peer=${event.optString("device_id")}")
                    releaseNow()
                }
                "move" -> if (controlled) {
                    val rawDx = event.optDouble("dx").toFloat()
                    val rawDy = event.optDouble("dy").toFloat()
                    val logicalScale = if (useUhidMouse) effectiveUhidScale() else options.sensitivity
                    val dx = rawDx * logicalScale
                    val dy = rawDy * logicalScale
                    val nextX = x + dx
                    val nextY = y + dy
                    x = nextX.coerceIn(0f, width - 1f)
                    y = nextY.coerceIn(0f, height - 1f)
                    if (useUhidMouse) {
                        sendUhidMove(rawDx, rawDy)
                    } else {
                        showCursor()
                        if (down) {
                            injectMotion(MotionEvent.ACTION_MOVE, x, y, InputDevice.SOURCE_TOUCHSCREEN)
                        }
                    }
                    val pastGrace = SystemClock.uptimeMillis() - controlStartedAt >= ENTRY_GRACE_MS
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
                    if (!down && pastGrace && edgeOvershoot >= EXIT_OVERSHOOT_PX) {
                        Log.i(TAG, "return_edge=$returnEdge position=$x,$y overshoot=$edgeOvershoot")
                        edgeOvershoot = 0f
                        BridgeState.command("release_input")
                        releaseNow()
                    }
                }
                "button" -> if (controlled) handleButton(event.optString("button"), event.optBoolean("down"))
                "scroll" -> if (controlled && !down) {
                    val dx = event.optDouble("dx").toFloat()
                    val dy = event.optDouble("dy").toFloat()
                    if (dx.isFinite() && dy.isFinite()) {
                        val hSign = if (options.invertScrollX) 1f else -1f
                        val vSign = if (options.invertScrollY) -1f else 1f
                        val hScroll = dx * hSign * options.scrollSpeed
                        val vScroll = dy * vSign * options.scrollSpeed
                        if (useUhidMouse) {
                            sendUhidScroll(vScroll, hScroll)
                        } else {
                            injectScroll(x, y, hScroll, vScroll)
                        }
                    }
                }
                "text" -> if (controlled) handleText(event.optString("text"))
                "key" -> if (controlled) handleKey(event.optInt("code"), event.optBoolean("down"))
                "touchpad" -> if (controlled) handleTouchpadAction(event.optString("action"))
            }
        }
    }

    private fun handleTouchpadAction(action: String) {
        when (action) {
            "recents" -> tapKey(KeyEvent.KEYCODE_APP_SWITCH)
            "home" -> tapKey(KeyEvent.KEYCODE_HOME)
            "back" -> tapKey(KeyEvent.KEYCODE_BACK)
            "notifications" -> runCatching { remote?.expandNotifications() }
            "switch_app" -> {
                val generation = ++shortcutGeneration
                tapKey(KeyEvent.KEYCODE_APP_SWITCH)
                handler.postDelayed({
                    if (controlled && shortcutGeneration == generation) {
                        tapKey(KeyEvent.KEYCODE_APP_SWITCH)
                    }
                }, 160)
            }
        }
    }

    private fun handleButton(button: String, pressed: Boolean) {
        if (useUhidMouse) {
            when (button.lowercase()) {
                "left" -> {
                    down = pressed
                    uhidButtons = if (pressed) uhidButtons or 0x01 else uhidButtons and 0x01.inv()
                    runCatching { remote?.uhidButtons(uhidButtons) }
                }
                "right" -> {
                    uhidButtons = if (pressed) uhidButtons or 0x02 else uhidButtons and 0x02.inv()
                    runCatching { remote?.uhidButtons(uhidButtons) }
                }
                "middle" -> if (!pressed) tapKey(KeyEvent.KEYCODE_HOME)
                "x1" -> if (!pressed) tapKey(KeyEvent.KEYCODE_APP_SWITCH)
            }
            return
        }
        when (button.lowercase()) {
            "right" -> if (!pressed) tapKey(KeyEvent.KEYCODE_BACK)
            "middle" -> if (!pressed) tapKey(KeyEvent.KEYCODE_HOME)
            "x1" -> if (!pressed) tapKey(KeyEvent.KEYCODE_APP_SWITCH)
            "left" -> {
                if (down == pressed) return
                down = pressed
                visualX = x
                visualY = y
                showCursor()
                if (pressed) {
                    downTime = SystemClock.uptimeMillis()
                    injectMotion(MotionEvent.ACTION_DOWN, x, y, InputDevice.SOURCE_TOUCHSCREEN)
                } else {
                    injectMotion(MotionEvent.ACTION_UP, x, y, InputDevice.SOURCE_TOUCHSCREEN)
                    downTime = 0L
                }
            }
        }
    }

    private fun handleText(rawText: String) {
        if (rawText.isEmpty()) return
        val text = if (flipLanguage) ThaiKedmanee.flip(rawText) else rawText
        if (text.length == 1) {
            val mapped = ScanCodeMapper.mapAsciiChar(text[0])
            if (mapped != null) {
                tapKey(mapped.first, mapped.second)
                return
            }
        }
        // Non-ASCII (e.g. Thai) or multi-character text: silent transient clipboard paste.
        val bridge = clipboard() ?: return
        bridge.pasteTransient(text) {
            tapKey(KeyEvent.KEYCODE_PASTE)
        }
    }

    private fun handleKey(scan: Int, pressed: Boolean) {
        val shortcut = shortcuts.key(scan, pressed)
        if (shortcut.consumed) {
            shortcut.action?.let { action ->
                val generation = ++shortcutGeneration
                releaseKeys()
                when (action) {
                    PhoneAction.RECENTS -> tapKey(KeyEvent.KEYCODE_APP_SWITCH)
                    PhoneAction.HOME -> tapKey(KeyEvent.KEYCODE_HOME)
                    PhoneAction.BACK -> tapKey(KeyEvent.KEYCODE_BACK)
                    PhoneAction.ROTATE -> toggleRotation(automatic = false)
                    PhoneAction.AUTO_ROTATE -> toggleRotation(automatic = true)
                    PhoneAction.SWITCH_LANGUAGE -> {
                        flipLanguage = !flipLanguage
                        Log.i(TAG, "Alt+Shift language toggle flipLanguage=$flipLanguage")
                        // Also toggle Samsung Keyboard / Android IME in sync.
                        tapKey(KeyEvent.KEYCODE_SPACE, KeyEvent.META_SHIFT_ON or KeyEvent.META_SHIFT_LEFT_ON)
                        mainHandler.post {
                            android.widget.Toast.makeText(
                                context,
                                if (flipLanguage) "สลับภาษาคีย์บอร์ด (TH ↔ EN)" else "ภาษาคีย์บอร์ดตามคอมพิวเตอร์",
                                android.widget.Toast.LENGTH_SHORT,
                            ).show()
                        }
                    }
                    PhoneAction.SEARCH_APPS -> runCatching { remote?.openAppSearch() }
                        .onFailure { tapKey(KeyEvent.KEYCODE_SEARCH) }
                    PhoneAction.RECOVER_POINTER -> {
                        endTouchContact()
                        x = width / 2f
                        y = height / 2f
                        visualX = x
                        visualY = y
                        if (useUhidMouse) {
                            runCatching { remote?.uhidOpen(width, height, x.toInt(), y.toInt()) }
                        } else {
                            mainHandler.post { overlay.detachImmediate() }
                            showCursor()
                        }
                    }
                    PhoneAction.SWITCH_APP -> {
                        tapKey(KeyEvent.KEYCODE_APP_SWITCH)
                        handler.postDelayed({
                            if (controlled && shortcutGeneration == generation) {
                                tapKey(KeyEvent.KEYCODE_APP_SWITCH)
                            }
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
            val bridge = clipboard()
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
        injectKey(code, pressed, meta)
    }

    fun triggerPaste() {
        handler.post {
            if (controlled) {
                tapKey(KeyEvent.KEYCODE_PASTE)
            }
        }
    }

    fun openAppSearch() {
        handler.post {
            runCatching { remote?.openAppSearch() }
                .onFailure { tapKey(KeyEvent.KEYCODE_SEARCH) }
        }
    }

    private fun injectMotion(action: Int, x: Float, y: Float, source: Int) {
        runCatching {
            remote?.injectMotion(action, 0, 0, x, y, 0f, 0f, downTime, source)
        }.onFailure { Log.w(TAG, "injectMotion failed: ${it.message}") }
    }

    private fun injectScroll(x: Float, y: Float, hScroll: Float, vScroll: Float) {
        runCatching {
            remote?.injectMotion(
                MotionEvent.ACTION_SCROLL,
                0,
                0,
                x,
                y,
                hScroll,
                vScroll,
                0L,
                InputDevice.SOURCE_MOUSE,
            )
        }.onFailure { Log.w(TAG, "injectScroll failed: ${it.message}") }
    }

    private fun injectKey(keyCode: Int, down: Boolean, metaState: Int) {
        runCatching {
            remote?.injectKey(keyCode, down, metaState)
        }.onFailure { Log.w(TAG, "injectKey failed: ${it.message}") }
    }

    private fun tapKey(keyCode: Int, metaState: Int = 0) {
        injectKey(keyCode, true, metaState)
        injectKey(keyCode, false, metaState)
    }

    private fun showCursor() {
        if (!controlled || useUhidMouse) return
        if (!framePending) {
            framePending = true
            framePostedAt = SystemClock.uptimeMillis()
            mainHandler.post { Choreographer.getInstance().postFrameCallback(cursorFrame) }
        }
    }

    private fun endTouchContact() {
        if (down) {
            if (useUhidMouse) {
                uhidButtons = 0
                runCatching { remote?.uhidButtons(0) }
            } else {
                injectMotion(MotionEvent.ACTION_UP, x, y, InputDevice.SOURCE_TOUCHSCREEN)
            }
            down = false
            downTime = 0L
        }
    }

    private fun releaseKeys() {
        heldKeys.forEach { code -> injectKey(code, false, 0) }
        heldKeys.clear()
        meta = 0
    }

    override fun release() {
        if (Looper.myLooper() == handler.looper) releaseNow() else handler.post { releaseNow() }
    }

    private fun toggleRotation(automatic: Boolean) {
        val svc = remote
        if (svc != null) {
            if (automatic) {
                runCatching { svc.setRotation(true, 0) }
            } else {
                val current = runCatching {
                    Settings.System.getInt(context.contentResolver, Settings.System.USER_ROTATION, 0)
                }.getOrDefault(0).coerceIn(0, 3)
                val next = (current + 1) % 4
                runCatching { svc.setRotation(false, next) }
            }
        } else {
            PhoneRotation.apply(context, automatic = automatic)
        }
    }

    private fun releaseNow() {
        controlled = false
        edgeOvershoot = 0f
        synchronized(moveLock) {
            pendingMoveDx = 0f
            pendingMoveDy = 0f
            moveScheduled = false
        }
        handler.removeCallbacks(flushMoveRunnable)
        endTouchContact()
        mainHandler.post {
            Choreographer.getInstance().removeFrameCallback(cursorFrame)
            overlay.hide()
        }
        framePending = false
        shortcutGeneration++
        shortcuts.reset()
        releaseKeys()
        if (useUhidMouse) {
            uhidButtons = 0
            runCatching { remote?.uhidPark(width, height) }
        }
    }

    private fun effectiveUhidScale(): Float {
        val speed = lastAppliedPointerSpeed ?: 0
        return Math.pow(2.0, speed / 4.0).toFloat()
    }

    private fun applyEffectiveUhidPointerSpeed(svc: IShizukuInputService, opts: PointerOptions) {
        // Android PointerController maps Settings.System.POINTER_SPEED (-7..+7) to ~2^(speed/4)
        // in floating-point inside InputFlinger, preserving full 120Hz smoothness even at low DPI.
        val dpiOffset = kotlin.math.round(kotlin.math.ln(opts.sensitivity.toDouble()) / kotlin.math.ln(2.0) * 4.0).toInt()
        val effective = (dpiOffset + opts.systemPointerSpeed).coerceIn(-7, 7)
        if (lastAppliedPointerSpeed == effective) return
        lastAppliedPointerSpeed = effective
        runCatching { svc.setSystemPointerSpeed(effective) }
            .onFailure { Log.w(TAG, "setSystemPointerSpeed failed: ${it.message}") }
    }

    private fun sendUhidMove(dx: Float, dy: Float) {
        uhidFracX += dx
        uhidFracY += dy
        val ix = uhidFracX.toInt()
        val iy = uhidFracY.toInt()
        if (ix == 0 && iy == 0) return
        uhidFracX -= ix
        uhidFracY -= iy
        runCatching { remote?.uhidMove(ix, iy) }
            .onFailure { Log.w(TAG, "uhidMove failed: ${it.message}") }
    }

    private fun sendUhidScroll(vScroll: Float, hScroll: Float) {
        // Laptop Precision Touchpad emits small fractional deltas (e.g. 0.15-0.35/frame);
        // scale 2x and emit at >=0.45 detent so 2-finger scrolling feels immediate instead of dead.
        uhidScrollV += vScroll * 2f
        uhidScrollH += hScroll * 2f
        val iv = when {
            uhidScrollV >= 0.45f -> uhidScrollV.toInt().coerceAtLeast(1)
            uhidScrollV <= -0.45f -> uhidScrollV.toInt().coerceAtMost(-1)
            else -> 0
        }
        val ih = when {
            uhidScrollH >= 0.45f -> uhidScrollH.toInt().coerceAtLeast(1)
            uhidScrollH <= -0.45f -> uhidScrollH.toInt().coerceAtMost(-1)
            else -> 0
        }
        if (iv == 0 && ih == 0) return
        uhidScrollV -= iv
        uhidScrollH -= ih
        runCatching { remote?.uhidScroll(iv, ih) }
            .onFailure { Log.w(TAG, "uhidScroll failed: ${it.message}") }
    }
}
