package com.mineshare.mobile

import org.junit.Assert.assertEquals
import org.junit.Test

class InputRouterTest {
    @Test fun prefersShizukuOverAccessibilityWhenBothAreReady() {
        assertEquals(InputBackend.SHIZUKU, resolveInputBackend(shizukuReady = true, accessibilityReady = true))
        assertEquals(InputBackend.SHIZUKU, resolveInputBackend(shizukuReady = true, accessibilityReady = false))
    }

    @Test fun fallsBackToAccessibilityWhenShizukuIsUnavailable() {
        assertEquals(InputBackend.ACCESSIBILITY, resolveInputBackend(shizukuReady = false, accessibilityReady = true))
    }

    @Test fun reportsNoneWhenNeitherBackendIsReady() {
        assertEquals(InputBackend.NONE, resolveInputBackend(shizukuReady = false, accessibilityReady = false))
    }
}
