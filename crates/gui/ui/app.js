// wallpaperd GUI. Talks to Rust through window.ipc (see bridge.rs).
"use strict";

const ENV = window.__WP_ENV || {};
const IMAGE_EXTS = ["jpg", "jpeg", "jfif", "png", "bmp", "dib", "tif", "tiff", "webp", "heic", "avif"];

// ---- bridge ----------------------------------------------------------------------------

const wp = (window.wp = {
  _id: 0,
  _pending: new Map(),
  call(op, args = {}) {
    const id = ++this._id;
    return new Promise((resolve, reject) => {
      this._pending.set(id, { resolve, reject });
      window.ipc.postMessage(JSON.stringify({ id, op, args }));
    });
  },
  _reply(id, ok, value) {
    const p = this._pending.get(id);
    if (!p) return;
    this._pending.delete(id);
    ok ? p.resolve(value) : p.reject(new Error(value));
  },
  req(r) {
    return this.call("request", r).catch((e) => {
      if (e.message === "not_running") setOnline(false);
      throw e;
    });
  },
  onDrag(paths) {
    $("#drop").classList.toggle("hidden", !paths);
    if (paths) $("#drop-target").textContent = "on " + targetLabel(dropTarget());
  },
  onDrop(paths) {
    $("#drop").classList.add("hidden");
    if (paths && paths.length) apply(dropTarget(), { source: paths[0] });
  },
});

// ---- tiny DOM helpers ----------------------------------------------------------------

const $ = (s, el = document) => el.querySelector(s);
const $$ = (s, el = document) => [...el.querySelectorAll(s)];

function h(tag, attrs, ...kids) {
  const el = document.createElement(tag);
  for (const [k, v] of Object.entries(attrs || {})) {
    if (v == null || v === false) continue;
    if (k === "class") el.className = v;
    else if (k === "style") el.style.cssText = v;
    else if (k.startsWith("on")) el.addEventListener(k.slice(2), v);
    else if (k in el && typeof v !== "string") el[k] = v;
    else el.setAttribute(k, v === true ? "" : v);
  }
  for (const kid of kids.flat()) {
    if (kid == null || kid === false) continue;
    el.append(kid instanceof Node ? kid : document.createTextNode(String(kid)));
  }
  return el;
}

const ICONS = {
  monitor: '<rect x="2.5" y="4" width="19" height="13" rx="2"/><path d="M8 21h8M12 17v4"/>',
  image: '<rect x="3" y="3" width="18" height="18" rx="2.5"/><circle cx="9" cy="9" r="2"/><path d="M21 15l-5-5L5 21"/>',
  sliders: '<path d="M4 6h9M17 6h3M4 12h3M11 12h9M4 18h11M19 18h1"/><circle cx="15" cy="6" r="2"/><circle cx="9" cy="12" r="2"/><circle cx="17" cy="18" r="2"/>',
  blocks: '<rect x="3" y="3" width="7" height="7" rx="1.5"/><rect x="14" y="3" width="7" height="7" rx="1.5"/><rect x="3" y="14" width="7" height="7" rx="1.5"/><path d="M17.5 14v7M14 17.5h7"/>',
  activity: '<path d="M3 12h4l3-8 4 16 3-8h4"/>',
  play: '<path d="M7 4.5v15l13-7.5z"/>',
  pause: '<path d="M8 5v14M16 5v14"/>',
  power: '<path d="M12 3v9"/><path d="M6.3 6.3a8 8 0 1 0 11.4 0"/>',
  folder: '<path d="M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z"/>',
  globe: '<circle cx="12" cy="12" r="9"/><path d="M3 12h18M12 3a14 14 0 0 1 0 18M12 3a14 14 0 0 0 0 18"/>',
  palette: '<path d="M12 3a9 9 0 1 0 0 18c1.1 0 2-.9 2-2 0-.5-.2-1-.5-1.3-.3-.4-.5-.8-.5-1.3 0-1.1.9-2 2-2h2.3A4.7 4.7 0 0 0 21 9.7C21 5.9 17 3 12 3z"/><circle cx="7.5" cy="11" r="1.2"/><circle cx="10" cy="7" r="1.2"/><circle cx="15" cy="7" r="1.2"/>',
  trash: '<path d="M4 7h16M10 11v6M14 11v6M6 7l1 12a2 2 0 0 0 2 2h6a2 2 0 0 0 2-2l1-12M9 7V4h6v3"/>',
  plus: '<path d="M12 5v14M5 12h14"/>',
  x: '<path d="M7 7l10 10M17 7L7 17"/>',
  check: '<path d="M5 12.5l4.5 4.5L19 7.5"/>',
  up: '<path d="M12 19V5M5 12l7-7 7 7"/>',
  chevron: '<path d="M9 6l6 6-6 6"/>',
  refresh: '<path d="M20 11a8 8 0 1 0-2.3 5.7"/><path d="M20 4v7h-7"/>',
  external: '<path d="M14 4h6v6M20 4l-9 9M18 14v4a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h4"/>',
  sparkle: '<path d="M12 3l1.8 5.2L19 10l-5.2 1.8L12 17l-1.8-5.2L5 10l5.2-1.8z"/><path d="M19 15l.8 2.2L22 18l-2.2.8L19 21l-.8-2.2L16 18l2.2-.8z"/>',
  video: '<rect x="3" y="5" width="13" height="14" rx="2"/><path d="M16 10l5-3v10l-5-3"/>',
  windows: '<rect x="3.5" y="3.5" width="7.5" height="7.5" rx="1"/><rect x="13" y="3.5" width="7.5" height="7.5" rx="1"/><rect x="3.5" y="13" width="7.5" height="7.5" rx="1"/><rect x="13" y="13" width="7.5" height="7.5" rx="1"/>',
  shuffle: '<path d="M3 7h3.5c2 0 3.2 1 4.3 2.7l2.4 4.6C14.3 16 15.5 17 17.5 17H21M3 17h3.5c1.4 0 2.4-.5 3.2-1.4M14.3 8.4C15.1 7.5 16.1 7 17.5 7H21M18 4l3 3-3 3M18 14l3 3-3 3"/>',
  clock: '<circle cx="12" cy="12" r="9"/><path d="M12 7v5l3 2"/>',
  volume: '<path d="M4 9.5v5h3.5L12 19V5L7.5 9.5z"/><path d="M15.5 9a4 4 0 0 1 0 6M18 6.5a7.5 7.5 0 0 1 0 11"/>',
  mouse: '<rect x="6" y="3" width="12" height="18" rx="6"/><path d="M12 7v3"/>',
  fit: '<path d="M4 9V5a1 1 0 0 1 1-1h4M15 4h4a1 1 0 0 1 1 1v4M20 15v4a1 1 0 0 1-1 1h-4M9 20H5a1 1 0 0 1-1-1v-4"/>',
  battery: '<rect x="2.5" y="7" width="17" height="10" rx="2"/><path d="M22 10.5v3M6 10v4"/>',
  lock: '<rect x="4.5" y="10.5" width="15" height="10" rx="2"/><path d="M8 10.5V7a4 4 0 0 1 8 0v3.5"/>',
  gauge: '<path d="M4.5 17a8 8 0 1 1 15 0"/><path d="M12 13l4-4"/>',
  file: '<path d="M14 3H7a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h10a2 2 0 0 0 2-2V8z"/><path d="M14 3v5h5"/>',
  code: '<path d="M8 8l-4 4 4 4M16 8l4 4-4 4"/>',
  download: '<path d="M12 4v11M7 10l5 5 5-5M5 20h14"/>',
  info: '<circle cx="12" cy="12" r="9"/><path d="M12 11v5M12 8h.01"/>',
  stop: '<rect x="6" y="6" width="12" height="12" rx="2"/>',
  layers: '<path d="M12 3l9 5-9 5-9-5z"/><path d="M3 13l9 5 9-5"/>',
  edit: '<path d="M4 20h4L19 9l-4-4L4 16z"/><path d="M13.5 6.5l4 4"/>',
  rocket: '<path d="M5 15c-1.5 1.5-2 5-2 5s3.5-.5 5-2M9 15l-3-3c1.5-4 5-9 13-9 0 8-5 11.5-9 13z"/><circle cx="15" cy="9" r="1.5"/>',
};

function icon(name, cls = "") {
  const t = document.createElement("template");
  t.innerHTML = `<svg class="ico ${cls}" viewBox="0 0 24 24">${ICONS[name] || ICONS.info}</svg>`;
  return t.content.firstChild;
}

function hydrateIcons(root = document) {
  for (const el of $$("i[data-icon]", root)) el.replaceWith(icon(el.dataset.icon));
}

function toast(msg, kind = "info") {
  const el = h("div", { class: `toast ${kind}` }, icon(kind === "ok" ? "check" : kind === "error" ? "info" : "sparkle"), h("div", {}, msg));
  $("#toasts").append(el);
  setTimeout(() => {
    el.classList.add("out");
    setTimeout(() => el.remove(), 260);
  }, kind === "error" ? 6000 : 3000);
}

const fail = (e) => {
  if (!e) return;
  if (e.message !== "not_running") toast(e.message || String(e), "error");
  else if (!["displays", "behavior", "plugins"].includes(S.page)) toast("wallpaperd isn’t running. Start it from the Displays page.", "error");
};

const basename = (p) => (p || "").replace(/[\\/]+$/, "").split(/[\\/]/).pop() || p;
const dirname = (p) => (p || "").replace(/[\\/][^\\/]*$/, "");
const extOf = (p) => (/\.([^.\\/]+)$/.exec(p || "") || [])[1]?.toLowerCase() || "";
const isUrl = (s) => /^[a-z][a-z0-9+.-]+:\/\//i.test(s || "");
const isColor = (s) => /^#[0-9a-f]{6}$/i.test(s || "");
const thumbUrl = (p, size = 480, v = "") => `/thumb?s=${size}&p=${encodeURIComponent(p)}${v ? "&v=" + v : ""}`;
const truthy = (v, d) => (v == null ? d : /^(true|1|yes|on)$/i.test(String(v)));
const same = (a, b) => JSON.stringify(a) === JSON.stringify(b);

// ---- state ---------------------------------------------------------------------------

const S = {
  online: null,
  status: null,
  plugins: [],
  sel: 0, // monitor index or "all"
  page: localStorage.getItem("page") || "displays",
  theme: null, // loaded in init()
  firstImage: new Map(), // slideshow folder -> first image path
  lib: {
    roots: [],
    custom: JSON.parse(localStorage.getItem("libFolders") || "[]"),
    path: localStorage.getItem("libPath") || null,
    filter: "all",
    listing: null,
    target: "all",
  },
};

// ---- app theme (this app only, not Windows) ------------------------------------------

const ACCENTS = [
  "#0078d4", "#0063b1", "#2d7d9a", "#0099bc", "#00b7c3", "#038387", "#00b294", "#018574", "#10893e", "#107c10", "#498205", "#767676",
  "#ffb900", "#ff8c00", "#f7630c", "#ca5010", "#da3b01", "#e81123", "#c30052", "#e3008c", "#bf0077", "#b146c2", "#8764b8", "#6b69d6",
];
const THEME_DEFAULT = { mode: "system", accent: null, mica: true };
const sysDark = matchMedia("(prefers-color-scheme: dark)");

function loadTheme() {
  try {
    return { ...THEME_DEFAULT, ...JSON.parse(localStorage.getItem("theme") || "{}") };
  } catch {
    return { ...THEME_DEFAULT };
  }
}

/** Black or white text, whichever reads better on `hex`. */
function onColor(hex) {
  const [r, g, b] = [1, 3, 5]
    .map((i) => parseInt(hex.slice(i, i + 2), 16) / 255)
    .map((c) => (c <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4));
  return 0.2126 * r + 0.7152 * g + 0.0722 * b > 0.36 ? "#000" : "#fff";
}

function applyTheme() {
  const t = S.theme;
  const dark = t.mode === "system" ? sysDark.matches : t.mode === "dark";
  const root = document.documentElement;
  root.dataset.theme = dark ? "dark" : "light";
  root.style.setProperty("--accent-base", t.accent || ENV.accent || "#0078d4");
  if (t.accent) {
    // A picked colour is used exactly as chosen.
    root.style.setProperty("--accent", t.accent);
    root.style.setProperty("--on-accent", onColor(t.accent));
  } else {
    // Windows accent: tuned per theme the way Windows does it (see app.css).
    root.style.removeProperty("--accent");
    root.style.removeProperty("--on-accent");
  }
  document.body.classList.toggle("mica", !!ENV.mica && t.mica);
  // The native title bar (and the Mica tint) follow the app's choice too.
  wp.call("set_theme", { dark: t.mode === "system" ? null : dark }).catch(() => {});
}

function saveTheme(patch) {
  Object.assign(S.theme, patch);
  localStorage.setItem("theme", JSON.stringify(S.theme));
  applyTheme();
}

sysDark.addEventListener("change", () => S.theme.mode === "system" && applyTheme());

/** Swatch grid + native picker + hex box. Calls onChange(hex) as the user picks. */
function colorPicker(value, swatches, onChange) {
  const picker = h("input", { type: "color", value: value || "#000000" });
  const hex = h("input", { type: "text", value: value || "", maxlength: 7, placeholder: "#rrggbb", style: "width:110px;font-family:var(--mono)" });
  const grid = h("div", { class: "swatches" });
  const mark = (v) => {
    for (const sw of grid.children) sw.classList.toggle("sel", sw.dataset.c === v);
  };
  const set = (v, from) => {
    v = v.toLowerCase();
    if (from !== picker) picker.value = v;
    if (from !== hex) hex.value = v;
    mark(v);
    onChange(v);
  };
  for (const c of swatches) grid.append(h("button", { class: "swatch", style: `background:${c}`, "data-c": c, title: c, onclick: () => set(c) }));
  picker.addEventListener("input", () => set(picker.value, picker));
  hex.addEventListener("input", () => {
    const v = hex.value.startsWith("#") ? hex.value : "#" + hex.value;
    if (isColor(v)) set(v, hex);
  });
  mark((value || "").toLowerCase());
  return h("div", {}, grid, h("div", { class: "color-row" }, picker, hex, h("span", { class: "hint" }, "Custom: pick or type a hex code")));
}

function setOnline(on) {
  if (S.online === on) return;
  S.online = on;
  if (!on) S.status = null;
  $("#offline").classList.toggle("hidden", on || !["displays", "behavior", "plugins"].includes(S.page));
  renderPill();
}

async function refresh() {
  try {
    const [st, pl] = await Promise.all([wp.req({ cmd: "status" }), S.plugins.length ? null : wp.req({ cmd: "plugins" })]);
    setOnline(true);
    if (pl) {
      S.plugins = pl;
      if (S.lib.listing) renderGallery();
    }
    const changed = !same(st, S.status);
    S.status = st;
    if (changed) renderAll();
  } catch (e) {
    if (e.message !== "not_running") console.warn(e);
    renderPill();
  }
}

function renderAll() {
  renderPill();
  renderDisplays();
  renderLibTargets();
  if (S.page === "behavior") renderBehavior();
  if (S.page === "plugins") renderPlugins();
  if (S.page === "library") markCurrentTiles();
}

// ---- classification ------------------------------------------------------------------

function pluginFor(source) {
  if (isUrl(source)) {
    const scheme = source.split("://")[0].toLowerCase();
    return S.plugins.find((p) => p.manifest.schemes.includes(scheme))?.manifest.name;
  }
  const ext = extOf(source);
  return S.plugins.find((p) => p.manifest.extensions.includes(ext))?.manifest.name;
}

/** "image" | "video" | "web" | <plugin name> | null for a file extension. */
function classifyExt(ext) {
  if (IMAGE_EXTS.includes(ext)) return "image";
  const p = S.plugins.find((p) => p.manifest.extensions.includes(ext));
  return p ? p.manifest.name : null;
}

function allPluginExts() {
  return [...new Set([...IMAGE_EXTS, ...S.plugins.flatMap((p) => p.manifest.extensions.filter((e) => e !== "dir"))])];
}

const KIND_LABEL = { none: "No wallpaper", image: "Image", slideshow: "Slideshow", color: "Solid color" };
function kindLabel(kind) {
  if (KIND_LABEL[kind]) return KIND_LABEL[kind];
  const name = kind.replace(/^plugin:/, "");
  return { video: "Video", web: "Web" }[name] || name[0].toUpperCase() + name.slice(1);
}

function stateChip(state, kind) {
  if (!state || state === "idle") return kind === "none" ? null : h("span", { class: "chip" }, "Static");
  if (state === "running") return h("span", { class: "chip ok" }, h("span", { class: "pulse" }), "Live");
  if (state === "paused") return h("span", { class: "chip warn" }, icon("pause"), "Paused");
  if (state === "starting") return h("span", { class: "chip accent" }, "Starting…");
  if (state.startsWith("error")) return h("span", { class: "chip bad" }, "Error");
  return h("span", { class: "chip" }, state);
}

// ---- artwork (previews) --------------------------------------------------------------

function placeholder(kind, ico) {
  return h("div", { class: `ph ${kind}` }, icon(ico));
}

/** Preview for a monitor's current wallpaper. */
function art(mon, size = 640) {
  const box = h("div", { class: "art" });
  const wpr = mon.wallpaper;
  const kind = mon.kind;
  if (!wpr || kind === "none") {
    box.append(placeholder("none", "monitor"));
  } else if (kind === "color") {
    box.style.background = wpr.source;
  } else if (kind === "image") {
    box.append(img(wpr.source, size, () => placeholder("plugin", "image")));
  } else if (kind === "slideshow") {
    box.append(placeholder("slideshow", "shuffle"));
    firstImage(wpr.source).then((p) => {
      if (p) {
        box.replaceChildren(img(p, size, () => placeholder("slideshow", "shuffle")));
      }
    });
  } else if (kind === "plugin:web") {
    box.append(placeholder("web", "globe"));
  } else if (kind.startsWith("plugin:")) {
    const ph = () => placeholder(kind === "plugin:video" ? "video" : "plugin", kind === "plugin:video" ? "video" : "blocks");
    box.append(isUrl(wpr.source) ? ph() : img(wpr.source, size, ph));
  }
  return box;
}

function img(path, size, fallback, v) {
  const el = h("img", { src: thumbUrl(path, size, v), loading: "lazy", decoding: "async", draggable: "false" });
  el.addEventListener("error", () => el.replaceWith(fallback()), { once: true });
  return el;
}

async function firstImage(dir) {
  if (S.firstImage.has(dir)) return S.firstImage.get(dir);
  try {
    const l = await wp.call("list_dir", { path: dir });
    const f = l.files.find((f) => IMAGE_EXTS.includes(f.ext));
    S.firstImage.set(dir, f ? f.path : null);
    return f ? f.path : null;
  } catch {
    return null;
  }
}

// ---- navigation ----------------------------------------------------------------------

function go(page) {
  S.page = page;
  localStorage.setItem("page", page);
  $$(".nav-item").forEach((b) => b.classList.toggle("active", b.dataset.page === page));
  $$(".page").forEach((p) => p.classList.toggle("active", p.id === "page-" + page));
  $("#offline").classList.toggle("hidden", S.online !== false || !["displays", "behavior", "plugins"].includes(page));
  $("#main").scrollTop = 0;
  if (page === "behavior") renderBehavior();
  if (page === "plugins") renderPlugins();
  if (page === "appearance") renderAppearance();
  if (page === "library") openLibrary();
  if (page === "activity") loadLog(true);
}

function renderPill() {
  const pill = $("#daemon-pill");
  const st = S.status;
  pill.className = "daemon-pill " + (S.online === false ? "off" : st?.paused ? "paused" : st ? "ok" : "");
  $("#daemon-text").textContent =
    S.online === false ? "wallpaperd isn’t running" : !st ? "Connecting…" : st.paused ? "Live wallpapers paused" : "Running";
  const btn = $("#btn-pause-all");
  btn.disabled = !st;
  btn.replaceChildren(icon(st?.paused ? "play" : "pause"), h("span", {}, st?.paused ? "Resume live wallpapers" : "Pause live wallpapers"));
}

// ---- displays ------------------------------------------------------------------------

const monitors = () => S.status?.monitors || [];
const selMonitor = () => (S.sel === "all" ? null : monitors().find((m) => m.index === S.sel) || monitors()[0]);

function targetLabel(t) {
  return t === "all" ? "all displays" : `Display ${Number(t) + 1}`;
}

function dropTarget() {
  return S.page === "library" ? S.lib.target : S.sel === "all" ? "all" : String(selMonitor()?.index ?? 0);
}

function renderDisplays() {
  const mons = monitors();
  if (S.sel !== "all" && !mons.some((m) => m.index === S.sel)) S.sel = mons[0]?.index ?? 0;
  renderMap(mons);
  renderNow();
  renderOptions();
  $("#sel-all").classList.toggle("active", S.sel === "all");
}

function renderMap(mons) {
  const map = $("#monitor-map");
  map.replaceChildren();
  if (!mons.length) return;
  const minX = Math.min(...mons.map((m) => m.x)), minY = Math.min(...mons.map((m) => m.y));
  const maxX = Math.max(...mons.map((m) => m.x + m.width)), maxY = Math.max(...mons.map((m) => m.y + m.height));
  const W = map.clientWidth || 800, H = map.clientHeight || 230, pad = 28;
  const scale = Math.min((W - pad * 2) / (maxX - minX), (H - pad * 2) / (maxY - minY));
  const offX = (W - (maxX - minX) * scale) / 2, offY = (H - (maxY - minY) * scale) / 2;
  const gap = 5;
  for (const m of mons) {
    const el = h(
      "div",
      {
        class: "mon" + (S.sel === "all" || S.sel === m.index ? " sel" : ""),
        title: `Display ${m.index + 1} · ${m.width}×${m.height}`,
        style: `left:${offX + (m.x - minX) * scale + gap}px; top:${offY + (m.y - minY) * scale + gap}px; width:${m.width * scale - gap * 2}px; height:${m.height * scale - gap * 2}px`,
        onclick: () => {
          S.sel = m.index;
          renderDisplays();
        },
      },
      art(m, 480),
      h("div", { class: "num" }, m.index + 1),
      m.state === "running" || m.state === "paused" ? h("div", { class: "live" }, stateChip(m.state, m.kind)) : null,
    );
    map.append(el);
  }
}

/** The wallpaper shared by the selection, or null when "all" have different ones. */
function selWallpaper() {
  if (S.sel !== "all") return selMonitor()?.wallpaper || null;
  const ws = monitors().map((m) => m.wallpaper);
  return ws.every((w) => same(w, ws[0])) ? ws[0] : null;
}

function renderNow() {
  const now = $("#now");
  const m = selMonitor();
  const mons = monitors();
  if (!mons.length) return now.replaceChildren();
  const ref = m || mons[0];
  const wpr = selWallpaper();
  const kind = S.sel === "all" ? (wpr ? ref.kind : "mixed") : ref.kind;
  const errState = S.sel === "all" ? mons.find((x) => x.state.startsWith("error"))?.state : ref.state.startsWith("error") ? ref.state : null;

  let title = "Windows wallpaper", path = "Not managed by wallpaperd";
  if (kind === "mixed") (title = "Different wallpapers"), (path = "Pick something below to use it everywhere");
  else if (wpr) {
    title = kind === "color" ? wpr.source.toUpperCase() : isUrl(wpr.source) ? wpr.source.replace(/^[a-z]+:\/\//i, "").replace(/\/$/, "") : basename(wpr.source);
    path = wpr.source;
  }
  const eyebrow = S.sel === "all" ? `All displays · ${mons.length}` : `Display ${ref.index + 1} · ${ref.width} × ${ref.height}`;
  const preview = h("div", { class: "preview" }, kind === "mixed" ? placeholder("none", "windows") : art(ref, 640));

  now.replaceChildren(
    preview,
    h(
      "div",
      { style: "min-width:0" },
      h("div", { class: "eyebrow" }, eyebrow),
      h("h2", { title }, title),
      h("div", { class: "path", title: path }, path),
      h("div", { class: "chips" }, kind !== "mixed" && wpr ? h("span", { class: "chip accent" }, kindLabel(kind)) : null, kind !== "mixed" ? stateChip(ref.state, kind) : null),
      errState ? h("div", { class: "err-text" }, errState.replace(/^error:\s*/, "")) : null,
      h(
        "div",
        { class: "row-actions" },
        wpr && !isColor(wpr.source) && !isUrl(wpr.source)
          ? h("button", { class: "btn", onclick: () => wp.call("open", { path: wpr.source }).catch(fail) }, icon("folder"), "Show in folder")
          : null,
        wpr || kind === "mixed"
          ? h("button", { class: "btn danger", onclick: () => clearSel() }, icon("trash"), "Remove")
          : null,
      ),
    ),
  );
}

function selTarget() {
  return S.sel === "all" ? "all" : String(selMonitor()?.index ?? 0);
}

async function apply(target, wallpaper, quiet) {
  const w = { options: {}, ...wallpaper };
  try {
    await wp.req({ cmd: "set", monitor: target, wallpaper: w });
    if (!quiet) toast(`Applied to ${targetLabel(target)}`, "ok");
  } catch (e) {
    fail(e);
  }
  await refresh();
}

async function clearSel() {
  try {
    await wp.req({ cmd: "clear", monitor: selTarget() });
    toast(`Removed from ${targetLabel(selTarget())}`, "ok");
  } catch (e) {
    fail(e);
  }
  refresh();
}

let optTimer = null;
/** Change the selection's current wallpaper (fit/options) and re-apply it. */
function patchCurrent(fn, delay = 0) {
  const cur = selWallpaper();
  if (!cur) return;
  const next = JSON.parse(JSON.stringify(cur));
  next.options = next.options || {};
  fn(next);
  clearTimeout(optTimer);
  optTimer = setTimeout(() => apply(selTarget(), next, true), delay);
}

// rows ---------------------------------------------------------------------------------

function row(ico, title, desc, ...ctl) {
  return h("div", { class: "row" }, h("div", { class: "ico-wrap" }, icon(ico)), h("div", { class: "text" }, h("b", {}, title), desc ? h("span", {}, desc) : null), h("div", { class: "ctl" }, ...ctl));
}

function toggle(checked, onchange, disabled) {
  return h("label", { class: "switch" }, h("input", { type: "checkbox", checked: !!checked, disabled: !!disabled, onchange: (e) => onchange(e.target.checked) }), h("span"));
}

function seg(options, value, onpick) {
  return h(
    "div",
    { class: "seg" },
    options.map(([v, label]) => h("button", { class: v === value ? "active" : "", onclick: () => onpick(v) }, label)),
  );
}

function select(options, value, onchange) {
  const s = h("select", { onchange: (e) => onchange(e.target.value) }, options.map(([v, label]) => h("option", { value: v }, label)));
  s.value = value;
  if (s.value !== String(value)) {
    s.append(h("option", { value }, value));
    s.value = value;
  }
  return s;
}

function slider(value, min, max, oninput, disabled) {
  const r = h("input", { type: "range", min, max, value, disabled: !!disabled });
  const paint = () => r.style.setProperty("--p", ((r.value - min) / (max - min)) * 100 + "%");
  const label = h("span", { style: "min-width:34px;text-align:right" }, r.value + "%");
  r.addEventListener("input", () => {
    paint();
    label.textContent = r.value + "%";
    oninput(r.value);
  });
  paint();
  return [r, label];
}

const FITS = [["fill", "Fill"], ["fit", "Fit"], ["stretch", "Stretch"], ["center", "Center"], ["tile", "Tile"], ["span", "Span"]];
const INTERVALS = [["60", "1 minute"], ["300", "5 minutes"], ["600", "10 minutes"], ["900", "15 minutes"], ["1800", "30 minutes"], ["3600", "1 hour"], ["10800", "3 hours"], ["86400", "1 day"]];
const SPEEDS = [["0.5", "0.5×"], ["0.75", "0.75×"], ["1.0", "Normal"], ["1.25", "1.25×"], ["1.5", "1.5×"], ["2.0", "2×"]];

function renderOptions() {
  const host = $("#options");
  // Don't yank a control out from under the user while they're using it.
  if (host.contains(document.activeElement) && document.activeElement.matches("input[type=text], input[type=range], select")) return;
  const wpr = selWallpaper();
  const ref = selMonitor() || monitors()[0];
  if (!wpr || !ref) return host.replaceChildren();
  const kind = ref.kind;
  const o = wpr.options || {};
  const rows = [];

  if (kind === "image" || kind === "slideshow") {
    rows.push(row("fit", "Fit", "How the picture fills the screen", seg(FITS, wpr.fit || "fill", (v) => patchCurrent((w) => (w.fit = v)))));
  }
  if (kind === "slideshow") {
    rows.push(row("clock", "Change picture every", null, select(INTERVALS, o.interval || "600", (v) => patchCurrent((w) => (w.options.interval = v)))));
    rows.push(row("shuffle", "Shuffle", "Play pictures in random order", toggle(truthy(o.shuffle, false), (v) => patchCurrent((w) => (w.options.shuffle = String(v))))));
    rows.push(row("folder", "Include subfolders", null, toggle(truthy(o.recursive, false), (v) => patchCurrent((w) => (w.options.recursive = String(v))))));
  }
  if (kind === "plugin:video") {
    const muted = truthy(o.mute, true);
    rows.push(row("volume", "Sound", "Play the video's audio", toggle(!muted, (v) => patchCurrent((w) => (w.options.mute = String(!v))))));
    rows.push(row("volume", "Volume", null, ...slider(Number(o.volume ?? 50), 0, 100, (v) => patchCurrent((w) => (w.options.volume = String(v)), 500), muted)));
    rows.push(row("gauge", "Playback speed", null, select(SPEEDS, o.speed || "1.0", (v) => patchCurrent((w) => (w.options.speed = v)))));
    rows.push(row("fit", "Fit", null, seg(FITS.slice(0, 3), wpr.fit || o.fit || "fill", (v) => patchCurrent((w) => (w.fit = v)))));
  }
  if (kind === "plugin:web") {
    rows.push(row("mouse", "Interactive", "Let the page react to the mouse when you're on the desktop", toggle(truthy(o.interactive, true), (v) => patchCurrent((w) => (w.options.interactive = String(v))))));
    rows.push(row("volume", "Sound", "Allow the page to play audio", toggle(!truthy(o.mute, false), (v) => patchCurrent((w) => (w.options.mute = String(!v))))));
  }

  host.replaceChildren(
    h(
      "div",
      { class: "card" },
      h("div", { class: "card-title" }, h("div", {}, h("h3", {}, "Options"), h("p", {}, `${kindLabel(kind)} settings for ${targetLabel(selTarget())}`))),
      rows.length ? h("div", { class: "rows", style: "margin-top:12px" }, rows) : null,
      advanced(wpr),
    ),
  );
}

function advanced(wpr) {
  const handlers = [["", "Automatic"], ["image", "Image"], ["slideshow", "Slideshow"], ["color", "Solid color"], ...S.plugins.map((p) => [p.manifest.name, `${p.manifest.name} plugin`])];
  const entries = Object.entries(wpr.options || {});
  const list = h("div", {});
  const draw = () => {
    list.replaceChildren(
      ...entries.map(([k, v], i) =>
        h(
          "div",
          { class: "kv" },
          h("input", { type: "text", value: k, placeholder: "key", oninput: (e) => (entries[i][0] = e.target.value) }),
          h("input", { type: "text", value: v, placeholder: "value", oninput: (e) => (entries[i][1] = e.target.value) }),
          h("button", { class: "btn icon ghost", title: "Remove", onclick: () => (entries.splice(i, 1), draw()) }, icon("x")),
        ),
      ),
    );
  };
  draw();
  return h(
    "details",
    { class: "adv" },
    h("summary", {}, icon("chevron"), "Advanced"),
    h(
      "div",
      { class: "rows", style: "margin-top:8px" },
      row("layers", "Handler", "Which built-in handler or plugin shows this source", select(handlers, wpr.plugin || "", (v) => patchCurrent((w) => (v ? (w.plugin = v) : delete w.plugin)))),
      h(
        "div",
        { class: "row", style: "display:block" },
        h("div", { class: "text" }, h("b", {}, "Handler options"), h("span", {}, "Raw key/value options passed to the handler (see each plugin's plugin.toml)")),
        list,
        h(
          "div",
          { class: "row-actions", style: "margin-top:10px" },
          h("button", { class: "btn", onclick: () => (entries.push(["", ""]), draw()) }, icon("plus"), "Add option"),
          h(
            "button",
            {
              class: "btn accent",
              onclick: () =>
                patchCurrent((w) => {
                  w.options = Object.fromEntries(entries.filter(([k]) => k.trim()).map(([k, v]) => [k.trim(), v]));
                }),
            },
            "Save options",
          ),
        ),
      ),
    ),
  );
}

// pickers ------------------------------------------------------------------------------

async function pickFile(target) {
  try {
    const p = await wp.call("pick_file", { exts: allPluginExts().concat(["html", "htm"]).filter((v, i, a) => a.indexOf(v) === i) });
    if (p) apply(target, { source: p });
  } catch (e) {
    fail(e);
  }
}

async function pickFolder(target) {
  try {
    const p = await wp.call("pick_folder", { title: "Choose a folder of pictures" });
    if (p) apply(target, { source: p, options: { interval: "600" } });
  } catch (e) {
    fail(e);
  }
}

function dialog(build) {
  const d = $("#dlg");
  const close = () => d.close();
  d.replaceChildren(build(close));
  hydrateIcons(d);
  d.showModal();
  const first = d.querySelector("input[type=text], input[type=url]");
  if (first) first.focus();
}

function webDialog(target) {
  dialog((close) => {
    const url = h("input", { type: "url", placeholder: "https://example.com", value: "" });
    const go = () => {
      let v = url.value.trim();
      if (!v) return;
      if (!isUrl(v)) v = "https://" + v;
      close();
      apply(target, { source: v });
    };
    url.addEventListener("keydown", (e) => e.key === "Enter" && go());
    return h(
      "div",
      {},
      h(
        "div",
        { class: "dlg-body" },
        h("h2", {}, "Web wallpaper"),
        h("p", {}, "A web page, an interactive HTML wallpaper, or a video link such as YouTube, Twitch or a live stream."),
        h("label", { class: "field" }, h("span", {}, "Address or video link"), url),
        h("div", { class: "or" }, "or use a local one"),
        h(
          "div",
          { class: "row-actions" },
          h("button", { class: "btn", onclick: async () => { const p = await wp.call("pick_file", { exts: ["html", "htm"] }).catch(fail); if (p) { close(); apply(target, { source: p }); } } }, icon("file"), "HTML file…"),
          h("button", { class: "btn", onclick: async () => { const p = await wp.call("pick_folder", { title: "Choose a folder with index.html" }).catch(fail); if (p) { close(); apply(target, { source: p, plugin: "web" }); } } }, icon("folder"), "Folder with index.html…"),
        ),
      ),
      h("div", { class: "dlg-foot" }, h("button", { class: "btn", onclick: close }, "Cancel"), h("button", { class: "btn accent", onclick: go }, "Apply")),
    );
  });
}

const SWATCHES = [
  "#000000", "#1e1e2e", "#0f172a", "#1f2937", "#374151", "#6b7280", "#d1d5db", "#ffffff",
  "#7f1d1d", "#b91c1c", "#ea580c", "#d97706", "#ca8a04", "#65a30d", "#15803d", "#0f766e",
  "#0e7490", "#0369a1", "#1d4ed8", "#4338ca", "#6d28d9", "#a21caf", "#be185d", "#9f1239",
];

function colorDialog(target) {
  const cur = selWallpaper();
  let value = cur && isColor(cur.source) ? cur.source.toLowerCase() : "#1e1e2e";
  dialog((close) => {
    const preview = h("div", { class: "color-preview", style: `background:${value}` });
    const picker = colorPicker(value, SWATCHES, (v) => {
      value = v;
      preview.style.background = v;
    });
    const ok = () => {
      close();
      apply(target, { source: value });
    };
    return h(
      "div",
      {},
      h("div", { class: "dlg-body" }, h("h2", {}, "Solid color"), h("p", {}, "A plain color. Costs nothing to show."), preview, picker),
      h("div", { class: "dlg-foot" }, h("button", { class: "btn", onclick: close }, "Cancel"), h("button", { class: "btn accent", onclick: ok }, "Apply")),
    );
  });
}

// ---- library -------------------------------------------------------------------------

async function openLibrary() {
  if (!S.lib.roots.length) {
    try {
      S.lib.roots = await wp.call("folders");
    } catch (e) {
      fail(e);
    }
  }
  renderFolderBar();
  renderLibTargets();
  const start = S.lib.path || S.lib.roots[0]?.path || S.lib.custom[0];
  if (start && !S.lib.listing) listDir(start);
}

function renderFolderBar() {
  const bar = $("#folder-bar");
  const all = [...S.lib.roots.map((r) => ({ ...r, builtin: true })), ...S.lib.custom.map((p) => ({ name: basename(p), path: p, icon: "folder" }))];
  bar.replaceChildren(
    ...all.map((r) => {
      const active = S.lib.path && (S.lib.path + "\\").toLowerCase().startsWith(r.path.toLowerCase() + "\\");
      return h(
        "button",
        { class: "chip-btn" + (active ? " active" : ""), title: r.path, onclick: () => listDir(r.path) },
        icon(r.icon || "folder"),
        r.name,
        !r.builtin
          ? h("span", {
              class: "x",
              title: "Remove from library",
              onclick: (e) => {
                e.stopPropagation();
                S.lib.custom = S.lib.custom.filter((p) => p !== r.path);
                localStorage.setItem("libFolders", JSON.stringify(S.lib.custom));
                renderFolderBar();
              },
            }, icon("x"))
          : null,
      );
    }),
  );
}

function renderLibTargets() {
  const sel = $("#lib-target");
  const mons = monitors();
  const opts = [["all", "All displays"], ...mons.map((m) => [String(m.index), `Display ${m.index + 1}`])];
  sel.replaceChildren(...opts.map(([v, l]) => h("option", { value: v }, l)));
  if (!opts.some(([v]) => v === S.lib.target)) S.lib.target = "all";
  sel.value = S.lib.target;
}

async function listDir(path) {
  try {
    S.lib.listing = await wp.call("list_dir", { path });
    S.lib.path = S.lib.listing.path;
    localStorage.setItem("libPath", S.lib.path);
  } catch (e) {
    fail(e);
    if (path === S.lib.path) S.lib.path = null;
    return;
  }
  renderFolderBar();
  renderCrumbs();
  renderGallery();
}

function renderCrumbs() {
  const c = $("#crumbs");
  const path = S.lib.path || "";
  const root = [...S.lib.roots, ...S.lib.custom.map((p) => ({ name: basename(p), path: p }))]
    .filter((r) => (path + "\\").toLowerCase().startsWith(r.path.toLowerCase() + "\\"))
    .sort((a, b) => b.path.length - a.path.length)[0];
  const parts = [];
  if (root) {
    parts.push([root.name, root.path]);
    let acc = root.path;
    for (const seg of path.slice(root.path.length).split("\\").filter(Boolean)) parts.push([seg, (acc += "\\" + seg)]);
  } else {
    let acc = "";
    for (const seg of path.split("\\").filter(Boolean)) parts.push([seg, (acc = acc ? acc + "\\" + seg : seg + "\\")]);
  }
  c.replaceChildren(
    h("button", { title: "Up", disabled: !S.lib.listing?.parent, onclick: () => S.lib.listing?.parent && listDir(S.lib.listing.parent) }, icon("up")),
    ...parts.flatMap(([name, p], i) => [i ? icon("chevron") : null, h("button", { onclick: () => listDir(p) }, name)]).filter(Boolean),
  );
}

function libTarget() {
  return S.lib.target;
}

function renderGallery() {
  const g = $("#gallery");
  const l = S.lib.listing;
  if (!l) return g.replaceChildren();
  const f = S.lib.filter;
  const tiles = [];

  const dirTiles = l.dirs.filter((d) => f === "all" || (f === "web" && d.web));
  for (const d of dirTiles) {
    if (d.web) {
      tiles.push(
        h(
          "div",
          { class: "tile", "data-src": d.path, title: d.path, onclick: () => apply(libTarget(), { source: d.path, plugin: "web" }) },
          h("div", { class: "art" }, placeholder("web", "globe")),
          h("div", { class: "badge" }, h("span", { class: "chip" }, "Web")),
          h("div", { class: "cap" }, d.name),
        ),
      );
    } else {
      const artBox = h("div", { class: "art" }, placeholder("folder", "folder"));
      if (tiles.length < 60) {
        firstImage(d.path).then((p) => p && artBox.replaceChildren(img(p, 400, () => placeholder("folder", "folder"))));
      }
      tiles.push(
        h(
          "div",
          { class: "tile dir", "data-src": d.path, title: d.path, onclick: () => listDir(d.path) },
          artBox,
          h("div", { class: "badge" }, h("span", { class: "chip" }, icon("folder"), "Folder")),
          h("div", { class: "hover-act" }, h("button", { class: "btn", onclick: (e) => (e.stopPropagation(), apply(libTarget(), { source: d.path, options: { interval: "600" } })) }, icon("shuffle"), "Slideshow")),
          h("div", { class: "cap" }, d.name),
        ),
      );
    }
  }

  let images = 0;
  for (const file of l.files) {
    const kind = file.ext === "html" || file.ext === "htm" ? "web" : classifyExt(file.ext);
    if (!kind) continue;
    if (kind === "image") images++;
    if (f !== "all" && f !== kind && !(f === "video" && kind === "video")) continue;
    const ph = () => placeholder(kind === "image" ? "plugin" : kind === "web" ? "web" : kind === "video" ? "video" : "plugin", kind === "web" ? "globe" : kind === "video" ? "video" : kind === "image" ? "image" : "blocks");
    tiles.push(
      h(
        "div",
        { class: "tile", "data-src": file.path, title: file.name, onclick: () => apply(libTarget(), { source: file.path }) },
        h("div", { class: "art" }, kind === "web" ? ph() : img(file.path, 400, ph, file.mtime)),
        kind !== "image" ? h("div", { class: "badge" }, h("span", { class: "chip" }, kindLabel("plugin:" + kind))) : null,
        h("div", { class: "cap" }, file.name),
      ),
    );
  }

  if (!tiles.length) {
    tiles.push(h("div", { class: "empty" }, icon("image"), h("div", {}, f === "all" ? "No wallpapers in this folder" : "Nothing of this type here")));
  }
  g.replaceChildren(...tiles);

  // Folder of pictures: offer it as a slideshow.
  const head = $("#page-library .head-actions");
  head.querySelector(".use-slideshow")?.remove();
  if (images > 1) {
    head.prepend(h("button", { class: "btn use-slideshow", onclick: () => apply(libTarget(), { source: l.path, options: { interval: "600" } }) }, icon("shuffle"), "Use folder as slideshow"));
  }
  markCurrentTiles();
}

function markCurrentTiles() {
  const t = S.lib.target;
  const sources = new Set(
    monitors()
      .filter((m) => t === "all" || String(m.index) === t)
      .map((m) => (m.wallpaper?.source || "").toLowerCase()),
  );
  for (const tile of $$("#gallery .tile")) {
    const on = sources.has((tile.dataset.src || "").toLowerCase());
    tile.classList.toggle("current", on);
    tile.querySelector(".tick")?.remove();
    if (on) tile.append(h("div", { class: "tick" }, icon("check")));
  }
}

// ---- behavior ------------------------------------------------------------------------

const PAUSE_OPTS = [
  ["never", "Never", "Live wallpapers always keep playing"],
  ["fullscreen", "When an app is fullscreen", "Games, movies and slideshows get the whole machine"],
  ["maximized", "When a window is maximized", "If you can’t see it, it doesn’t run", true],
  ["focused", "When any app is in focus", "Plays only while you’re on the desktop"],
];

function renderBehavior() {
  const host = $("#behavior");
  const st = S.status;
  if (!st) return host.replaceChildren();
  const s = st.settings || { pause_when: "maximized", pause_on_battery: true, pause_on_lock: true, tray_icon: true };
  const save = async (patch) => {
    try {
      await wp.req({ cmd: "set_settings", settings: { ...s, ...patch } });
      toast("Got it, saved", "ok");
    } catch (e) {
      fail(e);
    }
    refresh();
  };
  const svc = async (fn, msg) => {
    try {
      await fn();
      if (msg) toast(msg, "ok");
    } catch (e) {
      fail(e);
    }
    setTimeout(refresh, 300);
  };

  host.replaceChildren(
    h("div", { class: "section-label" }, "Pause live wallpapers"),
    h(
      "div",
      { class: "radio-list" },
      PAUSE_OPTS.map(([v, title, desc, rec]) =>
        h(
          "label",
          { class: "radio" },
          h("input", { type: "radio", name: "pw", checked: s.pause_when === v, onchange: () => save({ pause_when: v }) }),
          h("div", {}, h("b", {}, title), h("span", {}, desc)),
          rec ? h("span", { class: "chip accent rec" }, "Recommended") : null,
        ),
      ),
    ),
    h("div", { class: "section-label" }, "Also pause"),
    h(
      "div",
      { class: "rows" },
      row("battery", "On battery power", "Saves battery on laptops", toggle(s.pause_on_battery, (v) => save({ pause_on_battery: v }))),
      row("lock", "While the PC is locked", "No one can see it anyway", toggle(s.pause_on_lock, (v) => save({ pause_on_lock: v }))),
    ),
    h("div", { class: "section-label" }, "Startup"),
    h(
      "div",
      { class: "rows" },
      row("rocket", "Start with Windows", "Start wallpaperd when you sign in", toggle(st.autostart, (v) => svc(() => wp.req({ cmd: "autostart", enabled: v }), v ? "Will start with Windows" : "Won't start with Windows"))),
      row("monitor", "Show in the notification area", "An icon by the clock to open settings, pause live wallpapers or quit", toggle(s.tray_icon !== false, (v) => save({ tray_icon: v }))),
    ),
    h("div", { class: "section-label" }, "wallpaperd"),
    h(
      "div",
      { class: "rows" },
      row(
        "power",
        "wallpaperd " + st.version,
        st.paused ? "Running, live wallpapers paused" : "Running",
        h("button", { class: "btn", onclick: () => svc(() => wp.req({ cmd: "reload" }), "Config reloaded") }, icon("refresh"), "Reload config"),
        h("button", { class: "btn", onclick: () => svc(async () => { await wp.req({ cmd: "quit" }); await new Promise((r) => setTimeout(r, 700)); await wp.call("start_daemon"); }, "wallpaperd restarted") }, "Restart"),
        h("button", { class: "btn danger", onclick: () => svc(async () => { await wp.req({ cmd: "quit" }); setTimeout(() => setOnline(false), 200); }) }, icon("stop"), "Stop"),
      ),
      row(
        "file",
        "Configuration file",
        st.config_path,
        h("button", { class: "btn", onclick: () => wp.call("open", { path: st.config_path, edit: true }).catch(fail) }, icon("edit"), "Edit"),
        h("button", { class: "btn icon", title: "Show in folder", onclick: () => wp.call("open", { path: st.config_path }).catch(fail) }, icon("folder")),
      ),
    ),
  );
}

// ---- appearance ----------------------------------------------------------------------

function renderAppearance() {
  const t = S.theme;
  const host = $("#appearance");
  const modeCard = (v, title) =>
    h(
      "button",
      {
        class: "mode" + (t.mode === v ? " active" : ""),
        onclick: () => {
          saveTheme({ mode: v });
          renderAppearance();
        },
      },
      h("div", { class: `mock ${v}` }, h("div", { class: "side" }, h("i"), h("i"), h("i"), h("i")), h("div", { class: "body" }, h("i"), h("i"), h("i"))),
      h("div", { class: "mode-label" }, h("span", { class: "dot" }), h("span", {}, title)),
    );
  const card = h("div", { class: "card accent-card" + (t.accent ? "" : " disabled") });
  const sample = h(
    "div",
    { class: "accent-preview" },
    h("span", { class: "label" }, "Preview"),
    h("button", { class: "btn accent", tabindex: "-1" }, icon("check"), "Primary button"),
    h("span", { class: "chip accent" }, "Accent chip"),
    toggle(true, () => {}),
    h("div", { class: "seg" }, h("button", { class: "active", tabindex: "-1" }, "Selected"), h("button", { tabindex: "-1" }, "Other")),
  );
  card.append(
    h(
      "div",
      { class: "rows", style: "margin-bottom:16px" },
      row(
        "palette",
        "Use my Windows accent color",
        ENV.accent ? `Currently ${ENV.accent.toUpperCase()}` : "Windows blue",
        ENV.accent ? h("span", { style: `width:22px;height:22px;border-radius:50%;background:${ENV.accent};box-shadow:inset 0 0 0 1px rgba(0,0,0,.15)` }) : null,
        toggle(!t.accent, (on) => {
          saveTheme({ accent: on ? null : t.lastAccent || "#0078d4" });
          renderAppearance();
        }),
      ),
    ),
    // Picking re-themes live; no re-render, so typing in the hex box keeps focus.
    colorPicker(t.accent || "", ACCENTS, (v) => {
      saveTheme({ accent: v, lastAccent: v });
      card.classList.remove("disabled");
      const sw = card.querySelector(".rows .switch input");
      if (sw) sw.checked = false;
    }),
    sample,
  );

  host.replaceChildren(
    h("div", { class: "section-label" }, "Mode"),
    h("div", { class: "modes" }, modeCard("system", "Use Windows setting"), modeCard("light", "Light"), modeCard("dark", "Dark")),
    h("div", { class: "section-label" }, "Accent color"),
    card,
    h("div", { class: "section-label" }, "Window"),
    h(
      "div",
      { class: "rows" },
      row(
        "layers",
        "Translucent background",
        ENV.mica ? "Let your desktop tint the window (Mica)" : "Needs Windows 11 22H2 or later",
        toggle(ENV.mica && t.mica, (v) => saveTheme({ mica: v }), !ENV.mica),
      ),
      row(
        "refresh",
        "Reset appearance",
        "Back to the Windows mode and accent color",
        h(
          "button",
          {
            class: "btn",
            onclick: () => {
              saveTheme({ ...THEME_DEFAULT });
              renderAppearance();
            },
          },
          "Reset",
        ),
      ),
    ),
  );
}

// ---- plugins -------------------------------------------------------------------------

const PLUGIN_STYLE = { video: ["video", "linear-gradient(135deg,#f97316,#db2777)"], web: ["globe", "linear-gradient(135deg,#6366f1,#a855f7)"] };

function renderPlugins() {
  const host = $("#plugins");
  const st = S.status;
  const builtin = h(
    "div",
    { class: "card" },
    h("h3", {}, "Built in"),
    h("p", { class: "sub", style: "font-size:13px" }, "Shown by Windows itself, so they cost nothing once set."),
    h(
      "div",
      { class: "builtin" },
      h("div", {}, h("span", { class: "pick-ico c1", style: "width:32px;height:32px;border-radius:9px;display:grid;place-items:center;color:#fff" }, icon("image")), h("div", {}, h("b", {}, "Images"), h("span", {}, IMAGE_EXTS.slice(0, 6).join(", ") + "…"))),
      h("div", {}, h("span", { class: "pick-ico c2", style: "width:32px;height:32px;border-radius:9px;display:grid;place-items:center;color:#fff" }, icon("shuffle")), h("div", {}, h("b", {}, "Slideshows"), h("span", {}, "Any folder of images"))),
      h("div", {}, h("span", { class: "pick-ico c4", style: "width:32px;height:32px;border-radius:9px;display:grid;place-items:center;color:#fff" }, icon("palette")), h("div", {}, h("b", {}, "Solid colors"), h("span", {}, "#rrggbb"))),
    ),
  );
  const cards = S.plugins.map((p) => {
    const m = p.manifest;
    const [ico, bg] = PLUGIN_STYLE[m.name] || ["blocks", "linear-gradient(135deg,#64748b,#334155)"];
    return h(
      "div",
      { class: "card plugin" },
      h("div", { class: "p-ico", style: `background:${bg}` }, icon(ico)),
      h(
        "div",
        { style: "min-width:0" },
        h("h3", {}, m.name, m.version ? h("small", {}, "v" + m.version) : null, m.interactive ? h("span", { class: "chip accent" }, "Interactive") : null),
        h("p", {}, m.description || "No description"),
        h("div", { class: "exts" }, m.extensions.map((e) => h("span", { class: "chip" }, e === "dir" ? "folders" : "." + e)), m.schemes.map((s) => h("span", { class: "chip" }, s + "://"))),
      ),
      h("button", { class: "btn", onclick: () => wp.call("open", { path: p.dir }).catch(fail) }, icon("folder"), "Open"),
    );
  });
  const dirs = st?.plugin_dirs || [];
  const add = h(
    "div",
    { class: "card" },
    h("h3", {}, "Add a plugin"),
    h("p", { class: "sub", style: "font-size:13px;margin-bottom:10px" }, "Copy a plugin's folder (with its plugin.toml) into one of these folders, then click Rescan."),
    dirs.map((d) => h("div", { class: "path-row" }, icon("folder"), h("code", { title: d }, d), h("button", { class: "btn", onclick: () => wp.call("open", { path: d }).catch(fail) }, "Open"))),
  );
  host.replaceChildren(builtin, h("div", { class: "section-label", style: "margin-top:24px" }, `Installed plugins · ${S.plugins.length}`), ...(cards.length ? cards : [h("div", { class: "card" }, "No plugins installed.")]), h("div", { style: "height:12px" }), add);
}

// ---- activity ------------------------------------------------------------------------

let logPath = "";
async function loadLog(scroll) {
  try {
    const r = await wp.call("read_log", { bytes: 96 * 1024 });
    logPath = r.path;
    const pre = $("#log");
    const atBottom = pre.scrollTop + pre.clientHeight >= pre.scrollHeight - 30;
    pre.replaceChildren(
      ...r.text
        .split(/\r?\n/)
        .filter(Boolean)
        .map((line) => {
          const m = /^(\S+ \S+) (.*)$/.exec(line);
          const body = m ? m[2] : line;
          const cls = /error|failed|exited|couldn't/i.test(body) ? "e" : /^\[[^\]]+\]/.test(body) ? "p" : "";
          return h("div", {}, m ? h("span", { class: "t" }, m[1] + "  ") : null, h("span", { class: cls }, body));
        }),
    );
    if (!r.text) pre.textContent = "The log is empty.";
    if (scroll || atBottom) pre.scrollTop = pre.scrollHeight;
  } catch (e) {
    fail(e);
  }
}

// ---- wiring --------------------------------------------------------------------------

function init() {
  S.theme = loadTheme();
  applyTheme();
  $("#brand-sub").textContent = ENV.version ? "version " + ENV.version : "";
  hydrateIcons();

  for (const b of $$(".nav-item")) b.addEventListener("click", () => go(b.dataset.page));
  $("#sel-all").addEventListener("click", () => {
    S.sel = "all";
    renderDisplays();
  });
  for (const b of $$(".pick")) {
    b.addEventListener("click", () => {
      const t = selTarget();
      ({ file: pickFile, folder: pickFolder, web: webDialog, color: colorDialog })[b.dataset.pick](t);
    });
  }
  $("#btn-pause-all").addEventListener("click", async () => {
    try {
      await wp.req({ cmd: S.status?.paused ? "resume" : "pause" });
    } catch (e) {
      fail(e);
    }
    refresh();
  });
  $("#offline-start").addEventListener("click", async (e) => {
    const btn = e.currentTarget;
    btn.disabled = true;
    try {
      await wp.call("start_daemon");
      S.plugins = [];
      await refresh();
      toast("wallpaperd is running", "ok");
    } catch (err) {
      fail(err);
    }
    btn.disabled = false;
  });

  $("#lib-add").addEventListener("click", async () => {
    const p = await wp.call("pick_folder", { title: "Add a folder to your library" }).catch(fail);
    if (!p) return;
    if (!S.lib.custom.includes(p)) S.lib.custom.push(p);
    localStorage.setItem("libFolders", JSON.stringify(S.lib.custom));
    listDir(p);
  });
  $("#lib-target").addEventListener("change", (e) => {
    S.lib.target = e.target.value;
    markCurrentTiles();
  });
  for (const b of $$("#lib-filter button")) {
    b.addEventListener("click", () => {
      S.lib.filter = b.dataset.f;
      $$("#lib-filter button").forEach((x) => x.classList.toggle("active", x === b));
      renderGallery();
    });
  }
  $("#lib-filter button").classList.add("active");

  $("#plugins-reload").addEventListener("click", async () => {
    try {
      await wp.req({ cmd: "reload" });
      S.plugins = await wp.req({ cmd: "plugins" });
      renderPlugins();
      toast(`Found ${S.plugins.length} plugin${S.plugins.length === 1 ? "" : "s"}`, "ok");
    } catch (e) {
      fail(e);
    }
  });
  $("#log-refresh").addEventListener("click", () => loadLog(true));
  $("#log-open").addEventListener("click", () => logPath && wp.call("open", { path: logPath }).catch(fail));

  // Desktop app feel: no browser context menu, reload or zoom shortcuts.
  document.addEventListener("contextmenu", (e) => {
    if (!e.target.closest("input, textarea, pre")) e.preventDefault();
  });
  document.addEventListener("keydown", (e) => {
    if (e.key === "F5" || (e.ctrlKey && ["r", "p", "f", "g", "+", "-", "=", "0"].includes(e.key.toLowerCase()))) e.preventDefault();
    if (e.ctrlKey && /^[1-6]$/.test(e.key)) go(["displays", "library", "behavior", "appearance", "plugins", "activity"][e.key - 1]);
  });
  document.addEventListener("wheel", (e) => e.ctrlKey && e.preventDefault(), { passive: false });

  let resizeTimer;
  window.addEventListener("resize", () => {
    clearTimeout(resizeTimer);
    resizeTimer = setTimeout(() => S.status && renderMap(monitors()), 60);
  });

  go(S.page);
  refresh();
  setInterval(() => {
    if (document.visibilityState !== "visible") return;
    refresh();
    if (S.page === "activity") loadLog(false);
  }, 2000);
}

init();
