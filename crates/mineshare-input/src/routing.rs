use std::sync::LazyLock;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use parking_lot::Mutex;

use crate::lock_control::remote_input_locked;
use crate::peer_state::{note_paste_interaction, peer_in_remote, peer_session_ready};
use crate::settings::{is_game_driving, is_input_locked, keyboard_target};
use crate::types::{Button, ForwardedInputState, KeyboardTarget, btn_index};

const DEBOUNCE_MS: u64 = 120;
const IDLE_RESET_MS: u64 = 250;
const ACTIVITY_FRESH_MS: u64 = 10_000;

/// Encapsulates Smart keyboard routing, held-key/button state, and activity
/// timestamps so unit tests can instantiate isolated routing state without
/// colliding on process-global statics.
pub struct RoutingState {
    pub(crate) last_smart_to_peer: AtomicBool,
    pub(crate) held_forwarded: Mutex<[bool; 1024]>,
    pub(crate) mouse_btns_forwarded: Mutex<[bool; 8]>,
    pub(crate) local_mouse_at: AtomicU64,
    pub(crate) motion_run_start: AtomicU64,
    pub(crate) last_motion_at: AtomicU64,
    pub(crate) local_click_at: AtomicU64,
    pub(crate) peer_activity_at: AtomicU64,
}

impl Default for RoutingState {
    fn default() -> Self {
        Self::new()
    }
}

impl RoutingState {
    pub const fn new() -> Self {
        Self {
            last_smart_to_peer: AtomicBool::new(false),
            held_forwarded: parking_lot::const_mutex([false; 1024]),
            mouse_btns_forwarded: parking_lot::const_mutex([false; 8]),
            local_mouse_at: AtomicU64::new(0),
            motion_run_start: AtomicU64::new(0),
            last_motion_at: AtomicU64::new(0),
            local_click_at: AtomicU64::new(0),
            peer_activity_at: AtomicU64::new(0),
        }
    }

    pub fn clear_held_forwarded(&self) {
        let mut g = self.held_forwarded.lock();
        for h in g.iter_mut() {
            *h = false;
        }
    }

    pub fn clear_held_buttons(&self) {
        let mut g = self.mouse_btns_forwarded.lock();
        for h in g.iter_mut() {
            *h = false;
        }
    }

    pub fn reset_smart_decision(&self) {
        self.last_smart_to_peer.store(false, Ordering::Relaxed);
        self.peer_activity_at.store(0, Ordering::Relaxed);
        self.clear_held_forwarded();
        self.clear_held_buttons();
    }

    #[allow(clippy::too_many_arguments)]
    pub fn should_forward_keys_with(
        &self,
        cursor_in_remote: bool,
        session_ready: bool,
        input_locked: bool,
        remote_locked: bool,
        game_driving: bool,
        target: KeyboardTarget,
        peer_remote: bool,
    ) -> bool {
        if !session_ready || input_locked {
            return false;
        }
        if remote_locked && cursor_in_remote {
            return true;
        }
        if game_driving {
            return true;
        }

        match target {
            KeyboardTarget::Smart => {
                let to_peer =
                    if let Some(to_peer) = cursor_focus_is_peer(cursor_in_remote, peer_remote) {
                        to_peer
                    } else {
                        let la = self.local_activity_age();
                        let pa = self.peer_activity_age();
                        if la >= ACTIVITY_FRESH_MS && pa >= ACTIVITY_FRESH_MS {
                            self.last_smart_to_peer.load(Ordering::Relaxed)
                        } else {
                            pa < la
                        }
                    };
                self.last_smart_to_peer.store(to_peer, Ordering::Relaxed);
                to_peer
            }
            KeyboardTarget::Auto => cursor_in_remote,
            KeyboardTarget::ForcePeer => true,
            KeyboardTarget::ForceLocal => false,
        }
    }

    pub fn route_keystroke_with(
        &self,
        code: u16,
        down: bool,
        cursor_in_remote: bool,
        session_ready: bool,
        target: Option<bool>,
        decide_fn: impl FnOnce() -> bool,
    ) -> bool {
        let mut held = self.held_forwarded.lock();
        let i = code as usize;
        if !session_ready {
            if let Some(key) = held.get_mut(i) {
                *key = false;
            }
            return false;
        }
        let was_held = i < 1024 && held[i];
        let forward = if was_held {
            if !down && i < 1024 {
                held[i] = false;
            }
            true
        } else if down {
            let decide = target.unwrap_or_else(decide_fn);
            if decide && i < 1024 {
                held[i] = true;
            }
            decide
        } else {
            false
        };
        drop(held);
        let _ = cursor_in_remote;
        forward
    }

    pub fn route_mouse_button_with(
        &self,
        btn: Button,
        down: bool,
        cursor_in_remote: bool,
        session_ready: bool,
    ) -> bool {
        let i = btn_index(btn);
        let mut held = self.mouse_btns_forwarded.lock();
        if !session_ready {
            held[i] = false;
            return false;
        }
        let was_held = held[i];
        let forward = if was_held {
            if !down {
                held[i] = false;
            }
            true
        } else if down {
            if cursor_in_remote {
                held[i] = true;
            }
            cursor_in_remote
        } else {
            false
        };
        drop(held);
        forward
    }

    pub fn forwarded_input_state(&self) -> ForwardedInputState {
        let mut state = ForwardedInputState::default();
        {
            let held = self.held_forwarded.lock();
            for (code, down) in held.iter().copied().enumerate() {
                if down {
                    state.set_key(code as u16, true);
                }
            }
        }
        {
            let held = self.mouse_btns_forwarded.lock();
            for (index, down) in held.iter().copied().enumerate().take(5) {
                if down {
                    state.mouse_buttons |= 1u8 << index;
                }
            }
        }
        state
    }

    pub fn bump_local_mouse_activity(&self) {
        let now = now_ms();
        let last = self.last_motion_at.swap(now, Ordering::Relaxed);
        if last == 0 || now.saturating_sub(last) > IDLE_RESET_MS {
            self.motion_run_start.store(now, Ordering::Relaxed);
        }
        let run_start = self.motion_run_start.load(Ordering::Relaxed);
        if now.saturating_sub(run_start) >= DEBOUNCE_MS {
            self.local_mouse_at.store(now, Ordering::Relaxed);
        }
    }

    pub fn bump_local_click(&self) {
        self.local_click_at.store(now_ms(), Ordering::Relaxed);
    }

    pub fn note_peer_activity(&self, age_ms: u32) {
        let stamp = now_ms().saturating_sub(age_ms as u64);
        self.peer_activity_at.store(stamp, Ordering::Relaxed);
    }

    fn local_activity_at(&self) -> u64 {
        self.local_mouse_at
            .load(Ordering::Relaxed)
            .max(self.local_click_at.load(Ordering::Relaxed))
    }

    fn local_activity_age(&self) -> u64 {
        let at = self.local_activity_at();
        if at == 0 {
            u64::MAX
        } else {
            now_ms().saturating_sub(at)
        }
    }

    fn peer_activity_age(&self) -> u64 {
        let at = self.peer_activity_at.load(Ordering::Relaxed);
        if at == 0 {
            u64::MAX
        } else {
            now_ms().saturating_sub(at)
        }
    }

    pub fn local_input_age_ms(&self) -> Option<u32> {
        let at = self.local_activity_at();
        if at == 0 {
            return None;
        }
        Some(now_ms().saturating_sub(at).min(60_000) as u32)
    }
}

pub(crate) static GLOBAL_ROUTING: LazyLock<RoutingState> = LazyLock::new(RoutingState::new);

pub fn reset_smart_decision() {
    GLOBAL_ROUTING.reset_smart_decision();
    #[cfg(target_os = "windows")]
    crate::windows::reset_forwarded_keyboard_latches();
}

pub fn route_keystroke(code: u16, down: bool, cursor_in_remote: bool) -> bool {
    route_keystroke_with_target(code, down, cursor_in_remote, None)
}

#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub(crate) fn route_keystroke_with_target(
    code: u16,
    down: bool,
    cursor_in_remote: bool,
    target: Option<bool>,
) -> bool {
    GLOBAL_ROUTING.route_keystroke_with(
        code,
        down,
        cursor_in_remote,
        peer_session_ready(),
        target,
        || should_forward_keys(cursor_in_remote),
    )
}

pub fn route_mouse_button(btn: Button, down: bool, cursor_in_remote: bool) -> bool {
    GLOBAL_ROUTING.route_mouse_button_with(btn, down, cursor_in_remote, peer_session_ready())
}

pub fn forwarded_input_state() -> ForwardedInputState {
    GLOBAL_ROUTING.forwarded_input_state()
}

pub fn should_forward_keys(cursor_in_remote: bool) -> bool {
    GLOBAL_ROUTING.should_forward_keys_with(
        cursor_in_remote,
        peer_session_ready(),
        is_input_locked(),
        remote_input_locked(),
        is_game_driving(),
        keyboard_target(),
        peer_in_remote(),
    )
}

pub(crate) fn cursor_focus_is_peer(outbound: bool, inbound: bool) -> Option<bool> {
    if outbound {
        Some(true)
    } else if inbound {
        Some(false)
    } else {
        None
    }
}

pub(crate) fn clamp_remote_depth(depth: i32, max: i32, exit_buffer: i32, locked: bool) -> i32 {
    depth.clamp(if locked { 0 } else { -exit_buffer }, max.max(0))
}

pub(crate) fn now_ms() -> u64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

pub(crate) fn bump_local_mouse_activity() {
    GLOBAL_ROUTING.bump_local_mouse_activity();
}

pub(crate) fn bump_local_click() {
    note_paste_interaction();
    GLOBAL_ROUTING.bump_local_click();
}

pub fn note_peer_activity(age_ms: u32) {
    GLOBAL_ROUTING.note_peer_activity(age_ms);
}

pub fn local_input_age_ms() -> Option<u32> {
    GLOBAL_ROUTING.local_input_age_ms()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::peer_state::{
        PEER_SESSION_READY, can_enter_remote, clear_remote_event_sender,
        reclaim_from_peer_hardware, set_peer_in_remote, set_remote_event_sender, toggle_game_drive,
    };
    use crate::settings::{game_drive, set_game_drive, set_keyboard_target};
    use crate::types::{
        GameDrive, InputEvent, InputInject, KeyCode, MAX_INJECT_DELTA_PX, MAX_TOUCHPAD_CONTACTS,
        RemoteEvent, TOUCHPAD_CAP_FRAME_CAPTURE, TOUCHPAD_CAP_FRAME_INJECT, TouchpadContact,
        TouchpadEvent, native_touchpad_pair_available,
    };
    use std::sync::atomic::Ordering::Relaxed;

    static TEST_LOCK: parking_lot::Mutex<()> = parking_lot::const_mutex(());

    fn reset() {
        PEER_SESSION_READY.store(true, Ordering::Release);
        GLOBAL_ROUTING.local_mouse_at.store(0, Relaxed);
        GLOBAL_ROUTING.local_click_at.store(0, Relaxed);
        GLOBAL_ROUTING.peer_activity_at.store(0, Relaxed);
        GLOBAL_ROUTING.motion_run_start.store(0, Relaxed);
        GLOBAL_ROUTING.last_motion_at.store(0, Relaxed);
        GLOBAL_ROUTING.last_smart_to_peer.store(false, Relaxed);
        set_peer_in_remote(false);
        set_keyboard_target(KeyboardTarget::Smart);
        set_game_drive(GameDrive::Off);
        GLOBAL_ROUTING.clear_held_forwarded();
        GLOBAL_ROUTING.clear_held_buttons();
    }

    #[test]
    fn isolated_routing_state_runs_without_globals() {
        let state = RoutingState::new();
        assert!(state.route_keystroke_with(30, true, true, true, None, || {
            state.should_forward_keys_with(
                true,
                true,
                false,
                false,
                false,
                KeyboardTarget::Smart,
                false,
            )
        }));
        assert!(state.route_keystroke_with(30, false, false, true, None, || false));
        assert!(!state.route_keystroke_with(31, true, false, true, None, || false));
    }

    #[test]
    fn system_keys_follow_remote_cursor_and_release_after_return_on_all_platforms() {
        let _g = TEST_LOCK.lock();
        for code in [125, 126, 111, 59, 60, 68, 87, 88] {
            reset();
            assert!(route_keystroke(code, true, true));
            assert!(route_keystroke(code, false, false));
            assert!(!route_keystroke(code, false, false));
        }
        reset();
    }

    #[test]
    fn disconnected_peer_cannot_consume_local_input_in_any_routing_mode() {
        let _g = TEST_LOCK.lock();
        reset();
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        set_remote_event_sender(tx);
        assert!(can_enter_remote());
        assert!(route_keystroke(37, true, true));
        assert!(route_mouse_button(Button::Left, true, true));
        clear_remote_event_sender();
        assert!(!can_enter_remote());
        assert!(!route_keystroke(37, true, true));
        assert!(!route_keystroke(37, false, true));
        assert!(!route_mouse_button(Button::Left, false, true));
        assert!(!route_mouse_button(Button::Left, true, true));
        for target in [
            KeyboardTarget::Smart,
            KeyboardTarget::Auto,
            KeyboardTarget::ForcePeer,
            KeyboardTarget::ForceLocal,
        ] {
            set_keyboard_target(target);
            assert!(!should_forward_keys(false));
            assert!(!should_forward_keys(true));
        }
        toggle_game_drive();
        assert_eq!(game_drive(), GameDrive::Off);
        reset();
    }

    #[test]
    fn touchpad_frame_rejects_malformed_contact_counts() {
        let contact = TouchpadContact { id: 1, x: 2, y: 3 };
        let frame = TouchpadEvent::frame(9, &[contact], false).expect("valid contact frame");
        assert_eq!(frame.contacts(), Some(&[contact][..]));
        assert!(TouchpadEvent::frame(9, &[], false).is_none());
        assert!(TouchpadEvent::frame(9, &[contact], true).is_none());

        let malformed = TouchpadEvent::Frame {
            stream_id: 9,
            count: (MAX_TOUCHPAD_CONTACTS + 1) as u8,
            contacts: [TouchpadContact::default(); MAX_TOUCHPAD_CONTACTS],
            terminal: false,
        };
        assert!(malformed.contacts().is_none());
        assert_eq!(TouchpadEvent::terminal(9).contacts(), Some(&[][..]));
    }

    #[test]
    fn touchpad_capability_falls_back_without_both_frame_sides() {
        assert!(native_touchpad_pair_available(
            TOUCHPAD_CAP_FRAME_CAPTURE,
            TOUCHPAD_CAP_FRAME_INJECT
        ));
        assert!(!native_touchpad_pair_available(
            TOUCHPAD_CAP_FRAME_CAPTURE,
            0
        ));
        assert!(!native_touchpad_pair_available(
            0,
            TOUCHPAD_CAP_FRAME_INJECT
        ));
    }

    #[test]
    fn game_drive_state_roundtrips() {
        let _g = TEST_LOCK.lock();
        set_game_drive(GameDrive::Off);
        assert_eq!(game_drive(), GameDrive::Off);
        set_game_drive(GameDrive::Driving);
        assert_eq!(game_drive(), GameDrive::Driving);
        set_game_drive(GameDrive::Receiving);
        assert_eq!(game_drive(), GameDrive::Receiving);
        set_game_drive(GameDrive::Off);
    }

    #[test]
    fn toggle_game_drive_receiver_can_stop() {
        let _g = TEST_LOCK.lock();
        reset();
        set_game_drive(GameDrive::Receiving);
        toggle_game_drive();
        assert_eq!(game_drive(), GameDrive::Off);
    }

    #[test]
    fn toggle_game_drive_flips_state() {
        let _g = TEST_LOCK.lock();
        reset();
        set_game_drive(GameDrive::Off);
        toggle_game_drive();
        assert_eq!(game_drive(), GameDrive::Driving);
        toggle_game_drive();
        assert_eq!(game_drive(), GameDrive::Off);
    }

    #[test]
    fn game_drive_remote_events_exist() {
        let a = RemoteEvent::GameDriveStart { epoch: 1 };
        let b = RemoteEvent::GameDriveStop;
        assert_ne!(format!("{a:?}"), format!("{b:?}"));
    }

    #[test]
    fn game_driving_forces_keys_to_peer() {
        let _g = TEST_LOCK.lock();
        reset();
        set_keyboard_target(KeyboardTarget::ForceLocal);
        set_game_drive(GameDrive::Driving);
        assert!(should_forward_keys(false));
        set_game_drive(GameDrive::Off);
        assert!(!should_forward_keys(false));
    }

    #[test]
    fn dispatch_clamps_oversized_mouse_move() {
        use std::sync::Mutex;
        struct Rec(Mutex<(i32, i32)>);
        impl InputInject for Rec {
            fn mouse_move_rel(&self, dx: i32, dy: i32) -> anyhow::Result<()> {
                *self.0.lock().unwrap() = (dx, dy);
                Ok(())
            }
            fn mouse_button(&self, _: Button, _: bool) -> anyhow::Result<()> {
                Ok(())
            }
            fn key(&self, _: KeyCode, _: bool) -> anyhow::Result<()> {
                Ok(())
            }
            fn scroll(&self, _: f32, _: f32) -> anyhow::Result<()> {
                Ok(())
            }
        }
        let r = Rec(Mutex::new((0, 0)));
        r.dispatch(InputEvent::MouseMove { dx: -969, dy: 453 })
            .unwrap();
        assert_eq!(
            *r.0.lock().unwrap(),
            (-MAX_INJECT_DELTA_PX, MAX_INJECT_DELTA_PX)
        );
        r.dispatch(InputEvent::MouseMove { dx: 64, dy: -18 })
            .unwrap();
        assert_eq!(*r.0.lock().unwrap(), (64, -18));
    }

    #[test]
    fn local_activity_newer_routes_local() {
        let _g = TEST_LOCK.lock();
        reset();
        let now = now_ms();
        GLOBAL_ROUTING.peer_activity_at.store(now - 1000, Relaxed);
        GLOBAL_ROUTING.local_mouse_at.store(now - 50, Relaxed);
        assert!(!should_forward_keys(false));
    }

    #[test]
    fn peer_activity_newer_routes_peer() {
        let _g = TEST_LOCK.lock();
        reset();
        let now = now_ms();
        GLOBAL_ROUTING.local_mouse_at.store(now - 1000, Relaxed);
        GLOBAL_ROUTING.peer_activity_at.store(now - 50, Relaxed);
        assert!(should_forward_keys(false));
    }

    #[test]
    fn peer_driving_local_screen_keeps_laptop_keyboard_local() {
        let _g = TEST_LOCK.lock();
        reset();
        let now = now_ms();
        GLOBAL_ROUTING.local_mouse_at.store(now - 1000, Relaxed);
        GLOBAL_ROUTING.peer_activity_at.store(now - 50, Relaxed);
        set_peer_in_remote(true);
        assert!(!route_keystroke(30, true, false));
        assert!(!route_keystroke(30, false, false));
    }

    #[test]
    fn peer_control_handoff_clears_stale_smart_peer_route() {
        let _g = TEST_LOCK.lock();
        reset();
        GLOBAL_ROUTING.last_smart_to_peer.store(true, Relaxed);
        set_peer_in_remote(true);
        set_peer_in_remote(false);
        assert!(!should_forward_keys(false));
    }

    #[test]
    fn click_counts_as_activity() {
        let _g = TEST_LOCK.lock();
        reset();
        let now = now_ms();
        GLOBAL_ROUTING.peer_activity_at.store(now - 1000, Relaxed);
        GLOBAL_ROUTING.local_click_at.store(now - 20, Relaxed);
        assert!(!should_forward_keys(false));
    }

    #[test]
    fn cursor_in_remote_overrides_to_peer() {
        let _g = TEST_LOCK.lock();
        reset();
        let now = now_ms();
        GLOBAL_ROUTING.local_mouse_at.store(now - 5, Relaxed);
        assert!(should_forward_keys(true));
    }

    #[test]
    fn physical_pc_key_follows_its_remote_cursor_during_stale_inbound_overlap() {
        let _g = TEST_LOCK.lock();
        reset();
        set_peer_in_remote(true);
        assert!(route_keystroke(37, true, true));
        assert!(route_keystroke(37, false, true));
    }

    #[test]
    fn both_idle_keeps_sticky_default_local() {
        let _g = TEST_LOCK.lock();
        reset();
        assert!(!should_forward_keys(false));
        GLOBAL_ROUTING.last_smart_to_peer.store(true, Relaxed);
        assert!(should_forward_keys(false));
    }

    #[test]
    fn both_stale_keeps_sticky_not_capped_peer() {
        let _g = TEST_LOCK.lock();
        reset();
        let now = now_ms();
        GLOBAL_ROUTING.last_smart_to_peer.store(false, Relaxed);
        GLOBAL_ROUTING.local_mouse_at.store(now - 70_000, Relaxed);
        GLOBAL_ROUTING.peer_activity_at.store(now - 60_000, Relaxed);
        assert!(!should_forward_keys(false));

        reset();
        GLOBAL_ROUTING.last_smart_to_peer.store(true, Relaxed);
        GLOBAL_ROUTING.local_mouse_at.store(now - 70_000, Relaxed);
        GLOBAL_ROUTING.peer_activity_at.store(now - 60_000, Relaxed);
        assert!(should_forward_keys(false));
    }

    #[test]
    fn manual_targets_ignore_activity() {
        let _g = TEST_LOCK.lock();
        reset();
        let now = now_ms();
        GLOBAL_ROUTING.local_mouse_at.store(now - 5, Relaxed);
        set_keyboard_target(KeyboardTarget::ForcePeer);
        assert!(should_forward_keys(false));
        set_keyboard_target(KeyboardTarget::ForceLocal);
        assert!(!should_forward_keys(true));
        set_keyboard_target(KeyboardTarget::Auto);
        assert!(should_forward_keys(true));
        assert!(!should_forward_keys(false));
    }

    #[test]
    fn held_key_release_follows_the_press() {
        let _g = TEST_LOCK.lock();
        reset();
        let now = now_ms();
        GLOBAL_ROUTING.local_mouse_at.store(now - 5, Relaxed);
        assert!(route_keystroke(30, true, true));
        assert!(route_keystroke(30, false, false));
        assert!(!route_keystroke(31, true, false));
    }

    #[test]
    fn nudge_does_not_claim_keyboard() {
        let _g = TEST_LOCK.lock();
        reset();
        let now = now_ms();
        GLOBAL_ROUTING.motion_run_start.store(now, Relaxed);
        GLOBAL_ROUTING.last_motion_at.store(now, Relaxed);
        bump_local_mouse_activity();
        assert_eq!(GLOBAL_ROUTING.local_mouse_at.load(Relaxed), 0);
    }

    #[test]
    fn sustained_drag_claims_keyboard() {
        let _g = TEST_LOCK.lock();
        reset();
        let now = now_ms();
        GLOBAL_ROUTING.motion_run_start.store(now - 200, Relaxed);
        GLOBAL_ROUTING.last_motion_at.store(now - 10, Relaxed);
        bump_local_mouse_activity();
        assert!(GLOBAL_ROUTING.local_mouse_at.load(Relaxed) > 0);
    }

    #[test]
    fn reset_zeroes_peer_activity() {
        let _g = TEST_LOCK.lock();
        reset();
        GLOBAL_ROUTING.peer_activity_at.store(now_ms(), Relaxed);
        reset_smart_decision();
        assert_eq!(GLOBAL_ROUTING.peer_activity_at.load(Relaxed), 0);
    }

    #[test]
    fn held_state_snapshot_reconciles_lost_edges() {
        let mut injected = ForwardedInputState::default();
        let mut desired = ForwardedInputState::default();
        desired.apply_event(InputEvent::Key {
            code: KeyCode(30),
            down: true,
        });
        desired.apply_event(InputEvent::MouseButton {
            btn: Button::Left,
            down: true,
        });
        let presses = injected.reconciliation_events(&desired);
        assert_eq!(presses.len(), 2);
        for event in presses {
            injected.apply_event(event);
        }
        assert_eq!(injected, desired);
        let released = ForwardedInputState::default();
        let releases = injected.reconciliation_events(&released);
        assert_eq!(releases.len(), 2);
    }

    #[test]
    fn forwarded_snapshot_matches_routing_tracker() {
        let _g = TEST_LOCK.lock();
        reset();
        assert!(route_keystroke(42, true, true));
        assert!(route_mouse_button(Button::Right, true, true));
        let snapshot = forwarded_input_state();
        let events = ForwardedInputState::default().reconciliation_events(&snapshot);
        assert!(events.contains(&InputEvent::Key {
            code: KeyCode(42),
            down: true,
        }));
        assert!(events.contains(&InputEvent::MouseButton {
            btn: Button::Right,
            down: true,
        }));
        reset_smart_decision();
    }

    #[test]
    fn forwarded_snapshot_preserves_normalized_extended_keycode() {
        let _g = TEST_LOCK.lock();
        reset();
        assert!(route_keystroke(125, true, true));
        let snapshot = forwarded_input_state();
        let events = ForwardedInputState::default().reconciliation_events(&snapshot);
        assert!(events.contains(&InputEvent::Key {
            code: KeyCode(125),
            down: true,
        }));
        reset_smart_decision();
    }

    #[test]
    fn local_hardware_takeover_is_immediate_and_one_shot() {
        let _g = TEST_LOCK.lock();
        set_peer_in_remote(true);
        assert!(reclaim_from_peer_hardware());
        assert!(!peer_in_remote());
        assert!(!reclaim_from_peer_hardware());
    }
}
