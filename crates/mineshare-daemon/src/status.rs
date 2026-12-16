//! Global runtime-status snapshot exposed to the GUI shell (M5).
//!
//! The runtime updates these atomics whenever it transitions —
//! peer connect/disconnect, packet counts ticking up, cursor-mode
//! flips. The Tauri backend reads them via [`snapshot`] on a poll
//! timer and surfaces the values to the React frontend so the
//! status pill in the header updates without any IPC plumbing of
//! its own.
//!
//! All atomics are `Relaxed` — these are display-only counters,
//! we don't need any happens-before guarantees with the rest of
//! the runtime's hot path.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use parking_lot::Mutex;
use serde::Serialize;

/// Display-only peer state; never changes input ownership or lock routing.
pub use mineshare_protocol::LockVisual;
static PEER_LOCK_VISUAL: Mutex<Option<LockVisual>> = Mutex::new(None);
pub(crate) fn set_peer_lock_visual(value: Option<LockVisual>) {
    *PEER_LOCK_VISUAL.lock() = value.map(|v| LockVisual {
        effect: v.effect.clamped(),
        ..v
    });
}

static PEER_CONNECTED: AtomicBool = AtomicBool::new(false);
static SENT_PKTS: AtomicU64 = AtomicU64::new(0);
static RECV_PKTS: AtomicU64 = AtomicU64::new(0);
static INJECTED: AtomicU64 = AtomicU64::new(0);
static AUDIO_RECV: AtomicU64 = AtomicU64::new(0);
static INJECT_ERRS: AtomicU64 = AtomicU64::new(0);
static DECRYPT_ERRS: AtomicU64 = AtomicU64::new(0);

static PEER_ADDR: Mutex<Option<String>> = Mutex::new(None);
static PEER_NAME: Mutex<Option<String>> = Mutex::new(None);
/// The peer's `build_id()` string, learned from the PortAnnounce handshake.
/// `None` until a session is established; cleared on disconnect.
static PEER_VERSION: Mutex<Option<String>> = Mutex::new(None);

#[derive(Debug, Clone, Default, Serialize)]
pub struct StatusSnapshot {
    pub peer_connected: bool,
    pub peer_addr: Option<String>,
    pub peer_name: Option<String>,
    pub sent_pkts: u64,
    pub recv_pkts: u64,
    pub injected: u64,
    pub audio_recv: u64,
    pub inject_errs: u64,
    pub decrypt_errs: u64,
    /// True when the local capture has taken Remote control of
    /// the peer (we're driving them).
    pub local_in_remote: bool,
    /// True when the peer is driving us — we're a passive
    /// receiver, our cursor is grabbed.
    pub peer_in_remote: bool,
    /// True when game-mode lock is active — edge crossing /
    /// auto-handover are paused; only the Ctrl+Alt+R hotkey can
    /// move between machines.
    pub input_locked: bool,
    pub remote_input_locked: bool,
    pub lock_effect: mineshare_input::LockEffect,
    pub peer_lock_visual: Option<LockVisual>,
    /// "off" | "driving" | "receiving" — Game Drive state for the GUI.
    pub game_drive: &'static str,
    /// Set when the foreground process matches the anti-cheat-
    /// protected game DB (BattlEye / EAC / Vanguard / RICOCHET /
    /// Hyperion). The GUI surfaces this as a red banner so the
    /// user knows the auto-lock fired for safety reasons.
    pub anticheat_warning: Option<String>,
    /// How many keystrokes this machine has handed off to the
    /// peer over the bridge (Win-side: forwarded by the
    /// keyboard hook in REMOTE mode; Linux-side: forwarded by
    /// the evdev capture).
    pub keys_forwarded: u64,
    /// How many keystrokes this machine has injected into the
    /// local OS on behalf of the peer (Win-side: enigo;
    /// Linux-side: uinput virtual keyboard).
    pub keys_injected: u64,
    /// Where keystrokes captured on this machine are routed:
    /// `auto` (follow mouse cursor — default), `force_peer`
    /// (pinned to the peer regardless of cursor), or
    /// `force_local` (pinned to this machine regardless of
    /// cursor). Cycled via Ctrl+Alt+K. Surfaced so the Status
    /// pill can warn the user when they've left the keyboard
    /// pinned somewhere they didn't expect.
    pub keyboard_target: mineshare_input::KeyboardTarget,
    /// This machine's precise build identity (`build_id()`):
    /// `"<semver> · <hash>[-dirty] · <date>"`. Always present.
    pub local_version: String,
    /// The connected peer's build identity, or `None` when no peer is
    /// connected. The GUI compares it against `local_version` to show a
    /// "same build" / "different build" indicator.
    pub peer_version: Option<String>,
}

pub fn snapshot() -> StatusSnapshot {
    StatusSnapshot {
        peer_connected: PEER_CONNECTED.load(Ordering::Relaxed),
        peer_addr: PEER_ADDR.lock().clone(),
        peer_name: PEER_NAME.lock().clone(),
        sent_pkts: SENT_PKTS.load(Ordering::Relaxed),
        recv_pkts: RECV_PKTS.load(Ordering::Relaxed),
        injected: INJECTED.load(Ordering::Relaxed),
        audio_recv: AUDIO_RECV.load(Ordering::Relaxed),
        inject_errs: INJECT_ERRS.load(Ordering::Relaxed),
        decrypt_errs: DECRYPT_ERRS.load(Ordering::Relaxed),
        local_in_remote: mineshare_input::local_in_remote(),
        peer_in_remote: mineshare_input::peer_in_remote(),
        input_locked: mineshare_input::is_input_locked(),
        remote_input_locked: mineshare_input::remote_input_locked(),
        lock_effect: mineshare_input::current_lock_effect(),
        peer_lock_visual: *PEER_LOCK_VISUAL.lock(),
        game_drive: match mineshare_input::game_drive() {
            mineshare_input::GameDrive::Driving => "driving",
            mineshare_input::GameDrive::Receiving => "receiving",
            mineshare_input::GameDrive::Off => "off",
        },
        anticheat_warning: mineshare_input::anticheat_warning(),
        keys_forwarded: mineshare_input::keys_forwarded(),
        keys_injected: mineshare_input::keys_injected(),
        keyboard_target: mineshare_input::keyboard_target(),
        local_version: crate::build_id(),
        peer_version: PEER_VERSION.lock().clone(),
    }
}

// --- runtime-side setters --------------------------------------------

pub(crate) fn set_peer_connected(addr: String, name: Option<String>) {
    set_peer_lock_visual(None);
    *PEER_ADDR.lock() = Some(addr);
    *PEER_NAME.lock() = name;
    PEER_CONNECTED.store(true, Ordering::Relaxed);
    crate::events::notify(crate::events::DaemonEvent::Status);
}

pub(crate) fn clear_peer_connected() {
    PEER_CONNECTED.store(false, Ordering::Relaxed);
    set_peer_lock_visual(None);
    *PEER_ADDR.lock() = None;
    *PEER_NAME.lock() = None;
    *PEER_VERSION.lock() = None;
    publish_counters(0, 0, 0, 0, 0, 0);
    crate::events::notify(crate::events::DaemonEvent::Status);
}

pub(crate) fn publish_counters(
    sent: u64,
    received: u64,
    injected: u64,
    audio: u64,
    inject_errors: u64,
    decrypt_errors: u64,
) {
    SENT_PKTS.store(sent, Ordering::Relaxed);
    RECV_PKTS.store(received, Ordering::Relaxed);
    INJECTED.store(injected, Ordering::Relaxed);
    AUDIO_RECV.store(audio, Ordering::Relaxed);
    INJECT_ERRS.store(inject_errors, Ordering::Relaxed);
    DECRYPT_ERRS.store(decrypt_errors, Ordering::Relaxed);
    crate::events::notify(crate::events::DaemonEvent::Status);
}

pub(crate) fn peer_connected() -> bool {
    PEER_CONNECTED.load(Ordering::Relaxed)
}

/// Record the peer's `build_id()` learned from the PortAnnounce handshake.
pub(crate) fn set_peer_version(v: Option<String>) {
    *PEER_VERSION.lock() = v;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn traffic_counters_reach_ui_and_clear_after_disconnect() {
        publish_counters(11, 12, 13, 14, 2, 3);
        let s = snapshot();
        assert_eq!(
            (
                s.sent_pkts,
                s.recv_pkts,
                s.injected,
                s.audio_recv,
                s.inject_errs,
                s.decrypt_errs
            ),
            (11, 12, 13, 14, 2, 3)
        );
        set_peer_lock_visual(Some(LockVisual {
            locked: true,
            effect: mineshare_input::LockEffect {
                duration_ms: 9000,
                ..Default::default()
            },
        }));
        assert_eq!(
            snapshot().peer_lock_visual.unwrap().effect.duration_ms,
            3000
        );
        clear_peer_connected();
        let s = snapshot();
        assert!(s.peer_lock_visual.is_none());
        assert_eq!(
            (
                s.sent_pkts,
                s.recv_pkts,
                s.injected,
                s.audio_recv,
                s.inject_errs,
                s.decrypt_errs
            ),
            (0, 0, 0, 0, 0, 0)
        );
    }
}
