//! Daemon runtime — what `mineshare-daemon run` (default) does.
//!
//! After mDNS discovery + Noise XX handshake, two peers exchange UDP port
//! numbers over the encrypted TCP control channel and then forward captured
//! mouse/keyboard events over UDP. M1 forwards *all* captured events
//! continuously; M2 will gate forwarding via the source/routing FSMs.

use std::collections::{HashMap, HashSet};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::Duration;

use anyhow::{Context, Result};
use mineshare_audio::{AudioPlayback, CapturedAudio};
use mineshare_core::DeviceId;
use mineshare_input::{InputEvent, InputInject, make_capture, make_inject};
use mineshare_net::{Discovery, DiscoveryEvent, PeerAdvert};
use parking_lot::Mutex;
use serde::Serialize;
use tokio::net::TcpListener;
use tokio::sync::mpsc;
use tracing::{debug, info, warn};

use crate::audio_pipeline::{AudioHub, MAX_AUDIO_AGE};
use crate::identity::Identity;
use crate::input_pipeline::InputHub;
use crate::logs;
pub use mineshare_protocol::*;

#[path = "../peer_routes.rs"]
mod peer_routes;
pub use peer_routes::{
    PeerSessionStatus, connected_peers, push_peer_side, select_input_peer, set_peer_audio_route,
    set_peer_audio_volume,
};

mod handshake;
mod inject_dispatch;
mod reconnect;
mod session;
mod stats;
#[cfg(test)]
mod tests;

use reconnect::*;
use stats::*;

pub(super) const DEFAULT_CONTROL_PORT: u16 = 0; // 0 = OS-assigned
pub(super) const STANDBY_RECONNECT_DELAY: Duration = Duration::from_secs(3);
pub(super) const SETUP_TIMEOUT: Duration = Duration::from_secs(5);
pub(super) const CONTROL_IDLE_TIMEOUT: Duration = Duration::from_secs(10);
pub(super) static SESSIONS: crate::session::Sessions = crate::session::Sessions::new();
pub(super) static NEARBY: std::sync::LazyLock<Mutex<HashMap<DeviceId, PeerAdvert>>> =
    std::sync::LazyLock::new(|| Mutex::new(HashMap::new()));
pub use crate::session::ConnectionControl;

#[derive(Clone, Serialize)]
pub struct NearbyPeer {
    device_id: DeviceId,
    display_name: String,
    os: String,
    addresses: Vec<IpAddr>,
    trusted: bool,
    connected: bool,
    request_supported: bool,
}
pub fn nearby_peers() -> Vec<NearbyPeer> {
    let connected = SESSIONS.control().connected_peer_ids;
    let trusted = crate::trust::list_trusted();
    let mut peers: Vec<_> = NEARBY
        .lock()
        .values()
        .map(|peer| NearbyPeer {
            device_id: peer.device_id,
            display_name: peer.display_name.clone(),
            os: peer.os.clone(),
            addresses: peer.addresses.clone(),
            trusted: trusted
                .iter()
                .any(|known| known.device_id == peer.device_id.to_string()),
            connected: connected.contains(&peer.device_id.to_string()),
            request_supported: peer.pairing_protocol == 5,
        })
        .collect();
    peers.sort_by(|a, b| {
        a.display_name
            .cmp(&b.display_name)
            .then(a.device_id.to_string().cmp(&b.device_id.to_string()))
    });
    peers
}
pub fn request_pairing(device_id: &str) -> Result<()> {
    let id = DeviceId(uuid::Uuid::parse_str(device_id).context("invalid device ID")?);
    let peer = NEARBY
        .lock()
        .get(&id)
        .cloned()
        .context("computer is no longer nearby")?;
    anyhow::ensure!(
        peer.pairing_protocol == 5,
        "update MineShare on the other computer before pairing"
    );
    anyhow::ensure!(
        !peer.addresses.is_empty(),
        "computer has no reachable address"
    );
    anyhow::ensure!(
        !SESSIONS
            .control()
            .connected_peer_ids
            .iter()
            .any(|id| id == device_id),
        "computer is already connected"
    );
    SESSIONS.request(device_id)?;
    Ok(())
}

pub fn connection_control() -> ConnectionControl {
    let mut control = SESSIONS.control();
    control.active_input_peer_id = peer_routes::active_id();
    control.connected_peer_id = control.active_input_peer_id.clone();
    control.selected_peer = selected_peer_info(
        crate::trust::selected_peer().as_deref(),
        &crate::trust::list_trusted(),
        &NEARBY.lock(),
    );
    control
}

pub(super) fn selected_peer_info(
    selected: Option<&str>,
    trusted: &[crate::trust::TrustedPeer],
    nearby: &HashMap<DeviceId, PeerAdvert>,
) -> Option<crate::session::SelectedPeer> {
    let peer = trusted
        .iter()
        .find(|peer| Some(peer.device_id.as_str()) == selected)?;
    // Discovery only supplies a display hint for the matching saved identity.
    // Legacy trust records contain no OS, so do not guess one for an offline peer.
    let os = nearby
        .values()
        .find(|advert| advert.device_id.to_string() == peer.device_id)
        .map(|advert| advert.os.clone())
        .filter(|os| !os.is_empty());
    Some(crate::session::SelectedPeer {
        device_id: peer.device_id.clone(),
        display_name: peer.display_name.clone(),
        os,
    })
}
pub(crate) fn revoke_peer_session(device_id: &str) {
    SESSIONS.cancel_peer(device_id);
}
pub fn set_connections_paused(paused: bool) {
    SESSIONS.set_paused(paused);
    if paused {
        crate::pairing::set_phase(crate::pairing::PairingPhase::None);
    }
}
pub fn set_pairing_enabled(enabled: bool) -> Result<()> {
    SESSIONS.set_pairing_enabled(enabled)?;
    if !enabled {
        crate::pairing::set_phase(crate::pairing::PairingPhase::None);
    }
    Ok(())
}
pub(super) static PEER_PLAYBACK_ENABLED: AtomicBool = AtomicBool::new(false);
pub(super) static LOCAL_TOUCHPAD_CAPABILITIES: AtomicU32 = AtomicU32::new(0);

/// Wakes reconnect loops that are backing off: a peer re-announcing itself,
/// a user connect request, or resuming from pause means "dial now".
pub(super) static RECONNECT_KICK: tokio::sync::Notify = tokio::sync::Notify::const_new();

pub(crate) fn kick_reconnect() {
    RECONNECT_KICK.notify_waiters();
}

/// A session that stayed up this long counts as healthy, so its failure
/// restarts backoff from the fastest retry.

#[derive(Debug, Clone, Copy)]
pub struct RunOpts {
    pub capture: bool,
    pub inject: bool,
    /// Start audio capture and playback pipelines. Input capture/injection
    /// remain independently controlled by `capture` and `inject`.
    pub audio: bool,
}

fn audio_component_enabled(audio: bool, disable_env: &str) -> bool {
    audio && std::env::var_os(disable_env).is_none()
}

pub async fn run(opts: RunOpts) -> Result<()> {
    logs::init()?;
    // This guard lives at the runtime seam rather than in either executable:
    // GUI + headless daemon therefore cannot open duplicate network/audio/
    // input pipelines in the same Windows user session.
    let _runtime_owner = crate::runtime_owner::RuntimeOwner::acquire()?;
    let sysout_capture_enabled =
        audio_component_enabled(opts.audio, "MINESHARE_DISABLE_SYSOUT_CAPTURE");
    let mic_capture_enabled = audio_component_enabled(opts.audio, "MINESHARE_DISABLE_MIC_CAPTURE");
    let audio_playback_enabled =
        audio_component_enabled(opts.audio, "MINESHARE_DISABLE_AUDIO_PLAYBACK");
    let mic_playback_enabled =
        audio_component_enabled(opts.audio, "MINESHARE_DISABLE_MIC_PLAYBACK");

    PEER_PLAYBACK_ENABLED.store(opts.inject && audio_playback_enabled, Ordering::Release);
    let identity = Identity::load_or_create().context("identity bootstrap failed")?;

    // Push the persisted layout to the input modules before any
    // capture starts so edge detection / boundary warp / virt_x
    // sign convention come up in the right orientation.
    let layout_cfg = crate::layout::current();
    let side = match layout_cfg.peer_side {
        crate::layout::PeerSide::Left => mineshare_input::PeerSide::Left,
        crate::layout::PeerSide::Right => mineshare_input::PeerSide::Right,
        crate::layout::PeerSide::Top => mineshare_input::PeerSide::Top,
        crate::layout::PeerSide::Bottom => mineshare_input::PeerSide::Bottom,
    };
    mineshare_input::set_peer_side(side);

    info!(
        device_id = %identity.device_id,
        name = %identity.display_name,
        os = %identity.os,
        capture = opts.capture,
        inject = opts.inject,
        audio = opts.audio,
        sysout_capture = sysout_capture_enabled,
        mic_capture = mic_capture_enabled,
        audio_playback = audio_playback_enabled,
        mic_playback = mic_playback_enabled,
        peer_side = ?layout_cfg.peer_side,
        "MineShare daemon starting"
    );

    // Stage 10: load persisted mouse-sensitivity / scroll-invert
    // prefs and push them into the input layer before any capture
    // starts. Failure-safe — bad JSON falls back to defaults.
    crate::settings::install_loaded();

    // --- Input capture ----------------------------------------------------
    // Separate bounded ingress for input and per-stream audio freshness.
    // Input merges adjacent legal pointer updates before capacity pressure.
    // A discrete overflow fails the session closed; teardown releases held keys.
    // Audio has independent per-stream mailboxes with a capture-ingress deadline.
    mineshare_input::set_peer_edge_selector(peer_routes::select_edge);
    let input_bcast = InputHub::default();
    let wire_bcast = AudioHub::default();

    let input_for_cap = input_bcast.clone();
    let cap_sink: std::sync::Arc<dyn Fn(InputEvent) + Send + Sync + 'static> =
        std::sync::Arc::new(move |ev: InputEvent| {
            input_for_cap.send(ev);
        });

    let cap_started = if opts.capture {
        match make_capture() {
            Ok(mut cap) => match cap.start(cap_sink) {
                Ok(()) => {
                    info!("input capture started (passive)");
                    Some(cap)
                }
                Err(e) => {
                    warn!(error = %e, "input capture failed to start — will run inject-only");
                    None
                }
            },
            Err(e) => {
                warn!(error = %e, "no input capture available on this platform");
                None
            }
        }
    } else {
        info!("capture disabled via --no-capture");
        None
    };
    let _cap_alive = cap_started;

    // --- Audio sysout capture (Win loopback / Linux PipeWire monitor) --
    // Capture is real-time and lossy by nature. Bound the cross-thread queue
    // so a stalled runtime cannot accumulate minutes of stale audio or grow
    // memory without limit during long-running sessions.
    const AUDIO_CAPTURE_QUEUE_CAPACITY: usize = 4;
    let (audio_cap_tx, mut audio_cap_rx) =
        mpsc::channel::<CapturedAudio>(AUDIO_CAPTURE_QUEUE_CAPACITY);
    let (mic_cap_tx, mut mic_cap_rx) = mpsc::channel::<CapturedAudio>(AUDIO_CAPTURE_QUEUE_CAPACITY);
    let audio_cap_started = if opts.capture && sysout_capture_enabled {
        let sysout_wire = wire_bcast.clone();
        let sysout_sink = mineshare_audio::CaptureSink::new(audio_cap_tx.clone(), move || {
            crate::audio_status::SEND_SYSOUT.load(Ordering::Relaxed)
                && sysout_wire.receiver_count() != 0
        });
        match mineshare_audio::make_sysout_capture() {
            Ok(mut cap) => match cap.start(sysout_sink) {
                Ok(()) => {
                    info!("audio sysout capture started");
                    Some(cap)
                }
                Err(e) => {
                    warn!(error = %e, "audio sysout capture failed to start");
                    None
                }
            },
            Err(e) => {
                info!(reason = %e, "audio sysout capture not available — skipping");
                None
            }
        }
    } else {
        info!("audio sysout capture disabled");
        None
    };
    let sysout_capture_status = audio_cap_started
        .as_ref()
        .map(|capture| capture.backend_status())
        .unwrap_or_default();
    let _audio_cap_alive = audio_cap_started;

    // --- Mic capture (M3 Slice 3) --------------------------------------
    // Default input device on each platform — cpal handles WASAPI on
    // Windows and ALSA-via-PipeWire on Linux. Frames carry the
    // `StreamKind::Mic` tag so the receiver can route them to a
    // virtual mic device (PipeWire null-sink / VB-CABLE) rather than
    // mixing them with sysout into the speakers.
    let mic_cap_started = if opts.capture && mic_capture_enabled {
        let mic_wire = wire_bcast.clone();
        let mic_sink = mineshare_audio::CaptureSink::new(mic_cap_tx, move || {
            crate::audio_status::SEND_MIC.load(Ordering::Relaxed) && mic_wire.receiver_count() != 0
        });
        match mineshare_audio::make_mic_capture() {
            Ok(mut cap) => match cap.start(mic_sink) {
                Ok(()) => {
                    info!("mic capture started");
                    Some(cap)
                }
                Err(e) => {
                    warn!(error = %e, "mic capture failed to start");
                    None
                }
            },
            Err(e) => {
                info!(reason = %e, "mic capture not available — skipping");
                None
            }
        }
    } else {
        None
    };
    let mic_capture_status = mic_cap_started
        .as_ref()
        .map(|capture| capture.backend_status())
        .unwrap_or_default();
    let _mic_cap_alive = mic_cap_started;

    let bcast_for_audio_drain = wire_bcast.clone();
    tokio::spawn(async move {
        let mut sysout_wire_seq = 0u32;
        let mut mic_wire_seq = 0u32;
        let mut sysout_open = true;
        let mut mic_open = true;
        loop {
            let captured = tokio::select! {
                frame = audio_cap_rx.recv(), if sysout_open => { if frame.is_none() {sysout_open=false;} frame },
                frame = mic_cap_rx.recv(), if mic_open => { if frame.is_none() {mic_open=false;} frame },
                else => break,
            };
            let Some(mut frame) = captured else { continue };
            if frame.captured_at.elapsed() > MAX_AUDIO_AGE {
                bcast_for_audio_drain.note_capture_expired();
                continue;
            }
            // GUI-driven outbound toggle — flipped from the Audio
            // tab. Off → drop the frame before it hits the broadcast
            // (capture pipeline keeps running so re-enable is
            // instant; we just don't forward).
            let pass = match frame.stream {
                mineshare_audio::StreamKind::SysOut => {
                    crate::audio_status::SEND_SYSOUT.load(std::sync::atomic::Ordering::Relaxed)
                }
                mineshare_audio::StreamKind::Mic => {
                    crate::audio_status::SEND_MIC.load(std::sync::atomic::Ordering::Relaxed)
                }
            };
            if !pass {
                continue;
            }

            // Opus DTX still emits tiny comfort-noise payloads. Silence does
            // not need transport keepalives (the control channel already has
            // them), so suppress these packets and avoid ~100 idle UDP pps.
            if frame.opus.len() <= DTX_COMFORT_NOISE_MAX_BYTES {
                continue;
            }

            // Echo-loop guard ONLY applies to sysout: when the peer
            // is talking and we play it back, our own loopback
            // re-captures it and would feed a runaway loop. Mic
            // frames originate from a physically separate device
            // (the user's mic) and don't have this problem, so we
            // forward them unconditionally.
            if matches!(frame.stream, mineshare_audio::StreamKind::SysOut) {
                let last = LAST_PEER_SYSOUT_AT_MS.load(Ordering::Relaxed);
                if should_suppress_outbound_sysout(last, now_ms()) {
                    continue;
                }
            }
            frame.seq = match frame.stream {
                mineshare_audio::StreamKind::SysOut => {
                    let seq = sysout_wire_seq;
                    sysout_wire_seq = sysout_wire_seq.wrapping_add(1);
                    seq
                }
                mineshare_audio::StreamKind::Mic => {
                    let seq = mic_wire_seq;
                    mic_wire_seq = mic_wire_seq.wrapping_add(1);
                    seq
                }
            };
            bcast_for_audio_drain.send(frame);
        }
        debug!("audio capture pump terminated");
    });

    // --- Input injection --------------------------------------------------
    let inject: Arc<dyn InputInject> = if opts.inject {
        match make_inject() {
            Ok(boxed) => {
                info!("input inject ready");
                Arc::from(boxed)
            }
            Err(e) => {
                warn!(error = %e, "no input inject available — running capture-only");
                Arc::new(NullInject)
            }
        }
    } else {
        info!("inject disabled via --no-inject");
        Arc::new(NullInject)
    };
    let mut touchpad_capabilities = mineshare_input::local_touchpad_capabilities();
    if !opts.capture {
        touchpad_capabilities &= !(mineshare_input::TOUCHPAD_CAP_FRAME_CAPTURE
            | mineshare_input::TOUCHPAD_CAP_ACTION_CAPTURE);
    }
    if !opts.inject {
        touchpad_capabilities &= !(mineshare_input::TOUCHPAD_CAP_FRAME_INJECT
            | mineshare_input::TOUCHPAD_CAP_ACTION_INJECT);
    }
    LOCAL_TOUCHPAD_CAPABILITIES.store(touchpad_capabilities, Ordering::Release);
    info!(
        capabilities = format_args!("{touchpad_capabilities:#x}"),
        "local touchpad capability probe complete"
    );

    // --- Audio playback ---------------------------------------------------
    // Playback is built on both sides so either end can render the
    // peer's sysout. Slice 1 only uses it on the Linux side, but
    // running it everywhere is harmless if no audio frames arrive.
    let playback: Arc<dyn AudioPlayback> = if opts.inject && audio_playback_enabled {
        match mineshare_audio::make_playback() {
            Ok(p) => {
                info!("audio playback ready");
                Arc::from(p)
            }
            Err(e) => {
                warn!(error = %e, "audio playback unavailable — sysout from peer will be silent");
                Arc::new(NullPlayback)
            }
        }
    } else {
        info!("audio playback disabled");
        Arc::new(NullPlayback)
    };

    // --- Virtual mic playback (M3 Slice 3b) -----------------------------
    // The peer's Mic frames need their own sink so apps on this side
    // see a "MineShare Mic" input device. Linux gets a PipeWire
    // null-sink we create at startup; Windows uses VB-CABLE if the
    // user installed it. Either failure is non-fatal — the bridge
    // keeps working, mic frames just become silent on this side until
    // VB-CABLE is installed (or the daemon restarted).
    let mic_playback: Arc<dyn AudioPlayback> = if opts.inject && mic_playback_enabled {
        match mineshare_audio::make_virtual_mic_playback() {
            Ok(p) => {
                info!("virtual mic playback ready");
                let backend = if cfg!(target_os = "windows") {
                    crate::audio_status::VirtualMicBackend::VbCable
                } else {
                    crate::audio_status::VirtualMicBackend::Pipewire
                };
                crate::audio_status::set_virtual_mic_backend(backend);
                Arc::from(p)
            }
            Err(e) => {
                warn!(reason = %e, "virtual mic playback unavailable — peer mic frames will be dropped");
                crate::audio_status::set_virtual_mic_backend(
                    crate::audio_status::VirtualMicBackend::Unavailable,
                );
                Arc::new(NullPlayback)
            }
        }
    } else {
        Arc::new(NullPlayback)
    };

    crate::audio_status::install_backend_statuses(
        sysout_capture_status,
        playback.backend_status(),
        mic_capture_status,
        mic_playback.backend_status(),
    );

    // --- Control listener -------------------------------------------------
    let listener = TcpListener::bind(SocketAddr::new(
        IpAddr::V4(Ipv4Addr::UNSPECIFIED),
        DEFAULT_CONTROL_PORT,
    ))
    .await
    .context("failed to bind control listener")?;
    let local_port = listener.local_addr()?.port();
    info!(port = local_port, "control listener bound");

    let known_peers: Arc<Mutex<HashMap<DeviceId, PeerAdvert>>> =
        Arc::new(Mutex::new(HashMap::new()));
    // in_flight: peers for which a reconnect-loop task is currently running.
    // Guards against spawning a second loop for the same peer (e.g. if a stale
    // task survives across a daemon restart or a rapid PeerOnline/PeerOffline
    // cycle races with the reconnect sleep).
    let in_flight: Arc<Mutex<HashSet<DeviceId>>> = Arc::new(Mutex::new(HashSet::new()));

    let identity_arc = Arc::new(identity);
    let resp_static = identity_arc.noise_static_priv.clone();
    let resp_identity = identity_arc.clone();
    let resp_inject = inject.clone();
    let resp_playback = playback.clone();
    let resp_mic_playback = mic_playback.clone();
    let resp_input_bcast = input_bcast.clone();
    let resp_bcast = wire_bcast.clone();
    tokio::spawn(async move {
        accept_loop(
            listener,
            resp_static,
            resp_identity,
            resp_inject,
            resp_playback,
            resp_mic_playback,
            resp_input_bcast,
            resp_bcast,
        )
        .await;
    });

    // --- mDNS announce + browse ------------------------------------------
    let mut discovery = Discovery::new()?;
    let advert = PeerAdvert {
        device_id: identity_arc.device_id,
        display_name: identity_arc.display_name.clone(),
        os: identity_arc.os.clone(),
        control_port: local_port,
        // mDNS follows all active interfaces, including ones that return after
        // startup. A one-time default-route lookup freezes stale DHCP addresses.
        addresses: Vec::new(),
        pairing_protocol: 5,
    };
    discovery.announce(&advert)?;

    // Register the mDNS goodbye as the process-exit hook so a graceful
    // quit (GUI tray "Quit" → app.exit(0), which skips teardown) still
    // tells peers we're leaving immediately instead of stranding a stale
    // advert until the cache TTL expires.
    crate::register_shutdown_hook(Box::new(discovery.goodbye_fn()));

    let (tx, mut rx) = mpsc::channel::<DiscoveryEvent>(32);
    discovery.browse(tx)?;

    let init_static = identity_arc.noise_static_priv.clone();
    let init_identity = identity_arc.clone();
    let known = known_peers.clone();
    let local_id = identity_arc.device_id;

    let recovery_interval = Duration::from_secs(5);
    let mut recovery = tokio::time::interval_at(
        tokio::time::Instant::now() + recovery_interval,
        recovery_interval,
    );
    recovery.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        let evt = tokio::select! {
            event = rx.recv() => match event { Some(event) => event, None => break },
            _ = recovery.tick() => {
                if !SESSIONS.control().paused && !crate::status::peer_connected() {
                    discovery.refresh_browse();
                }
                continue;
            }
        };
        match evt {
            DiscoveryEvent::PeerOnline(peer) => {
                if peer.device_id == local_id {
                    debug!("ignoring own advert");
                    continue;
                }
                NEARBY.lock().insert(peer.device_id, peer.clone());
                // Always refresh the stored advert so the endpoint is
                // current. A live reconnect loop re-reads `known_peers`
                // every iteration, so a peer that restarted with a new
                // ephemeral port / DHCP IP is picked up automatically once
                // discovery forwards the changed endpoint (see P0).
                let was_new = {
                    let mut k = known.lock();
                    let new = !k.contains_key(&peer.device_id);
                    k.insert(peer.device_id, peer.clone());
                    new
                };
                if was_new {
                    info!(
                        peer = %peer.device_id,
                        name = %peer.display_name,
                        os = %peer.os,
                        addrs = ?peer.addresses,
                        port = peer.control_port,
                        "peer discovered"
                    );
                } else {
                    info!(
                        peer = %peer.device_id,
                        addrs = ?peer.addresses,
                        port = peer.control_port,
                        "peer re-announced — endpoint refreshed"
                    );
                }

                {
                    // in_flight guard does double duty:
                    //   * dedupes concurrent spawns (duplicate mDNS events), and
                    //   * lets a re-announce RE-ARM the dial when the previous
                    //     loop has exited (peer went offline then came back).
                    // If a loop is already running it stays — it will read the
                    // refreshed `known_peers` entry and dial the new endpoint
                    // on its next iteration, so skipping the spawn is correct.
                    {
                        let mut f = in_flight.lock();
                        if f.contains(&peer.device_id) {
                            debug!(peer = %peer.device_id, "reconnect loop already running — it will pick up the refreshed endpoint");
                            kick_reconnect();
                            continue;
                        }
                        f.insert(peer.device_id);
                    }

                    let init_static = init_static.clone();
                    let init_identity = init_identity.clone();
                    let inject = inject.clone();
                    let playback = playback.clone();
                    let mic_playback = mic_playback.clone();
                    let input_bcast_for_loop = input_bcast.clone();
                    let bcast = wire_bcast.clone();
                    let known_for_loop = known.clone();
                    let in_flight_for_loop = in_flight.clone();
                    let peer_id = peer.device_id;
                    let initial_delay = reconnect_initial_delay(local_id, peer_id);
                    // Reconnect loop: redial after each session ends as long
                    // as the peer is still in `known_peers` (mDNS hasn't
                    // observed it dropping). This is what keeps us
                    // reconnecting after the peer's daemon restarts.
                    tokio::spawn(async move {
                        if !initial_delay.is_zero() {
                            debug!(peer = %peer_id, ?initial_delay, "standby reconnect armed");
                            tokio::time::sleep(initial_delay).await;
                        }
                        let mut failures = 0u32;
                        loop {
                            let peer_now = {
                                let k = known_for_loop.lock();
                                match k.get(&peer_id) {
                                    Some(p) => p.clone(),
                                    None => {
                                        debug!(peer = %peer_id, "peer offline — exiting reconnect loop");
                                        in_flight_for_loop.lock().remove(&peer_id);
                                        return;
                                    }
                                }
                            };
                            // The lower device id normally dials first. The
                            // other side is a failover for one-sided mDNS and
                            // must stay idle while either session is healthy.
                            let peer_id_string = peer_id.to_string();
                            let selected_trusted = crate::trust::should_reconnect(&peer_id_string);
                            if peer_now.pairing_protocol != 5
                                || !SESSIONS.can_dial(&peer_id_string, selected_trusted)
                            {
                                tokio::time::sleep(Duration::from_millis(250)).await;
                                continue;
                            }
                            let request = SESSIONS.outgoing_for(&peer_id_string);
                            let dial_started = std::time::Instant::now();
                            let result = dial_and_run(
                                &peer_now,
                                &known_for_loop,
                                request.clone(),
                                &init_static,
                                init_identity.clone(),
                                inject.clone(),
                                playback.clone(),
                                mic_playback.clone(),
                                input_bcast_for_loop.clone(),
                                bcast.clone(),
                            )
                            .await;
                            if let Some(request) = &request
                                && SESSIONS.finish_request(request.id)
                                && let Err(error) = &result
                            {
                                crate::pairing::set_phase(crate::pairing::PairingPhase::Failed {
                                    reason: error.to_string(),
                                });
                            }
                            if result.is_ok() || dial_started.elapsed() >= RECONNECT_HEALTHY_SESSION
                            {
                                failures = 0;
                            }
                            if result.is_err() {
                                failures = failures.saturating_add(1);
                            }
                            let delay = if SESSIONS.outgoing_for(&peer_id_string).is_some() {
                                RECONNECT_MIN_DELAY
                            } else {
                                reconnect_backoff(failures)
                            };
                            match result {
                                Ok(()) => info!(peer = %peer_id, "session ended — will reconnect"),
                                Err(e) => {
                                    warn!(peer = %peer_id, error = %e, failures, retry_ms = delay.as_millis() as u64, "session error — will reconnect")
                                }
                            }
                            tokio::select! {
                                _ = tokio::time::sleep(delay) => {}
                                _ = RECONNECT_KICK.notified() => {}
                            }
                        }
                    });
                }
            }
            DiscoveryEvent::PeerOffline(id) => {
                NEARBY.lock().remove(&id);
                let trusted = crate::trust::list_trusted()
                    .iter()
                    .any(|peer| peer.device_id == id.to_string());
                forget_offline_peer(&mut known.lock(), id, trusted);
                info!(peer = %id, retrying = trusted, "peer no longer advertised");
            }
        }
    }

    Ok(())
}
