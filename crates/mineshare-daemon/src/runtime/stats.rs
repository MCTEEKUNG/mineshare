use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::Result;
use mineshare_audio::{AudioFrame, AudioPlayback};
use mineshare_input::InputInject;

pub(super) const ECHO_GUARD_MS: u64 = 500;
pub(super) const ECHO_TRIGGER_MIN_BYTES: usize = 12;
pub(super) const DTX_COMFORT_NOISE_MAX_BYTES: usize = 3;
pub(super) static LAST_PEER_SYSOUT_AT_MS: AtomicU64 = AtomicU64::new(0);

pub(super) fn legacy_echo_guard_policy(
    is_windows: bool,
    stream: mineshare_audio::StreamKind,
    opus_bytes: usize,
    route_enabled: bool,
    enqueue_accepted: bool,
) -> bool {
    !is_windows
        && matches!(stream, mineshare_audio::StreamKind::SysOut)
        && opus_bytes >= ECHO_TRIGGER_MIN_BYTES
        && route_enabled
        && enqueue_accepted
}

pub(super) fn should_arm_sysout_echo_guard(
    stream: mineshare_audio::StreamKind,
    opus_bytes: usize,
    route_enabled: bool,
    enqueue_accepted: bool,
) -> bool {
    legacy_echo_guard_policy(
        cfg!(target_os = "windows"),
        stream,
        opus_bytes,
        route_enabled,
        enqueue_accepted,
    )
}

pub(super) fn should_suppress_outbound_sysout(last_peer_sysout_ms: u64, current_ms: u64) -> bool {
    !cfg!(target_os = "windows")
        && last_peer_sysout_ms != 0
        && current_ms.saturating_sub(last_peer_sysout_ms) < ECHO_GUARD_MS
}

pub(super) fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Moves synchronous OS injection off the UDP receive task.
///
/// Windows input injection can briefly block while low-level hooks process a
/// `SendInput` call. Keeping that work in the socket reader turns a normal
/// network delivery burst into a long queue of stale pointer updates, with key
/// events trapped behind them. The dedicated worker keeps draining UDP at
/// network speed and coalesces each continuous pointer lane until the next
/// discrete input barrier.

#[derive(Default)]
pub(super) struct SessionStats {
    pub(super) sent_pkts: AtomicU64,
    pub(super) sent_bytes: AtomicU64,
    pub(super) recv_pkts: AtomicU64,
    pub(super) recv_bytes: AtomicU64,
    pub(super) injected: AtomicU64,
    pub(super) inject_errs: AtomicU64,
    pub(super) decrypt_errs: AtomicU64,
    pub(super) audio_recv: AtomicU64,
}

#[derive(Default, Clone, Copy)]
pub(super) struct StatsSnapshot {
    pub(super) sent_pkts: u64,
    pub(super) sent_bytes: u64,
    pub(super) recv_pkts: u64,
    pub(super) recv_bytes: u64,
    pub(super) injected: u64,
    pub(super) inject_errs: u64,
    pub(super) decrypt_errs: u64,
    pub(super) audio_recv: u64,
}

impl SessionStats {
    pub(super) fn snapshot(&self) -> StatsSnapshot {
        StatsSnapshot {
            sent_pkts: self.sent_pkts.load(Ordering::Relaxed),
            sent_bytes: self.sent_bytes.load(Ordering::Relaxed),
            recv_pkts: self.recv_pkts.load(Ordering::Relaxed),
            recv_bytes: self.recv_bytes.load(Ordering::Relaxed),
            injected: self.injected.load(Ordering::Relaxed),
            inject_errs: self.inject_errs.load(Ordering::Relaxed),
            decrypt_errs: self.decrypt_errs.load(Ordering::Relaxed),
            audio_recv: self.audio_recv.load(Ordering::Relaxed),
        }
    }
}

impl StatsSnapshot {
    pub(super) fn delta(&self, prev: &StatsSnapshot) -> StatsSnapshot {
        StatsSnapshot {
            sent_pkts: self.sent_pkts.saturating_sub(prev.sent_pkts),
            sent_bytes: self.sent_bytes.saturating_sub(prev.sent_bytes),
            recv_pkts: self.recv_pkts.saturating_sub(prev.recv_pkts),
            recv_bytes: self.recv_bytes.saturating_sub(prev.recv_bytes),
            injected: self.injected.saturating_sub(prev.injected),
            inject_errs: self.inject_errs.saturating_sub(prev.inject_errs),
            decrypt_errs: self.decrypt_errs.saturating_sub(prev.decrypt_errs),
            audio_recv: self.audio_recv.saturating_sub(prev.audio_recv),
        }
    }
}

/// No-op inject used as a fallback when the platform implementation can't
/// initialise (e.g. no GUI session, or `/dev/uinput` permission denied).
pub(super) struct NullInject;

impl InputInject for NullInject {
    fn mouse_move_rel(&self, _dx: i32, _dy: i32) -> Result<()> {
        Ok(())
    }
    fn mouse_button(&self, _btn: mineshare_input::Button, _down: bool) -> Result<()> {
        Ok(())
    }
    fn key(&self, _code: mineshare_input::KeyCode, _down: bool) -> Result<()> {
        Ok(())
    }
    fn scroll(&self, _dx: f32, _dy: f32) -> Result<()> {
        Ok(())
    }
}

/// No-op playback used when audio output isn't available (no default
/// device, or running headless). Drops every frame silently so the
/// daemon stays useful for input-only setups.
pub(super) struct NullPlayback;

impl AudioPlayback for NullPlayback {
    fn enqueue(
        &self,
        _session: &mineshare_audio::PlaybackSession,
        _frame: AudioFrame,
    ) -> Result<()> {
        Ok(())
    }
}

pub(super) struct PlaybackRoute {
    pub(super) backend: Arc<dyn AudioPlayback>,
    pub(super) session: Option<mineshare_audio::PlaybackSession>,
}

impl PlaybackRoute {
    pub(super) fn new(backend: Arc<dyn AudioPlayback>) -> Self {
        let session = Some(backend.begin_session());
        Self { backend, session }
    }

    pub(super) fn sync(&mut self, enabled: bool) {
        match (enabled, self.session.is_some()) {
            (true, false) => self.session = Some(self.backend.begin_session()),
            (false, true) => {
                if let Some(session) = self.session.take() {
                    self.backend.end_session(&session);
                }
            }
            _ => {}
        }
    }

    pub(super) fn enqueue(&self, frame: AudioFrame) -> Result<bool> {
        self.enqueue_with_gain(frame, 1.0)
    }

    pub(super) fn enqueue_with_gain(&self, frame: AudioFrame, gain: f32) -> Result<bool> {
        let Some(session) = self.session.as_ref() else {
            return Ok(false);
        };
        if gain <= 0.001 {
            return Ok(false);
        }
        self.backend.enqueue_with_gain(session, frame, gain)?;
        Ok(true)
    }
}

impl Drop for PlaybackRoute {
    fn drop(&mut self) {
        if let Some(session) = self.session.take() {
            self.backend.end_session(&session);
        }
    }
}
