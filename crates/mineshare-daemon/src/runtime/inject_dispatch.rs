use std::collections::{HashSet, VecDeque};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::Duration;

use anyhow::{Context, Result};
use mineshare_input::{Button, InputEvent, InputInject};
use parking_lot::{Condvar, Mutex};
use tracing::warn;

use super::*;
#[allow(unused_imports)]
use super::{handshake::*, reconnect::*, session::*, stats::*};

pub(super) struct InjectDispatcher {
    pub(super) queue: Arc<InjectQueue>,
    pub(super) worker: Option<thread::JoinHandle<()>>,
}

pub(super) struct PendingInject {
    pub(super) event: InputEvent,
    pub(super) merged_motion: bool,
    pub(super) queued_at: std::time::Instant,
}

pub(super) struct InjectQueue {
    pub(super) pending: Mutex<VecDeque<PendingInject>>,
    pub(super) wake: Condvar,
    pub(super) stopped: AtomicBool,
}

pub(super) struct MotionPacer {
    pub(super) next_deadline: Option<std::time::Instant>,
}

impl MotionPacer {
    pub(super) fn new() -> Self {
        Self {
            next_deadline: None,
        }
    }

    pub(super) fn wait_before_motion(&mut self, queue: &InjectQueue) {
        let now = std::time::Instant::now();
        let interval = receive_pacing_interval();
        let (wait, next) = motion_pacing_step(now, self.next_deadline, interval);
        if !wait.is_zero() {
            let deadline = now + wait;
            let mut pending = queue.pending.lock();
            while !queue.stopped.load(Ordering::Acquire)
                && !pending
                    .iter()
                    .any(|entry| pointer_lane(entry.event).is_none())
                && std::time::Instant::now() < deadline
            {
                queue.wake.wait_for(
                    &mut pending,
                    deadline.saturating_duration_since(std::time::Instant::now()),
                );
            }
            if queue.stopped.load(Ordering::Acquire)
                || pending
                    .iter()
                    .any(|entry| pointer_lane(entry.event).is_none())
            {
                self.next_deadline = Some(std::time::Instant::now() + interval);
                return;
            }
            // Only an uninterrupted wait says anything about timer resolution.
            crate::input_timing::PACER_OVERSHOOT
                .record(std::time::Instant::now().saturating_duration_since(deadline));
        }
        self.next_deadline = Some(next);
    }
}

/// The receiver spreads catch-up bursts at the slider ceiling, not its own
/// mouse-rate setting: the sender's capture loop already enforces the rate
/// chosen where the mouse is attached.
///
/// Exception (user choice, lower CPU over latency): while a game receives true
/// relative `SendInput` moves, each call costs ~0.4-0.65 ms, so pacing at
/// 1 kHz kept the inject thread 45-65% busy. Then follow this machine's own
/// mouse-rate setting instead.
pub(super) fn receive_pacing_interval() -> Duration {
    receive_pacing_interval_for(
        mineshare_input::relative_mouse_injection_active(),
        mineshare_input::target_flush_us(),
    )
}

pub(super) fn receive_pacing_interval_for(
    relative_injection: bool,
    local_flush_us: u64,
) -> Duration {
    let ceiling = mineshare_input::MAX_MOUSE_RATE_FLUSH_US;
    Duration::from_micros(if relative_injection {
        local_flush_us.max(ceiling)
    } else {
        ceiling
    })
}

/// Absolute-deadline pacing with one interval of burst tolerance (GCRA): an
/// idle worker dispatches immediately, while a sustained catch-up burst is
/// spread at the configured mouse rate. Advancing from the previous deadline
/// avoids drift; resetting when late avoids accumulating debt after the user
/// pauses.
///
/// The tolerance matters because the sender flushes at the same rate the
/// receiver paces at. With zero tolerance, any sample arriving a little early
/// waits for its deadline, and since the next sample is just as early the
/// stream phase-locks into waiting up to a whole interval on every sample
/// (measured p50 ~1 ms / p95 ~2 ms at 500 Hz). One interval of slack lets an
/// on-rate stream through unchanged while the long-run rate stays capped.
pub(super) fn motion_pacing_step(
    now: std::time::Instant,
    next_deadline: Option<std::time::Instant>,
    interval: Duration,
) -> (Duration, std::time::Instant) {
    match next_deadline {
        Some(deadline) if deadline > now + interval => {
            (deadline - interval - now, deadline + interval)
        }
        Some(deadline) if deadline > now => (Duration::ZERO, deadline + interval),
        _ => (Duration::ZERO, now + interval),
    }
}

#[derive(Clone)]
pub(super) struct InjectSender {
    pub(super) queue: Arc<InjectQueue>,
}

/// Never turn an arbitrarily long sender backlog into one cursor jump. Four
/// adjacent samples still amortise AEAD/UDP overhead during a short scheduler
/// delay, while bounding spatial quantisation at 250 Hz for a 1,000 Hz source.
pub(super) const MAX_WIRE_MOTION_MERGE: usize = 4;
pub(super) const MAX_INJECT_QUEUE: usize = 1_024;
pub(super) const MAX_INJECT_AGE: Duration = Duration::from_millis(250);
/// Keep the raised timer briefly after the last motion so a pause between
/// strokes does not toggle the system-wide resolution on every flick.
pub(super) const HIGH_RES_TIMER_IDLE_RELEASE: Duration = Duration::from_secs(1);

pub(super) fn can_merge_wire_motion(merged_samples: usize) -> bool {
    merged_samples < MAX_WIRE_MOTION_MERGE
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum PointerLane {
    Mouse,
    Touchpad(u32),
}

pub(super) fn pointer_lane(event: InputEvent) -> Option<PointerLane> {
    match event {
        InputEvent::MouseMove { .. } => Some(PointerLane::Mouse),
        InputEvent::Touchpad(event) => event.coalescible_stream().map(PointerLane::Touchpad),
        InputEvent::MouseButton { .. } | InputEvent::Key { .. } | InputEvent::Scroll { .. } => None,
    }
}

pub(super) fn trailing_pointer_lane_index(
    pending: &VecDeque<PendingInject>,
    wanted: PointerLane,
) -> Option<usize> {
    pending
        .iter()
        .enumerate()
        .rev()
        .take_while(|(_, entry)| pointer_lane(entry.event).is_some())
        .find_map(|(index, entry)| (pointer_lane(entry.event) == Some(wanted)).then_some(index))
}

impl InjectSender {
    pub(super) fn send(&self, event: InputEvent) -> std::result::Result<(), &'static str> {
        if self.queue.stopped.load(Ordering::Acquire) {
            return Err("input inject queue stopped");
        }
        let mut pending = self.queue.pending.lock();
        if self.queue.stopped.load(Ordering::Acquire) {
            return Err("input inject queue stopped");
        }
        let was_empty = pending.is_empty();
        let mut coalesced = false;
        if let Some(lane) = pointer_lane(event)
            && let Some(index) = trailing_pointer_lane_index(&pending, lane)
        {
            let entry = &mut pending[index];
            match (&mut entry.event, event) {
                (
                    InputEvent::MouseMove { dx, dy },
                    InputEvent::MouseMove {
                        dx: next_dx,
                        dy: next_dy,
                    },
                ) => {
                    *dx = dx.saturating_add(next_dx);
                    *dy = dy.saturating_add(next_dy);
                    entry.merged_motion = true;
                    coalesced = true;
                }
                (InputEvent::Touchpad(current), InputEvent::Touchpad(next))
                    if current.can_coalesce_with(&next) =>
                {
                    *current = next;
                    entry.merged_motion = false;
                    coalesced = true;
                }
                _ => {}
            }
        }
        if !coalesced {
            if pending.len() >= MAX_INJECT_QUEUE {
                pending.clear();
                self.queue.stopped.store(true, Ordering::Release);
                self.queue.wake.notify_all();
                return Err("input inject overload; ending session to release held input");
            }
            pending.push_back(PendingInject {
                event,
                merged_motion: false,
                queued_at: std::time::Instant::now(),
            });
        }
        drop(pending);
        if was_empty || pointer_lane(event).is_none() {
            self.queue.wake.notify_one();
        }
        Ok(())
    }
}

impl InjectDispatcher {
    #[cfg(test)]
    pub(super) fn start(inject: Arc<dyn InputInject>, stats: Arc<SessionStats>) -> Result<Self> {
        Self::start_for_peer(inject, stats, None)
    }
    pub(super) fn start_for_peer(
        inject: Arc<dyn InputInject>,
        stats: Arc<SessionStats>,
        peer_id: Option<String>,
    ) -> Result<Self> {
        let queue = Arc::new(InjectQueue {
            pending: Mutex::new(VecDeque::new()),
            wake: Condvar::new(),
            stopped: AtomicBool::new(false),
        });
        let worker_queue = queue.clone();
        let worker = thread::Builder::new()
            .name("mineshare-input-inject".into())
            .spawn(move || {
                raise_input_thread_priority();
                let mut motion_pacer = MotionPacer::new();
                // 1 ms timer only while motion is flowing, so pacing waits are
                // not rounded up to the default ~15.6 ms Windows tick.
                let mut timer: Option<mineshare_input::HighResTimer> = None;
                let mut last_motion = std::time::Instant::now();
                loop {
                    let entry = {
                        let mut pending = worker_queue.pending.lock();
                        while pending.is_empty() && !worker_queue.stopped.load(Ordering::Acquire) {
                            if timer.is_some() {
                                let idle = last_motion.elapsed();
                                if idle >= HIGH_RES_TIMER_IDLE_RELEASE {
                                    timer = None;
                                    continue;
                                }
                                worker_queue
                                    .wake
                                    .wait_for(&mut pending, HIGH_RES_TIMER_IDLE_RELEASE - idle);
                            } else {
                                worker_queue.wake.wait(&mut pending);
                            }
                        }
                        if worker_queue.stopped.load(Ordering::Acquire) {
                            break;
                        }
                        pending.pop_front()
                    };
                    if let Some(entry) = entry {
                        if entry.queued_at.elapsed() > MAX_INJECT_AGE {
                            worker_queue.stopped.store(true, Ordering::Release);
                            worker_queue.pending.lock().clear();
                            warn!("input injection exceeded its age limit; releasing session");
                            break;
                        }
                        if matches!(entry.event, InputEvent::MouseMove { .. }) {
                            if timer.is_none() {
                                timer = Some(mineshare_input::HighResTimer::acquire());
                            }
                            last_motion = std::time::Instant::now();
                            motion_pacer.wait_before_motion(&worker_queue);
                        }
                        if worker_queue.stopped.load(Ordering::Acquire) {
                            break;
                        }
                        crate::input_timing::INJECT_QUEUE_AGE.record(entry.queued_at.elapsed());
                        let inject_started = std::time::Instant::now();
                        let dispatch = || {
                            dispatch_inject_event(
                                &*inject,
                                &stats,
                                entry.event,
                                entry.merged_motion,
                            )
                        };
                        let injected = if let Some(id) = peer_id.as_deref() {
                            peer_routes::inject_if_active(id, entry.event, dispatch)
                        } else {
                            dispatch()
                        };
                        crate::input_timing::INJECT_CALL.record(inject_started.elapsed());
                        if !injected {
                            worker_queue.stopped.store(true, Ordering::Release);
                            worker_queue.pending.lock().clear();
                            break;
                        }
                    }
                }
            })
            .context("spawn input inject worker")?;
        Ok(Self {
            queue,
            worker: Some(worker),
        })
    }

    pub(super) fn sender(&self) -> InjectSender {
        InjectSender {
            queue: self.queue.clone(),
        }
    }

    pub(super) fn stop(mut self) {
        // Change the predicate while holding the same mutex used by
        // `Condvar::wait`, otherwise a worker can observe `false`, then miss
        // the notify just before it actually parks.
        let pending = self.queue.pending.lock();
        self.queue.stopped.store(true, Ordering::Release);
        self.queue.wake.notify_all();
        drop(pending);
        if let Some(worker) = self.worker.take()
            && worker.join().is_err()
        {
            warn!("input inject worker panicked during shutdown");
        }
    }
}

#[cfg(target_os = "windows")]
pub(super) fn raise_input_thread_priority() {
    use windows_sys::Win32::System::Threading::{
        GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_HIGHEST,
    };
    let ok = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST) };
    if ok == 0 {
        warn!("failed to raise input inject thread priority");
    }
}

#[cfg(not(target_os = "windows"))]
pub(super) fn raise_input_thread_priority() {
    // Realtime on Linux (via rtkit); a no-op elsewhere or when refused.
    mineshare_input::promote_current_thread_realtime("input-inject");
}

pub(super) fn dispatch_inject_event(
    inject: &dyn InputInject,
    stats: &SessionStats,
    event: InputEvent,
    merged_motion: bool,
) -> bool {
    if matches!(event, InputEvent::Touchpad(touchpad) if !touchpad.is_terminal())
        && !mineshare_input::peer_in_remote()
        && !mineshare_input::is_game_receiving()
    {
        return true;
    }
    // A single untrusted/pathological delta still passes through `dispatch`
    // and its safety clamp. A sum of several already-validated motion events
    // must keep its full distance; clamping the merged result would make the
    // remote cursor fall short after every network burst.
    let result = match (event, merged_motion) {
        (InputEvent::MouseMove { dx, dy }, true) => inject.mouse_move_rel(dx, dy),
        (event, _) => inject.dispatch(event),
    };
    if let Err(e) = result {
        warn!(error = %e, "inject failed");
        stats.inject_errs.fetch_add(1, Ordering::Relaxed);
        false
    } else {
        stats.injected.fetch_add(1, Ordering::Relaxed);
        true
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ControlCollisionAction {
    AcceptPeer,
    KeepLocal,
    YieldToPeer,
}

/// Resolve the only ambiguous ownership transition: both endpoints crossing
/// their peer-facing edge before either `TakeControl` reaches the other.
///
/// Noise static public keys are stable, authenticated, and known to both
/// endpoints, so ordering them gives both sides the same winner without an
/// extra network round trip. The lower key wins only during a collision;
/// ordinary, uncontested handovers are unaffected.
pub(super) fn control_collision_action(
    local_is_driving: bool,
    local_has_priority: bool,
) -> ControlCollisionAction {
    if !local_is_driving {
        ControlCollisionAction::AcceptPeer
    } else if local_has_priority {
        ControlCollisionAction::KeepLocal
    } else {
        ControlCollisionAction::YieldToPeer
    }
}

#[derive(Default)]
pub(super) struct InputReceiveOrdering {
    pub(super) last_event_seq: Option<u64>,
    pub(super) last_held_state_event_seq: Option<u64>,
    pub(super) last_snapshot_seq: Option<u64>,
    pub(super) held_state_event_floor: u64,
}

impl InputReceiveOrdering {
    pub(super) fn accept_event(&mut self, seq: u64, event: InputEvent) -> bool {
        let changes_held_state = matches!(
            event,
            InputEvent::Key { .. } | InputEvent::MouseButton { .. }
        );
        if self.last_event_seq.is_some_and(|last| seq <= last)
            || (changes_held_state && seq < self.held_state_event_floor)
        {
            return false;
        }
        self.last_event_seq = Some(seq);
        if changes_held_state {
            self.last_held_state_event_seq = Some(seq);
        }
        true
    }

    pub(super) fn accept_snapshot(&mut self, seq: u64, after_input_seq: u64) -> bool {
        if self.last_snapshot_seq.is_some_and(|last| seq <= last) {
            return false;
        }
        self.last_snapshot_seq = Some(seq);
        self.held_state_event_floor = self.held_state_event_floor.max(after_input_seq);

        // Held-input snapshots do not describe pointer motion, touchpad
        // contacts, or scroll. Those high-rate packets must not invalidate a
        // Shift/button repair merely because they arrived first. Only a newer
        // key/button edge can make the snapshot stale for held-state purposes.
        self.last_held_state_event_seq
            .is_none_or(|last| last < after_input_seq)
    }
}

pub(super) const INPUT_STATE_HEARTBEAT_TICKS: u8 = 20;

pub(super) fn should_send_input_state(
    changed: bool,
    any_held: bool,
    repeats_remaining: u8,
    heartbeat_due: bool,
) -> bool {
    changed || any_held || repeats_remaining > 0 || heartbeat_due
}

pub(super) fn retry_stale_owned_input(inject: &dyn InputInject) -> Result<()> {
    inject.release_all_held()
}

/// A snapshot can observe a freshly-held key just before the sender's input
/// task numbers and emits that key-down edge. In that order, the snapshot
/// correctly restores the key but the late live edge would type it again.
/// Remember only press corrections so the first matching live press is
/// treated as the already-applied edge; subsequent typematic repeats pass.
#[derive(Default)]
pub(super) struct SnapshotPressDeduper {
    pub(super) keys: HashSet<u16>,
    pub(super) buttons: HashSet<Button>,
}

impl SnapshotPressDeduper {
    pub(super) fn observe_snapshot_correction(&mut self, event: InputEvent) {
        match event {
            InputEvent::Key { code, down } => {
                if down {
                    self.keys.insert(code.0);
                } else {
                    self.keys.remove(&code.0);
                }
            }
            InputEvent::MouseButton { btn, down } => {
                if down {
                    self.buttons.insert(btn);
                } else {
                    self.buttons.remove(&btn);
                }
            }
            InputEvent::MouseMove { .. } | InputEvent::Scroll { .. } | InputEvent::Touchpad(_) => {}
        }
    }

    pub(super) fn suppress_live_event(&mut self, event: InputEvent) -> bool {
        match event {
            InputEvent::Key { code, down } => {
                if down {
                    self.keys.remove(&code.0)
                } else {
                    self.keys.remove(&code.0);
                    false
                }
            }
            InputEvent::MouseButton { btn, down } => {
                if down {
                    self.buttons.remove(&btn)
                } else {
                    self.buttons.remove(&btn);
                    false
                }
            }
            InputEvent::MouseMove { .. } | InputEvent::Scroll { .. } | InputEvent::Touchpad(_) => {
                false
            }
        }
    }
}
