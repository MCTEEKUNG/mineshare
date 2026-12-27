package com.mineshare.mobile

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawWithCache
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.PointMode
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.unit.dp

/** Desktop-aligned OLED black and matte neutral surface tokens (matches ui/src/index.css). */
object MineShareTokens {
    val Canvas = Color(0xFF000000)
    val Sidebar = Color(0xFF1B1B1B)
    val Panel = Color(0xFF2B2B2B)
    val Elevated = Color(0xFF383838)
    val Border = Color(0xFF262626)
    val Hairline = Color.White.copy(alpha = 0.08f)
    val ControlBorder = Color(0xFF6B6B6B)
    val Accent = Color(0xFF4DA3FF)
    val OnAccent = Color(0xFF05111F)
    val AccentSoft = Color(0xFF4DA3FF).copy(alpha = 0.14f)
    val Pill = Color(0xFFF5F5F5)
    val OnPill = Color(0xFF0A0A0A)
    val TextPrimary = Color(0xFFF5F5F5)
    val TextMuted = Color(0xFFB3B3B3)
    val Success = Color(0xFF8FE0B0)
    val Warning = Color(0xFFF2C879)
    val Error = Color(0xFFFF9C97)
    val DotGrid = Color.White.copy(alpha = 0.14f)
}

private val MineShareColors = darkColorScheme(
    primary = MineShareTokens.Accent,
    onPrimary = MineShareTokens.OnAccent,
    primaryContainer = Color(0xFF0D3B66),
    onPrimaryContainer = Color(0xFFD3E7FF),
    secondary = Color(0xFFA9C4E4),
    onSecondary = Color(0xFF12304D),
    secondaryContainer = MineShareTokens.Elevated,
    onSecondaryContainer = MineShareTokens.TextPrimary,
    tertiary = MineShareTokens.Success,
    onTertiary = Color(0xFF052012),
    tertiaryContainer = Color(0xFF163826),
    onTertiaryContainer = MineShareTokens.Success,
    background = MineShareTokens.Canvas,
    onBackground = MineShareTokens.TextPrimary,
    surface = MineShareTokens.Sidebar,
    onSurface = MineShareTokens.TextPrimary,
    surfaceVariant = MineShareTokens.Panel,
    onSurfaceVariant = MineShareTokens.TextMuted,
    surfaceTint = Color.Transparent,
    surfaceDim = MineShareTokens.Canvas,
    surfaceBright = MineShareTokens.Elevated,
    surfaceContainerLowest = MineShareTokens.Canvas,
    surfaceContainerLow = MineShareTokens.Sidebar,
    surfaceContainer = MineShareTokens.Panel,
    surfaceContainerHigh = MineShareTokens.Elevated,
    surfaceContainerHighest = Color(0xFF444444),
    outline = MineShareTokens.ControlBorder,
    outlineVariant = MineShareTokens.Border,
    error = MineShareTokens.Error,
    onError = Color(0xFF3F0A0A),
    errorContainer = Color(0xFF4A1515),
    onErrorContainer = Color(0xFFFFDAD6),
    inverseSurface = MineShareTokens.Pill,
    inverseOnSurface = MineShareTokens.OnPill,
    inversePrimary = Color(0xFF0B63C5),
    scrim = Color.Black,
)

@Composable
fun MineShareTheme(content: @Composable () -> Unit) {
    MaterialTheme(colorScheme = MineShareColors, content = content)
}

val PanelShape = RoundedCornerShape(28.dp)
val SidebarShape = RoundedCornerShape(28.dp)

/** Solid OLED black canvas with zero colored glows and an optional subtle white dot grid for wide layouts. */
@Composable
fun SolidCanvas(
    modifier: Modifier = Modifier,
    showDotGrid: Boolean = false,
    content: @Composable BoxScope.() -> Unit,
) {
    Box(
        modifier
            .fillMaxSize()
            .background(MineShareTokens.Canvas)
            .drawWithCache {
                if (!showDotGrid) {
                    onDrawBehind {}
                } else {
                    val spacing = 16.dp.toPx()
                    val strokeWidth = 2.dp.toPx()
                    val cols = ((size.width - spacing / 2f) / spacing).toInt().coerceAtLeast(0) + 1
                    val rows = ((size.height - spacing / 2f) / spacing).toInt().coerceAtLeast(0) + 1
                    val points = ArrayList<Offset>(cols * rows)
                    var x = spacing / 2f
                    while (x < size.width) {
                        var y = spacing / 2f
                        while (y < size.height) {
                            points.add(Offset(x, y))
                            y += spacing
                        }
                        x += spacing
                    }
                    onDrawBehind {
                        drawPoints(
                            points = points,
                            pointMode = PointMode.Points,
                            color = MineShareTokens.DotGrid,
                            strokeWidth = strokeWidth,
                            cap = StrokeCap.Round,
                        )
                    }
                }
            }
    ) {
        CompositionLocalProvider(LocalContentColor provides MineShareTokens.TextPrimary) { content() }
    }
}

/** Crisp matte surface card with a subtle neutral hairline border (zero colored glow). */
fun Modifier.surfacePanel(
    shape: Shape = PanelShape,
    containerColor: Color = MineShareTokens.Panel,
    borderColor: Color = MineShareTokens.Hairline,
): Modifier = clip(shape)
    .background(containerColor, shape)
    .border(1.dp, borderColor, shape)
