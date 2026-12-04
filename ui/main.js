const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;

const T = {
  internet: "Internet", disconnected: "Disconnected", disabled: "Disabled", noIp: "No IPv4",
  mac: "MAC", gateway: "Gateway", dns: "DNS", speed: "Speed", ipMode: "IP", dhcp: "DHCP",
  static: "Static", adapter: "Adapter", copied: "Copied", workgroup: "Workgroup", domain: "Domain",
  network: "Network adapters", error: "Error", lock: "Lock position", unlock: "Unlock position",
  light: "Light theme", dark: "Dark theme",
  days: (d) => (d === 1 ? "1 day" : `${d} days`),
  confirmDisable: (n) => `Disable network adapter “${n}”? This computer may lose its network connection.`,
};

const IDLE_MS = 5 * 60 * 1000; // auto-collapse after 5 minutes without hover
const ZMIN = 0.8, ZMAX = 2;

// Icons come from the shared SVG sprite (ui/assets/icons.svg).
const ic = (id, cls = "") => `<svg class="ic ${cls}"><use href="assets/icons.svg#i-${id}"/></svg>`;

const S = {
  machine: null,
  nics: [],
  publicIp: null,
  settings: { zoom: 1, opacity: 0.75, locked: false, theme: "dark", auto_collapse: true, collapsed: [] },
};
const busy = new Set();
const $ = (id) => document.getElementById(id);
const esc = (s) => String(s ?? "").replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c]));
const pad = (n) => String(n).padStart(2, "0");
const root = document.documentElement;

// ------------------------------------------------------------ formatting
function fmtUptime(ms) {
  if (!ms || ms < 0) return "—";
  const s = Math.floor(ms / 1000);
  const d = Math.floor(s / 86400);
  return `${T.days(d)} ${pad(Math.floor((s % 86400) / 3600))}:${pad(Math.floor((s % 3600) / 60))}:${pad(s % 60)}`;
}
function fmtDate(ms) {
  const d = new Date(ms);
  return `${pad(d.getDate())}/${pad(d.getMonth() + 1)}/${d.getFullYear()} ${pad(d.getHours())}:${pad(d.getMinutes())}:${pad(d.getSeconds())}`;
}
function fmtSpeed(bps) {
  if (!bps) return "—";
  if (bps >= 1e9) return `${+(bps / 1e9).toFixed(1)} Gbps`;
  if (bps >= 1e6) return `${+(bps / 1e6).toFixed(1)} Mbps`;
  return `${+(bps / 1e3).toFixed(0)} Kbps`;
}
const gb = (b) => (b / 1073741824).toFixed(1);

// ------------------------------------------------------------ render
function renderStatic() {
  const st = S.settings;
  root.dataset.theme = st.theme === "light" ? "light" : "dark";
  root.style.setProperty("--z", st.zoom);
  root.style.setProperty("--alpha", st.opacity);
  const lb = $("lockBtn");
  lb.innerHTML = ic(st.locked ? "lock" : "unlock");
  lb.classList.toggle("on", st.locked);
  lb.title = st.locked ? T.unlock : T.lock;
  card.classList.toggle("locked", st.locked);
  const light = root.dataset.theme === "light";
  // Shows the current theme; click to switch.
  $("themeBtn").innerHTML = ic(light ? "sun" : "moon");
  $("themeBtn").title = light ? `${T.light} — click for ${T.dark.toLowerCase()}` : `${T.dark} — click for ${T.light.toLowerCase()}`;
  $("netBtn").innerHTML = ic("net-cfg");
  $("opBtn").innerHTML = ic("opacity");
  const op = Math.round(st.opacity * 100);
  $("opRange").value = op;
  $("opVal").textContent = `${op}%`;
  $("closeBtn").innerHTML = ic("close");
}

function renderMachine() {
  const m = S.machine;
  if (!m) return;
  $("host").textContent = m.hostname || "—";
  $("host").dataset.copy = m.hostname;
  $("sub").textContent = `${m.user} · ${m.part_of_domain ? T.domain : T.workgroup}: ${m.domain}`;
  $("os").textContent = [m.os, m.os_version, m.build && `build ${m.build}`].filter(Boolean).join(" · ");
  $("cpuSpec").textContent = m.cpu || "—";
  $("boot").textContent = m.boot_ms ? fmtDate(m.boot_ms) : "—";
  tick();
}

function renderPublicIp() {
  const el = $("pubip");
  el.textContent = S.publicIp || "—";
  el.dataset.copy = S.publicIp || "";
}

function nicState(n) {
  if (!n.enabled || !n.connected) return "down";
  return n.internet ? "internet" : "up";
}

function renderNics() {
  const list = S.nics;
  $("netTitle").textContent = `${T.network} (${list.length})`;
  $("nics").innerHTML = list.map((n) => {
    const state = nicState(n) + (n.tailscale ? " tailscale" : "");
    const open = !S.settings.collapsed.includes(n.name); // details shown by default
    const ip = n.ipv4[0];
    const right = !n.enabled ? `<span class="nic-status">${T.disabled}</span>`
      : !n.connected ? `<span class="nic-status">${n.ipv4.length ? T.noIp : T.disconnected}</span>`
      : `<span class="nic-ip mono copy" data-copy="${esc(ip)}">${esc(ip)}</span>`;
    const detail = [
      [T.adapter, n.description, false],
      ...n.ipv4.slice(1).map((a) => ["IPv4", a, true]),
      [T.mac, n.mac, true],
      [T.gateway, n.gateways.join(", "), true],
      [T.dns, n.dns.join(", "), true],
      [T.speed, n.connected && !n.tailscale ? fmtSpeed(n.speed_bps) : "", false],
      [T.ipMode, n.dhcp == null ? "" : n.dhcp ? T.dhcp : T.static, false],
    ].filter(([, v]) => v)
      .map(([k, v, c]) => `<span class="lbl">${esc(k)}</span><span class="val${c ? " mono copy" : ""}"${c ? ` data-copy="${esc(v)}"` : ""}>${esc(v)}</span>`)
      .join("");
    return `<div class="nic ${state}${open ? " open" : ""}${busy.has(n.name) ? " busy" : ""}" data-name="${esc(n.name)}">
      <div class="nic-row nodrag" data-act="expand">
        <span class="chev">${ic("chevron")}</span>
        <span class="nic-name"><span class="dot">${ic(n.tailscale ? "vpn" : n.wifi ? "wifi" : "lan")}</span><b title="${esc(n.description)}">${esc(n.name)}</b>${n.internet ? `<span class="tag">${T.internet}</span>` : ""}${n.tailscale ? `<span class="tag ts">Tailscale</span>` : ""}</span>
        ${right}
        <label class="switch nodrag" data-act="toggle"><input type="checkbox"${n.enabled ? " checked" : ""}><span></span></label>
      </div>
      <div class="nic-detail">${detail}</div>
    </div>`;
  }).join("");
}

function renderAll() {
  renderStatic();
  renderMachine();
  renderPublicIp();
  renderNics();
  armIdle();
}

function tick() {
  if (S.machine?.boot_ms) $("uptime").textContent = fmtUptime(Date.now() - S.machine.boot_ms);
}

function renderStats(s) {
  const cpu = Math.round(s.cpu);
  const ram = s.ram_total ? (s.ram_used / s.ram_total) * 100 : 0;
  setBar($("cpuBar"), cpu);
  setBar($("ramBar"), ram);
  $("cpuVal").textContent = `${cpu}%`;
  $("ramVal").textContent = `${gb(s.ram_used)} / ${gb(s.ram_total)} GB`;
}
function setBar(el, pct) {
  el.style.width = `${Math.min(100, Math.max(0, pct))}%`;
  el.classList.toggle("warn", pct >= 70 && pct < 90);
  el.classList.toggle("hot", pct >= 90);
}

// ------------------------------------------------------------ ui helpers
let toastTimer;
function toast(msg, icon) {
  const el = $("toast");
  el.innerHTML = (icon ? ic(icon, "toast-ic") : "") + esc(msg);
  el.classList.add("show");
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => el.classList.remove("show"), 1800);
}

function confirmBox(text) {
  return new Promise((resolve) => {
    $("modalText").textContent = text;
    $("modal").hidden = false;
    const done = (v) => {
      $("modal").hidden = true;
      $("modalOk").onclick = $("modalCancel").onclick = null;
      resolve(v);
    };
    $("modalOk").onclick = () => done(true);
    $("modalCancel").onclick = () => done(false);
  });
}

async function copy(text) {
  if (!text) return;
  try {
    await navigator.clipboard.writeText(text);
    toast(`${T.copied}: ${text}`, "check");
  } catch (e) {
    toast(`${T.error}: ${e}`);
  }
}

async function toggleNic(name, enable) {
  if (!enable && !(await confirmBox(T.confirmDisable(name)))) return;
  busy.add(name);
  renderNics();
  try {
    await invoke("set_nic", { name, enable });
  } catch (e) {
    toast(`${T.error}: ${e}`);
  } finally {
    busy.delete(name);
    renderNics();
  }
}

function closeOpacity() {
  $("opPop").hidden = true;
  $("opBtn").classList.remove("on");
}

// ------------------------------------------------------------ auto-collapse
// After 5 minutes without the mouse over the widget it shrinks to the header
// (machine name); hovering it expands it again. The top edge stays in place.
let hovering = false;
let idleTimer;
function setMini(on) {
  if (on) closeOpacity();
  card.classList.toggle("mini", on);
}
function armIdle() {
  clearTimeout(idleTimer);
  if (!S.settings.auto_collapse) return setMini(false);
  if (!hovering) idleTimer = setTimeout(() => setMini(true), IDLE_MS);
}
root.addEventListener("mouseenter", () => {
  hovering = true;
  clearTimeout(idleTimer);
  setMini(false);
});
root.addEventListener("mouseleave", () => {
  hovering = false;
  armIdle();
});

// ------------------------------------------------------------ events
const card = $("card");

card.addEventListener("mousedown", (e) => {
  if (e.button !== 0 || e.target.closest(".nodrag, .copy") || S.settings.locked) return;
  invoke("start_drag");
});

card.addEventListener("click", (e) => {
  const copyEl = e.target.closest(".copy");
  if (copyEl) {
    e.stopPropagation();
    copy(copyEl.dataset.copy || copyEl.textContent);
    return;
  }
  const nicEl = e.target.closest(".nic");
  const act = e.target.closest("[data-act]")?.dataset.act;
  if (!nicEl || !act) return;
  const name = nicEl.dataset.name;
  if (act === "toggle") {
    e.preventDefault(); // state changes only after the adapter really changes
    const nic = S.nics.find((n) => n.name === name);
    if (nic && !busy.has(name)) toggleNic(name, !nic.enabled);
  } else if (act === "expand") {
    const open = !nicEl.classList.contains("open");
    nicEl.classList.toggle("open", open);
    S.settings.collapsed = S.settings.collapsed.filter((n) => n !== name).concat(open ? [] : [name]);
    invoke("set_expanded", { name, open });
  }
});

$("lockBtn").addEventListener("click", () => invoke("set_locked", { locked: !S.settings.locked }));
$("netBtn").addEventListener("click", () => invoke("open_network"));
$("closeBtn").addEventListener("click", () => invoke("hide_widget"));
$("themeBtn").addEventListener("click", () => {
  S.settings.theme = S.settings.theme === "light" ? "dark" : "light";
  renderStatic();
  invoke("set_theme", { theme: S.settings.theme });
});

// Opacity button: toggles a slider; the background updates live, saved on release.
$("opBtn").addEventListener("click", (e) => {
  e.stopPropagation();
  $("opPop").hidden = !$("opPop").hidden;
  $("opBtn").classList.toggle("on", !$("opPop").hidden);
});
$("opRange").addEventListener("input", (e) => {
  const v = +e.target.value;
  root.style.setProperty("--alpha", v / 100);
  $("opVal").textContent = `${v}%`;
});
$("opRange").addEventListener("change", (e) => {
  S.settings.opacity = +e.target.value / 100;
  invoke("set_opacity", { opacity: S.settings.opacity });
});
document.addEventListener("mousedown", (e) => {
  if (!$("opPop").hidden && !e.target.closest("#opPop, #opBtn")) closeOpacity();
});
document.addEventListener("contextmenu", (e) => e.preventDefault());

function applyZoom(z) {
  S.settings.zoom = z;
  root.style.setProperty("--z", z);
}

// Ctrl + mouse wheel: bigger / smaller (10% steps).
document.addEventListener("wheel", (e) => {
  if (!e.ctrlKey) return;
  e.preventDefault();
  const z = Math.min(ZMAX, Math.max(ZMIN, +(S.settings.zoom + (e.deltaY < 0 ? 0.1 : -0.1)).toFixed(2)));
  if (z === S.settings.zoom) return;
  applyZoom(z);
  invoke("set_zoom", { zoom: z });
}, { passive: false });

// Corner grips: drag to scale the whole widget. The opposite corner stays put.
let anchor = null; // { keepRight, keepBottom } while a left/top corner is dragged
let anchorTimer;
document.querySelectorAll(".grip").forEach((g) => {
  g.addEventListener("pointerdown", (e) => {
    if (e.button !== 0 || S.settings.locked) return;
    e.preventDefault();
    e.stopPropagation();
    clearTimeout(anchorTimer);
    const c = g.dataset.c;
    const r = card.getBoundingClientRect();
    const start = { x: e.screenX, y: e.screenY, z: S.settings.zoom, w: r.width, h: r.height };
    const sx = c.includes("e") ? 1 : -1;
    const sy = c.includes("s") ? 1 : -1;
    anchor = { keepRight: sx < 0, keepBottom: sy < 0 };
    g.setPointerCapture(e.pointerId);
    card.classList.add("resizing");
    const move = (ev) => {
      const fx = ((ev.screenX - start.x) * sx) / start.w;
      const fy = ((ev.screenY - start.y) * sy) / start.h;
      const z = Math.min(ZMAX, Math.max(ZMIN, start.z * (1 + Math.max(fx, fy))));
      applyZoom(+z.toFixed(3));
    };
    const up = () => {
      g.removeEventListener("pointermove", move);
      g.removeEventListener("pointerup", up);
      g.removeEventListener("pointercancel", up);
      card.classList.remove("resizing");
      const z = Math.round(S.settings.zoom * 20) / 20; // the backend stores 5% steps
      applyZoom(z);
      invoke("set_zoom", { zoom: z });
      anchorTimer = setTimeout(() => (anchor = null), 400);
    };
    g.addEventListener("pointermove", move);
    g.addEventListener("pointerup", up);
    g.addEventListener("pointercancel", up);
  });
});

// Keep the native window exactly the size of the card.
new ResizeObserver(() => {
  const r = card.getBoundingClientRect();
  invoke("resize", { w: Math.ceil(r.width), h: Math.ceil(r.height), ...(anchor || {}) });
}).observe(card);

async function init() {
  listen("stats", (e) => renderStats(e.payload));
  listen("machine", (e) => { S.machine = e.payload; renderMachine(); });
  listen("nics", (e) => { S.nics = e.payload; renderNics(); });
  listen("public_ip", (e) => { S.publicIp = e.payload; renderPublicIp(); });
  listen("settings", (e) => { S.settings = e.payload; renderAll(); });
  listen("toast", (e) => toast(e.payload));

  const snap = await invoke("get_snapshot");
  S.machine = snap.machine;
  S.nics = snap.nics;
  S.publicIp = snap.public_ip;
  S.settings = snap.settings;
  $("ver").textContent = `v${snap.version}`;
  renderAll();
  setInterval(tick, 1000);
}

init();
