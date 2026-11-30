const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;

const I18N = {
  en: {
    uptime: "Uptime", boot: "Boot time", cpu: "CPU", ram: "RAM", publicIp: "Public IP",
    network: "Network adapters", internet: "Internet", disconnected: "Disconnected",
    disabled: "Disabled", noIp: "No IPv4", mac: "MAC", gateway: "Gateway", dns: "DNS",
    speed: "Speed", ipMode: "IP", dhcp: "DHCP", static: "Static", adapter: "Adapter",
    copied: "Copied", days: (d) => `${d}d`, workgroup: "Workgroup", domain: "Domain",
    confirmDisable: (n) => `Disable network adapter “${n}”? This computer may lose its network connection.`,
    disable: "Disable", cancel: "Cancel", lock: "Lock position", unlock: "Unlock position",
    openNet: "Open Network Connections", offline: "offline", error: "Error",
    quit: "Close WinDock (run it again from the Start menu)", opacity: "Background opacity",
  },
  vi: {
    uptime: "Đã chạy", boot: "Khởi động lúc", cpu: "CPU", ram: "RAM", publicIp: "IP Public",
    network: "Card mạng", internet: "Internet", disconnected: "Mất kết nối",
    disabled: "Đã tắt", noIp: "Chưa có IPv4", mac: "MAC", gateway: "Gateway", dns: "DNS",
    speed: "Tốc độ", ipMode: "Cấp IP", dhcp: "DHCP", static: "Tĩnh", adapter: "Card",
    copied: "Đã copy", days: (d) => `${d} ngày`, workgroup: "Workgroup", domain: "Domain",
    confirmDisable: (n) => `Tắt card mạng “${n}”? Máy có thể mất kết nối mạng.`,
    disable: "Tắt", cancel: "Huỷ", lock: "Khoá vị trí", unlock: "Mở khoá vị trí",
    openNet: "Mở Network Connections", offline: "không có mạng", error: "Lỗi",
    quit: "Đóng WinDock (chạy lại từ Start menu)", opacity: "Độ đậm nền",
  },
};

// Icons come from the shared SVG sprite (ui/assets/icons.svg).
const ic = (id, cls = "") => `<svg class="ic ${cls}"><use href="assets/icons.svg#i-${id}"/></svg>`;

const S = {
  machine: null,
  nics: [],
  publicIp: null,
  settings: { lang: "vi", zoom: 1, opacity: 0.75, locked: false, collapsed: [] },
};
const busy = new Set();
const $ = (id) => document.getElementById(id);
const L = () => I18N[S.settings.lang] || I18N.vi;
const esc = (s) => String(s ?? "").replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c]));
const pad = (n) => String(n).padStart(2, "0");

// ------------------------------------------------------------ formatting
function fmtUptime(ms) {
  if (!ms || ms < 0) return "—";
  const s = Math.floor(ms / 1000);
  const d = Math.floor(s / 86400);
  return `${L().days(d)} ${pad(Math.floor((s % 86400) / 3600))}:${pad(Math.floor((s % 3600) / 60))}:${pad(s % 60)}`;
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
  const t = L();
  document.documentElement.lang = S.settings.lang;
  document.documentElement.style.setProperty("--z", S.settings.zoom);
  document.documentElement.style.setProperty("--alpha", S.settings.opacity);
  document.querySelectorAll("[data-i18n]").forEach((el) => (el.textContent = t[el.dataset.i18n]));
  const lb = $("lockBtn");
  lb.innerHTML = ic(S.settings.locked ? "lock" : "unlock");
  lb.classList.toggle("on", S.settings.locked);
  lb.title = S.settings.locked ? t.unlock : t.lock;
  $("netBtn").innerHTML = ic("net-cfg");
  $("netBtn").title = t.openNet;
  $("opBtn").innerHTML = ic("opacity");
  $("opBtn").title = t.opacity;
  $("opLbl").textContent = t.opacity;
  const op = Math.round(S.settings.opacity * 100);
  $("opRange").value = op;
  $("opVal").textContent = `${op}%`;
  $("closeBtn").innerHTML = ic("close");
  $("closeBtn").title = t.quit;
  $("modalOk").textContent = t.disable;
  $("modalCancel").textContent = t.cancel;
}

function renderMachine() {
  const m = S.machine;
  if (!m) return;
  const t = L();
  $("host").textContent = m.hostname || "—";
  $("host").dataset.copy = m.hostname;
  $("sub").textContent = `${m.user} · ${m.part_of_domain ? t.domain : t.workgroup}: ${m.domain}`;
  $("os").textContent = [m.os, m.os_version, m.build && `build ${m.build}`].filter(Boolean).join(" · ");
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
  const t = L();
  const list = S.nics;
  $("netTitle").textContent = `${t.network} (${list.length})`;
  $("nics").innerHTML = list.map((n) => {
    const state = nicState(n) + (n.tailscale ? " tailscale" : "");
    const open = !S.settings.collapsed.includes(n.name); // details shown by default
    const ip = n.ipv4[0];
    const right = !n.enabled ? `<span class="nic-status">${t.disabled}</span>`
      : !n.connected ? `<span class="nic-status">${n.ipv4.length ? t.noIp : t.disconnected}</span>`
      : `<span class="nic-ip mono copy" data-copy="${esc(ip)}">${esc(ip)}</span>`;
    const detail = [
      [t.adapter, n.description, false],
      ...n.ipv4.slice(1).map((a) => ["IPv4", a, true]),
      [t.mac, n.mac, true],
      [t.gateway, n.gateways.join(", "), true],
      [t.dns, n.dns.join(", "), true],
      [t.speed, n.connected && !n.tailscale ? fmtSpeed(n.speed_bps) : "", false],
      [t.ipMode, n.dhcp == null ? "" : n.dhcp ? t.dhcp : t.static, false],
    ].filter(([, v]) => v)
      .map(([k, v, c]) => `<span class="lbl">${esc(k)}</span><span class="val${c ? " mono copy" : ""}"${c ? ` data-copy="${esc(v)}"` : ""}>${esc(v)}</span>`)
      .join("");
    return `<div class="nic ${state}${open ? " open" : ""}${busy.has(n.name) ? " busy" : ""}" data-name="${esc(n.name)}">
      <div class="nic-row nodrag" data-act="expand">
        <span class="chev">${ic("chevron")}</span>
        <span class="nic-name"><span class="dot">${ic(n.tailscale ? "vpn" : n.wifi ? "wifi" : "lan")}</span><b title="${esc(n.description)}">${esc(n.name)}</b>${n.internet ? `<span class="tag">${t.internet}</span>` : ""}${n.tailscale ? `<span class="tag ts">Tailscale</span>` : ""}</span>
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
    toast(`${L().copied}: ${text}`, "check");
  } catch (e) {
    toast(`${L().error}: ${e}`);
  }
}

async function toggleNic(name, enable) {
  if (!enable && !(await confirmBox(L().confirmDisable(name)))) return;
  busy.add(name);
  renderNics();
  try {
    await invoke("set_nic", { name, enable });
  } catch (e) {
    toast(`${L().error}: ${e}`);
  } finally {
    busy.delete(name);
    renderNics();
  }
}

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
$("closeBtn").addEventListener("click", () => invoke("quit_app"));

// Opacity button: toggles a slider; the background updates live, saved on release.
$("opBtn").addEventListener("click", (e) => {
  e.stopPropagation();
  $("opPop").hidden = !$("opPop").hidden;
  $("opBtn").classList.toggle("on", !$("opPop").hidden);
});
$("opRange").addEventListener("input", (e) => {
  const v = +e.target.value;
  document.documentElement.style.setProperty("--alpha", v / 100);
  $("opVal").textContent = `${v}%`;
});
$("opRange").addEventListener("change", (e) => {
  S.settings.opacity = +e.target.value / 100;
  invoke("set_opacity", { opacity: S.settings.opacity });
});
document.addEventListener("mousedown", (e) => {
  if (!$("opPop").hidden && !e.target.closest("#opPop, #opBtn")) {
    $("opPop").hidden = true;
    $("opBtn").classList.remove("on");
  }
});
document.addEventListener("contextmenu", (e) => e.preventDefault());

// Ctrl + mouse wheel: bigger / smaller text (10% steps, 80%–200%).
document.addEventListener("wheel", (e) => {
  if (!e.ctrlKey) return;
  e.preventDefault();
  const z = Math.min(2, Math.max(0.8, +(S.settings.zoom + (e.deltaY < 0 ? 0.1 : -0.1)).toFixed(2)));
  if (z === S.settings.zoom) return;
  S.settings.zoom = z;
  document.documentElement.style.setProperty("--z", z);
  invoke("set_zoom", { zoom: z });
}, { passive: false });

// Keep the native window exactly the size of the card.
new ResizeObserver(() => {
  const r = card.getBoundingClientRect();
  invoke("resize", { w: Math.ceil(r.width), h: Math.ceil(r.height) });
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
  renderAll();
  setInterval(tick, 1000);
}

init();
