package com.mineshare.mobile

import android.graphics.drawable.Drawable
import android.graphics.drawable.GradientDrawable
import android.graphics.drawable.InsetDrawable
import android.graphics.drawable.LayerDrawable

/**
 * Neutral dark surfaces for the native app-search overlay: a solid-charcoal translucent pane with a crisp
 * white hairline rim and zero colored glow leaks.
 */
object SearchGlass {
    private const val ARGB_ACCENT = 0xff4da3ff.toInt()
    const val USES_COLORED_GLOW = false

    fun paneAlpha(blurred: Boolean) = if (blurred) 0.66f else 0.56f
    const val DIM_WITH_BLUR = 0.22f
    const val DIM_WITHOUT_BLUR = 0.30f

    private fun argb(color: Int, alpha: Float) =
        (color and 0x00ffffff) or ((alpha * 255).toInt().coerceIn(0, 255) shl 24)

    private fun shape(
        radius: Float,
        vararg colors: Int,
        orientation: GradientDrawable.Orientation = GradientDrawable.Orientation.TOP_BOTTOM,
    ) = GradientDrawable(orientation, colors).apply {
        cornerRadius = radius
        shape = GradientDrawable.RECTANGLE
    }

    /** Crisp white hairline rim over a neutral charcoal/black translucent base — zero colored light leaks. */
    fun pane(radiusPx: Float, strokePx: Int, blurred: Boolean, @Suppress("UNUSED_PARAMETER") glowPx: Float): Drawable {
        val inner = (radiusPx - strokePx).coerceAtLeast(0f)
        val rim = shape(radiusPx, argb(0xffffffff.toInt(), 0.18f), argb(0xffffffff.toInt(), 0.06f))
        val base = shape(
            inner,
            argb(0xff0f0f0f.toInt(), paneAlpha(blurred)),
            argb(0xff1b1b1b.toInt(), paneAlpha(blurred)),
        )
        return LayerDrawable(arrayOf(rim, base)).apply {
            setLayerInset(1, strokePx, strokePx, strokePx, strokePx)
        }
    }

    /** Neutral matte pill control (search field, close button, result row) with a crisp border when selected. */
    fun control(radiusPx: Float, strokePx: Int, selected: Boolean, insetPx: Int = 0): Drawable {
        val inner = (radiusPx - strokePx).coerceAtLeast(0f)
        val rimColor = if (selected) argb(ARGB_ACCENT, 0.85f) else argb(0xffffffff.toInt(), 0.14f)
        val rim = shape(radiusPx, rimColor, rimColor)
        val fillColor = if (selected) argb(0xff383838.toInt(), 0.92f) else argb(0xff2b2b2b.toInt(), 0.82f)
        val fill = shape(inner, fillColor, fillColor)
        val layers = LayerDrawable(arrayOf(rim, fill)).apply {
            setLayerInset(1, strokePx, strokePx, strokePx, strokePx)
        }
        return if (insetPx > 0) InsetDrawable(layers, insetPx, insetPx / 2, insetPx, insetPx / 2) else layers
    }
}
