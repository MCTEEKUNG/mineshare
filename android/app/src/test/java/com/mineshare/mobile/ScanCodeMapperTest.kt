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
        assertEquals(KeyEvent.KEYCODE_C, ScanCodeMapper.mapScanCode(46, KeyEvent.META_CTRL_ON))
        assertEquals(KeyEvent.KEYCODE_V, ScanCodeMapper.mapScanCode(47, KeyEvent.META_CTRL_ON))
    }

    @Test fun asciiCharsMapDirectlyAndThaiReturnsNullForClipboardPaste() {
        assertEquals(KeyEvent.KEYCODE_A to 0, ScanCodeMapper.mapAsciiChar('a'))
        assertEquals(KeyEvent.KEYCODE_A to KeyEvent.META_SHIFT_ON, ScanCodeMapper.mapAsciiChar('A'))
        assertEquals(KeyEvent.KEYCODE_SPACE to 0, ScanCodeMapper.mapAsciiChar(' '))
        assertNull(ScanCodeMapper.mapAsciiChar('ก'))
        assertNull(ScanCodeMapper.mapAsciiChar('ไ'))
    }
}
