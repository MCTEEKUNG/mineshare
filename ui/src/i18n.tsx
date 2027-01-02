/**
 * Lightweight homegrown i18n — no react-intl, no i18next, just a
 * context + a `useT()` hook + a string dictionary keyed by
 * locale. Worth the ~50 lines of glue for a 2-language app where
 * most strings are short labels, and avoids dragging in a
 * thousand-line dependency.
 *
 * Locale choice persists to localStorage; the toggle in the
 * header writes there too. Default falls back to the
 * `navigator.language` prefix so a Thai system shows Thai on
 * first launch.
 */

import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useState,
} from "react";

export type Locale = "en" | "th";
import { workspaceEn, workspaceTh } from "./workspaceStrings";

type Strings = Record<string, string>;

const en: Strings = {
  ...workspaceEn,
  connections_title: "Connections",
  connections_paused: "Connections paused",
  connections_description: "Paired computers and Android phones reconnect directly on your local network.",
  connections_pause: "Disconnect & pause",
  connections_resume: "Resume connections",
  pair_start: "Add a device",
  pair_stop: "Cancel pairing request",
  pair_cancel: "Cancel / stop pairing",
  pair_window: "Only the selected computer receives this request. It must accept before pairing starts.",
  theme_system: "System (follow OS)",
  theme_light: "Light",
  theme_dark: "Dark",
  startup_title: "Start with operating system",
  startup_description: "Launch MineShare automatically when you sign in to this device.",
  startup_loading: "Checking startup settings…",
  startup_managed: "Startup is managed together with Typeless. Keep the ordered launcher to avoid keyboard conflicts.",
  startup_enabled: "Start MineShare at sign-in",
  admin_enabled: "Run as administrator (control Task Manager and other admin windows)",
  admin_hint: "Windows blocks input into administrator windows from a normal app. Turning this on asks for approval once and restarts MineShare with full privileges. Turn it off if you do not need it.",
  admin_needs_startup: "Turn on \"Start MineShare at sign-in\" first.",
  admin_restart: "Asking for approval, MineShare will restart…",
  admin_not_elevated: "Administrator mode is enabled, but this running MineShare window does not have administrator privileges (for example, it was opened manually). Restart as administrator to control Task Manager and other admin windows.",
  admin_restart_now: "Restart as administrator",
  update_title: "Updates",
  update_current: "Current version",
  update_check: "Check for updates",
  update_checking: "Checking…",
  update_latest: "You are on the latest version.",
  update_available: "Version {v} is available.",
  update_install: "Download and install",
  update_installing: "Downloading and installing… the app will restart.",
  update_manual: "Open download page",
  update_failed: "Could not update: ",
  // Nav
  nav_status: "Status",
  nav_layout: "Layout",
  nav_devices: "Devices",
  nav_audio: "Audio",
  nav_files: "Files",
  nav_hotkeys: "Hotkeys",
  nav_advanced: "Advanced",
  nav_home: "Home",
  nav_audio_devices: "Audio & Devices",
  nav_settings: "Settings",

  // Section headers (composed pages)
  home_status_section: "Status & Features",
  section_appearance: "Appearance",
  section_audio: "Audio",
  section_devices: "Devices",
  section_hotkeys: "Hotkeys",
  section_advanced: "Advanced",
  section_performance: "Performance",

  // Connection pill
  conn_offline: "daemon offline:",
  conn_connecting: "connecting…",
  conn_no_peer: "no peer",
  conn_paired_with: "paired with",

  // Status grid
  stat_cursor: "Cursor",
  stat_peer_addr: "Peer addr",
  stat_sent_pkts: "Sent pkts",
  stat_recv_pkts: "Recv pkts",
  stat_audio_frames: "Audio frames",
  stat_injected: "Injected",
  cursor_local: "local",
  cursor_driving_peer: "driving peer",
  cursor_driven_by_peer: "driven by peer",

  // Game-mode card
  game_mode_on_title: "🔒 Game mode — input pinned to this PC",
  game_mode_off_title: "Game mode — off",
  game_mode_desc:
    "When on, edge crossing and auto-handover are disabled so an accidental cursor swing during a fullscreen game can't yank your keyboard to the other machine. Ctrl+Alt+R still works as a manual override.",
  game_mode_shortcut: "Toggle with",
  game_mode_lock: "Lock",
  game_mode_unlock: "Unlock",

  // Game Drive card
  gd_title: "Game Drive — off",
  gd_driving: "Driving peer's game",
  gd_receiving: "Peer is driving (game)",
  gd_desc:
    "Drive a game running on the peer with this machine's mouse + keyboard (pure relative, no cursor crossing). Toggle with",
  gd_anticheat_note: "Injected input — an anti-cheat may flag it.",
  gd_start: "Start",
  gd_stop: "Stop",

  // Anti-cheat banner
  ac_title: "⚠ Anti-cheat-protected game detected:",
  ac_desc:
    "Input is not locked automatically. Press Ctrl+Shift+L to lock or unlock this PC yourself. Anti-cheat software may flag injected input; use cross-PC input at your discretion.",

  // Layout page
  layout_intro:
    "Drag the peer monitor against any edge of this machine's display to set the bridge direction. Edge detection, cursor warps, and Remote-mode sign conventions all flip when you change the side. Auto-saves on drop.",
  layout_summary_prefix: "Peer is on the",
  layout_summary_suffix: "of this display.",
  layout_saving: "saving…",
  layout_local: "this machine",
  layout_local_sub: "local",
  layout_no_peer: "no peer",
  layout_loading: "loading layout…",

  // Audio page
  audio_intro:
    "Two pipes per stream — outbound from this machine and inbound from the peer. Toggle either side off and the capture / playback keeps running for stats but the frames stop crossing the silent half. Takes effect on the next audio frame, no daemon restart.",
  audio_sysout_title: "System sound",
  audio_sysout_sub:
    "Sound playing on this computer",
  audio_mic_title: "Microphone",
  audio_mic_sub: "Voice from your selected microphone",
  audio_send: "Send to peer",
  audio_send_hint: "Share sound from this computer",
  audio_play: "Receive from peer",
  audio_play_hint: "Use sound from the other computer",

  // Pairing
  pair_title_request: "Pairing request from",
  pair_title_pair_with: "Pair with",
  pair_show_pin: "Read this PIN to whoever's typing on the other machine:",
  pair_enter_pin: "Enter the PIN displayed on that machine:",
  pair_button: "Pair",
  pair_button_sending: "Sending…",
  pair_after_note:
    "Once paired, this peer auto-connects forever — no PIN next time.",
  pair_cancel_note:
    "Use Cancel / stop pairing to close this request and prevent automatic retries.",
  pair_verifying: "Verifying…",
  pair_verifying_sub: "checking the PIN with the peer",
  pair_success_title: "✓ Paired",
  pair_success_sub: "is now trusted on this machine.",
  pair_failed_title: "Pairing failed",

  // Version footer
  ver_peer: "Peer",
  ver_same_build: "same build",
  ver_compatible_android: "compatible Android version",
  ver_diff_build: "different build",
};

const th: Strings = {
  ...workspaceTh,
  connections_title: "การเชื่อมต่อ",
  connections_paused: "พักการเชื่อมต่ออยู่",
  connections_description: "คอมพิวเตอร์และโทรศัพท์ Android ที่จับคู่ไว้จะเชื่อมต่อกันโดยตรงในเครือข่ายเดียวกัน",
  connections_pause: "ตัดการเชื่อมต่อ / พัก",
  connections_resume: "เชื่อมต่ออีกครั้ง",
  pair_start: "เพิ่มอุปกรณ์",
  pair_stop: "ยกเลิกคำขอจับคู่",
  pair_cancel: "ยกเลิก / หยุดจับคู่",
  pair_window: "ส่งคำขอถึงเครื่องที่เลือกเท่านั้น อีกฝั่งต้องยอมรับก่อนเริ่มจับคู่",
  theme_system: "System (ตามระบบ)",
  theme_light: "สว่าง",
  theme_dark: "มืด",
  startup_title: "เริ่มพร้อมระบบปฏิบัติการ",
  startup_description: "เปิด MineShare อัตโนมัติเมื่อลงชื่อเข้าใช้เครื่องนี้",
  startup_loading: "กำลังตรวจการเริ่มพร้อมระบบ…",
  startup_managed: "จัดลำดับ startup ร่วมกับ Typeless อยู่ ต้องเก็บ launcher นี้ไว้เพื่อป้องกันคีย์บอร์ดขัดแย้งกัน",
  startup_enabled: "เปิด MineShare เมื่อลงชื่อเข้าใช้",
  admin_enabled: "รันแบบผู้ดูแลระบบ (คุม Task Manager และหน้าต่าง Admin อื่นได้)",
  admin_hint: "Windows บล็อกการส่งเมาส์/คีย์บอร์ดเข้าหน้าต่าง Administrator จากแอปปกติ การเปิดข้อนี้จะขออนุญาตหนึ่งครั้งแล้วรีสตาร์ท MineShare ด้วยสิทธิ์เต็ม ปิดได้ถ้าไม่ต้องใช้",
  admin_needs_startup: "ต้องเปิด \"เปิด MineShare เมื่อลงชื่อเข้าใช้\" ก่อน",
  admin_restart: "กำลังขออนุญาต แอปจะรีสตาร์ท…",
  admin_not_elevated: "เปิดโหมดผู้ดูแลระบบไว้แล้ว แต่ตอนนี้ MineShare กำลังรันแบบปกติ (ไม่ได้สิทธิ์ Admin) จึงยังคุม Task Manager ไม่ได้ กดรีสตาร์ทแบบผู้ดูแลระบบด้านล่างได้เลย",
  admin_restart_now: "รีสตาร์ทแบบผู้ดูแลระบบ",
  update_title: "อัปเดต",
  update_current: "เวอร์ชันปัจจุบัน",
  update_check: "ตรวจหาอัปเดต",
  update_checking: "กำลังตรวจ…",
  update_latest: "คุณใช้เวอร์ชันล่าสุดแล้ว",
  update_available: "มีเวอร์ชัน {v} ให้อัปเดต",
  update_install: "ดาวน์โหลดและติดตั้ง",
  update_installing: "กำลังดาวน์โหลดและติดตั้ง… แอปจะเริ่มใหม่เอง",
  update_manual: "เปิดหน้าดาวน์โหลด",
  update_failed: "อัปเดตไม่สำเร็จ: ",
  nav_status: "สถานะ",
  nav_layout: "ตำแหน่งจอ",
  nav_devices: "อุปกรณ์",
  nav_audio: "เสียง",
  nav_files: "ไฟล์",
  nav_hotkeys: "คีย์ลัด",
  nav_advanced: "ขั้นสูง",
  nav_home: "หน้าหลัก",
  nav_audio_devices: "เสียงและอุปกรณ์",
  nav_settings: "ตั้งค่า",

  home_status_section: "สถานะและฟีเจอร์",
  section_appearance: "ลักษณะ",
  section_audio: "เสียง",
  section_devices: "อุปกรณ์",
  section_hotkeys: "คีย์ลัด",
  section_advanced: "ขั้นสูง",
  section_performance: "ประสิทธิภาพ",

  conn_offline: "daemon ไม่ทำงาน:",
  conn_connecting: "กำลังเชื่อมต่อ…",
  conn_no_peer: "ไม่พบ peer",
  conn_paired_with: "เชื่อมต่อกับ",

  stat_cursor: "เคอร์เซอร์",
  stat_peer_addr: "ที่อยู่ peer",
  stat_sent_pkts: "ส่ง (pkts)",
  stat_recv_pkts: "รับ (pkts)",
  stat_audio_frames: "เฟรมเสียง",
  stat_injected: "Inject",
  cursor_local: "บน PC นี้",
  cursor_driving_peer: "กำลังคุม peer",
  cursor_driven_by_peer: "peer กำลังคุม",

  game_mode_on_title: "🔒 Game mode — pin input ที่ PC นี้",
  game_mode_off_title: "Game mode — ปิดอยู่",
  game_mode_desc:
    "เมื่อเปิด edge-cross และ auto-handover ถูกหยุด เผลอลากเมาส์เร็วในเกม fullscreen จะไม่ทำให้ keyboard ข้ามไปอีกเครื่อง Ctrl+Alt+R ยังใช้เป็น override ได้",
  game_mode_shortcut: "สลับด้วย",
  game_mode_lock: "ล็อก",
  game_mode_unlock: "ปลดล็อก",

  gd_title: "Game Drive — ปิดอยู่",
  gd_driving: "กำลังขับเกมบน peer",
  gd_receiving: "peer กำลังขับ (เกม)",
  gd_desc:
    "ขับเกมที่รันอยู่บน peer ด้วยเมาส์ + คีย์บอร์ดของเครื่องนี้ (relative ล้วน ไม่มี cursor crossing) สลับด้วย",
  gd_anticheat_note: "เป็น injected input — anti-cheat อาจตรวจจับได้",
  gd_start: "เริ่ม",
  gd_stop: "หยุด",

  ac_title: "⚠ ตรวจพบเกมที่มีระบบ anti-cheat:",
  ac_desc:
    "ไม่มีการล็อกอัตโนมัติ กด Ctrl+Shift+L เพื่อล็อกหรือปลดล็อกเครื่องนี้ด้วยตัวเอง ระบบ anti-cheat อาจตรวจจับ injected input โปรดพิจารณาก่อนใช้อินพุตข้ามเครื่องในเกม",

  layout_intro:
    "ลาก peer monitor ไปขอบใดขอบหนึ่งของจอนี้เพื่อตั้งทิศ edge-detection, cursor warp, และ sign convention ของ Remote mode จะ flip ตามฝั่งที่เลือก บันทึกอัตโนมัติเมื่อปล่อย",
  layout_summary_prefix: "Peer อยู่ทาง",
  layout_summary_suffix: "ของจอนี้",
  layout_saving: "กำลังบันทึก…",
  layout_local: "เครื่องนี้",
  layout_local_sub: "local",
  layout_no_peer: "ไม่พบ peer",
  layout_loading: "กำลังโหลด layout…",

  audio_intro:
    "มี 2 ทิศต่อ 1 stream — outbound จากเครื่องนี้ และ inbound จาก peer ปิดฝั่งใดฝั่งหนึ่ง capture/playback ยังทำงาน แต่ frames จะไม่ข้ามเครือข่าย ผลทันทีในเฟรมถัดไป ไม่ต้องรีสตาร์ท",
  audio_sysout_title: "เสียงระบบ",
  audio_sysout_sub:
    "เสียงที่กำลังเล่นอยู่บนเครื่องนี้",
  audio_mic_title: "ไมโครโฟน",
  audio_mic_sub: "เสียงพูดจากไมโครโฟนที่คุณเลือก",
  audio_send: "ส่งไปอีกเครื่อง",
  audio_send_hint: "แชร์เสียงจากเครื่องนี้",
  audio_play: "รับจากอีกเครื่อง",
  audio_play_hint: "ใช้เสียงที่ส่งมาจากอีกเครื่อง",

  pair_title_request: "คำขอจับคู่จาก",
  pair_title_pair_with: "จับคู่กับ",
  pair_show_pin: "อ่าน PIN นี้ให้คนที่กำลังพิมพ์อยู่อีกเครื่องฟัง:",
  pair_enter_pin: "ใส่ PIN ที่แสดงอยู่บนเครื่องนั้น:",
  pair_button: "จับคู่",
  pair_button_sending: "กำลังส่ง…",
  pair_after_note: "หลังจับคู่แล้ว peer จะเชื่อมต่ออัตโนมัติตลอด ไม่ต้องใส่ PIN อีก",
  pair_cancel_note: "กดยกเลิก / หยุดจับคู่ เพื่อปิดคำขอนี้และหยุดการลองจับคู่ซ้ำ",
  pair_verifying: "กำลังตรวจสอบ…",
  pair_verifying_sub: "เช็ค PIN กับ peer",
  pair_success_title: "✓ จับคู่สำเร็จ",
  pair_success_sub: "ถูกเพิ่มเป็น trusted บนเครื่องนี้แล้ว",
  pair_failed_title: "จับคู่ไม่สำเร็จ",

  ver_peer: "อีกเครื่อง",
  ver_same_build: "build ตรงกัน",
  ver_compatible_android: "Android เวอร์ชันที่ใช้ร่วมกันได้",
  ver_diff_build: "build ไม่ตรงกัน",
};

const dicts: Record<Locale, Strings> = { en, th };

// Dev-only parity guard: warn if `en` and `th` drift out of sync.
if (import.meta.env.DEV) {
  const a = Object.keys(en), b = Object.keys(th);
  const missing = [...a.filter((k) => !b.includes(k)), ...b.filter((k) => !a.includes(k))];
  if (missing.length) console.warn("i18n key mismatch:", missing);
}

interface I18nCtx {
  locale: Locale;
  setLocale: (l: Locale) => void;
  t: (key: string) => string;
}

const Ctx = createContext<I18nCtx>({
  locale: "en",
  setLocale: () => {},
  t: (k) => k,
});

const STORAGE_KEY = "mineshare:locale";

function detectInitialLocale(): Locale {
  try {
    const saved = localStorage.getItem(STORAGE_KEY);
    if (saved === "en" || saved === "th") return saved;
    const nav = navigator.language?.toLowerCase() ?? "";
    if (nav.startsWith("th")) return "th";
  } catch {
    // localStorage / navigator might be unavailable in dev tools
    // contexts; just fall through to en.
  }
  return "en";
}

export function LanguageProvider({ children }: { children: React.ReactNode }) {
  const [locale, setLocaleState] = useState<Locale>(detectInitialLocale);

  const setLocale = useCallback((l: Locale) => {
    setLocaleState(l);
    try {
      localStorage.setItem(STORAGE_KEY, l);
    } catch {}
  }, []);

  const t = useCallback(
    (key: string) => {
      const dict = dicts[locale] ?? en;
      return dict[key] ?? en[key] ?? key;
    },
    [locale],
  );

  // Reflect on <html lang="..."> for the curious.
  useEffect(() => {
    if (typeof document !== "undefined") {
      document.documentElement.lang = locale;
    }
  }, [locale]);

  const value = useMemo(() => ({ locale, setLocale, t }), [locale, setLocale, t]);
  return <Ctx.Provider value={value}>{children}</Ctx.Provider>;
}

export function useT() {
  return useContext(Ctx);
}

export function LanguageToggle() {
  const { locale, setLocale } = useT();
  return (
    <div className="inline-flex items-center text-[11px] font-medium border border-ds-border rounded-md overflow-hidden">
      <button
        onClick={() => setLocale("en")}
        aria-label="English"
        aria-pressed={locale === "en"}
        className={
          "px-2 py-1 transition-colors " +
          (locale === "en"
            ? "bg-ds-hover text-ds-text"
            : "text-ds-text-muted hover:text-ds-text")
        }
      >
        EN
      </button>
      <button
        onClick={() => setLocale("th")}
        aria-label="ภาษาไทย"
        aria-pressed={locale === "th"}
        className={
          "px-2 py-1 transition-colors " +
          (locale === "th"
            ? "bg-ds-hover text-ds-text"
            : "text-ds-text-muted hover:text-ds-text")
        }
      >
        TH
      </button>
    </div>
  );
}
