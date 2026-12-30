// Main screen: top bar (wordmark, pill tabs, status chip) + History / Languages / Settings / About.
import { api, errText, events, type Entry, type InsertMode, type Phase, type Settings } from "./api";
import { activeChooser, languageList } from "./languages";
import { openUrl } from "./tauri";
import {
  engineView,
  errorLine,
  h,
  hotkeyPicker,
  hotkeyValue,
  icon,
  mount,
  numberInput,
  relTime,
  searchInput,
  shortHotkey,
  store,
  toggle,
} from "./ui";

export type Tab = "history" | "languages" | "settings" | "about";
const TABS: [Tab, string][] = [
  ["history", "History"],
  ["languages", "Languages"],
  ["settings", "Settings"],
  ["about", "About"],
];

export function renderApp(root: HTMLElement, initial: Tab = "history") {
  let teardown: (() => void)[] = [];
  let phase: Phase = { state: "idle" };

  // status chip ---------------------------------------------------------------
  const chipDot = h("span", { class: "dot idle" });
  const chipText = h("span", { class: "chip-text" });
  const chip = h("div", { class: "status-chip", role: "status", "aria-live": "polite" }, chipDot, chipText);

  function paintChip() {
    const st = store.status;
    if (!st) return;
    const v = engineView(st.engine);
    let tone: string = v.tone;
    let text = v.text;
    if (phase.state === "listening") (tone = "rec"), (text = "Listening…");
    else if (phase.state === "finishing") (tone = "rec-soft"), (text = "Finishing…");
    else if (phase.state === "error") (tone = "bad"), (text = phase.message);
    else if (st.hotkey_error && v.tone === "ok") (tone = "bad"), (text = `Hotkey off · ${st.hotkey_error}`);
    chipDot.className = `dot ${tone}`;
    chipText.textContent = text;
    chip.title = text;
  }
  store.statusSubs.add(paintChip);
  events.state.on((p) => {
    phase = p.phase.state === "inserted" ? { state: "idle" } : p.phase;
    paintChip();
  });

  // tabs -------------------------------------------------------------------------
  const tabButtons = TABS.map(([id, label]) =>
    h("button", { class: "pill", role: "tab", id: `tab-${id}`, "aria-controls": "panel", "data-tab": id, onclick: () => show(id) }, label),
  );
  const tabs = h("div", { class: "pills", role: "tablist", "aria-label": "Sections" }, ...tabButtons);
  tabs.addEventListener("keydown", (e) => {
    if (e.key !== "ArrowRight" && e.key !== "ArrowLeft") return;
    e.preventDefault();
    const i = tabButtons.indexOf(document.activeElement as HTMLButtonElement);
    const n = tabButtons[(i + (e.key === "ArrowRight" ? 1 : tabButtons.length - 1)) % tabButtons.length];
    n.focus();
    n.click();
  });
  const content = h("main", { class: "content", id: "panel", role: "tabpanel" });

  function show(t: Tab) {
    teardown.forEach((f) => f());
    teardown = [];
    tabButtons.forEach((b) => {
      const on = b.dataset.tab === t;
      b.setAttribute("aria-selected", String(on));
      b.tabIndex = on ? 0 : -1;
    });
    content.setAttribute("aria-labelledby", `tab-${t}`);
    const view = t === "history" ? historyView() : t === "languages" ? languagesView() : t === "settings" ? settingsView() : aboutView();
    mount(content, h("div", { class: "column" }, view));
    content.scrollTop = 0;
    const url = new URL(location.href);
    url.searchParams.set("tab", t);
    history.replaceState(null, "", url);
  }

  mount(
    root,
    h(
      "div",
      { class: "app" },
      h("header", { class: "topbar" }, h("div", { class: "wordmark" }, "lowkey"), tabs, h("div", { class: "topbar-right" }, chip)),
      content,
    ),
  );
  paintChip();
  show(initial);

  // History -------------------------------------------------------------------
  function historyView() {
    const search = searchInput("Search");
    const list = h("ul", { class: "list hist", role: "list" });
    const err = errorLine();
    const toast = h("div", { class: "toast", role: "status", "aria-live": "polite" });
    const clearSlot = h("div", { class: "clear-slot" });
    let entries: Entry[] = [];
    let timer: number | undefined;
    let toastTimer: number | undefined;

    function flash(msg: string) {
      toast.textContent = msg;
      toast.classList.add("show");
      window.clearTimeout(toastTimer);
      toastTimer = window.setTimeout(() => toast.classList.remove("show"), 1400);
    }

    async function load() {
      try {
        entries = await api.historyList(search.input.value);
        err.show(null);
      } catch (e) {
        err.show(errText(e));
      }
      render();
    }

    function clearButton() {
      mount(clearSlot, entries.length && !search.input.value ? h("button", { class: "btn text sm", onclick: confirmClear }, "Clear all") : null);
    }

    function confirmClear() {
      const n = entries.length;
      const yes = h("button", { class: "btn text sm danger" }, `Delete ${n} ${n === 1 ? "entry" : "entries"}?`) as HTMLButtonElement;
      yes.onclick = async () => {
        try {
          await api.historyClear();
          flash("History cleared");
        } catch (e) {
          err.show(errText(e));
        }
        await load();
      };
      mount(clearSlot, yes, h("button", { class: "btn text sm", onclick: () => clearButton() }, "Cancel"));
      yes.focus();
    }

    async function copy(e: Entry, textEl: HTMLElement) {
      try {
        await navigator.clipboard.writeText(e.text);
        flash("Copied");
      } catch {
        const r = document.createRange();
        r.selectNodeContents(textEl);
        const sel = window.getSelection();
        sel?.removeAllRanges();
        sel?.addRange(r);
        flash("Selected. Press Cmd+C or Ctrl+C to copy");
      }
    }

    function render() {
      clearButton();
      if (!entries.length) {
        mount(
          list,
          h(
            "li",
            { class: "empty" },
            search.input.value
              ? `Nothing matches "${search.input.value}".`
              : store.settings?.history_enabled
                ? `Hold ${shortHotkey()} and talk. Dictations show up here.`
                : "History is off in Settings, so dictations are not saved.",
          ),
        );
        return;
      }
      mount(
        list,
        ...entries.map((e) => {
          const textEl = h("div", { class: "hist-text" }, e.text);
          return h(
            "li",
            { class: "hist-row" },
            h(
              "div",
              { class: "hist-body" },
              textEl,
              h(
                "div",
                { class: "meta" },
                h("time", { datetime: new Date(e.ts_ms).toISOString(), title: new Date(e.ts_ms).toLocaleString() }, relTime(e.ts_ms)),
                ` · ${store.langName(e.lang)} · ${[...e.text].length} chars`,
              ),
            ),
            h(
              "div",
              { class: "hover-actions" },
              h("button", { class: "icon-btn", "aria-label": "Copy", title: "Copy", onclick: () => copy(e, textEl) }, icon("copy")),
              h(
                "button",
                {
                  class: "icon-btn danger",
                  "aria-label": "Delete",
                  title: "Delete",
                  onclick: async () => {
                    try {
                      await api.historyDelete(e.id);
                      entries = entries.filter((x) => x.id !== e.id);
                      render();
                    } catch (er) {
                      err.show(errText(er));
                    }
                  },
                },
                icon("trash"),
              ),
            ),
          );
        }),
      );
    }

    search.input.addEventListener("input", () => {
      window.clearTimeout(timer);
      timer = window.setTimeout(load, 180);
    });
    teardown.push(
      events.state.on((p) => {
        if (p.phase.state === "inserted") window.setTimeout(load, 150);
      }),
    );
    load();

    return h(
      "div",
      {},
      h(
        "section",
        { class: "card" },
        h("div", { class: "card-head" }, h("h2", { class: "card-title" }, "History"), clearSlot, search.el),
        err,
        list,
      ),
      toast,
    );
  }

  // Languages -----------------------------------------------------------------
  function languagesView() {
    const chooser = activeChooser(paintChip);
    const ll = languageList({ onChange: () => chooser.render() });
    const onStatus = () => chooser.render();
    store.statusSubs.add(onStatus);
    teardown.push(ll.dispose, () => store.statusSubs.delete(onStatus));
    return h(
      "div",
      {},
      h("section", { class: "card" }, h("h2", { class: "card-title" }, "Dictating in"), chooser.el),
      h("div", { class: "section-gap" }, ll.search),
      ll.err,
      h("section", { class: "card flush" }, ll.list),
    );
  }

  // Settings ------------------------------------------------------------------
  function settingsView() {
    const s = () => store.settings as Settings;
    const err = errorLine();
    const saved = h("span", { class: "saved", role: "status", "aria-live": "polite" });
    let savedTimer: number | undefined;

    async function save(patch: Partial<Settings>) {
      err.show(null);
      try {
        await store.save(patch);
        saved.textContent = "Saved";
        saved.classList.add("show");
        window.clearTimeout(savedTimer);
        savedTimer = window.setTimeout(() => saved.classList.remove("show"), 1200);
        return true;
      } catch (e) {
        err.show(`Could not save: ${errText(e)}`);
        return false;
      }
    }

    const hkErr = h("p", { class: "error" });
    const paintHkErr = () => {
      const e = store.status?.hotkey_error;
      hkErr.hidden = !e;
      hkErr.textContent = e ? `Hotkey listener not running: ${e}` : "";
    };
    paintHkErr();
    store.statusSubs.add(paintHkErr);
    teardown.push(() => store.statusSubs.delete(paintHkErr));

    // insert mode: segmented pill
    const modes: [InsertMode, string, string][] = [
      ["type", "Type", "Sends the text as key presses. Works almost everywhere and leaves your clipboard alone."],
      ["paste", "Paste", "Puts the text on the clipboard and pastes it, then restores your clipboard. Faster for long text."],
    ];
    const modeHint = h("p", { class: "hint" });
    const seg = h("div", { class: "segmented", role: "radiogroup", "aria-label": "Insert mode" });
    const paintSeg = () => {
      mount(
        seg,
        ...modes.map(([v, label]) =>
          h(
            "button",
            {
              role: "radio",
              "aria-checked": String(s().insert_mode === v),
              class: s().insert_mode === v ? "on" : "",
              onclick: async () => {
                await save({ insert_mode: v });
                paintSeg();
              },
            },
            label,
          ),
        ),
      );
      modeHint.textContent = modes.find(([v]) => v === s().insert_mode)?.[2] ?? "";
    };
    paintSeg();

    const testArea = h("textarea", { rows: 2, class: "textarea plain", placeholder: "The test sentence is typed here.", "aria-label": "Test area" });
    const testBtn = h("button", { class: "btn secondary" }, "Type a test sentence") as HTMLButtonElement;
    testBtn.onclick = async () => {
      testArea.focus();
      testBtn.disabled = true;
      testBtn.textContent = "Typing in 1.5 s…";
      try {
        await api.insertTest("Lowkey works.", 1500);
      } catch (e) {
        err.show(`Test failed: ${errText(e)}`);
      } finally {
        testBtn.disabled = false;
        testBtn.textContent = "Type a test sentence";
      }
    };

    return h(
      "div",
      {},
      err,
      h(
        "section",
        { class: "card" },
        h("div", { class: "card-head" }, h("h2", { class: "card-title" }, "Hotkey"), saved),
        h("p", { class: "hint first" }, "Hold it while you talk, release to insert."),
        hotkeyPicker(hotkeyValue(s()), (v) => save({ hotkey: [v] })),
        hkErr,
      ),
      h(
        "section",
        { class: "card" },
        h("h2", { class: "card-title" }, "Insert"),
        seg,
        modeHint,
        h("div", { class: "test-row" }, testArea, testBtn),
      ),
      h(
        "section",
        { class: "card" },
        h("h2", { class: "card-title" }, "History and privacy"),
        h("div", { class: "rows" },
          row("Keep history", "Saved in a local file on this device.", toggle("hist-on", s().history_enabled, (v) => save({ history_enabled: v }))),
          row("Keep for", "0 keeps everything.", h("span", { class: "suffixed" }, numberInput("retention", s().history_retention_days, 0, 3650, (v) => save({ history_retention_days: v })), h("span", { class: "muted" }, "days"))),
          row("Show overlay", "A small pill near the bottom of the screen while you talk.", toggle("overlay-on", s().show_overlay, (v) => save({ show_overlay: v }))),
          row("Recognizer threads", "0 = auto.", numberInput("threads", s().threads, 0, 32, (v) => save({ threads: v }))),
        ),
      ),
    );
  }

  // About ---------------------------------------------------------------------
  function aboutView() {
    const ver = h("span", { class: "num-text" }, "…");
    const engine = h("p", { class: "about-engine" });
    api.appVersion().then((v) => (ver.textContent = `Version ${v}`), () => (ver.textContent = "Version unknown"));

    function paint() {
      const st = store.status;
      if (!st) return;
      const e = st.engine;
      const parts = [
        engineView(e).text.split(" · hold")[0],
        e.state === "ready" || e.state === "loading" || e.state === "missing" ? `pack ${e.pack}` : null,
        store.settings?.active_language ? `language ${store.settings.active_language}` : null,
        `mic ${st.mic_device ?? "not used yet"}`,
      ].filter(Boolean);
      engine.textContent = parts.join(" · ");
    }
    api.getStatus().then((st) => store.setStatus(st), () => {});
    store.statusSubs.add(paint);
    teardown.push(() => store.statusSubs.delete(paint));
    paint();

    const link = (href: string, text: string) =>
      h("a", { href, class: "link", onclick: (e: Event) => (e.preventDefault(), openUrl(href).catch(() => {})) }, text);

    return h(
      "section",
      { class: "card about" },
      h("div", { class: "wordmark big" }, "lowkey"),
      h("p", { class: "muted" }, ver),
      engine,
      h(
        "div",
        { class: "links" },
        link("https://github.com/ivedmohan/lowkey", "GitHub"),
        link("https://github.com/dkaraush/tinyasr", "TinyASR"),
        link("https://github.com/ivedmohan/lowkey/issues", "Report a bug"),
      ),
      h(
        "p",
        { class: "privacy" },
        "Audio is processed on this device and nothing is uploaded. History is a local SQLite file you can clear at any time. There is no account. The only network use is downloading a language model when you add a language.",
      ),
    );
  }
}

function row(label: string, hint: string, control: HTMLElement) {
  const id = control.id || control.querySelector("input")?.id;
  return h(
    "div",
    { class: "set-row" },
    h("div", { class: "set-text" }, h("label", { for: id ?? null }, label), h("div", { class: "hint" }, hint)),
    control,
  );
}
