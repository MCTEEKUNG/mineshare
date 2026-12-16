use std::sync::atomic::{AtomicI32, Ordering};

use tracing::debug;
use windows::Win32::Foundation::HWND;
use windows::Win32::Foundation::POINT;
use windows::Win32::UI::Input::{
    GetRawInputData, HRAWINPUT, MOUSE_MOVE_ABSOLUTE, RAWINPUT, RAWINPUTHEADER, RID_INPUT,
    RIM_TYPEKEYBOARD, RIM_TYPEMOUSE,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, GetCursorPos, HWND_MESSAGE, RI_KEY_BREAK, RI_KEY_E0, RegisterClassExW,
    WINDOW_EX_STYLE, WINDOW_STYLE, WNDCLASSEXW,
};

use super::*;

pub(super) fn create_raw_input_window() -> Option<HWND> {
    use windows::core::PCWSTR;
    let class_name: Vec<u16> = "MineShareRI\0".encode_utf16().collect();
    unsafe {
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(raw_input_wnd_proc),
            lpszClassName: PCWSTR(class_name.as_ptr()),
            ..std::mem::zeroed()
        };
        // RegisterClassExW fails harmlessly if the class already exists
        // (e.g. across reconnects in the same process).
        let _ = RegisterClassExW(&wc);
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            PCWSTR(class_name.as_ptr()),
            PCWSTR::null(),
            WINDOW_STYLE(0),
            0,
            0,
            0,
            0,
            Some(HWND_MESSAGE),
            None,
            None,
            None,
        )
        .ok()
    }
}

/// Process one WM_INPUT message: route the latency-critical keyboard chord or
/// extract raw mouse deltas and forward them while in REMOTE mode.
///
/// Because these are pre-acceleration hardware mickeys (same unit as
/// Linux evdev REL_X/REL_Y), the peer OS applies its own pointer
/// acceleration naturally — giving the same 1:1 "natural mouse" feel
/// regardless of whether the peer is Windows or Linux.
pub(super) unsafe fn handle_raw_input(h: HRAWINPUT) {
    if !USING_RAW_INPUT.load(Ordering::Relaxed) {
        return;
    }

    // Mouse and keyboard RAWINPUT payloads are fixed-size. Read directly into
    // an aligned stack slot: this removes one user32 call plus a heap
    // allocation from every hardware report on the sub-millisecond path.
    let header_size = std::mem::size_of::<RAWINPUTHEADER>() as u32;
    let mut size = std::mem::size_of::<RAWINPUT>() as u32;
    let mut raw = std::mem::MaybeUninit::<RAWINPUT>::uninit();
    let written = unsafe {
        GetRawInputData(
            h,
            RID_INPUT,
            Some(raw.as_mut_ptr().cast()),
            &mut size,
            header_size,
        )
    };
    if written == u32::MAX || written == 0 {
        return;
    }

    let raw = unsafe { raw.assume_init_ref() };
    if raw.header.dwType == RIM_TYPEKEYBOARD.0 {
        let keyboard = unsafe { &raw.data.keyboard };
        let down = u32::from(keyboard.Flags) & RI_KEY_BREAK == 0;
        let extended = u32::from(keyboard.Flags) & RI_KEY_E0 != 0;
        touchpad::handle_raw_keyboard(
            u32::from(keyboard.MakeCode),
            u32::from(keyboard.VKey),
            extended,
            down,
        );
        return;
    }

    if raw.header.dwType != RIM_TYPEMOUSE.0 {
        return;
    }

    let mouse = unsafe { &raw.data.mouse };
    // Skip absolute-position events (touch digitiser, graphics tablet…).
    if mouse.usFlags.0 & MOUSE_MOVE_ABSOLUTE.0 != 0 {
        return;
    }

    // Our own SendInput injection reaches WM_INPUT with a NULL device handle.
    // While the peer drives a cursor-locked game it is not this machine's
    // hardware: counting it as local activity made the first injected move
    // look like local motion and released the peer's control within
    // milliseconds. Only skip it in that state: a Precision Touchpad's
    // pointer motion also has a NULL handle (measured: 112 of 112 events),
    // and it must still reach edge-crossing detection.
    if should_ignore_synthetic_raw_mouse(
        raw.header.hDevice.0.is_null(),
        crate::peer_in_remote(),
        crate::relative_mouse_injection_active(),
    ) {
        return;
    }

    let dx = mouse.lLastX;
    let dy = mouse.lLastY;
    if dx == 0 && dy == 0 {
        return;
    }

    // Record Raw Input liveness on both local and remote motion. The local
    // samples immediately before an edge crossing let the hook know WM_INPUT
    // owns depth tracking before the first remote callback arrives.
    LAST_RAW_INPUT_MS.store(crate::now_ms(), Ordering::Release);

    // Activity bookkeeping reads the wall clock and updates several atomics.
    // Keep it off WH_MOUSE_LL's latency-critical callback: WM_INPUT is
    // delivered after Windows has released the original input event, so this
    // work cannot stall the touchpad/keyboard system hook chain.
    if !forwarding_active() {
        let mut cursor = POINT::default();
        if unsafe { GetCursorPos(&mut cursor) }.is_ok() {
            process_local_mouse_motion(cursor.x, cursor.y, true);
        }
        return;
    }

    // Apply user sensitivity multiplier with sub-pixel residue.
    let mut rx = f32::from_bits(SENS_RESIDUE_X.load(Ordering::Relaxed));
    let mut ry = f32::from_bits(SENS_RESIDUE_Y.load(Ordering::Relaxed));
    let sdx = crate::scale_delta(dx, &mut rx);
    let sdy = crate::scale_delta(dy, &mut ry);
    SENS_RESIDUE_X.store(rx.to_bits(), Ordering::Relaxed);
    SENS_RESIDUE_Y.store(ry.to_bits(), Ordering::Relaxed);

    static RAW_FWD: AtomicI32 = AtomicI32::new(0);
    let n = RAW_FWD.fetch_add(1, Ordering::Relaxed);
    if n % 500 == 0 {
        debug!(
            raw_dx = dx,
            raw_dy = dy,
            sdx,
            sdy,
            n,
            "sample raw motion captured"
        );
    }

    // Coalesce into the 8ms accumulator instead of firing one packet
    // per HW event.  The flush watchdog (or opportunistic flush below)
    // dispatches the combined delta — keeps event rate at ~125 Hz so
    // the peer's inject loop stays responsive even with a 1000 Hz mouse.
    if track_raw_remote_motion(sdx, sdy) {
        exit_remote(VIRT_Y.load(Ordering::Relaxed));
        return;
    }
    queue_pending_motion(sdx, sdy);
}
