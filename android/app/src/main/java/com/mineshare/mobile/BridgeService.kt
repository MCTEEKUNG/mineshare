package com.mineshare.mobile

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Intent
import android.content.pm.ServiceInfo
import android.content.res.Configuration
import android.os.IBinder
import android.view.WindowManager
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import org.json.JSONArray
import org.json.JSONObject

data class PhonePeer(
    val id: String,
    val name: String,
    val os: String,
    val connected: Boolean,
    val inputActive: Boolean,
    val sendAudio: Boolean,
    val receiveAudio: Boolean,
    val compatible: Boolean = true,
    val online: Boolean = false,
    val paired: Boolean = false,
    val side: String = "left",
)
data class PhoneState(
    val running: Boolean = false,
    val deviceId: String = "",
    val peers: List<PhonePeer> = emptyList(),
    val pairing: JSONObject? = null,
    val error: String? = null,
    val accessibility: Boolean = false,
    val sharingAudio: Boolean = false,
    val mediaVolume: Int = 0,
    val mediaVolumeMax: Int = 15,
    val remoteVolume: Boolean = false,
    val paused: Boolean = false,
    val lastFileStatus: String? = null,
    val inputBackend: InputBackend = InputBackend.NONE,
    val shizukuAvailable: Boolean = false,
    val shizukuGranted: Boolean = false,
    val overlayGranted: Boolean = false,
)

object BridgeState {
    val state = MutableStateFlow(PhoneState())
    val peerSides = java.util.concurrent.ConcurrentHashMap<String, String>()
    @Volatile var service: BridgeService? = null
    fun error(message: String) { state.update { it.copy(error = message) } }
    fun command(type: String, configure: JSONObject.() -> Unit = {}) {
        service?.send(JSONObject().put("type", type).apply(configure))
    }
    fun refreshInputState(
        accessibility: Boolean = MineShareAccessibility.instance != null,
        shizukuReady: Boolean = service?.isShizukuReady() == true,
        shizukuAvailable: Boolean = service?.isShizukuAvailable() == true,
        shizukuGranted: Boolean = service?.hasShizukuPermission() == true,
        overlayGranted: Boolean = service?.hasOverlayPermission() == true,
    ) {
        val backend = resolveInputBackend(shizukuReady = shizukuReady, accessibilityReady = accessibility)
        state.update {
            it.copy(
                accessibility = accessibility,
                inputBackend = backend,
                shizukuAvailable = shizukuAvailable,
                shizukuGranted = shizukuGranted,
                overlayGranted = overlayGranted,
            )
        }
        service?.let { MineShareTileService.requestSync(it) }
    }
}

class BridgeService : Service() {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private var discovery: PeerDiscovery? = null
    private var audio: AudioBridge? = null
    private var clipboard: ClipboardBridge? = null
    private var shizuku: ShizukuInputController? = null
    private var eventThread: Thread? = null
    @Volatile private var eventLoopRunning = false
    private var started = false

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onCreate() {
        super.onCreate()
        BridgeState.service = this
        getSystemService(NotificationManager::class.java).createNotificationChannel(
            NotificationChannel("bridge", "การเชื่อมต่อ MineShare", NotificationManager.IMPORTANCE_LOW)
        )
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        if (intent?.action == "banking_mode_stop") {
            ConnectionPrefs.setPaused(this, true)
            send(JSONObject().put("type", "release_input"))
            MineShareAccessibility.instance?.shutdownForBankingMode()
            shizuku?.stop()
            stopSelf()
            return START_NOT_STICKY
        }
        if (intent?.action == "stop") {
            ConnectionPrefs.setPaused(this, true)
            stopSelf()
            return START_NOT_STICKY
        }
        if (NativeBridge.loadError != null) {
            BridgeState.error(NativeBridge.loadError!!)
            stopSelf()
            return START_NOT_STICKY
        }
        try {
            if (!started) {
                updateForeground(false)
                val bounds = getSystemService(WindowManager::class.java).maximumWindowMetrics.bounds
                val id = NativeBridge.start(filesDir.absolutePath, android.os.Build.MODEL, bounds.width(), bounds.height())
                started = true
                val wasPaused = ConnectionPrefs.paused(this)
                BridgeState.state.update { it.copy(running = true, deviceId = id, error = null, paused = wasPaused) }
                if (wasPaused) send(JSONObject().put("type", "pause").put("paused", true))
                audio = AudioBridge(this) { active ->
                    updateForeground(active)
                    BridgeState.state.update { it.copy(sharingAudio = active) }
                }.also { it.startPlayback(scope) }
                clipboard = ClipboardBridge(this, ::send).also { it.start() }
                shizuku = ShizukuInputController(
                    context = this,
                    clipboard = { clipboard },
                    onStateChanged = { BridgeState.refreshInputState() },
                ).also { it.start() }
                BridgeState.refreshInputState()
                eventLoopRunning = true
                eventThread = Thread({
                    android.os.Process.setThreadPriority(android.os.Process.THREAD_PRIORITY_URGENT_DISPLAY)
                    var nextPermissionCheck = 0L
                    val moveDelta = DoubleArray(2)
                    while (eventLoopRunning) {
                        val now = android.os.SystemClock.elapsedRealtime()
                        if (now >= nextPermissionCheck) {
                            nextPermissionCheck = now + 1000
                            if (android.os.Build.VERSION.SDK_INT >= 37 && checkSelfPermission("android.permission.ACCESS_LOCAL_NETWORK") != android.content.pm.PackageManager.PERMISSION_GRANTED) {
                                BridgeState.error("Local network access was turned off. Allow it to reconnect over Wi-Fi.")
                                stopSelf()
                                break
                            }
                            if (BridgeState.state.value.sharingAudio && checkSelfPermission(android.Manifest.permission.RECORD_AUDIO) != android.content.pm.PackageManager.PERMISSION_GRANTED) audio?.stopCapture()
                        }
                        var sumDx = 0f
                        var sumDy = 0f
                        var processed = 0
                        while (processed < 128 && eventLoopRunning) {
                            val fastStatus = NativeBridge.pollFastMove(moveDelta)
                            if (fastStatus == 0) break
                            if (fastStatus == 1) {
                                sumDx += moveDelta[0].toFloat()
                                sumDy += moveDelta[1].toFloat()
                            } else {
                                if (sumDx != 0f || sumDy != 0f) {
                                    activeInputController()?.acceptMove(sumDx, sumDy)
                                    sumDx = 0f
                                    sumDy = 0f
                                }
                                val event = NativeBridge.poll() ?: break
                                runCatching { handle(JSONObject(event)) }.onFailure {
                                    BridgeState.error(it.message ?: "Could not update the connection.")
                                    if (it is SecurityException) stopSelf()
                                }
                            }
                            processed++
                        }
                        if (sumDx != 0f || sumDy != 0f) {
                            activeInputController()?.acceptMove(sumDx, sumDy)
                        }
                        if (processed == 0 && eventLoopRunning) {
                            NativeBridge.waitEvent(250)
                        }
                    }
                }, "MineShareEventLoop").also { it.start() }
            }
            if (intent?.action == "capture") {
                val data = intent.getParcelableExtra("data", Intent::class.java)
                if (data != null) {
                    updateForeground(true)
                    audio?.startCapture(intent.getIntExtra("result", -1), data, scope)
                    intent.getStringExtra("peer")?.let { peer ->
                        send(JSONObject().put("type", "audio_route").put("device_id", peer)
                            .put("send", true).put("receive", intent.getBooleanExtra("receive", false)))
                    }
                }
            }
            if (intent?.action == "stop_capture") audio?.stopCapture()
        } catch (error: Exception) {
            BridgeState.error(error.message ?: "Could not start the connection.")
            if (intent?.action == "capture") audio?.stopCapture() else stopSelf()
        }
        return START_NOT_STICKY
    }

    fun send(command: JSONObject) {
        if (!started) return
        runCatching { NativeBridge.command(command.toString()) }.onFailure {
            BridgeState.error(it.message ?: "Connection command failed.")
        }
    }

    fun isShizukuReady(): Boolean = shizuku?.isReady == true
    fun isShizukuAvailable(): Boolean = shizuku?.isShizukuAvailable() == true
    fun hasShizukuPermission(): Boolean = shizuku?.hasPermission() == true
    fun hasOverlayPermission(): Boolean = shizuku?.hasOverlayPermission() == true
    fun requestShizukuPermission(): Boolean = shizuku?.requestPermission() == true
    fun updatePointerOptions(options: PointerOptions) { shizuku?.updatePointerOptions(options) }
    fun clipboardBridge(): ClipboardBridge? = clipboard
    fun openAppSearch() {
        if (shizuku?.isReady == true) {
            shizuku?.openAppSearch()
        } else {
            MineShareAccessibility.instance?.openAppSearch()
        }
    }

    private fun activeInputController(): PhoneInputController? = when {
        shizuku?.isReady == true -> shizuku
        MineShareAccessibility.instance != null -> MineShareAccessibility.instance
        else -> null
    }

    fun handleVolumeKey(event: android.view.KeyEvent): Boolean = audio?.handleVolumeKey(event) == true

    private fun handle(event: JSONObject) {
        when (event.optString("type")) {
            "identity" -> {
                discovery?.close()
                discovery = PeerDiscovery(this, ::send).also { it.start(event) }
            }
            "snapshot" -> {
                val rows = event.optJSONArray("peers") ?: JSONArray()
                val peers = (0 until rows.length()).map { index ->
                    val p = rows.getJSONObject(index)
                    val peerId = p.getString("device_id")
                    PhonePeer(
                        peerId,
                        p.optString("display_name", "Computer"),
                        p.optString("os"),
                        p.optBoolean("connected"),
                        p.optBoolean("input_active"),
                        p.optBoolean("send_audio"),
                        p.optBoolean("receive_audio"),
                        p.optBoolean("compatible", true),
                        p.optBoolean("online", p.optBoolean("connected")),
                        p.optBoolean("paired"),
                        BridgeState.peerSides[peerId] ?: "left",
                    )
                }
                BridgeState.state.update { it.copy(peers = peers, paused = event.optBoolean("paused", it.paused)) }
            }
            "pairing" -> BridgeState.state.update {
                it.copy(pairing = if (event.optString("kind") == "complete" || event.optString("kind") == "closed") null else event)
            }
            "input" -> {
                if (event.optString("kind") == "peer_side") {
                    val peerId = event.optString("device_id")
                    val side = event.optString("side", "left").lowercase()
                    BridgeState.peerSides[peerId] = side
                    BridgeState.state.update { s ->
                        s.copy(peers = s.peers.map { if (it.id == peerId) it.copy(side = side) else it })
                    }
                    shizuku?.accept(event)
                    MineShareAccessibility.instance?.accept(event)
                } else activeInputController()?.accept(event) ?: run {
                    if (event.optString("kind") != "release") {
                        send(JSONObject().put("type", "release_input"))
                        BridgeState.error("เชื่อมต่อ Shizuku หรือเปิดบริการควบคุมด้วย MineShare ในการช่วยเหลือการเข้าถึง แล้วลองใช้อีกครั้ง")
                    }
                }
            }
            "clipboard_text" -> clipboard?.applyFromPeer(event.optString("text"))
            "clipboard_file_offer" -> {
                val offer = event.optLong("offer", 0L)
                val peerId = event.optString("device_id")
                clipboard?.pendingFileOffer = if (offer != 0L && peerId.isNotEmpty()) peerId to offer else null
            }
            "clipboard_image" -> {
                val path = event.optString("path")
                val name = event.optString("name", "clipboard.png")
                val savedUri = FileTransferBridge.saveMediaOrDownload(this, path, name)
                if (savedUri != null) {
                    clipboard?.applyUriFromPeer(savedUri, name)
                    BridgeState.state.update { it.copy(lastFileStatus = "คัดลอกรูป $name ลงคลิปบอร์ดแล้ว") }
                }
            }
            "file_received" -> {
                val path = event.optString("path")
                val name = event.optString("name", "file")
                val savedUri = FileTransferBridge.saveMediaOrDownload(this, path, name)
                if (savedUri != null) {
                    val autoPaste = clipboard?.pasteFileOnArrival == true
                    clipboard?.pasteFileOnArrival = false
                    clipboard?.applyUriFromPeer(savedUri, name) {
                        if (autoPaste) {
                            if (shizuku?.isReady == true) shizuku?.triggerPaste()
                            else MineShareAccessibility.instance?.triggerPaste()
                        }
                    }
                }
                BridgeState.state.update {
                    it.copy(lastFileStatus = if (savedUri != null) "บันทึกและคัดลอก $name แล้ว" else "รับไฟล์ $name ล้มเหลว")
                }
            }
            "file_progress" -> {
                val name = event.optString("name", "file")
                val status = event.optString("status")
                BridgeState.state.update {
                    it.copy(lastFileStatus = "$name ($status)")
                }
            }
            "error" -> BridgeState.error(event.optString("message", "Connection failed."))
        }
    }

    private fun updateForeground(capture: Boolean) {
        val open = PendingIntent.getActivity(this, 0, Intent(this, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE)
        val stop = PendingIntent.getService(this, 1, Intent(this, BridgeService::class.java).setAction("stop"), PendingIntent.FLAG_IMMUTABLE)
        val banking = PendingIntent.getService(this, 2, Intent(this, BridgeService::class.java).setAction("banking_mode_stop"), PendingIntent.FLAG_IMMUTABLE)
        val notification = Notification.Builder(this, "bridge")
            .setSmallIcon(com.mineshare.mobile.R.drawable.ic_mineshare_notification).setContentTitle("MineShare พร้อมใช้งาน")
            .setContentText(if (capture) "กำลังแชร์เสียงมือถือ · แตะเพื่อจัดการ" else "พร้อมเชื่อมต่อคอมพิวเตอร์ · แตะเพื่อจัดการ")
            .setContentIntent(open).setOngoing(true)
            .addAction(Notification.Action.Builder(null, "พักการเชื่อมต่อ", stop).build())
            .addAction(Notification.Action.Builder(null, "โหมดแอปธนาคาร", banking).build())
            .build()
        var types = ServiceInfo.FOREGROUND_SERVICE_TYPE_CONNECTED_DEVICE or ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PLAYBACK
        if (capture) types = types or ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PROJECTION
        startForeground(1, notification, types)
    }

    override fun onConfigurationChanged(newConfig: Configuration) {
        super.onConfigurationChanged(newConfig)
        val bounds = getSystemService(WindowManager::class.java).maximumWindowMetrics.bounds
        send(JSONObject().put("type", "display").put("width", bounds.width()).put("height", bounds.height()))
        shizuku?.refreshBounds()
        MineShareAccessibility.instance?.refreshBounds()
    }

    override fun onDestroy() {
        eventLoopRunning = false
        shizuku?.stop()
        shizuku = null
        clipboard?.stop()
        discovery?.close()
        audio?.close()
        scope.cancel()
        if (started) NativeBridge.stop()
        eventThread?.let { runCatching { it.join(300) } }
        eventThread = null
        started = false
        MineShareAccessibility.instance?.release()
        BridgeState.service = null
        BridgeState.state.update {
            PhoneState(
                accessibility = MineShareAccessibility.instance != null,
                inputBackend = resolveInputBackend(false, MineShareAccessibility.instance != null),
                error = it.error,
            )
        }
        MineShareTileService.requestSync(this)
        super.onDestroy()
    }
}

/** Remembers that the user paused MineShare, so reopening the app does not reconnect on its own. */
object ConnectionPrefs {
    private fun prefs(context: android.content.Context) = context.getSharedPreferences("connection", android.content.Context.MODE_PRIVATE)
    fun paused(context: android.content.Context) = prefs(context).getBoolean("paused", false)
    fun setPaused(context: android.content.Context, value: Boolean) { prefs(context).edit().putBoolean("paused", value).apply() }
}
