// First-run wizard: Languages -> Microphone -> Permissions & hotkey -> Try it. One centred card.
import { api, errText, events, type Permissions, type Phase, type Transcript } from "./api";
import { languageList } from "./languages";
import { errorLine, h, hotkeyPicker, hotkeyValue, mount, shortHotkey, store } from "./ui";

type Step = { title: string; subtitle: string | (Node | string)[]; body: Node[]; primary: HTMLButtonElement };

export function renderWizard(root: HTMLElement, onDone: () => void, startAt = 0) {
  let step = 0;
  let cleanup: (() => void)[] = [];

  function go(n: number) {
    cleanup.forEach((f) => f());
    cleanup = [];
    step = n;
    const s = [stepLanguages, stepMic, stepPermissions, stepTry][step]();
    mount(
      root,
      h(
        "div",
        { class: "wizard" },
        h(
          "div",
          { class: "wizard-card" },
          h(
            "ol",
            { class: "step-dots", "aria-label": `Step ${step + 1} of 4` },
            ...[0, 1, 2, 3].map((i) => h("li", { class: i === step ? "now" : i < step ? "past" : "", "aria-current": i === step ? "step" : null })),
          ),
          h("h1", { class: "title" }, s.title),
          h("p", { class: "subtitle" }, ...(typeof s.subtitle === "string" ? [s.subtitle] : s.subtitle)),
          h("div", { class: "wizard-content" }, ...s.body),
          h(
            "div",
            { class: "wizard-foot" },
            step > 0 ? h("button", { class: "btn text", onclick: () => go(step - 1) }, "Back") : h("span"),
            s.primary,
          ),
        ),
      ),
    );
    root.querySelector<HTMLElement>("[data-autofocus]")?.focus({ preventScroll: true });
  }

  const primary = (label: string) => h("button", { class: "btn primary" }, label) as HTMLButtonElement;

  // Step 1 ----------------------------------------------------------------
  function stepLanguages(): Step {
    const err = errorLine();
    const btn = primary("Continue");
    const note = h("p", { class: "hint" });
    const refresh = () => {
      const n = store.settings!.languages.length;
      btn.disabled = n === 0 || ll.busy();
      note.textContent = n
        ? `Dictating in ${store.langName(store.settings!.active_language)} to start. You can add more later.`
        : "Add at least one language. Each one downloads a small model once.";
    };
    const ll = languageList({ onChange: refresh, compact: true });
    cleanup.push(ll.dispose);
    cleanup.push(events.download.on(refresh));
    btn.onclick = async () => {
      try {
        await store.save({});
        go(1);
      } catch (e) {
        err.show(errText(e));
      }
    };
    refresh();
    return {
      title: "Pick your languages",
      subtitle: "Models run on this device. Some languages share one download.",
      body: [ll.search, ll.list, note, ll.err, err],
      primary: btn,
    };
  }

  // Step 2 ----------------------------------------------------------------
  function stepMic(): Step {
    const err = errorLine();
    const out = h("div", { class: "mic-result" }, ...micReadout(null));
    const test = h("button", { class: "btn secondary", "data-autofocus": true }, "Test microphone") as HTMLButtonElement;
    const next = primary("Continue");

    test.onclick = async () => {
      test.disabled = true;
      test.textContent = "Listening for 2 s…";
      err.show(null);
      try {
        const r = await api.micTest(2);
        mount(out, ...micReadout(r));
      } catch (e) {
        err.show(`Could not open the microphone: ${errText(e)}`);
      } finally {
        test.disabled = false;
        test.textContent = "Test again";
      }
    };
    next.onclick = async () => {
      try {
        await store.save({});
        go(2);
      } catch (e) {
        err.show(errText(e));
      }
    };
    return {
      title: "Check your microphone",
      subtitle: "Press test and say a few words. The first time, your system asks whether Lowkey may use the microphone. Allow it.",
      body: [h("div", { class: "row-gap" }, test), out, err],
      primary: next,
    };
  }

  // Step 3 ----------------------------------------------------------------
  function stepPermissions(): Step {
    const err = errorLine();
    const permRow = h("div", { class: "perm-row", hidden: true });
    const hkErr = h("p", { class: "error", hidden: true });
    const next = primary("Continue");
    let perms: Permissions | null = null;
    let poll: number | undefined;
    let pick = hotkeyValue(store.settings!);

    function showHotkeyError() {
      const e = store.status?.hotkey_error;
      hkErr.hidden = !e;
      hkErr.textContent = e
        ? `Hotkey listener not running: ${e}${perms?.accessibility ? " Accessibility is allowed now; quit Lowkey from the menu bar and open it again." : ""}`
        : "";
    }

    function renderPerm() {
      if (!perms || perms.platform !== "macos") {
        permRow.hidden = true;
        return;
      }
      permRow.hidden = false;
      const ok = perms.accessibility === true;
      mount(
        permRow,
        h("span", { class: `dot ${ok ? "ok" : "idle"}` }),
        h("div", { class: "perm-text" }, h("div", { class: "perm-title" }, "Accessibility"), h("div", { class: "hint" }, ok ? "Allowed" : "Needed to notice the hotkey and type into other apps")),
        ok
          ? null
          : h(
              "button",
              {
                class: "btn secondary sm",
                onclick: async () => {
                  try {
                    await api.requestAccessibility();
                  } catch (e) {
                    err.show(errText(e));
                  }
                  startPoll();
                },
              },
              poll ? "Waiting…" : "Allow",
            ),
      );
      showHotkeyError();
    }

    function startPoll() {
      if (poll) return;
      poll = window.setInterval(async () => {
        perms = await api.permissions();
        if (perms.accessibility) {
          window.clearInterval(poll);
          poll = undefined;
        }
        renderPerm();
      }, 2000);
      renderPerm();
    }
    cleanup.push(() => poll && window.clearInterval(poll));
    store.statusSubs.add(showHotkeyError);
    cleanup.push(() => store.statusSubs.delete(showHotkeyError));
    api.permissions().then(
      (p) => {
        perms = p;
        renderPerm();
      },
      (e) => err.show(errText(e)),
    );

    const picker = hotkeyPicker(pick, async (v) => {
      pick = v;
      try {
        await store.save({ hotkey: [v] });
        showHotkeyError();
      } catch (e) {
        err.show(errText(e));
      }
    });
    next.onclick = async () => {
      try {
        await store.save({ hotkey: [pick] });
        go(3);
      } catch (e) {
        err.show(errText(e));
      }
    };
    return {
      title: "Permissions and hotkey",
      subtitle: "Pick the key you will hold while you talk. One you rarely press on its own works best.",
      body: [permRow, picker, hkErr, err],
      primary: next,
    };
  }

  // Step 4 ----------------------------------------------------------------
  function stepTry(): Step {
    const err = errorLine();
    const stateEl = h("span", {}, "Idle");
    const dot = h("span", { class: "dot idle" });
    const text = h("div", { class: "readout-text muted" }, "Your words show up here while you talk.");
    const done = primary("Done");
    const ta = h("textarea", { class: "textarea", rows: 3, placeholder: "Click here, hold the key, talk, release.", "data-autofocus": true, "aria-label": "Practice area" });

    cleanup.push(
      events.state.on((p) => {
        stateEl.textContent = phaseText(p.phase);
        dot.className = `dot ${phaseTone(p.phase)}`;
      }),
      events.transcript.on((t) => renderTranscript(text, t)),
    );
    done.onclick = async () => {
      done.disabled = true;
      try {
        await store.save({ setup_done: true });
        cleanup.forEach((f) => f());
        cleanup = [];
        onDone();
      } catch (e) {
        done.disabled = false;
        err.show(errText(e));
      }
    };
    return {
      title: "Try it",
      subtitle: ["Hold ", h("kbd", {}, shortHotkey()), ", speak, release. The text is typed wherever your cursor is."],
      body: [ta, h("div", { class: "readout", "aria-live": "polite" }, h("div", { class: "readout-head" }, dot, stateEl), text), err],
      primary: done,
    };
  }

  go(Math.max(0, Math.min(3, startAt)));
}

export function micReadout(r: { device: string; peak: number; rms: number } | null): Node[] {
  const db = (x: number) => (x > 0 ? 20 * Math.log10(x) : -100);
  const pct = (x: number) => Math.max(0, Math.min(100, ((db(x) + 60) / 60) * 100));
  if (!r)
    return [
      h("div", { class: "kv" }, h("span", { class: "muted" }, "Device"), h("span", {}, store.status?.mic_device ?? "Not tested yet")),
      h("div", { class: "level" }, h("div", { class: "level-fill", style: "width:0%" })),
    ];
  const verdict =
    r.peak < 0.003
      ? { cls: "error", text: "Silence. Check the microphone and that permission was granted." }
      : r.peak < 0.05
        ? { cls: "hint", text: "Quiet. Try speaking a little closer." }
        : { cls: "ok-text", text: "Sounds good." };
  return [
    h("div", { class: "kv" }, h("span", { class: "muted" }, "Device"), h("span", {}, r.device)),
    h("div", { class: "level", role: "meter", "aria-valuemin": 0, "aria-valuemax": 100, "aria-valuenow": Math.round(pct(r.peak)), "aria-label": "Peak level" }, h("div", { class: "level-fill", style: `width:${pct(r.peak)}%` })),
    h("div", { class: "kv small" }, h("span", { class: "muted num-text" }, `peak ${db(r.peak).toFixed(0)} dB · average ${db(r.rms).toFixed(0)} dB`)),
    h("p", { class: verdict.cls }, verdict.text),
  ];
}

export function phaseText(p: Phase): string {
  switch (p.state) {
    case "idle":
      return "Idle";
    case "listening":
      return "Listening…";
    case "finishing":
      return "Finishing…";
    case "inserted":
      return `Inserted ${p.chars} characters`;
    case "error":
      return `Error: ${p.message}`;
  }
}

export function phaseTone(p: Phase): string {
  return p.state === "listening" ? "rec" : p.state === "inserted" ? "ok" : p.state === "error" ? "bad" : p.state === "finishing" ? "busy" : "idle";
}

export function renderTranscript(el: HTMLElement, t: Transcript) {
  const main = [t.committed, t.open].filter(Boolean).join(" ");
  el.classList.toggle("muted", !main && !t.tail);
  if (!main && !t.tail) {
    el.textContent = "…";
    return;
  }
  mount(el, main, t.tail ? h("span", { class: "tail" }, (main ? " " : "") + t.tail) : null);
}
