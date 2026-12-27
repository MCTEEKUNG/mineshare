package com.mineshare.mobile

import android.os.Build
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp

private val NavLabels = listOf("อุปกรณ์", "ปรับแต่ง", "วิธีใช้")

@Composable
fun PhoneDashboard(
    state: PhoneState,
    connect: () -> Unit,
    share: (PhonePeer) -> Unit,
    pause: () -> Unit,
    resume: () -> Unit = {},
    stopAudio: () -> Unit,
    accessibility: () -> Unit,
    rotate: (Boolean?, Boolean) -> Unit,
    pendingAudioPeerId: String? = null,
    pendingAudioMessage: String = "รออนุญาตจาก Android…",
    shizuku: () -> Unit = {},
    overlayPermission: () -> Unit = {},
    bankingStop: () -> Unit = {},
) {
    var tab by rememberSaveable { mutableIntStateOf(0) }
    var forget by remember { mutableStateOf<PhonePeer?>(null) }
    val deviceScroll = rememberLazyListState()
    val settingsScroll = rememberLazyListState()
    val helpScroll = rememberLazyListState()
    val connected = state.peers.count { it.connected }
    val connectionLabel = when {
        state.paused -> "หยุดชั่วคราว"
        connected > 0 -> "เชื่อมต่อ $connected เครื่อง"
        state.running -> "พร้อมจับคู่"
        else -> "ยังไม่เชื่อมต่อ"
    }
    val statusDotColor = when {
        state.paused -> MineShareTokens.TextMuted
        connected > 0 -> MineShareTokens.Success
        state.running -> MineShareTokens.Accent
        else -> MineShareTokens.TextMuted
    }

    BoxWithConstraints(Modifier.fillMaxSize()) {
        val layout = classifyDashboardLayout(maxWidth.value, maxHeight.value, LocalDensity.current.fontScale)
        val destination = tab
        val activeListState = when (destination) {
            0 -> deviceScroll
            1 -> settingsScroll
            else -> helpScroll
        }

        SolidCanvas(showDotGrid = layout.showDotGrid) {
            if (layout.mode != DashboardLayoutMode.COMPACT) {
                val shallow = layout.mode == DashboardLayoutMode.SHALLOW_SIDEBAR
                Row(
                    Modifier
                        .fillMaxSize()
                        .windowInsetsPadding(WindowInsets.safeDrawing)
                        .padding(if (shallow) 8.dp else 12.dp),
                    horizontalArrangement = Arrangement.spacedBy(if (shallow) 10.dp else 14.dp),
                ) {
                    DashboardSidebar(
                        widthDp = layout.sidebarWidthDp,
                        shallow = shallow,
                        selectedTab = tab,
                        onSelectTab = { tab = it },
                        state = state,
                        connected = connected,
                        connectionLabel = connectionLabel,
                        statusDotColor = statusDotColor,
                        pause = pause,
                        resume = resume,
                        stopAudio = stopAudio,
                    )
                    key(destination) {
                        DashboardContentList(
                            modifier = Modifier.weight(1f).fillMaxHeight(),
                            listState = activeListState,
                            destination = destination,
                            gridColumns = layout.gridColumns,
                            compactHeader = false,
                            showInlineBrandHeader = false,
                            state = state,
                            connected = connected,
                            connectionLabel = connectionLabel,
                            statusDotColor = statusDotColor,
                            connect = connect,
                            share = share,
                            pause = pause,
                            resume = resume,
                            accessibility = accessibility,
                            rotate = rotate,
                            pendingAudioPeerId = pendingAudioPeerId,
                            pendingAudioMessage = pendingAudioMessage,
                            shizuku = shizuku,
                            overlayPermission = overlayPermission,
                            bankingStop = bankingStop,
                            onForget = { forget = it },
                        )
                    }
                }
            } else {
                Scaffold(
                    containerColor = Color.Transparent,
                    contentWindowInsets = WindowInsets.safeDrawing,
                    bottomBar = {
                        CompactBottomBar(
                            selectedTab = tab,
                            onSelectTab = { tab = it },
                            state = state,
                            connected = connected,
                            pause = pause,
                            resume = resume,
                            stopAudio = stopAudio,
                        )
                    },
                ) { padding ->
                    key(destination) {
                        DashboardContentList(
                            modifier = Modifier.fillMaxSize().padding(padding),
                            listState = activeListState,
                            destination = destination,
                            gridColumns = 1,
                            compactHeader = false,
                            showInlineBrandHeader = true,
                            state = state,
                            connected = connected,
                            connectionLabel = connectionLabel,
                            statusDotColor = statusDotColor,
                            connect = connect,
                            share = share,
                            pause = pause,
                            resume = resume,
                            accessibility = accessibility,
                            rotate = rotate,
                            pendingAudioPeerId = pendingAudioPeerId,
                            pendingAudioMessage = pendingAudioMessage,
                            shizuku = shizuku,
                            overlayPermission = overlayPermission,
                            bankingStop = bankingStop,
                            onForget = { forget = it },
                        )
                    }
                }
            }
        }
    }

    forget?.let { peer ->
        AlertDialog(
            onDismissRequest = { forget = null },
            containerColor = MineShareTokens.Sidebar,
            shape = PanelShape,
            title = { Text("ลบการจับคู่ ${peer.name}?") },
            text = { Text("การเชื่อมต่อกับเครื่องนี้จะสิ้นสุด ต้องจับคู่ใหม่ก่อนใช้อีกครั้ง") },
            confirmButton = {
                TextButton(onClick = {
                    BridgeState.command("forget") { put("device_id", peer.id) }
                    forget = null
                }) { Text("ลบการจับคู่", color = MineShareTokens.Error) }
            },
            dismissButton = {
                TextButton(onClick = { forget = null }) { Text("ยกเลิก") }
            },
        )
    }
}

@Composable
private fun DashboardSidebar(
    widthDp: Int,
    shallow: Boolean,
    selectedTab: Int,
    onSelectTab: (Int) -> Unit,
    state: PhoneState,
    connected: Int,
    connectionLabel: String,
    statusDotColor: Color,
    pause: () -> Unit,
    resume: () -> Unit,
    stopAudio: () -> Unit,
) {
    Column(
        Modifier
            .width(widthDp.dp)
            .fillMaxHeight()
            .surfacePanel(SidebarShape, MineShareTokens.Sidebar, MineShareTokens.Border)
            .testTag("dashboard-sidebar")
            .padding(horizontal = if (shallow) 10.dp else 14.dp, vertical = if (shallow) 12.dp else 20.dp),
        verticalArrangement = Arrangement.spacedBy(if (shallow) 8.dp else 14.dp),
    ) {
        Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
            Text(
                "MineShare",
                style = if (shallow) MaterialTheme.typography.titleMedium else MaterialTheme.typography.titleLarge,
                fontWeight = FontWeight.Bold,
                color = MineShareTokens.TextPrimary,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            Text(
                Build.MODEL,
                style = MaterialTheme.typography.bodySmall,
                color = MineShareTokens.TextMuted,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            StatusPill(connectionLabel, statusDotColor, Modifier.padding(top = 4.dp))
        }

        HorizontalDivider(color = MineShareTokens.Border)

        Column(
            Modifier
                .weight(1f)
                .verticalScroll(rememberScrollState()),
            verticalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            NavLabels.forEachIndexed { index, label ->
                val selected = selectedTab == index
                val bg = if (selected) MineShareTokens.Panel else Color.Transparent
                val contentColor = if (selected) MineShareTokens.Accent else MineShareTokens.TextMuted
                Row(
                    Modifier
                        .fillMaxWidth()
                        .heightIn(min = 44.dp)
                        .clip(CircleShape)
                        .background(bg, CircleShape)
                        .selectable(selected = selected, role = Role.Tab, onClick = { onSelectTab(index) })
                        .padding(horizontal = 14.dp, vertical = 10.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(12.dp),
                ) {
                    CompositionLocalProvider(LocalContentColor provides contentColor) {
                        DashboardIcon(index)
                    }
                    Text(
                        label,
                        style = MaterialTheme.typography.labelLarge,
                        fontWeight = if (selected) FontWeight.SemiBold else FontWeight.Medium,
                        color = if (selected) MineShareTokens.TextPrimary else MineShareTokens.TextMuted,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
            }
        }

        if (state.peers.any { it.inputActive } || state.sharingAudio || state.running || connected > 0 || state.paused) {
            HorizontalDivider(color = MineShareTokens.Border)
            if (shallow) {
                Row(
                    Modifier
                        .fillMaxWidth()
                        .horizontalScroll(rememberScrollState()),
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    if (state.peers.any { it.inputActive }) {
                        SidebarCompactActionButton(
                            label = "หยุดควบคุม",
                            description = "หยุดรับการควบคุมจากคอมพิวเตอร์",
                            accent = true,
                            onClick = { BridgeState.command("release_input") },
                        )
                    }
                    if (state.sharingAudio) {
                        SidebarCompactActionButton(
                            label = "หยุดเสียง",
                            description = "หยุดแชร์เสียงมือถือ",
                            accent = false,
                            onClick = stopAudio,
                        )
                    }
                    if (state.paused) {
                        Button(
                            onClick = resume,
                            shape = CircleShape,
                            modifier = Modifier.heightIn(min = 44.dp),
                        ) { Text("เชื่อมต่อต่อ", maxLines = 1) }
                    } else if (state.running || connected > 0) {
                        SidebarCompactActionButton(
                            label = "พักเชื่อมต่อ",
                            description = "พักการเชื่อมต่อทั้งหมด",
                            accent = false,
                            onClick = pause,
                        )
                    }
                }
            } else {
                Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    if (state.peers.any { it.inputActive }) {
                        SidebarActionButton(
                            label = "หยุดควบคุม",
                            description = "หยุดรับการควบคุมจากคอมพิวเตอร์",
                            accent = true,
                            onClick = { BridgeState.command("release_input") },
                        )
                    }
                    if (state.sharingAudio) {
                        SidebarActionButton(
                            label = "หยุดเสียง",
                            description = "หยุดแชร์เสียงมือถือ",
                            accent = false,
                            onClick = stopAudio,
                        )
                    }
                    if (state.paused) {
                        Button(
                            onClick = resume,
                            shape = CircleShape,
                            modifier = Modifier.fillMaxWidth().heightIn(min = 44.dp),
                        ) { Text("เชื่อมต่อต่อ", maxLines = 1, overflow = TextOverflow.Ellipsis) }
                    } else if (state.running || connected > 0) {
                        SidebarActionButton(
                            label = "พักเชื่อมต่อ",
                            description = "พักการเชื่อมต่อทั้งหมด",
                            accent = false,
                            onClick = pause,
                        )
                    }
                }
            }
        }
    }
}

@Composable
private fun SidebarCompactActionButton(
    label: String,
    description: String,
    accent: Boolean,
    onClick: () -> Unit,
) {
    OutlinedButton(
        onClick = onClick,
        shape = CircleShape,
        border = androidx.compose.foundation.BorderStroke(
            1.dp,
            if (accent) MineShareTokens.Accent else MineShareTokens.ControlBorder,
        ),
        colors = ButtonDefaults.outlinedButtonColors(
            containerColor = if (accent) MineShareTokens.AccentSoft else Color.Transparent,
            contentColor = if (accent) MineShareTokens.Accent else MineShareTokens.TextPrimary,
        ),
        modifier = Modifier
            .heightIn(min = 44.dp)
            .semantics { contentDescription = description },
    ) {
        Text(label, maxLines = 1)
    }
}

@Composable
private fun SidebarActionButton(
    label: String,
    description: String,
    accent: Boolean,
    onClick: () -> Unit,
) {
    OutlinedButton(
        onClick = onClick,
        shape = CircleShape,
        border = androidx.compose.foundation.BorderStroke(
            1.dp,
            if (accent) MineShareTokens.Accent else MineShareTokens.ControlBorder,
        ),
        colors = ButtonDefaults.outlinedButtonColors(
            containerColor = if (accent) MineShareTokens.AccentSoft else Color.Transparent,
            contentColor = if (accent) MineShareTokens.Accent else MineShareTokens.TextPrimary,
        ),
        modifier = Modifier
            .fillMaxWidth()
            .heightIn(min = 44.dp)
            .semantics { contentDescription = description },
    ) {
        Text(label, maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
}

@Composable
private fun CompactBottomBar(
    selectedTab: Int,
    onSelectTab: (Int) -> Unit,
    state: PhoneState,
    connected: Int,
    pause: () -> Unit,
    resume: () -> Unit,
    stopAudio: () -> Unit,
) {
    Column(
        Modifier
            .fillMaxWidth()
            .background(MineShareTokens.Sidebar)
            .testTag("dashboard-bottom-bar"),
    ) {
        HorizontalDivider(color = MineShareTokens.Border)
        if (state.running || connected > 0 || state.sharingAudio || state.peers.any { it.inputActive } || state.paused) {
            Row(
                Modifier
                    .fillMaxWidth()
                    .windowInsetsPadding(WindowInsets.safeDrawing.only(WindowInsetsSides.Horizontal))
                    .horizontalScroll(rememberScrollState())
                    .padding(horizontal = 12.dp, vertical = 4.dp),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                if (state.peers.any { it.inputActive }) {
                    TextButton(
                        onClick = { BridgeState.command("release_input") },
                        modifier = Modifier.heightIn(min = 48.dp).semantics {
                            contentDescription = "หยุดรับการควบคุมจากคอมพิวเตอร์"
                        },
                    ) { Text("หยุดควบคุม", maxLines = 1) }
                }
                if (state.sharingAudio) {
                    TextButton(
                        onClick = stopAudio,
                        modifier = Modifier.heightIn(min = 48.dp).semantics {
                            contentDescription = "หยุดแชร์เสียงมือถือ"
                        },
                    ) { Text("หยุดเสียง", maxLines = 1) }
                }
                if (state.paused) {
                    TextButton(
                        onClick = resume,
                        modifier = Modifier.heightIn(min = 48.dp),
                    ) { Text("เชื่อมต่อต่อ", maxLines = 1) }
                } else if (state.running || connected > 0) {
                    TextButton(
                        onClick = pause,
                        modifier = Modifier.heightIn(min = 48.dp).semantics {
                            contentDescription = "พักการเชื่อมต่อทั้งหมด"
                        },
                    ) { Text("พักเชื่อมต่อ", maxLines = 1) }
                }
            }
            HorizontalDivider(color = MineShareTokens.Border)
        }
        NavigationBar(
            containerColor = MineShareTokens.Sidebar,
            tonalElevation = 0.dp,
        ) {
            NavLabels.forEachIndexed { index, label ->
                NavigationBarItem(
                    selected = selectedTab == index,
                    onClick = { onSelectTab(index) },
                    icon = { DashboardIcon(index) },
                    label = { Text(label) },
                    colors = NavigationBarItemDefaults.colors(
                        selectedIconColor = MineShareTokens.Accent,
                        selectedTextColor = MineShareTokens.TextPrimary,
                        indicatorColor = MineShareTokens.Panel,
                        unselectedIconColor = MineShareTokens.TextMuted,
                        unselectedTextColor = MineShareTokens.TextMuted,
                    ),
                )
            }
        }
    }
}

@Composable
private fun DashboardContentList(
    modifier: Modifier,
    listState: androidx.compose.foundation.lazy.LazyListState,
    destination: Int,
    gridColumns: Int,
    compactHeader: Boolean,
    showInlineBrandHeader: Boolean,
    state: PhoneState,
    connected: Int,
    connectionLabel: String,
    statusDotColor: Color,
    connect: () -> Unit,
    share: (PhonePeer) -> Unit,
    pause: () -> Unit,
    resume: () -> Unit,
    accessibility: () -> Unit,
    rotate: (Boolean?, Boolean) -> Unit,
    pendingAudioPeerId: String?,
    pendingAudioMessage: String,
    shizuku: () -> Unit,
    overlayPermission: () -> Unit,
    bankingStop: () -> Unit,
    onForget: (PhonePeer) -> Unit,
) {
    LazyColumn(
        modifier = modifier,
        state = listState,
        contentPadding = PaddingValues(
            horizontal = if (showInlineBrandHeader) 20.dp else 16.dp,
            vertical = if (compactHeader) 12.dp else 18.dp,
        ),
        verticalArrangement = Arrangement.spacedBy(16.dp),
    ) {
        if (showInlineBrandHeader) {
            item {
                Column(Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    Row(
                        Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.SpaceBetween,
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                            Text(
                                "MineShare",
                                style = MaterialTheme.typography.headlineMedium,
                                fontWeight = FontWeight.Bold,
                            )
                            Text(
                                Build.MODEL,
                                style = MaterialTheme.typography.bodySmall,
                                color = MineShareTokens.TextMuted,
                            )
                        }
                        StatusPill(connectionLabel, statusDotColor)
                    }
                }
            }
        }

        state.error?.let { message ->
            item {
                val errorText = connectionErrorText(message)
                var detailsOpen by rememberSaveable(message) { mutableStateOf(false) }
                DashboardPanel(borderColor = MineShareTokens.Error.copy(alpha = 0.45f)) {
                    Text(errorText.title, style = MaterialTheme.typography.titleMedium, color = MineShareTokens.Error)
                    Text(errorText.message, style = MaterialTheme.typography.bodyMedium)
                    errorText.details?.let { details ->
                        TextButton(
                            onClick = { detailsOpen = !detailsOpen },
                            modifier = Modifier.semantics {
                                stateDescription = if (detailsOpen) "ขยายอยู่" else "ยุบอยู่"
                            },
                        ) { Text(if (detailsOpen) "ซ่อนรายละเอียด" else "ดูรายละเอียด") }
                        if (detailsOpen) {
                            Text(
                                details,
                                style = MaterialTheme.typography.bodySmall,
                                color = MineShareTokens.TextMuted,
                            )
                        }
                    }
                    TextButton(onClick = { BridgeState.state.value = BridgeState.state.value.copy(error = null) }) {
                        Text("ปิดข้อความ")
                    }
                }
            }
        }

        when (destination) {
            0 -> {
                val hasControl = state.accessibility || state.inputBackend != InputBackend.NONE
                if (!hasControl && connected > 0) {
                    item { ControlPermissionPanel(blocking = true, state = state, accessibility = accessibility, shizuku = shizuku) }
                }
                val connectedPeers = state.peers.filter { it.connected }
                if (connectedPeers.isNotEmpty()) {
                    val peerColumns = minOf(gridColumns, connectedPeers.size)
                    if (peerColumns > 1) {
                        item {
                            AdaptiveCardGrid(connectedPeers, columns = peerColumns) { peer ->
                                DevicePanel(peer, state, share, pendingAudioPeerId, pendingAudioMessage, onForget)
                            }
                        }
                    } else {
                        items(connectedPeers, key = { it.id }) { peer ->
                            DevicePanel(peer, state, share, pendingAudioPeerId, pendingAudioMessage, onForget)
                        }
                    }
                    item {
                        WorkspaceArrangementCard(connectedPeers)
                    }
                }
                if (connected == 0) {
                    item {
                        DashboardPanel {
                            Text("ใช้เมาส์ คีย์บอร์ด และเสียงร่วมกัน", style = MaterialTheme.typography.titleLarge, fontWeight = FontWeight.SemiBold)
                            Text(
                                if (state.running) "เปิด MineShare บนคอมพิวเตอร์ใน Wi-Fi เดียวกัน แล้วเลือกเพิ่มอุปกรณ์"
                                else "เชื่อมต่อ Wi-Fi เดียวกับคอมพิวเตอร์ แล้วเริ่มเชื่อมต่อจากที่นี่",
                                color = MineShareTokens.TextMuted,
                            )
                            if (!state.running && !state.paused) {
                                Button(
                                    onClick = connect,
                                    shape = CircleShape,
                                    modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp),
                                ) { Text("เริ่มเชื่อมต่อผ่าน Wi-Fi", fontWeight = FontWeight.Bold) }
                            }
                        }
                    }
                }
                if (!hasControl && connected == 0) {
                    item { ControlPermissionPanel(blocking = false, state = state, accessibility = accessibility, shizuku = shizuku) }
                }
                val disconnectedPeers = state.peers.filterNot { it.connected }
                if (connectedPeers.isEmpty() || disconnectedPeers.isNotEmpty()) {
                    item { Text("อุปกรณ์ของคุณ", style = MaterialTheme.typography.titleLarge, fontWeight = FontWeight.SemiBold) }
                }
                if (state.peers.isEmpty()) {
                    item {
                        Text(
                            if (state.running) "กำลังค้นหาอุปกรณ์ใกล้เคียง…\nเปิด MineShare บนคอมพิวเตอร์เพื่อเริ่มจับคู่"
                            else "อุปกรณ์ที่จับคู่และอุปกรณ์ใกล้เคียงจะแสดงตรงนี้ เมื่อเริ่มเชื่อมต่อ",
                            color = MineShareTokens.TextMuted,
                        )
                    }
                }
                if (disconnectedPeers.isNotEmpty()) {
                    if (gridColumns > 1) {
                        items(disconnectedPeers.chunked(gridColumns), key = { row -> row.joinToString(",") { it.id } }) { row ->
                            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(16.dp)) {
                                row.forEach { peer ->
                                    Box(Modifier.weight(1f)) {
                                        DevicePanel(peer, state, share, pendingAudioPeerId, pendingAudioMessage, onForget)
                                    }
                                }
                                repeat(gridColumns - row.size) { Spacer(Modifier.weight(1f)) }
                            }
                        }
                    } else {
                        items(disconnectedPeers, key = { it.id }) { peer ->
                            DevicePanel(peer, state, share, pendingAudioPeerId, pendingAudioMessage, onForget)
                        }
                    }
                }
            }

            1 -> {
                item { Text("ปรับให้ถนัดมือ", style = MaterialTheme.typography.headlineSmall, fontWeight = FontWeight.Bold) }
                if (gridColumns > 1) {
                    item {
                        AdaptiveCardGrid(listOf(0, 1), columns = gridColumns) { card ->
                            if (card == 0) DashboardPanel { PointerSettingsPanel() }
                            else RotationPanel(rotate)
                        }
                    }
                } else {
                    item { DashboardPanel { PointerSettingsPanel() } }
                    item { RotationPanel(rotate) }
                }
                item { ControlAndAudioSettingsPanel(state, accessibility, shizuku, overlayPermission, bankingStop) }
            }

            else -> {
                item { Text("เริ่มใช้งาน MineShare", style = MaterialTheme.typography.headlineSmall, fontWeight = FontWeight.Bold) }
                if (gridColumns > 1) {
                    item {
                        AdaptiveCardGrid(listOf(0, 1, 2, 3), columns = gridColumns) { idx ->
                            HelpCard(idx)
                        }
                    }
                } else {
                    items(listOf(0, 1, 2, 3)) { idx -> HelpCard(idx) }
                }
            }
        }
    }
}

@Composable
private fun StatusPill(label: String, dotColor: Color, modifier: Modifier = Modifier) {
    Row(
        modifier
            .clip(CircleShape)
            .background(MineShareTokens.Panel, CircleShape)
            .border(1.dp, MineShareTokens.Hairline, CircleShape)
            .padding(horizontal = 10.dp, vertical = 5.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        Box(Modifier.size(7.dp).clip(CircleShape).background(dotColor))
        Text(
            label,
            style = MaterialTheme.typography.labelMedium,
            color = MineShareTokens.TextPrimary,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
    }
}

@Composable
private fun RotationPanel(rotate: (Boolean?, Boolean) -> Unit) {
    DashboardPanel {
        Text("แนวหน้าจอ", style = MaterialTheme.typography.titleMedium, fontWeight = FontWeight.SemiBold)
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            OutlinedButton(onClick = { rotate(true, false) }, shape = CircleShape) { Text("แนวตั้ง") }
            OutlinedButton(onClick = { rotate(false, false) }, shape = CircleShape) { Text("แนวนอน") }
        }
        TextButton(onClick = { rotate(null, true) }) { Text("หมุนอัตโนมัติ") }
        Text(
            "ครั้งแรกให้อนุญาตเปลี่ยนการตั้งค่าระบบ แล้วเลือกแนวจออีกครั้ง",
            style = MaterialTheme.typography.bodySmall,
            color = MineShareTokens.TextMuted,
        )
    }
}

@Composable
private fun ControlAndAudioSettingsPanel(
    state: PhoneState,
    accessibility: () -> Unit,
    shizuku: () -> Unit,
    overlayPermission: () -> Unit,
    bankingStop: () -> Unit,
) {
    DashboardPanel {
        Text("การควบคุมและเสียง", style = MaterialTheme.typography.titleMedium, fontWeight = FontWeight.SemiBold)
        Text(
            when {
                state.inputBackend == InputBackend.SHIZUKU ->
                    "พร้อมควบคุมผ่าน Shizuku · ไม่ต้องเปิด Accessibility (ปลอดภัยกับแอปธนาคาร)"
                state.accessibility ->
                    "พร้อมรับเมาส์และคีย์บอร์ด (Accessibility)"
                else ->
                    "ยังไม่ได้เปิดสิทธิ์ควบคุม"
            },
        )
        if (state.inputBackend == InputBackend.SHIZUKU && !state.overlayGranted) {
            Text(
                "อนุญาต “แสดงทับแอปอื่น” เพื่อให้เห็นลูกศรเมาส์ขณะควบคุมผ่าน Shizuku",
                style = MaterialTheme.typography.bodySmall,
                color = MineShareTokens.Warning,
            )
            Button(onClick = overlayPermission, shape = CircleShape) { Text("อนุญาตแสดงเคอร์เซอร์") }
        }
        if (state.inputBackend != InputBackend.SHIZUKU) {
            if (state.shizukuAvailable) {
                Button(onClick = shizuku, shape = CircleShape) { Text("เชื่อมต่อผ่าน Shizuku") }
            }
            if (!state.accessibility) {
                Text(
                    "เลือกเชื่อมต่อผ่าน Shizuku เพื่อไม่ต้องเปิด Accessibility หรือเลือก “ควบคุมด้วย MineShare” ในหมวดแอปที่ติดตั้งหรือแอปที่ดาวน์โหลด",
                    style = MaterialTheme.typography.bodySmall,
                    color = MineShareTokens.TextMuted,
                )
            }
        }
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            OutlinedButton(onClick = accessibility, shape = CircleShape) { Text("ตั้งค่าสิทธิ์ควบคุม") }
            if (state.running || state.accessibility || state.inputBackend != InputBackend.NONE) {
                OutlinedButton(
                    onClick = bankingStop,
                    shape = CircleShape,
                    border = androidx.compose.foundation.BorderStroke(1.dp, MineShareTokens.Error.copy(alpha = 0.55f)),
                ) { Text("โหมดแอปธนาคาร (ปิดทั้งหมด)", color = MineShareTokens.Error) }
            }
        }
        if (state.accessibility) {
            TextButton(onClick = { BridgeState.service?.openAppSearch() ?: MineShareAccessibility.instance?.openAppSearch() }) {
                Text("ค้นหาแอปบนมือถือ")
            }
        }
        Text(
            if (state.remoteVolume) "ระดับเสียง ${state.mediaVolume}/${state.mediaVolumeMax} · ออกทางคอมพิวเตอร์"
            else "ใช้ปุ่มเสียงข้างมือถือได้ทั้งขณะแชร์และไม่แชร์เสียง",
            color = MineShareTokens.TextMuted,
        )
    }
}

@Composable
private fun HelpCard(index: Int) {
    when (index) {
        0 -> DashboardPanel {
            Text("จับคู่ครั้งแรก", style = MaterialTheme.typography.titleMedium, fontWeight = FontWeight.SemiBold)
            Text("1. เชื่อมต่อมือถือและคอมพิวเตอร์กับ Wi-Fi เดียวกัน\n2. เปิด MineShare ทั้งสองเครื่อง\n3. บนคอมพิวเตอร์ เลือกเพิ่มอุปกรณ์ แล้วเลือก ${Build.MODEL}\n4. ยอมรับบนมือถือ แล้วกรอกรหัสจับคู่บนเครื่องที่ร้องขอ")
        }
        1 -> DashboardPanel {
            Text("ย้ายเมาส์เข้ามือถือ", style = MaterialTheme.typography.titleMedium, fontWeight = FontWeight.SemiBold)
            Text("จัดตำแหน่งมือถือใน Layout บนคอมพิวเตอร์ ถ้าวางมือถือด้านล่าง ให้เลื่อนเมาส์ลงผ่านขอบล่างของจอคอมพิวเตอร์")
            Text("คลิกช่องข้อความก่อนพิมพ์ ส่วนคลิกขวาใช้ย้อนกลับ", color = MineShareTokens.TextMuted)
        }
        2 -> DashboardPanel {
            Text("แชร์เสียงระหว่างสองเครื่อง", style = MaterialTheme.typography.titleMedium, fontWeight = FontWeight.SemiBold)
            Text("มือถือ → คอมพิวเตอร์: เปิดสวิตช์ “เสียงมือถือ → คอมพิวเตอร์” ที่หน้าอุปกรณ์ อนุญาตบันทึกเสียง แล้วกดยืนยันในหน้าขอแชร์หน้าจอของ Android")
            Text(
                "Android ใช้หน้าขอแชร์หน้าจอเพื่ออนุญาตเข้าถึงเสียงสื่อ MineShare ส่งเฉพาะเสียงสื่อ ไม่ส่งภาพหน้าจอหรือเสียงไมโครโฟน",
                style = MaterialTheme.typography.bodySmall,
                color = MineShareTokens.TextMuted,
            )
            Text("ใช้ปุ่มเสียงข้างมือถือปรับระดับเสียงที่ส่งไปคอมพิวเตอร์ได้ หากต้องการฟังเสียงคอมพิวเตอร์บนมือถือ ให้เปิดสวิตช์ “เสียงคอมพิวเตอร์ → มือถือ”")
            Text(
                "แชร์ได้จากสื่อและเกมที่อนุญาตให้บันทึกเสียง เสียงโทรและสื่อที่ป้องกันการบันทึกอาจแชร์ไม่ได้",
                style = MaterialTheme.typography.bodySmall,
                color = MineShareTokens.TextMuted,
            )
        }
        else -> DashboardPanel {
            Text("คีย์ลัด เมื่อเมาส์อยู่บนมือถือ", style = MaterialTheme.typography.titleMedium, fontWeight = FontWeight.SemiBold)
            listOf(
                "Ctrl+F" to "ค้นหาแอปทั้งหมด (Finder) จากหน้าไหนก็ได้",
                "Alt+Shift" to "สลับภาษาคีย์บอร์ด (ไทย ↔ อังกฤษ)",
                "Ctrl+A / C / V / X / Z" to "เลือกทั้งหมด / คัดลอก / วางข้อความ รูป วิดีโอ และไฟล์จากคอม",
                "Windows" to "เปิดหน้าแอปที่เปิดล่าสุด (Recents)",
                "Alt+Tab" to "สลับแอปก่อนหน้า",
                "Windows+D" to "กลับหน้าหลัก (Home)",
                "Esc" to "ย้อนกลับ (Back)",
                "Ctrl+Alt+O" to "หมุนจอวนครบ 4 ทิศ (0° → 90° → 180° → 270°)",
                "Ctrl+Alt+Shift+O" to "กลับเป็นหมุนจออัตโนมัติ",
                "Ctrl+Alt+Space" to "เรียกเคอร์เซอร์กลับกลางจอ",
            ).forEach { (key, action) ->
                Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                    Box(
                        Modifier
                            .clip(RoundedCornerShape(8.dp))
                            .background(MineShareTokens.Elevated)
                            .padding(horizontal = 8.dp, vertical = 4.dp),
                    ) {
                        Text(key, style = MaterialTheme.typography.labelMedium, fontWeight = FontWeight.SemiBold)
                    }
                    Text(action, style = MaterialTheme.typography.bodySmall, color = MineShareTokens.TextMuted)
                }
            }
        }
    }
}

@Composable
private fun WorkspaceArrangementCard(connectedPeers: List<PhonePeer>) {
    val topPeers = connectedPeers.filter { it.side == "top" }
    val bottomPeers = connectedPeers.filter { it.side == "bottom" }
    val leftPeers = connectedPeers.filter { it.side == "left" }
    val rightPeers = connectedPeers.filter { it.side == "right" }
    DashboardPanel {
        Text("พื้นที่การทำงาน (Layout)", style = MaterialTheme.typography.titleMedium, fontWeight = FontWeight.SemiBold)
        Text(
            "ตำแหน่งคอมพิวเตอร์เทียบกับหน้าจอมือถือเครื่องนี้ (ปรับฝั่งคอมพิวเตอร์แล้วอัปเดตอัตโนมัติ)",
            style = MaterialTheme.typography.bodySmall,
            color = MineShareTokens.TextMuted,
        )
        Column(
            Modifier
                .fillMaxWidth()
                .surfacePanel(RoundedCornerShape(16.dp), containerColor = MineShareTokens.Canvas, borderColor = MineShareTokens.Elevated)
                .padding(14.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            if (topPeers.isNotEmpty()) {
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    topPeers.forEach { WorkspaceNodeBox(it.name, active = true) }
                }
                Text("▲ ลากขึ้นขอบบนเพื่อกลับ", style = MaterialTheme.typography.labelSmall, color = MineShareTokens.Accent)
            }
            Row(
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                if (leftPeers.isNotEmpty()) {
                    Column(verticalArrangement = Arrangement.spacedBy(6.dp), horizontalAlignment = Alignment.End) {
                        leftPeers.forEach { WorkspaceNodeBox(it.name, active = true) }
                    }
                    Text("◀", style = MaterialTheme.typography.labelSmall, color = MineShareTokens.Accent)
                }
                WorkspaceNodeBox("${Build.MODEL} (เครื่องนี้)", active = false)
                if (rightPeers.isNotEmpty()) {
                    Text("▶", style = MaterialTheme.typography.labelSmall, color = MineShareTokens.Accent)
                    Column(verticalArrangement = Arrangement.spacedBy(6.dp), horizontalAlignment = Alignment.Start) {
                        rightPeers.forEach { WorkspaceNodeBox(it.name, active = true) }
                    }
                }
            }
            if (bottomPeers.isNotEmpty()) {
                Text("▼ ลากลงขอบล่างเพื่อกลับ", style = MaterialTheme.typography.labelSmall, color = MineShareTokens.Accent)
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    bottomPeers.forEach { WorkspaceNodeBox(it.name, active = true) }
                }
            }
        }
    }
}

@Composable
private fun WorkspaceNodeBox(label: String, active: Boolean) {
    Box(
        Modifier
            .surfacePanel(
                RoundedCornerShape(12.dp),
                containerColor = if (active) MineShareTokens.Accent.copy(alpha = 0.14f) else MineShareTokens.Panel,
                borderColor = if (active) MineShareTokens.Accent else MineShareTokens.Elevated,
            )
            .padding(horizontal = 12.dp, vertical = 8.dp),
    ) {
        Text(
            label,
            style = MaterialTheme.typography.labelMedium,
            fontWeight = FontWeight.SemiBold,
            color = if (active) MineShareTokens.Accent else MineShareTokens.TextPrimary,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
    }
}

@Composable
private fun DashboardPanel(
    borderColor: Color = MineShareTokens.Hairline,
    content: @Composable ColumnScope.() -> Unit,
) {
    Column(
        Modifier
            .fillMaxWidth()
            .surfacePanel(PanelShape, MineShareTokens.Panel, borderColor)
            .padding(20.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
        content = content,
    )
}

@Composable
private fun ControlPermissionPanel(
    blocking: Boolean,
    state: PhoneState,
    accessibility: () -> Unit,
    shizuku: () -> Unit,
) {
    val context = androidx.compose.ui.platform.LocalContext.current
    val shizukuLaunch = remember(context) {
        runCatching { context.packageManager.getLaunchIntentForPackage("moe.shizuku.privileged.api") }.getOrNull()
    }
    val explanation = when {
        state.shizukuAvailable ->
            "ตรวจพบ Shizuku ทำงานอยู่ แตะเชื่อมต่อผ่าน Shizuku เพื่อคุมมือถือด้วยเมาส์เนทีฟโดยไม่ต้องเปิด Accessibility (แอปธนาคารไม่เตือน)"
        shizukuLaunch != null ->
            "บริการ Shizuku หยุดทำงานอยู่ (เช่น หลังถอดสาย USB หรือรีสตาร์ทเครื่อง) แตะเปิดแอป Shizuku แล้วกดเริ่มผ่าน Wireless debugging เพื่อใช้ต่อโดยไม่ต้องเปิด Accessibility"
        else ->
            "แนะนำให้ติดตั้ง Shizuku เพื่อคุมมือถือโดยไม่ต้องเปิด Accessibility (แอปธนาคารไม่เตือน) หรือใช้โหมด Accessibility สำรองด้านล่าง"
    }
    DashboardPanel(borderColor = if (blocking) MineShareTokens.Accent.copy(alpha = 0.5f) else MineShareTokens.Hairline) {
        Text(
            when {
                state.shizukuAvailable -> "เชื่อมต่อ Shizuku เพื่อใช้เมาส์"
                shizukuLaunch != null -> "Shizuku หยุดทำงานอยู่"
                blocking -> "เปิดการควบคุมมือถือก่อนใช้เมาส์"
                else -> "เปิดการควบคุมมือถือ"
            },
            style = MaterialTheme.typography.titleMedium,
            fontWeight = FontWeight.SemiBold,
            color = if (blocking) MineShareTokens.Accent else MineShareTokens.TextPrimary,
        )
        Text(explanation, color = MineShareTokens.TextMuted)
        if (state.shizukuAvailable) {
            Button(
                onClick = shizuku,
                shape = CircleShape,
                modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp),
            ) { Text("เชื่อมต่อผ่าน Shizuku (แนะนำ)", fontWeight = FontWeight.Bold) }
            TextButton(onClick = accessibility, shape = CircleShape) {
                Text("ใช้ Accessibility แทน (แอปธนาคารอาจเตือน)", color = MineShareTokens.TextMuted)
            }
        } else if (shizukuLaunch != null) {
            Button(
                onClick = {
                    runCatching {
                        context.startActivity(shizukuLaunch.addFlags(android.content.Intent.FLAG_ACTIVITY_NEW_TASK))
                    }
                },
                shape = CircleShape,
                modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp),
            ) { Text("เปิดแอป Shizuku เพื่อเริ่มบริการ", fontWeight = FontWeight.Bold) }
            TextButton(onClick = accessibility, shape = CircleShape) {
                Text("ใช้ Accessibility แทน (แอปธนาคารอาจเตือน)", color = MineShareTokens.TextMuted)
            }
        } else {
            Button(
                onClick = accessibility,
                shape = CircleShape,
                modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp),
            ) { Text("เปิดสิทธิ์ควบคุมมือถือ", fontWeight = FontWeight.Bold) }
        }
    }
}

@Composable
private fun DashboardToggle(
    label: String,
    detail: String,
    checked: Boolean,
    enabled: Boolean = true,
    change: (Boolean) -> Unit,
) {
    Row(
        Modifier
            .fillMaxWidth()
            .heightIn(min = 48.dp)
            .toggleable(value = checked, enabled = enabled, role = Role.Switch, onValueChange = change)
            .padding(vertical = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(Modifier.weight(1f).padding(end = 12.dp)) {
            Text(label, style = MaterialTheme.typography.bodyLarge)
            Text(detail, style = MaterialTheme.typography.bodySmall, color = MineShareTokens.TextMuted)
        }
        Switch(checked = checked, enabled = enabled, onCheckedChange = null)
    }
}

@Composable
private fun DevicePanel(
    peer: PhonePeer,
    state: PhoneState,
    share: (PhonePeer) -> Unit,
    pendingAudioPeerId: String?,
    pendingAudioMessage: String,
    forget: (PhonePeer) -> Unit,
) {
    DashboardPanel(borderColor = if (peer.inputActive) MineShareTokens.Accent.copy(alpha = 0.55f) else MineShareTokens.Hairline) {
        Column(Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
                Text(peer.name, style = MaterialTheme.typography.titleMedium, fontWeight = FontWeight.SemiBold)
                Text(
                    "${peer.os} · ${if (peer.connected) "เชื่อมต่อแล้ว" else if (peer.online) "อยู่ใกล้เคียง" else "ออฟไลน์"}",
                    style = MaterialTheme.typography.bodySmall,
                    color = MineShareTokens.TextMuted,
                )
            }
            if (peer.inputActive) {
                Box(
                    Modifier
                        .clip(CircleShape)
                        .background(MineShareTokens.AccentSoft, CircleShape)
                        .border(1.dp, MineShareTokens.Accent.copy(alpha = 0.45f), CircleShape)
                        .padding(horizontal = 10.dp, vertical = 4.dp),
                ) {
                    Text(
                        "กำลังควบคุมมือถือ",
                        style = MaterialTheme.typography.labelSmall,
                        color = MineShareTokens.Accent,
                        fontWeight = FontWeight.SemiBold,
                    )
                }
            }
        }

        if (!peer.compatible) {
            Text("อัปเดต MineShare บนอุปกรณ์นี้เพื่อเชื่อมต่อ", color = MineShareTokens.Error)
        } else if (!peer.connected) {
            Button(
                enabled = peer.online,
                shape = CircleShape,
                onClick = { BridgeState.command("pair") { put("device_id", peer.id) } },
            ) { Text(if (peer.paired) "เชื่อมต่อ" else "จับคู่อุปกรณ์") }
        } else {
            BoxWithConstraints {
                val receiveToggle: @Composable () -> Unit = {
                    DashboardToggle("เสียงคอมพิวเตอร์ → มือถือ", "ฟังเสียงเครื่องนี้บนมือถือ", peer.receiveAudio) {
                        BridgeState.command("audio_route") {
                            put("device_id", peer.id).put("send", peer.sendAudio).put("receive", it)
                        }
                    }
                }
                val sendToggle: @Composable () -> Unit = {
                    DashboardToggle(
                        "เสียงมือถือ → คอมพิวเตอร์",
                        if (pendingAudioPeerId == peer.id) pendingAudioMessage else "ส่งเสียงสื่อและเกมไปเครื่องนี้",
                        peer.sendAudio && state.sharingAudio,
                        enabled = pendingAudioPeerId == null,
                    ) { share(peer) }
                }
                if (maxWidth >= 480.dp && LocalDensity.current.fontScale < 1.5f) {
                    Row(horizontalArrangement = Arrangement.spacedBy(20.dp)) {
                        Column(Modifier.weight(1f)) { receiveToggle() }
                        Column(Modifier.weight(1f)) { sendToggle() }
                    }
                } else {
                    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        receiveToggle()
                        sendToggle()
                    }
                }
            }
            if (pendingAudioPeerId == peer.id) LinearProgressIndicator(Modifier.fillMaxWidth())
        }
        if (peer.paired) {
            TextButton(onClick = { forget(peer) }) {
                Text("ลบการจับคู่", color = MineShareTokens.TextMuted)
            }
        }
    }
}

@Composable
private fun DashboardIcon(index: Int) {
    val color = LocalContentColor.current
    Canvas(Modifier.size(22.dp)) {
        val unit = size.width / 24f
        val stroke = 2f * unit
        when (index) {
            0 -> {
                drawRect(color, Offset(3 * unit, 4 * unit), Size(18 * unit, 13 * unit), style = Stroke(stroke))
                drawLine(color, Offset(12 * unit, 17 * unit), Offset(12 * unit, 21 * unit), stroke)
                drawLine(color, Offset(7 * unit, 21 * unit), Offset(17 * unit, 21 * unit), stroke)
            }
            1 -> {
                drawLine(color, Offset(3 * unit, 7 * unit), Offset(21 * unit, 7 * unit), stroke)
                drawLine(color, Offset(3 * unit, 17 * unit), Offset(21 * unit, 17 * unit), stroke)
                drawCircle(color, 3 * unit, Offset(8 * unit, 7 * unit), style = Stroke(stroke))
                drawCircle(color, 3 * unit, Offset(16 * unit, 17 * unit), style = Stroke(stroke))
            }
            else -> {
                drawCircle(color, 9 * unit, style = Stroke(stroke))
                drawCircle(color, unit, Offset(12 * unit, 7 * unit))
                drawLine(color, Offset(12 * unit, 11 * unit), Offset(12 * unit, 18 * unit), stroke)
            }
        }
    }
}
