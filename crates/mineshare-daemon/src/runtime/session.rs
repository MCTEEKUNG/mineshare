use std::collections::HashSet;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use anyhow::{Context, Result};
use bincode::config::standard;
use mineshare_audio::AudioPlayback;
use mineshare_core::DeviceId;
use mineshare_input::{ForwardedInputState, InputEvent, InputInject};
use mineshare_net::{EncryptedSession, NoiseSession, TransportDomain};
use tokio::net::{TcpStream, UdpSocket};
use tokio::sync::{broadcast, mpsc};
use tracing::{debug, info, warn};

use crate::audio_pipeline::{AudioHub, SendBudget};
use crate::input_pipeline::{InputHub, merge_motion};

use super::*;
#[allow(unused_imports)]
use super::{handshake::*, inject_dispatch::*, reconnect::*, stats::*};

#[allow(clippy::too_many_arguments)]
pub(super) async fn run_peer_session(
    mut stream: TcpStream,
    session: NoiseSession,
    identity: Arc<crate::identity::Identity>,
    is_initiator: bool,
    target: Option<(DeviceId, Option<crate::session::OutgoingRequest>)>,
    inject: Arc<dyn InputInject>,
    playback: Arc<dyn AudioPlayback>,
    mic_playback: Arc<dyn AudioPlayback>,
    input_bcast: InputHub,
    bcast: AudioHub,
) -> Result<()> {
    let peer_static = session.remote_static;
    let local_wins_control_collision =
        identity.noise_static_pub.as_slice() < peer_static.as_slice();
    let trusted = crate::trust::is_trusted(&peer_static);
    let aead = EncryptedSession::from(session);
    let request = target.as_ref().and_then(|(_, request)| request.as_ref());
    if let Some(request) = request {
        anyhow::ensure!(
            SESSIONS.request_is_current(request),
            "pairing request was cancelled or expired"
        );
    }
    let hello = ConnectionHello {
        magic: CONNECTION_MAGIC,
        device_id: identity.device_id,
        display_name: identity.display_name.clone(),
        trusts_peer: trusted,
        requested: request.is_some(),
    };
    let exchange = async {
        write_encrypted(&mut stream, &aead, &hello).await?;
        read_encrypted::<_, ConnectionHello>(&mut stream, &aead).await
    };
    let remote = tokio::time::timeout(SETUP_TIMEOUT, exchange)
        .await
        .context("pairing hello timed out")??;
    remote.validate_for(target.as_ref().map(|(id, _)| *id))?;
    anyhow::ensure!(
        remote.device_id != identity.device_id,
        "cannot connect to this computer itself"
    );
    anyhow::ensure!(
        !is_initiator || !remote.requested,
        "unexpected reverse pairing request"
    );
    let peer_id = remote.device_id.to_string();
    let trusted = crate::trust::matches_identity(&peer_id, &peer_static) && remote.trusts_peer;
    let consent = hello.requested || remote.requested;
    if !consent {
        anyhow::ensure!(
            trusted && crate::trust::should_reconnect(&peer_id),
            "select this computer and send a pairing request first"
        );
    }
    if let Some(request) = request {
        anyhow::ensure!(
            SESSIONS.request_is_current(request),
            "pairing request was cancelled or expired"
        );
    }
    let claim = SESSIONS.claim(
        &peer_static,
        &peer_id,
        is_initiator == local_wins_control_collision,
        trusted,
        consent,
        request,
    );
    if let Err(error) = &claim
        && consent
    {
        let _ = tokio::time::timeout(
            SETUP_TIMEOUT,
            write_encrypted(
                &mut stream,
                &aead,
                &ControlMsg::PairingDecision {
                    accepted: false,
                    reason: error.to_string(),
                },
            ),
        )
        .await;
    }
    let mut claim = claim?;
    let _lifetime = tokio::select! {
        biased;
        _ = claim.cancelled() => anyhow::bail!("duplicate session superseded"),
        guard = SESSIONS.lifetime(&peer_id).lock_owned() => guard,
    };
    let peer_addr = stream.peer_addr()?;
    // Stage 6.2: enable TCP keepalive on the control socket. Without
    // it a silently-broken connection (mid-game Wi-Fi drop, peer
    // suspended, network partition without TCP RST) leaves us
    // hanging on `read_encrypted` forever — the `peer_in_remote`
    // state stays true, the user's mouse stays grabbed, and the
    // session never tears down. Keepalive forces the kernel to
    // probe and surface a read EOF within ~30 s of silence so
    // the writer/reader/forward tasks can shut down and the
    // caller's reconnect loop kicks in.
    //
    // Also disable Nagle: ControlMsg traffic is small + sparse
    // (Ping/Pong heartbeats, RemoteEvent, ClipboardText, layout
    // pushes), and Nagle's coalescing buffer adds 40-200 ms of
    // latency to every one-shot send. With NODELAY the user's
    // RTT histogram on a LAN drops from ~50 ms to <5 ms — a
    // huge perceived-responsiveness win.
    if let Err(e) = stream.set_nodelay(true) {
        warn!(error = %e, "failed to disable Nagle on control socket");
    }
    if let Err(e) = enable_tcp_keepalive(&stream) {
        warn!(error = %e, "failed to enable TCP keepalive on control socket");
    }

    // Stage 7: PIN-pairing gate. Anyone on the LAN with a fresh
    // mineshare-daemon completes Noise XX (static keys are
    // per-install random, so nothing about that proves identity);
    // the trust list is what stops them from sending input events
    // at us. New peers go through a one-time PIN exchange before
    // we let them past the handshake.
    if consent {
        let _attempt = crate::pairing::Attempt::begin();
        info!(%peer_addr, "peer not in trust list — running PIN pairing");
        let pairing = async {
            let accepted =
                request_consent(&mut stream, &aead, &remote, peer_addr, is_initiator).await?;
            if !accepted {
                return Ok(None);
            }
            let paired = if trusted {
                (peer_id.clone(), remote.display_name.clone())
            } else {
                pair_peer(
                    &mut stream,
                    &aead,
                    &peer_static,
                    peer_addr,
                    is_initiator,
                    &identity,
                    &remote,
                )
                .await?
            };
            crate::trust::select_peer(&paired.0)?;
            Ok(Some(paired))
        };
        let pairing_result = tokio::select! {
            biased;
            _ = claim.cancelled() => anyhow::bail!("pairing superseded by preferred connection"),
            result = tokio::time::timeout(Duration::from_secs(90), pairing) =>
                result.context("pairing timed out").and_then(|result| result),
        };
        match pairing_result {
            Ok(Some(peer_id)) => {
                anyhow::ensure!(claim.is_current(), "pairing session was superseded");
                info!(peer_device = %peer_id.0, "pairing succeeded");
                crate::pairing::set_phase(crate::pairing::PairingPhase::Trusted {
                    peer_name: peer_id.1.clone(),
                });
                claim.mark_trusted();
            }
            Ok(None) => {
                if claim.is_current() {
                    crate::pairing::set_phase(crate::pairing::PairingPhase::None);
                    let _ = SESSIONS.set_pairing_enabled(false);
                }
                return Ok(());
            }
            Err(e) => {
                warn!(%peer_addr, error = %e, "pairing failed — closing session");
                if !claim.is_current() {
                    return Err(e);
                }
                crate::pairing::set_phase(crate::pairing::PairingPhase::Failed {
                    reason: e.to_string(),
                });
                let _ = SESSIONS.set_pairing_enabled(false);
                return Err(e);
            }
        }
    }

    let udp = UdpSocket::bind(SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), 0)).await?;
    let local_udp_port = udp.local_addr()?.port();
    debug!(local_udp_port, "local UDP socket bound for peer");

    let (local_w, local_h) = mineshare_input::local_screen_geometry();
    let announce = PortAnnounce {
        udp_port: local_udp_port,
        daemon_version: crate::build_id(),
        screen_w: local_w,
        screen_h: local_h,
        touchpad_capabilities: LOCAL_TOUCHPAD_CAPABILITIES.load(Ordering::Acquire)
            | STAGED_PASTE_CAPABILITY
            | CLIPBOARD_PNG_CAPABILITY
            | if cfg!(target_os = "windows") {
                mineshare_input::RECEIVER_EDGE_CAPABILITY
            } else {
                0
            },
        capabilities: DeviceCapabilities {
            os: identity.os.clone(),
            pointer: true,
            keyboard: true,
            text_input: false,
            system_audio_send: true,
            system_audio_receive: true,
            clipboard: true,
            files: true,
        },
    };
    let exchange = async {
        write_encrypted(&mut stream, &aead, &announce).await?;
        read_encrypted::<_, PortAnnounce>(&mut stream, &aead).await
    };
    let peer_announce = tokio::select! {
        biased;
        _ = claim.cancelled() => anyhow::bail!("session setup superseded"),
        result = tokio::time::timeout(SETUP_TIMEOUT, exchange) =>
            result.context("peer port exchange timed out")??,
    };
    anyhow::ensure!(
        peer_announce.udp_port != 0,
        "peer announced an invalid UDP port"
    );
    let stats = Arc::new(SessionStats::default());
    anyhow::ensure!(
        crate::compatible_control_build(&peer_announce.daemon_version),
        "incompatible control protocol: update MineShare on both PCs before reconnecting"
    );
    // Complete all fallible setup before publishing shared session state or
    // spawning workers. Otherwise a `?` skips teardown and strands the bridge.
    let playback = if PEER_PLAYBACK_ENABLED.load(Ordering::Acquire) {
        mineshare_audio::make_playback()
            .map(Arc::from)
            .unwrap_or(playback)
    } else {
        playback
    };
    let inject_dispatcher =
        InjectDispatcher::start_for_peer(inject.clone(), stats.clone(), Some(peer_id.clone()))?;
    let peer_udp = SocketAddr::new(peer_addr.ip(), peer_announce.udp_port);
    let staged_paste = peer_announce.touchpad_capabilities & STAGED_PASTE_CAPABILITY != 0;
    let png_clipboard = peer_announce.touchpad_capabilities & CLIPBOARD_PNG_CAPABILITY != 0;
    let peer_touchpad_capabilities =
        peer_announce.touchpad_capabilities & !(STAGED_PASTE_CAPABILITY | CLIPBOARD_PNG_CAPABILITY);
    let local_touchpad_capabilities =
        announce.touchpad_capabilities & !(STAGED_PASTE_CAPABILITY | CLIPBOARD_PNG_CAPABILITY);
    let touchpad_mode = if mineshare_input::native_touchpad_pair_available(
        local_touchpad_capabilities,
        peer_touchpad_capabilities,
    ) {
        "native"
    } else {
        "basic-fallback"
    };
    info!(
        %peer_addr,
        local_udp = local_udp_port,
        peer_udp = %peer_udp,
        peer_ver = %peer_announce.daemon_version,
        local_screen = ?(local_w, local_h),
        peer_screen = ?(peer_announce.screen_w, peer_announce.screen_h),
        local_touchpad_capabilities = format_args!("{local_touchpad_capabilities:#x}"),
        peer_touchpad_capabilities = format_args!("{peer_touchpad_capabilities:#x}"),
        touchpad_mode,
        "input UDP channel established"
    );

    // A failed cleanup from the previous connection intentionally retains
    // MineShare ownership for retry. Do that retry before any task for this
    // trusted session can receive or inject a new edge.
    if peer_routes::active_id().is_none()
        && let Err(e) = retry_stale_owned_input(inject.as_ref())
    {
        warn!(error = %e, "failed to retry stale input cleanup on reconnect");
    }

    // Split the TCP stream so we can run a writer task (forwarding
    // RemoteEvent → ControlMsg) and a reader task (receiving the peer's
    // ControlMsg → set_peer_in_remote) in parallel after PortAnnounce.
    let (mut tcp_read, mut tcp_write) = stream.into_split();

    // Writer task: drain RemoteEvent / clipboard-text / layout-side
    // changes, encode each as a `ControlMsg`, and send over the
    // encrypted TCP channel. We `select!` between the channels so
    // none starves the others.
    let (rev_tx, mut rev_rx) =
        tokio::sync::mpsc::unbounded_channel::<mineshare_input::RemoteEvent>();
    let (clip_tx, mut clip_rx) = tokio::sync::mpsc::channel::<crate::clipboard::ClipboardEvent>(
        crate::clipboard::queue_capacity(),
    );
    let (side_tx, mut side_rx) = tokio::sync::mpsc::unbounded_channel::<crate::layout::PeerSide>();

    // Stage 8.5 RTT plumbing: a generic ControlMsg pipe used by
    // both the periodic Ping sender and the reader's Pong echo.
    // Anything pushed here jumps the queue ahead of whatever the
    // writer is currently selecting on; capacity is unbounded but
    // traffic is at most ~4 msgs/s.
    let (rtt_tx, mut rtt_rx) = tokio::sync::mpsc::unbounded_channel::<ControlMsg>();
    let (file_tx, mut file_rx) =
        tokio::sync::mpsc::channel::<ControlMsg>(crate::files::file_queue_capacity());
    let aead_writer = aead.clone_handle();
    let writer_peer_id = peer_id.clone();
    let initial_phone_side = peer_announce
        .capabilities
        .os
        .eq_ignore_ascii_case("android")
        .then(|| crate::layout::side_for_peer(&peer_id).opposite());
    let mut writer_handle = tokio::spawn(async move {
        if let Some(side) = initial_phone_side
            && write_encrypted(&mut tcp_write, &aead_writer, &ControlMsg::SetPeerSide(side))
                .await
                .is_err()
        {
            return;
        }
        loop {
            let msg = tokio::select! {
                biased;
                ev = rev_rx.recv() => match ev {
                    Some(mineshare_input::RemoteEvent::Entered { epoch }) => ControlMsg::TakeControl { epoch },
                    Some(mineshare_input::RemoteEvent::Exited) => ControlMsg::ReleaseControl,
                    Some(mineshare_input::RemoteEvent::RequestPeerExit) => {
                        peer_routes::cancel_source_relay(&writer_peer_id);
                        ControlMsg::ForceRelease
                    },
                    Some(mineshare_input::RemoteEvent::GameDriveStart { epoch }) => {
                        ControlMsg::GameDrive { active: true, epoch }
                    }
                    Some(mineshare_input::RemoteEvent::GameDriveStop) => {
                        ControlMsg::GameDrive { active: false, epoch: 0 }
                    }
                    Some(mineshare_input::RemoteEvent::InputLockRequest(request)) => ControlMsg::InputLockRequest(request),
                    Some(mineshare_input::RemoteEvent::InputLockReply(reply)) => ControlMsg::InputLockReply(reply),
                    None => break,
                },
                rtt = rtt_rx.recv() => match rtt {
                    Some(m) => m,
                    None => break,
                },
                side = side_rx.recv() => match side {
                    Some(s) => ControlMsg::SetPeerSide(s),
                    None => break,
                },
                clip = clip_rx.recv() => match clip {
                    Some(crate::clipboard::ClipboardEvent::Text(text)) => {
                        ControlMsg::ClipboardText(text)
                    }
                    Some(crate::clipboard::ClipboardEvent::FileOffer(id)) => ControlMsg::ClipboardFileOffer(id),
                    Some(crate::clipboard::ClipboardEvent::ImageStart {
                        id,
                        width,
                        height,
                        total_bytes,
                    }) => ControlMsg::ClipboardImageStart {
                        id,
                        width,
                        height,
                        total_bytes,
                    },
                    Some(crate::clipboard::ClipboardEvent::ImageChunk {
                        id,
                        offset,
                        data,
                    }) => ControlMsg::ClipboardImageChunk { id, offset, data },
                    Some(crate::clipboard::ClipboardEvent::ImageEnd { id }) => {
                        ControlMsg::ClipboardImageEnd { id }
                    }
                    None => break,
                },
                file = file_rx.recv() => match file {
                    Some(m) => m,
                    None => break,
                },
            };
            if matches!(
                msg,
                ControlMsg::ClipboardText(_)
                    | ControlMsg::ClipboardImageStart { .. }
                    | ControlMsg::ClipboardImageChunk { .. }
                    | ControlMsg::ClipboardImageEnd { .. }
                    | ControlMsg::ClipboardFileOffer(_)
            ) && !peer_routes::is_active(&writer_peer_id)
            {
                continue;
            }
            if let Err(e) = write_encrypted(&mut tcp_write, &aead_writer, &msg).await {
                warn!(error = %e, "control writer failed — peer probably disconnected");
                break;
            }
            // Do not log clipboard text, file data, or pairing payloads.
            debug!(kind = ?std::mem::discriminant(&msg), "sent ControlMsg");
        }
    });

    // Wipe Smart-keyboard sticky state so a fresh session starts
    // routing from "neutral" rather than inheriting whichever
    // side the previous peer was being used on.
    mineshare_input::reset_smart_decision();

    // Stage 12 file transfer: expose the per-session ControlMsg
    // sender to the Tauri `send_file` command via a global slot.
    // Cleared in the session-end teardown below so a stale peer
    // sender can't outlive the connection.
    let reader_file_tx = file_tx.clone();
    let route_id = peer_id.clone();
    let (relay_tx, mut relay_rx) = mpsc::channel(256);
    let (send_audio, receive_audio) = peer_routes::initial_audio_route(&peer_id);
    let saved_route = crate::settings::load()
        .peer_audio_routes
        .get(&peer_id)
        .cloned()
        .unwrap_or_default();
    peer_routes::register(peer_routes::PeerRoute {
        status: PeerSessionStatus {
            device_id: peer_id.clone(),
            display_name: remote.display_name.clone(),
            os: peer_announce.capabilities.os.clone(),
            input_active: false,
            send_audio,
            receive_audio,
            receive_gain: saved_route.receive_gain,
            receive_muted: saved_route.receive_muted,
            display_width: peer_announce.screen_w,
            display_height: peer_announce.screen_h,
            peer_side: crate::layout::side_for_peer(&peer_id),
        },
        rev_tx,
        control_tx: rtt_tx.clone(),
        side_tx,
        clip_tx,
        file_tx,
        inject: inject.clone(),
        staged_paste,
        png_clipboard,
        capabilities: peer_announce.capabilities.clone(),
        touchpad_capabilities: peer_touchpad_capabilities,
        address: peer_addr.to_string(),
        version: peer_announce.daemon_version.clone(),
        remote_receives_audio: true,
        relay_tx,
    });

    // Periodic Ping sender — fires every 500 ms. Owns its own
    // sender clone so dropping the rtt channel kills the task at
    // session teardown. The peer's matching reader echoes each
    // Ping back as a Pong, and our reader records the RTT into
    // the `latency` ring.
    crate::latency::reset();
    let ping_tx = rtt_tx.clone();
    let ping_handle = tokio::spawn(async move {
        let mut tick = tokio::time::interval(std::time::Duration::from_millis(500));
        // The first tick fires immediately, which is fine — we want
        // an early sample so the GUI shows non-zero stats fast.
        loop {
            tick.tick().await;
            let ts_us = crate::latency::now_us();
            if ping_tx
                .send(ControlMsg::Ping {
                    ts_us,
                    lock_visual: Some(crate::status::LockVisual {
                        locked: mineshare_input::is_input_locked(),
                        effect: mineshare_input::current_lock_effect(),
                    }),
                })
                .is_err()
            {
                // Writer task is gone → session ended; bail out.
                break;
            }
        }
    });

    // Periodic ActivityBeacon sender — drives the Smart keyboard
    // target on the peer side. Cheap (one boolean over the
    // encrypted control channel every 500 ms). Sent both when
    // active and when we transition to idle so the peer doesn't
    // hold stale "peer is active" state forever.
    let beacon_tx = rtt_tx.clone();
    let beacon_handle = tokio::spawn(async move {
        let mut tick = tokio::time::interval(std::time::Duration::from_millis(500));
        let mut last_sent_category: Option<u8> = None;
        loop {
            tick.tick().await;
            let age = mineshare_input::local_input_age_ms();
            // The peer races our activity age against its own, so a
            // stale PEER_ACTIVITY_AT skews the decision. While we're
            // freshly active (< 3 s) send EVERY tick so the peer's
            // view stays current. Otherwise only send when the
            // freshness category flips, plus a ~2 s heartbeat — no
            // point spamming the control channel while idle.
            let actively_engaged = age.is_some_and(|a| a < 3_000);
            let category = match age {
                Some(a) if a < 1_000 => 0u8,
                Some(a) if a < 5_000 => 1,
                Some(_) => 2,
                None => 3,
            };
            let category_changed = last_sent_category != Some(category);
            let refresh = {
                static COUNTER: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
                COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed) % 4 == 3
            };
            if actively_engaged || category_changed || refresh {
                if beacon_tx
                    .send(ControlMsg::ActivityBeacon {
                        last_input_ago_ms: age,
                    })
                    .is_err()
                {
                    break;
                }
                last_sent_category = Some(category);
            }
        }
    });

    // Reader task: peer's ControlMsg → coordination state updates.
    // Returns when the TCP control channel closes — the main loop
    // watches this handle in `select!` so it can shut the whole peer
    // session down (forward loop, UDP recv, stats) and let the caller's
    // reconnect loop run.
    let aead_reader = aead.clone_handle();
    let inject_for_reader = inject.clone();
    let pong_tx = rtt_tx.clone();
    let reader_peer_id = peer_id.clone();
    let mut reader_handle = tokio::spawn(async move {
        loop {
            let received = tokio::time::timeout(
                CONTROL_IDLE_TIMEOUT,
                read_encrypted::<_, ControlMsg>(&mut tcp_read, &aead_reader),
            )
            .await
            .unwrap_or_else(|_| Err(anyhow::anyhow!("control heartbeat timed out")));
            let active = peer_routes::is_active(&reader_peer_id);
            if matches!(received, Ok(ControlMsg::ForceRelease))
                && peer_routes::return_relay(&reader_peer_id)
            {
                continue;
            }
            if let Ok(ref msg) = received
                && !active
                && !matches!(
                    msg,
                    ControlMsg::TakeControl { .. }
                        | ControlMsg::Ping { .. }
                        | ControlMsg::Pong { .. }
                        | ControlMsg::SetPeerSide(_)
                        | ControlMsg::DisplayGeometry { .. }
                        | ControlMsg::AudioRoute { .. }
                        | ControlMsg::FileCancel { .. }
                )
            {
                continue;
            }
            match received {
                Ok(ControlMsg::TakeControl { epoch }) => {
                    if !peer_routes::is_active(&reader_peer_id) {
                        // Another peer already drives this PC: keep it. If this PC is
                        // merely controlling a different peer (laptop touchpad → phone),
                        // the physical mouse of the newly entering peer wins, and
                        // select_input_peer() hands the local cursor back first.
                        if mineshare_input::peer_in_remote() {
                            let _ = pong_tx.send(ControlMsg::ForceRelease);
                            continue;
                        }
                        if select_input_peer(Some(&reader_peer_id)).is_err() {
                            continue;
                        }
                    }
                    let action = control_collision_action(
                        mineshare_input::local_in_remote(),
                        local_wins_control_collision,
                    );
                    match action {
                        ControlCollisionAction::AcceptPeer => {
                            info!("peer took Remote control");
                            mineshare_input::set_peer_in_remote(true);
                            mineshare_input::note_peer_control(epoch);
                            // Warp our cursor to the boundary edge so the peer's
                            // virt_x model lines up with the real cursor position
                            // — otherwise their exit threshold fires after a tiny
                            // rightward motion even though the cursor is mid-screen.
                            mineshare_input::on_peer_take_control(&*inject_for_reader);
                        }
                        ControlCollisionAction::KeepLocal => {
                            warn!("simultaneous cursor handover — keeping local ownership");
                            mineshare_input::set_peer_in_remote(false);
                            // The peer deterministically reaches YieldToPeer for
                            // the same collision. ForceRelease is a safety net
                            // if its TakeControl raced with other control traffic.
                            let _ = pong_tx.send(ControlMsg::ForceRelease);
                        }
                        ControlCollisionAction::YieldToPeer => {
                            warn!("simultaneous cursor handover — yielding to peer");
                            mineshare_input::force_local_exit_remote();
                            mineshare_input::set_peer_in_remote(true);
                            mineshare_input::note_peer_control(epoch);
                            mineshare_input::on_peer_take_control(&*inject_for_reader);
                        }
                    }
                }
                Ok(ControlMsg::ReleaseControl) => {
                    peer_routes::cancel_source_relay(&reader_peer_id);
                    info!("peer released Remote control");
                    mineshare_input::set_peer_in_remote(false);
                    if let Err(e) = inject_for_reader.release_all_held() {
                        warn!(error = %e, "failed to release peer input on control handback");
                    }
                }
                Ok(ControlMsg::ForceRelease) => {
                    peer_routes::cancel_source_relay(&reader_peer_id);
                    info!("peer asked us to release Remote");
                    mineshare_input::force_local_exit_remote();
                    if let Err(e) = inject_for_reader.release_all_held() {
                        warn!(error = %e, "failed to release peer input on forced handback");
                    }
                }
                Ok(ControlMsg::GameDrive { active, epoch }) => {
                    if active {
                        mineshare_input::set_game_drive(mineshare_input::GameDrive::Receiving);
                        mineshare_input::note_peer_control(epoch);
                        info!("game-drive: peer started driving — receiving");
                    } else {
                        mineshare_input::set_game_drive(mineshare_input::GameDrive::Off);
                        mineshare_input::end_peer_control();
                        // Drop any keys/buttons the peer left held so WASD
                        // doesn't stick when the game session ends.
                        if let Err(e) = inject_for_reader.release_all_held() {
                            warn!(error = %e, "release_all_held failed on game-drive stop");
                        }
                        info!("game-drive: peer stopped driving");
                    }
                }
                Ok(ControlMsg::InputLockRequest(request)) => {
                    let reply = mineshare_input::receive_lock_request(request);
                    let _ = pong_tx.send(ControlMsg::InputLockReply(reply));
                }
                Ok(ControlMsg::InputLockReply(reply)) => mineshare_input::receive_lock_reply(reply),
                Ok(ControlMsg::ClipboardText(text)) => {
                    if let Err(e) = crate::clipboard::apply_from_peer(
                        crate::clipboard::ClipboardEvent::Text(text),
                    ) {
                        warn!(error = %e, "failed to apply peer clipboard");
                    }
                }
                Ok(ControlMsg::ClipboardFileOffer(offer)) => {
                    crate::clipboard::offer_from_peer(offer);
                }
                Ok(ControlMsg::ClipboardFilePaste(offer)) => {
                    crate::clipboard::request_from_peer(offer);
                }
                Ok(ControlMsg::ClipboardFiles { offer, ids }) => {
                    crate::clipboard::finish_file_paste(offer, &ids);
                }
                Ok(ControlMsg::ClipboardImageStart {
                    id,
                    width,
                    height,
                    total_bytes,
                }) => {
                    if let Err(e) = crate::clipboard::apply_from_peer(
                        crate::clipboard::ClipboardEvent::ImageStart {
                            id,
                            width,
                            height,
                            total_bytes,
                        },
                    ) {
                        warn!(error = %e, "failed to begin peer clipboard image");
                    }
                }
                Ok(ControlMsg::ClipboardImageChunk { id, offset, data }) => {
                    if data.len() > crate::clipboard::IMAGE_CHUNK_BYTES {
                        warn!(
                            bytes = data.len(),
                            "rejected oversized clipboard image chunk"
                        );
                        continue;
                    }
                    if let Err(e) = crate::clipboard::apply_from_peer(
                        crate::clipboard::ClipboardEvent::ImageChunk { id, offset, data },
                    ) {
                        warn!(error = %e, "failed to apply peer clipboard image chunk");
                    }
                }
                Ok(ControlMsg::ClipboardImageEnd { id }) => {
                    if let Err(e) = crate::clipboard::apply_from_peer(
                        crate::clipboard::ClipboardEvent::ImageEnd { id },
                    ) {
                        warn!(error = %e, "failed to finish peer clipboard image");
                    }
                }
                Ok(ControlMsg::SetPeerSide(side)) => {
                    info!(?side, "peer pushed a layout side — applying locally");
                    if let Err(e) = crate::layout::apply_for_peer(&reader_peer_id, side) {
                        warn!(error = %e, "failed to apply peer layout");
                    }
                }
                Ok(ControlMsg::PinAttempt { .. })
                | Ok(ControlMsg::PinAck { .. })
                | Ok(ControlMsg::PairingDecision { .. }) => {
                    // Pairing messages should only arrive during
                    // the dedicated pairing handshake before the
                    // session reader is up. A peer sending these
                    // mid-session is either a protocol bug on
                    // their side or someone trying to re-pair —
                    // log + ignore.
                    warn!("received pairing message mid-session — ignored");
                }
                Ok(ControlMsg::Ping { ts_us, lock_visual }) => {
                    if active {
                        crate::status::set_peer_lock_visual(lock_visual);
                    }
                    // Echo it straight back; the peer's writer will
                    // measure round-trip from its own clock. Failure
                    // to send means the writer task is gone — fine,
                    // session is winding down anyway.
                    let _ = pong_tx.send(ControlMsg::Pong { ts_us });
                }
                Ok(ControlMsg::Pong { ts_us }) => {
                    let rtt = crate::latency::elapsed_ms(ts_us, crate::latency::now_us());
                    if active {
                        crate::latency::record_rtt_ms(rtt);
                    }
                }
                Ok(ControlMsg::FileOffer {
                    id,
                    name,
                    size_bytes,
                }) => {
                    if let Err(e) = crate::files::begin_incoming(id, &name, size_bytes).await {
                        warn!(id, error = %e, "failed to start incoming file");
                        let _ = pong_tx.send(ControlMsg::FileCancel { id });
                    } else if !crate::files::bind_active_session(id, &reader_file_tx) {
                        let _ = pong_tx.send(ControlMsg::FileCancel { id });
                    }
                }
                Ok(ControlMsg::ClipboardFileTransfer {
                    offer,
                    id,
                    name,
                    size_bytes,
                }) => {
                    if !staged_paste {
                        let _ = pong_tx.send(ControlMsg::FileCancel { id });
                    } else if let Err(error) =
                        crate::clipboard::begin_clipboard_receive(offer, id, &name, size_bytes)
                            .await
                    {
                        debug!(id, %error, "clipboard file rejected");
                        let _ = pong_tx.send(ControlMsg::FileCancel { id });
                    } else if !crate::files::bind_active_session(id, &reader_file_tx) {
                        let _ = pong_tx.send(ControlMsg::FileCancel { id });
                    }
                }
                Ok(ControlMsg::FileChunk { id, offset, data }) => {
                    if !crate::files::belongs_to_session(id, &reader_file_tx) {
                        continue;
                    }
                    if let Err(e) = crate::files::write_chunk(id, offset, &data).await {
                        warn!(id, offset, error = %e, "file chunk write failed");
                        crate::files::fail_incoming(id, format!("{e:#}"));
                        let _ = pong_tx.send(ControlMsg::FileCancel { id });
                    }
                }
                Ok(ControlMsg::FileEnd { id, sha256 }) => {
                    if !crate::files::belongs_to_session(id, &reader_file_tx) {
                        continue;
                    }
                    if let Err(e) = crate::files::finalize_incoming(id, sha256).await {
                        warn!(id, error = %e, "file finalize failed");
                        crate::files::fail_incoming(id, format!("{e:#}"));
                        let _ = pong_tx.send(ControlMsg::FileCancel { id });
                    }
                }
                Ok(ControlMsg::FileCancel { id }) => {
                    info!(id, "peer cancelled file transfer");
                    if crate::files::belongs_to_session(id, &reader_file_tx) {
                        crate::files::mark_cancelled(id);
                    }
                }
                Ok(ControlMsg::ActivityBeacon { last_input_ago_ms }) => {
                    // Back-date the peer's most-recent-activity stamp
                    // by the reported age so the recency race stays
                    // accurate across network jitter. `None` means
                    // the peer has been idle all session — leave the
                    // stamp untouched so it naturally ages out.
                    if let Some(age) = last_input_ago_ms {
                        mineshare_input::note_peer_activity(age);
                    }
                }
                Ok(ControlMsg::DisplayGeometry { width, height }) => {
                    peer_routes::geometry(&reader_peer_id, width, height)
                }
                Ok(ControlMsg::AudioRoute { receive_system }) => {
                    peer_routes::remote_receives(&reader_peer_id, receive_system)
                }
                Ok(ControlMsg::TextInput(_)) => {}
                Err(e) => {
                    debug!(error = %e, "control reader ended");
                    break;
                }
            }
        }
    });

    let udp = Arc::new(udp);

    // --- recv → inject / playback ---------------------------------------
    let aead_recv = aead.clone_handle();
    let udp_recv = udp.clone();
    let inject_tx = inject_dispatcher.sender();
    let playback_recv = playback.clone();
    let mic_playback_recv = mic_playback.clone();
    let stats_recv = stats.clone();
    let inject_for_gesture_timeout = inject.clone();
    let recv_peer_id = peer_id.clone();
    let mut recv_handle = tokio::spawn(async move {
        // Buffer must fit the largest WireFrame: input events are
        // tiny but Opus frames + AEAD tag + bincode framing top out
        // around 1.5 KB. 4 KB leaves comfortable headroom.
        let mut buf = vec![0u8; 4096];
        let mut injected_state = ForwardedInputState::default();
        let mut input_ordering = InputReceiveOrdering::default();
        let mut snapshot_press_deduper = SnapshotPressDeduper::default();
        let mut playback_route = PlaybackRoute::new(playback_recv);
        let mut mic_playback_route = PlaybackRoute {
            backend: mic_playback_recv,
            session: None,
        };
        playback_route.sync(
            peer_routes::receives_audio(&recv_peer_id)
                && crate::audio_status::PLAY_SYSOUT.load(Ordering::Acquire),
        );
        mic_playback_route.sync(
            peer_routes::is_active(&recv_peer_id)
                && crate::audio_status::PLAY_MIC.load(Ordering::Acquire),
        );
        let mut route_tick = tokio::time::interval(Duration::from_millis(20));
        route_tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            if inject_tx.queue.stopped.load(Ordering::Acquire) {
                break;
            }
            let received = tokio::select! {
                _ = route_tick.tick() => {
                    if inject_tx.queue.stopped.load(Ordering::Acquire) {break;}
                    if let Err(error) = inject_for_gesture_timeout.expire_touchpad_gesture() {
                        warn!(%error, "failed to release timed-out touchpad gesture");
                        break;
                    }
                    playback_route.sync(peer_routes::receives_audio(&recv_peer_id) && crate::audio_status::PLAY_SYSOUT.load(Ordering::Acquire));
                    mic_playback_route.sync(peer_routes::is_active(&recv_peer_id) && crate::audio_status::PLAY_MIC.load(Ordering::Acquire));
                    continue;
                }
                received = udp_recv.recv_from(&mut buf) => received,
            };
            match received {
                Ok((n, src)) if src == peer_udp => {
                    stats_recv.recv_pkts.fetch_add(1, Ordering::Relaxed);
                    stats_recv.recv_bytes.fetch_add(n as u64, Ordering::Relaxed);
                    match aead_recv.open_for(TransportDomain::Datagram, &buf[..n]) {
                        Ok(pt) => {
                            match bincode::serde::decode_from_slice::<WireFrame, _>(&pt, standard())
                            {
                                Ok((WireFrame::Input { seq, event: ev }, _)) => {
                                    if !peer_routes::is_active(&recv_peer_id) {
                                        continue;
                                    }
                                    if let Some(last) = input_ordering.last_event_seq {
                                        if seq > last.saturating_add(1) {
                                            debug!(
                                                missing = seq - last - 1,
                                                last, seq, "input UDP sequence gap"
                                            );
                                        } else if seq <= last {
                                            debug!(last, seq, "input UDP packet reordered");
                                        }
                                    }
                                    if !input_ordering.accept_event(seq, ev) {
                                        continue;
                                    }
                                    // Genuine local hardware motion revokes
                                    // peer ownership immediately. Drop stale
                                    // UDP motion already in flight instead of
                                    // letting it fight the local touchpad while
                                    // RequestPeerExit crosses the control link.
                                    if (matches!(ev, InputEvent::MouseMove { .. })
                                        || matches!(
                                            ev,
                                            InputEvent::Touchpad(event) if !event.is_terminal()
                                        ))
                                        && !mineshare_input::peer_in_remote()
                                        && !mineshare_input::is_game_receiving()
                                    {
                                        continue;
                                    }
                                    if snapshot_press_deduper.suppress_live_event(ev) {
                                        // The snapshot already injected this exact press while
                                        // the sender was between capture and UDP sequencing.
                                        // Keep our local state current without typing twice.
                                        debug!(
                                            ?ev,
                                            seq,
                                            "suppressed live input edge already applied by snapshot"
                                        );
                                        injected_state.apply_event(ev);
                                        continue;
                                    }
                                    let n = stats_recv.injected.load(Ordering::Relaxed);
                                    if n % 200 == 0 {
                                        debug!(?ev, n, "sample inject event");
                                    }
                                    if let Err(e) = inject_tx.send(ev) {
                                        warn!(error = %e, "inject queue closed");
                                        stats_recv.inject_errs.fetch_add(1, Ordering::Relaxed);
                                        break;
                                    } else {
                                        injected_state.apply_event(ev);
                                    }
                                }
                                Ok((
                                    WireFrame::InputState {
                                        seq,
                                        after_input_seq,
                                        state,
                                    },
                                    _,
                                )) => {
                                    if !peer_routes::is_active(&recv_peer_id)
                                        || !input_ordering.accept_snapshot(seq, after_input_seq)
                                    {
                                        continue;
                                    }
                                    let corrections = injected_state.reconciliation_events(&state);
                                    if !corrections.is_empty() {
                                        debug!(
                                            count = corrections.len(),
                                            seq, "reconciling peer held-input snapshot"
                                        );
                                    }
                                    for correction in corrections {
                                        if let Err(e) = inject_tx.send(correction) {
                                            warn!(error = %e, "held-input reconciliation queue closed");
                                            stats_recv.inject_errs.fetch_add(1, Ordering::Relaxed);
                                            break;
                                        } else {
                                            snapshot_press_deduper
                                                .observe_snapshot_correction(correction);
                                            injected_state.apply_event(correction);
                                        }
                                    }
                                }
                                Ok((WireFrame::Audio(frame), _)) => {
                                    let echo_stream = frame.stream;
                                    let echo_opus_bytes = frame.opus.len();
                                    let n = stats_recv.audio_recv.load(Ordering::Relaxed);
                                    if n % 250 == 0 {
                                        debug!(
                                            seq = frame.seq,
                                            stream = ?frame.stream,
                                            opus_bytes = frame.opus.len(),
                                            n,
                                            "sample audio frame"
                                        );
                                    }
                                    // GUI-driven inbound toggle — flipped
                                    // from the Audio tab. Off → drop the
                                    // frame before enqueuing.
                                    let play = match frame.stream {
                                        mineshare_audio::StreamKind::SysOut => {
                                            peer_routes::receives_audio(&recv_peer_id)
                                                && crate::audio_status::PLAY_SYSOUT
                                                    .load(Ordering::Relaxed)
                                        }
                                        mineshare_audio::StreamKind::Mic => {
                                            peer_routes::is_active(&recv_peer_id)
                                                && crate::audio_status::PLAY_MIC
                                                    .load(Ordering::Relaxed)
                                        }
                                    };
                                    match frame.stream {
                                        mineshare_audio::StreamKind::SysOut => {
                                            playback_route.sync(play)
                                        }
                                        mineshare_audio::StreamKind::Mic => {
                                            mic_playback_route.sync(play)
                                        }
                                    }
                                    if !play {
                                        stats_recv.audio_recv.fetch_add(1, Ordering::Relaxed);
                                        continue;
                                    }

                                    // Route by stream kind: SysOut → the
                                    // default output device (peer's
                                    // speakers); Mic → the virtual-mic
                                    // sink (PipeWire null-sink on Linux,
                                    // VB-CABLE on Windows) so apps see
                                    // it as an input device without
                                    // mixing into the speaker output.
                                    let enqueue_result = match frame.stream {
                                        mineshare_audio::StreamKind::SysOut => {
                                            let gain = peer_routes::receive_gain_for(&recv_peer_id);
                                            playback_route.enqueue_with_gain(frame, gain)
                                        }
                                        mineshare_audio::StreamKind::Mic => {
                                            mic_playback_route.enqueue(frame)
                                        }
                                    };
                                    match enqueue_result {
                                        Err(e) => warn!(error = %e, "audio enqueue failed"),
                                        Ok(true) => {
                                            if should_arm_sysout_echo_guard(
                                                echo_stream,
                                                echo_opus_bytes,
                                                play,
                                                true,
                                            ) {
                                                LAST_PEER_SYSOUT_AT_MS
                                                    .store(now_ms(), Ordering::Relaxed);
                                            }
                                            stats_recv.audio_recv.fetch_add(1, Ordering::Relaxed);
                                        }
                                        Ok(false) => {}
                                    }
                                }
                                Err(e) => warn!(error = %e, "wireframe decode failed"),
                            }
                        }
                        Err(e) => {
                            warn!(error = %e, "decrypt failed");
                            stats_recv.decrypt_errs.fetch_add(1, Ordering::Relaxed);
                        }
                    }
                }
                Ok((_, src)) => debug!(%src, "UDP from unexpected source — ignoring"),
                Err(e) => {
                    warn!(error = %e, "UDP recv error");
                    break;
                }
            }
        }
    });

    // --- 1-Hz stats logger ----------------------------------------------
    let stats_tick = stats.clone();
    let peer_label = peer_addr.to_string();
    let stats_peer_id = peer_id.clone();
    let stats_handle = tokio::spawn(async move {
        let mut interval = tokio::time::interval(std::time::Duration::from_secs(1));
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        let mut prev = StatsSnapshot::default();
        loop {
            let scheduled = interval.tick().await;
            let tick_late_ms = tokio::time::Instant::now()
                .saturating_duration_since(scheduled)
                .as_millis();
            let curr = stats_tick.snapshot();
            if peer_routes::is_active(&stats_peer_id) {
                crate::status::publish_counters(
                    curr.sent_pkts,
                    curr.recv_pkts,
                    curr.injected,
                    curr.audio_recv,
                    curr.inject_errs,
                    curr.decrypt_errs,
                );
            }
            let delta = curr.delta(&prev);
            if delta.sent_pkts != 0 || delta.recv_pkts != 0 {
                info!(
                    peer = %peer_label,
                    tick_late_ms,
                    sent_pkts = delta.sent_pkts,
                    sent_bytes = delta.sent_bytes,
                    recv_pkts = delta.recv_pkts,
                    recv_bytes = delta.recv_bytes,
                    injected = delta.injected,
                    inject_errs = delta.inject_errs,
                    decrypt_errs = delta.decrypt_errs,
                    audio_recv = delta.audio_recv,
                    "1-Hz stats"
                );
            }
            prev = curr;
        }
    });

    // --- capture broadcast → send ---------------------------------------
    // We pin the reader handle so `select!` can poll it without consuming
    // it; when the TCP control channel closes the reader returns and we
    // break out, tearing down every other task in the session so the
    // caller's reconnect loop can redial.
    //
    // Keep input-edge/snapshot ordering, while a bounded work/time budget
    // guarantees audio a service opportunity even under continuous input.
    let mut input_sub = input_bcast.subscribe();
    let mut sub = bcast.subscribe();
    // Only allow capture to consume hardware after both data/control paths
    // exist; otherwise the first input after connection can have no subscriber.

    let mut send_budget = SendBudget::new(std::time::Instant::now());
    let mut queue_report = std::time::Instant::now();
    let mut translated_keys = HashSet::<u16>::new();
    let mut relay_sent_state = ForwardedInputState::default();
    let mut relay_sent_epoch = 0;
    let mut next_input_seq = 0u64;
    let mut next_state_seq = 0u64;
    let mut input_state_tick = tokio::time::interval(std::time::Duration::from_millis(50));
    input_state_tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut last_state_sent = ForwardedInputState::default();
    let mut state_repeats_remaining = 0u8;
    let mut state_heartbeat_ticks = 0u8;
    let exit_reason = loop {
        // Each arm goes through this same encode → encrypt → send →
        // stats path; macro keeps the two arms terse without the
        // lifetime gymnastics of a closure that borrows `aead`/`udp`.
        macro_rules! send_wire {
            ($wire:expr, $err_label:expr) => {{
                let pt = match bincode::serde::encode_to_vec(&$wire, standard()) {
                    Ok(b) => b,
                    Err(e) => { warn!(error = %e, "encode failed"); continue; }
                };
                let ct = match aead.seal_for(TransportDomain::Datagram, &pt) {
                    Ok(b) => b,
                    Err(e) => { warn!(error = %e, "encrypt failed"); continue; }
                };
                let len = ct.len();
                if let Err(e) = udp.send_to(&ct, peer_udp).await {
                    warn!(error = %e, label = $err_label, "UDP send failed — ending session");
                    break "UDP send error";
                }
                stats.sent_pkts.fetch_add(1, Ordering::Relaxed);
                stats.sent_bytes.fetch_add(len as u64, Ordering::Relaxed);
            }};
        }
        macro_rules! send_input {
            ($event:expr) => {
                send_input!($event, false)
            };
            ($event:expr, $relay:expr) => {{
                let event = $event;
                if !$relay && !peer_routes::is_active(&peer_id) {
                    continue;
                }
                if peer_announce.capabilities.text_input {
                    if let InputEvent::Key { code, down } = event {
                        if down {
                            let text = if $relay {
                                mineshare_input::remote_text_for_received_key(
                                    event,
                                    &relay_sent_state,
                                )
                            } else {
                                mineshare_input::remote_text_for_key(event)
                            };
                            if let Some(text) = text {
                                translated_keys.insert(code.0);
                                if !text.is_empty() {
                                    let _ = rtt_tx.send(ControlMsg::TextInput(text));
                                }
                                continue;
                            }
                        } else if translated_keys.remove(&code.0) {
                            continue;
                        }
                    }
                }
                let seq = next_input_seq;
                next_input_seq = next_input_seq.wrapping_add(1);
                let send_started = std::time::Instant::now();
                send_wire!(WireFrame::Input { seq, event }, "input");
                crate::input_timing::SEND_CALL.record(send_started.elapsed());
                send_budget.input_sent();
            }};
        }
        if queue_report.elapsed() >= Duration::from_secs(5) {
            info!(input_queue=?input_sub.diagnostics(), audio_queue=?sub.diagnostics(), capture_expired=bcast.capture_expired(), capture_full=?mineshare_audio::capture_queue_drops(), "realtime queue health (depth/coalesce/age and depth/expiry/replacement/age)");
            let timing = crate::input_timing::InputTimingReport::take();
            if !timing.is_empty() {
                info!(
                    send_queue_age = %timing.send_queue_age,
                    send_call = %timing.send_call,
                    inject_queue_age = %timing.inject_queue_age,
                    inject_call = %timing.inject_call,
                    pacer_overshoot = %timing.pacer_overshoot,
                    high_res_timer = mineshare_input::high_res_timer_active(),
                    "input stage timing (single-clock, last 5 s)"
                );
            }
            queue_report = std::time::Instant::now();
        }
        if send_budget.audio_due(std::time::Instant::now()) {
            send_budget.audio_serviced(std::time::Instant::now());
            if let Ok(frame) = sub.try_recv() {
                if peer_routes::sends_audio(&peer_id, frame.frame.stream) {
                    send_wire!(WireFrame::Audio(frame.frame.clone()), "audio-budget");
                }
                continue;
            }
        }
        tokio::select! {
            biased;
            _ = claim.cancelled() => break "connection cancelled or replaced",
            _ = &mut reader_handle => {
                break "TCP control reader ended";
            }
            _ = &mut writer_handle => break "TCP control writer ended",
            _ = &mut recv_handle => break "UDP receiver ended",
            Some((epoch, event)) = relay_rx.recv() => {
                if peer_routes::relay_matches(&peer_id, epoch) {
                    if relay_sent_epoch != epoch {
                        relay_sent_state = ForwardedInputState::default();
                        translated_keys.clear();
                        relay_sent_epoch = epoch;
                    }
                    relay_sent_state.apply_event(event);
                    send_input!(event, true);
                }
            },
            // HIGH-PRIORITY: input events skip the audio queue.
            recv = input_sub.recv() => match recv {
                // Coalesce a backlog of MouseMove deltas into a single
                // summed packet. The channel hands us the OLDEST event;
                // we then drain every further *immediately-queued*
                // MouseMove and add it in. This matters because
                // MouseMove is a RELATIVE delta with no absolute
                // reference: when `udp.send_to` backpressures (slow /
                // Wi-Fi link) the broadcast buffer fills and tokio drops
                // the oldest events — silently throwing away cursor
                // distance and causing drift / "my flick fell short".
                // Summing is strictly more correct than dropping (no
                // lost distance) and cheaper (one UDP/IP header + AEAD
                // tag instead of N). Granularity only coarsens while
                // already backlogged. Button / key / scroll events are
                // NEVER coalesced and keep their order: the first
                // non-move we pull is sent right after the merged move.
                Ok(InputEvent::MouseMove { mut dx, mut dy }) => {
                    let mut trailer: Option<InputEvent> = None;
                    let mut merged_samples = 1usize;
                    while can_merge_wire_motion(merged_samples) {
                        match input_sub.try_recv() {
                            Ok(InputEvent::MouseMove { dx: ndx, dy: ndy }) => {
                                match merge_motion(InputEvent::MouseMove{dx,dy}, InputEvent::MouseMove{dx:ndx,dy:ndy}) {
                                    Some(InputEvent::MouseMove{dx:x,dy:y}) => {dx=x;dy=y;merged_samples+=1;},
                                    _ => {trailer=Some(InputEvent::MouseMove{dx:ndx,dy:ndy});break;}
                                }
                            }
                            Ok(other) => { trailer = Some(other); break; }
                            Err(broadcast::error::TryRecvError::Empty) => break,
                            // Closed / Lagged are surfaced on the next
                            // `recv()` arm above — just stop coalescing.
                            Err(broadcast::error::TryRecvError::Closed) => break,
                            Err(broadcast::error::TryRecvError::Lagged(n)) => {
                                warn!(skipped = n, "input subscriber lagged during coalesce — events dropped");
                                break;
                            }
                        }
                    }
                    send_input!(InputEvent::MouseMove { dx, dy });
                    if let Some(other) = trailer {
                        send_input!(other);
                    }
                }
                // Touchpad contact frames are absolute active-contact
                // snapshots. When UDP backpressure leaves several updates
                // queued for the same stream, only the newest one is useful:
                // while the active contact IDs remain the same. Contact
                // changes, terminal frames and direct actions are barriers.
                Ok(InputEvent::Touchpad(mut latest))
                    if latest.coalescible_stream().is_some() =>
                {
                    let stream_id = latest.coalescible_stream().unwrap();
                    let mut trailer: Option<InputEvent> = None;
                    let mut merged_samples = 1;
                    while can_merge_wire_motion(merged_samples) {
                        match input_sub.try_recv() {
                            Ok(InputEvent::Touchpad(next))
                                if latest.can_coalesce_with(&next) =>
                            {
                                latest = next;
                                merged_samples += 1;
                            }
                            Ok(other) => {
                                trailer = Some(other);
                                break;
                            }
                            Err(broadcast::error::TryRecvError::Empty)
                            | Err(broadcast::error::TryRecvError::Closed) => break,
                            Err(broadcast::error::TryRecvError::Lagged(n)) => {
                                warn!(
                                    skipped = n,
                                    stream_id,
                                    "input subscriber lagged during touchpad coalesce"
                                );
                                break;
                            }
                        }
                    }
                    send_input!(InputEvent::Touchpad(latest));
                    if let Some(other) = trailer {
                        send_input!(other);
                    }
                }
                Ok(ev) => { send_input!(ev); }
                Err(broadcast::error::RecvError::Lagged(n)) => {
                    warn!(skipped = n, "input subscriber lagged — events dropped");
                }
                Err(broadcast::error::RecvError::Closed) => break "input ingress failed closed or ended",
            },
            // State snapshots must yield to already-queued input edges. If a
            // tick wins while a key-down waits in the input channel, the
            // snapshot can describe that key before its event has a sequence.
            _ = input_state_tick.tick(), if input_sub.is_empty() => {
                state_heartbeat_ticks = state_heartbeat_ticks.saturating_add(1);
                let heartbeat_due = state_heartbeat_ticks >= INPUT_STATE_HEARTBEAT_TICKS;
                let mut state = peer_routes::relay_state(&peer_id).unwrap_or_else(|| {
                    if peer_routes::is_active(&peer_id) { mineshare_input::forwarded_input_state() } else { ForwardedInputState::default() }
                });
                if peer_announce.capabilities.text_input {
                    for code in &translated_keys { state.apply_event(InputEvent::Key { code: mineshare_input::KeyCode(*code), down: false }); }
                }
                let changed = state != last_state_sent;
                if changed {
                    state_repeats_remaining = 4;
                }
                if should_send_input_state(
                    changed,
                    state.any_held(),
                    state_repeats_remaining,
                    heartbeat_due,
                ) {
                    let seq = next_state_seq;
                    next_state_seq = next_state_seq.wrapping_add(1);
                    send_wire!(WireFrame::InputState {
                        seq,
                        after_input_seq: next_input_seq,
                        state,
                    }, "input-state");
                    last_state_sent = state;
                    state_heartbeat_ticks = 0;
                    if !changed && state_repeats_remaining > 0 {
                        state_repeats_remaining -= 1;
                    }
                }
            }
            // LOWER-PRIORITY: audio + future bulk traffic.
            recv = sub.recv() => match recv {
                Ok(frame) => { if peer_routes::sends_audio(&peer_id, frame.frame.stream) { send_wire!(WireFrame::Audio(frame.frame.clone()), "audio"); } send_budget.audio_serviced(std::time::Instant::now()); }
                Err(broadcast::error::RecvError::Lagged(n)) => {
                    warn!(skipped = n, "broadcast subscriber lagged — events dropped");
                }
                Err(broadcast::error::RecvError::Closed) => break "broadcast closed",
            },
        }
    };

    info!(reason = exit_reason, %peer_addr, "peer session ending");
    reader_handle.abort();
    writer_handle.abort();
    ping_handle.abort();
    beacon_handle.abort();
    recv_handle.abort();
    stats_handle.abort();
    // abort() only schedules cancellation. Wait for every old worker to drop
    // its session/audio leases before clearing shared state or admitting a peer.
    // A handle already consumed by select! must not be polled a second time.
    for handle in [
        reader_handle,
        writer_handle,
        ping_handle,
        beacon_handle,
        recv_handle,
        stats_handle,
    ] {
        if !handle.is_finished() {
            let _ = handle.await;
        }
    }
    inject_dispatcher.stop();
    let was_active = peer_routes::unregister(&route_id);
    if was_active && peer_routes::active_id().is_none() {
        crate::latency::reset();
        mineshare_input::set_peer_touchpad_capabilities(0);
        crate::layout::clear_propagate_sender();
    }
    Ok(())
}
