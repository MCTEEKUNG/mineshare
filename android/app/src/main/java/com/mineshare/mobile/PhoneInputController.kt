package com.mineshare.mobile

import org.json.JSONObject

enum class InputBackend {
    NONE,
    SHIZUKU,
    ACCESSIBILITY,
}

interface PhoneInputController {
    val backend: InputBackend
    val isReady: Boolean
    fun accept(event: JSONObject)
    fun acceptMove(dx: Float, dy: Float) {
        accept(JSONObject().put("kind", "move").put("dx", dx.toDouble()).put("dy", dy.toDouble()))
    }
    fun release()
    fun refreshBounds()
    fun updatePointerOptions(value: PointerOptions)
}

fun resolveInputBackend(shizukuReady: Boolean, accessibilityReady: Boolean): InputBackend = when {
    shizukuReady -> InputBackend.SHIZUKU
    accessibilityReady -> InputBackend.ACCESSIBILITY
    else -> InputBackend.NONE
}
