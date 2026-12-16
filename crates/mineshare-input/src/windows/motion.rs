use std::mem;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU64, Ordering};
use std::thread;

use tracing::{debug, info, warn};
use windows::Win32::Media::{timeBeginPeriod, timeEndPeriod};

use crate::InputEvent;

use super::*;

/// Raise the system timer to 1 ms for one [`crate::HighResTimer`] holder.
///
/// Since Windows 11, a process with no visible or audible window (this app
/// hidden in the tray) is not guaranteed a resolution finer than the default
/// ~15.6 ms tick, so `timeBeginPeriod(1)` alone can silently do nothing. Opt
/// out of that throttling once, as documented for `SetProcessInformation`.
/// Holders are only taken while motion is actively forwarded or injected, so
/// idle power use is unchanged.
pub(crate) fn begin_high_res_timer() {
    honor_timer_resolution_when_hidden();
    unsafe { timeBeginPeriod(1) };
}

pub(crate) fn end_high_res_timer() {
    unsafe { timeEndPeriod(1) };
}

pub(super) fn honor_timer_resolution_when_hidden() {
    use windows::Win32::System::Threading::{
        GetCurrentProcess, PROCESS_POWER_THROTTLING_CURRENT_VERSION,
        PROCESS_POWER_THROTTLING_IGNORE_TIMER_RESOLUTION, PROCESS_POWER_THROTTLING_STATE,
        ProcessPowerThrottling, SetProcessInformation,
    };
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        // ControlMask selects the policy; a cleared StateMask means "do not
        // throttle", i.e. always honour timer-resolution requests.
        let state = PROCESS_POWER_THROTTLING_STATE {
            Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
            ControlMask: PROCESS_POWER_THROTTLING_IGNORE_TIMER_RESOLUTION,
            StateMask: 0,
        };
        let result = unsafe {
            SetProcessInformation(
                GetCurrentProcess(),
                ProcessPowerThrottling,
                (&state as *const PROCESS_POWER_THROTTLING_STATE).cast(),
                mem::size_of::<PROCESS_POWER_THROTTLING_STATE>() as u32,
            )
        };
        match result {
            Ok(()) => info!("timer resolution requests honoured while hidden"),
            // Pre-Windows 11 builds reject the flag; they never throttled it.
            Err(error) => debug!(%error, "timer-resolution throttling opt-out unavailable"),
        }
    });
}

pub(super) static PENDING_DX: AtomicI32 = AtomicI32::new(0);
pub(super) static PENDING_DY: AtomicI32 = AtomicI32::new(0);
pub(super) static LAST_FLUSH_MS: AtomicU64 = AtomicU64::new(0);
/// Theoretical time of the next forward slot (GCRA "TAT"), zero when idle.
/// Advanced from the previous slot rather than the actual (late) flush time,
/// so watchdog wake-up overshoot cannot drag the forwarded rate below the
/// setting (measured 411 Hz at a 500 Hz setting, 729 Hz at 1,000 Hz).
pub(super) static FLUSH_SLOT_US: AtomicU64 = AtomicU64::new(0);
/// Absolute monotonic deadline for the currently pending motion window.
/// Zero means no motion is armed. Producers only wake the watchdog when
/// they win the 0 → deadline transition, avoiding one scheduler unpark per
/// raw hardware event.
pub(super) static NEXT_FLUSH_DEADLINE_US: AtomicU64 = AtomicU64::new(0);
pub(super) static FLUSH_WATCHDOG_STARTED: AtomicBool = AtomicBool::new(false);
pub(super) static FLUSH_WATCHDOG_THREAD: OnceLock<thread::Thread> = OnceLock::new();
pub(super) static FLUSH_FWD_COUNT: AtomicI32 = AtomicI32::new(0);
#[cfg(test)]
pub(super) static FLUSH_WATCHDOG_WAKEUPS: AtomicU64 = AtomicU64::new(0);
#[cfg(test)]
pub(super) static FLUSH_WATCHDOG_UNPARKS: AtomicU64 = AtomicU64::new(0);
#[cfg(test)]
pub(super) static FLUSH_FWD_DISTANCE_X: AtomicI64 = AtomicI64::new(0);

/// Idle window after which a negative `VIRT_X` drift is snapped back to 0
/// by the watchdog safety net.
pub(super) const REMOTE_IDLE_SNAP_MS: u64 = 1_000;

/// Returns true when accumulated negative `VIRT_X` drift should be snapped
/// back to 0: it has gone negative AND the mouse has been idle (no flush)
/// for at least `REMOTE_IDLE_SNAP_MS`. `last_flush` of 0 means "never
/// flushed" and must NOT trigger a snap.
///
/// Behavioral edge: a user who drags partway back toward the exit threshold
/// and then PAUSES (>= REMOTE_IDLE_SNAP_MS) has their negative progress
/// reset — intended; a pause is treated as "exit not committed", while a
/// continuous backward drag still crosses the threshold and exits correctly.
pub(super) fn should_snap_virt_x(virt_x: i32, last_flush: u64, now: u64) -> bool {
    virt_x < 0 && last_flush != 0 && now.saturating_sub(last_flush) >= REMOTE_IDLE_SNAP_MS
}

pub(super) fn monotonic_us() -> u64 {
    static START: OnceLock<std::time::Instant> = OnceLock::new();
    // Reserve zero as the "not armed / never flushed" sentinel.
    START
        .get_or_init(std::time::Instant::now)
        .elapsed()
        .as_micros()
        .min((u64::MAX - 1) as u128) as u64
        + 1
}

/// Atomically drain `PENDING_DX/DY` and forward the combined delta.
/// Skips no-op events when both axes are zero.
pub(super) fn flush_pending_motion(now_us: u64) {
    let dx = PENDING_DX.swap(0, Ordering::AcqRel);
    let dy = PENDING_DY.swap(0, Ordering::AcqRel);
    if dx == 0 && dy == 0 {
        return;
    }
    let flush_us = crate::target_flush_us();
    let slot = FLUSH_SLOT_US.load(Ordering::Acquire);
    FLUSH_SLOT_US.store(
        crate::next_flush_slot(slot, now_us, flush_us),
        Ordering::Release,
    );
    LAST_FLUSH_MS.store(crate::now_ms(), Ordering::Release);
    #[cfg(test)]
    FLUSH_FWD_DISTANCE_X.fetch_add(dx as i64, Ordering::Relaxed);
    sink_send(InputEvent::MouseMove { dx, dy });
    crate::bump_fwd_events();
    let n = FLUSH_FWD_COUNT.fetch_add(1, Ordering::Relaxed);
    if n % 100 == 0 {
        debug!(dx, dy, n, "win coalesced motion forward");
    }
}

pub(super) fn pending_motion_exists() -> bool {
    PENDING_DX.load(Ordering::Acquire) != 0 || PENDING_DY.load(Ordering::Acquire) != 0
}

/// Arm one absolute deadline for the current pending window. Returns true
/// only for the producer that changed the state from idle to armed.
pub(super) fn arm_pending_motion(now_us: u64) -> bool {
    if !pending_motion_exists() || NEXT_FLUSH_DEADLINE_US.load(Ordering::Acquire) != 0 {
        return false;
    }
    let flush_us = crate::target_flush_us();
    let deadline = crate::flush_deadline(FLUSH_SLOT_US.load(Ordering::Acquire), now_us, flush_us);
    NEXT_FLUSH_DEADLINE_US
        .compare_exchange(0, deadline, Ordering::AcqRel, Ordering::Acquire)
        .is_ok()
}

pub(super) fn wake_motion_flush_watchdog() {
    if let Some(thread) = FLUSH_WATCHDOG_THREAD.get() {
        #[cfg(test)]
        FLUSH_WATCHDOG_UNPARKS.fetch_add(1, Ordering::Relaxed);
        thread.unpark();
    }
}

/// Flush when the absolute deadline is due. The CAS ensures the raw-input
/// callback and watchdog can race without double-dispatching. A producer
/// arriving during the drain is re-armed after the swap, preventing a final
/// fragment from being stranded.
pub(super) fn flush_pending_motion_if_due(now_us: u64) -> bool {
    let deadline = NEXT_FLUSH_DEADLINE_US.load(Ordering::Acquire);
    if deadline == 0 || now_us < deadline {
        return false;
    }
    if NEXT_FLUSH_DEADLINE_US
        .compare_exchange(deadline, 0, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        return false;
    }

    flush_pending_motion(now_us);
    let rearm_now = monotonic_us();
    if arm_pending_motion(rearm_now) {
        wake_motion_flush_watchdog();
    }
    true
}

pub(super) fn queue_pending_motion(dx: i32, dy: i32) {
    if dx == 0 && dy == 0 {
        return;
    }
    PENDING_DX.fetch_add(dx, Ordering::AcqRel);
    PENDING_DY.fetch_add(dy, Ordering::AcqRel);

    let now_us = monotonic_us();
    let newly_armed = arm_pending_motion(now_us);
    let flushed = flush_pending_motion_if_due(now_us);
    if newly_armed && !flushed {
        wake_motion_flush_watchdog();
    }
}

pub(super) fn remote_motion_axes(side: crate::PeerSide, dx: i32, dy: i32) -> (i32, i32) {
    match side {
        crate::PeerSide::Right => (dx, dy),
        crate::PeerSide::Left => (-dx, dy),
        crate::PeerSide::Top => (-dy, dx),
        crate::PeerSide::Bottom => (dy, dx),
    }
}

pub(super) fn peer_depth_extent(side: crate::PeerSide) -> i32 {
    match side {
        crate::PeerSide::Right | crate::PeerSide::Left => PEER_W.load(Ordering::Relaxed),
        crate::PeerSide::Top | crate::PeerSide::Bottom => PEER_H.load(Ordering::Relaxed),
    }
    .max(1)
}

/// Advance the source-side virtual cursor by the exact relative delta that is
/// sent to the peer. Keeping edge detection in the same coordinate stream as
/// peer injection prevents DPI, acceleration, and anchor-warp differences
/// from making a small reverse movement look like a complete edge crossing.
pub(super) fn advance_remote_virtual_cursor(dx: i32, dy: i32) -> i32 {
    let side = crate::peer_side();
    let (depth_delta, lateral_delta) = remote_motion_axes(side, dx, dy);
    let peer_extent = peer_depth_extent(side);
    let next_depth = crate::clamp_remote_depth(
        VIRT_X.load(Ordering::Relaxed).saturating_add(depth_delta),
        peer_extent - 1,
        EXIT_BUFFER_PX,
        crate::remote_input_locked(),
    );
    VIRT_X.store(next_depth, Ordering::Relaxed);
    VIRT_Y.fetch_add(lateral_delta, Ordering::Relaxed);
    next_depth
}

/// Keep the Raw Input route aligned with the cursor displacement visibly
/// applied on the peer. Game Drive forwards motion without edge switching, so
/// it deliberately bypasses this cursor-crossing state machine.
pub(super) fn track_raw_remote_motion(dx: i32, dy: i32) -> bool {
    CURSOR_MODE.load(Ordering::Acquire) == MODE_REMOTE
        && advance_remote_virtual_cursor(dx, dy) <= -EXIT_BUFFER_PX
        && !crate::peer_controls_exit()
}

/// Spawn the event-driven flush thread once. It parks with zero polling while
/// input stays local, then uses the configured high-resolution flush window
/// only while motion is actively being forwarded. A final short movement still
/// wakes the thread, so residual deltas cannot sit in the accumulator.
pub(super) fn start_motion_flush_watchdog() {
    if FLUSH_WATCHDOG_STARTED.swap(true, Ordering::AcqRel) {
        return;
    }
    if let Err(e) = thread::Builder::new()
        .name("win-motion-flush".into())
        .spawn(|| {
            let _ = FLUSH_WATCHDOG_THREAD.set(thread::current());
            loop {
                while !forwarding_active() {
                    thread::park();
                    #[cfg(test)]
                    FLUSH_WATCHDOG_WAKEUPS.fetch_add(1, Ordering::Relaxed);
                }

                // The default Windows scheduler tick is ~15.6 ms. Raise it
                // only for an active remote-driving interval, then release it
                // as soon as control returns local.
                let timer_guard = crate::HighResTimer::acquire();
                while forwarding_active() {
                    let now_us = monotonic_us();
                    let deadline = NEXT_FLUSH_DEADLINE_US.load(Ordering::Acquire);
                    let wait = if deadline != 0 {
                        std::time::Duration::from_micros(deadline.saturating_sub(now_us))
                    } else {
                        std::time::Duration::from_millis(REMOTE_IDLE_SNAP_MS)
                    };
                    thread::park_timeout(wait);
                    #[cfg(test)]
                    FLUSH_WATCHDOG_WAKEUPS.fetch_add(1, Ordering::Relaxed);

                    if !forwarding_active() {
                        break;
                    }
                    let now_us = monotonic_us();
                    flush_pending_motion_if_due(now_us);
                    let now = crate::now_ms();
                    let last = LAST_FLUSH_MS.load(Ordering::Relaxed);
                    // Safety net: if VIRT_X has drifted negative while the
                    // mouse has been idle, snap it back to zero.
                    if should_snap_virt_x(VIRT_X.load(Ordering::Relaxed), last, now) {
                        VIRT_X.store(0, Ordering::Relaxed);
                    }
                }
                drop(timer_guard);
            }
        })
    {
        warn!(error = %e, "failed to spawn motion flush watchdog");
        FLUSH_WATCHDOG_STARTED.store(false, Ordering::Release);
    }
}

/// Per-event delta cap used in the WH_MOUSE_LL fallback path. The fallback
/// fires whenever raw input goes stale for >`RAW_INPUT_STALE_MS`, which on
/// real hardware happens at **motion onset** after each pause — the user
/// stops aiming for a moment, then flicks. The first event(s) of that
/// flick come through the hook before raw input resumes.
///
/// The cap was originally 30 px to prevent a single coalesced burst from
/// teleporting the peer cursor. That value is fine for desktop cursor work
/// but **brutally clips game flicks**: an observed hook event of -964 px
/// (a fast aim swing) got clamped to -30 px, throwing away 97% of the
/// movement. The user experiences this as a micro-stutter / dead zone at
/// the start of every aim swing — *not* a "low rate" problem (raw input is
/// firing fine during continuous motion), just the first event of each
/// burst getting truncated.
///
/// 1500 px allows realistic fast flicks (~94000 px/s at 60 Hz hook cadence)
/// while still preventing pathologically large teleports from genuine
/// driver glitches. A real mouse can't physically produce a single 60-Hz
/// delta beyond a few thousand pixels.
pub(super) const MAX_DELTA_PX: i32 = 1500;

pub(super) fn sink_send(ev: InputEvent) {
    if let Some(s) = EVENT_SINK.get()
        && let Some(cb) = s.lock().as_ref()
    {
        cb(ev);
    }
}
