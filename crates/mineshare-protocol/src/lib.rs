//! Shared desktop/Android control-v5 wire types. Variant order is protocol ABI.
use anyhow::Result;
use mineshare_core::DeviceId;
use mineshare_input::{ForwardedInputState, InputEvent};
use serde::{Deserialize, Serialize};
pub const CONTROL_PROTOCOL: &str = "control-v5";
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PeerSide {
    Left,
    Right,
    Top,
    Bottom,
}
impl PeerSide {
    pub fn opposite(self) -> Self {
        match self {
            Self::Left => Self::Right,
            Self::Right => Self::Left,
            Self::Top => Self::Bottom,
            Self::Bottom => Self::Top,
        }
    }
}
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct LockVisual {
    pub locked: bool,
    pub effect: mineshare_input::LockEffect,
}
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct DeviceCapabilities {
    pub os: String,
    pub pointer: bool,
    pub keyboard: bool,
    pub text_input: bool,
    pub system_audio_send: bool,
    pub system_audio_receive: bool,
    pub clipboard: bool,
    pub files: bool,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum StreamKind {
    SysOut,
    Mic,
}

/// One Opus-encoded 20 ms frame on the wire.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AudioFrame {
    pub stream: StreamKind,
    /// Monotonically increasing per-stream counter — used by the jitter
    /// buffer to detect drops/reordering. Wraps at u32 max (≈ 24 days
    /// at 50 fps).
    pub seq: u32,
    /// Raw Opus payload. Decoder yields 48 kHz / 2-channel PCM.
    pub opus: Vec<u8>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PortAnnounce {
    pub udp_port: u16,
    pub daemon_version: String,
    pub screen_w: u32,
    pub screen_h: u32,
    pub touchpad_capabilities: u32,
    pub capabilities: DeviceCapabilities,
}

pub const CONNECTION_MAGIC: [u8; 8] = *b"MSPAIR05";
// The legacy announce field is a bitset. Use a non-touchpad bit so older
// peers can still connect without seeing the new clipboard-only message.
pub const STAGED_PASTE_CAPABILITY: u32 = 1 << 31;
pub const CLIPBOARD_PNG_CAPABILITY: u32 = 1 << 29;
#[derive(Debug, Serialize, Deserialize)]
pub struct ConnectionHello {
    pub magic: [u8; 8],
    pub device_id: DeviceId,
    pub display_name: String,
    pub trusts_peer: bool,
    pub requested: bool,
}
impl ConnectionHello {
    pub fn validate_for(&self, expected: Option<DeviceId>) -> Result<()> {
        anyhow::ensure!(
            self.magic == CONNECTION_MAGIC,
            "incompatible pairing protocol: update MineShare on both computers"
        );
        anyhow::ensure!(
            !self.display_name.is_empty()
                && self.display_name.len() <= 256
                && !self.display_name.chars().any(char::is_control),
            "invalid computer name"
        );
        if let Some(expected) = expected {
            anyhow::ensure!(
                self.device_id == expected,
                "the responding computer is not the selected device"
            );
        }
        Ok(())
    }
}

/// Streamed messages on the encrypted TCP control channel after the
/// initial PortAnnounce exchange. Used to coordinate which peer holds
/// Remote mode at any given moment so the local capture can refuse to
/// also enter Remote (which would have both ends fighting for the
/// cursor).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum ControlMsg {
    TakeControl {
        epoch: u64,
    },
    ReleaseControl,
    /// Peer is requesting that *we* leave Remote (their hotkey was
    /// pressed while we held Remote). We should call
    /// `force_local_exit_remote()` and then send `ReleaseControl`
    /// from the resulting `Exited` event.
    ForceRelease,
    /// Peer's clipboard changed — apply the text on this side. Bound
    /// to 64 KB at the watcher to keep oversized pastes from
    /// flooding the control channel; receivers should also sanity-
    /// check length before applying.
    ClipboardText(String),
    ClipboardImageStart {
        id: u64,
        width: u32,
        height: u32,
        total_bytes: u64,
    },
    ClipboardImageChunk {
        id: u64,
        offset: u64,
        data: Vec<u8>,
    },
    ClipboardImageEnd {
        id: u64,
    },
    /// Peer changed their layout — they want OUR `peer_side` to
    /// be the value they sent. The sender flips left↔right /
    /// top↔bottom on their side before sending, so receivers can
    /// apply the value verbatim.
    SetPeerSide(PeerSide),
    /// Stage 7 PIN-pairing: dialer sends the user-entered PIN
    /// plus its own identity so the acceptor can both verify
    /// and persist the trust entry. Used exactly once at the
    /// start of a session against an untrusted peer.
    PinAttempt {
        pin: String,
        device_id: String,
        display_name: String,
    },
    /// Acceptor's verdict on the PinAttempt + its own identity.
    /// On `ok=true` the dialer adds the acceptor to its trust
    /// list and proceeds with the session; on `ok=false` both
    /// sides tear the connection down.
    PinAck {
        ok: bool,
        device_id: String,
        display_name: String,
    },
    /// Stage 8.5 RTT heartbeat. The sender stamps its own current
    /// monotonic-ish ms in `ts_ms`, the peer echoes it verbatim
    /// as a [`ControlMsg::Pong`], the original sender measures
    /// `now - ts_ms` to learn round-trip time. Carrying our own
    /// timestamp on both legs avoids any need for clock sync
    /// between peers.
    Ping {
        ts_us: u64,
        lock_visual: Option<LockVisual>,
    },
    Pong {
        ts_us: u64,
    },
    /// Activity beacon driving the Smart keyboard target. Each side
    /// periodically advertises `last_input_ago_ms` — ms since its
    /// most recent activity (a deliberate mouse drag OR a click),
    /// capped at 60 s, or `None` if it has been idle all session.
    ///
    /// The receiver back-dates its single `PEER_ACTIVITY_AT` by the
    /// reported age, so the most-recent-activity race compares both
    /// sides on the receiver's own clock with no clock sync.
    ///
    /// Wire format is positional (bincode), so changing these fields
    /// is a breaking protocol change. Both daemons must upgrade in
    /// lockstep.
    ActivityBeacon {
        last_input_ago_ms: Option<u32>,
    },
    /// Stage 12 file transfer — declares an incoming file. The
    /// receiver allocates a `.partial` temp file under
    /// `<download>/MineShare/` and prepares to write chunks.
    /// Auto-accept: peer is already trusted, so we don't prompt.
    FileOffer {
        id: u64,
        name: String,
        size_bytes: u64,
    },
    /// One slice of bytes belonging to transfer `id`. `offset` is
    /// included so future out-of-order / parallel-chunk variants
    /// don't break the wire format. Current sender streams
    /// strictly sequentially.
    FileChunk {
        id: u64,
        offset: u64,
        data: Vec<u8>,
    },
    /// Sender finished — receiver verifies sha256 against the
    /// running hash, atomically renames the `.partial` to the
    /// final destination on match, deletes + fails on mismatch.
    FileEnd {
        id: u64,
        sha256: [u8; 32],
    },
    /// Either side aborted the transfer.
    FileCancel {
        id: u64,
    },
    /// Toggle the peer into / out of Game Drive "Receiving" — it should
    /// inject our pure-relative input and suppress its own cursor-crossing.
    GameDrive {
        active: bool,
        epoch: u64,
    },
    /// IDs of verified FileEnd transfers to publish as a native file clipboard.
    ClipboardFiles {
        offer: u64,
        ids: Vec<u64>,
    },
    InputLockRequest(mineshare_input::LockRequest),
    InputLockReply(mineshare_input::LockReply),
    PairingDecision {
        accepted: bool,
        reason: String,
    },
    ClipboardFileOffer(u64),
    ClipboardFilePaste(u64),
    ClipboardFileTransfer {
        offer: u64,
        id: u64,
        name: String,
        size_bytes: u64,
    },
    TextInput(String),
    DisplayGeometry {
        width: u32,
        height: u32,
    },
    AudioRoute {
        receive_system: bool,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum WireFrame {
    Input {
        seq: u64,
        event: InputEvent,
    },
    InputState {
        seq: u64,
        after_input_seq: u64,
        state: ForwardedInputState,
    },
    Audio(AudioFrame),
}

#[cfg(test)]
mod tests {
    use super::*;
    use mineshare_input::{Button, KeyCode, LockEffect, LockReply, LockRequest};

    #[test]
    fn control_msg_variant_discriminants_are_frozen() {
        let config = bincode::config::standard();
        let cases: &[(ControlMsg, u8)] = &[
            (ControlMsg::TakeControl { epoch: 1 }, 0),
            (ControlMsg::ReleaseControl, 1),
            (ControlMsg::ForceRelease, 2),
            (ControlMsg::ClipboardText("hi".into()), 3),
            (
                ControlMsg::ClipboardImageStart {
                    id: 1,
                    width: 2,
                    height: 2,
                    total_bytes: 16,
                },
                4,
            ),
            (
                ControlMsg::ClipboardImageChunk {
                    id: 1,
                    offset: 0,
                    data: vec![1, 2, 3, 4],
                },
                5,
            ),
            (ControlMsg::ClipboardImageEnd { id: 1 }, 6),
            (ControlMsg::SetPeerSide(PeerSide::Right), 7),
            (
                ControlMsg::PinAttempt {
                    pin: "123456".into(),
                    device_id: "dev-a".into(),
                    display_name: "PC-A".into(),
                },
                8,
            ),
            (
                ControlMsg::PinAck {
                    ok: true,
                    device_id: "dev-b".into(),
                    display_name: "PC-B".into(),
                },
                9,
            ),
            (
                ControlMsg::Ping {
                    ts_us: 42,
                    lock_visual: Some(LockVisual {
                        locked: true,
                        effect: LockEffect::default(),
                    }),
                },
                10,
            ),
            (ControlMsg::Pong { ts_us: 42 }, 11),
            (
                ControlMsg::ActivityBeacon {
                    last_input_ago_ms: Some(150),
                },
                12,
            ),
            (
                ControlMsg::FileOffer {
                    id: 9,
                    name: "doc.pdf".into(),
                    size_bytes: 1024,
                },
                13,
            ),
            (
                ControlMsg::FileChunk {
                    id: 9,
                    offset: 0,
                    data: vec![0xAA, 0xBB],
                },
                14,
            ),
            (
                ControlMsg::FileEnd {
                    id: 9,
                    sha256: [0x11; 32],
                },
                15,
            ),
            (ControlMsg::FileCancel { id: 9 }, 16),
            (
                ControlMsg::GameDrive {
                    active: true,
                    epoch: 3,
                },
                17,
            ),
            (
                ControlMsg::ClipboardFiles {
                    offer: 4,
                    ids: vec![1, 2],
                },
                18,
            ),
            (
                ControlMsg::InputLockRequest(LockRequest {
                    epoch: 1,
                    request: 2,
                    locked: true,
                }),
                19,
            ),
            (
                ControlMsg::InputLockReply(LockReply {
                    epoch: 1,
                    request: Some(2),
                    locked: true,
                }),
                20,
            ),
            (
                ControlMsg::PairingDecision {
                    accepted: true,
                    reason: String::new(),
                },
                21,
            ),
            (ControlMsg::ClipboardFileOffer(77), 22),
            (ControlMsg::ClipboardFilePaste(77), 23),
            (
                ControlMsg::ClipboardFileTransfer {
                    offer: 77,
                    id: 88,
                    name: "note.txt".into(),
                    size_bytes: 12,
                },
                24,
            ),
            (ControlMsg::TextInput("สวัสดี".into()), 25),
            (
                ControlMsg::DisplayGeometry {
                    width: 1920,
                    height: 1080,
                },
                26,
            ),
            (
                ControlMsg::AudioRoute {
                    receive_system: true,
                },
                27,
            ),
        ];

        for (msg, expected_tag) in cases {
            let bytes = bincode::serde::encode_to_vec(msg, config).unwrap();
            assert_eq!(bytes[0], *expected_tag, "ABI tag shifted for {msg:?}");
            let (decoded, len): (ControlMsg, usize) =
                bincode::serde::decode_from_slice(&bytes, config).unwrap();
            assert_eq!(len, bytes.len());
            let reencoded = bincode::serde::encode_to_vec(&decoded, config).unwrap();
            assert_eq!(bytes, reencoded);
        }
    }

    #[test]
    fn wire_frame_variant_discriminants_are_frozen() {
        let config = bincode::config::standard();
        let mut held = ForwardedInputState::default();
        held.apply_event(InputEvent::Key {
            code: KeyCode(30),
            down: true,
        });
        held.apply_event(InputEvent::MouseButton {
            btn: Button::Left,
            down: true,
        });
        let cases: &[(WireFrame, u8)] = &[
            (
                WireFrame::Input {
                    seq: 10,
                    event: InputEvent::MouseButton {
                        btn: Button::Left,
                        down: true,
                    },
                },
                0,
            ),
            (
                WireFrame::InputState {
                    seq: 11,
                    after_input_seq: 10,
                    state: held,
                },
                1,
            ),
            (
                WireFrame::Audio(AudioFrame {
                    stream: StreamKind::SysOut,
                    seq: 5,
                    opus: vec![1, 2, 3],
                }),
                2,
            ),
        ];

        for (frame, expected_tag) in cases {
            let bytes = bincode::serde::encode_to_vec(frame, config).unwrap();
            assert_eq!(bytes[0], *expected_tag, "WireFrame tag shifted");
            let (decoded, len): (WireFrame, usize) =
                bincode::serde::decode_from_slice(&bytes, config).unwrap();
            assert_eq!(len, bytes.len());
            let reencoded = bincode::serde::encode_to_vec(&decoded, config).unwrap();
            assert_eq!(bytes, reencoded);
        }
    }

    #[test]
    fn port_announce_roundtrip_preserves_capabilities() {
        let config = bincode::config::standard();
        let announce = PortAnnounce {
            udp_port: 24801,
            daemon_version: "0.0.35 · abc · 2026-12-16 · src:test · control-v5".into(),
            screen_w: 2560,
            screen_h: 1440,
            touchpad_capabilities: STAGED_PASTE_CAPABILITY,
            capabilities: DeviceCapabilities {
                os: "windows".into(),
                pointer: true,
                keyboard: true,
                text_input: true,
                system_audio_send: true,
                system_audio_receive: true,
                clipboard: true,
                files: true,
            },
        };
        let bytes = bincode::serde::encode_to_vec(&announce, config).unwrap();
        let (decoded, _): (PortAnnounce, usize) =
            bincode::serde::decode_from_slice(&bytes, config).unwrap();
        assert_eq!(decoded.udp_port, 24801);
        assert_eq!(decoded.touchpad_capabilities, STAGED_PASTE_CAPABILITY);
        assert!(decoded.capabilities.clipboard);
        assert!(decoded.capabilities.files);
    }

    #[test]
    fn connection_hello_validation_enforces_magic_name_and_device_id() {
        let id = DeviceId::new();
        let other = DeviceId::new();
        let valid = ConnectionHello {
            magic: CONNECTION_MAGIC,
            device_id: id,
            display_name: "Desktop".into(),
            trusts_peer: true,
            requested: false,
        };
        assert!(valid.validate_for(Some(id)).is_ok());
        assert!(valid.validate_for(None).is_ok());
        assert!(valid.validate_for(Some(other)).is_err());

        let mut bad_magic = ConnectionHello {
            magic: *b"MSPAIR04",
            ..valid
        };
        assert!(bad_magic.validate_for(None).is_err());

        bad_magic.magic = CONNECTION_MAGIC;
        bad_magic.display_name = String::new();
        assert!(bad_magic.validate_for(None).is_err());

        bad_magic.display_name = "bad\nname".into();
        assert!(bad_magic.validate_for(None).is_err());

        bad_magic.display_name = "x".repeat(257);
        assert!(bad_magic.validate_for(None).is_err());
    }

    #[test]
    fn peer_side_opposite_is_symmetric() {
        assert_eq!(PeerSide::Left.opposite(), PeerSide::Right);
        assert_eq!(PeerSide::Right.opposite(), PeerSide::Left);
        assert_eq!(PeerSide::Top.opposite(), PeerSide::Bottom);
        assert_eq!(PeerSide::Bottom.opposite(), PeerSide::Top);
    }
}
