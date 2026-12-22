package com.mineshare.mobile

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp

enum class DashboardLayoutMode {
    COMPACT,
    EXPANDED_SIDEBAR,
    SHALLOW_SIDEBAR,
}

data class DashboardLayoutSpec(
    val mode: DashboardLayoutMode,
    val sidebarWidthDp: Int,
    val gridColumns: Int,
    val showDotGrid: Boolean,
)

fun classifyDashboardLayout(
    widthDp: Float,
    heightDp: Float,
    fontScale: Float = 1f,
): DashboardLayoutSpec {
    if (widthDp < 600f) {
        return DashboardLayoutSpec(
            mode = DashboardLayoutMode.COMPACT,
            sidebarWidthDp = 0,
            gridColumns = 1,
            showDotGrid = false,
        )
    }
    val columns = if (fontScale < 1.5f) 2 else 1
    return if (heightDp < 480f) {
        DashboardLayoutSpec(
            mode = DashboardLayoutMode.SHALLOW_SIDEBAR,
            sidebarWidthDp = 188,
            gridColumns = columns,
            showDotGrid = true,
        )
    } else {
        DashboardLayoutSpec(
            mode = DashboardLayoutMode.EXPANDED_SIDEBAR,
            sidebarWidthDp = 220,
            gridColumns = columns,
            showDotGrid = true,
        )
    }
}

@Composable
fun <T> AdaptiveCardGrid(
    items: List<T>,
    columns: Int,
    horizontalSpacing: Dp = 16.dp,
    verticalSpacing: Dp = 16.dp,
    modifier: Modifier = Modifier,
    itemContent: @Composable (T) -> Unit,
) {
    val safeColumns = columns.coerceAtLeast(1)
    if (safeColumns == 1) {
        Column(modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(verticalSpacing)) {
            items.forEach { itemContent(it) }
        }
        return
    }
    Column(modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(verticalSpacing)) {
        items.chunked(safeColumns).forEach { rowItems ->
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(horizontalSpacing)) {
                rowItems.forEach { item ->
                    Box(Modifier.weight(1f)) { itemContent(item) }
                }
                repeat(safeColumns - rowItems.size) {
                    Spacer(Modifier.weight(1f))
                }
            }
        }
    }
}
