package com.mineshare.mobile

import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.service.quicksettings.Tile
import android.service.quicksettings.TileService

/**
 * Quick Settings Tile for One-Tap Banking Mode:
 * - Active -> stops MineShare and disables AccessibilityService (disableSelf) in one tap.
 * - Inactive -> resumes BridgeService (and auto-binds Shizuku if running).
 */
class MineShareTileService : TileService() {
    companion object {
        fun requestSync(context: Context) {
            runCatching {
                requestListeningState(context, ComponentName(context, MineShareTileService::class.java))
            }
        }
    }

    override fun onStartListening() {
        super.onStartListening()
        syncTile()
    }

    override fun onClick() {
        super.onClick()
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
            runCatching {
                startForegroundService(Intent(this, BridgeService::class.java))
            }
        }
        syncTile()
    }

    private fun syncTile() {
        val tile = qsTile ?: return
        val state = BridgeState.state.value
        val active = state.running || state.accessibility || MineShareAccessibility.instance != null
        tile.state = if (active) Tile.STATE_ACTIVE else Tile.STATE_INACTIVE
        tile.label = "MineShare"
        tile.subtitle = when {
            !active -> "ปิดอยู่ · แตะเพื่อเปิด"
            state.inputBackend == InputBackend.SHIZUKU -> "Shizuku · แตะเพื่อปิดทั้งหมด"
            state.accessibility -> "แตะเพื่อปิดเข้าแอปธนาคาร"
            else -> "เชื่อมต่ออยู่ · แตะเพื่อปิด"
        }
        tile.updateTile()
    }
}
