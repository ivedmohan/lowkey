// Typed wrappers around the Rust commands and events. The contract lives in GOTCHAS.md items 12-16.
import type { UnlistenFn } from "@tauri-apps/api/event";
import { invoke, listen } from "./tauri";

export type InsertMode = "type" | "paste";

export type Settings = {
  languages: string[];
  active_language: string;
  hotkey: string[];
  insert_mode: InsertMode;
  history_enabled: boolean;
  history_retention_days: number;
  threads: number;
  beam: number;
  show_overlay: boolean;
  setup_done: boolean;
};

export type Engine =
  | { state: "not_configured" }
  | { state: "missing"; language: string; pack: string }
  | { state: "loading"; pack: string }
  | { state: "ready"; pack: string; langs: string[]; active: string }
  | { state: "error"; message: string };

export type Status = {
  engine: Engine;
  hotkey: string[];
  hotkey_label: string;
  hotkey_error: string | null;
  mic_device: string | null;
  installed_packs: string[];
};

export type LanguageRow = { code: string; name: string; pack: string; pack_size: number; installed: boolean };
export type Entry = { id: number; ts_ms: number; text: string; lang: string; duration_ms: number; app: string | null };
export type MicTest = { device: string; device_rate: number; peak: number; rms: number };
export type Permissions = { accessibility: boolean | null; platform: string };

export type Phase =
  | { state: "idle" }
  | { state: "listening" }
  | { state: "finishing" }
  | { state: "inserted"; chars: number }
  | { state: "error"; message: string };
export type StatePayload = { phase: Phase; lang: string };
export type Transcript = { committed: string; open: string; tail: string };
export type DownloadEvent = {
  pack: string;
  file: string;
  received: number;
  total: number;
  stage: "downloading" | "verifying" | "unpacking" | "done" | "error";
  error?: string | null;
};

export const api = {
  getSettings: () => invoke<Settings>("get_settings"),
  saveSettings: (settings: Settings) => invoke<Status>("save_settings", { settings }),
  getStatus: () => invoke<Status>("get_status"),
  listLanguages: () => invoke<LanguageRow[]>("list_languages"),
  installLanguage: (code: string) => invoke<void>("install_language", { code }),
  removeLanguage: (code: string) => invoke<void>("remove_language", { code }),
  historyList: (query?: string, limit = 200) =>
    invoke<Entry[]>("history_list", { limit, query: query && query.trim() ? query.trim() : null }),
  historyDelete: (id: number) => invoke<void>("history_delete", { id }),
  historyClear: () => invoke<void>("history_clear"),
  micTest: (seconds = 2) => invoke<MicTest>("mic_test", { seconds }),
  permissions: () => invoke<Permissions>("permissions"),
  requestAccessibility: () => invoke<boolean>("request_accessibility"),
  hotkeyChoices: () => invoke<[string, string][]>("hotkey_choices"),
  insertTest: (text: string, delay_ms = 1500) => invoke<void>("insert_test", { text, delay_ms }),
  appVersion: () => invoke<string>("app_version"),
};

type Handler<T> = (payload: T) => void;

/** One Tauri listener per event, fanned out to any number of in-app subscribers. */
function channel<T>(name: string) {
  const subs = new Set<Handler<T>>();
  let started: Promise<UnlistenFn> | null = null;
  return {
    start() {
      started ??= listen<T>(name, (e) => subs.forEach((s) => s(e.payload)));
      return started;
    },
    on(fn: Handler<T>) {
      subs.add(fn);
      return () => void subs.delete(fn);
    },
  };
}

export const events = {
  state: channel<StatePayload>("lowkey://state"),
  transcript: channel<Transcript>("lowkey://transcript"),
  status: channel<Status>("lowkey://status"),
  download: channel<DownloadEvent>("lowkey://download"),
};

export function errText(e: unknown): string {
  if (typeof e === "string") return e;
  if (e instanceof Error) return e.message;
  try {
    return JSON.stringify(e);
  } catch {
    return String(e);
  }
}
