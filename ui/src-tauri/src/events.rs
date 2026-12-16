//! Coalesced daemon-to-WebView event bridge.
//!
//! Replaces high-frequency `setInterval` IPC polling from the frontend with
//! push notifications on `"mineshare://daemon-event"` whenever daemon state
//! mutates, skipped while the main window is hidden to the tray.

use std::collections::HashSet;
use std::time::Duration;

use mineshare_daemon::events::{DaemonEvent, subscribe};
use tauri::{AppHandle, Emitter, Manager};

pub fn spawn_forwarder(app: AppHandle) {
    let mut rx = subscribe();
    tauri::async_runtime::spawn(async move {
        let mut pending = HashSet::new();
        loop {
            match rx.recv().await {
                Ok(ev) => {
                    pending.insert(ev);
                }
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {
                    pending.extend([
                        DaemonEvent::Status,
                        DaemonEvent::Peers,
                        DaemonEvent::Transfers,
                        DaemonEvent::Pairing,
                        DaemonEvent::Audio,
                        DaemonEvent::Layout,
                    ]);
                }
                Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
            }

            // Coalesce rapid bursts (e.g. file chunk progress or multi-counter updates).
            tokio::time::sleep(Duration::from_millis(80)).await;
            while let Ok(ev) = rx.try_recv() {
                pending.insert(ev);
            }

            let visible = app
                .get_webview_window("main")
                .and_then(|w| w.is_visible().ok())
                .unwrap_or(true);
            if visible {
                for ev in pending.drain() {
                    let _ = app.emit("mineshare://daemon-event", ev);
                }
            } else {
                pending.clear();
            }
        }
    });
}
