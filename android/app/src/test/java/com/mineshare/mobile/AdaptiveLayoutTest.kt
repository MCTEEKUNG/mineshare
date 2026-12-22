package com.mineshare.mobile

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class AdaptiveLayoutTest {
    @Test fun foldedCoverScreenUsesCompactSingleColumn() {
        val spec = classifyDashboardLayout(widthDp = 360f, heightDp = 800f, fontScale = 1f)
        assertEquals(DashboardLayoutMode.COMPACT, spec.mode)
        assertEquals(0, spec.sidebarWidthDp)
        assertEquals(1, spec.gridColumns)
        assertFalse(spec.showDotGrid)
    }

    @Test fun unfoldedZFoldUsesExpandedSidebarAndTwoColumns() {
        val spec = classifyDashboardLayout(widthDp = 768f, heightDp = 900f, fontScale = 1f)
        assertEquals(DashboardLayoutMode.EXPANDED_SIDEBAR, spec.mode)
        assertEquals(220, spec.sidebarWidthDp)
        assertEquals(2, spec.gridColumns)
        assertTrue(spec.showDotGrid)
    }

    @Test fun shallowLandscapeUsesNarrowSidebar() {
        val spec = classifyDashboardLayout(widthDp = 800f, heightDp = 360f, fontScale = 1f)
        assertEquals(DashboardLayoutMode.SHALLOW_SIDEBAR, spec.mode)
        assertEquals(188, spec.sidebarWidthDp)
        assertEquals(2, spec.gridColumns)
    }

    @Test fun largeFontScaleCollapsesGridToSingleColumnEvenWhenUnfolded() {
        val spec = classifyDashboardLayout(widthDp = 768f, heightDp = 900f, fontScale = 1.5f)
        assertEquals(DashboardLayoutMode.EXPANDED_SIDEBAR, spec.mode)
        assertEquals(1, spec.gridColumns)
    }

    @Test fun breakpointAt600DpSwitchesToSidebarWithSingleColumnUntilWideEnough() {
        val compact = classifyDashboardLayout(599f, 800f)
        assertEquals(DashboardLayoutMode.COMPACT, compact.mode)
        assertEquals(1, compact.gridColumns)

        val narrowSidebar = classifyDashboardLayout(600f, 800f)
        assertEquals(DashboardLayoutMode.EXPANDED_SIDEBAR, narrowSidebar.mode)
        assertEquals(1, narrowSidebar.gridColumns)

        val wideSidebar = classifyDashboardLayout(740f, 800f)
        assertEquals(DashboardLayoutMode.EXPANDED_SIDEBAR, wideSidebar.mode)
        assertEquals(2, wideSidebar.gridColumns)
    }
}
