package com.mineshare.mobile

import android.annotation.SuppressLint
import android.os.SystemClock
import android.util.Log
import android.view.InputDevice
import android.view.InputEvent
import android.view.KeyEvent
import android.view.MotionEvent
import java.lang.reflect.Method
import kotlin.system.exitProcess

/**
 * Runs inside Shizuku's privileged UserService process (UID 2000 / shell) to inject system-level
 * MotionEvents and KeyEvents without requiring an enabled AccessibilityService.
 */
class ShizukuInputService : IShizukuInputService.Stub() {
    companion object {
        private const val TAG = "MineShareShizuku"
        private const val INJECT_INPUT_EVENT_MODE_ASYNC = 0
    }

    private val inputManager: Any?
    private val injectMethod: Method?

    init {
        val (mgr, method) = resolveInjector()
        inputManager = mgr
        injectMethod = method
        Log.i(TAG, "ShizukuInputService ready=${mgr != null && method != null}")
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
        val props = arrayOf(
            MotionEvent.PointerProperties().apply {
                id = 0
                toolType = if (source == InputDevice.SOURCE_MOUSE) {
                    MotionEvent.TOOL_TYPE_MOUSE
                } else {
                    MotionEvent.TOOL_TYPE_FINGER
                }
            },
        )
        val coords = arrayOf(
            MotionEvent.PointerCoords().apply {
                this.x = x
                this.y = y
                pressure = if (action == MotionEvent.ACTION_UP || action == MotionEvent.ACTION_SCROLL) 0f else 1f
                size = 1f
                if (action == MotionEvent.ACTION_SCROLL) {
                    setAxisValue(MotionEvent.AXIS_HSCROLL, hScroll)
                    setAxisValue(MotionEvent.AXIS_VSCROLL, vScroll)
                }
            },
        )
        val event = MotionEvent.obtain(
            effectiveDownTime,
            now,
            action,
            1,
            props,
            coords,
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

    override fun destroy() {
        exitProcess(0)
    }
}
