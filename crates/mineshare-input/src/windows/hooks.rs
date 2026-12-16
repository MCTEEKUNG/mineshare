use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::thread;

use anyhow::{Context, Result};
use parking_lot::Mutex;
use tracing::{debug, info, warn};
use windows::Win32::Foundation::HWND;
use windows::Win32::Foundation::{LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::Threading::{
    GetCurrentThread, GetCurrentThreadId, SetThreadPriority, THREAD_PRIORITY_HIGHEST,
};
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext,
};
use windows::Win32::UI::Input::{
    HRAWINPUT, RAWINPUTDEVICE, RIDEV_INPUTSINK, RegisterRawInputDevices,
};
use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DefWindowProcW, DispatchMessageW, GetCursorPos, GetMessageW, GetSystemMetrics,
    HC_ACTION, KBDLLHOOKSTRUCT, MSG, MSLLHOOKSTRUCT, PostThreadMessageW, SM_CXVIRTUALSCREEN,
    SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SetCursorPos, SetWindowsHookExW,
    TranslateMessage, UnhookWindowsHookEx, WH_KEYBOARD_LL, WH_MOUSE_LL, WM_INPUT, WM_KEYDOWN,
    WM_KEYUP, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDOWN, WM_MBUTTONUP, WM_MOUSEHWHEEL,
    WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_RBUTTONDOWN, WM_RBUTTONUP, WM_SYSKEYDOWN, WM_SYSKEYUP,
    WM_XBUTTONDOWN, WM_XBUTTONUP,
};

use crate::{Button, InputCapture, InputEvent, KeyCode};

use super::*;

pub struct HookCapture {
    started: bool,
}

impl HookCapture {
    pub fn new() -> Result<Self> {
        Ok(Self { started: false })
    }
}

impl InputCapture for HookCapture {
    fn start(
        &mut self,
        sink: std::sync::Arc<dyn Fn(InputEvent) + Send + Sync + 'static>,
    ) -> Result<()> {
        if self.started {
            return Ok(());
        }
        self.started = true;

        // Make this process per-monitor-DPI-aware **before** querying
        // screen geometry. Without it, GetSystemMetrics returns logical
        // (DPI-virtualised) pixels while WH_MOUSE_LL delivers physical
        // pixels — a 200% scale display then reports cursor coords up to
        // 2× our screen-width assumption, producing dx values of 2000+
        // that warp Ubuntu's cursor straight to the right edge.
        unsafe {
            // Best-effort: a process can only set this once, so failure
            // here usually just means a previous setter already ran.
            let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        }

        // Probe virtual-screen geometry (Stage 9) — bounding rect
        // around every connected monitor. Hot-plug isn't tracked
        // yet; users with monitors that come and go after launch
        // need to restart the daemon. Static probe at startup is
        // fine for the 99% case.
        let ox = unsafe { GetSystemMetrics(SM_XVIRTUALSCREEN) };
        let oy = unsafe { GetSystemMetrics(SM_YVIRTUALSCREEN) };
        let w = unsafe { GetSystemMetrics(SM_CXVIRTUALSCREEN) };
        let h = unsafe { GetSystemMetrics(SM_CYVIRTUALSCREEN) };
        if w > 0 && h > 0 {
            ORIGIN_X.store(ox, Ordering::Relaxed);
            ORIGIN_Y.store(oy, Ordering::Relaxed);
            SCREEN_W.store(w, Ordering::Relaxed);
            SCREEN_H.store(h, Ordering::Relaxed);
            info!(origin = ?(ox, oy), width = w, height = h, "virtual screen geometry");
        } else {
            warn!("GetSystemMetrics returned 0 for virtual screen — falling back to 1920x1080");
        }

        let cell = EVENT_SINK.get_or_init(|| Mutex::new(None));
        *cell.lock() = Some(sink);

        launch_isolated_hook_workers(
            || unsafe { mouse_hook_thread() },
            keyboard_worker::capture_or_fallback,
        )
        .context("spawn isolated Windows hook threads")?;

        if let Err(e) = launch_touchpad_capture_worker(|| {
            if let Err(e) = touchpad::run_capture_loop() {
                warn!(error = %e, "native Precision Touchpad capture unavailable");
            }
        }) {
            warn!(error = %e, "failed to launch native touchpad capture worker");
        }

        // 8ms motion coalescer: batches raw input + hook fallback events
        // into one MouseMove every ~8ms so the peer's inject loop isn't
        // overwhelmed by a 1000 Hz mouse. Same pattern as linux.rs.
        start_motion_flush_watchdog();

        if let Err(e) = thread::Builder::new()
            .name("win-raw-input".into())
            .spawn(|| unsafe { raw_input_thread() })
        {
            warn!(error = %e, "failed to spawn raw-input worker");
        }

        // Capability bits are part of the lockstep session handshake. Wait a
        // bounded interval for the touchpad worker's Win32/WinRT probe so the
        // first peer connection does not race startup and incorrectly
        // advertise basic fallback for an available native touchpad.
        touchpad::wait_for_capture_setup(std::time::Duration::from_millis(500));

        // Detection supplies warnings and camera-warp protection only.
        // It never changes the user's manual input lock.
        thread::Builder::new()
            .name("win-game-detect".into())
            .spawn(game_detect_thread)
            .context("spawn game-detect thread")?;
        Ok(())
    }
}

pub(super) fn launch_touchpad_capture_worker<F>(worker: F) -> std::io::Result<()>
where
    F: FnOnce() + Send + 'static,
{
    thread::Builder::new()
        .name("win-touchpad-capture".into())
        .spawn(worker)
        .map(|_| ())
}

pub(super) fn launch_isolated_hook_workers<FM, FK>(
    mouse_worker: FM,
    keyboard_worker: FK,
) -> std::io::Result<()>
where
    FM: FnOnce() + Send + 'static,
    FK: FnOnce() + Send + 'static,
{
    thread::Builder::new()
        .name("win-keyboard-hook".into())
        .spawn(keyboard_worker)?;
    thread::Builder::new()
        .name("win-mouse-hook".into())
        .spawn(mouse_worker)?;
    Ok(())
}

pub(super) unsafe fn pump_hook_messages() {
    let mut msg = MSG::default();
    loop {
        let r = unsafe { GetMessageW(&mut msg, None, 0, 0) };
        if r.0 == 0 || r.0 == -1 {
            break;
        }
        unsafe {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

pub(super) unsafe fn keyboard_hook_thread() {
    let mut keyboard =
        match unsafe { SetWindowsHookExW(WH_KEYBOARD_LL, Some(low_kb_hook), None, 0) } {
            Ok(handle) if !handle.0.is_null() => handle,
            result => {
                warn!(
                    ?result,
                    "WH_KEYBOARD_LL installation failed (need GUI session)"
                );
                return;
            }
        };
    KEYBOARD_HOOK_THREAD_ID.store(unsafe { GetCurrentThreadId() }, Ordering::Release);
    info!("Windows keyboard hook installed on isolated dispatch thread");

    let mut msg = MSG::default();
    loop {
        let result = unsafe { GetMessageW(&mut msg, None, 0, 0) };
        if result.0 == 0 || result.0 == -1 {
            break;
        }
        if msg.message == WM_REFRESH_KEYBOARD_HOOK {
            match unsafe { SetWindowsHookExW(WH_KEYBOARD_LL, Some(low_kb_hook), None, 0) } {
                Ok(replacement) if !replacement.0.is_null() => {
                    let previous = std::mem::replace(&mut keyboard, replacement);
                    let _ = unsafe { UnhookWindowsHookEx(previous) };
                    info!("keyboard shortcut hook refreshed for remote focus handoff");
                }
                result => warn!(?result, "keyboard shortcut hook refresh failed"),
            }
            continue;
        }
        unsafe {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    KEYBOARD_HOOK_THREAD_ID.store(0, Ordering::Release);
    let _ = unsafe { UnhookWindowsHookEx(keyboard) };
}

pub(super) fn request_keyboard_hook_refresh() {
    let thread_id = KEYBOARD_HOOK_THREAD_ID.load(Ordering::Acquire);
    if thread_id == 0 {
        warn!("keyboard hook thread unavailable during remote focus handoff");
        return;
    }
    if let Err(error) =
        unsafe { PostThreadMessageW(thread_id, WM_REFRESH_KEYBOARD_HOOK, WPARAM(0), LPARAM(0)) }
    {
        warn!(%error, "could not queue keyboard shortcut hook refresh");
    }
}

pub(super) unsafe fn mouse_hook_thread() {
    if std::env::var_os("MINESHARE_DISABLE_MOUSE_HOOK").is_some() {
        info!("diagnostic mode: WH_MOUSE_LL disabled");
        return;
    }
    let mouse = match unsafe { SetWindowsHookExW(WH_MOUSE_LL, Some(low_mouse_hook), None, 0) } {
        Ok(handle) if !handle.0.is_null() => handle,
        result => {
            warn!(
                ?result,
                "WH_MOUSE_LL installation failed (need GUI session)"
            );
            return;
        }
    };
    info!("Windows mouse hook installed on isolated dispatch thread");
    unsafe { pump_hook_messages() };
    let _ = unsafe { UnhookWindowsHookEx(mouse) };
}

pub(super) unsafe fn raw_input_thread() {
    if let Err(error) = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST) } {
        warn!(%error, "could not raise raw-input thread priority");
    }

    // Create a message-only window so we can receive WM_INPUT via
    // RIDEV_INPUTSINK. Mouse reports provide pre-acceleration mickeys, while
    // keyboard reports provide the event-driven fallback for shell-reserved
    // shortcuts whose legacy key-down is not posted to the capture window.
    if let Some(hwnd) = create_raw_input_window() {
        let devices = [
            RAWINPUTDEVICE {
                usUsagePage: 0x01, // HID_USAGE_PAGE_GENERIC
                usUsage: 0x02,     // HID_USAGE_GENERIC_MOUSE
                dwFlags: RIDEV_INPUTSINK,
                hwndTarget: hwnd,
            },
            RAWINPUTDEVICE {
                usUsagePage: 0x01, // HID_USAGE_PAGE_GENERIC
                usUsage: 0x06,     // HID_USAGE_GENERIC_KEYBOARD
                dwFlags: RIDEV_INPUTSINK,
                hwndTarget: hwnd,
            },
        ];
        match unsafe {
            RegisterRawInputDevices(&devices, std::mem::size_of::<RAWINPUTDEVICE>() as u32)
        } {
            Ok(()) => {
                USING_RAW_INPUT.store(true, Ordering::Release);
                touchpad::set_raw_keyboard_available(true);
                info!("raw mouse and keyboard input registered (WM_INPUT / RIDEV_INPUTSINK)");
            }
            Err(e) => {
                touchpad::set_raw_keyboard_available(false);
                warn!(
                    ?e,
                    "RegisterRawInputDevices failed — using hook/timer input fallbacks"
                );
            }
        }
    } else {
        warn!("create_raw_input_window failed — using hook-based delta");
    }

    let mut msg = MSG::default();
    loop {
        let r = unsafe { GetMessageW(&mut msg, None, 0, 0) };
        if r.0 == 0 || r.0 == -1 {
            break;
        }
        // Raw mouse input: forward pre-acceleration hardware mickeys when
        // in REMOTE mode.  This runs AFTER low_mouse_hook has already
        // updated VIRT_X / done the anchor warp for the same event.
        if msg.message == WM_INPUT {
            unsafe { handle_raw_input(HRAWINPUT(msg.lParam.0 as *mut _)) };
        }
        unsafe {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

/// Minimal window procedure: delegate everything to DefWindowProcW.
pub(super) unsafe extern "system" fn raw_input_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

/// Create a message-only (HWND_MESSAGE) window that receives WM_INPUT.
pub(super) const LLMHF_INJECTED: u32 = 0x00000001;
pub(super) const LLMHF_LOWER_IL_INJECTED: u32 = 0x00000002;
pub(super) const MINESHARE_INPUT_TAG: usize = 0x4D53_4852; // "MSHR"
pub(super) const LLKHF_EXTENDED: u32 = 0x00000001;
pub(super) const LLKHF_INJECTED: u32 = 0x00000010;
pub(super) const LLKHF_LOWER_IL_INJECTED: u32 = 0x00000002;

pub(super) unsafe extern "system" fn low_mouse_hook(
    code: i32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if code != HC_ACTION as i32 {
        return unsafe { CallNextHookEx(None, code, wparam, lparam) };
    }
    let info = unsafe { &*(lparam.0 as *const MSLLHOOKSTRUCT) };
    let message = wparam.0 as u32;
    let injected = info.flags & (LLMHF_INJECTED | LLMHF_LOWER_IL_INJECTED) != 0;
    let system_touchpad_wheel = injected
        && info.dwExtraInfo != MINESHARE_INPUT_TAG
        && matches!(message, WM_MOUSEWHEEL | WM_MOUSEHWHEEL)
        && forwarding_active();
    if injected && !system_touchpad_wheel {
        // When the peer is driving us (peer_in_remote=true), track where
        // its injected moves have put our cursor.  Without this update,
        // LAST_X/LAST_Y stay frozen at the boundary-entry point set by
        // `on_peer_take_control`, so the first real local HW event
        // (e.g. a laptop touchpad brush while the peer is driving)
        // computes delta vs the stale boundary rather than vs the actual
        // current cursor position — a tiny touchpad nudge appears as
        // hundreds of pixels and fires a spurious `RequestPeerExit` that
        // bounces the peer's cursor back to its own screen.
        if message == WM_MOUSEMOVE && crate::peer_in_remote() {
            LAST_X.store(info.pt.x, Ordering::Relaxed);
            LAST_Y.store(info.pt.y, Ordering::Relaxed);
        }
        return unsafe { CallNextHookEx(None, code, wparam, lparam) };
    }

    let mode = CURSOR_MODE.load(Ordering::Acquire);
    // Ordinary local motion is handled from WM_INPUT after Windows releases
    // this global hook chain. Return immediately here so touchpad events never
    // wait on MineShare's activity, ownership or edge-transition logic.
    if wparam.0 as u32 == WM_MOUSEMOVE
        && mode == MODE_LOCAL
        && !forwarding_active()
        && USING_RAW_INPUT.load(Ordering::Acquire)
    {
        return unsafe { CallNextHookEx(None, code, wparam, lparam) };
    }

    let x = info.pt.x;
    let y = info.pt.y;
    let last_x = LAST_X.load(Ordering::Relaxed);
    let last_y = LAST_Y.load(Ordering::Relaxed);

    // Click-based focus signal: any local mouse-button DOWN
    // (regardless of mode) bumps `LOCAL_CLICK_AT`. The next
    // activity beacon will report the age, and Smart keyboard
    // routing on the peer side will treat the more recent click
    // as the "user is focused on that machine" signal.
    if matches!(
        wparam.0 as u32,
        WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_XBUTTONDOWN
    ) {
        crate::bump_local_click();
    }

    match wparam.0 as u32 {
        WM_MOUSEMOVE => {
            if mode == MODE_LOCAL {
                // Raw Input normally owns local-motion bookkeeping. Reaching
                // this branch means registration failed, so preserve the old
                // hook-based behavior as a compatibility fallback.
                process_local_mouse_motion(x, y, true);
            } else {
                // REMOTE: Raw Input owns both forwarding and virtual-depth
                // tracking while it is live. Counting the hook's accelerated
                // screen-space delta as well would mix coordinate streams and
                // can make a small reverse movement look like an edge exit.
                let dx = x - last_x;
                let dy = y - last_y;
                let (ax, ay) = anchor();
                let last_raw = LAST_RAW_INPUT_MS.load(Ordering::Acquire);
                let raw_is_live =
                    last_raw != 0 && crate::now_ms().saturating_sub(last_raw) < RAW_INPUT_STALE_MS;
                let mut exited = false;
                if !raw_is_live {
                    // Raw Input registration can succeed on Windows builds
                    // where WM_INPUT later stops arriving. In that case this
                    // fallback becomes the sole forwarding + depth source.
                    let mut rx = f32::from_bits(SENS_RESIDUE_X.load(Ordering::Relaxed));
                    let mut ry = f32::from_bits(SENS_RESIDUE_Y.load(Ordering::Relaxed));
                    let scaled_dx = crate::scale_delta(dx, &mut rx);
                    let scaled_dy = crate::scale_delta(dy, &mut ry);
                    SENS_RESIDUE_X.store(rx.to_bits(), Ordering::Relaxed);
                    SENS_RESIDUE_Y.store(ry.to_bits(), Ordering::Relaxed);
                    let fdx = scaled_dx.clamp(-MAX_DELTA_PX, MAX_DELTA_PX);
                    let fdy = scaled_dy.clamp(-MAX_DELTA_PX, MAX_DELTA_PX);
                    if fdx != 0 || fdy != 0 {
                        let new_virt_x = advance_remote_virtual_cursor(fdx, fdy);
                        if new_virt_x <= -EXIT_BUFFER_PX && !crate::peer_controls_exit() {
                            exit_remote(VIRT_Y.load(Ordering::Relaxed));
                            exited = true;
                        } else {
                            static HOOK_CAPTURED: AtomicI32 = AtomicI32::new(0);
                            let n = HOOK_CAPTURED.fetch_add(1, Ordering::Relaxed);
                            if n % 200 == 0 {
                                debug!(
                                    raw_dx = dx,
                                    raw_dy = dy,
                                    fdx,
                                    fdy,
                                    virt_x = new_virt_x,
                                    n,
                                    "sample motion captured (hook fallback)"
                                );
                            }
                            queue_pending_motion(fdx, fdy);
                        }
                    }
                }
                if !exited {
                    // Pin the hidden local cursor at the anchor. The virtual
                    // cursor above, not this warp, represents peer position.
                    unsafe {
                        let _ = SetCursorPos(ax, ay);
                    }
                    LAST_X.store(ax, Ordering::Relaxed);
                    LAST_Y.store(ay, Ordering::Relaxed);
                }
                // Consume the event so the OS doesn't process it locally.
                return LRESULT(1);
            }
        }
        WM_LBUTTONDOWN | WM_LBUTTONUP | WM_RBUTTONDOWN | WM_RBUTTONUP | WM_MBUTTONDOWN
        | WM_MBUTTONUP | WM_XBUTTONDOWN | WM_XBUTTONUP => {
            // Resolve which button + direction. X1 / X2 share the
            // same WM_* — `info.mouseData` high word disambiguates.
            let (btn, down) = match wparam.0 as u32 {
                WM_LBUTTONDOWN => (Some(Button::Left), true),
                WM_LBUTTONUP => (Some(Button::Left), false),
                WM_RBUTTONDOWN => (Some(Button::Right), true),
                WM_RBUTTONUP => (Some(Button::Right), false),
                WM_MBUTTONDOWN => (Some(Button::Middle), true),
                WM_MBUTTONUP => (Some(Button::Middle), false),
                WM_XBUTTONDOWN | WM_XBUTTONUP => {
                    let down = wparam.0 as u32 == WM_XBUTTONDOWN;
                    let high = (info.mouseData >> 16) as u16;
                    let btn = match high {
                        1 => Some(Button::X1),
                        2 => Some(Button::X2),
                        _ => None,
                    };
                    (btn, down)
                }
                _ => (None, false),
            };
            if let Some(btn) = btn {
                // Held-aware routing: any DOWN previously forwarded
                // is remembered, and its eventual UP forwards too —
                // even if the cursor has crossed back to local in
                // the meantime. Without this the peer ends up with
                // a button stuck-down (drag-select runs wild, links
                // never release, etc.).
                if crate::route_mouse_button(btn, down, forwarding_active()) {
                    sink_send(InputEvent::MouseButton { btn, down });
                    return LRESULT(1);
                }
            }
        }
        WM_MOUSEWHEEL | WM_MOUSEHWHEEL if forwarding_active() => {
            let delta =
                (((info.mouseData >> 16) as i16) as f32 / 120.0) * crate::touchpad_scroll_speed();
            let horizontal = wparam.0 as u32 == WM_MOUSEHWHEEL;
            sink_send(windows_wheel_event(horizontal, delta));
        }
        _ => {}
    }
    // In remote mode — and while Game Driving — every mouse event has been
    // forwarded to the peer; consume it so the OS doesn't process it locally.
    // For Game Drive this is what pins the controller's cursor: consuming the
    // move event freezes the local cursor in place (raw input still forwards
    // the hardware delta), so it never drifts to a screen edge where motion
    // would clamp and stall the driven camera, and local clicks/scroll don't
    // leak onto this machine's desktop.
    if forwarding_active() {
        return LRESULT(1);
    }
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

pub(super) unsafe extern "system" fn low_kb_hook(
    code: i32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let result = unsafe { process_keyboard_hook(code, wparam, lparam) };
    if result.0 != 0 {
        return result;
    }
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

pub(super) unsafe fn process_keyboard_hook(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        let info = unsafe { &*(lparam.0 as *const KBDLLHOOKSTRUCT) };
        if info.flags.0 & (LLKHF_INJECTED | LLKHF_LOWER_IL_INJECTED) != 0 {
            return LRESULT(0);
        }
        let scan = info.scanCode;
        let down = matches!(wparam.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
        let up = matches!(wparam.0 as u32, WM_KEYUP | WM_SYSKEYUP);
        static FILE_PASTE_HELD: AtomicBool = AtomicBool::new(false);
        if scan == 0x2f && FILE_PASTE_HELD.load(Ordering::Relaxed) {
            if up {
                FILE_PASTE_HELD.store(false, Ordering::Relaxed);
            }
            return LRESULT(1);
        }
        if down && scan != 0x2f {
            crate::note_paste_interaction();
        }
        // A held shortcut is one toggle, not a stream of lock/unlock flashes.
        if scan == SCAN_HOTKEY_LOCK && LOCK_HOTKEY_HELD.load(Ordering::Relaxed) {
            if up {
                LOCK_HOTKEY_HELD.store(false, Ordering::Relaxed);
            }
            return LRESULT(1);
        }

        // Track modifier state regardless of mode so the hotkey works
        // even after a half-pressed transition.
        if scan == SCAN_CTRL && (down || up) {
            MOD_CTRL.store(down, Ordering::Relaxed);
        }
        if scan == SCAN_ALT && (down || up) {
            MOD_ALT.store(down, Ordering::Relaxed);
        }
        if down || up {
            match scan {
                0x2A => MOD_SHIFT_LEFT.store(down, Ordering::Relaxed),
                0x36 => MOD_SHIFT_RIGHT.store(down, Ordering::Relaxed),
                _ => {}
            }
        }

        let mode = CURSOR_MODE.load(Ordering::Acquire);

        // Hotkey: Ctrl+Alt+R toggles Local ⇄ Remote, or asks the peer to
        // release if the peer is the one currently driving.
        if down
            && scan == SCAN_HOTKEY
            && MOD_CTRL.load(Ordering::Relaxed)
            && MOD_ALT.load(Ordering::Relaxed)
        {
            crate::set_input_locked(false);
            if mode == MODE_REMOTE {
                info!("hotkey Ctrl+Alt+R — forcing exit_remote");
                let (_, top, _, bottom) = bounds();
                exit_remote((top + bottom) / 2);
            } else if crate::peer_in_remote() {
                info!("hotkey Ctrl+Alt+R — requesting peer to release");
                crate::fire_remote_event(crate::RemoteEvent::RequestPeerExit);
            } else if crate::game_drive() == crate::GameDrive::Off {
                // While Game Driving we must NOT enter the cursor-crossing
                // REMOTE state — its motion branch runs the anchor warp that
                // re-introduces the in-game camera fling. Ctrl+Alt+R is inert
                // (but still consumed) during a Game Drive session.
                info!("hotkey Ctrl+Alt+R — entering remote");
                let mut pt = POINT::default();
                let (_, top, _, bottom) = bounds();
                let entry_y = unsafe {
                    if GetCursorPos(&mut pt).is_ok() {
                        pt.y
                    } else {
                        (top + bottom) / 2
                    }
                };
                enter_remote(entry_y);
            }
            return LRESULT(1);
        }

        // Hotkey: Ctrl+Shift+L toggles game-mode lock.
        if down
            && scan == SCAN_HOTKEY_LOCK
            && crate::game_lock_chord(
                MOD_CTRL.load(Ordering::Relaxed),
                MOD_SHIFT_LEFT.load(Ordering::Relaxed) || MOD_SHIFT_RIGHT.load(Ordering::Relaxed),
                MOD_ALT.load(Ordering::Relaxed),
            )
        {
            info!("hotkey Ctrl+Shift+L — focused desktop lock");
            LOCK_HOTKEY_HELD.store(true, Ordering::Relaxed);
            crate::toggle_focused_input_lock();
            return LRESULT(1);
        }

        // Hotkey: Ctrl+Alt+K cycles keyboard target. ALWAYS handled
        // here regardless of current target — otherwise pinning
        // keys to peer would also trap the un-pin hotkey on the
        // peer side and leave the user stuck.
        if down
            && scan == SCAN_HOTKEY_KB
            && MOD_CTRL.load(Ordering::Relaxed)
            && MOD_ALT.load(Ordering::Relaxed)
        {
            crate::cycle_keyboard_target();
            info!(target = ?crate::keyboard_target(), "hotkey Ctrl+Alt+K — keyboard target");
            return LRESULT(1);
        }

        // Hotkey: Ctrl+Alt+G toggles Game Drive (drive the peer's game with
        // pure-relative mouse + keyboard, no cursor-crossing).
        if down
            && scan == SCAN_G
            && MOD_CTRL.load(Ordering::Relaxed)
            && MOD_ALT.load(Ordering::Relaxed)
        {
            info!("hotkey Ctrl+Alt+G — toggling Game Drive");
            crate::toggle_game_drive();
            return LRESULT(1);
        }

        // Keystrokes are routed via `route_keystroke`, which combines
        // the user's keyboard-target preference, the cursor's
        // current side, AND a held-key tracker that ensures every
        // key release follows its press to the same destination.
        // The tracker is what fixes the "Shift-stuck-on-peer →
        // every letter forced uppercase" Caps-Lock bug when Smart
        // flips mid-keypress.

        if down || up {
            let extended = info.flags.0 & LLKHF_EXTENDED != 0;
            let pass_local_release =
                up && touchpad::take_legacy_passthrough_release(scan, extended);
            let routed = route_physical_key(scan, info.vkCode, extended, down, mode == MODE_REMOTE);
            if down
                && !routed
                && scan == 0x2f
                && win_key_down(0x11)
                && !paste_modifier_conflict()
                && crate::request_file_paste()
            {
                FILE_PASTE_HELD.store(true, Ordering::Relaxed);
                return LRESULT(1);
            }
            if matches!(scan, 0x2a | 0x36) {
                info!(
                    scan,
                    extended,
                    down,
                    up,
                    cursor_in_remote = mode == MODE_REMOTE,
                    pass_local_release,
                    routed,
                    "source Shift low-level hook edge"
                );
            }
            if matches!(scan, 0x0f | 0x38) {
                info!(
                    scan,
                    extended,
                    down,
                    up,
                    cursor_in_remote = mode == MODE_REMOTE,
                    pass_local_release,
                    routed,
                    "source Alt+Tab low-level hook edge"
                );
            }
            // Normally a routed edge is consumed. The one exception is an up
            // whose down already passed through the foreground fallback
            // window: route it to the peer but also let it continue locally,
            // otherwise Windows retains a stuck physical modifier here.
            if routed && !pass_local_release {
                return LRESULT(1);
            }
        }
    }
    LRESULT(0)
}

pub(super) fn win_key_down(vk: i32) -> bool {
    use windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
    (unsafe { GetAsyncKeyState(vk) }) < 0
}

pub(super) fn paste_modifier_conflict() -> bool {
    [0x10, 0x12, 0x5b, 0x5c].into_iter().any(win_key_down)
}

pub(crate) fn paste_window() -> Option<u64> {
    let hwnd = unsafe { GetForegroundWindow() };
    (!hwnd.0.is_null()).then_some(hwnd.0 as usize as u64)
}

pub(super) fn route_physical_key(
    scan: u32,
    vk: u32,
    extended: bool,
    down: bool,
    cursor_in_remote: bool,
) -> bool {
    // Keep extended scan-code identity intact before normalising to Linux
    // evdev numbers. In particular, keypad Enter and divide use the same base
    // set-1 scan codes as main Enter and slash; E0 is the only discriminator.
    let linux_code = captured_keycode(scan as u16, vk as u16, extended);
    if !crate::route_keystroke(linux_code, down, cursor_in_remote) {
        return false;
    }
    sink_send(InputEvent::Key {
        code: KeyCode(linux_code),
        down,
    });
    if should_sync_forwarded_key_latch(down, cursor_in_remote) {
        touchpad::note_forwarded_key(linux_code, down);
    }
    crate::note_key_forwarded_with_code(linux_code, down);
    true
}

pub(super) fn should_sync_forwarded_key_latch(down: bool, cursor_in_remote: bool) -> bool {
    cursor_in_remote || !down
}

/// Keyboard fallback for the foreground Precision Touchpad capture window.
/// A successful low-level hook consumes the event before Windows posts the
/// legacy message, so this path is naturally de-duplicated. It runs only when
/// that capture surface actually receives a key the hook did not consume.
pub(crate) fn route_touchpad_capture_key(scan: u32, vk: u32, extended: bool, down: bool) -> bool {
    route_physical_key(scan, vk, extended, down, true)
}
