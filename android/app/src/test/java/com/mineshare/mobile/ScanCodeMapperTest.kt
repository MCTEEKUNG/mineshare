package com.mineshare.mobile

import android.view.KeyEvent
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class ScanCodeMapperTest {
    @Test fun navigationAndModifierScanCodesMapWithoutModifiers() {
        assertEquals(KeyEvent.KEYCODE_ESCAPE, ScanCodeMapper.mapScanCode(1, 0))
        assertEquals(KeyEvent.KEYCODE_DEL, ScanCodeMapper.mapScanCode(14, 0))
        assertEquals(KeyEvent.KEYCODE_ENTER, ScanCodeMapper.mapScanCode(28, 0))
        assertEquals(KeyEvent.KEYCODE_CTRL_LEFT, ScanCodeMapper.mapScanCode(29, 0))
    }

    @Test fun letterScanCodesOnlyMapWhenModifierIsHeld() {
        assertNull(ScanCodeMapper.mapScanCode(46, 0))
        assertEquals(KeyEvent.KEYCODE_A, ScanCodeMapper.mapScanCode(30, KeyEvent.META_CTRL_ON))
        assertEquals(KeyEvent.KEYCODE_C, ScanCodeMapper.mapScanCode(46, KeyEvent.META_CTRL_ON))
        assertEquals(KeyEvent.KEYCODE_V, ScanCodeMapper.mapScanCode(47, KeyEvent.META_CTRL_ON))
        assertEquals(KeyEvent.KEYCODE_X, ScanCodeMapper.mapScanCode(45, KeyEvent.META_CTRL_ON))
        assertEquals(KeyEvent.KEYCODE_Z, ScanCodeMapper.mapScanCode(44, KeyEvent.META_CTRL_ON))
    }

    @Test fun releaseMapsHeldLetterEvenAfterCtrlWasReleasedFirst() {
        val held = setOf(KeyEvent.KEYCODE_C)
        assertEquals(KeyEvent.KEYCODE_C, ScanCodeMapper.mapScanCodeForRelease(46, 0, held))
        assertNull(ScanCodeMapper.mapScanCodeForRelease(47, 0, held))
    }

    @Test fun modifierFlagsIncludeLeftSideBitForAndroidShortcutCompatibility() {
        assertEquals(KeyEvent.META_CTRL_ON or KeyEvent.META_CTRL_LEFT_ON, ScanCodeMapper.modifierFlag(KeyEvent.KEYCODE_CTRL_LEFT))
        assertEquals(KeyEvent.META_SHIFT_ON or KeyEvent.META_SHIFT_LEFT_ON, ScanCodeMapper.modifierFlag(KeyEvent.KEYCODE_SHIFT_LEFT))
        assertEquals(KeyEvent.META_ALT_ON or KeyEvent.META_ALT_LEFT_ON, ScanCodeMapper.modifierFlag(KeyEvent.KEYCODE_ALT_LEFT))
        assertEquals(KeyEvent.META_META_ON or KeyEvent.META_META_LEFT_ON, ScanCodeMapper.modifierFlag(KeyEvent.KEYCODE_META_LEFT))
    }

    @Test fun asciiCharsMapDirectlyAndThaiReturnsNullForClipboardPaste() {
        assertEquals(KeyEvent.KEYCODE_A to 0, ScanCodeMapper.mapAsciiChar('a'))
        assertEquals(KeyEvent.KEYCODE_A to KeyEvent.META_SHIFT_ON, ScanCodeMapper.mapAsciiChar('A'))
        assertEquals(KeyEvent.KEYCODE_SPACE to 0, ScanCodeMapper.mapAsciiChar(' '))
        assertNull(ScanCodeMapper.mapAsciiChar('ก'))
        assertNull(ScanCodeMapper.mapAsciiChar('ไ'))
    }
}
