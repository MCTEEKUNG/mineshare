package com.mineshare.mobile

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Test

class SearchGlassTest {
    @Test fun paneAlphaPreservesReadabilityContract() {
        assertEquals(0.66f, SearchGlass.paneAlpha(blurred = true), 0.0001f)
        assertEquals(0.56f, SearchGlass.paneAlpha(blurred = false), 0.0001f)
    }

    @Test fun searchGlassDisablesColoredGlowLeaks() {
        assertFalse(SearchGlass.USES_COLORED_GLOW)
    }
}
