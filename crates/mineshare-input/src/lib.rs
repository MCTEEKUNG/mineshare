//! Cross-platform input capture and injection.
//!
//! Normalized event types are designed to round-trip cleanly between Linux
//! (evdev) and Windows (Raw Input / SendInput). Key codes use the Linux
//! `KEY_*` numbering, which matches PS/2 set-1 scan codes for the common
//! keys — Windows side translates virtual keys to scan codes on the way in
//! and back to virtual keys on the way out.

#[cfg(target_os = "linux")]
pub mod linux;

#[cfg(target_os = "windows")]
pub mod windows;

mod lock_control;
mod peer_state;
mod realtime;
mod routing;
mod settings;
mod types;

pub use lock_control::{
    LockReply, LockRequest, end_peer_control, note_peer_control, receive_lock_reply,
    receive_lock_request, remote_input_locked, set_input_locked, toggle_focused_input_lock,
};
pub(crate) use lock_control::{end_local_control, publish_local_control};

#[cfg(any(target_os = "windows", test))]
pub(crate) use peer_state::reclaim_from_peer_hardware;
pub(crate) use peer_state::{
    PEER_IN_REMOTE, can_enter_remote, fire_remote_event, note_paste_interaction, paste_keys,
    peer_session_ready, request_file_paste, select_peer_edge,
};
pub use peer_state::{
    clear_remote_event_sender, file_paste_interaction, force_local_exit_remote, local_in_remote,
    local_screen_geometry, local_touchpad_capabilities, make_capture, make_inject,
    on_peer_take_control, paste_window, peer_controls_exit, peer_in_remote, peer_side,
    peer_touchpad_capabilities, register_file_paste, remote_text_for_key,
    remote_text_for_received_key, set_peer_edge_selector, set_peer_in_remote, set_peer_screen,
    set_peer_side, set_peer_touchpad_capabilities, set_remote_event_sender, toggle_game_drive,
};

pub use realtime::promote_current_thread_realtime;

#[cfg(target_os = "linux")]
pub(crate) use routing::route_keystroke_with_target;
pub use routing::{
    RoutingState, forwarded_input_state, local_input_age_ms, note_peer_activity,
    reset_smart_decision, route_keystroke, route_mouse_button, should_forward_keys,
};
pub(crate) use routing::{
    bump_local_click, bump_local_mouse_activity, clamp_remote_depth, cursor_focus_is_peer, now_ms,
};

#[cfg(target_os = "linux")]
pub(crate) use settings::bump_inj_events;
pub use settings::{
    HighResTimer, MAX_MOUSE_RATE_FLUSH_US, anticheat_warning, auto_focus_on_take_control,
    current_lock_effect, cycle_keyboard_target, game_drive, high_res_timer_active, invert_scroll_x,
    invert_scroll_y, is_game_driving, is_game_receiving, is_input_locked, keyboard_target,
    keys_forwarded, keys_injected, mouse_rate_stats, mouse_sensitivity, preview_lock_effect,
    relative_mouse_injection_active, scale_delta, set_auto_focus_on_take_control, set_game_drive,
    set_invert_scroll, set_keyboard_target, set_lock_effect, set_mouse_rate_hz,
    set_mouse_sensitivity, set_touchpad_scroll_speed, target_flush_us, touchpad_scroll_speed,
};
pub(crate) use settings::{
    INPUT_LOCKED, LOCK_EFFECT, game_lock_chord, note_key_forwarded_with_code,
    note_key_injected_with_code,
};
#[cfg(target_os = "windows")]
pub(crate) use settings::{bump_fwd_events, set_anticheat_warning};
#[cfg(any(target_os = "windows", test))]
pub(crate) use settings::{flush_deadline, next_flush_slot};

pub use types::{
    Button, ForwardedInputState, GameDrive, InputCapture, InputEvent, InputInject, KeyCode,
    KeyboardTarget, LockAnimation, LockEffect, MAX_INJECT_DELTA_PX, MAX_TOUCHPAD_CONTACTS,
    MouseRateStats, PeerSide, PointerPosition, RECEIVER_EDGE_CAPABILITY, RemoteEvent,
    TOUCHPAD_CAP_ACTION_CAPTURE, TOUCHPAD_CAP_ACTION_INJECT, TOUCHPAD_CAP_FRAME_CAPTURE,
    TOUCHPAD_CAP_FRAME_INJECT, TouchpadAction, TouchpadContact, TouchpadEvent,
    native_touchpad_pair_available,
};
