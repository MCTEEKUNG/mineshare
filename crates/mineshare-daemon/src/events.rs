//! Non-blocking broadcast bus for daemon state changes consumed by the GUI.

use std::sync::LazyLock;

use serde::Serialize;
use tokio::sync::broadcast;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DaemonEvent {
    Status,
    Peers,
    Transfers,
    Pairing,
    Audio,
    Layout,
}

static EVENT_BUS: LazyLock<broadcast::Sender<DaemonEvent>> =
    LazyLock::new(|| broadcast::channel(256).0);

pub fn notify(event: DaemonEvent) {
    let _ = EVENT_BUS.send(event);
}

pub fn subscribe() -> broadcast::Receiver<DaemonEvent> {
    EVENT_BUS.subscribe()
}
