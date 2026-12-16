use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result};
use mineshare_audio::AudioPlayback;
use mineshare_core::DeviceId;
use mineshare_input::InputInject;
use mineshare_net::{Initiator, PeerAdvert, Responder};
use parking_lot::Mutex;
use tokio::net::{TcpListener, TcpStream};
use tracing::{debug, error, info, warn};

use crate::audio_pipeline::AudioHub;
use crate::input_pipeline::InputHub;

use super::*;
#[allow(unused_imports)]
use super::{handshake::*, inject_dispatch::*, session::*, stats::*};

pub(super) const RECONNECT_HEALTHY_SESSION: Duration = Duration::from_secs(10);
pub(super) const RECONNECT_MIN_DELAY: Duration = Duration::from_millis(250);
/// Kept low on purpose: a trusted peer that returns after a LAN outage may
/// never re-announce (see `forget_offline_peer`), so no kick arrives and
/// this cap bounds recovery toward the 5 s reconnect target.
pub(super) const RECONNECT_MAX_DELAY: Duration = Duration::from_secs(4);

/// Retry delay after `failures` consecutive failed dials. The first retries
/// stay fast for a transient Wi-Fi blip; an unreachable peer settles at the
/// cap, roughly halving overnight dials versus retrying right after each
/// 4 s connect timeout. A [`kick_reconnect`] while waiting cuts the delay
/// short (one landing mid-dial is not retained).
pub(super) fn reconnect_backoff(failures: u32) -> Duration {
    if failures <= 2 {
        return RECONNECT_MIN_DELAY;
    }
    let exp = (failures - 2).min(6);
    (Duration::from_secs(1) * (1u32 << exp) / 2).clamp(RECONNECT_MIN_DELAY, RECONNECT_MAX_DELAY)
}

pub(super) fn reconnect_initial_delay(local_id: DeviceId, peer_id: DeviceId) -> Duration {
    if local_id.0 < peer_id.0 {
        Duration::ZERO
    } else {
        STANDBY_RECONNECT_DELAY
    }
}

pub(super) fn forget_offline_peer(
    peers: &mut HashMap<DeviceId, PeerAdvert>,
    id: DeviceId,
    trusted: bool,
) {
    // mDNS expiry is a discovery hint, not a revocation of a paired device.
    // Retain its last endpoint so the existing worker can redial even if the
    // router never sends a fresh advertisement after a temporary LAN outage.
    if !trusted {
        peers.remove(&id);
    }
}

/// Echo-loop guard: the peer's *sysout* coming out of our speakers
/// is what our own loopback re-captures and would forward back as a
/// new sysout frame — that's the feedback loop. Mic frames don't
/// loop the same way (they originate from a separate physical
/// device), so we deliberately track only peer-sysout arrivals
/// here. Mixing mic into the guard causes user-talk-while-music-
/// plays scenarios to stutter the music: every breath/keyboard
/// click captured by the peer's mic would briefly suppress our
/// sysout forwarding.
///
/// We *only* arm the guard on substantial Opus payloads — a silent
/// stream still sends ~3-byte comfort-noise frames at 50 fps, and
/// counting those would permanently suppress whichever side talks
/// last (a deadlock on idle). 12 bytes is well above DTX/CN size
/// while still triggering on quiet music.
#[allow(clippy::too_many_arguments)]
pub(super) async fn accept_loop(
    listener: TcpListener,
    static_priv: Vec<u8>,
    identity: Arc<crate::identity::Identity>,
    inject: Arc<dyn InputInject>,
    playback: Arc<dyn AudioPlayback>,
    mic_playback: Arc<dyn AudioPlayback>,
    input_bcast: InputHub,
    bcast: AudioHub,
) {
    let handshakes = Arc::new(tokio::sync::Semaphore::new(8));
    loop {
        match listener.accept().await {
            Ok((stream, addr)) => {
                if SESSIONS.control().paused {
                    continue;
                }
                let Ok(permit) = handshakes.clone().try_acquire_owned() else {
                    debug!(%addr, "too many pending peer connections");
                    continue;
                };
                debug!(%addr, "incoming connection");
                let key = static_priv.clone();
                let identity = identity.clone();
                let inject = inject.clone();
                let playback = playback.clone();
                let mic_playback = mic_playback.clone();
                let input_bcast = input_bcast.clone();
                let bcast = bcast.clone();
                tokio::spawn(async move {
                    let _permit = permit;
                    if let Err(e) = handle_inbound(
                        stream,
                        &key,
                        identity,
                        inject,
                        playback,
                        mic_playback,
                        input_bcast,
                        bcast,
                    )
                    .await
                    {
                        warn!(%addr, error = %e, "inbound peer session ended");
                    }
                });
            }
            Err(e) => {
                error!(error = %e, "accept error");
                tokio::time::sleep(std::time::Duration::from_millis(200)).await;
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn handle_inbound(
    mut stream: TcpStream,
    static_priv: &[u8],
    identity: Arc<crate::identity::Identity>,
    inject: Arc<dyn InputInject>,
    playback: Arc<dyn AudioPlayback>,
    mic_playback: Arc<dyn AudioPlayback>,
    input_bcast: InputHub,
    bcast: AudioHub,
) -> Result<()> {
    let peer_addr = stream.peer_addr()?;
    stream.set_nodelay(true)?;
    let mut resp = Responder::new(static_priv)?;
    let session = tokio::time::timeout(SETUP_TIMEOUT, resp.handshake(&mut stream))
        .await
        .context("inbound Noise handshake timed out")??;
    info!(
        %peer_addr,
        peer_pub = %hex_short(&session.remote_static),
        "inbound Noise XX handshake completed"
    );
    run_peer_session(
        stream,
        session,
        identity,
        false, // is_initiator: we accepted, peer dialed us
        None,
        inject,
        playback,
        mic_playback,
        input_bcast,
        bcast,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn dial_and_run(
    peer: &PeerAdvert,
    known: &Arc<Mutex<HashMap<DeviceId, PeerAdvert>>>,
    request: Option<crate::session::OutgoingRequest>,
    static_priv: &[u8],
    identity: Arc<crate::identity::Identity>,
    inject: Arc<dyn InputInject>,
    playback: Arc<dyn AudioPlayback>,
    mic_playback: Arc<dyn AudioPlayback>,
    input_bcast: InputHub,
    bcast: AudioHub,
) -> Result<()> {
    // One deadline across the advertised routes: disconnected/virtual adapters
    // must not hold a user request behind repeated per-address timeouts.
    let started = std::time::Instant::now();
    let mut stream = mineshare_net::connect::connect_peer_refreshing(|| {
        let peers = known.lock();
        let latest = peers.get(&peer.device_id).unwrap_or(peer);
        (latest.addresses.clone(), latest.control_port)
    })
    .await?;
    info!(
        peer = %peer.device_id,
        address = %stream.peer_addr()?,
        elapsed_ms = started.elapsed().as_millis(),
        "peer TCP route connected"
    );
    stream.set_nodelay(true)?;
    let mut init = Initiator::new(static_priv)?;
    let session = tokio::time::timeout(SETUP_TIMEOUT, init.handshake(&mut stream))
        .await
        .context("outbound Noise handshake timed out")??;
    info!(
        peer = %peer.device_id,
        peer_pub = %hex_short(&session.remote_static),
        "outbound Noise XX handshake completed"
    );
    run_peer_session(
        stream,
        session,
        identity,
        true, // is_initiator: we dialed
        Some((peer.device_id, request)),
        inject,
        playback,
        mic_playback,
        input_bcast,
        bcast,
    )
    .await
}
