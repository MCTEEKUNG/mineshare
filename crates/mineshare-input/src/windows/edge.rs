use std::sync::atomic::Ordering;

use tracing::{debug, info};
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetSystemMetrics, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN,
    SetCursorPos, ShowCursor,
};

use super::*;

pub fn local_screen_geometry() -> (u32, u32) {
    static INIT: std::sync::Once = std::sync::Once::new();
    INIT.call_once(|| unsafe {
        // Idempotent — failures here just mean DPI awareness is already
        // set. Calling before HookCapture::start() lets a `--no-capture`
        // daemon still report DPI-aware physical pixels.
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    });
    // Virtual screen — the smallest rectangle that contains every
    // connected monitor. On a 2-monitor side-by-side setup this is
    // (combined-width, max-height), and the origin can be negative
    // if the secondary monitor is to the left of the primary.
    let ox = unsafe { GetSystemMetrics(SM_XVIRTUALSCREEN) };
    let oy = unsafe { GetSystemMetrics(SM_YVIRTUALSCREEN) };
    let w = unsafe { GetSystemMetrics(SM_CXVIRTUALSCREEN).max(1) as u32 };
    let h = unsafe { GetSystemMetrics(SM_CYVIRTUALSCREEN).max(1) as u32 };
    ORIGIN_X.store(ox, Ordering::Relaxed);
    ORIGIN_Y.store(oy, Ordering::Relaxed);
    SCREEN_W.store(w as i32, Ordering::Relaxed);
    SCREEN_H.store(h as i32, Ordering::Relaxed);
    (w, h)
}

pub fn set_peer_screen(w: u32, h: u32) {
    PEER_W.store(w.max(1) as i32, Ordering::Relaxed);
    PEER_H.store(h.max(1) as i32, Ordering::Relaxed);
    info!(peer_w = w, peer_h = h, "peer screen geometry stored");
}

pub(super) fn anchor() -> (i32, i32) {
    // Centre of the virtual desktop, not just primary monitor.
    let ox = ORIGIN_X.load(Ordering::Relaxed);
    let oy = ORIGIN_Y.load(Ordering::Relaxed);
    let w = SCREEN_W.load(Ordering::Relaxed);
    let h = SCREEN_H.load(Ordering::Relaxed);
    (ox + w / 2, oy + h / 2)
}

/// Outer boundary edges of the virtual desktop, in
/// SetCursorPos / WH_MOUSE_LL coordinates.
pub(super) fn bounds() -> (i32, i32, i32, i32) {
    let ox = ORIGIN_X.load(Ordering::Relaxed);
    let oy = ORIGIN_Y.load(Ordering::Relaxed);
    let w = SCREEN_W.load(Ordering::Relaxed);
    let h = SCREEN_H.load(Ordering::Relaxed);
    (ox, oy, ox + w - 1, oy + h - 1) // (left, top, right, bottom)
}

pub(super) fn set_touchpad_gesture_capture(active: bool) {
    touchpad::set_capture_active(active);
}

pub(super) fn hide_source_cursor() {
    if REMOTE_CURSOR_HIDE_CALLS.load(Ordering::Acquire) != 0 {
        return;
    }
    let mut calls = 0;
    while calls < 32 {
        let display_count = unsafe { ShowCursor(false) };
        calls += 1;
        if display_count < 0 {
            break;
        }
    }
    REMOTE_CURSOR_HIDE_CALLS.store(calls, Ordering::Release);
}

pub(super) fn restore_source_cursor() {
    let calls = REMOTE_CURSOR_HIDE_CALLS.swap(0, Ordering::AcqRel);
    for _ in 0..calls {
        unsafe {
            ShowCursor(true);
        }
    }
}

pub fn touchpad_capabilities() -> u32 {
    touchpad::capabilities()
}

pub(super) fn enter_remote(entry_lateral: i32) {
    // Refuse if the peer signalled it's already driving Remote — otherwise
    // both ends forward each other's HW input simultaneously and we end
    // up with cursors fighting on both screens.
    if !crate::can_enter_remote() {
        debug!("enter_remote refused — peer unavailable or already driving");
        return;
    }
    let (ax, ay) = anchor();
    VIRT_X.store(0, Ordering::Relaxed);
    VIRT_Y.store(entry_lateral, Ordering::Relaxed);
    unsafe {
        let _ = SetCursorPos(ax, ay);
    }
    LAST_X.store(ax, Ordering::Relaxed);
    LAST_Y.store(ay, Ordering::Relaxed);
    crate::publish_local_control(false, || CURSOR_MODE.store(MODE_REMOTE, Ordering::Release));
    request_keyboard_hook_refresh();
    touchpad::set_capture_anchor(ax, ay);
    set_touchpad_gesture_capture(true);
    // `force_exit_remote()` may have raced `set_touchpad_gesture_capture(true)`.
    // Only hide the source cursor if we still own Remote mode; otherwise undo
    // the touchpad capture claim and leave the local cursor visible.
    if CURSOR_MODE.load(Ordering::Acquire) != MODE_REMOTE {
        set_touchpad_gesture_capture(false);
        restore_source_cursor();
        wake_motion_flush_watchdog();
        debug!("enter_remote aborted — exited before cursor hide completed");
        return;
    }
    hide_source_cursor();
    wake_motion_flush_watchdog();
    info!(
        entry_lateral,
        anchor = ?(ax, ay),
        source_cursor_hide_calls = REMOTE_CURSOR_HIDE_CALLS.load(Ordering::Acquire),
        "cursor → remote"
    );
    // Teardown may have raced the native cursor/foreground calls above.
    if CURSOR_MODE.load(Ordering::Acquire) == MODE_REMOTE
        && (!crate::peer_session_ready() || crate::is_input_locked())
    {
        force_exit_remote();
    }
}

pub(super) fn local_restore_position_with_inset(
    side: crate::PeerSide,
    (left, top, right, bottom): (i32, i32, i32, i32),
    restore_lateral: i32,
    inset: i32,
) -> (i32, i32) {
    let max_x = (right - left).max(0) / 2;
    let max_y = (bottom - top).max(0) / 2;
    match side {
        crate::PeerSide::Right => (
            right - inset.clamp(1, max_x.max(1)),
            restore_lateral.clamp(top, bottom),
        ),
        crate::PeerSide::Left => (
            left + inset.clamp(1, max_x.max(1)),
            restore_lateral.clamp(top, bottom),
        ),
        crate::PeerSide::Top => (
            restore_lateral.clamp(left, right),
            top + inset.clamp(1, max_y.max(1)),
        ),
        crate::PeerSide::Bottom => (
            restore_lateral.clamp(left, right),
            bottom - inset.clamp(1, max_y.max(1)),
        ),
    }
}

#[cfg(test)]
pub(super) fn local_restore_position(
    side: crate::PeerSide,
    bounds: (i32, i32, i32, i32),
    restore_lateral: i32,
) -> (i32, i32) {
    // Restore one pixel inside the edge that faces the peer
    // (per the configured layout). User came back across that
    // edge to leave Remote. The inset re-arms edge detection even when a
    // fullscreen surface hides the cursor: the next outward hardware report
    // can still produce an inside→edge transition instead of a dead 0→0.
    local_restore_position_with_inset(side, bounds, restore_lateral, 1)
}

fn exit_remote_with_inset(restore_lateral: i32, inset: i32) {
    let (restore_x, restore_y) =
        local_restore_position_with_inset(crate::peer_side(), bounds(), restore_lateral, inset);
    unsafe {
        let _ = SetCursorPos(restore_x, restore_y);
    }
    LAST_X.store(restore_x, Ordering::Relaxed);
    LAST_Y.store(restore_y, Ordering::Relaxed);
    CURSOR_MODE.store(MODE_LOCAL, Ordering::Release);
    set_touchpad_gesture_capture(false);
    restore_source_cursor();
    wake_motion_flush_watchdog();
    info!(restore = ?(restore_x, restore_y), inset, "cursor → local");
    crate::end_local_control();
    crate::fire_remote_event(crate::RemoteEvent::Exited);
}

pub(super) fn exit_remote(restore_lateral: i32) {
    exit_remote_with_inset(restore_lateral, 1);
}

pub(super) fn crossed_peer_edge(
    side: crate::PeerSide,
    bounds: (i32, i32, i32, i32),
    previous: (i32, i32),
    current: (i32, i32),
) -> bool {
    let (left, top, right, bottom) = bounds;
    let (last_x, last_y) = previous;
    let (x, y) = current;
    last_x != i32::MIN
        && match side {
            crate::PeerSide::Right => last_x < right && x >= right,
            crate::PeerSide::Left => last_x > left && x <= left,
            crate::PeerSide::Top => last_y > top && y <= top,
            crate::PeerSide::Bottom => last_y < bottom && y >= bottom,
        }
}

/// Handle genuine local motion outside the latency-critical low-level hook.
///
/// Raw Input calls this only after Windows has released the original input
/// event. The hook calls it solely as a fallback when Raw Input registration
/// is unavailable.
pub(super) fn process_local_mouse_motion(x: i32, y: i32, track_activity: bool) {
    if track_activity {
        crate::bump_local_mouse_activity();
    }

    let last_x = LAST_X.load(Ordering::Relaxed);
    let last_y = LAST_Y.load(Ordering::Relaxed);
    if crate::peer_in_remote()
        && last_x != i32::MIN
        && (x - last_x).abs() + (y - last_y).abs() > 5
        && crate::reclaim_from_peer_hardware()
    {
        crate::fire_remote_event(crate::RemoteEvent::RequestPeerExit);
    }

    LAST_X.store(x, Ordering::Relaxed);
    LAST_Y.store(y, Ordering::Relaxed);

    let crossed = [
        crate::PeerSide::Left,
        crate::PeerSide::Right,
        crate::PeerSide::Top,
        crate::PeerSide::Bottom,
    ]
    .into_iter()
    .find(|side| crossed_peer_edge(*side, bounds(), (last_x, last_y), (x, y)));
    if crossed.is_some_and(crate::select_peer_edge)
        && !crate::is_input_locked()
        && crate::game_drive() == crate::GameDrive::Off
    {
        let entry_lateral = match crate::peer_side() {
            crate::PeerSide::Right | crate::PeerSide::Left => y,
            crate::PeerSide::Top | crate::PeerSide::Bottom => x,
        };
        enter_remote(entry_lateral);
    }
}

pub fn local_in_remote() -> bool {
    CURSOR_MODE.load(Ordering::Acquire) == MODE_REMOTE
}

pub(crate) fn reset_forwarded_keyboard_latches() {
    touchpad::reset_forwarded_keyboard_latches();
}

pub(super) const FORCED_EXIT_EDGE_INSET_PX: i32 = 24;

pub fn force_exit_remote() {
    if CURSOR_MODE.load(Ordering::Acquire) == MODE_REMOTE {
        let (left, top, right, bottom) = bounds();
        let restore_lateral = match crate::peer_side() {
            crate::PeerSide::Right | crate::PeerSide::Left => (top + bottom) / 2,
            crate::PeerSide::Top | crate::PeerSide::Bottom => (left + right) / 2,
        };
        info!("force_exit_remote — peer asked us to release");
        exit_remote_with_inset(restore_lateral, FORCED_EXIT_EDGE_INSET_PX);
    }
}
