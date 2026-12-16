//! Windows input via low-level hooks (capture) and enigo (inject).
//!
//! M2 layer adds **edge-triggered cursor handover**: when the cursor reaches
//! the right edge of the local screen we enter a "remote" mode where
//!  * the local cursor is warped to a centre anchor every event so subsequent
//!    HW motion keeps producing fresh deltas (the WH_MOUSE_LL hook needs
//!    cursor position changes to fire);
//!  * captured deltas, button events, and keystrokes are forwarded to the
//!    peer instead of being processed locally;
//!  * a virtual `(virt_x, virt_y)` cursor position is tracked in remote
//!    space — when `virt_x` falls below zero we hand control back and the
//!    real Windows cursor is restored at the right edge.
//!
//! `SetCursorPos` does not trigger `WH_MOUSE_LL` (only HW interrupts do), so
//! the warp is invisible to the hook.

use std::sync::OnceLock;
#[cfg(test)]
use std::sync::atomic::AtomicI64;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU8, AtomicU32, AtomicU64, Ordering};
use std::thread;
use std::time::Instant;

use anyhow::{Context, Result};
use parking_lot::Mutex;
use tracing::{info, warn};
use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, GetMessageW, HC_ACTION, KBDLLHOOKSTRUCT, MSG,
    PostThreadMessageW, SetWindowsHookExW, TranslateMessage, UnhookWindowsHookEx, WH_KEYBOARD_LL,
    WM_APP,
};

use crate::{InputEvent, KeyCode};

mod keyboard_worker;
pub(crate) mod lock_feedback;
mod touchpad;

pub use keyboard_worker::{enable_gui_keyboard_worker, run_keyboard_worker_if_requested};

mod edge;
mod focus;
mod hooks;
mod inject;
mod motion;
mod raw_input;
#[cfg(test)]
mod tests;

use edge::*;
use focus::*;
pub use hooks::HookCapture;
use hooks::*;
pub use inject::EnigoInject;
use inject::*;
use motion::*;
use raw_input::*;

pub(super) use edge::reset_forwarded_keyboard_latches;
pub use edge::{
    force_exit_remote, local_in_remote, local_screen_geometry, set_peer_screen,
    touchpad_capabilities,
};
pub(crate) use focus::game_foreground;
pub use focus::on_peer_take_control;
pub(super) use hooks::{paste_window, route_touchpad_capture_key};
pub(crate) use inject::relative_mouse_injection_active;
pub(super) use inject::{remote_text_for_key, remote_text_for_received_key};
pub(crate) use motion::{begin_high_res_timer, end_high_res_timer};

pub(super) const MODE_LOCAL: u8 = 0;
pub(super) const MODE_REMOTE: u8 = 1;

/// True when the capture path should forward + pin motion to the peer:
/// either the cursor has crossed into Remote mode, or Game Drive is
/// actively driving the peer (which forwards continuously without ever
/// entering the cursor-crossing state machine).
pub(super) fn forwarding_active() -> bool {
    CURSOR_MODE.load(Ordering::Acquire) == MODE_REMOTE || super::is_game_driving()
}

type EventSink = std::sync::Arc<dyn Fn(InputEvent) + Send + Sync + 'static>;
pub(super) static EVENT_SINK: OnceLock<Mutex<Option<EventSink>>> = OnceLock::new();
/// The isolated keyboard dispatch thread owns the low-level hook. Each remote
/// focus handoff asks that thread to replace its hook because Windows can
/// silently remove a timed-out hook while leaving the old handle looking valid.
pub(super) static KEYBOARD_HOOK_THREAD_ID: AtomicU32 = AtomicU32::new(0);
pub(super) const WM_REFRESH_KEYBOARD_HOOK: u32 = WM_APP + 0x32;
pub(super) static LAST_X: AtomicI32 = AtomicI32::new(i32::MIN);
pub(super) static LAST_Y: AtomicI32 = AtomicI32::new(i32::MIN);
pub(super) static CURSOR_MODE: AtomicU8 = AtomicU8::new(MODE_LOCAL);
/// Number of `ShowCursor(false)` calls made while entering Remote mode.
/// Restoring the exact same count keeps Windows' display counter balanced.
pub(super) static REMOTE_CURSOR_HIDE_CALLS: AtomicI32 = AtomicI32::new(0);
/// Virtual desktop bounding rectangle. On a single-monitor setup
/// this matches `SM_CXSCREEN` / `SM_CYSCREEN`; with multiple
/// monitors it widens to span every connected display.
/// (Stage 9 — was previously primary-monitor only.)
pub(super) static SCREEN_W: AtomicI32 = AtomicI32::new(1920);
pub(super) static SCREEN_H: AtomicI32 = AtomicI32::new(1080);
/// Top-left of the virtual screen in Windows-screen coordinates.
/// Non-zero when a secondary monitor sits above or to the left of
/// the primary; required because `WH_MOUSE_LL` and `SetCursorPos`
/// both work in this coordinate space and a hard-coded "0,0" left
/// edge becomes wrong as soon as the user adds a left-side monitor.
pub(super) static ORIGIN_X: AtomicI32 = AtomicI32::new(0);
pub(super) static ORIGIN_Y: AtomicI32 = AtomicI32::new(0);
/// Approximate peer screen width — used to clamp `VIRT_X` so that pushing
/// past the peer's right edge stops accumulating instead of letting the
/// virtual cursor race off into infinity (which makes it impossible to
/// drag back to negative virt_x and exit Remote mode).
///
/// 1920 is a sensible default until M2 Slice 2 negotiates the real width
/// over the encrypted control channel.
pub(super) static PEER_W: AtomicI32 = AtomicI32::new(1920);
pub(super) static PEER_H: AtomicI32 = AtomicI32::new(1080);
pub(super) static VIRT_X: AtomicI32 = AtomicI32::new(0);
pub(super) static VIRT_Y: AtomicI32 = AtomicI32::new(0);

/// Sub-pixel residue for the Stage 10 sensitivity multiplier.
/// `f32` bits packed into `AtomicU32` — the WH_MOUSE_LL hook is
/// effectively single-threaded but using atomics keeps the
/// pattern uniform with the rest of this file.
pub(super) static SENS_RESIDUE_X: AtomicU32 = AtomicU32::new(0);
pub(super) static SENS_RESIDUE_Y: AtomicU32 = AtomicU32::new(0);

/// Hysteresis buffer in pixels at the left edge of the peer screen. The
/// user has to drag this much further left than virt_x = 0 before we hand
/// control back to the local desktop. Without it, any tiny leftward jitter
/// (or natural left-tracking inside the peer screen) bounces the cursor
/// back out of Remote mode immediately.
pub(super) const EXIT_BUFFER_PX: i32 = 100;

// Modifier-key tracking (PS/2 set-1 scan codes — left/right both produce
// the same scancode here, so we ignore the LLKHF_EXTENDED bit).
pub(super) const SCAN_CTRL: u32 = 0x1D;
pub(super) const SCAN_ALT: u32 = 0x38;
/// Hotkey: Ctrl+Alt+R forces exit_remote regardless of cursor position.
/// Useful when remote-mode gets stuck (e.g. peer disconnected mid-session).
pub(super) const SCAN_HOTKEY: u32 = 0x13; // R
/// Hotkey: Ctrl+Shift+L toggles game-mode lock — pins all input to
/// this PC so accidental edge crosses during fullscreen gameplay
/// don't yank focus.
pub(super) const SCAN_HOTKEY_LOCK: u32 = 0x26; // L
pub(super) static LOCK_HOTKEY_HELD: AtomicBool = AtomicBool::new(false);
/// Hotkey: Ctrl+Alt+K cycles the keyboard target through
/// Auto → ForcePeer → ForceLocal → Auto. Lets the user pin
/// keys to the peer (or back to local) without moving the mouse
/// cursor — useful for "leave mouse here, type over there"
/// workflows.
pub(super) const SCAN_HOTKEY_KB: u32 = 0x25; // K
/// Hotkey: Ctrl+Alt+G toggles Game Drive — drive the peer's game with
/// pure-relative mouse + keyboard (no cursor-crossing, warp, or game-lock).
pub(super) const SCAN_G: u32 = 0x22; // G (set-1 make code)

pub(super) static MOD_CTRL: AtomicBool = AtomicBool::new(false);
pub(super) static MOD_ALT: AtomicBool = AtomicBool::new(false);
pub(super) static MOD_SHIFT_LEFT: AtomicBool = AtomicBool::new(false);
pub(super) static MOD_SHIFT_RIGHT: AtomicBool = AtomicBool::new(false);

/// Set to `true` once `WM_INPUT` raw-mouse registration succeeds in
/// `hook_thread`.  When true, `low_mouse_hook` skips motion forwarding
/// (motion comes via `handle_raw_input` instead — raw pre-acceleration
/// hardware mickeys, identical to what the Linux evdev path forwards,
/// giving 1:1 mouse feel regardless of whether the peer is Linux or
/// Windows).
///
/// If registration fails (no GUI session, sandboxed environment) we fall
/// back to the old WH_MOUSE_LL screen-space delta path.
pub(super) static USING_RAW_INPUT: AtomicBool = AtomicBool::new(false);

/// Timestamp (`super::now_ms`) of the most recent raw input motion event
/// received via `WM_INPUT`.  The hook fallback uses this as a liveness
/// check — if registration succeeded but no WM_INPUT actually arrives
/// (some Windows builds / message-only-window quirks silently drop the
/// delivery), the hook path takes over so the cursor still moves on the
/// peer.  300ms window picks up >3 ticks of a 125 Hz mouse.
pub(super) static LAST_RAW_INPUT_MS: AtomicU64 = AtomicU64::new(0);
pub(super) const RAW_INPUT_STALE_MS: u64 = 300;

// --- Motion coalescing -----------------------------------------------------
//
// Raw input on Windows can fire at the mouse's polling rate (often 1000 Hz on
// gaming mice). Forwarding one UDP packet per event saturates the peer's
// receive-and-inject loop — each `Enigo::move_mouse` holds a mutex and
// serialises through a single tokio task — so we coalesce: accumulate dx/dy
// into `PENDING_*` and dispatch one combined delta per flush window.
//
// The window is a fidelity-vs-load tradeoff. The original 8 ms (~125 Hz) was
// fine for desktop cursor work but downsampled a 1000 Hz gaming mouse into
// choppy lumps that feel "wrong" / uncontrollable inside GAMES on the
// receiver — the game reads motion (via Raw Input) as a stream of coarse
// 125 Hz jumps instead of smooth high-rate deltas. The window is now a
// runtime value (`super::target_flush_us()`, default 2 ms = 500 Hz) driven
// by the user's mouse-rate setting, so it is tunable 60..=1000 Hz from the
// GUI instead of being a compile-time constant. Forwarding only happens
// while CURSOR_MODE == REMOTE, so this rate applies only when actively
// driving the peer — never during idle local desktop use.
