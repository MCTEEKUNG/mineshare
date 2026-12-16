use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use anyhow::{Context, Result};
use tracing::{debug, info};
use windows::Win32::Foundation::POINT;
use windows::Win32::Foundation::{CloseHandle, MAX_PATH, RECT};
use windows::Win32::System::Threading::{
    AttachThreadInput, GetCurrentThreadId, OpenProcess, PROCESS_NAME_FORMAT,
    PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CURSOR_SHOWING, CURSORINFO, GA_ROOT, GetAncestor, GetClipCursor, GetCursorInfo, GetCursorPos,
    SetCursorPos, SetForegroundWindow, WindowFromPoint,
};
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

use super::*;

pub(super) static GAME_FOREGROUND: AtomicBool = AtomicBool::new(false);

/// Optional keyboard focus assist. Passive cursor travel must never activate
/// a background window or dismiss the user's existing foreground surface.
pub(super) struct FocusHandoff {
    key_pending: AtomicBool,
}

impl FocusHandoff {
    pub(super) const fn new() -> Self {
        Self {
            key_pending: AtomicBool::new(false),
        }
    }

    pub(super) fn arm(&self, enabled: bool) {
        self.key_pending.store(enabled, Ordering::Release);
    }

    pub(super) fn try_begin_key(&self) -> bool {
        self.key_pending.swap(false, Ordering::AcqRel)
    }

    pub(super) fn finish_key(&self, activated: bool) {
        if !activated {
            self.key_pending.store(true, Ordering::Release);
        }
    }
}

pub(super) static REMOTE_FOCUS_HANDOFF: FocusHandoff = FocusHandoff::new();

pub(super) fn focus_point_is_safe(point: (i32, i32), screen_bounds: (i32, i32, i32, i32)) -> bool {
    const EDGE_INSET_PX: i32 = 8;
    let (left, top, right, bottom) = screen_bounds;
    point.0 >= left.saturating_add(EDGE_INSET_PX)
        && point.0 <= right.saturating_sub(EDGE_INSET_PX)
        && point.1 >= top.saturating_add(EDGE_INSET_PX)
        && point.1 <= bottom.saturating_sub(EDGE_INSET_PX)
}

/// Activate the top-level window under the cursor without synthesizing a
/// click. Temporarily joining its input queue makes SetForegroundWindow
/// reliable despite Windows' foreground-stealing restrictions.
pub(super) fn activate_window_under_cursor() -> Result<bool> {
    let mut point = POINT::default();
    unsafe { GetCursorPos(&mut point) }.context("GetCursorPos for focus handoff")?;
    if !focus_point_is_safe((point.x, point.y), bounds()) {
        return Ok(false);
    }
    let child = unsafe { WindowFromPoint(point) };
    if child.0.is_null() {
        return Ok(false);
    }
    let target = unsafe { GetAncestor(child, GA_ROOT) };
    if target.0.is_null() || target == unsafe { GetForegroundWindow() } {
        return Ok(!target.0.is_null());
    }

    let target_thread = unsafe { GetWindowThreadProcessId(target, None) };
    let current_thread = unsafe { GetCurrentThreadId() };
    let attached = target_thread != 0
        && target_thread != current_thread
        && unsafe { AttachThreadInput(current_thread, target_thread, true) }.as_bool();
    let activated = unsafe { SetForegroundWindow(target) }.as_bool();
    if attached {
        let _ = unsafe { AttachThreadInput(current_thread, target_thread, false) };
    }
    Ok(activated || target == unsafe { GetForegroundWindow() })
}

pub(super) fn activate_remote_focus_checkpoint(reason: &'static str) -> bool {
    let started = Instant::now();
    match activate_window_under_cursor() {
        Ok(true) => {
            info!(
                reason,
                elapsed_us = started.elapsed().as_micros() as u64,
                "remote focus activated window under cursor without click"
            );
            true
        }
        Ok(false) => {
            debug!(
                reason,
                elapsed_us = started.elapsed().as_micros() as u64,
                "remote focus handoff found no activatable window"
            );
            false
        }
        Err(error) => {
            debug!(
                %error,
                reason,
                elapsed_us = started.elapsed().as_micros() as u64,
                "remote focus handoff failed"
            );
            false
        }
    }
}

pub(super) fn attempt_remote_key_focus() {
    if !REMOTE_FOCUS_HANDOFF.try_begin_key() {
        return;
    }
    let activated = activate_remote_focus_checkpoint("first-key-checkpoint");
    REMOTE_FOCUS_HANDOFF.finish_key(activated);
}

pub(crate) fn game_foreground() -> bool {
    GAME_FOREGROUND.load(Ordering::Relaxed)
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum TakeControlAction {
    /// Warp the cursor to this screen point (normal desktop edge crossing,
    /// so the peer's `virt_x` model matches the real cursor position).
    Warp(i32, i32),
    /// A cursor-locked game owns the cursor — leave it where it is and only
    /// anchor `LAST_X/Y` here. Warping would start a `SetCursorPos`
    /// tug-of-war with the game's per-frame recenter, flinging a mouse-look
    /// camera (Roblox LockCenter). Injection stays pure-relative.
    Anchor(i32, i32),
}

/// Skip the warp only when a cursor-locked game owns the cursor. The
/// game-drive path no longer relies on this (it never warps), so do NOT
/// anchor for every peer-driven session — desktop crossing needs the warp.
pub(super) fn should_anchor_cursor(game_foreground: bool, _peer_in_remote: bool) -> bool {
    game_foreground
}

/// Pure decision: where the local cursor should go when the peer takes
/// control. Split out so the warp-vs-anchor choice is unit-testable
/// without OS calls.
pub(super) fn take_control_action(
    anchor_in_place: bool,
    side: crate::PeerSide,
    bounds: (i32, i32, i32, i32),
    cur: (i32, i32),
) -> TakeControlAction {
    if anchor_in_place {
        return TakeControlAction::Anchor(cur.0, cur.1);
    }
    let (left, top, right, bottom) = bounds;
    let mid_x = (left + right) / 2;
    let mid_y = (top + bottom) / 2;
    let (x, y) = match side {
        crate::PeerSide::Right => (right, mid_y),
        crate::PeerSide::Left => (left, mid_y),
        crate::PeerSide::Top => (mid_x, top),
        crate::PeerSide::Bottom => (mid_x, bottom),
    };
    TakeControlAction::Warp(x, y)
}

pub fn on_peer_take_control() {
    REMOTE_FOCUS_HANDOFF.arm(crate::auto_focus_on_take_control());
    let mut cur = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut cur);
    }
    let anchor = should_anchor_cursor(game_foreground(), crate::peer_in_remote());
    match take_control_action(anchor, crate::peer_side(), bounds(), (cur.x, cur.y)) {
        TakeControlAction::Warp(x, y) => {
            unsafe {
                let _ = SetCursorPos(x, y);
            }
            // Update the hook's "last seen" so HW-motion auto-release doesn't
            // mis-fire on the first injected motion arriving from the peer.
            LAST_X.store(x, Ordering::Relaxed);
            LAST_Y.store(y, Ordering::Relaxed);
            info!(boundary = ?(x, y), side = ?crate::peer_side(), "warped cursor to peer-facing edge");
        }
        TakeControlAction::Anchor(x, y) => {
            // Cursor-locked / anti-cheat game in foreground: skip the edge
            // warp so we don't fight the game's recenter (camera fling).
            LAST_X.store(x, Ordering::Relaxed);
            LAST_Y.store(y, Ordering::Relaxed);
            info!(at = ?(x, y), "peer take-control: cursor-locked game foreground — skipping edge warp");
        }
    }
    // Crossing only transfers input ownership, not the foreground window.
    // Activating the desktop/background here dismisses floating UI or raises
    // a background application over it. Ordinary keys target the existing
    // foreground; the optional focus assist runs only on an actual key-down.
}

pub(super) const RISKY_GAMES: &[&str] = &[
    // Riot Vanguard
    "VALORANT.exe",
    "VALORANT-Win64-Shipping.exe",
    "LeagueClient.exe",
    "League of Legends.exe",
    // BattlEye
    "FortniteClient-Win64-Shipping.exe",
    "RainbowSix.exe",
    "RainbowSix_Vulkan.exe",
    "TslGame.exe", // PUBG
    "destiny2.exe",
    "ArmaReforger.exe",
    "DayZ_x64.exe",
    "Tarkov.exe",
    "EscapeFromTarkov.exe",
    // Easy Anti-Cheat
    "r5apex.exe", // Apex Legends
    "r5apex_dx12.exe",
    "FFXIV_dx11.exe",
    "RustClient.exe",
    "ELDENRING.exe",
    // Activision RICOCHET
    "cod.exe",
    "ModernWarfare.exe",
    "BlackOpsColdWar.exe",
    // Roblox Hyperion
    "RobloxPlayerBeta.exe",
    // FACEIT / ESEA
    "csgo.exe",
    "cs2.exe",
];

pub(super) fn current_foreground_exe_basename() -> Option<String> {
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.0.is_null() {
            return None;
        }
        let mut pid: u32 = 0;
        let _ = GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 {
            return None;
        }
        let proc = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; MAX_PATH as usize];
        let mut len = buf.len() as u32;
        let res = QueryFullProcessImageNameW(
            proc,
            PROCESS_NAME_FORMAT(0),
            windows::core::PWSTR(buf.as_mut_ptr()),
            &mut len,
        );
        let _ = CloseHandle(proc);
        if res.is_err() {
            return None;
        }
        let path = String::from_utf16_lossy(&buf[..len as usize]);
        std::path::Path::new(&path)
            .file_name()
            .and_then(|s| s.to_str())
            .map(|s| s.to_string())
    }
}

pub(super) fn should_avoid_game_cursor_warp(
    _cursor_hidden: bool,
    cursor_clipped: bool,
    anticheat_match: bool,
    game_drive_off: bool,
) -> bool {
    // Windows commonly hides the pointer while the user types. Treating that
    // transient UI state as a game caused the bridge to toggle its global
    // input lock every time typing began or ended. Cursor confinement and the
    // explicit risky-process list are stronger, stable game signals.
    (cursor_clipped || anticheat_match) && game_drive_off
}

/// Polls advisory and camera-warp state without modifying the manual lock.
pub(super) fn game_detect_thread() {
    let poll_ms = std::time::Duration::from_millis(250);
    loop {
        std::thread::sleep(poll_ms);
        let mut ci = CURSORINFO {
            cbSize: std::mem::size_of::<CURSORINFO>() as u32,
            ..Default::default()
        };
        let cursor_hidden =
            unsafe { GetCursorInfo(&mut ci) }.is_ok() && (ci.flags.0 & CURSOR_SHOWING.0) == 0;

        // Cursor confine: a real fullscreen game's clip rect is a
        // small fraction of the screen (the playable window).
        // Plain Tauri / browser focus can knock a few pixels off
        // the OS default clip and would otherwise false-positive,
        // so require the clip to be meaningfully smaller —
        // < 70% on BOTH axes — before treating it as a game.
        let mut clip = RECT::default();
        let cursor_clipped = unsafe { GetClipCursor(&mut clip) }.is_ok() && {
            let w = SCREEN_W.load(Ordering::Relaxed);
            let h = SCREEN_H.load(Ordering::Relaxed);
            let cw = clip.right - clip.left;
            let ch = clip.bottom - clip.top;
            cw < w * 7 / 10 && ch < h * 7 / 10
        };

        // Foreground process match — independent of cursor state.
        let exe = current_foreground_exe_basename();
        let anticheat_match = exe.as_deref().and_then(|e| {
            RISKY_GAMES
                .iter()
                .find(|r| r.eq_ignore_ascii_case(e))
                .map(|_| e.to_string())
        });
        crate::set_anticheat_warning(anticheat_match.clone());

        let avoid_warp = should_avoid_game_cursor_warp(
            cursor_hidden,
            cursor_clipped,
            anticheat_match.is_some(),
            crate::game_drive() == crate::GameDrive::Off,
        );
        // Publish for `on_peer_take_control`: when a cursor-locked game owns
        // the cursor we must NOT warp it to the edge (camera fling).
        GAME_FOREGROUND.store(avoid_warp, Ordering::Relaxed);
        // Detection only protects against camera warps and supplies a warning.
        // Lock ownership belongs exclusively to the user's hotkey/UI action.
    }
}
