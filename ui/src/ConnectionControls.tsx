import { useEffect, useRef, useState, type ReactNode } from "react";
import { invoke } from "@tauri-apps/api/core";
import { useT } from "./i18n";

import { ConnectionContext, useConnectionControl, type Control, type PeerSession } from "./connectionState";
import DevicePicker from "./DevicePicker";
import { useDaemonEvents } from "./hooks/useDaemonEvents";

export function ConnectionProvider({ children }: { children: ReactNode }) {
  const [control, setControl] = useState<Control | null>(null);
  const [peers, setPeers] = useState<PeerSession[]>([]);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [pollError, setPollError] = useState<string | null>(null);
  const revision = useRef(0);
  const loadingRef = useRef(false);
  const refresh = () => {
    if (loadingRef.current) return;
    loadingRef.current = true;
    const requestedAt = revision.current;
    Promise.all([
      invoke<Control>("get_connection_control"),
      invoke<PeerSession[]>("list_connected_peers"),
    ])
      .then(([next, sessions]) => {
        if (requestedAt === revision.current) {
          setControl(next);
          setPeers(Array.isArray(sessions) ? sessions : []);
          setPollError(null);
        }
      })
      .catch((e) => setPollError(String(e)))
      .finally(() => {
        loadingRef.current = false;
      });
  };
  useDaemonEvents(["peers", "status"], refresh);

  // Retry only while recovering from startup/transient IPC errors.
  useEffect(() => {
    if (control !== null && pollError === null) return;
    const id = setInterval(() => {
      if (!document.hidden) refresh();
    }, 500);
    return () => clearInterval(id);
  }, [control, pollError]);

  async function change(command: string, args: Record<string, unknown>) {
    revision.current++;
    setBusy(true);
    setError(null);
    try {
      await invoke(command, args);
      const [next, sessions] = await Promise.all([
        invoke<Control>("get_connection_control"),
        invoke<PeerSession[]>("list_connected_peers"),
      ]);
      setControl(next);
      setPeers(Array.isArray(sessions) ? sessions : []);
      return true;
    } catch (e) { setError(String(e)); return false; }
    finally { setBusy(false); }
  }

  return <ConnectionContext.Provider value={{ control, peers, busy, error: error ?? pollError, change }}>{children}</ConnectionContext.Provider>;
}

export default function ConnectionControls({ connected = false }: { connected?: boolean }) {
  const { t } = useT();
  const { control, busy, error, change } = useConnectionControl();
  const [picking, setPicking] = useState(false);
  useEffect(() => { if (control?.pairing_enabled) setPicking(false); }, [control?.pairing_enabled]);
  return <div className="mt-5 pt-5 border-t border-ds-border">
    <p className="text-xs text-ds-text-muted leading-relaxed">{t(control?.paused ? "connections_paused_hint" : "connections_description")}</p>
    <div className="mt-4 flex flex-col gap-2">
      <button disabled={!control || busy} className={control?.paused ? "button-primary" : "button-secondary"}
        onClick={() => change("set_connections_paused", { paused: !control?.paused })}>
        {t(control?.paused ? "connections_resume" : "connections_pause")}
      </button>
      <button disabled={!control || control.paused || busy} className={connected || control?.pairing_enabled || control?.paused ? "button-secondary" : "button-primary"}
        onClick={() => control?.pairing_enabled ? change("set_pairing_enabled", { enabled: false }) : setPicking(true)}>
        {t(control?.pairing_enabled ? "pair_stop" : "pair_start")}
      </button>
    </div>
    {control?.pairing_enabled ? <p role="status" className="mt-2 text-xs text-ds-accent">{t("pair_window")}</p> : null}
    {error && !picking ? <p role="alert" className="mt-2 text-sm text-ds-danger">{error}</p> : null}
    {picking && <DevicePicker connected={connected} onClose={() => setPicking(false)} />}
  </div>;
}
