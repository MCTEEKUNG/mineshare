package com.mineshare.mobile

import org.junit.Assert.*
import org.junit.Test

class PhoneShortcutsTest {
    @Test fun rotationAndPointerRecoveryDoNotRepeatOrCollideWithPeerSwitch() {
        val keys = PhoneShortcuts()
        keys.key(29, true); keys.key(56, true)
        assertEquals(PhoneAction.ROTATE, keys.key(24, true).action)
        assertNull(keys.key(24, true).action)
        assertTrue(keys.key(24, false).consumed)
        keys.key(42, true)
        assertEquals(PhoneAction.AUTO_ROTATE, keys.key(24, true).action)
        keys.key(24, false); keys.key(42, false)
        assertEquals(PhoneAction.RECOVER_POINTER, keys.key(57, true).action)
        keys.key(57, false)
        assertFalse(keys.key(19, true).consumed) // Ctrl+Alt+R belongs to the desktop.
        keys.reset()
        assertFalse(keys.key(24, true).consumed)
    }
    @Test fun windowsOpensRecentsOnlyOnReleaseAndDoesNotRepeatAfterAChord() {
        val keys = PhoneShortcuts()
        assertNull(keys.key(125, true).action)
        assertEquals(PhoneAction.RECENTS, keys.key(125, false).action)
        assertNull(keys.key(125, false).action)
        keys.key(125, true)
        assertEquals(PhoneAction.RECENTS, keys.key(15, true).action)
        assertNull(keys.key(15, true).action)
        assertTrue(keys.key(15, false).consumed)
        assertNull(keys.key(125, false).action)
    }

    @Test fun altTabHomeBackAndDisconnectPreserveOrdinaryTyping() {
        val keys = PhoneShortcuts()
        assertFalse(keys.key(30, true).consumed)
        assertFalse(keys.key(30, false).consumed)
        keys.key(56, true)
        assertEquals(PhoneAction.SWITCH_APP, keys.key(15, true).action)
        keys.key(15, false)
        keys.key(56, false)
        keys.key(125, true)
        assertEquals(PhoneAction.HOME, keys.key(32, true).action)
        keys.reset()
        assertNull(keys.key(125, false).action)
        assertEquals(PhoneAction.BACK, keys.key(1, true).action)
        assertTrue(keys.key(1, false).consumed)
        assertFalse(keys.key(29, true).consumed)
    }

    @Test fun altShiftSwitchesLanguageOncePerChordInEitherOrder() {
        val keys = PhoneShortcuts()
        // Alt then Shift
        assertNull(keys.key(56, true).action)
        val d1 = keys.key(42, true)
        assertTrue(d1.consumed)
        assertEquals(PhoneAction.SWITCH_LANGUAGE, d1.action)
        // Key repeat while held must not double-fire
        assertNull(keys.key(42, true).action)
        assertTrue(keys.key(42, false).consumed)
        keys.key(56, false)

        // Shift then Alt
        assertNull(keys.key(42, true).action)
        val d2 = keys.key(56, true)
        assertTrue(d2.consumed)
        assertEquals(PhoneAction.SWITCH_LANGUAGE, d2.action)
        keys.key(56, false)
        keys.key(42, false)

        // Ctrl+Alt+Shift must NOT trigger SWITCH_LANGUAGE (belongs to Ctrl+Alt+Shift+O)
        keys.key(29, true)
        keys.key(56, true)
        assertNull(keys.key(42, true).action)
        assertEquals(PhoneAction.AUTO_ROTATE, keys.key(24, true).action)
    }

    @Test fun ctrlFOpensUniversalAppSearchAndDoesNotBlockCtrlACV() {
        val keys = PhoneShortcuts()
        keys.key(29, true)
        val f = keys.key(33, true)
        assertTrue(f.consumed)
        assertEquals(PhoneAction.SEARCH_APPS, f.action)
        assertNull(keys.key(33, true).action)
        assertTrue(keys.key(33, false).consumed)

        // Ctrl+A (30), Ctrl+C (46), Ctrl+V (47), Ctrl+X (45), Ctrl+Z (44) pass through to Android apps
        for (scan in listOf(30, 46, 47, 45, 44)) {
            assertFalse("scan $scan should pass through", keys.key(scan, true).consumed)
            assertFalse("scan $scan release should pass through", keys.key(scan, false).consumed)
        }
        keys.key(29, false)
    }
}
