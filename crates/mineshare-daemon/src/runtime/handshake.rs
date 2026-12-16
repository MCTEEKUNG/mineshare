use std::net::SocketAddr;
use std::time::Duration;

use anyhow::{Context, Result};
use bincode::config::standard;
use mineshare_net::{EncryptedSession, TransportDomain};
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

use super::*;

pub(super) async fn write_encrypted<W, T>(
    stream: &mut W,
    aead: &EncryptedSession,
    msg: &T,
) -> Result<()>
where
    W: AsyncWriteExt + Unpin,
    T: Serialize,
{
    let pt = bincode::serde::encode_to_vec(msg, standard())?;
    let ct = aead.seal_for(TransportDomain::Control, &pt)?;
    let len = u32::try_from(ct.len()).context("frame too large")?;
    tokio::time::timeout(SETUP_TIMEOUT, async {
        stream.write_all(&len.to_be_bytes()).await?;
        stream.write_all(&ct).await
    })
    .await
    .context("control write timed out")??;
    Ok(())
}

pub(super) async fn read_encrypted<R, T>(stream: &mut R, aead: &EncryptedSession) -> Result<T>
where
    R: AsyncReadExt + Unpin,
    T: for<'de> Deserialize<'de>,
{
    let mut hdr = [0u8; 4];
    stream.read_exact(&mut hdr).await?;
    let len = u32::from_be_bytes(hdr) as usize;
    const MAX_ENCRYPTED_CONTROL_FRAME: usize = 65_543; // Noise max ciphertext + explicit nonce.
    anyhow::ensure!(
        len <= MAX_ENCRYPTED_CONTROL_FRAME,
        "encrypted control frame too large: {len}"
    );
    let mut buf = vec![0u8; len];
    stream.read_exact(&mut buf).await?;
    let pt = aead.open_for(TransportDomain::Control, &buf)?;
    let (val, consumed) =
        bincode::serde::decode_from_slice::<T, _>(&pt, standard().with_limit::<65_535>())?;
    anyhow::ensure!(consumed == pt.len(), "trailing bytes in control frame");
    Ok(val)
}

pub(super) fn hex_short(bytes: &[u8]) -> String {
    bytes
        .iter()
        .take(6)
        .map(|b| format!("{b:02x}"))
        .collect::<String>()
}

/// A request is tied to this authenticated TCP/Noise channel, never a LAN-wide window.
pub(super) async fn request_consent(
    stream: &mut TcpStream,
    aead: &EncryptedSession,
    peer: &ConnectionHello,
    addr: SocketAddr,
    initiator: bool,
) -> Result<bool> {
    use crate::pairing::{self, PairingPhase};
    if initiator {
        pairing::set_phase(PairingPhase::WaitingApproval {
            peer_name: peer.display_name.clone(),
            peer_addr: addr.to_string(),
        });
        match read_encrypted::<_, ControlMsg>(stream, aead).await? {
            ControlMsg::PairingDecision { accepted: true, .. } => Ok(true),
            ControlMsg::PairingDecision { reason, .. } => {
                let reason: String = reason
                    .chars()
                    .filter(|c| !c.is_control())
                    .take(200)
                    .collect();
                anyhow::bail!("pairing request declined: {reason}");
            }
            _ => anyhow::bail!("expected pairing approval"),
        }
    } else {
        pairing::set_phase(PairingPhase::IncomingRequest {
            peer_name: peer.display_name.clone(),
            peer_addr: addr.to_string(),
        });
        let response = async {
            loop {
                if let Some(accepted) = pairing::take_response() {
                    break accepted;
                }
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        };
        let accepted = tokio::select! {
            accepted = response => accepted,
            result = read_encrypted::<_, ControlMsg>(stream, aead) => {
                if result.is_err() { return Ok(false); }
                anyhow::bail!("unexpected message before approval");
            }
        };
        write_encrypted(
            stream,
            aead,
            &ControlMsg::PairingDecision {
                accepted,
                reason: if accepted {
                    String::new()
                } else {
                    "declined on the other computer".into()
                },
            },
        )
        .await?;
        Ok(accepted)
    }
}

/// PIN-based pairing handshake over the just-completed Noise
/// channel. Returns the peer's `(device_id, display_name)` on
/// success so the caller can persist the pairing into the trust
/// list. 60 s timeout — past that we assume the human at the
/// other end isn't around and tear the session down.
pub(super) async fn pair_peer(
    stream: &mut TcpStream,
    aead: &EncryptedSession,
    peer_static: &[u8],
    peer_addr: SocketAddr,
    is_initiator: bool,
    identity: &crate::identity::Identity,
    peer: &ConnectionHello,
) -> Result<(String, String)> {
    use std::time::Duration;
    use tokio::time::timeout;

    let our_id = identity.device_id.0.to_string();
    let our_name = identity.display_name.clone();
    let pair_timeout = Duration::from_secs(60);

    if is_initiator {
        // We dialed — the other side will display the PIN; our
        // user has to type it in. Surface that to the GUI and
        // poll for the typed value.
        crate::pairing::set_phase(crate::pairing::PairingPhase::AwaitingPin {
            peer_name: peer.display_name.clone(),
            peer_addr: peer_addr.to_string(),
        });
        let entered_pin = async {
            loop {
                if let Some(p) = crate::pairing::take_submitted_pin() {
                    break p;
                }
                tokio::time::sleep(Duration::from_millis(200)).await;
            }
        };
        // Notice EOF while the human is typing; otherwise a disconnected peer
        // strands this modal until the full PIN-entry timeout expires.
        let pin = tokio::select! {
            pin = entered_pin => pin,
            result = read_encrypted::<_, ControlMsg>(stream, aead) => {
                result.context("peer disconnected during PIN entry")?;
                anyhow::bail!("unexpected message while waiting for PIN");
            }
        };

        crate::pairing::set_phase(crate::pairing::PairingPhase::Verifying);
        write_encrypted(
            stream,
            aead,
            &ControlMsg::PinAttempt {
                pin,
                device_id: our_id,
                display_name: our_name,
            },
        )
        .await
        .context("send PinAttempt")?;
        let resp: ControlMsg = timeout(pair_timeout, read_encrypted(stream, aead))
            .await
            .context("waiting for PinAck")??;
        match resp {
            ControlMsg::PinAck {
                ok: true,
                device_id,
                display_name,
            } => {
                anyhow::ensure!(
                    device_id == peer.device_id.to_string(),
                    "PIN acknowledgement came from a different device"
                );
                crate::trust::add_trusted(&device_id, &display_name, peer_static)?;
                Ok((device_id, display_name))
            }
            ControlMsg::PinAck { ok: false, .. } => {
                anyhow::bail!("peer rejected the PIN");
            }
            _ => anyhow::bail!("expected PinAck"),
        }
    } else {
        // We accepted — generate the PIN, show it on the local
        // GUI so the user can read it to whoever's typing on the
        // dialer's side, and wait for their PinAttempt.
        let pin = crate::pairing::generate_pin();
        crate::pairing::set_phase(crate::pairing::PairingPhase::DisplayingPin {
            pin: pin.clone(),
            peer_name: peer.display_name.clone(),
            peer_addr: peer_addr.to_string(),
        });

        let attempt: ControlMsg = timeout(pair_timeout, read_encrypted(stream, aead))
            .await
            .context("waiting for PinAttempt")??;
        let (got_pin, peer_id, peer_name) = match attempt {
            ControlMsg::PinAttempt {
                pin,
                device_id,
                display_name,
            } => (pin, device_id, display_name),
            _ => anyhow::bail!("expected PinAttempt"),
        };

        let ok = got_pin == pin && peer_id == peer.device_id.to_string();
        if ok {
            crate::trust::add_trusted(&peer_id, &peer_name, peer_static)?;
        }
        write_encrypted(
            stream,
            aead,
            &ControlMsg::PinAck {
                ok,
                device_id: our_id,
                display_name: our_name,
            },
        )
        .await
        .context("send PinAck")?;
        if !ok {
            anyhow::bail!("PIN mismatch");
        }
        Ok((peer_id, peer_name))
    }
}

pub(super) fn enable_tcp_keepalive(stream: &TcpStream) -> Result<()> {
    use std::time::Duration;
    // SockRef borrows the underlying fd without taking ownership,
    // so the tokio TcpStream stays usable after this call.
    let sock = socket2::SockRef::from(stream);
    // Idle 10 s before first probe, then a probe every 5 s, give
    // up after 3 failed probes ⇒ ~25 s wall-clock to declare a
    // silent connection dead. Aggressive enough that a mid-game
    // Wi-Fi drop doesn't leave the user's keyboard grabbed for
    // minutes; mild enough that brief network blips don't tear
    // healthy sessions down.
    let ka = socket2::TcpKeepalive::new()
        .with_time(Duration::from_secs(10))
        .with_interval(Duration::from_secs(5));
    // `with_retries` is unix-only — the Win equivalent comes from
    // the global TCP/IP keepalive policy, which we leave alone.
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    let ka = ka.with_retries(3);
    sock.set_tcp_keepalive(&ka)?;
    Ok(())
}
