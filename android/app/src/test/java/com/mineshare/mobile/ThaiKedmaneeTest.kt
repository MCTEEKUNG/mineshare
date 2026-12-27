package com.mineshare.mobile

import org.junit.Assert.assertEquals
import org.junit.Test

class ThaiKedmaneeTest {
    @Test fun flipsEnglishToThaiKedmaneeAndBack() {
        assertEquals("ก", ThaiKedmanee.flip("d"))
        assertEquals("ด", ThaiKedmanee.flip("f"))
        assertEquals("า", ThaiKedmanee.flip("k"))
        assertEquals("สวัสดี", ThaiKedmanee.flip("l;ylfu"))
        // Reverse: Thai -> English
        assertEquals("d", ThaiKedmanee.flip("ก"))
        assertEquals("l;ylfu", ThaiKedmanee.flip("สวัสดี"))
        // Space and unmapped characters pass through unchanged
        assertEquals(" ", ThaiKedmanee.flip(" "))
        assertEquals("", ThaiKedmanee.flip(""))
    }
}
