// Entry for the main window: load state, then show the first-run wizard or the main screen.
// Deep links (handy in the browser mock): ?tab=history|languages|settings|about, ?setup=0&step=1..4.
import { api, errText, events } from "./api";
import { renderApp, type Tab } from "./app";
import { dedupeLanguages, h, mount, store } from "./ui";
import { renderWizard } from "./wizard";

const root = document.getElementById("root")!;
const params = new URLSearchParams(location.search);
const TABS: Tab[] = ["history", "languages", "settings", "about"];
const tabParam = params.get("tab") as Tab | null;
const initialTab: Tab = tabParam && TABS.includes(tabParam) ? tabParam : "history";

async function boot() {
  await Promise.all(Object.values(events).map((c) => c.start()));
  events.status.on((s) => store.setStatus(s));

  const [settings, status, languages, hotkeys] = await Promise.all([
    api.getSettings(),
    api.getStatus(),
    api.listLanguages(),
    api.hotkeyChoices(),
  ]);
  store.settings = settings;
  store.languages = dedupeLanguages(languages);
  store.hotkeys = hotkeys;
  store.setStatus(status);

  if (settings.setup_done) renderApp(root, initialTab);
  else renderWizard(root, () => renderApp(root), Number(params.get("step") ?? 1) - 1);
}

boot().catch((e) => {
  mount(
    root,
    h(
      "div",
      { class: "fatal" },
      h("h1", { class: "title" }, "Lowkey could not start its window"),
      h("p", { class: "muted" }, errText(e)),
      h("button", { class: "btn secondary", onclick: () => location.reload() }, "Try again"),
    ),
  );
});
