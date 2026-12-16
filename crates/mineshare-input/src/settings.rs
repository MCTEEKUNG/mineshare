use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicU64, AtomicUsize, Ordering};

use crate::types::{GameDrive, KeyboardTarget, LockAnimation, LockEffect, MouseRateStats};

pub(crate) static INPUT_LOCKED: AtomicBool = AtomicBool::new(false);
pub(crate) static LOCK_EFFECT: parking_lot::Mutex<LockEffect> =
    parking_lot::Mutex::new(LockEffect {
        rainbow: true,
        color: [40, 210, 190],
        animation: LockAnimation::Flow,
        duration_ms: 1150,
        thickness: 6,
    });
static ANTICHEAT_WARNING: parking_lot::Mutex<Option<String>> = parking_lot::Mutex::new(None);
static GAME_DRIVE: AtomicU8 = AtomicU8::new(0);
static KEYBOARD_TARGET: AtomicU8 = AtomicU8::new(0); // 0 == Smart (default)

static MOUSE_SENS_BITS: AtomicU32 = AtomicU32::new(0x3F80_0000); // f32 1.0
static TOUCHPAD_SCROLL_SPEED_BITS: AtomicU32 = AtomicU32::new(0x3F80_0000); // f32 1.0
static INVERT_SCROLL_X: AtomicBool = AtomicBool::new(false);
static INVERT_SCROLL_Y: AtomicBool = AtomicBool::new(false);
static TARGET_FLUSH_US: AtomicU64 = AtomicU64::new(2_000);
static HIGH_RES_HOLDERS: AtomicUsize = AtomicUsize::new(0);
static FWD_EVENTS: AtomicU64 = AtomicU64::new(0);
static INJ_EVENTS: AtomicU64 = AtomicU64::new(0);
static AUTO_FOCUS_ON_TAKE: AtomicBool = AtomicBool::new(false);
static KEYS_FORWARDED: AtomicU64 = AtomicU64::new(0);
static KEYS_INJECTED: AtomicU64 = AtomicU64::new(0);

pub const MAX_MOUSE_RATE_FLUSH_US: u64 = 1_000;

#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn game_lock_chord(ctrl: bool, shift: bool, alt: bool) -> bool {
    ctrl && shift && !alt
}

pub fn current_lock_effect() -> LockEffect {
    *LOCK_EFFECT.lock()
}

pub fn set_lock_effect(effect: LockEffect) {
    *LOCK_EFFECT.lock() = effect.clamped();
}

pub fn preview_lock_effect(locked: bool, effect: LockEffect) {
    #[cfg(target_os = "windows")]
    crate::windows::lock_feedback::show_configured(locked, effect.clamped());
    #[cfg(target_os = "linux")]
    crate::linux::lock_feedback::show_configured(locked, effect.clamped());
    #[cfg(not(any(target_os = "windows", target_os = "linux")))]
    let _ = (locked, effect);
}

pub fn anticheat_warning() -> Option<String> {
    ANTICHEAT_WARNING.lock().clone()
}

#[cfg(target_os = "windows")]
pub(crate) fn set_anticheat_warning(name: Option<String>) {
    let mut g = ANTICHEAT_WARNING.lock();
    let changed = g.as_ref() != name.as_ref();
    *g = name.clone();
    if changed {
        if let Some(ref n) = name {
            tracing::warn!(game = %n, "anti-cheat-protected game in foreground — manual lock available");
        } else {
            tracing::info!("anti-cheat foreground cleared");
        }
    }
}

pub fn is_input_locked() -> bool {
    INPUT_LOCKED.load(Ordering::Acquire)
}

pub fn game_drive() -> GameDrive {
    match GAME_DRIVE.load(Ordering::Acquire) {
        1 => GameDrive::Driving,
        2 => GameDrive::Receiving,
        _ => GameDrive::Off,
    }
}

pub fn set_game_drive(s: GameDrive) {
    GAME_DRIVE.store(s as u8, Ordering::Release);
}

pub fn is_game_driving() -> bool {
    matches!(game_drive(), GameDrive::Driving)
}

pub fn is_game_receiving() -> bool {
    matches!(game_drive(), GameDrive::Receiving)
}

pub fn mouse_sensitivity() -> f32 {
    f32::from_bits(MOUSE_SENS_BITS.load(Ordering::Relaxed))
}

pub fn set_mouse_sensitivity(v: f32) {
    let clamped = if v.is_finite() {
        v.clamp(0.25, 4.0)
    } else {
        1.0
    };
    MOUSE_SENS_BITS.store(clamped.to_bits(), Ordering::Relaxed);
}

pub fn touchpad_scroll_speed() -> f32 {
    f32::from_bits(TOUCHPAD_SCROLL_SPEED_BITS.load(Ordering::Relaxed))
}

pub fn set_touchpad_scroll_speed(v: f32) {
    let clamped = if v.is_finite() {
        v.clamp(0.25, 4.0)
    } else {
        1.0
    };
    TOUCHPAD_SCROLL_SPEED_BITS.store(clamped.to_bits(), Ordering::Relaxed);
}

pub fn invert_scroll_x() -> bool {
    INVERT_SCROLL_X.load(Ordering::Relaxed)
}

pub fn invert_scroll_y() -> bool {
    INVERT_SCROLL_Y.load(Ordering::Relaxed)
}

pub fn set_invert_scroll(x: bool, y: bool) {
    INVERT_SCROLL_X.store(x, Ordering::Relaxed);
    INVERT_SCROLL_Y.store(y, Ordering::Relaxed);
}

pub fn scale_delta(d: i32, residue: &mut f32) -> i32 {
    let scaled = d as f32 * mouse_sensitivity() + *residue;
    let whole = scaled.trunc();
    *residue = scaled - whole;
    whole as i32
}

pub(crate) fn hz_to_flush_us(hz: u32) -> u64 {
    let hz = hz.clamp(60, 1000) as u64;
    1_000_000 / hz
}

pub fn set_mouse_rate_hz(hz: u32) {
    TARGET_FLUSH_US.store(hz_to_flush_us(hz), Ordering::Relaxed);
}

pub fn target_flush_us() -> u64 {
    TARGET_FLUSH_US.load(Ordering::Relaxed)
}

pub fn relative_mouse_injection_active() -> bool {
    #[cfg(target_os = "windows")]
    {
        crate::windows::relative_mouse_injection_active()
    }
    #[cfg(not(target_os = "windows"))]
    {
        false
    }
}

#[cfg(any(target_os = "windows", test))]
pub(crate) fn flush_deadline(slot_us: u64, now_us: u64, flush_us: u64) -> u64 {
    let tolerance = flush_us / 2;
    if slot_us == 0 || now_us.saturating_add(tolerance) >= slot_us {
        now_us
    } else {
        slot_us - tolerance
    }
}

#[cfg(any(target_os = "windows", test))]
pub(crate) fn next_flush_slot(slot_us: u64, flush_at_us: u64, flush_us: u64) -> u64 {
    let base = if slot_us != 0 && flush_at_us < slot_us.saturating_add(flush_us) {
        slot_us
    } else {
        flush_at_us
    };
    base.saturating_add(flush_us)
}

#[must_use = "the raised resolution is released when the guard is dropped"]
pub struct HighResTimer {
    _private: (),
}

impl HighResTimer {
    pub fn acquire() -> Self {
        #[cfg(target_os = "windows")]
        crate::windows::begin_high_res_timer();
        HIGH_RES_HOLDERS.fetch_add(1, Ordering::Relaxed);
        Self { _private: () }
    }
}

impl Drop for HighResTimer {
    fn drop(&mut self) {
        HIGH_RES_HOLDERS.fetch_sub(1, Ordering::Relaxed);
        #[cfg(target_os = "windows")]
        crate::windows::end_high_res_timer();
    }
}

pub fn high_res_timer_active() -> bool {
    HIGH_RES_HOLDERS.load(Ordering::Relaxed) != 0
}

#[cfg(target_os = "windows")]
pub(crate) fn bump_fwd_events() {
    FWD_EVENTS.fetch_add(1, Ordering::Relaxed);
}

#[cfg(target_os = "linux")]
pub(crate) fn bump_inj_events() {
    INJ_EVENTS.fetch_add(1, Ordering::Relaxed);
}

pub fn mouse_rate_stats() -> MouseRateStats {
    MouseRateStats {
        set_hz: (1_000_000 / target_flush_us().max(1)) as u32,
        fwd_total: FWD_EVENTS.load(Ordering::Relaxed),
        inj_total: INJ_EVENTS.load(Ordering::Relaxed),
    }
}

pub fn auto_focus_on_take_control() -> bool {
    AUTO_FOCUS_ON_TAKE.load(Ordering::Relaxed)
}

pub fn set_auto_focus_on_take_control(v: bool) {
    AUTO_FOCUS_ON_TAKE.store(v, Ordering::Relaxed);
}

pub(crate) fn note_key_forwarded_with_code(code: u16, down: bool) {
    let n = KEYS_FORWARDED.fetch_add(1, Ordering::Relaxed);
    if n < 10 || n.is_multiple_of(50) || code == 57 || code == 28 {
        tracing::info!(
            scancode = code,
            down,
            total = n + 1,
            "key forwarded to peer"
        );
    }
}

pub(crate) fn note_key_injected_with_code(code: u16, down: bool) {
    let n = KEYS_INJECTED.fetch_add(1, Ordering::Relaxed);
    if n < 10 || n.is_multiple_of(50) || code == 57 || code == 28 {
        tracing::info!(
            scancode = code,
            down,
            total = n + 1,
            "key injected from peer"
        );
    }
}

pub fn keys_forwarded() -> u64 {
    KEYS_FORWARDED.load(Ordering::Relaxed)
}

pub fn keys_injected() -> u64 {
    KEYS_INJECTED.load(Ordering::Relaxed)
}

pub fn keyboard_target() -> KeyboardTarget {
    match KEYBOARD_TARGET.load(Ordering::Relaxed) {
        1 => KeyboardTarget::Auto,
        2 => KeyboardTarget::ForcePeer,
        3 => KeyboardTarget::ForceLocal,
        _ => KeyboardTarget::Smart,
    }
}

pub fn set_keyboard_target(t: KeyboardTarget) {
    let v = match t {
        KeyboardTarget::Smart => 0,
        KeyboardTarget::Auto => 1,
        KeyboardTarget::ForcePeer => 2,
        KeyboardTarget::ForceLocal => 3,
    };
    let prev = KEYBOARD_TARGET.swap(v, Ordering::AcqRel);
    if prev != v {
        tracing::info!(target = ?t, "keyboard target changed");
    }
}

pub fn cycle_keyboard_target() {
    let next = match keyboard_target() {
        KeyboardTarget::Smart => KeyboardTarget::ForcePeer,
        KeyboardTarget::ForcePeer => KeyboardTarget::ForceLocal,
        KeyboardTarget::ForceLocal => KeyboardTarget::Auto,
        KeyboardTarget::Auto => KeyboardTarget::Smart,
    };
    set_keyboard_target(next);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn game_lock_requires_ctrl_shift_not_alt() {
        for ctrl in [false, true] {
            for shift in [false, true] {
                for alt in [false, true] {
                    assert_eq!(
                        game_lock_chord(ctrl, shift, alt),
                        (ctrl, shift, alt) == (true, true, false)
                    );
                }
            }
        }
    }

    #[test]
    fn forward_slots_chain_without_drift_and_stay_rate_capped() {
        let t = 2_000;
        assert_eq!(flush_deadline(0, 10_000, t), 10_000);
        let slot = next_flush_slot(0, 10_000, t);
        assert_eq!(slot, 12_000);
        let slot = next_flush_slot(slot, 12_800, t);
        assert_eq!(slot, 14_000, "lateness must be absorbed, not accumulated");
        assert_eq!(flush_deadline(slot, 13_100, t), 13_100);
        assert_eq!(flush_deadline(slot, 12_000, t), 13_000);
        assert_eq!(next_flush_slot(slot, 50_000, t), 52_000);

        let (mut slot, mut flushes, mut armed) = (0u64, 0u32, None::<u64>);
        for i in 0..10_000u64 {
            let now = i * 1_000;
            let deadline = *armed.get_or_insert_with(|| flush_deadline(slot, now, t));
            if now >= deadline {
                slot = next_flush_slot(slot, now, t);
                flushes += 1;
                armed = None;
            }
        }
        assert!(
            (4_990..=5_010).contains(&flushes),
            "{flushes} flushes in 10 s"
        );
    }

    #[test]
    fn hz_maps_to_flush_micros() {
        assert_eq!(hz_to_flush_us(1000), 1_000);
        assert_eq!(hz_to_flush_us(500), 2_000);
        assert_eq!(hz_to_flush_us(125), 8_000);
        assert_eq!(hz_to_flush_us(0), hz_to_flush_us(60));
        assert_eq!(hz_to_flush_us(99999), hz_to_flush_us(1000));
    }
}
