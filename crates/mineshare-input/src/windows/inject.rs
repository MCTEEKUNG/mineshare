use std::mem;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread;
use std::time::Instant;

use anyhow::{Context, Result};
use enigo::{Button as EButton, Direction, Enigo, Key as EKey, Keyboard, Mouse, Settings};
use parking_lot::Mutex;
use tracing::{debug, info, warn};
use windows::Win32::Foundation::{
    ERROR_ACCESS_DENIED, GetLastError, LPARAM, POINT, WIN32_ERROR, WPARAM,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY,
    KEYEVENTF_KEYUP, KEYEVENTF_SCANCODE, MOUSEEVENTF_ABSOLUTE, MOUSEEVENTF_HWHEEL,
    MOUSEEVENTF_MOVE, MOUSEEVENTF_VIRTUALDESK, MOUSEEVENTF_WHEEL, MOUSEINPUT, SendInput,
    VIRTUAL_KEY,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CURSOR_SHOWING, CURSOR_SUPPRESSED, CURSORINFO, GA_ROOT, GetAncestor, GetCursorInfo,
    GetCursorPos, GetSystemMetrics, MSLLHOOKSTRUCT, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN,
    SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SetCursorPos, WindowFromPoint,
};
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

use crate::{Button, InputEvent, InputInject, KeyCode, TouchpadEvent};

use super::*;

/// Tag tracking which kind of code is held so `release_all_held`
/// knows whether to call enigo's button() or key() to clear it.
#[derive(Hash, PartialEq, Eq, Clone, Copy)]
pub(super) enum HeldKey {
    PasteV,
    MouseBtn(Button),
    Key(u16),
}

pub(super) fn should_inject_owned_edge(
    held: &std::collections::HashSet<HeldKey>,
    edge: HeldKey,
    down: bool,
) -> bool {
    down || held.contains(&edge)
}

pub(super) fn record_owned_release_result(
    held: &mut std::collections::HashSet<HeldKey>,
    edge: HeldKey,
    succeeded: bool,
) {
    if !succeeded {
        held.insert(edge);
    }
}

pub struct EnigoInject {
    inner: Mutex<Enigo>,
    /// Codes the peer has injected `down` without a matching `up`.
    /// Drained on `release_all_held` at session teardown so a
    /// disconnected peer doesn't leave keys logically pressed in
    /// the local OS (typical: WASD held during a network drop).
    held: Mutex<std::collections::HashSet<HeldKey>>,
}

impl EnigoInject {
    pub fn new() -> Result<Self> {
        let inner = Enigo::new(&Settings::default()).context("init enigo")?;
        debug!("enigo inject ready");
        Ok(Self {
            inner: Mutex::new(inner),
            held: Mutex::new(std::collections::HashSet::new()),
        })
    }

    pub(super) fn inject_key(&self, code: KeyCode, down: bool) -> Result<()> {
        if let Some(spec) = key_injection_spec(code) {
            return send_scancode_key_input(spec, down);
        }

        // Keep Enigo as the fallback for uncommon Linux evdev values that
        // do not have a one-byte Windows set-1 scan-code equivalent.
        let vk = scancode_to_vk(code.0);
        let dir = if down {
            Direction::Press
        } else {
            Direction::Release
        };
        self.inner
            .lock()
            .key(EKey::Other(vk as u32), dir)
            .context("enigo key")
    }
}

pub(super) fn is_uipi_win32_error(err: WIN32_ERROR) -> bool {
    err == ERROR_ACCESS_DENIED
}

pub(super) fn is_uipi_hresult(code: windows::core::HRESULT) -> bool {
    code == ERROR_ACCESS_DENIED.to_hresult()
}

pub(super) fn note_uipi_blocked(action: &'static str) {
    static LAST_WARN_MS: AtomicU64 = AtomicU64::new(0);
    let now = crate::now_ms();
    let prev = LAST_WARN_MS.load(Ordering::Relaxed);
    if (prev == 0 || now.saturating_sub(prev) >= 5_000)
        && LAST_WARN_MS
            .compare_exchange(prev, now, Ordering::Relaxed, Ordering::Relaxed)
            .is_ok()
    {
        warn!(
            action,
            "Windows UIPI blocked input into an elevated window; run MineShare as administrator to control Task Manager and other admin windows"
        );
    }
}

pub(super) fn handle_set_cursor_pos_result(
    result: windows::core::Result<()>,
    action: &'static str,
) -> Result<bool> {
    match result {
        Ok(()) => Ok(true),
        Err(err) if is_uipi_hresult(err.code()) => {
            note_uipi_blocked(action);
            Ok(false)
        }
        Err(err) => Err(err).context(action),
    }
}

pub(super) fn handle_send_input_result(
    sent: u32,
    last_error: WIN32_ERROR,
    action: &'static str,
) -> Result<bool> {
    if sent == 1 {
        return Ok(true);
    }
    if is_uipi_win32_error(last_error) {
        note_uipi_blocked(action);
        return Ok(false);
    }
    anyhow::bail!("{action} was rejected (win32 error {})", last_error.0);
}

pub(super) fn send_relative_mouse_input(dx: i32, dy: i32) -> Result<()> {
    let input = INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx,
                dy,
                mouseData: 0,
                dwFlags: MOUSEEVENTF_MOVE,
                time: 0,
                dwExtraInfo: MINESHARE_INPUT_TAG,
            },
        },
    };
    let sent = unsafe { SendInput(&[input], std::mem::size_of::<INPUT>() as i32) };
    let last_error = unsafe { GetLastError() };
    handle_send_input_result(sent, last_error, "SendInput relative mouse move")?;
    Ok(())
}

pub(super) fn move_desktop_cursor_rel(dx: i32, dy: i32) -> Result<()> {
    let mut cursor = POINT::default();
    unsafe { GetCursorPos(&mut cursor) }.context("get desktop cursor position")?;
    let x = cursor.x.saturating_add(dx);
    let y = cursor.y.saturating_add(dy);
    handle_set_cursor_pos_result(unsafe { SetCursorPos(x, y) }, "set desktop cursor position")?;
    Ok(())
}

/// While a button is held the cursor is moved only by real absolute mouse
/// packets (the Win+Shift+S overlay and other pointer-stack surfaces ignore
/// `SetCursorPos` and zero-delta packets). SendInput costs 4-12 ms here, so the
/// input thread only updates this latest-wins target and a helper thread is the
/// single writer that delivers it. One writer means a late packet can never
/// drag the cursor back to a stale position.
pub(super) static DRAG_ACTIVE: AtomicBool = AtomicBool::new(false);
pub(super) static DRAG_TARGET: AtomicU64 = AtomicU64::new(0);
pub(super) static DRAG_SEND: Mutex<()> = Mutex::new(());

pub(super) fn pack_point(x: i32, y: i32) -> u64 {
    (u64::from(x as u32) << 32) | u64::from(y as u32)
}

pub(super) fn unpack_point(v: u64) -> (i32, i32) {
    ((v >> 32) as u32 as i32, v as u32 as i32)
}

pub(super) fn virtual_desktop() -> (i32, i32, i32, i32) {
    let ox = unsafe { GetSystemMetrics(SM_XVIRTUALSCREEN) };
    let oy = unsafe { GetSystemMetrics(SM_YVIRTUALSCREEN) };
    let w = unsafe { GetSystemMetrics(SM_CXVIRTUALSCREEN) }.max(1);
    let h = unsafe { GetSystemMetrics(SM_CYVIRTUALSCREEN) }.max(1);
    (ox, oy, w, h)
}

/// Move the drag target by (dx, dy) and wake the delivery thread.
pub(super) fn drag_cursor_rel(dx: i32, dy: i32) -> Result<()> {
    let (x, y) = if DRAG_ACTIVE.load(Ordering::Acquire) {
        unpack_point(DRAG_TARGET.load(Ordering::Acquire))
    } else {
        let mut cursor = POINT::default();
        unsafe { GetCursorPos(&mut cursor) }.context("get desktop cursor position")?;
        (cursor.x, cursor.y)
    };
    let (ox, oy, w, h) = virtual_desktop();
    let x = x.saturating_add(dx).clamp(ox, ox.saturating_add(w - 1));
    let y = y.saturating_add(dy).clamp(oy, oy.saturating_add(h - 1));
    DRAG_TARGET.store(pack_point(x, y), Ordering::Release);
    DRAG_ACTIVE.store(true, Ordering::Release);
    wake_drag_thread();
    Ok(())
}

/// Leave drag mode. With `flush`, first put the cursor exactly on the target so
/// the following button-up lands where the user stopped.
pub(super) fn end_drag(flush: bool) {
    let _send = DRAG_SEND.lock();
    if DRAG_ACTIVE.swap(false, Ordering::AcqRel) && flush {
        let (x, y) = unpack_point(DRAG_TARGET.load(Ordering::Acquire));
        let _ = send_desktop_mouse_abs(x, y);
    }
}

pub(super) fn wake_drag_thread() {
    static WORKER: OnceLock<(std::sync::Arc<AtomicBool>, thread::Thread)> = OnceLock::new();
    let (pending, thread) = WORKER.get_or_init(|| {
        let pending = std::sync::Arc::new(AtomicBool::new(false));
        let flag = pending.clone();
        let handle = thread::Builder::new()
            .name("mineshare-drag-packet".into())
            .spawn(move || {
                let (mut n, mut sum, mut max, mut window) = (0u64, 0u64, 0u64, Instant::now());
                loop {
                    thread::park();
                    while flag.swap(false, Ordering::AcqRel) {
                        let started = Instant::now();
                        {
                            let _send = DRAG_SEND.lock();
                            if DRAG_ACTIVE.load(Ordering::Acquire) {
                                let (x, y) = unpack_point(DRAG_TARGET.load(Ordering::Acquire));
                                let _ = send_desktop_mouse_abs(x, y);
                            }
                        }
                        let us = started.elapsed().as_micros() as u64;
                        // Each packet walks the machine-wide hook chain (avg 3-5 ms
                        // here); pacing keeps other input from queueing behind it.
                        thread::sleep(std::time::Duration::from_millis(6));
                        n += 1;
                        sum += us;
                        max = max.max(us);
                        if window.elapsed() >= std::time::Duration::from_secs(2) {
                            info!(
                                packets = n,
                                avg_us = sum / n,
                                max_us = max,
                                "drag packet SendInput timing"
                            );
                            (n, sum, max, window) = (0, 0, 0, Instant::now());
                        }
                    }
                }
            })
            .expect("spawn drag packet thread");
        (pending, handle.thread().clone())
    });
    pending.store(true, Ordering::Release);
    thread.unpark();
}

pub(super) fn send_desktop_mouse_abs(x: i32, y: i32) -> Result<()> {
    let (origin_x, origin_y, width, height) = virtual_desktop();
    let x = x.clamp(origin_x, origin_x.saturating_add(width - 1));
    let y = y.clamp(origin_y, origin_y.saturating_add(height - 1));
    let normalize = |value: i32, origin: i32, extent: i32| -> i32 {
        if extent <= 1 {
            0
        } else {
            ((i64::from(value - origin) * 65_535) / i64::from(extent - 1)) as i32
        }
    };
    let input = INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx: normalize(x, origin_x, width),
                dy: normalize(y, origin_y, height),
                mouseData: 0,
                dwFlags: MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK,
                time: 0,
                dwExtraInfo: MINESHARE_INPUT_TAG,
            },
        },
    };
    let sent = unsafe { SendInput(&[input], std::mem::size_of::<INPUT>() as i32) };
    let last_error = unsafe { GetLastError() };
    handle_send_input_result(sent, last_error, "SendInput desktop mouse move")?;
    Ok(())
}

pub(super) fn send_desktop_mouse_move(dx: i32, dy: i32) -> Result<()> {
    let mut cursor = POINT::default();
    unsafe { GetCursorPos(&mut cursor) }.context("get desktop cursor position")?;
    send_desktop_mouse_abs(cursor.x.saturating_add(dx), cursor.y.saturating_add(dy))
}

pub(crate) fn relative_mouse_injection_active() -> bool {
    should_use_true_relative_injection(game_foreground(), crate::game_drive())
}

pub(super) fn should_ignore_synthetic_raw_mouse(
    null_device: bool,
    peer_in_remote: bool,
    relative_injection_active: bool,
) -> bool {
    null_device && peer_in_remote && relative_injection_active
}

pub(super) fn should_use_true_relative_injection(
    game_foreground: bool,
    game_drive: crate::GameDrive,
) -> bool {
    game_foreground || matches!(game_drive, crate::GameDrive::Receiving)
}

pub(super) fn should_emit_mouse_motion_packet(
    game_foreground: bool,
    game_drive: crate::GameDrive,
    mouse_button_held: bool,
    cursor_needs_motion_packet: bool,
) -> bool {
    should_use_true_relative_injection(game_foreground, game_drive)
        || mouse_button_held
        || cursor_needs_motion_packet
}

pub(super) fn desktop_cursor_needs_motion_packet() -> bool {
    let mut info = CURSORINFO {
        cbSize: std::mem::size_of::<CURSORINFO>() as u32,
        ..Default::default()
    };
    // A terminal may hide the pointer without touch/pen suppression (flags=0).
    // Let the foreground app see mouse motion and decide whether to restore it;
    // never force ShowCursor's per-thread count or change foreground ownership.
    unsafe { GetCursorInfo(&mut info) }.is_ok() && cursor_flags_need_motion_packet(info.flags.0)
}

pub(super) fn cursor_flags_need_motion_packet(flags: u32) -> bool {
    flags & CURSOR_SHOWING.0 == 0 || flags & CURSOR_SUPPRESSED.0 != 0
}

pub(super) fn terminal_needs_pointer_notification(flags: u32, class: &str) -> bool {
    flags == 0 && class == "CASCADIA_HOSTING_WINDOW_CLASS"
}

pub(super) fn notify_hidden_terminal_of_peer_motion() {
    use windows::Win32::UI::WindowsAndMessaging::{GetClassNameW, PostMessageW, WM_POINTERUPDATE};
    let mut ci = CURSORINFO {
        cbSize: std::mem::size_of::<CURSORINFO>() as u32,
        ..Default::default()
    };
    if unsafe { GetCursorInfo(&mut ci) }.is_err() || ci.flags.0 != 0 {
        return;
    }
    // Windows Terminal hides via its own ShowCursor count, and restores only
    // on pointer updates or activation, not legacy WM_MOUSEMOVE (IslandWindow::
    // ShowCursorMaybe). Notify its host, not its content/input child: there is
    // no button or activation. Avoid WM_NCPOINTERUPDATE, whose default handling
    // can select a non-client window-resize cursor over terminal content.
    // Source: microsoft/terminal/src/cascadia/WindowsTerminal/IslandWindow.cpp.
    let target = unsafe { GetAncestor(WindowFromPoint(ci.ptScreenPos), GA_ROOT) };
    let mut class = [0u16; 128];
    let len = unsafe { GetClassNameW(target, &mut class) };
    if len <= 0
        || !terminal_needs_pointer_notification(
            ci.flags.0,
            &String::from_utf16_lossy(&class[..len as usize]),
        )
    {
        return;
    }
    // Posting is nonblocking even when Terminal is busy. Do not time-throttle:
    // a key can hide it again immediately after restoration, and a single new
    // mouse movement must still restore it. Only actual hidden peer motion
    // posts a notice; visible motion and idle time never do.
    let point = (ci.ptScreenPos.x as u16 as u32) | ((ci.ptScreenPos.y as u16 as u32) << 16);
    // Pointer ID zero deliberately supplies no client pointer to dispatch;
    // Terminal's host uses only the message kind to balance its hidden state.
    let _ = unsafe {
        PostMessageW(
            Some(target),
            WM_POINTERUPDATE,
            WPARAM(0),
            LPARAM(point as isize),
        )
    };
}

impl InputInject for EnigoInject {
    fn pointer_position(&self) -> Option<crate::PointerPosition> {
        let mut point = POINT::default();
        unsafe { GetCursorPos(&mut point) }.ok()?;
        let (left, top, right, bottom) = bounds();
        Some(crate::PointerPosition {
            x: point.x,
            y: point.y,
            left,
            top,
            right,
            bottom,
        })
    }

    fn warp_pointer(&self, x: i32, y: i32) -> Result<()> {
        end_drag(false);
        if handle_set_cursor_pos_result(unsafe { SetCursorPos(x, y) }, "restore relay cursor")? {
            LAST_X.store(x, Ordering::Relaxed);
            LAST_Y.store(y, Ordering::Relaxed);
        }
        Ok(())
    }

    fn mouse_move_rel(&self, dx: i32, dy: i32) -> Result<()> {
        let game_foreground = game_foreground();
        let game_drive = crate::game_drive();
        let mouse_button_held = self
            .held
            .lock()
            .iter()
            .any(|held| matches!(held, HeldKey::MouseBtn(_)));
        if should_use_true_relative_injection(game_foreground, game_drive) {
            // Pointer-lock games continually recenter the cursor and require
            // true relative mickeys.
            end_drag(false);
            send_relative_mouse_input(dx, dy)?;
        } else if should_emit_mouse_motion_packet(
            game_foreground,
            game_drive,
            mouse_button_held,
            !mouse_button_held && desktop_cursor_needs_motion_packet(),
        ) {
            // Drag-sensitive Windows surfaces (notably the Win+Shift+S
            // snipping overlay) require real mouse-move packets while a
            // button is held. A touch-first desktop (including after boot)
            // also needs a mouse packet to exit CURSOR_SUPPRESSED. Terminals
            // hiding the pointer need motion notification too: SetCursorPos
            // alone changes position without restoring their hidden pointer.
            // Send the requested movement once, without clicks, extra motion,
            // foreground changes, or an unbalanced ShowCursor call.
            if mouse_button_held {
                // SendInput measured 4-12 ms per call while dragging on the
                // affected laptop (machine-wide hook chain), which capped the
                // drag at a sluggish rate. Record the target (<0.1 ms) and let
                // the helper thread deliver real absolute packets to it.
                drag_cursor_rel(dx, dy)?;
            } else {
                end_drag(false);
                send_desktop_mouse_move(dx, dy)?;
            }
            notify_hidden_terminal_of_peer_motion();
        } else {
            // An already-visible desktop deliberately avoids SendInput. Every SendInput
            // call traverses the machine-wide low-level-hook chain; on the
            // affected Laptop that path stalled for 50–180 ms and delayed
            // genuine touchpad events in the same Windows input queue.
            // Direct cursor positioning measured below one millisecond p99
            // and preserves the existing desktop-relative semantics.
            end_drag(false);
            move_desktop_cursor_rel(dx, dy)?;
        }
        Ok(())
    }

    fn mouse_button(&self, btn: Button, down: bool) -> Result<()> {
        if down {
            crate::note_paste_interaction();
        }
        if down {
            // A real click chooses its own target; never override it later.
            REMOTE_FOCUS_HANDOFF.arm(false);
        }
        let b = match btn {
            Button::Left => EButton::Left,
            Button::Right => EButton::Right,
            Button::Middle => EButton::Middle,
            Button::X1 => EButton::Back,
            Button::X2 => EButton::Forward,
        };
        let dir = if down {
            Direction::Press
        } else {
            Direction::Release
        };
        let edge = HeldKey::MouseBtn(btn);
        if !down {
            end_drag(true);
        }
        let mut held = self.held.lock();
        if !should_inject_owned_edge(&held, edge, down) {
            debug!(?btn, "ignored unowned injected mouse-button release");
            return Ok(());
        }
        if let Err(err) = self.inner.lock().button(b, dir) {
            if is_uipi_win32_error(unsafe { GetLastError() }) {
                note_uipi_blocked("enigo button");
                return Ok(());
            }
            return Err(err).context("enigo button");
        }
        if down {
            held.insert(edge);
        } else {
            held.remove(&edge);
        }
        Ok(())
    }

    fn key(&self, code: KeyCode, down: bool) -> Result<()> {
        if down && code.0 != 47 {
            crate::note_paste_interaction();
        }
        let trace_alt_tab = matches!(code.0, 15 | 56 | 100);
        let started = trace_alt_tab.then(Instant::now);
        if down {
            attempt_remote_key_focus();
        }
        let edge = HeldKey::Key(code.0);
        let mut held = self.held.lock();
        if code.0 == 47 {
            if held.contains(&HeldKey::PasteV) {
                if !down {
                    held.remove(&HeldKey::PasteV);
                }
                return Ok(());
            }
            if down
                && !held.contains(&edge)
                && (held.contains(&HeldKey::Key(29)) || held.contains(&HeldKey::Key(97)))
                && !paste_modifier_conflict()
                && crate::request_file_paste()
            {
                held.insert(HeldKey::PasteV);
                return Ok(());
            }
        }
        if !should_inject_owned_edge(&held, edge, down) {
            debug!(scancode = code.0, "ignored unowned injected key release");
            return Ok(());
        }
        self.inject_key(code, down)?;
        if let Some(started) = started {
            info!(
                code = code.0,
                down,
                elapsed_us = started.elapsed().as_micros() as u64,
                "target Alt+Tab injection edge"
            );
        }
        crate::note_key_injected_with_code(code.0, down);
        if down {
            held.insert(edge);
        } else {
            held.remove(&edge);
        }
        Ok(())
    }

    fn release_all_held(&self) -> Result<()> {
        // Serialize cleanup with in-flight SendInput calls so a successful
        // down cannot land between draining the ownership set and releasing
        // it, leaving a modifier stuck after handback.
        let mut held = self.held.lock();
        let drained: Vec<HeldKey> = held.drain().collect();
        let mut released = 0usize;
        for h in drained {
            let res = match h {
                HeldKey::MouseBtn(btn) => {
                    let b = match btn {
                        Button::Left => EButton::Left,
                        Button::Right => EButton::Right,
                        Button::Middle => EButton::Middle,
                        Button::X1 => EButton::Back,
                        Button::X2 => EButton::Forward,
                    };
                    self.inner
                        .lock()
                        .button(b, Direction::Release)
                        .context("enigo button release")
                }
                HeldKey::Key(code) => self.inject_key(KeyCode(code), false),
                HeldKey::PasteV => Ok(()),
            };
            match res {
                Ok(()) => released += 1,
                Err(e) => {
                    record_owned_release_result(&mut held, h, false);
                    warn!(error = %e, "failed to release held key; ownership retained for retry");
                }
            }
        }
        if released > 0 {
            info!(
                count = released,
                "released stale held keys at session end (preventing stuck-key after peer disconnect)"
            );
        }
        drop(held);
        touchpad::release_all()
    }

    fn scroll(&self, dx: f32, dy: f32) -> Result<()> {
        // Precision Touchpads emit partial deltas smaller than one 120-unit
        // wheel notch. Enigo accepts whole notches, so rounding dx/dy here
        // discarded most two-finger frames. Restore the original Windows
        // wheel units and inject without quantising.
        if dy != 0.0 {
            send_wheel_input(dy, false).context("SendInput scroll v")?;
        }
        if dx != 0.0 {
            send_wheel_input(dx, true).context("SendInput scroll h")?;
        }
        Ok(())
    }

    fn touchpad(&self, event: TouchpadEvent) -> Result<()> {
        touchpad::inject(event)
    }

    fn paste_in_window(&self, window: u64) -> Result<()> {
        let _held = self.held.lock();
        if paste_window() == Some(window) && !paste_modifier_conflict() {
            crate::paste_keys(win_key_down(0x11), |code, down| self.inject_key(code, down))?;
        }
        Ok(())
    }
}

pub(super) fn windows_wheel_event(horizontal: bool, delta: f32) -> InputEvent {
    if horizontal {
        let dx = if crate::invert_scroll_x() {
            -delta
        } else {
            delta
        };
        InputEvent::Scroll { dx, dy: 0.0 }
    } else {
        let dy = if crate::invert_scroll_y() {
            -delta
        } else {
            delta
        };
        InputEvent::Scroll { dx: 0.0, dy }
    }
}

pub(super) fn wheel_units(delta: f32) -> i32 {
    if delta.is_finite() {
        (delta * 120.0).round() as i32
    } else {
        0
    }
}

pub(super) fn send_wheel_input(delta: f32, horizontal: bool) -> Result<()> {
    let units = wheel_units(delta);
    if units == 0 {
        return Ok(());
    }
    let input = INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx: 0,
                dy: 0,
                mouseData: units as u32,
                dwFlags: if horizontal {
                    MOUSEEVENTF_HWHEEL
                } else {
                    MOUSEEVENTF_WHEEL
                },
                time: 0,
                dwExtraInfo: MINESHARE_INPUT_TAG,
            },
        },
    };
    let sent = unsafe { SendInput(&[input], std::mem::size_of::<INPUT>() as i32) };
    let last_error = unsafe { GetLastError() };
    handle_send_input_result(sent, last_error, "SendInput wheel event")?;
    Ok(())
}

/// Linux evdev codes for the extended key cluster that do not share values
/// with their Windows PS/2 scan-code equivalents. The table provides the
/// VK fallback for uncommon key injection and normalises capture where the
/// base scan code alone is not sufficient.
pub(super) const EXTENDED_KEY_TABLE: &[(u16, u16)] = &[
    (103, 0x26), // KEY_UP        ↔ VK_UP
    (108, 0x28), // KEY_DOWN      ↔ VK_DOWN
    (105, 0x25), // KEY_LEFT      ↔ VK_LEFT
    (106, 0x27), // KEY_RIGHT     ↔ VK_RIGHT
    (102, 0x24), // KEY_HOME      ↔ VK_HOME
    (107, 0x23), // KEY_END       ↔ VK_END
    (104, 0x21), // KEY_PAGEUP    ↔ VK_PRIOR
    (109, 0x22), // KEY_PAGEDOWN  ↔ VK_NEXT
    (110, 0x2D), // KEY_INSERT    ↔ VK_INSERT
    (111, 0x2E), // KEY_DELETE    ↔ VK_DELETE
    (125, 0x5B), // KEY_LEFTMETA  ↔ VK_LWIN
    (126, 0x5C), // KEY_RIGHTMETA ↔ VK_RWIN
    (99, 0x2C),  // KEY_SYSRQ     ↔ VK_SNAPSHOT (PrintScreen)
];

/// Normalise a Windows hook event to its Linux evdev key code while retaining
/// E0-prefixed keypad and modifier keys. `vkCode` alone cannot distinguish
/// keypad Enter from main Enter, or keypad slash from the main slash key.
pub(super) fn captured_keycode(scan: u16, vk: u16, extended: bool) -> u16 {
    if extended {
        let code = match scan {
            0x1C => Some(96),  // KEY_KPENTER
            0x1D => Some(97),  // KEY_RIGHTCTRL
            0x35 => Some(98),  // KEY_KPSLASH
            0x37 => Some(99),  // KEY_SYSRQ / PrintScreen
            0x38 => Some(100), // KEY_RIGHTALT
            0x45 => Some(69),  // KEY_NUMLOCK
            0x5B => Some(125), // KEY_LEFTMETA
            0x5C => Some(126), // KEY_RIGHTMETA
            0x5D => Some(127), // KEY_COMPOSE / application menu
            _ => None,
        };
        if let Some(code) = code {
            return code;
        }
    }

    EXTENDED_KEY_TABLE
        .iter()
        .find(|&&(_, key_vk)| key_vk == vk)
        .map(|&(evdev, _)| evdev)
        .unwrap_or(scan)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct KeyInjectionSpec {
    pub(super) scan: u16,
    pub(super) extended: bool,
}

/// Return a raw Windows scan-code injection for keys whose Linux evdev code
/// either represents an E0-prefixed key or a keypad key. Sending these as a
/// virtual key through Enigo loses the exact physical key identity on some
/// Windows layouts, notably the logo keys and the keypad cluster.
pub(super) fn key_injection_spec(KeyCode(code): KeyCode) -> Option<KeyInjectionSpec> {
    let (scan, extended) = match code {
        // Linux evdev intentionally retains the original PC/AT set-1 values
        // for the standard keyboard block. Keep those as physical scan-code
        // events instead of converting them to virtual keys. In particular,
        // Windows Shell only recognises Win+Shift+S reliably when all three
        // members of the chord arrive through one physical-key path.
        1..=68 | 70..=83 | 86..=88 => (code, false),
        69 => (0x45, true),  // KEY_NUMLOCK
        96 => (0x1C, true),  // KEY_KPENTER
        97 => (0x1D, true),  // KEY_RIGHTCTRL
        98 => (0x35, true),  // KEY_KPSLASH
        99 => (0x37, true),  // KEY_SYSRQ / PrintScreen
        100 => (0x38, true), // KEY_RIGHTALT
        102 => (0x47, true), // KEY_HOME
        103 => (0x48, true), // KEY_UP
        104 => (0x49, true), // KEY_PAGEUP
        105 => (0x4B, true), // KEY_LEFT
        106 => (0x4D, true), // KEY_RIGHT
        107 => (0x4F, true), // KEY_END
        108 => (0x50, true), // KEY_DOWN
        109 => (0x51, true), // KEY_PAGEDOWN
        110 => (0x52, true), // KEY_INSERT
        111 => (0x53, true), // KEY_DELETE
        125 => (0x5B, true), // KEY_LEFTMETA
        126 => (0x5C, true), // KEY_RIGHTMETA
        127 => (0x5D, true), // KEY_COMPOSE / application menu
        _ => return None,
    };
    Some(KeyInjectionSpec { scan, extended })
}

pub(super) fn send_scancode_key_input(spec: KeyInjectionSpec, down: bool) -> Result<()> {
    let mut flags = KEYEVENTF_SCANCODE;
    if spec.extended {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    if !down {
        flags |= KEYEVENTF_KEYUP;
    }
    let input = INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VIRTUAL_KEY(0),
                wScan: spec.scan,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: MINESHARE_INPUT_TAG,
            },
        },
    };
    let sent = unsafe { SendInput(&[input], std::mem::size_of::<INPUT>() as i32) };
    let last_error = unsafe { GetLastError() };
    handle_send_input_result(sent, last_error, "SendInput keyboard event")?;
    Ok(())
}

/// Linux evdev KeyCode → Windows Virtual Key.
/// For common keys the PS/2 scan-code number equals the evdev number,
/// so `MapVirtualKeyW(scan, MAPVK_VSC_TO_VK_EX)` handles them. Used as a
/// fallback only for uncommon evdev values without a direct scan-code spec.
pub(super) fn scancode_to_vk(scan: u16) -> u16 {
    if let Some(&(_, vk)) = EXTENDED_KEY_TABLE.iter().find(|&&(evdev, _)| evdev == scan) {
        return vk;
    }
    use windows::Win32::UI::Input::KeyboardAndMouse::{MAPVK_VSC_TO_VK_EX, MapVirtualKeyW};
    unsafe {
        let vk = MapVirtualKeyW(scan as u32, MAPVK_VSC_TO_VK_EX);
        if vk == 0 { scan } else { (vk & 0xFFFF) as u16 }
    }
}

const _: usize = mem::size_of::<MSLLHOOKSTRUCT>();

pub(crate) fn remote_text_for_key(code: KeyCode) -> Option<String> {
    text_for_key(code, None)
}

pub(crate) fn remote_text_for_received_key(
    code: KeyCode,
    held: &crate::ForwardedInputState,
) -> Option<String> {
    text_for_key(code, Some(held))
}

pub(super) fn text_for_key(
    code: KeyCode,
    received: Option<&crate::ForwardedInputState>,
) -> Option<String> {
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        GetAsyncKeyState, GetKeyState, GetKeyboardLayout, ToUnicodeEx,
    };
    // Navigation/control keys retain physical semantics. Printable keys use
    // the foreground application's layout, including Thai and dead keys.
    if matches!(code.0, 1 | 14 | 15 | 28 | 29 | 42 | 54 | 56 | 58..=83 | 96..=126) {
        return None;
    }
    unsafe {
        let mut state = [0u8; 256];
        for (vk, value) in state.iter_mut().enumerate() {
            if received.is_none() && GetAsyncKeyState(vk as i32) < 0 {
                *value = 0x80;
            }
        }
        if let Some(held) = received {
            for scan in 0..1024u16 {
                if held.key_is_down(scan) {
                    let vk = scancode_to_vk(scan) as usize;
                    if vk < state.len() {
                        state[vk] = 0x80;
                    }
                }
            }
            state[0x10] = if held.key_is_down(42) || held.key_is_down(54) {
                0x80
            } else {
                0
            };
            state[0x11] = if held.key_is_down(29) || held.key_is_down(97) {
                0x80
            } else {
                0
            };
            state[0x12] = if held.key_is_down(56) || held.key_is_down(100) {
                0x80
            } else {
                0
            };
        }
        if state[0x12] & 0x80 != 0
            || state[0x11] & 0x80 != 0
            || state[0x5b] & 0x80 != 0
            || state[0x5c] & 0x80 != 0
        {
            return None;
        }
        state[0x14] |= (GetKeyState(0x14) & 1) as u8;
        let foreground = GetForegroundWindow();
        let thread = GetWindowThreadProcessId(foreground, None);
        let layout = GetKeyboardLayout(thread);
        let vk = scancode_to_vk(code.0);
        let mut buffer = [0u16; 8];
        let count = ToUnicodeEx(
            vk as u32,
            code.0 as u32,
            &state,
            &mut buffer,
            0,
            Some(layout),
        );
        if count > 0 {
            Some(String::from_utf16_lossy(
                &buffer[..(count as usize).min(buffer.len())],
            ))
        } else if count < 0 {
            Some(String::new())
        } else {
            None
        }
    }
}
