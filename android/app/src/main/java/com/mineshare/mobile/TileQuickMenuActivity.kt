package com.mineshare.mobile

import android.Manifest
import android.annotation.SuppressLint
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.graphics.PixelFormat
import android.media.projection.MediaProjectionConfig
import android.media.projection.MediaProjectionManager
import android.os.Build
import android.os.Bundle
import android.provider.Settings
import android.view.Gravity
import android.view.MotionEvent
import android.view.View
import android.view.WindowManager
import android.widget.FrameLayout
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.ComposeView
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleOwner
import androidx.lifecycle.LifecycleRegistry
import androidx.lifecycle.setViewTreeLifecycleOwner
import androidx.savedstate.SavedStateRegistry
import androidx.savedstate.SavedStateRegistryController
import androidx.savedstate.SavedStateRegistryOwner
import androidx.savedstate.setViewTreeSavedStateRegistryOwner
import kotlin.math.abs
import kotlin.math.roundToInt

/**
 * Non-focusable One UI 9 floating overlay sheet shown on long-press of the MineShare Quick Panel
 * tile. Because it uses a FLAG_NOT_FOCUSABLE overlay instead of a foreground Activity, the game
 * or video app running underneath never pauses or loses focus while you adjust DPI or audio.
 */
object QuickPanelOverlay {
    private var rootView: View? = null
    private var lifecycleOwner: OverlayLifecycleOwner? = null

    @SuppressLint("ClickableViewAccessibility")
    fun show(context: Context) {
        val appContext = context.applicationContext
        if (!Settings.canDrawOverlays(appContext)) return
        dismiss(appContext)
        PointerPreferences.initialize(appContext)

        val wm = appContext.getSystemService(WindowManager::class.java)
        val owner = OverlayLifecycleOwner()
        owner.onCreate()
        owner.onStart()
        owner.onResume()

        val compose = ComposeView(appContext).apply {
            setViewTreeLifecycleOwner(owner)
            setViewTreeSavedStateRegistryOwner(owner)
            setContent {
                val dark = isSystemInDarkTheme()
                val scheme = if (dark) dynamicDarkColorScheme(appContext) else dynamicLightColorScheme(appContext)
                MaterialTheme(colorScheme = scheme) {
                    val state by BridgeState.state.collectAsState()
                    val pointer by PointerPreferences.state.collectAsState()
                    OneUiQuickSheet(
                        state = state,
                        pointer = pointer,
                        dark = dark,
                        fullScreenScrim = false,
                        onTogglePower = { togglePowerFromOverlay(appContext) },
                        onToggleReceive = { peer, enabled ->
                            BridgeState.command("audio_route") {
                                put("device_id", peer.id).put("send", peer.sendAudio).put("receive", enabled)
                            }
                        },
                        onToggleSend = { peer -> toggleSendAudioFromOverlay(appContext, peer) },
                        onUpdatePointer = { PointerPreferences.update(it) },
                        onOpenApp = {
                            dismiss(appContext)
                            appContext.startActivity(
                                Intent(appContext, MainActivity::class.java)
                                    .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
                            )
                        },
                        onDismiss = { dismiss(appContext) },
                    )
                }
            }
        }

        val container = FrameLayout(appContext).apply {
            setViewTreeLifecycleOwner(owner)
            setViewTreeSavedStateRegistryOwner(owner)
            setOnTouchListener { _, event ->
                if (event.action == MotionEvent.ACTION_OUTSIDE) {
                    dismiss(appContext)
                    true
                } else {
                    false
                }
            }
            addView(
                compose,
                FrameLayout.LayoutParams(
                    FrameLayout.LayoutParams.WRAP_CONTENT,
                    FrameLayout.LayoutParams.WRAP_CONTENT,
                ),
            )
        }

        val density = appContext.resources.displayMetrics.density
        val params = WindowManager.LayoutParams(
            WindowManager.LayoutParams.WRAP_CONTENT,
            WindowManager.LayoutParams.WRAP_CONTENT,
            WindowManager.LayoutParams.TYPE_APPLICATION_OVERLAY,
            WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE or
                WindowManager.LayoutParams.FLAG_WATCH_OUTSIDE_TOUCH or
                WindowManager.LayoutParams.FLAG_BLUR_BEHIND,
            PixelFormat.TRANSLUCENT,
        ).apply {
            gravity = Gravity.TOP or Gravity.CENTER_HORIZONTAL
            y = (36 * density).toInt()
            blurBehindRadius = (40 * density).toInt()
        }

        runCatching {
            wm.addView(container, params)
            rootView = container
            lifecycleOwner = owner
        }.onFailure {
            owner.onDestroy()
        }
    }

    fun dismiss(context: Context) {
        val view = rootView ?: return
        rootView = null
        val owner = lifecycleOwner
        lifecycleOwner = null
        runCatching {
            context.applicationContext.getSystemService(WindowManager::class.java).removeViewImmediate(view)
        }
        owner?.onDestroy()
    }

    private fun togglePowerFromOverlay(context: Context) {
        val state = BridgeState.state.value
        val active = state.running || state.accessibility || MineShareAccessibility.instance != null
        if (active) {
            ConnectionPrefs.setPaused(context, true)
            MineShareAccessibility.instance?.shutdownForBankingMode()
            runCatching {
                context.startService(Intent(context, BridgeService::class.java).setAction("banking_mode_stop"))
            }
        } else {
            ConnectionPrefs.setPaused(context, false)
            runCatching { context.startForegroundService(Intent(context, BridgeService::class.java)) }
        }
    }

    private fun toggleSendAudioFromOverlay(context: Context, peer: PhonePeer) {
        if (peer.sendAudio && BridgeState.state.value.sharingAudio) {
            BridgeState.command("audio_route") {
                put("device_id", peer.id).put("send", false).put("receive", peer.receiveAudio)
            }
            return
        }
        if (BridgeState.state.value.sharingAudio) {
            BridgeState.command("audio_route") {
                put("device_id", peer.id).put("send", true).put("receive", peer.receiveAudio)
            }
            return
        }
        // MediaProjection requires an Activity result: dismiss overlay and open consent helper.
        dismiss(context)
        context.startActivity(
            Intent(context, TileQuickMenuActivity::class.java)
                .putExtra(TileQuickMenuActivity.EXTRA_START_AUDIO_PEER, peer.id)
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
        )
    }

    private class OverlayLifecycleOwner : LifecycleOwner, SavedStateRegistryOwner {
        private val registry = LifecycleRegistry(this)
        private val savedStateController = SavedStateRegistryController.create(this)
        override val lifecycle: Lifecycle get() = registry
        override val savedStateRegistry: SavedStateRegistry get() = savedStateController.savedStateRegistry

        fun onCreate() {
            savedStateController.performAttach()
            savedStateController.performRestore(null)
            registry.handleLifecycleEvent(Lifecycle.Event.ON_CREATE)
        }

        fun onStart() = registry.handleLifecycleEvent(Lifecycle.Event.ON_START)
        fun onResume() = registry.handleLifecycleEvent(Lifecycle.Event.ON_RESUME)
        fun onDestroy() {
            registry.handleLifecycleEvent(Lifecycle.Event.ON_PAUSE)
            registry.handleLifecycleEvent(Lifecycle.Event.ON_STOP)
            registry.handleLifecycleEvent(Lifecycle.Event.ON_DESTROY)
        }
    }
}

/**
 * Receives QS_TILE_PREFERENCES long-press from the Quick Panel. When overlay permission is
 * available, delegates immediately to [QuickPanelOverlay] and finishes so the foreground app
 * (game/video) never pauses. Also hosts MediaProjection consent when enabling audio capture.
 */
class TileQuickMenuActivity : ComponentActivity() {
    companion object {
        const val EXTRA_START_AUDIO_PEER = "start_audio_peer"
    }

    private var pendingAudioPeerId: String? = null
    private var finishAfterAudioConsent = false

    private val notificationPermission = registerForActivityResult(
        ActivityResultContracts.RequestMultiplePermissions(),
    ) { startServiceBridge() }

    private val recordAudioPermission = registerForActivityResult(
        ActivityResultContracts.RequestPermission(),
    ) { granted ->
        val peerId = pendingAudioPeerId
        if (granted && peerId != null) launchProjection(peerId)
        else {
            pendingAudioPeerId = null
            BridgeState.error("ยังไม่ได้อนุญาตบันทึกเสียง จึงยังไม่เริ่มแชร์เสียงมือถือ")
            if (finishAfterAudioConsent) finish()
        }
    }

    private val projectionLauncher = registerForActivityResult(
        ActivityResultContracts.StartActivityForResult(),
    ) { result ->
        val peerId = pendingAudioPeerId
        pendingAudioPeerId = null
        val peer = BridgeState.state.value.peers.firstOrNull { it.id == peerId && it.connected }
        if (result.resultCode == RESULT_OK && result.data != null && peer != null) {
            runCatching {
                startService(
                    Intent(this, BridgeService::class.java)
                        .setAction("capture")
                        .putExtra("result", result.resultCode)
                        .putExtra("data", result.data)
                        .putExtra("peer", peer.id)
                        .putExtra("receive", peer.receiveAudio),
                )
            }.onFailure { BridgeState.error("เริ่มแชร์เสียงไม่ได้: ${it.message}") }
        }
        if (finishAfterAudioConsent) finish()
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        PointerPreferences.initialize(this)

        val audioPeerId = intent?.getStringExtra(EXTRA_START_AUDIO_PEER)
        if (audioPeerId != null) {
            finishAfterAudioConsent = true
            pendingAudioPeerId = audioPeerId
            if (checkSelfPermission(Manifest.permission.RECORD_AUDIO) == PackageManager.PERMISSION_GRANTED) {
                launchProjection(audioPeerId)
            } else {
                recordAudioPermission.launch(Manifest.permission.RECORD_AUDIO)
            }
            return
        }

        // Fast path: show non-focusable floating overlay and finish immediately so the app
        // underneath (game/video) stays resumed and uninterrupted.
        if (Settings.canDrawOverlays(this)) {
            QuickPanelOverlay.show(applicationContext)
            finish()
            return
        }

        // Fallback when overlay permission is not granted: render as translucent dialog Activity.
        window.addFlags(WindowManager.LayoutParams.FLAG_BLUR_BEHIND)
        window.attributes = window.attributes.apply {
            blurBehindRadius = (48 * resources.displayMetrics.density).toInt()
        }
        setContent {
            val context = LocalContext.current
            val dark = isSystemInDarkTheme()
            val scheme = if (dark) dynamicDarkColorScheme(context) else dynamicLightColorScheme(context)
            MaterialTheme(colorScheme = scheme) {
                val state by BridgeState.state.collectAsState()
                val pointer by PointerPreferences.state.collectAsState()
                OneUiQuickSheet(
                    state = state,
                    pointer = pointer,
                    dark = dark,
                    fullScreenScrim = true,
                    onTogglePower = ::togglePower,
                    onToggleReceive = { peer, enabled ->
                        BridgeState.command("audio_route") {
                            put("device_id", peer.id).put("send", peer.sendAudio).put("receive", enabled)
                        }
                    },
                    onToggleSend = ::toggleSendAudio,
                    onUpdatePointer = { PointerPreferences.update(it) },
                    onOpenApp = {
                        startActivity(Intent(this, MainActivity::class.java))
                        finish()
                    },
                    onDismiss = { finish() },
                )
            }
        }
    }

    private fun togglePower() {
        val state = BridgeState.state.value
        val active = state.running || state.accessibility || MineShareAccessibility.instance != null
        if (active) {
            ConnectionPrefs.setPaused(this, true)
            MineShareAccessibility.instance?.shutdownForBankingMode()
            runCatching {
                startService(Intent(this, BridgeService::class.java).setAction("banking_mode_stop"))
            }
        } else {
            ConnectionPrefs.setPaused(this, false)
            val wanted = mutableListOf(Manifest.permission.POST_NOTIFICATIONS)
            if (Build.VERSION.SDK_INT >= 37) wanted += "android.permission.ACCESS_LOCAL_NETWORK"
            val missing = wanted.filter { checkSelfPermission(it) != PackageManager.PERMISSION_GRANTED }
            if (missing.isEmpty()) startServiceBridge() else notificationPermission.launch(missing.toTypedArray())
        }
    }

    private fun startServiceBridge() {
        runCatching { startForegroundService(Intent(this, BridgeService::class.java)) }
    }

    private fun toggleSendAudio(peer: PhonePeer) {
        if (peer.sendAudio && BridgeState.state.value.sharingAudio) {
            BridgeState.command("audio_route") {
                put("device_id", peer.id).put("send", false).put("receive", peer.receiveAudio)
            }
            return
        }
        if (BridgeState.state.value.sharingAudio) {
            BridgeState.command("audio_route") {
                put("device_id", peer.id).put("send", true).put("receive", peer.receiveAudio)
            }
            return
        }
        pendingAudioPeerId = peer.id
        if (checkSelfPermission(Manifest.permission.RECORD_AUDIO) == PackageManager.PERMISSION_GRANTED) {
            launchProjection(peer.id)
        } else {
            recordAudioPermission.launch(Manifest.permission.RECORD_AUDIO)
        }
    }

    private fun launchProjection(peerId: String) {
        if (BridgeState.state.value.peers.none { it.id == peerId && it.connected }) {
            pendingAudioPeerId = null
            if (finishAfterAudioConsent) finish()
            return
        }
        runCatching {
            val manager = getSystemService(MediaProjectionManager::class.java)
            projectionLauncher.launch(
                manager.createScreenCaptureIntent(MediaProjectionConfig.createConfigForDefaultDisplay()),
            )
        }.onFailure {
            pendingAudioPeerId = null
            BridgeState.error("เปิดหน้ายืนยันแชร์เสียงไม่ได้: ${it.message}")
            if (finishAfterAudioConsent) finish()
        }
    }
}

@Composable
private fun OneUiQuickSheet(
    state: PhoneState,
    pointer: PointerOptions,
    dark: Boolean,
    fullScreenScrim: Boolean,
    onTogglePower: () -> Unit,
    onToggleReceive: (PhonePeer, Boolean) -> Unit,
    onToggleSend: (PhonePeer) -> Unit,
    onUpdatePointer: (PointerOptions) -> Unit,
    onOpenApp: () -> Unit,
    onDismiss: () -> Unit,
) {
    val scheme = MaterialTheme.colorScheme
    val active = state.running || state.accessibility || MineShareAccessibility.instance != null
    val connectedPeers = state.peers.filter { it.connected }
    val statusText = when {
        !active -> "ปิดอยู่"
        state.inputBackend == InputBackend.SHIZUKU -> "Shizuku · เมาส์เนทีฟระบบ"
        state.accessibility -> "Accessibility พร้อม"
        connectedPeers.isNotEmpty() -> "เชื่อมต่อ ${connectedPeers.size} เครื่อง"
        else -> "กำลังค้นหา…"
    }

    // One UI 9 frosted panel palette: soft neutral glass tint + subtle specular edge.
    val panelTint = if (dark) {
        scheme.surfaceContainerHigh.copy(alpha = 0.84f)
    } else {
        scheme.surfaceContainerLowest.copy(alpha = 0.88f)
    }
    val innerTileTint = if (dark) {
        Color.White.copy(alpha = 0.08f)
    } else {
        Color.Black.copy(alpha = 0.05f)
    }
    val rimBrush = Brush.verticalGradient(
        listOf(
            Color.White.copy(alpha = if (dark) 0.20f else 0.72f),
            Color.White.copy(alpha = if (dark) 0.05f else 0.22f),
        ),
    )
    val sheetShape = RoundedCornerShape(32.dp)
    val tileShape = RoundedCornerShape(24.dp)

    val cardContent: @Composable () -> Unit = {
        Column(
            Modifier
                .widthIn(min = 320.dp, max = 380.dp)
                .clickable(
                    interactionSource = remember { MutableInteractionSource() },
                    indication = null,
                    onClick = {},
                )
                .clip(sheetShape)
                .background(panelTint, sheetShape)
                .border(1.dp, rimBrush, sheetShape)
                .padding(18.dp)
                .verticalScroll(rememberScrollState()),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            // One UI 9 Quick Panel header: title left, toggle right.
            Row(
                Modifier.fillMaxWidth(),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                    Text(
                        "MineShare",
                        style = MaterialTheme.typography.titleLarge,
                        fontWeight = FontWeight.SemiBold,
                        color = scheme.onSurface,
                    )
                    Text(
                        statusText,
                        style = MaterialTheme.typography.bodySmall,
                        color = scheme.onSurfaceVariant,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
                Switch(
                    checked = active,
                    onCheckedChange = { onTogglePower() },
                )
            }

            // Quick DPI / Pointer Sensitivity tile (instant live adjustment without leaving your app).
            val approxDpi = (800 * pointer.sensitivity).roundToInt()
            Column(
                Modifier
                    .fillMaxWidth()
                    .clip(tileShape)
                    .background(innerTileTint, tileShape)
                    .padding(horizontal = 16.dp, vertical = 12.dp),
                verticalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                Row(
                    Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.SpaceBetween,
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Text(
                        "ความไวเมาส์ (DPI)",
                        style = MaterialTheme.typography.labelLarge,
                        fontWeight = FontWeight.SemiBold,
                        color = scheme.onSurface,
                    )
                    Text(
                        "${(pointer.sensitivity * 100).roundToInt()}% (~$approxDpi DPI)",
                        style = MaterialTheme.typography.labelMedium,
                        color = scheme.primary,
                        fontWeight = FontWeight.SemiBold,
                    )
                }
                Slider(
                    value = pointer.sensitivity,
                    onValueChange = { onUpdatePointer(pointer.copy(sensitivity = it)) },
                    valueRange = 0.25f..3f,
                    modifier = Modifier.fillMaxWidth(),
                )
                Row(
                    Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()),
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    listOf(0.6f to "0.6×", 1.0f to "1.0×", 1.5f to "1.5×", 2.2f to "2.2×").forEach { (preset, label) ->
                        FilterChip(
                            selected = abs(pointer.sensitivity - preset) < 0.05f,
                            onClick = { onUpdatePointer(pointer.copy(sensitivity = preset)) },
                            label = { Text(label) },
                        )
                    }
                }
            }

            // Secondary rounded action pill mirrors One UI Quick Panel tile rows.
            Box(
                Modifier
                    .fillMaxWidth()
                    .clip(tileShape)
                    .background(if (active) scheme.primaryContainer.copy(alpha = 0.55f) else innerTileTint, tileShape)
                    .clickable(onClick = onTogglePower)
                    .padding(horizontal = 16.dp, vertical = 14.dp),
            ) {
                Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
                    Text(
                        if (active) "โหมดแอปธนาคาร (ปิดทั้งหมด)" else "เปิดใช้งาน MineShare",
                        style = MaterialTheme.typography.titleSmall,
                        fontWeight = FontWeight.SemiBold,
                        color = if (active) scheme.onPrimaryContainer else scheme.onSurface,
                    )
                    Text(
                        if (active) "หยุดบริการ ปิด Accessibility และซ่อนเคอร์เซอร์ทันที"
                        else "เชื่อมต่อกับคอมพิวเตอร์ที่จับคู่ไว้",
                        style = MaterialTheme.typography.bodySmall,
                        color = if (active) scheme.onPrimaryContainer.copy(alpha = 0.78f) else scheme.onSurfaceVariant,
                    )
                }
            }

            if (connectedPeers.isNotEmpty()) {
                connectedPeers.forEach { peer ->
                    Column(
                        Modifier
                            .fillMaxWidth()
                            .clip(tileShape)
                            .background(innerTileTint, tileShape)
                            .padding(horizontal = 16.dp, vertical = 12.dp),
                        verticalArrangement = Arrangement.spacedBy(4.dp),
                    ) {
                        Text(
                            peer.name,
                            style = MaterialTheme.typography.labelLarge,
                            fontWeight = FontWeight.SemiBold,
                            color = scheme.onSurface,
                        )
                        OneUiSwitchRow(
                            label = "เสียงคอมพิวเตอร์ → มือถือ",
                            checked = peer.receiveAudio,
                            onChange = { onToggleReceive(peer, it) },
                        )
                        OneUiSwitchRow(
                            label = "เสียงมือถือ → คอมพิวเตอร์",
                            checked = peer.sendAudio && state.sharingAudio,
                            onChange = { onToggleSend(peer) },
                        )
                    }
                }
            } else if (active) {
                Text(
                    "ยังไม่มีเครื่องที่เชื่อมต่อ — เปิดแอปเพื่อเลือกอุปกรณ์",
                    style = MaterialTheme.typography.bodySmall,
                    color = scheme.onSurfaceVariant,
                    modifier = Modifier.padding(horizontal = 4.dp),
                )
            }

            Row(
                Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                TextButton(
                    onClick = onOpenApp,
                    shape = CircleShape,
                    modifier = Modifier.weight(1f),
                ) {
                    Text("รายละเอียด", color = scheme.onSurface, fontWeight = FontWeight.Medium)
                }
                TextButton(
                    onClick = onDismiss,
                    shape = CircleShape,
                    modifier = Modifier.weight(1f),
                ) {
                    Text("เสร็จสิ้น", color = scheme.primary, fontWeight = FontWeight.SemiBold)
                }
            }
        }
    }

    if (fullScreenScrim) {
        Box(
            Modifier
                .fillMaxSize()
                .clickable(
                    interactionSource = remember { MutableInteractionSource() },
                    indication = null,
                    onClick = onDismiss,
                )
                .windowInsetsPadding(WindowInsets.safeDrawing)
                .padding(horizontal = 18.dp, vertical = 20.dp),
            contentAlignment = Alignment.TopCenter,
        ) {
            cardContent()
        }
    } else {
        Box(Modifier.padding(horizontal = 12.dp, vertical = 8.dp)) {
            cardContent()
        }
    }
}

@Composable
private fun OneUiSwitchRow(label: String, checked: Boolean, onChange: (Boolean) -> Unit) {
    Row(
        Modifier
            .fillMaxWidth()
            .heightIn(min = 44.dp)
            .toggleable(value = checked, role = Role.Switch, onValueChange = onChange),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(
            label,
            Modifier.weight(1f).padding(end = 8.dp),
            style = MaterialTheme.typography.bodyMedium,
            color = MaterialTheme.colorScheme.onSurface,
        )
        Switch(checked = checked, onCheckedChange = null)
    }
}
