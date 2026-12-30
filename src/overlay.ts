import { inTauri, invoke, listen, mockEmit } from "./tauri";

let t0 = 0;
let nEvents = 0;
const diag = (m: string) => { if (inTauri) void invoke("ui_log", { msg: m }).catch(() => {}); };

type Transcript = { committed: string; open: string; tail: string };
type StatePayload = { phase: { state: string; chars?: number; message?: string }; lang: string };

const pill = document.getElementById("pill")!;
const text = document.getElementById("text")!;
const timer = document.getElementById("timer")!;

let started: number | null = null;
let tick: number | undefined;

function setText(main: string, tail = "", hint = "") {
  text.replaceChildren();
  if (hint) {
    const h = document.createElement("span");
    h.className = "hint";
    h.textContent = hint;
    text.appendChild(h);
  }
  if (main) {
    const m = document.createElement("span");
    m.className = "main";
    m.textContent = main;
    text.appendChild(m);
  }
  if (tail) {
    const s = document.createElement("span");
    s.className = "tail";
    s.textContent = (main ? " " : "") + tail;
    text.appendChild(s);
  }
  // the text box is direction:rtl so the newest words stay visible; the mark keeps trailing punctuation in place
  text.appendChild(document.createTextNode("‎"));
}

function fmt(ms: number) {
  const s = Math.floor(ms / 1000);
  return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}`;
}

function startTimer() {
  started = performance.now();
  timer.textContent = "0:00";
  window.clearInterval(tick);
  tick = window.setInterval(() => { if (started !== null) timer.textContent = fmt(performance.now() - started); }, 250);
}

function stopTimer() {
  window.clearInterval(tick);
  started = null;
}

listen<Transcript>("lowkey://transcript", (e) => {
  const t = e.payload;
  nEvents++;
  const n = nEvents;
  requestAnimationFrame(() => diag(`overlay painted transcript #${n} (${(t.committed + t.open + t.tail).length} chars) at +${Math.round(performance.now() - t0)} ms`));
  const main = [t.committed, t.open].filter(Boolean).join(" ");
  if (!main && !t.tail) setText("", "", pill.classList.contains("listening") ? "Listening…" : "");
  else setText(main, t.tail);
});

listen<StatePayload>("lowkey://state", (e) => {
  const st = e.payload.phase.state;
  pill.className = `${st} show`;
  switch (st) {
    case "listening":
      t0 = performance.now();
      nEvents = 0;
      requestAnimationFrame(() => diag("overlay painted listening state"));
      startTimer();
      if (!text.textContent?.trim()) setText("", "", "Listening…");
      break;
    case "finishing":
      stopTimer();
      break;
    case "inserted":
      stopTimer();
      setText("", "", `Inserted ${e.payload.phase.chars} characters`);
      break;
    case "error":
      stopTimer();
      setText("", "", e.payload.phase.message ?? "Something went wrong");
      break;
    case "idle":
      stopTimer();
      pill.classList.remove("show");
      window.setTimeout(() => setText("", "", "Listening…"), 200);
      break;
  }
});

// Outside Tauri (plain browser, for design review) play a scripted sequence with clearly fake text.
if (!inTauri) {
  const fire = mockEmit;
  const steps: Array<[number, string, unknown]> = [
    [300, "lowkey://state", { phase: { state: "listening" }, lang: "en" }],
    [900, "lowkey://transcript", { committed: "", open: "", tail: "Mock overlay" }],
    [1500, "lowkey://transcript", { committed: "Mock overlay text,", open: "this is", tail: "generated" }],
    [2300, "lowkey://transcript", { committed: "Mock overlay text, this is generated", open: "for the design", tail: "review" }],
    [3600, "lowkey://state", { phase: { state: "finishing" }, lang: "en" }],
    [4100, "lowkey://transcript", { committed: "Mock overlay text, this is generated for the design review.", open: "", tail: "" }],
    [4200, "lowkey://state", { phase: { state: "inserted", chars: 59 }, lang: "en" }],
    [5400, "lowkey://state", { phase: { state: "idle" }, lang: "en" }],
  ];
  const run = () => steps.forEach(([t, name, payload]) => window.setTimeout(() => fire(name, payload), t));
  run();
  window.setInterval(run, 7000);
}
