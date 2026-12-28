// SPDX-License-Identifier: MIT
import {
  invoke,
  normalizeInspection,
  preview,
  listenForModelDrop,
} from "./ipc.js";
import { el, button, basename, parentPath, bytes, category } from "./ui.js";
import { createConsole } from "./console.js";
import { createExplorer } from "./explorer.js";
import { renderInspector } from "./inspector.js";
import { createPalette } from "./command_palette.js";
import * as explorerList from "./explorer_list.js";
import * as emptyView from "./empty_view.js";
import * as archiveView from "./archive_view.js";
import * as textureView from "./texture_view.js";
import * as modelView from "./model_view.js";
import * as documentView from "./document_view.js";
const modules = {
  explorer_list: explorerList,
  empty_view: emptyView,
  archive_view: archiveView,
  texture_view: textureView,
  model_view: modelView,
  document_view: documentView,
};
export const state = {
  runner: null,
  cwd: "",
  entries: [],
  selected: null,
  open: null,
  viewer: "empty_view",
  quickPlaces: [],
  gameDir: null,
  log: [],
  demo: false,
};
const stage = document.getElementById("stage"),
  consoleUI = createConsole();
let current = null,
  selectionSeq = 0,
  navigationSeq = 0,
  openSeq = 0,
  texture = null,
  history = [],
  connected = false,
  inspection = null;
function log(message) {
  consoleUI.log(message);
  state.log.push(String(message));
}
async function run(fn) {
  try {
    return await fn();
  } catch (e) {
    log(e.message || e);
  }
}
const ctx = {
  state,
  stage,
  invoke,
  log,
  run,
  refreshChrome: () => renderChrome(),
  navigate: (path) => run(() => navigate(path)),
  select: (entry) => run(() => select(entry)),
  open: (entry) => run(() => open(entry)),
  pickFolder: () => run(pickFolder),
  pickModel: () => run(pickModel),
  switchView: (name, mode) => show(name, mode),
  onFilter: () => {
    if (state.viewer === "explorer_list") show("explorer_list");
  },
  texture(entry) {
    texture = entry;
    renderInspector(
      document.getElementById("inspector"),
      inspection,
      texture,
      ctx,
    );
  },
};
const explorer = createExplorer(document.getElementById("explorer"), ctx);
function inspector() {
  renderInspector(
    document.getElementById("inspector"),
    inspection,
    texture,
    ctx,
  );
}
function show(name, mode) {
  current?.dispose();
  stage.replaceChildren();
  state.viewer = name;
  current = modules[name].mount({
    ...ctx,
    asset: state.open,
    entries: explorer.filtered(),
    mode,
  });
  renderChrome();
  return current;
}
function remember() {
  if (state.cwd || state.open)
    history.push({
      cwd: state.cwd,
      path: state.open?.path,
      mode: state.viewer,
    });
  if (history.length > 60) history.shift();
}
async function select(entry) {
  const id = ++selectionSeq;
  state.selected = entry;
  texture = null;
  inspection = { ...entry };
  inspector();
  explorer.select(entry.path);
  current?.select?.(entry.path);
  document.getElementById("status-text").textContent =
    `${entry.name}${entry.isDir || entry.size === undefined ? "" : ` · ${bytes(entry.size)}`}`;
  if (entry.isDir) return;
  try {
    const a = normalizeInspection(
      await invoke("inspect_asset", { path: entry.path }),
    );
    if (id !== selectionSeq) return;
    inspection = a;
    inspector();
    document.getElementById("status-text").textContent = [a.name, bytes(a.size), a.magic].filter(Boolean).join(" · ");
    return a;
  } catch (e) {
    if (id !== selectionSeq) return;
    inspection = { ...entry, detailError: String(e.message || e) };
    inspector();
    return inspection;
  }
}
async function navigate(path, record = true) {
  const id = ++navigationSeq;
  ++openSeq;
  ++selectionSeq;
  if (record) remember();
  log(`Opening ${path}`);
  const listing = await invoke("browse_directory", { path });
  if (id !== navigationSeq) return;
  current?.dispose();
  state.cwd = listing.cwd;
  state.parent = listing.parent;
  state.breadcrumbs = listing.breadcrumbs;
  state.entries = listing.entries || [];
  state.selected = null;
  state.open = null;
  inspection = null;
  texture = null;
  explorer.clearFilter();
  explorer.update(state);
  inspector();
  show("explorer_list");
  log(`${state.entries.length.toLocaleString()} entries · ${state.cwd}`);
}
async function open(entry, record = true) {
  if (entry.isDir) return navigate(entry.path, record);
  const id = ++openSeq;
  if (record) remember();
  const a = await select(entry);
  if (id !== openSeq || !a) return;
  state.open = a;
  const type = category(entry);
  show(
    type === "archive"
      ? "archive_view"
      : type === "texture"
        ? "texture_view"
        : type === "model"
          ? "model_view"
          : "document_view",
  );
}
async function pickFolder() {
  const path = await invoke("pick_folder");
  if (path) {
    if (preview) {
      const b = await invoke("studio_bootstrap");
      state.quickPlaces = b.quickPlaces || [];
      state.gameDir = b.gameDir;
      state.demo = !!b.demo;
    }
    await navigate(path);
  }
}
async function pickModel() {
  const path = await invoke("pick_file", {
    title: "Open 3D Model",
    extensions: ["glb", "obj", "zdr", "zdd", "zft"],
  });
  if (path) await open({ path, name: basename(path), kind: "model" });
}
function theme() {
  const html = document.documentElement;
  const value = html.dataset.theme === "midnight" ? "vice-dusk" : "midnight";
  html.dataset.theme = value;
  document.getElementById("theme").textContent =
    value === "midnight" ? "Vice Dusk" : "Midnight";
  try {
    window.localStorage?.setItem("vise-studio-theme", value);
  } catch {}
}
async function ping(reload = false, quiet = false) {
  if (reload && connected) {
    const result = await invoke("devbridge_reload");
    log(result);
    return;
  }
  let status;
  try {
    status = await invoke("devbridge_ping");
  } catch (error) {
    connected = false;
    const bridge = document.getElementById("bridge");
    bridge.replaceChildren(
      el("i"),
      document.createTextNode(" DevBridge · Offline"),
    );
    bridge.classList.remove("live");
    throw error;
  }
  connected = !!status.connected;
  const b = document.getElementById("bridge");
  b.replaceChildren(
    el("i"),
    document.createTextNode(` DevBridge · ${connected ? "Live" : "Offline"}`),
  );
  b.classList.toggle("live", connected);
  b.title = status.detail || status.endpoint || "";
  if (!quiet)
    log(status.detail || `DevBridge ${connected ? "Live" : "Offline"}`);
}
async function back() {
  const prior = history.pop();
  if (!prior) return;
  if (prior.cwd) await navigate(prior.cwd, false);
  if (prior.path)
    await open({ path: prior.path, name: basename(prior.path) }, false);
  renderChrome();
}
async function up() {
  if (state.open) {
    ++openSeq;
    state.open = null;
    show(state.cwd ? "explorer_list" : "empty_view");
    return;
  }
  const parent = state.parent || parentPath(state.cwd);
  if (parent) await navigate(parent);
}
function crumbsFor(path) {
  const parts = path.replace(/\\/g, "/").split("/").filter(Boolean);
  return parts.map((label, i) => ({
    label: i === 0 && label.endsWith(":") ? label + "\\" : label,
    path: parts.slice(0, i + 1).join("\\") + (i === 0 ? "\\" : ""),
  }));
}
function renderChrome() {
  const crumbs = document.getElementById("breadcrumbs");
  crumbs.replaceChildren();
  const segments = state.breadcrumbs || crumbsFor(state.cwd);
  segments.forEach((s, i) => {
    if (i) crumbs.append(el("span", "crumb-sep", "›"));
    const b = button(s.label, () => run(() => navigate(s.path)));
    b.title = s.path;
    crumbs.append(b);
  });
  if (state.open) {
    crumbs.append(
      el("span", "crumb-sep", "›"),
      el("span", "mono", state.open.name),
    );
  }
  const switches = document.getElementById("view-switch");
  switches.replaceChildren();
  if (state.open) {
    const kind = category(state.open);
    const main =
      kind === "archive"
        ? ["Archive", "archive_view"]
        : kind === "texture"
          ? ["Textures", "texture_view"]
          : kind === "model"
            ? ["3D Model", "model_view"]
            : state.open.textPreview !== null &&
                state.open.textPreview !== undefined
              ? ["Text", "document_view"]
              : null;
    if (main) {
      const b = button(main[0], () =>
        show(main[1], main[0] === "Text" ? "text" : undefined),
      );
      b.classList.toggle(
        "active",
        state.viewer === main[1] &&
          !(main[0] === "Text" && current?.mode === "hex"),
      );
      switches.append(b);
    }
    const hex = button("Hex", () => show("document_view", "hex"));
    hex.classList.toggle(
      "active",
      state.viewer === "document_view" &&
        !(main?.[0] === "Text" && current?.mode === "text"),
    );
    switches.append(hex);
  }
  document.getElementById("back").disabled = !history.length;
  document.getElementById("up").disabled = !state.open && !state.cwd;
}
const palette = createPalette([
  { label: "Open Folder", run: ctx.pickFolder },
  { label: "Open 3D Model", run: ctx.pickModel },
  { label: "Go Up", hint: "Backspace", run: () => run(up) },
  { label: "Toggle Console", run: consoleUI.toggle },
  { label: "Toggle Theme", run: theme },
  { label: "Ping DevBridge", run: () => run(() => ping()) },
  { label: "Focus Search", hint: "Ctrl+F", run: explorer.focus },
]);
document.getElementById("open-folder").onclick = ctx.pickFolder;
document.getElementById("open-model").onclick = ctx.pickModel;
document.getElementById("back").onclick = () => run(back);
document.getElementById("up").onclick = () => run(up);
document.getElementById("theme").onclick = theme;
document.getElementById("bridge").onclick = () => run(() => ping(true));
document.addEventListener("keydown", (e) => {
  if (e.ctrlKey && e.key.toLowerCase() === "k") {
    e.preventDefault();
    palette.open();
    return;
  }
  if (!document.getElementById("palette").hidden) return;
  if (e.ctrlKey && e.key.toLowerCase() === "f") {
    e.preventDefault();
    explorer.focus();
    return;
  }
  if (["INPUT", "SELECT", "TEXTAREA"].includes(e.target.tagName)) return;
  if (state.viewer === "model_view" && e.target.id === "gl") return;
  if (e.key === "Backspace") {
    e.preventDefault();
    run(up);
  }
  if (state.viewer === "explorer_list" && !e.target.closest?.("button,tr")) {
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      explorer.move(e.key === "ArrowDown" ? 1 : -1);
    }
    if (e.key === "Enter" && state.selected) {
      e.preventDefault();
      ctx.open(state.selected);
    }
  }
});
stage.addEventListener("dragover", (e) => e.preventDefault());
stage.addEventListener("drop", (e) => {
  e.preventDefault();
  const file = e.dataTransfer?.files?.[0];
  if (file?.path && /\.(glb|obj|zdr|zdd|zft)$/i.test(file.path))
    ctx.open({ path: file.path, name: file.name, kind: "model" });
  else if (file && preview)
    log(
      "Browser preview cannot resolve a native filesystem path. Use Open Model in the desktop app.",
    );
});
listenForModelDrop((path) =>
  ctx.open({ path, name: basename(path), kind: "model" }),
)
  .then((dispose) =>
    window.addEventListener("pagehide", dispose, { once: true }),
  )
  .catch((e) => log(`File drop: ${e.message || e}`));
export const studio = {
  state,
  open: (entry) =>
    open(
      typeof entry === "string"
        ? { path: entry, name: basename(entry) }
        : entry,
    ),
  navigate,
  switchView: show,
  back,
  up,
  palette,
  console: consoleUI,
  get current() {
    return current;
  },
};
window.__VISE_STUDIO__ = studio;
export const ready = (async () => {
  inspector();
  explorer.update(state);
  show("empty_view");
  document.getElementById("preview-label").hidden = !preview;
  try {
    const saved = window.localStorage?.getItem("vise-studio-theme");
    if (saved === "midnight") {
      document.documentElement.dataset.theme = saved;
      document.getElementById("theme").textContent = "Vice Dusk";
    }
  } catch {}
  try {
    const b = await invoke("studio_bootstrap");
    state.quickPlaces = b.quickPlaces || [];
    state.gameDir =
      b.gameDir || b.runners?.find((r) => r.gameDir)?.gameDir || null;
    state.demo = !!b.demo;
    document.getElementById("build").textContent = b.build || "1.0.2.1";
    const runners = b.runners || [],
      select = document.getElementById("runner");
    select.replaceChildren();
    select.hidden = !runners.length;
    document.querySelector(".runner-label").hidden = !runners.length;
    runners.forEach((r, i) => {
      const label = r.label || r.runnerId || "Runner";
      const version =
        r.version && !label.includes(r.version) ? ` ${r.version}` : "";
      const o = el("option", "", `${label}${version} · …${r.path.slice(-28)}`);
      o.value = String(i);
      o.title = r.path;
      select.append(o);
    });
    state.runner = runners[0] || null;
    select.onchange = () => {
      state.runner = runners[Number(select.value)];
      run(() => navigate(state.runner.gameDir || state.runner.path));
    };
    const path = b.defaultRoot || state.gameDir || state.runner?.path;
    if (path) await navigate(path, false);
    else
      log(
        preview
          ? "Ready · Browser preview · Open Folder loads synthetic sample data"
          : "Ready · Open a GTA VI folder to begin",
      );
    explorer.update(state);
    run(() => ping(false, true));
  } catch (e) {
    state.error = String(e.message || e);
    show("empty_view");
    log(state.error);
  }
})();
