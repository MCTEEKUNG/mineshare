import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { useT } from "../i18n";

type StartupState = { enabled: boolean; managed: boolean };
type AdminState = { supported: boolean; available: boolean; enabled: boolean; elevated: boolean };

export default function StartupSection() {
  const { t } = useT();
  const [state, setState] = useState<StartupState | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    let active = true;
    invoke<StartupState>("get_startup_status")
      .then(value => { if (active) setState(value); })
      .catch(e => { if (active) setError(String(e)); });
    return () => { active = false; };
  }, []);
  const [admin, setAdmin] = useState<AdminState | null>(null);
  const [adminBusy, setAdminBusy] = useState(false);
  useEffect(() => {
    let active = true;
    Promise.resolve(invoke<AdminState>("get_admin_mode")).then(v => { if (active && v) setAdmin(v); }).catch(() => {});
    return () => { active = false; };
  }, []);
  async function changeAdmin(enabled: boolean) {
    setBusy(true); setAdminBusy(true); setError(null);
    try { setAdmin(await invoke<AdminState>("set_admin_mode", { enabled })); }
    catch (e) { setError(String(e)); }
    finally { setBusy(false); setAdminBusy(false); }
  }
  async function change(enabled: boolean) {
    setBusy(true);
    setError(null);
    try { setState(await invoke<StartupState>("set_startup_enabled", { enabled })); }
    catch (e) { setError(String(e)); }
    finally { setBusy(false); }
  }
  return <section className="panel p-5">
    <h3 className="text-sm font-semibold text-ds-text">{t("startup_title")}</h3>
    <p className="text-xs text-ds-text-muted mt-2">{t("startup_description")}</p>
    {state ? <label className="flex items-center gap-3 mt-4 text-sm text-ds-text">
      <input type="checkbox" className="[accent-color:var(--ds-accent)]" checked={state.enabled}
        disabled={busy || state.managed} onChange={e => change(e.target.checked)} />
      {t("startup_enabled")}
    </label> : !error ? <p className="text-xs text-ds-text-muted mt-3">{t("startup_loading")}</p> : null}
    {state?.managed ? <p className="text-xs text-ds-text-muted mt-3">{t("startup_managed")}</p> : null}
    {admin?.supported ? <div className="mt-4 pt-4 border-t border-ds-border">
      <label className="flex items-center gap-3 text-sm text-ds-text">
        <input type="checkbox" className="[accent-color:var(--ds-accent)]" checked={admin.enabled}
          disabled={busy || !admin.available} onChange={e => changeAdmin(e.target.checked)} />
        {t("admin_enabled")}
      </label>
      <p className="text-xs text-ds-text-muted mt-2">{t(admin.available ? "admin_hint" : "admin_needs_startup")}</p>
      {admin.enabled && !admin.elevated ? <div role="status" className="mt-3 rounded-xl border border-ds-danger/40 bg-ds-danger/10 p-3">
        <p className="text-xs text-ds-danger">{t("admin_not_elevated")}</p>
        <button type="button" className="btn-primary mt-2 text-xs" disabled={busy}
          onClick={() => changeAdmin(true)}>{t("admin_restart_now")}</button>
      </div> : null}
      {adminBusy ? <p role="status" className="text-xs text-ds-text-muted mt-2">{t("admin_restart")}</p> : null}
    </div> : null}
    {error ? <p role="alert" className="text-xs text-ds-danger mt-3">{error}</p> : null}
  </section>;
}
