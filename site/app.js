// No analytics, no tracking. One request to the GitHub API to pick the right download for this machine.
(function () {
  const REPO = "ivedmohan/lowkey";
  const ua = navigator.userAgent;
  const plat = (navigator.userAgentData && navigator.userAgentData.platform) || navigator.platform || "";
  const isMac = /Mac/i.test(plat) && !/iPhone|iPad/.test(ua);
  const isWin = /Win/i.test(plat);
  const isLinux = /Linux/i.test(plat) && !/Android/.test(ua);

  function fmt(bytes) { return bytes >= 1048576 ? (bytes / 1048576).toFixed(bytes >= 10485760 ? 0 : 1) + " MB" : Math.round(bytes / 1024) + " KB"; }

  function pick(assets, arch) {
    const by = (re) => assets.find((a) => re.test(a.name));
    if (isMac) return arch === "x64" ? by(/_x64\.dmg$/) : by(/_aarch64\.dmg$/);
    if (isWin) return by(/-setup\.exe$/) || by(/\.msi$/);
    if (isLinux) return by(/\.AppImage$/) || by(/\.deb$/);
    return null;
  }

  async function macArch() {
    // Apple Silicon Macs report an Apple GPU; Intel Macs do not. Best effort, user can pick the other file below.
    try {
      const c = document.createElement("canvas").getContext("webgl");
      const ext = c && c.getExtension("WEBGL_debug_renderer_info");
      const r = ext ? c.getParameter(ext.UNMASKED_RENDERER_WEBGL) : "";
      if (/Apple (M|GPU)/i.test(r)) return "arm64";
      if (/Intel|AMD|Radeon/i.test(r)) return "x64";
    } catch (_) {}
    if (navigator.userAgentData && navigator.userAgentData.getHighEntropyValues) {
      try { const v = await navigator.userAgentData.getHighEntropyValues(["architecture"]); if (v.architecture === "arm") return "arm64"; if (v.architecture === "x86") return "x64"; } catch (_) {}
    }
    return "arm64";
  }

  async function run() {
    const btn = document.getElementById("download-btn");
    const label = document.getElementById("download-label");
    const sub = document.getElementById("download-sub");
    const list = document.getElementById("asset-list");
    const osName = isMac ? "macOS" : isWin ? "Windows" : isLinux ? "Linux" : "";
    if (osName) label.textContent = "Download for " + osName;
    let rel;
    try {
      const r = await fetch("https://api.github.com/repos/" + REPO + "/releases/latest", { headers: { Accept: "application/vnd.github+json" } });
      if (!r.ok) throw new Error(r.status);
      rel = await r.json();
    } catch (_) { return; }
    document.getElementById("version-text").textContent = rel.tag_name;
    const assets = rel.assets || [];
    const arch = isMac ? await macArch() : "";
    const a = pick(assets, arch);
    if (a) {
      btn.href = a.browser_download_url;
      label.textContent = "Download for " + osName + (isMac ? (arch === "arm64" ? " (Apple Silicon)" : " (Intel)") : "");
      sub.textContent = rel.tag_name + " · " + fmt(a.size);
    } else {
      sub.textContent = rel.tag_name;
    }
    const groups = [
      ["macOS Apple Silicon", /_aarch64\.dmg$/], ["macOS Intel", /_x64\.dmg$/],
      ["Windows installer", /-setup\.exe$/], ["Windows MSI", /\.msi$/],
      ["Linux AppImage", /\.AppImage$/], ["Linux .deb", /\.deb$/], ["Linux .rpm", /\.rpm$/],
    ];
    const rows = groups.map(([name, re]) => [name, assets.find((x) => re.test(x.name))]).filter(([, x]) => x);
    if (rows.length) {
      list.innerHTML = "";
      for (const [name, x] of rows) {
        const li = document.createElement("li");
        const link = document.createElement("a"); link.href = x.browser_download_url; link.textContent = name + " · " + x.name;
        const size = document.createElement("span"); size.className = "size"; size.textContent = fmt(x.size);
        li.append(link, size); list.appendChild(li);
      }
      const li = document.createElement("li"); const all = document.createElement("a"); all.href = rel.html_url; all.textContent = "Release notes and all files"; li.appendChild(all); list.appendChild(li);
    }
  }

  document.querySelectorAll(".copy").forEach((b) => b.addEventListener("click", async () => {
    const code = document.getElementById(b.dataset.copy);
    try { await navigator.clipboard.writeText(code.textContent); b.textContent = "Copied"; setTimeout(() => (b.textContent = "Copy"), 1200); } catch (_) { const r = document.createRange(); r.selectNodeContents(code); const s = getSelection(); s.removeAllRanges(); s.addRange(r); }
  }));

  // Overlay demo: a scripted sentence, not a recording.
  const main = document.getElementById("demo-main"), tail = document.getElementById("demo-tail"), hint = document.getElementById("demo-hint"), timer = document.getElementById("demo-timer"), pill = document.getElementById("pill");
  const words = "Can we move the design review to Thursday at four, and send the invoice before Friday.".split(" ");
  const reduce = matchMedia("(prefers-reduced-motion: reduce)").matches;
  function play() {
    let i = 0; const t0 = performance.now();
    pill.classList.remove("done"); pill.classList.add("listening"); main.textContent = ""; tail.textContent = ""; hint.textContent = "Listening…";
    const tick = setInterval(() => {
      const s = Math.floor((performance.now() - t0) / 1000); timer.textContent = Math.floor(s / 60) + ":" + String(s % 60).padStart(2, "0");
      if (i < words.length) { hint.textContent = ""; main.textContent = words.slice(0, Math.max(0, i - 1)).join(" "); tail.textContent = (i > 1 ? " " : "") + words.slice(Math.max(0, i - 1), i + 1).join(" "); i++; }
      else { clearInterval(tick); main.textContent = words.join(" "); tail.textContent = ""; pill.classList.add("done"); hint.textContent = ""; setTimeout(() => { hint.textContent = "Inserted " + words.join(" ").length + " characters"; main.textContent = ""; }, 700); setTimeout(play, 4200); }
    }, reduce ? 10000 : 330);
  }
  if (reduce) { main.textContent = words.join(" "); hint.textContent = ""; pill.classList.add("done"); } else play();
  run();
})();
