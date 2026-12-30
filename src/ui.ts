// Tiny DOM helpers, shared state and shared widgets. No framework on purpose.
import { api, type Engine, type LanguageRow, type Settings, type Status } from "./api";

type Attrs = Record<string, string | number | boolean | null | undefined | EventListener>;
type Child = Node | string | null | undefined | false;

export function h<K extends keyof HTMLElementTagNameMap>(tag: K, attrs: Attrs = {}, ...children: Child[]): HTMLElementTagNameMap[K] {
  const el = document.createElement(tag);
  for (const [k, v] of Object.entries(attrs)) {
    if (v === null || v === undefined || v === false) continue;
    if (k.startsWith("on") && typeof v === "function") el.addEventListener(k.slice(2), v as EventListener);
    else if (k === "class") el.className = String(v);
    else if (k === "value" && "value" in el) (el as HTMLInputElement).value = String(v);
    else if (k === "checked" && "checked" in el) (el as HTMLInputElement).checked = Boolean(v);
    else el.setAttribute(k, v === true ? "" : String(v));
  }
  append(el, ...children);
  return el;
}

export function append(el: Element, ...children: Child[]) {
  for (const c of children) if (c !== null && c !== undefined && c !== false) el.append(c);
}

export function mount(el: Element, ...children: Child[]) {
  el.replaceChildren();
  append(el, ...children);
}

const ICONS = {
  copy: '<rect x="8" y="8" width="12" height="12" rx="2.5"/><path d="M16 8V6a2 2 0 0 0-2-2H6a2 2 0 0 0-2 2v8a2 2 0 0 0 2 2h2"/>',
  trash: '<path d="M4 7h16M10 11v6M14 11v6M6 7l1 12a1 1 0 0 0 1 1h8a1 1 0 0 0 1-1l1-12M9 7V4h6v3"/>',
  check: '<path d="M5 12.5l4.5 4.5L19 7.5"/>',
  search: '<circle cx="11" cy="11" r="6.5"/><path d="M20 20l-4.2-4.2"/>',
};

export function icon(name: keyof typeof ICONS): SVGElement {
  const t = document.createElement("template");
  t.innerHTML = `<svg class="icon" viewBox="0 0 24 24" aria-hidden="true" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">${ICONS[name]}</svg>`;
  return t.content.firstElementChild as SVGElement;
}

export const mb = (bytes: number) => `${Math.max(1, Math.round(bytes / 1e6))} MB`;

export function relTime(ms: number): string {
  const s = Math.max(0, Math.round((Date.now() - ms) / 1000));
  if (s < 45) return "just now";
  if (s < 3600) return `${Math.max(1, Math.round(s / 60))} min ago`;
  if (s < 86400) return `${Math.round(s / 3600)} h ago`;
  const d = Math.round(s / 86400);
  if (d === 1) return "yesterday";
  if (d < 7) return `${d} days ago`;
  return new Date(ms).toLocaleDateString(undefined, { day: "numeric", month: "short", year: "numeric" });
}

/** App-wide state shared by the wizard and the main screen. */
export const store = {
  settings: null as Settings | null,
  status: null as Status | null,
  languages: [] as LanguageRow[],
  hotkeys: [] as [string, string][],
  statusSubs: new Set<(s: Status) => void>(),
  setStatus(s: Status) {
    this.status = s;
    this.statusSubs.forEach((f) => f(s));
  },
  async save(patch: Partial<Settings>): Promise<Status> {
    const next = { ...(this.settings as Settings), ...patch };
    const st = await api.saveSettings(next);
    this.settings = next;
    this.setStatus(st);
    return st;
  },
  async refreshLanguages() {
    try {
      this.languages = dedupeLanguages(await api.listLanguages());
    } catch {
      /* keep the old list */
    }
  },
  langName(code: string): string {
    const base = code.split("-")[0];
    const row = this.languages.find((l) => l.code === code) ?? this.languages.find((l) => l.code === base);
    if (!row) return code;
    return row.code === code ? row.name : `${row.name} (${code.slice(base.length + 1)})`;
  },
  packOf(code: string): string | undefined {
    const base = code.split("-")[0];
    return this.languages.find((l) => l.code === code || l.code === base)?.pack;
  },
};

/**
 * list_languages() has one row per (language, pack), and a few codes ("en", "bn", "fa") sit in several packs.
 * install_language only takes a code, so keep one row per code: the pack Rust would use (an installed one,
 * else a pack that lists the code first, which is the one install_language downloads).
 */
export function dedupeLanguages(rows: LanguageRow[]): LanguageRow[] {
  const by = new Map<string, LanguageRow[]>();
  for (const r of rows) by.set(r.code, [...(by.get(r.code) ?? []), r]);
  return [...by.values()].map((c) => {
    const pick = c.find((r) => r.installed) ?? c.find((r) => r.pack.split("-")[0] === r.code) ?? c[0];
    return { ...pick, installed: c.some((r) => r.installed) };
  });
}

export function hotkeyValue(s: Settings): string {
  return s.hotkey.join("+");
}

export function hotkeyLabel(value: string): string {
  return store.hotkeys.find(([v]) => v === value)?.[1] ?? value;
}

/** Hotkey label without the platform note, e.g. "Fn" from "Fn (macOS)". */
export function shortHotkey(): string {
  const l = store.status?.hotkey_label || hotkeyLabel(hotkeyValue(store.settings!));
  return l.replace(/\s*\(.*?\)\s*/g, "").trim() || l;
}

export function engineView(e: Engine): { tone: "ok" | "busy" | "idle" | "bad"; text: string } {
  switch (e.state) {
    case "ready":
      return { tone: "ok", text: `Ready · ${store.langName(e.active)} · hold ${shortHotkey()}` };
    case "loading":
      return { tone: "busy", text: "Model loading…" };
    case "missing":
      return { tone: "idle", text: `${store.langName(e.language)} not downloaded` };
    case "not_configured":
      return { tone: "idle", text: "No language yet" };
    case "error":
      return { tone: "bad", text: `Engine error: ${e.message}` };
  }
}

/** Vertical radio list of hotkey choices; the selected row shows a check. */
export function hotkeyPicker(current: string, onPick: (v: string) => void): HTMLElement {
  const name = `hk-${Math.random().toString(36).slice(2, 8)}`;
  const choices = [...store.hotkeys];
  if (current && !choices.some(([v]) => v === current)) choices.unshift([current, current]);
  return h(
    "div",
    { class: "radio-list", role: "radiogroup", "aria-label": "Hotkey" },
    ...choices.map(([v, label]) =>
      h(
        "label",
        { class: "radio-row" },
        h("input", { type: "radio", name, value: v, checked: v === current, onchange: () => onPick(v), class: "sr-radio" }),
        h("span", { class: "radio-label" }, label),
        h("span", { class: "radio-code" }, v.replace(/\+/g, " + ")),
        h("span", { class: "radio-check" }, icon("check")),
      ),
    ),
  );
}

export function errorLine(): HTMLParagraphElement & { show(msg: string | null): void } {
  const p = h("p", { class: "error", role: "alert", hidden: true });
  return Object.assign(p, {
    show(msg: string | null) {
      p.hidden = !msg;
      p.textContent = msg ?? "";
    },
  });
}

export function toggle(id: string, on: boolean, onChange: (v: boolean) => void) {
  return h("input", { id, type: "checkbox", role: "switch", class: "switch", checked: on, onchange: (e: Event) => onChange((e.target as HTMLInputElement).checked) });
}

export function numberInput(id: string, value: number, min: number, max: number, onChange: (v: number) => void) {
  const el = h("input", { id, type: "number", min, max, step: 1, value, class: "input num", inputmode: "numeric" }) as HTMLInputElement;
  el.addEventListener("change", () => {
    const v = Math.max(min, Math.min(max, Math.round(Number(el.value) || 0)));
    el.value = String(v);
    onChange(v);
  });
  return el;
}

export function searchInput(placeholder: string) {
  const input = h("input", { type: "search", class: "input", placeholder, "aria-label": placeholder, autocomplete: "off", spellcheck: "false" });
  return { input, el: h("div", { class: "search" }, icon("search"), input) };
}
