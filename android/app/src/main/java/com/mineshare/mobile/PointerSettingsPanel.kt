package com.mineshare.mobile

import android.content.Intent
import android.provider.Settings
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.*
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
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import kotlin.math.abs
import kotlin.math.roundToInt

@Composable
fun PointerSettingsPanel() {
    val options by PointerPreferences.state.collectAsState()
    val bridgeState by BridgeState.state.collectAsState()
    val context = LocalContext.current
    val nativeMouse = bridgeState.inputBackend == InputBackend.SHIZUKU
    val previewHeight = if (LocalConfiguration.current.orientation == android.content.res.Configuration.ORIENTATION_LANDSCAPE) 64.dp else 120.dp
    var open by rememberSaveable { mutableStateOf(false) }
    var showOverlayAppearance by rememberSaveable { mutableStateOf(false) }
    var advanced by rememberSaveable { mutableStateOf(false) }
    var reset by rememberSaveable { mutableStateOf(false) }

    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Text("เมาส์ ความไว (DPI) และการเลื่อน", style = MaterialTheme.typography.titleMedium)
        val summary = if (nativeMouse) {
            "เมาส์เนทีฟระบบ (UHID) · ความไว ${(options.sensitivity * 100).roundToInt()}% · เลื่อน ${(options.scrollSpeed * 100).roundToInt()}%"
        } else {
            "ความไว ${(options.sensitivity * 100).roundToInt()}% · ขนาด ${(options.size * 100).roundToInt()}% · ปรับสีและรูปแบบได้"
        }
        Text(summary, color = MaterialTheme.colorScheme.onSurfaceVariant)
        OutlinedButton(onClick = { open = true }, shape = CircleShape) { Text("ปรับแต่งเมาส์และ DPI") }
    }
    if (!open) return

    AlertDialog(
        onDismissRequest = { open = false },
        containerColor = MineShareTokens.Sidebar,
        shape = PanelShape,
        title = { Text(if (nativeMouse) "ปรับแต่งเมาส์เนทีฟ & DPI" else "ปรับแต่งเมาส์") },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(12.dp)) {
                if (nativeMouse) {
                    Column(
                        Modifier
                            .fillMaxWidth()
                            .surfacePanel(RoundedCornerShape(14.dp), containerColor = MineShareTokens.Canvas, borderColor = MineShareTokens.Elevated)
                            .padding(12.dp),
                        verticalArrangement = Arrangement.spacedBy(4.dp),
                    ) {
                        Text("เมาส์เนทีฟระดับระบบ (แบบ Samsung DeX)", style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.primary)
                        Text(
                            "ใช้เคอร์เซอร์ฮาร์ดแวร์ของ Android โดยตรง แสดงเหนือ Quick Panel และทุกแอปได้ทันที",
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                }

                // Core DPI / Sensitivity & Scroll controls (work in both Native UHID and Overlay modes)
                val approxDpi = (800 * options.sensitivity).roundToInt()
                PointerSlider(
                    "ความไวเมาส์ (DPI)",
                    "${(options.sensitivity * 100).roundToInt()}% (~$approxDpi DPI)",
                    options.sensitivity,
                    0.25f..3f,
                ) { PointerPreferences.update(options.copy(sensitivity = it)) }

                Row(Modifier.horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    listOf(0.6f to "ละเอียด 0.6×", 1.0f to "ปกติ 1.0×", 1.5f to "เร็ว 1.5×", 2.2f to "ไวมาก 2.2×").forEach { (preset, label) ->
                        FilterChip(
                            selected = abs(options.sensitivity - preset) < 0.05f,
                            onClick = { PointerPreferences.update(options.copy(sensitivity = preset)) },
                            label = { Text(label) },
                        )
                    }
                }

                if (nativeMouse) {
                    val sysLabel = if (options.systemPointerSpeed > 0) "+${options.systemPointerSpeed}" else "${options.systemPointerSpeed}"
                    PointerSlider(
                        "ความเร็วเคอร์เซอร์ระบบ (One UI)",
                        sysLabel,
                        options.systemPointerSpeed.toFloat(),
                        -7f..7f,
                        steps = 13,
                    ) { PointerPreferences.update(options.copy(systemPointerSpeed = it.roundToInt())) }
                    Text(
                        "ปรับความเร็วและอัตราเร่งเคอร์เซอร์ของระบบ Android โดยตรง (มีผลทันที)",
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }

                PointerSlider(
                    "ความเร็วการเลื่อน (Scroll)",
                    "${(options.scrollSpeed * 100).roundToInt()}%",
                    options.scrollSpeed,
                    0.25f..3f,
                ) { PointerPreferences.update(options.copy(scrollSpeed = it)) }

                PointerToggle("กลับทิศทางการเลื่อนแนวตั้ง (Natural Scroll)", options.invertScrollY) {
                    PointerPreferences.update(options.copy(invertScrollY = it))
                }
                PointerToggle("กลับทิศทางการเลื่อนแนวนอน", options.invertScrollX) {
                    PointerPreferences.update(options.copy(invertScrollX = it))
                }

                if (nativeMouse) {
                    OutlinedButton(
                        onClick = {
                            runCatching {
                                context.startActivity(Intent(Settings.ACTION_INPUT_METHOD_SETTINGS).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
                            }
                        },
                        shape = CircleShape,
                        modifier = Modifier.fillMaxWidth(),
                    ) {
                        Text("ตั้งค่าขนาดและสีเคอร์เซอร์ของระบบ One UI")
                    }
                }

                HorizontalDivider()

                if (!nativeMouse) {
                    OverlayAppearanceSection(options, previewHeight, advanced) { advanced = !advanced }
                } else {
                    TextButton(
                        onClick = { showOverlayAppearance = !showOverlayAppearance },
                        modifier = Modifier.fillMaxWidth()
                            .semantics { stateDescription = if (showOverlayAppearance) "ขยายอยู่" else "ยุบอยู่" },
                    ) {
                        Text(if (showOverlayAppearance) "ซ่อนการตั้งค่าเคอร์เซอร์แบบ Overlay ▴" else "เคอร์เซอร์แบบ Overlay (เฉพาะโหมด Accessibility) ▾")
                    }
                    if (showOverlayAppearance) {
                        OverlayAppearanceSection(options, previewHeight, advanced) { advanced = !advanced }
                    }
                }

                Text(
                    "ใช้ได้ทันทีและบันทึกให้อัตโนมัติ",
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
        },
        confirmButton = { TextButton(onClick = { open = false }) { Text("เสร็จ") } },
        dismissButton = { TextButton(onClick = { reset = true }) { Text("คืนค่าเริ่มต้น") } },
    )

    if (reset) AlertDialog(
        onDismissRequest = { reset = false },
        containerColor = MineShareTokens.Sidebar,
        shape = PanelShape,
        title = { Text("คืนค่าเมาส์เริ่มต้น?") },
        text = { Text("ความไว (DPI), ความเร็วระบบ, การเลื่อน และรูปแบบทั้งหมดจะกลับเป็นค่าเริ่มต้น") },
        confirmButton = { TextButton(onClick = { PointerPreferences.update(PointerOptions()); reset = false }) { Text("คืนค่าทั้งหมด") } },
        dismissButton = { TextButton(onClick = { reset = false }) { Text("เก็บค่าเดิม") } },
    )
}

@Composable
private fun OverlayAppearanceSection(
    options: PointerOptions,
    previewHeight: androidx.compose.ui.unit.Dp,
    advanced: Boolean,
    onToggleAdvanced: () -> Unit,
) {
    AndroidView(
        factory = { PointerArtwork(it).apply { preview = true } },
        update = { it.options = options },
        modifier = Modifier.fillMaxWidth().height(previewHeight)
            .surfacePanel(RoundedCornerShape(16.dp), containerColor = MineShareTokens.Canvas, borderColor = MineShareTokens.Elevated),
    )
    Text("รูปแบบเคอร์เซอร์", style = MaterialTheme.typography.labelLarge)
    Row(Modifier.horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        listOf(PointerShape.ARROW to "ลูกศร", PointerShape.CIRCLE to "วงกลม", PointerShape.CROSSHAIR to "เป้า").forEach { (shape, label) ->
            FilterChip(selected = options.shape == shape, onClick = { PointerPreferences.update(options.copy(shape = shape)) }, label = { Text(label) })
        }
    }
    Text("สีเคอร์เซอร์", style = MaterialTheme.typography.labelLarge)
    Row(Modifier.horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
        listOf(
            0xff4da3ff.toInt() to "ฟ้า",
            0xfff5f1e8.toInt() to "ขาว",
            0xff42d6df.toInt() to "เขียวน้ำทะเล",
            0xffff80ba.toInt() to "ชมพู",
            0xff0a0c0f.toInt() to "ดำ",
        ).forEach { (color, label) ->
            Box(
                Modifier.size(48.dp).selectable(
                    selected = options.color == color,
                    role = Role.RadioButton,
                    onClick = { PointerPreferences.update(options.copy(color = color)) },
                )
                    .border(
                        if (options.color == color) 3.dp else 1.dp,
                        if (options.color == color) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.outline,
                        CircleShape,
                    )
                    .padding(5.dp).background(Color(color), CircleShape)
                    .semantics { contentDescription = "สี$label" },
            )
        }
    }
    PointerSlider("ขนาดเคอร์เซอร์", "${(options.size * 100).roundToInt()}%", options.size, 0.75f..3f) {
        PointerPreferences.update(options.copy(size = it))
    }
    PointerToggle("เส้นขอบ", options.outline) { PointerPreferences.update(options.copy(outline = it)) }
    PointerToggle("เงาเคอร์เซอร์", options.shadow) { PointerPreferences.update(options.copy(shadow = it)) }
    TextButton(
        onClick = onToggleAdvanced,
        modifier = Modifier.fillMaxWidth().semantics { stateDescription = if (advanced) "ขยายอยู่" else "ยุบอยู่" },
    ) {
        Text(if (advanced) "ซ่อนค่าความนุ่มนวล ▴" else "ปรับความนุ่มนวลและการลาก ▾")
    }
    if (advanced) {
        PointerSlider("ความนุ่มของเคอร์เซอร์", "${(options.motionSmoothing * 100).roundToInt()}%", options.motionSmoothing, 0f..1f) {
            PointerPreferences.update(options.copy(motionSmoothing = it))
        }
        PointerSlider("ความลื่นของการเลื่อน", "${(options.scrollSmoothing * 100).roundToInt()}%", options.scrollSmoothing, 0f..1f) {
            PointerPreferences.update(options.copy(scrollSmoothing = it))
        }
        PointerSlider("ความลื่นของการลาก", "${(options.dragSmoothing * 100).roundToInt()}%", options.dragSmoothing, 0f..1f) {
            PointerPreferences.update(options.copy(dragSmoothing = it))
        }
    }
}

@Composable
private fun PointerSlider(
    label: String,
    valueLabel: String,
    value: Float,
    range: ClosedFloatingPointRange<Float>,
    steps: Int = 0,
    change: (Float) -> Unit,
) {
    Column {
        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
            Text(label, Modifier.weight(1f), style = MaterialTheme.typography.labelLarge)
            Text(valueLabel, color = MaterialTheme.colorScheme.primary)
        }
        Slider(
            value = value,
            onValueChange = change,
            valueRange = range,
            steps = steps,
            modifier = Modifier.semantics { contentDescription = label; stateDescription = valueLabel },
        )
    }
}

@Composable
private fun PointerToggle(label: String, value: Boolean, change: (Boolean) -> Unit) {
    Row(
        Modifier.fillMaxWidth().heightIn(min = 56.dp).toggleable(value = value, role = Role.Switch, onValueChange = change),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(16.dp),
    ) {
        Text(label, Modifier.weight(1f))
        Switch(checked = value, onCheckedChange = null)
    }
}
