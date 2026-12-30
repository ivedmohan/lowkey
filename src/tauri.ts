// Every invoke/listen in the main window goes through here. Inside Tauri it delegates to @tauri-apps/api;
// in a plain browser (npm run dev, http://localhost:1420/) it answers with canned MOCK data so the design can be
// reviewed without the Rust side. URL switches: ?setup=0 shows the wizard, ?tab=history|languages|settings|about.
import { invoke as tauriInvoke } from "@tauri-apps/api/core";
import { listen as tauriListen, type UnlistenFn } from "@tauri-apps/api/event";
import { openUrl as tauriOpenUrl } from "@tauri-apps/plugin-opener";

export const inTauri = typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

export function invoke<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  return inTauri ? tauriInvoke<T>(cmd, args) : (mockInvoke(cmd, args ?? {}) as Promise<T>);
}

export function listen<T>(event: string, handler: (e: { payload: T }) => void): Promise<UnlistenFn> {
  if (inTauri) return tauriListen<T>(event, handler);
  const set = mockSubs.get(event) ?? new Set();
  mockSubs.set(event, set);
  const fn = (p: unknown) => handler({ payload: p as T });
  set.add(fn);
  return Promise.resolve(() => void set.delete(fn));
}

export function openUrl(url: string): Promise<void> {
  if (inTauri) return tauriOpenUrl(url);
  window.open(url, "_blank", "noopener");
  return Promise.resolve();
}

// ---------------------------------------------------------------------------------------------------------------
// Browser mock. Everything below is generated demo data, never used inside the app.

const mockSubs = new Map<string, Set<(p: unknown) => void>>();
const emit = (event: string, payload: unknown) => mockSubs.get(event)?.forEach((f) => f(payload));
/** Browser mock only: push an event to mock listeners (used by overlay.ts for its demo loop). */
export const mockEmit = emit;
const wait = (ms: number) => new Promise((r) => setTimeout(r, ms));

const params = typeof location !== "undefined" ? new URLSearchParams(location.search) : new URLSearchParams();

// Real catalog shape and sizes (crates/lowkey-core/catalog.json), 8 rows.
const mockLanguages = [
  { code: "en", name: "English", pack: "en-ru-uk", pack_size: 33400935, installed: true },
  { code: "ru", name: "Russian", pack: "en-ru-uk", pack_size: 33400935, installed: true },
  { code: "uk", name: "Ukrainian", pack: "en-ru-uk", pack_size: 33400935, installed: true },
  { code: "es", name: "Spanish", pack: "en-es-it-pt", pack_size: 32201841, installed: false },
  { code: "it", name: "Italian", pack: "en-es-it-pt", pack_size: 32201841, installed: false },
  { code: "fr", name: "French", pack: "fr-de", pack_size: 32274593, installed: false },
  { code: "de", name: "German", pack: "fr-de", pack_size: 32274593, installed: false },
  { code: "hi", name: "Hindi", pack: "hi-mr-ur", pack_size: 31845582, installed: false },
];

const mockSettings = {
  languages: ["en"],
  active_language: "en",
  hotkey: ["Function"],
  insert_mode: "type",
  history_enabled: true,
  history_retention_days: 30,
  threads: 0,
  beam: 4,
  show_overlay: true,
  setup_done: params.get("setup") !== "0",
};

const choices: [string, string][] = [
  ["Function", "Fn (macOS)"],
  ["AltGr", "Right Option / Right Alt"],
  ["ControlRight", "Right Ctrl"],
  ["MetaRight", "Right Cmd / Right Win"],
  ["ControlLeft+MetaLeft", "Ctrl + Win / Ctrl + Cmd"],
  ["ShiftRight", "Right Shift"],
];

function mockStatus() {
  const hk = mockSettings.hotkey.join("+");
  const installed = [...new Set(mockLanguages.filter((l) => l.installed).map((l) => l.pack))];
  return {
    engine: { state: "ready", pack: "en-ru-uk", langs: ["en", "ru", "uk"], active: mockSettings.active_language },
    hotkey: mockSettings.hotkey,
    hotkey_label: choices.find(([v]) => v === hk)?.[1] ?? hk,
    hotkey_error: null,
    mic_device: "MOCK Microphone",
    installed_packs: installed,
  };
}

const now = Date.now();
let mockHistory = [
  ["Generated mock entry: remind me to send the invoice after lunch.", 3 * 60e3, "en"],
  ["Generated mock entry: can we move the standup to ten thirty tomorrow, the design review runs late.", 40 * 60e3, "en"],
  ["Generated mock entry: привет, созвонимся вечером.", 3 * 3600e3, "ru"],
  ["Generated mock entry: ship the frontend, then record the demo.", 26 * 3600e3, "en"],
  ["Generated mock entry: buy oat milk, coffee beans and batteries for the keyboard.", 3 * 86400e3, "en"],
  ["Generated mock entry: дякую, все отримав.", 9 * 86400e3, "uk"],
].map(([text, ago, lang], i) => ({ id: 6 - i, ts_ms: now - (ago as number), text: text as string, lang: lang as string, duration_ms: 2000, app: null }));

async function mockInvoke(cmd: string, a: Record<string, unknown>): Promise<unknown> {
  await wait(30);
  switch (cmd) {
    case "get_settings":
      return { ...mockSettings };
    case "save_settings":
      Object.assign(mockSettings, a.settings as object);
      emit("lowkey://status", mockStatus());
      return mockStatus();
    case "get_status":
      return mockStatus();
    case "list_languages":
      return mockLanguages.map((l) => ({ ...l }));
    case "install_language": {
      const row = mockLanguages.find((l) => l.code === a.code)!;
      const total = row.pack_size;
      for (let i = 0; i <= 20; i++) {
        emit("lowkey://download", { pack: row.pack, file: `${row.pack}.tzf.gz`, received: (total * i) / 20, total, stage: "downloading" });
        await wait(120);
      }
      for (const stage of ["verifying", "unpacking", "done"]) {
        emit("lowkey://download", { pack: row.pack, file: `${row.pack}.tzf.gz`, received: total, total, stage });
        await wait(300);
      }
      mockLanguages.filter((l) => l.pack === row.pack).forEach((l) => (l.installed = true));
      return null;
    }
    case "remove_language": {
      const row = mockLanguages.find((l) => l.code === a.code)!;
      mockLanguages.filter((l) => l.pack === row.pack).forEach((l) => (l.installed = false));
      return null;
    }
    case "history_list": {
      const q = String(a.query ?? "").toLowerCase();
      return mockHistory.filter((e) => !q || e.text.toLowerCase().includes(q));
    }
    case "history_delete":
      mockHistory = mockHistory.filter((e) => e.id !== a.id);
      return null;
    case "history_clear":
      mockHistory = [];
      return null;
    case "history_count":
      return mockHistory.length;
    case "mic_test":
      await wait(2000);
      return { device: "MOCK Microphone", device_rate: 48000, peak: 0.42, rms: 0.06 };
    case "permissions":
      return { accessibility: false, platform: "macos" };
    case "request_accessibility":
      return false;
    case "hotkey_choices":
      return choices;
    case "insert_test":
      await wait(Number(a.delay_ms ?? 1500));
      return null;
    case "app_version":
      return "0.1.0 (browser mock)";
    default:
      return null;
  }
}
