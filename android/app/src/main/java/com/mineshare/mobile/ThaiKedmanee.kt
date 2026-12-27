package com.mineshare.mobile

/**
 * Bidirectional US QWERTY <-> Thai Kedmanee layout translator for remote `Alt + Shift`
 * language switching when the host OS (Windows/Ubuntu) keeps its own layout locked during
 * Remote input forwarding.
 */
object ThaiKedmanee {
    private const val EN_CHARS =
        "`1234567890-=qwertyuiop[]\\asdfghjkl;'zxcvbnm,./" +
            "~!@#\$%^&*()_+QWERTYUIOP{}|ASDFGHJKL:\"ZXCVBNM<>?"
    private const val TH_CHARS =
        "_ๅ/-ภถุึคตจขชๆไำพะัีรนยบลฃฟหกดเ้่าสวงผปแอิืทมใฝ" +
            "%+๑๒๓๔ู฿๕๖๗๘๙๐\"ฎฑธํ๊ณฯญฐ,ฅฤฆฏโฌ็๋ษศซ.()ฉฮฺ์?ฒฬฦ"

    private val enToTh: Map<Char, Char> = buildMap {
        for (i in EN_CHARS.indices) put(EN_CHARS[i], TH_CHARS[i])
    }
    private val thToEn: Map<Char, Char> = buildMap {
        for (i in TH_CHARS.indices) putIfAbsent(TH_CHARS[i], EN_CHARS[i])
    }

    /** Flips EN -> TH or TH -> EN per character when remote language toggle is active. */
    fun flip(text: String): String {
        if (text.isEmpty()) return text
        val out = StringBuilder(text.length)
        for (ch in text) {
            out.append(enToTh[ch] ?: thToEn[ch] ?: ch)
        }
        return out.toString()
    }
}
