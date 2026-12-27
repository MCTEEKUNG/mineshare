package com.mineshare.mobile

import android.Manifest
import android.content.Intent
import android.content.pm.PackageManager
import android.media.projection.MediaProjectionConfig
import android.media.projection.MediaProjectionManager
import android.os.Build
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp

/**
 * Compact OLED quick-control popup opened when the user long-presses the MineShare Quick Settings
 * tile (QS_TILE_PREFERENCES). Allows toggling MineShare power/Banking Mode and per-device audio
 * sharing without leaving the current app.
 */
class TileQuickMenuActivity : ComponentActivity() {
    private var pendingAudioPeerId: String? = null

    private val notificationPermission = registerForActivityResult(
        ActivityResultContracts.RequestMultiplePermissions(),
    ) {
        startServiceBridge()
    }

    private val recordAudioPermission = registerForActivityResult(
        ActivityResultContracts.RequestPermission(),
    ) { granted ->
        val peerId = pendingAudioPeerId
        if (granted && peerId != null) {
            launchProjection(peerId)
        } else {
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
            }.onFailure {
                BridgeState.error("เริ่มแชร์เสียงไม่ได้: ${it.message}")
            }
        }
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        setContent {
            MineShareTheme {
                val state by BridgeState.state.collectAsState()
                QuickTileMenuContent(
                    state = state,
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
private fun QuickTileMenuContent(
    state: PhoneState,
    onTogglePower: () -> Unit,
    onToggleReceive: (PhonePeer, Boolean) -> Unit,
    onToggleSend: (PhonePeer) -> Unit,
    onOpenApp: () -> Unit,
    onDismiss: () -> Unit,
) {
    val active = state.running || state.accessibility || MineShareAccessibility.instance != null
    val connectedPeers = state.peers.filter { it.connected }
    val statusText = when {
        !active -> "ปิดอยู่"
        state.inputBackend == InputBackend.SHIZUKU -> "Shizuku พร้อม · ไม่ต้องเปิด Accessibility"
        state.accessibility -> "Accessibility พร้อม"
        connectedPeers.isNotEmpty() -> "เชื่อมต่อ ${connectedPeers.size} เครื่อง"
        else -> "กำลังค้นหาอุปกรณ์…"
    }
    val dotColor = when {
        !active -> MineShareTokens.TextMuted
        connectedPeers.isNotEmpty() -> MineShareTokens.Success
        else -> MineShareTokens.Accent
    }

    Box(
        Modifier
            .fillMaxSize()
            .clickable(
                interactionSource = remember { MutableInteractionSource() },
                indication = null,
                onClick = onDismiss,
            )
            .padding(horizontal = 20.dp, vertical = 32.dp),
        contentAlignment = Alignment.Center,
    ) {
        Column(
            Modifier
                .widthIn(max = 420.dp)
                .fillMaxWidth()
                .clickable(
                    interactionSource = remember { MutableInteractionSource() },
                    indication = null,
                    onClick = {},
                )
                .surfacePanel(PanelShape, MineShareTokens.Sidebar, MineShareTokens.Hairline)
                .padding(20.dp)
                .verticalScroll(rememberScrollState()),
            verticalArrangement = Arrangement.spacedBy(14.dp),
        ) {
            Row(
                Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                    Text(
                        "MineShare",
                        style = MaterialTheme.typography.titleLarge,
                        fontWeight = FontWeight.Bold,
                        color = MineShareTokens.TextPrimary,
                    )
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(6.dp),
                    ) {
                        Box(Modifier.size(7.dp).clip(CircleShape).background(dotColor))
                        Text(
                            statusText,
                            style = MaterialTheme.typography.bodySmall,
                            color = MineShareTokens.TextMuted,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                }
            }

            if (active) {
                OutlinedButton(
                    onClick = onTogglePower,
                    shape = CircleShape,
                    border = androidx.compose.foundation.BorderStroke(1.dp, MineShareTokens.Error.copy(alpha = 0.55f)),
                    modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp),
                ) {
                    Text("ปิดทั้งหมด (โหมดแอปธนาคาร)", color = MineShareTokens.Error, fontWeight = FontWeight.SemiBold)
                }
            } else {
                Button(
                    onClick = onTogglePower,
                    shape = CircleShape,
                    modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp),
                ) {
                    Text("เปิดใช้งาน MineShare", fontWeight = FontWeight.Bold)
                }
            }

            if (connectedPeers.isNotEmpty()) {
                HorizontalDivider(color = MineShareTokens.Border)
                Text(
                    "แชร์เสียง",
                    style = MaterialTheme.typography.labelLarge,
                    color = MineShareTokens.TextMuted,
                )
                connectedPeers.forEach { peer ->
                    Column(
                        Modifier
                            .fillMaxWidth()
                            .surfacePanel(
                                androidx.compose.foundation.shape.RoundedCornerShape(20.dp),
                                MineShareTokens.Panel,
                                MineShareTokens.Hairline,
                            )
                            .padding(horizontal = 16.dp, vertical = 12.dp),
                        verticalArrangement = Arrangement.spacedBy(4.dp),
                    ) {
                        Text(
                            peer.name,
                            style = MaterialTheme.typography.titleSmall,
                            fontWeight = FontWeight.SemiBold,
                            color = MineShareTokens.TextPrimary,
                        )
                        QuickTileSwitch(
                            label = "เสียงคอมพิวเตอร์ → มือถือ",
                            checked = peer.receiveAudio,
                            onChange = { onToggleReceive(peer, it) },
                        )
                        QuickTileSwitch(
                            label = "เสียงมือถือ → คอมพิวเตอร์",
                            checked = peer.sendAudio && state.sharingAudio,
                            onChange = { onToggleSend(peer) },
                        )
                    }
                }
            } else if (active) {
                Text(
                    "ยังไม่มีคอมพิวเตอร์ที่เชื่อมต่อ เลือกเปิดแอปเพื่อตรวจสอบ",
                    style = MaterialTheme.typography.bodySmall,
                    color = MineShareTokens.TextMuted,
                )
            }

            Row(
                Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                OutlinedButton(
                    onClick = onOpenApp,
                    shape = CircleShape,
                    modifier = Modifier.weight(1f),
                ) { Text("เปิดแอปเต็ม") }
                TextButton(
                    onClick = onDismiss,
                    modifier = Modifier.weight(1f),
                ) { Text("ปิด") }
            }
        }
    }
}

@Composable
private fun QuickTileSwitch(label: String, checked: Boolean, onChange: (Boolean) -> Unit) {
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
            color = MineShareTokens.TextPrimary,
        )
        Switch(checked = checked, onCheckedChange = null)
    }
}
