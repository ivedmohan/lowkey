// Language list (wizard step 1 and the Languages tab) plus the "Dictating in" chooser.
import { api, errText, events, type DownloadEvent, type LanguageRow } from "./api";
import { errorLine, h, icon, mb, mount, searchInput, store } from "./ui";

const STAGE: Record<string, string> = {
  downloading: "Downloading",
  verifying: "Verifying",
  unpacking: "Unpacking",
  done: "Finishing",
  error: "Failed",
};

/** Pack currently downloading (installs run one at a time). */
let busyPack: string | null = null;
/** The row the user clicked; only it shows the progress bar even if other languages share the pack. */
let busyCode: string | null = null;
const lastEvent = new Map<string, DownloadEvent>();
let failedCode: string | null = null;

function paintProgress(root: ParentNode, ev: DownloadEvent) {
  root.querySelectorAll<HTMLElement>(`[data-pack="${CSS.escape(ev.pack)}"] .prog`).forEach((p) => {
    const pct = ev.total > 0 ? Math.min(100, Math.round((ev.received / ev.total) * 100)) : 0;
    const shown = ev.stage === "downloading" ? pct : 100;
    p.hidden = false;
    (p.querySelector(".prog-fill") as HTMLElement).style.width = `${shown}%`;
    p.querySelector(".prog-bar")?.setAttribute("aria-valuenow", String(shown));
    (p.querySelector(".prog-text") as HTMLElement).textContent =
      ev.stage === "error"
        ? `Failed: ${ev.error ?? "unknown error"}`
        : ev.stage === "downloading"
          ? `${STAGE.downloading} ${ev.file} · ${pct}% of ${mb(ev.total)}`
          : `${STAGE[ev.stage] ?? ev.stage} ${ev.file}`;
    p.classList.toggle("err", ev.stage === "error");
  });
}

export function languageList(opts: { onChange: () => void; compact?: boolean }) {
  const search = searchInput("Search languages");
  const list = h("ul", { class: `list lang-list${opts.compact ? " compact" : ""}`, role: "list" });
  const err = errorLine();
  // languages in use when the list opened stay on top; later changes do not reorder rows under the pointer
  const pinned = new Set(store.settings?.languages ?? []);

  const off = events.download.on((ev) => {
    lastEvent.set(ev.pack, ev);
    paintProgress(list, ev);
  });

  async function add(row: LanguageRow) {
    err.show(null);
    if (!row.installed) {
      if (busyPack) return;
      busyPack = row.pack;
      busyCode = row.code;
      failedCode = null;
      lastEvent.delete(row.pack);
      render();
      try {
        await api.installLanguage(row.code);
      } catch (e) {
        busyPack = null;
        failedCode = row.code;
        busyCode = null;
        err.show(`Could not download ${row.name}: ${errText(e)}`);
        render();
        const ev = lastEvent.get(row.pack);
        if (ev) paintProgress(list, ev);
        return;
      }
      busyPack = null;
      busyCode = null;
      lastEvent.delete(row.pack);
      await store.refreshLanguages();
    }
    const s = store.settings!;
    if (!s.languages.includes(row.code)) {
      try {
        await store.save({ languages: [...s.languages, row.code], active_language: s.active_language || row.code });
      } catch (e) {
        err.show(errText(e));
      }
    }
    render();
    opts.onChange();
  }

  async function remove(code: string) {
    err.show(null);
    const s = store.settings!;
    const rest = s.languages.filter((c) => c !== code);
    const pack = store.packOf(code);
    const packStillUsed = rest.some((c) => store.packOf(c) === pack);
    const cur = s.active_language;
    const activeGone = cur === code || (!packStillUsed && store.packOf(cur) === pack);
    try {
      await store.save({ languages: rest, active_language: activeGone ? (rest[0] ?? "") : cur });
      if (!packStillUsed) {
        await api.removeLanguage(code);
        await store.refreshLanguages();
      }
    } catch (e) {
      err.show(errText(e));
    }
    render();
    opts.onChange();
  }

  function render() {
    const q = search.input.value.trim().toLowerCase();
    const inUse = new Set(store.settings?.languages ?? []);
    const rows = store.languages
      .filter((l) => !q || l.name.toLowerCase().includes(q) || l.code.toLowerCase().startsWith(q))
      .sort((a, b) => Number(pinned.has(b.code)) - Number(pinned.has(a.code)) || a.name.localeCompare(b.name));
    if (!rows.length) {
      mount(list, h("li", { class: "empty" }, `No language matches "${search.input.value}".`));
      return;
    }
    mount(
      list,
      ...rows.map((row) => {
        const used = inUse.has(row.code);
        const downloading = busyCode === row.code;
        const failed = lastEvent.get(row.pack)?.stage === "error" && failedCode === row.code;
        let right: Node;
        if (used) {
          right = h(
            "span",
            { class: "row-actions" },
            h("span", { class: "installed" }, icon("check"), "Installed"),
            h(
              "button",
              {
                class: "btn text sm",
                disabled: inUse.size < 2 || !!busyPack,
                title: inUse.size < 2 ? "Keep at least one language" : `Remove ${row.name}`,
                onclick: () => remove(row.code),
              },
              "Remove",
            ),
          );
        } else if (row.installed) {
          right = h(
            "span",
            { class: "row-actions" },
            h("span", { class: "muted small" }, "Included"),
            h("button", { class: "btn secondary sm", title: `Already downloaded. Add ${row.name} to your languages.`, onclick: () => add(row) }, "Use"),
          );
        } else {
          right = h(
            "span",
            { class: "row-actions" },
            h("span", { class: "num-text" }, mb(row.pack_size)),
            h(
              "button",
              { class: "btn primary sm", disabled: !!busyPack, "aria-label": `Add ${row.name}`, onclick: () => add(row) },
              downloading ? "Adding…" : "Add",
            ),
          );
        }
        return h(
          "li",
          { class: "lang-row", "data-pack": row.pack },
          h("div", { class: "lang-line" }, h("span", { class: "lang-name" }, row.name), h("span", { class: "code-chip" }, row.code), right),
          !downloading && !failed
            ? null
            : h(
            "div",
            { class: "prog" },
            h("div", { class: "prog-bar", role: "progressbar", "aria-valuemin": 0, "aria-valuemax": 100, "aria-label": `${row.name} download` }, h("div", { class: "prog-fill" })),
            h("div", { class: "prog-text" }, "Starting download…"),
          ),
        );
      }),
    );
    for (const ev of lastEvent.values()) paintProgress(list, ev);
  }

  search.input.addEventListener("input", render);
  render();
  return { search: search.el, list, err, render, dispose: off, busy: () => !!busyPack };
}

/** "Dictating in": the user's languages (and script variants once the engine is ready) as pill chips. */
export function activeChooser(onSaved?: () => void) {
  const el = h("div", { class: "active-chooser" });
  const err = errorLine();

  function render() {
    const s = store.settings!;
    const st = store.status;
    const opts: string[] = [];
    const push = (c: string) => c && !opts.includes(c) && opts.push(c);
    s.languages.forEach(push);
    if (st?.engine.state === "ready") st.engine.langs.forEach(push);
    push(s.active_language);
    const variants = opts.filter((c) => c.includes("-") && opts.includes(c.split("-")[0]));
    mount(
      el,
      h(
        "div",
        { class: "chips", role: "radiogroup", "aria-label": "Dictating in" },
        ...opts.map((c) =>
          h(
            "button",
            {
              class: `chip${c === s.active_language ? " on" : ""}`,
              role: "radio",
              "aria-checked": String(c === s.active_language),
              title: c,
              onclick: async () => {
                try {
                  await store.save({ active_language: c });
                  err.show(null);
                } catch (e) {
                  err.show(errText(e));
                }
                render();
                onSaved?.();
              },
            },
            store.langName(c),
          ),
        ),
      ),
      variants.length
        ? h(
            "p",
            { class: "hint" },
            variants
              .map((v) => {
                const [b, script] = v.split("-");
                return `"${b}" writes English words in Latin script; "${v}" writes everything in ${script} script.`;
              })
              .join(" "),
          )
        : null,
      st?.engine.state !== "ready" ? h("p", { class: "hint" }, "Script variants show up here once the model has loaded.") : null,
      err,
    );
  }
  render();
  return { el, render };
}
