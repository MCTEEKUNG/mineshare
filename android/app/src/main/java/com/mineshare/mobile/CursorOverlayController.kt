package com.mineshare.mobile

import android.content.Context
import android.graphics.PixelFormat
import android.os.Build
import android.provider.Settings
import android.view.Gravity
import android.view.View
import android.view.WindowManager
import android.widget.FrameLayout

/**
 * Keep-alive, zero-relayout full-screen cursor overlay shared by Accessibility and Shizuku backends.
 * Moves [PointerArtwork] via GPU translationX/translationY rather than WindowManager.updateViewLayout.
 */
class CursorOverlayController(
    private val context: Context,
    private val windows: WindowManager,
    private val windowType: Int,
) {
    private var host: FrameLayout? = null
    private var cursor: PointerArtwork? = null
    private var options = PointerOptions()

    val isAttached: Boolean get() = host?.isAttachedToWindow == true

    fun updateOptions(value: PointerOptions) {
        options = value.normalized()
        cursor?.options = options
    }

    @android.annotation.SuppressLint("RtlHardcoded")
    fun render(visualX: Float, visualY: Float) {
        if (windowType == WindowManager.LayoutParams.TYPE_APPLICATION_OVERLAY && !Settings.canDrawOverlays(context)) {
            return
        }
        try {
            var currentHost = host
            var view = cursor
            if (currentHost == null || view == null) {
                view = PointerArtwork(context).also {
                    it.options = options
                    if (Build.VERSION.SDK_INT >= 35) {
                        it.requestedFrameRate = View.REQUESTED_FRAME_RATE_CATEGORY_HIGH
                    }
                }
                currentHost = FrameLayout(context).apply {
                    isClickable = false
                    isFocusable = false
                    clipChildren = false
                    clipToPadding = false
                    addView(
                        view,
                        FrameLayout.LayoutParams(
                            view.artworkWidth,
                            view.artworkHeight,
                            Gravity.TOP or Gravity.LEFT,
                        ),
                    )
                }
                host = currentHost
                cursor = view
                android.util.Log.i("MineShareInput", "cursor host add (type=$windowType) at ${visualX.toInt()},${visualY.toInt()}")
                windows.addView(
                    currentHost,
                    WindowManager.LayoutParams(
                        WindowManager.LayoutParams.MATCH_PARENT,
                        WindowManager.LayoutParams.MATCH_PARENT,
                        windowType,
                        WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE or
                            WindowManager.LayoutParams.FLAG_NOT_TOUCHABLE or
                            WindowManager.LayoutParams.FLAG_LAYOUT_IN_SCREEN or
                            WindowManager.LayoutParams.FLAG_LAYOUT_NO_LIMITS,
                        PixelFormat.TRANSLUCENT,
                    ).apply { gravity = Gravity.TOP or Gravity.LEFT },
                )
            }
            if (currentHost.visibility != View.VISIBLE) currentHost.visibility = View.VISIBLE
            val childParams = view.layoutParams as FrameLayout.LayoutParams
            if (childParams.width != view.artworkWidth || childParams.height != view.artworkHeight) {
                childParams.width = view.artworkWidth
                childParams.height = view.artworkHeight
                view.layoutParams = childParams
            }
            val nextX = visualX - view.hotspotX
            val nextY = visualY - view.hotspotY
            if (view.translationX != nextX) view.translationX = nextX
            if (view.translationY != nextY) view.translationY = nextY
        } catch (error: RuntimeException) {
            android.util.Log.w("MineShareInput", "cursor window needs reattachment", error)
            detachImmediate()
        }
    }

    fun hide() {
        host?.visibility = View.GONE
    }

    fun detachImmediate() {
        host?.let { runCatching { windows.removeViewImmediate(it) } }
        host = null
        cursor = null
    }
}
