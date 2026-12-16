use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicU64, Ordering};

use parking_lot::Mutex;
use tokio::sync::mpsc::UnboundedSender;

use crate::lock_control::{
    self, end_local_control, end_peer_control, publish_local_control, reset as reset_lock_control,
};
use crate::routing::GLOBAL_ROUTING;
use crate::settings::{is_game_driving, is_game_receiving, is_input_locked, set_game_drive};
use crate::types::{
    GameDrive, InputCapture, InputEvent, InputInject, PeerSide, RECEIVER_EDGE_CAPABILITY,
    RemoteEvent,
};

static FILE_PASTE: std::sync::OnceLock<fn() -> bool> = std::sync::OnceLock::new();
static FILE_PASTE_INTERACTION: AtomicU64 = AtomicU64::new(0);
static PEER_TOUCHPAD_CAPABILITIES: AtomicU32 = AtomicU32::new(0);
static REMOTE_EVT_TX: Mutex<Option<UnboundedSender<RemoteEvent>>> = Mutex::new(None);
pub(crate) static PEER_SESSION_READY: AtomicBool = AtomicBool::new(false);
pub(crate) static PEER_IN_REMOTE: AtomicBool = AtomicBool::new(false);
static PEER_SIDE: AtomicU8 = AtomicU8::new(1); // Right

type PeerEdgeSelector = fn(PeerSide) -> bool;
static PEER_EDGE_SELECTOR: Mutex<Option<PeerEdgeSelector>> = Mutex::new(None);

pub fn file_paste_interaction() -> u64 {
    FILE_PASTE_INTERACTION.load(Ordering::Acquire)
}

pub(crate) fn note_paste_interaction() {
    FILE_PASTE_INTERACTION.fetch_add(1, Ordering::Release);
}

pub fn register_file_paste(handler: fn() -> bool) {
    let _ = FILE_PASTE.set(handler);
}

pub(crate) fn request_file_paste() -> bool {
    FILE_PASTE.get().is_some_and(|handler| handler())
}

pub(crate) fn paste_keys(
    ctrl_held: bool,
    mut emit: impl FnMut(crate::types::KeyCode, bool) -> anyhow::Result<()>,
) -> anyhow::Result<()> {
    let ctrl = crate::types::KeyCode(29);
    let v = crate::types::KeyCode(47);
    if !ctrl_held {
        emit(ctrl, true)?;
    }
    let press = emit(v, true);
    let release = emit(v, false);
    let modifier = if ctrl_held { Ok(()) } else { emit(ctrl, false) };
    press.and(release).and(modifier)
}

pub fn paste_window() -> Option<u64> {
    #[cfg(target_os = "windows")]
    return crate::windows::paste_window();
    #[cfg(target_os = "linux")]
    return crate::linux::paste_window();
    #[cfg(not(any(target_os = "windows", target_os = "linux")))]
    None
}

pub fn peer_controls_exit() -> bool {
    peer_touchpad_capabilities() & RECEIVER_EDGE_CAPABILITY != 0
}

pub fn local_touchpad_capabilities() -> u32 {
    #[cfg(target_os = "windows")]
    {
        crate::windows::touchpad_capabilities()
    }
    #[cfg(target_os = "linux")]
    {
        crate::linux::touchpad_capabilities()
    }
    #[cfg(not(any(target_os = "windows", target_os = "linux")))]
    {
        0
    }
}

pub fn set_peer_touchpad_capabilities(capabilities: u32) {
    PEER_TOUCHPAD_CAPABILITIES.store(capabilities, Ordering::Release);
}

pub fn peer_touchpad_capabilities() -> u32 {
    PEER_TOUCHPAD_CAPABILITIES.load(Ordering::Acquire)
}

pub fn local_screen_geometry() -> (u32, u32) {
    #[cfg(target_os = "windows")]
    {
        crate::windows::local_screen_geometry()
    }
    #[cfg(target_os = "linux")]
    {
        crate::linux::local_screen_geometry()
    }
    #[cfg(not(any(target_os = "windows", target_os = "linux")))]
    {
        (1920, 1080)
    }
}

pub(crate) fn peer_session_ready() -> bool {
    PEER_SESSION_READY.load(Ordering::Acquire)
}

pub(crate) fn can_enter_remote() -> bool {
    peer_session_ready() && !peer_in_remote() && !is_input_locked()
}

pub fn peer_side() -> PeerSide {
    match PEER_SIDE.load(Ordering::Acquire) {
        0 => PeerSide::Left,
        1 => PeerSide::Right,
        2 => PeerSide::Top,
        _ => PeerSide::Bottom,
    }
}

pub fn set_peer_side(side: PeerSide) {
    let prev = PEER_SIDE.swap(side as u8, Ordering::AcqRel);
    if prev != side as u8 {
        tracing::info!(?side, "peer side updated");
        #[cfg(target_os = "linux")]
        crate::linux::reset_after_side_change();
    }
}

pub fn set_remote_event_sender(tx: UnboundedSender<RemoteEvent>) {
    *REMOTE_EVT_TX.lock() = Some(tx);
    PEER_SESSION_READY.store(true, Ordering::Release);
}

pub fn clear_remote_event_sender() {
    PEER_SESSION_READY.store(false, Ordering::Release);
    *REMOTE_EVT_TX.lock() = None;
    reset_lock_control();
}

pub fn local_in_remote() -> bool {
    #[cfg(target_os = "windows")]
    {
        crate::windows::local_in_remote()
    }
    #[cfg(target_os = "linux")]
    {
        crate::linux::local_in_remote()
    }
    #[cfg(not(any(target_os = "windows", target_os = "linux")))]
    {
        false
    }
}

pub fn peer_in_remote() -> bool {
    PEER_IN_REMOTE.load(Ordering::Acquire)
}

pub fn set_peer_in_remote(v: bool) {
    if !v {
        end_peer_control();
    }
    PEER_IN_REMOTE.store(v, Ordering::Release);
    if v {
        GLOBAL_ROUTING
            .last_smart_to_peer
            .store(false, Ordering::Relaxed);
    }
}

#[cfg(any(target_os = "windows", test))]
pub(crate) fn reclaim_from_peer_hardware() -> bool {
    lock_control::reclaim_from_peer_hardware()
}

pub(crate) fn fire_remote_event(ev: RemoteEvent) {
    if let Some(tx) = REMOTE_EVT_TX.lock().as_ref() {
        let _ = tx.send(ev);
    }
}

pub fn toggle_game_drive() {
    if is_game_driving() || is_game_receiving() {
        set_game_drive(GameDrive::Off);
        end_local_control();
        end_peer_control();
        fire_remote_event(RemoteEvent::GameDriveStop);
    } else if peer_session_ready() {
        force_local_exit_remote();
        lock_control::set_input_locked(false);
        publish_local_control(true, || set_game_drive(GameDrive::Driving));
        if !peer_session_ready() {
            set_game_drive(GameDrive::Off);
        }
    }
}

pub fn force_local_exit_remote() {
    #[cfg(target_os = "windows")]
    {
        crate::windows::force_exit_remote();
    }
    #[cfg(target_os = "linux")]
    {
        crate::linux::force_exit_remote();
    }
}

pub fn on_peer_take_control(inject: &dyn InputInject) {
    #[cfg(target_os = "windows")]
    {
        crate::windows::on_peer_take_control();
        let _ = inject;
    }
    #[cfg(target_os = "linux")]
    {
        crate::linux::on_peer_take_control(inject);
    }
    #[cfg(not(any(target_os = "windows", target_os = "linux")))]
    {
        let _ = inject;
    }
}

pub fn set_peer_screen(w: u32, h: u32) {
    #[cfg(target_os = "windows")]
    {
        crate::windows::set_peer_screen(w, h);
    }
    #[cfg(target_os = "linux")]
    {
        crate::linux::set_peer_screen(w, h);
    }
    #[cfg(not(any(target_os = "windows", target_os = "linux")))]
    {
        let _ = (w, h);
    }
}

pub fn make_capture() -> anyhow::Result<Box<dyn InputCapture>> {
    #[cfg(target_os = "linux")]
    {
        Ok(Box::new(crate::linux::EvdevCapture::new()?))
    }
    #[cfg(target_os = "windows")]
    {
        Ok(Box::new(crate::windows::HookCapture::new()?))
    }
    #[cfg(not(any(target_os = "linux", target_os = "windows")))]
    {
        anyhow::bail!("input capture is not implemented on this platform")
    }
}

pub fn make_inject() -> anyhow::Result<Box<dyn InputInject>> {
    #[cfg(target_os = "linux")]
    {
        Ok(Box::new(crate::linux::UinputInject::new()?))
    }
    #[cfg(target_os = "windows")]
    {
        Ok(Box::new(crate::windows::EnigoInject::new()?))
    }
    #[cfg(not(any(target_os = "linux", target_os = "windows")))]
    {
        anyhow::bail!("input injection is not implemented on this platform")
    }
}

pub fn set_peer_edge_selector(selector: fn(PeerSide) -> bool) {
    *PEER_EDGE_SELECTOR.lock() = Some(selector);
}

pub(crate) fn select_peer_edge(side: PeerSide) -> bool {
    let selector = *PEER_EDGE_SELECTOR.lock();
    match selector {
        Some(selector) => selector(side),
        None => side == peer_side(),
    }
}

pub fn remote_text_for_key(event: InputEvent) -> Option<String> {
    let InputEvent::Key { code, down: true } = event else {
        return None;
    };
    #[cfg(target_os = "windows")]
    {
        crate::windows::remote_text_for_key(code)
    }
    #[cfg(target_os = "linux")]
    {
        crate::linux::remote_text_for_key(code)
    }
    #[cfg(not(any(target_os = "windows", target_os = "linux")))]
    {
        let _ = code;
        None
    }
}

pub fn remote_text_for_received_key(
    event: InputEvent,
    state: &crate::types::ForwardedInputState,
) -> Option<String> {
    let InputEvent::Key { code, down: true } = event else {
        return None;
    };
    #[cfg(target_os = "windows")]
    {
        crate::windows::remote_text_for_received_key(code, state)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (code, state);
        remote_text_for_key(event)
    }
}
