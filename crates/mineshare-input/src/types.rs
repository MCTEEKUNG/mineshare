use serde::{Deserialize, Serialize};

use crate::lock_control::{LockReply, LockRequest};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Button {
    Left,
    Right,
    Middle,
    X1,
    X2,
}

pub(crate) fn btn_index(btn: Button) -> usize {
    match btn {
        Button::Left => 0,
        Button::Right => 1,
        Button::Middle => 2,
        Button::X1 => 3,
        Button::X2 => 4,
    }
}

/// Linux KEY_* numbering (also matches PS/2 set-1 scan codes for common keys).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyCode(pub u16);

pub const MAX_TOUCHPAD_CONTACTS: usize = 5;

/// Device-relative contact position. Both axes cover the complete physical
/// touchpad range, independent of either computer's DPI or display layout.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TouchpadContact {
    pub id: u32,
    pub x: u16,
    pub y: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TouchpadAction {
    Tap,
    Press,
    Release,
}

/// Authoritative Precision Touchpad stream carried over the encrypted input
/// datagram channel. A frame contains the complete active-contact snapshot;
/// receivers derive DOWN/UPDATE/UP transitions from consecutive snapshots so
/// the next delivered frame repairs a lost UDP begin/update packet.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TouchpadEvent {
    Frame {
        stream_id: u32,
        count: u8,
        contacts: [TouchpadContact; MAX_TOUCHPAD_CONTACTS],
        terminal: bool,
    },
    Action {
        fingers: u8,
        action: TouchpadAction,
    },
}

impl TouchpadEvent {
    pub fn frame(stream_id: u32, contacts: &[TouchpadContact], terminal: bool) -> Option<Self> {
        if contacts.len() > MAX_TOUCHPAD_CONTACTS
            || (terminal && !contacts.is_empty())
            || (!terminal && contacts.is_empty())
        {
            return None;
        }
        let mut packed = [TouchpadContact::default(); MAX_TOUCHPAD_CONTACTS];
        packed[..contacts.len()].copy_from_slice(contacts);
        Some(Self::Frame {
            stream_id,
            count: contacts.len() as u8,
            contacts: packed,
            terminal,
        })
    }

    pub fn terminal(stream_id: u32) -> Self {
        Self::Frame {
            stream_id,
            count: 0,
            contacts: [TouchpadContact::default(); MAX_TOUCHPAD_CONTACTS],
            terminal: true,
        }
    }

    pub fn contacts(&self) -> Option<&[TouchpadContact]> {
        match self {
            Self::Frame {
                count,
                contacts,
                terminal,
                ..
            } => {
                let count = usize::from(*count);
                (count <= MAX_TOUCHPAD_CONTACTS
                    && ((*terminal && count == 0) || (!*terminal && count > 0)))
                    .then(|| &contacts[..count])
            }
            Self::Action { .. } => None,
        }
    }

    pub fn coalescible_stream(&self) -> Option<u32> {
        match self {
            Self::Frame {
                stream_id,
                terminal: false,
                ..
            } if self.contacts().is_some() => Some(*stream_id),
            _ => None,
        }
    }

    pub fn is_terminal(&self) -> bool {
        matches!(self, Self::Frame { terminal: true, .. })
    }

    /// Preserve contact changes so a receiver can finish a gesture when a
    /// finger lifts or is replaced, even if the stream itself continues.
    pub fn can_coalesce_with(&self, next: &Self) -> bool {
        self.coalescible_stream().is_some()
            && self.coalescible_stream() == next.coalescible_stream()
            && self.contacts().zip(next.contacts()).is_some_and(|(a, b)| {
                a.len() == b.len() && a.iter().zip(b).all(|(a, b)| a.id == b.id)
            })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum InputEvent {
    MouseMove { dx: i32, dy: i32 },
    MouseButton { btn: Button, down: bool },
    Key { code: KeyCode, down: bool },
    Scroll { dx: f32, dy: f32 },
    Touchpad(TouchpadEvent),
}

/// Compact authoritative state for keys/buttons currently routed to the
/// peer. Periodic snapshots heal a lost UDP key/button edge without putting
/// every input event behind TCP retransmission latency.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForwardedInputState {
    pub(crate) key_words: [u64; 16],
    pub(crate) mouse_buttons: u8,
}

impl ForwardedInputState {
    pub fn any_held(&self) -> bool {
        self.mouse_buttons != 0 || self.key_words.iter().any(|word| *word != 0)
    }

    pub fn apply_event(&mut self, event: InputEvent) {
        match event {
            InputEvent::Key { code, down } => self.set_key(code.0, down),
            InputEvent::MouseButton { btn, down } => self.set_button(btn, down),
            InputEvent::MouseMove { .. } | InputEvent::Scroll { .. } | InputEvent::Touchpad(_) => {}
        }
    }

    pub fn reconciliation_events(&self, desired: &Self) -> Vec<InputEvent> {
        let mut events = Vec::new();
        for code in 0..1024u16 {
            let current = self.key_is_down(code);
            let want = desired.key_is_down(code);
            if current != want {
                events.push(InputEvent::Key {
                    code: KeyCode(code),
                    down: want,
                });
            }
        }
        for btn in [
            Button::Left,
            Button::Right,
            Button::Middle,
            Button::X1,
            Button::X2,
        ] {
            let current = self.button_is_down(btn);
            let want = desired.button_is_down(btn);
            if current != want {
                events.push(InputEvent::MouseButton { btn, down: want });
            }
        }
        events
    }

    pub(crate) fn key_is_down(&self, code: u16) -> bool {
        let index = code as usize;
        index < 1024 && self.key_words[index / 64] & (1u64 << (index % 64)) != 0
    }

    pub(crate) fn set_key(&mut self, code: u16, down: bool) {
        let index = code as usize;
        if index >= 1024 {
            return;
        }
        let mask = 1u64 << (index % 64);
        if down {
            self.key_words[index / 64] |= mask;
        } else {
            self.key_words[index / 64] &= !mask;
        }
    }

    pub(crate) fn button_is_down(&self, btn: Button) -> bool {
        self.mouse_buttons & (1u8 << btn_index(btn)) != 0
    }

    pub(crate) fn set_button(&mut self, btn: Button, down: bool) {
        let mask = 1u8 << btn_index(btn);
        if down {
            self.mouse_buttons |= mask;
        } else {
            self.mouse_buttons &= !mask;
        }
    }
}

/// Captures raw HID input. `start` spawns whatever background work the
/// platform needs and calls the provided callback for each event.
pub trait InputCapture: Send {
    fn start(
        &mut self,
        sink: std::sync::Arc<dyn Fn(InputEvent) + Send + Sync + 'static>,
    ) -> anyhow::Result<()>;

    /// Reserved for M2 — block local delivery while cursor is remote.
    fn set_grab(&mut self, _grab: bool) {}
}

/// Safety bound for one untrusted relative-motion event. Coalescers must not
/// create a wire event beyond this bound or the receiver would lose distance.
pub const MAX_INJECT_DELTA_PX: i32 = 200;

pub trait InputInject: Send + Sync {
    /// Actual desktop cursor and inclusive display bounds, when available.
    fn pointer_position(&self) -> Option<PointerPosition> {
        None
    }
    fn warp_pointer(&self, _x: i32, _y: i32) -> anyhow::Result<()> {
        Ok(())
    }
    fn mouse_move_rel(&self, dx: i32, dy: i32) -> anyhow::Result<()>;
    fn mouse_button(&self, btn: Button, down: bool) -> anyhow::Result<()>;
    fn key(&self, code: KeyCode, down: bool) -> anyhow::Result<()>;
    fn scroll(&self, dx: f32, dy: f32) -> anyhow::Result<()>;
    fn touchpad(&self, _event: TouchpadEvent) -> anyhow::Result<()> {
        Ok(())
    }

    /// Release gesture-owned modifiers if the last contact packet was lost.
    fn expire_touchpad_gesture(&self) -> anyhow::Result<()> {
        Ok(())
    }

    /// Replay a paste only while its original window still has focus.
    fn paste_in_window(&self, _window: u64) -> anyhow::Result<()> {
        Ok(())
    }

    fn dispatch(&self, event: InputEvent) -> anyhow::Result<()> {
        match event {
            InputEvent::MouseMove { dx, dy } => self.mouse_move_rel(
                dx.clamp(-MAX_INJECT_DELTA_PX, MAX_INJECT_DELTA_PX),
                dy.clamp(-MAX_INJECT_DELTA_PX, MAX_INJECT_DELTA_PX),
            ),
            InputEvent::MouseButton { btn, down } => self.mouse_button(btn, down),
            InputEvent::Key { code, down } => self.key(code, down),
            InputEvent::Scroll { dx, dy } => self.scroll(dx, dy),
            InputEvent::Touchpad(event) => self.touchpad(event),
        }
    }

    /// Emit synthetic release events for any keys / mouse buttons
    /// the peer has injected without their matching up-event.
    fn release_all_held(&self) -> anyhow::Result<()> {
        Ok(())
    }
}

#[derive(Debug, Clone, Copy)]
pub struct PointerPosition {
    pub x: i32,
    pub y: i32,
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

pub const TOUCHPAD_CAP_FRAME_CAPTURE: u32 = 1 << 0;
pub const TOUCHPAD_CAP_ACTION_CAPTURE: u32 = 1 << 1;
pub const TOUCHPAD_CAP_FRAME_INJECT: u32 = 1 << 2;
pub const TOUCHPAD_CAP_ACTION_INJECT: u32 = 1 << 3;
// Negotiated in the existing announce bitset; older peers keep source-side
// virtual edge detection. A receiver with this bit owns its real cursor edges.
pub const RECEIVER_EDGE_CAPABILITY: u32 = 1 << 30;

pub fn native_touchpad_pair_available(local: u32, peer: u32) -> bool {
    local & TOUCHPAD_CAP_FRAME_CAPTURE != 0 && peer & TOUCHPAD_CAP_FRAME_INJECT != 0
}

/// Lifecycle events the platform-specific capture modules emit when they
/// switch into or out of Remote mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RemoteEvent {
    Entered { epoch: u64 },
    Exited,
    RequestPeerExit,
    GameDriveStart { epoch: u64 },
    GameDriveStop,
    InputLockRequest(LockRequest),
    InputLockReply(LockReply),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LockAnimation {
    Flow,
    Pulse,
    Fade,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct LockEffect {
    pub rainbow: bool,
    pub color: [u8; 3],
    pub animation: LockAnimation,
    pub duration_ms: u32,
    pub thickness: u32,
}

impl Default for LockEffect {
    fn default() -> Self {
        Self {
            rainbow: true,
            color: [40, 210, 190],
            animation: LockAnimation::Flow,
            duration_ms: 1150,
            thickness: 6,
        }
    }
}

impl LockEffect {
    pub fn clamped(self) -> Self {
        Self {
            duration_ms: self.duration_ms.clamp(300, 3000),
            thickness: self.thickness.clamp(2, 16),
            ..self
        }
    }
}

/// Game Drive mode — a user-toggled mode that forwards raw relative
/// mouse + keyboard continuously to the peer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GameDrive {
    Off = 0,
    Driving = 1,
    Receiving = 2,
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct MouseRateStats {
    pub set_hz: u32,
    pub fwd_total: u64,
    pub inj_total: u64,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KeyboardTarget {
    #[default]
    Smart,
    Auto,
    ForcePeer,
    ForceLocal,
}

/// Which side of the local screen the peer monitor is "stuck to"
/// in the user's physical desk arrangement.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PeerSide {
    Left = 0,
    Right = 1,
    Top = 2,
    Bottom = 3,
}

impl PeerSide {
    /// True when the side runs along a vertical edge of the local screen (left or right).
    pub fn is_horizontal(self) -> bool {
        matches!(self, PeerSide::Left | PeerSide::Right)
    }
}
