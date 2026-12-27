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
 * Cursor overlay shared by Accessibility and Shizuku backends.
 *
 * - For `TYPE_ACCESSIBILITY_OVERLAY`: uses a full-screen keep-alive FrameLayout moved via GPU
 *   `translationX`/`translationY` (zero per-frame relayouts).
 * - For `TYPE_APPLICATION_OVERLAY` (Shizuku mode): uses a small sprite-sized window offset by
 *   +2 px from the exact hotspot so it NEVER covers the click/scroll coordinate `(x, y)`. That
 *   prevents Android 12–17 `InputDispatcher` from setting `FLAG_WINDOW_IS_OBSCURED`, which apps
 *   like X (Twitter), installers, and permission dialogs drop.
 */
class CursorOverlayController(
    private val context: Context,
    private val windows: WindowManager,
    private val windowType: Int,
) {
    private val useSmallWindow: Boolean =
        windowType != WindowManager.LayoutParams.TYPE_ACCESSIBILITY_OVERLAY
    private val requiresOverlayPermission: Boolean =
        windowType == WindowManager.LayoutParams.TYPE_APPLICATION_OVERLAY

    private var host: FrameLayout? = null
    private var cursor: PointerArtwork? = null
    private var options = PointerOptions()

    val isAttached: Boolean get() = host?.isAttachedToWindow == true

    fun updateOptions(value: PointerOptions) {
        options = value.normalized()
        cursor?.options = options
    }

    @android.annotation.SuppressLint("RtlHardcoded")
    fun render(visualX: Float, visualY: Float): Boolean {
        if (requiresOverlayPermission && !Settings.canDrawOverlays(context)) {
            return false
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
                android.util.Log.i("MineShareInput", "cursor host add (type=$windowType small=$useSmallWindow) at ${visualX.toInt()},${visualY.toInt()}")
                val w = if (useSmallWindow) view.artworkWidth else WindowManager.LayoutParams.MATCH_PARENT
                val h = if (useSmallWindow) view.artworkHeight else WindowManager.LayoutParams.MATCH_PARENT
                val params = WindowManager.LayoutParams(
                    w,
                    h,
                    windowType,
                    WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE or
                        WindowManager.LayoutParams.FLAG_NOT_TOUCHABLE or
                        WindowManager.LayoutParams.FLAG_LAYOUT_IN_SCREEN or
                        WindowManager.LayoutParams.FLAG_LAYOUT_NO_LIMITS,
                    PixelFormat.TRANSLUCENT,
                ).apply {
                    gravity = Gravity.TOP or Gravity.LEFT
                    if (useSmallWindow) {
                        // Shift window slightly down-right so it never covers the exact (x, y) target.
                        x = (visualX + 2f).toInt()
                        y = (visualY + 2f).toInt()
                    }
                }
                windows.addView(currentHost, params)
            }
            if (currentHost.visibility != View.VISIBLE) currentHost.visibility = View.VISIBLE
            val childParams = view.layoutParams as FrameLayout.LayoutParams
            if (childParams.width != view.artworkWidth || childParams.height != view.artworkHeight) {
                childParams.width = view.artworkWidth
                childParams.height = view.artworkHeight
                view.layoutParams = childParams
            }
            if (useSmallWindow) {
                val params = currentHost.layoutParams as WindowManager.LayoutParams
                val nextX = (visualX + 2f).toInt()
                val nextY = (visualY + 2f).toInt()
                if (params.width != view.artworkWidth || params.height != view.artworkHeight ||
                    params.x != nextX || params.y != nextY
                ) {
                    params.width = view.artworkWidth
                    params.height = view.artworkHeight
                    params.x = nextX
                    params.y = nextY
                    windows.updateViewLayout(currentHost, params)
                }
            } else {
                val nextX = visualX - view.hotspotX
                val nextY = visualY - view.hotspotY
                if (view.translationX != nextX) view.translationX = nextX
                if (view.translationY != nextY) view.translationY = nextY
            }
            return true
        } catch (error: RuntimeException) {
            android.util.Log.w("MineShareInput", "cursor window needs reattachment", error)
            detachImmediate()
            return false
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
