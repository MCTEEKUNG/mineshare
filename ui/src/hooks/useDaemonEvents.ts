import { useEffect, useRef } from "react";
import { listen } from "@tauri-apps/api/event";

export type DaemonEventKind =
  | "status"
  | "peers"
  | "transfers"
  | "pairing"
  | "audio"
  | "layout";

/**
 * Subscribe to daemon state-change events pushed over `"mineshare://daemon-event"`.
 * Performs an initial fetch when enabled, re-syncs when the window becomes visible
 * again after being hidden to the tray, and ignores events while hidden.
 */
export function useDaemonEvents(
  kinds: DaemonEventKind | DaemonEventKind[],
  onRefresh: () => void,
  enabled = true,
) {
  const refreshRef = useRef(onRefresh);
  refreshRef.current = onRefresh;
  const kindsKey = Array.isArray(kinds) ? kinds.join(",") : kinds;

  useEffect(() => {
    if (!enabled) return;
    const wanted = new Set(kindsKey.split(",") as DaemonEventKind[]);
    let active = true;
    let unlisten: (() => void) | null = null;

    const trigger = () => {
      if (active && !document.hidden) {
        refreshRef.current();
      }
    };

    trigger();

    const onVis = () => {
      if (!document.hidden) trigger();
    };
    document.addEventListener("visibilitychange", onVis);

    try {
      Promise.resolve(
        listen<DaemonEventKind>("mineshare://daemon-event", (event) => {
          if (wanted.has(event.payload)) {
            trigger();
          }
        }),
      )
        .then((fn) => {
          if (!active) fn();
          else unlisten = fn;
        })
        .catch(() => {
          /* Vitest / non-Tauri environment */
        });
    } catch {
      /* Vitest / non-Tauri environment */
    }

    return () => {
      active = false;
      document.removeEventListener("visibilitychange", onVis);
      unlisten?.();
    };
  }, [kindsKey, enabled]);
}
