package com.mineshare.mobile

import android.annotation.SuppressLint
import android.content.Context
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.util.Log
import android.view.InputDevice
import android.view.InputEvent
import android.view.KeyEvent
import android.view.MotionEvent
import java.lang.reflect.Method
import kotlin.system.exitProcess

/**
 * Runs inside Shizuku's privileged UserService process (UID 2000 / shell) to:
 * 1. Create a real kernel virtual HID mouse via `/dev/uhid` (native Android hardware cursor that
 *    stays visible above Quick Panel / NotificationShade, lockscreen, and all apps with zero
 *    overlay windows or FLAG_WINDOW_IS_OBSCURED side effects).
 * 2. Inject system-level MotionEvents (fallback) and KeyEvents without requiring Accessibility.
 */
class ShizukuInputService(@Suppress("UNUSED_PARAMETER") serviceContext: Context?) : IShizukuInputService.Stub() {
    @Suppress("unused")
    constructor() : this(null)

    companion object {
        private const val TAG = "MineShareShizuku"
        private const val INJECT_INPUT_EVENT_MODE_ASYNC = 0
    }

    private val mainHandler = Handler(Looper.getMainLooper())
    private val inputManager: Any?
    private val injectMethod: Method?
    private val motionProps = arrayOf(MotionEvent.PointerProperties().apply { id = 0 })
    private val motionCoords = arrayOf(MotionEvent.PointerCoords())
    private val uhidAvailable: Boolean = UhidMouse.isAvailable()
    private val uhidMouse = UhidMouse()
    @Volatile private var uhidReady = false

    init {
        val (mgr, method) = resolveInjector()
        inputManager = mgr
        injectMethod = method
        if (uhidAvailable && uhidMouse.open()) {
            uhidReady = true
        }
        Log.i(TAG, "ShizukuInputService ready=${mgr != null && method != null} uhid=$uhidAvailable opened=$uhidReady")
    }

    @SuppressLint("PrivateApi")
    private fun resolveInjector(): Pair<Any?, Method?> {
        val candidates = listOf(
            "android.hardware.input.InputManagerGlobal",
            "android.hardware.input.InputManager",
        )
        for (className in candidates) {
            val resolved = runCatching {
                val clazz = Class.forName(className)
                val getInstance = clazz.getMethod("getInstance")
                val instance = getInstance.invoke(null) ?: return@runCatching null
                val inject = clazz.getMethod("injectInputEvent", InputEvent::class.java, Int::class.javaPrimitiveType)
                instance to inject
            }.getOrNull()
            if (resolved != null) return resolved
        }
        Log.e(TAG, "Unable to resolve InputManagerGlobal/InputManager.injectInputEvent")
        return null to null
    }

    private fun inject(event: InputEvent) {
        val mgr = inputManager ?: return
        val method = injectMethod ?: return
        runCatching {
            method.invoke(mgr, event, INJECT_INPUT_EVENT_MODE_ASYNC)
        }.onFailure {
            Log.w(TAG, "injectInputEvent failed: ${it.message}")
        }
    }

    @Synchronized
    override fun injectMotion(
        action: Int,
        actionButton: Int,
        buttonState: Int,
        x: Float,
        y: Float,
        hScroll: Float,
        vScroll: Float,
        downTime: Long,
        source: Int,
    ) {
        val now = SystemClock.uptimeMillis()
        val effectiveDownTime = if (downTime > 0L) downTime else now
        val prop = motionProps[0]
        prop.toolType = if (source == InputDevice.SOURCE_MOUSE) {
            MotionEvent.TOOL_TYPE_MOUSE
        } else {
            MotionEvent.TOOL_TYPE_FINGER
        }
        val coord = motionCoords[0]
        coord.clear()
        coord.x = x
        coord.y = y
        coord.pressure = if (action == MotionEvent.ACTION_UP || action == MotionEvent.ACTION_SCROLL) 0f else 1f
        coord.size = 1f
        if (action == MotionEvent.ACTION_SCROLL) {
            coord.setAxisValue(MotionEvent.AXIS_HSCROLL, hScroll)
            coord.setAxisValue(MotionEvent.AXIS_VSCROLL, vScroll)
        }
        val event = MotionEvent.obtain(
            effectiveDownTime,
            now,
            action,
            1,
            motionProps,
            motionCoords,
            0,
            buttonState,
            1f,
            1f,
            0,
            0,
            source,
            0,
        )
        try {
            inject(event)
        } finally {
            event.recycle()
        }
    }

    override fun injectKey(keyCode: Int, down: Boolean, metaState: Int) {
        val now = SystemClock.uptimeMillis()
        val action = if (down) KeyEvent.ACTION_DOWN else KeyEvent.ACTION_UP
        val event = KeyEvent(
            now,
            now,
            action,
            keyCode,
            0,
            metaState,
            android.view.KeyCharacterMap.VIRTUAL_KEYBOARD,
            0,
            0,
            InputDevice.SOURCE_KEYBOARD,
        )
        inject(event)
    }

    override fun supportsUhidMouse(): Boolean = uhidAvailable

    override fun uhidOpen(screenW: Int, screenH: Int, entryX: Int, entryY: Int) {
        if (!uhidAvailable) return
        val wasReady = uhidReady
        val alignToEntryEdge = {
            uhidMouse.setButtons(0)
            // Align ONLY the entry axis to the matching screen edge using a large clamped delta
            // (so it reaches the edge even at low pointer_speed = -7) without warping the other
            // axis to a corner — prevents the cursor from ever emerging from the wrong side.
            when {
                entryY <= 24 -> uhidMouse.move(0, -16000)
                entryY >= screenH - 24 -> uhidMouse.move(0, 16000)
                entryX <= 24 -> uhidMouse.move(-16000, 0)
                entryX >= screenW - 24 -> uhidMouse.move(16000, 0)
            }
        }
        if (!wasReady && uhidMouse.open()) {
            uhidReady = true
            mainHandler.postDelayed({ alignToEntryEdge() }, 60L)
        } else if (wasReady) {
            alignToEntryEdge()
        }
    }

    override fun uhidMove(dx: Int, dy: Int) {
        if (!uhidAvailable) return
        uhidMouse.move(dx, dy)
    }

    override fun uhidButtons(buttonMask: Int) {
        if (!uhidAvailable) return
        uhidMouse.setButtons(buttonMask)
    }

    override fun uhidScroll(vWheel: Int, hWheel: Int) {
        if (!uhidAvailable) return
        uhidMouse.scroll(vWheel, hWheel)
    }

    override fun uhidPark(screenW: Int, screenH: Int) {
        if (!uhidAvailable || !uhidReady) return
        // Only release held buttons; do NOT warp to the bottom-right corner, which previously
        // caused the cursor to emerge from the right side on the next top-edge entry.
        uhidMouse.setButtons(0)
    }

    override fun uhidClose() {
        mainHandler.removeCallbacksAndMessages(null)
        uhidReady = false
        uhidMouse.close()
    }

    override fun expandNotifications() {
        runCatching {
            Runtime.getRuntime().exec(arrayOf("cmd", "statusbar", "expand-notifications"))
        }.onFailure { Log.w(TAG, "expandNotifications failed: ${it.message}") }
    }

    override fun setSystemPointerSpeed(speed: Int) {
        val clamped = speed.coerceIn(-7, 7)
        runCatching {
            Runtime.getRuntime().exec(arrayOf("settings", "put", "system", "pointer_speed", clamped.toString()))
        }.onFailure { Log.w(TAG, "setSystemPointerSpeed failed: ${it.message}") }
    }

    override fun setRotation(automatic: Boolean, rotation: Int) {
        val cmd = if (automatic) {
            arrayOf("wm", "user-rotation", "free")
        } else {
            arrayOf("wm", "user-rotation", "lock", rotation.coerceIn(0, 3).toString())
        }
        runCatching {
            Runtime.getRuntime().exec(cmd)
        }.onFailure { Log.w(TAG, "setRotation failed: ${it.message}") }
    }

    override fun openAppSearch() {
        val launched = runCatching {
            val proc = Runtime.getRuntime().exec(
                arrayOf(
                    "am", "start",
                    "-n", "com.sec.android.app.launcher/.search.SearchActivity",
                    "--activity-clear-top",
                ),
            )
            proc.waitFor() == 0
        }.getOrDefault(false)
        if (!launched) {
            injectKey(KeyEvent.KEYCODE_SEARCH, true, 0)
            injectKey(KeyEvent.KEYCODE_SEARCH, false, 0)
        }
    }

    override fun destroy() {
        mainHandler.removeCallbacksAndMessages(null)
        uhidReady = false
        uhidMouse.close()
        exitProcess(0)
    }
}
