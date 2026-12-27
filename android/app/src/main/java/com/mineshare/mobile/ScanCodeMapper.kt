package com.mineshare.mobile

import android.view.KeyEvent

/** Pure evdev scan-code to Android KeyEvent mapping shared by Shizuku and Accessibility backends. */
object ScanCodeMapper {
    private const val MODIFIER_MASK =
        KeyEvent.META_CTRL_ON or KeyEvent.META_ALT_ON or KeyEvent.META_META_ON

    fun hasActiveModifier(metaState: Int): Boolean = (metaState and MODIFIER_MASK) != 0

    /**
     * Resolves a scan code on key-up even if the user released Ctrl/Alt a few milliseconds
     * before releasing the letter key (e.g. Ctrl+C -> Ctrl up -> C up), preventing stuck keys.
     */
    fun mapScanCodeForRelease(scan: Int, metaState: Int, heldKeys: Set<Int>): Int? {
        mapScanCode(scan, metaState)?.let { return it }
        val withCtrl = mapScanCode(scan, KeyEvent.META_CTRL_ON) ?: return null
        return withCtrl.takeIf { it in heldKeys }
    }

    fun mapScanCode(scan: Int, metaState: Int): Int? = when (scan) {
        1 -> KeyEvent.KEYCODE_ESCAPE
        14 -> KeyEvent.KEYCODE_DEL
        15 -> KeyEvent.KEYCODE_TAB
        28, 96 -> KeyEvent.KEYCODE_ENTER
        29, 97 -> KeyEvent.KEYCODE_CTRL_LEFT
        42, 54 -> KeyEvent.KEYCODE_SHIFT_LEFT
        56, 100 -> KeyEvent.KEYCODE_ALT_LEFT
        102 -> KeyEvent.KEYCODE_MOVE_HOME
        103 -> KeyEvent.KEYCODE_DPAD_UP
        104 -> KeyEvent.KEYCODE_PAGE_UP
        105 -> KeyEvent.KEYCODE_DPAD_LEFT
        106 -> KeyEvent.KEYCODE_DPAD_RIGHT
        107 -> KeyEvent.KEYCODE_MOVE_END
        108 -> KeyEvent.KEYCODE_DPAD_DOWN
        109 -> KeyEvent.KEYCODE_PAGE_DOWN
        111 -> KeyEvent.KEYCODE_FORWARD_DEL
        125, 126 -> KeyEvent.KEYCODE_META_LEFT
        else -> if (!hasActiveModifier(metaState)) null else when (scan) {
            30 -> KeyEvent.KEYCODE_A
            48 -> KeyEvent.KEYCODE_B
            46 -> KeyEvent.KEYCODE_C
            32 -> KeyEvent.KEYCODE_D
            18 -> KeyEvent.KEYCODE_E
            33 -> KeyEvent.KEYCODE_F
            34 -> KeyEvent.KEYCODE_G
            35 -> KeyEvent.KEYCODE_H
            23 -> KeyEvent.KEYCODE_I
            36 -> KeyEvent.KEYCODE_J
            37 -> KeyEvent.KEYCODE_K
            38 -> KeyEvent.KEYCODE_L
            50 -> KeyEvent.KEYCODE_M
            49 -> KeyEvent.KEYCODE_N
            24 -> KeyEvent.KEYCODE_O
            25 -> KeyEvent.KEYCODE_P
            16 -> KeyEvent.KEYCODE_Q
            19 -> KeyEvent.KEYCODE_R
            31 -> KeyEvent.KEYCODE_S
            20 -> KeyEvent.KEYCODE_T
            22 -> KeyEvent.KEYCODE_U
            47 -> KeyEvent.KEYCODE_V
            17 -> KeyEvent.KEYCODE_W
            45 -> KeyEvent.KEYCODE_X
            21 -> KeyEvent.KEYCODE_Y
            44 -> KeyEvent.KEYCODE_Z
            else -> null
        }
    }

    fun modifierFlag(keyCode: Int): Int = when (keyCode) {
        KeyEvent.KEYCODE_CTRL_LEFT -> KeyEvent.META_CTRL_ON or KeyEvent.META_CTRL_LEFT_ON
        KeyEvent.KEYCODE_SHIFT_LEFT -> KeyEvent.META_SHIFT_ON or KeyEvent.META_SHIFT_LEFT_ON
        KeyEvent.KEYCODE_ALT_LEFT -> KeyEvent.META_ALT_ON or KeyEvent.META_ALT_LEFT_ON
        KeyEvent.KEYCODE_META_LEFT -> KeyEvent.META_META_ON or KeyEvent.META_META_LEFT_ON
        else -> 0
    }

    fun updateMeta(metaState: Int, keyCode: Int, pressed: Boolean): Int {
        val flag = modifierFlag(keyCode)
        return if (pressed) metaState or flag else metaState and flag.inv()
    }

    /** Returns (keyCode, metaState) for single printable ASCII characters, or null for Unicode/Thai text. */
    fun mapAsciiChar(ch: Char): Pair<Int, Int>? = when (ch) {
        in 'a'..'z' -> (KeyEvent.KEYCODE_A + (ch - 'a')) to 0
        in 'A'..'Z' -> (KeyEvent.KEYCODE_A + (ch - 'A')) to KeyEvent.META_SHIFT_ON
        in '0'..'9' -> (KeyEvent.KEYCODE_0 + (ch - '0')) to 0
        ' ' -> KeyEvent.KEYCODE_SPACE to 0
        '.' -> KeyEvent.KEYCODE_PERIOD to 0
        ',' -> KeyEvent.KEYCODE_COMMA to 0
        '-' -> KeyEvent.KEYCODE_MINUS to 0
        '_' -> KeyEvent.KEYCODE_MINUS to KeyEvent.META_SHIFT_ON
        '=' -> KeyEvent.KEYCODE_EQUALS to 0
        '+' -> KeyEvent.KEYCODE_EQUALS to KeyEvent.META_SHIFT_ON
        '/' -> KeyEvent.KEYCODE_SLASH to 0
        '?' -> KeyEvent.KEYCODE_SLASH to KeyEvent.META_SHIFT_ON
        ';' -> KeyEvent.KEYCODE_SEMICOLON to 0
        ':' -> KeyEvent.KEYCODE_SEMICOLON to KeyEvent.META_SHIFT_ON
        '\'' -> KeyEvent.KEYCODE_APOSTROPHE to 0
        '"' -> KeyEvent.KEYCODE_APOSTROPHE to KeyEvent.META_SHIFT_ON
        '[' -> KeyEvent.KEYCODE_LEFT_BRACKET to 0
        '{' -> KeyEvent.KEYCODE_LEFT_BRACKET to KeyEvent.META_SHIFT_ON
        ']' -> KeyEvent.KEYCODE_RIGHT_BRACKET to 0
        '}' -> KeyEvent.KEYCODE_RIGHT_BRACKET to KeyEvent.META_SHIFT_ON
        '\\' -> KeyEvent.KEYCODE_BACKSLASH to 0
        '|' -> KeyEvent.KEYCODE_BACKSLASH to KeyEvent.META_SHIFT_ON
        '`' -> KeyEvent.KEYCODE_GRAVE to 0
        '~' -> KeyEvent.KEYCODE_GRAVE to KeyEvent.META_SHIFT_ON
        '!' -> KeyEvent.KEYCODE_1 to KeyEvent.META_SHIFT_ON
        '@' -> KeyEvent.KEYCODE_2 to KeyEvent.META_SHIFT_ON
        '#' -> KeyEvent.KEYCODE_3 to KeyEvent.META_SHIFT_ON
        '$' -> KeyEvent.KEYCODE_4 to KeyEvent.META_SHIFT_ON
        '%' -> KeyEvent.KEYCODE_5 to KeyEvent.META_SHIFT_ON
        '^' -> KeyEvent.KEYCODE_6 to KeyEvent.META_SHIFT_ON
        '&' -> KeyEvent.KEYCODE_7 to KeyEvent.META_SHIFT_ON
        '*' -> KeyEvent.KEYCODE_8 to KeyEvent.META_SHIFT_ON
        '(' -> KeyEvent.KEYCODE_9 to KeyEvent.META_SHIFT_ON
        ')' -> KeyEvent.KEYCODE_0 to KeyEvent.META_SHIFT_ON
        '<' -> KeyEvent.KEYCODE_COMMA to KeyEvent.META_SHIFT_ON
        '>' -> KeyEvent.KEYCODE_PERIOD to KeyEvent.META_SHIFT_ON
        else -> null
    }
}
