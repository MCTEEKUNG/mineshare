package com.mineshare.mobile

import android.Manifest
import android.content.Intent
import android.content.pm.PackageManager
import android.media.projection.MediaProjectionConfig
import android.media.projection.MediaProjectionManager
import android.os.Build
import android.os.Bundle
import android.view.WindowManager
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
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
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp

/**
 * One UI 9–aligned Quick Settings detail sheet opened on long-press of the MineShare QS tile
 * (QS_TILE_PREFERENCES). Follows the system's dynamic color palette, light/dark mode, and frosted
 * translucent blur-behind surface so it feels like a native Quick Panel card rather than an app modal.
 */
class TileQuickMenuActivity : ComponentActivity() {
    private var pendingAudioPeerId: String? = null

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
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        // Ask WindowManager for genuine frosted blur behind this sheet (matches One UI 9 Quick Panel).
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
                OneUiQuickSheet(
                    state = state,
                    dark = dark,
                    onTogglePower = ::togglePower,
                    onToggleReceive = { peer, enabled ->
                        BridgeState.command("audio_route") {
                            put("device_id", peer.id).put("send", peer.sendAudio).put("receive", enabled)
                        }
                    },
                    onToggleSend = ::toggleSendAudio,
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
        }
    }
}

@Composable
private fun OneUiQuickSheet(
    state: PhoneState,
    dark: Boolean,
    onTogglePower: () -> Unit,
    onToggleReceive: (PhonePeer, Boolean) -> Unit,
    onToggleSend: (PhonePeer) -> Unit,
    onOpenApp: () -> Unit,
    onDismiss: () -> Unit,
) {
    val scheme = MaterialTheme.colorScheme
    val active = state.running || state.accessibility || MineShareAccessibility.instance != null
    val connectedPeers = state.peers.filter { it.connected }
    val statusText = when {
        !active -> "ปิดอยู่"
        state.inputBackend == InputBackend.SHIZUKU -> "Shizuku · ไม่ต้องเปิด Accessibility"
        state.accessibility -> "Accessibility พร้อม"
        connectedPeers.isNotEmpty() -> "เชื่อมต่อ ${connectedPeers.size} เครื่อง"
        else -> "กำลังค้นหา…"
    }

    // One UI 9 frosted panel palette: soft neutral glass tint + subtle specular edge.
    val panelTint = if (dark) {
        scheme.surfaceContainerHigh.copy(alpha = 0.78f)
    } else {
        scheme.surfaceContainerLowest.copy(alpha = 0.84f)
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
        Column(
            Modifier
                .widthIn(max = 380.dp)
                .fillMaxWidth()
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
            // One UI 9 Quick Panel header: title left, pill status/toggle right.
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
