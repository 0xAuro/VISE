/**
 * VISE Studio Explorer.
 * Wire contract: AssetEntry in vise-studio-api/src/types.rs (camelCase fields,
 * snake_case AssetKind / SupportBadge / ConflictStatus).
 */

const STYLE_ID = "vs-explorer-style";

const RAGE_CHIP = {
  zdr: { rage: "#DR", loose: ".zdr" },
  zdd: { rage: "#DD", loose: ".zdd" },
  zft: { rage: "#FT", loose: ".zft" },
  ztd: { rage: "#TD", loose: ".ztd" },
  zcd: { rage: "#CD", loose: ".zcd" },
  ztyp: { rage: "#TYP", loose: ".ztyp" },
  zmap: { rage: "#MAP", loose: ".zmap" },
  zbn: { rage: "#BN", loose: ".zbn" },
  psin: { rage: ".psin", loose: null },
  rbf0: { rage: "RBF0", loose: null },
  ttpf: { rage: ".ttpf", loose: null },
  dgtex: { rage: null, loose: ".dgtex" },
  glb: { rage: ".glb", loose: null },
  rpf9: { rage: ".rpf", loose: null },
  mrf: { rage: ".mrf", loose: null },
  json: { rage: ".json", loose: null },
  luau: { rage: ".luau", loose: null },
  other: { rage: null, loose: null },
};

const ROOT_ORDER = ["RPF9", "mods/stream", "mods/textures", "packages/"];

const BADGE_LABEL = {
  view: "View",
  donor: "Donor",
  mount: "Mount",
  live: "Live",
  gap: "Gap",
};

export function rageNames(kind) {
  return RAGE_CHIP[kind] || { rage: null, loose: null };
}

/** Path-derived mount outcome the Explorer shows next to the DTO `conflict` enum. */
export function conflictIndicator(entry) {
  const path = String(entry?.path || "").replace(/\\/g, "/").toLowerCase();
  const loose = !entry?.archive && /(^|\/)mods\//.test(path);
  if (loose && /(^|\/)mods\/(stream|addon)(\/|$)/.test(path)) return "loose addon wins";
  if (loose) return "loose override wins";
  if (entry?.archive || entry?.kind === "rpf9" || /\.rpf(\/|$)/.test(path)) return "stock";
  if (entry?.conflict === "added") return "loose addon wins";
  if (entry?.conflict === "modified" || entry?.conflict === "conflict") return "loose override wins";
  return "stock";
}

export function formatSize(bytes) {
  const n = Number(bytes) || 0;
  if (n < 1024) return `${n} B`;
  const units = ["KB", "MB", "GB"];
  let v = n / 1024;
  let i = 0;
  while (v >= 1024 && i < units.length - 1) {
    v /= 1024;
    i += 1;
  }
  const digits = v >= 100 ? 0 : v >= 10 ? 1 : 2;
  return `${v.toFixed(digits)} ${units[i]}`;
}

function normPath(path) {
  return String(path || "").replace(/\\/g, "/");
}

/** Bucket an AssetEntry into the fixed studio roots. */
export function assetRoot(entry) {
  const path = normPath(entry?.path);
  const lower = path.toLowerCase();
  if (entry?.kind === "rpf9" || /\.rpf$/i.test(path) || (entry?.archive && !/(^|\/)mods\//i.test(lower))) {
    return "RPF9";
  }
  if (/(^|\/)mods\/stream(\/|$)/i.test(lower)) return "mods/stream";
  if (/(^|\/)mods\/textures(\/|$)/i.test(lower)) return "mods/textures";
  if (/(^|\/)packages(\/|$)/i.test(lower)) return "packages/";
  const mount = lower.match(/(?:^|\/)mods\/([^/]+)(?:\/|$)/);
  if (mount && mount[1] !== "stream" && mount[1] !== "textures") {
    const raw = path.match(/(?:^|\/)mods\/([^/]+)(?:\/|$)/);
    return `mods/${raw ? raw[1] : mount[1]}`;
  }
  return "project";
}

function injectStyle() {
  if (document.getElementById(STYLE_ID)) return;
  const style = document.createElement("style");
  style.id = STYLE_ID;
  style.textContent = `
    .vs-explorer {
      --bg: #191826; --panel: #1e1c2e; --fg: #faf8fc; --muted: #9b93ad;
      --line: rgba(255,255,255,.13); --accent: #ff76aa; --ok: #6bc46d; --warn: #e5b548;
      display: flex; flex-direction: column; height: 100%; min-height: 0;
      background: var(--bg); color: var(--fg);
      font: 13px/1.35 "Outfit", "Segoe UI", system-ui, sans-serif;
    }
    .vs-explorer * { box-sizing: border-box; }
    .vs-ex-bar { padding: 8px 10px 4px; display: flex; flex-direction: column; gap: 6px; }
    .vs-ex-filter {
      width: 100%; background: rgba(18,17,29,.85); color: var(--fg);
      border: 1px solid var(--line); border-radius: 6px; padding: 6px 8px; outline: none;
    }
    .vs-ex-filter:focus { border-color: rgba(255,118,170,.55); }
    .vs-ex-pills { display: flex; flex-wrap: wrap; gap: 4px; }
    .vs-pill {
      border: 1px solid var(--line); background: transparent; color: var(--muted);
      border-radius: 999px; padding: 2px 8px; font: inherit; cursor: pointer;
    }
    .vs-pill[aria-pressed="true"] { color: #171524; background: var(--accent); border-color: transparent; }
    .vs-ex-tree { flex: 1; overflow: auto; padding: 4px 0 8px; }
    .vs-ex-empty { color: var(--muted); padding: 28px 16px; text-align: center; }
    .vs-root { margin: 0; }
    .vs-root > summary, .vs-file {
      display: grid; grid-template-columns: minmax(0,1fr) auto; gap: 8px;
      align-items: center; padding: 3px 10px; cursor: pointer; list-style: none;
    }
    .vs-root > summary::-webkit-details-marker { display: none; }
    .vs-file[aria-selected="true"] { background: rgba(255,118,170,.16); }
    .vs-file:hover { background: rgba(255,255,255,.04); }
    .vs-name { display: flex; flex-wrap: wrap; gap: 4px; align-items: center; min-width: 0; }
    .vs-name .stem { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
    .vs-chip {
      font: 10px/1.4 "Cascadia Code", Consolas, monospace;
      border-radius: 4px; padding: 0 4px; border: 1px solid var(--line); color: var(--muted);
    }
    .vs-chip.rage { color: #ffb3cc; border-color: rgba(255,118,170,.4); }
    .vs-chip.loose { color: #c9b6ff; }
    .vs-badge {
      font-size: 10px; letter-spacing: .02em; border-radius: 4px; padding: 0 4px;
      background: rgba(255,255,255,.06); color: var(--muted);
    }
    .vs-badge.view { color: #6cb6ff; }
    .vs-badge.donor { color: #e5b548; }
    .vs-badge.mount { color: #c9b6ff; }
    .vs-badge.live { color: var(--ok); }
    .vs-badge.gap { color: #f47067; }
    .vs-conflict { font-size: 10px; color: var(--warn); }
    .vs-conflict.stock { color: var(--muted); }
    .vs-size {
      font-variant-numeric: tabular-nums;
      font-family: "Cascadia Code", Consolas, monospace;
      color: var(--muted); text-align: right; white-space: nowrap;
    }
    .vs-ex-foot {
      border-top: 1px solid var(--line); padding: 6px 10px; color: var(--muted); font-size: 12px;
    }
  `;
  document.head.appendChild(style);
}

export class ExplorerPanel {
  /**
   * @param {HTMLElement} host
   * @param {{ onSelect?: (entries: object[], primary: object|null) => void }} [opts]
   */
  constructor(host, opts = {}) {
    injectStyle();
    this.host = host;
    this.onSelect = opts.onSelect || (() => {});
    this.onOpenFolder = opts.onOpenFolder || null;
    this.entries = [];
    this.query = "";
    this.kind = "all";
    this.selected = new Set();
    this.root = document.createElement("section");
    this.root.className = "vs-explorer";
    this.root.innerHTML = `
      <div class="vs-ex-bar">
        <input class="vs-ex-filter" type="search" placeholder="Filter name, path, or JOAAT…" aria-label="Filter assets">
        <div class="vs-ex-pills" role="toolbar" aria-label="Type filter"></div>
      </div>
      <div class="vs-ex-tree" role="tree"></div>
      <footer class="vs-ex-foot"><span class="vs-ex-count">0 selected</span></footer>
    `;
    host.replaceChildren(this.root);
    this.filterEl = this.root.querySelector(".vs-ex-filter");
    this.pillsEl = this.root.querySelector(".vs-ex-pills");
    this.treeEl = this.root.querySelector(".vs-ex-tree");
    this.countEl = this.root.querySelector(".vs-ex-count");
    this.filterEl.addEventListener("input", () => {
      this.query = this.filterEl.value.trim().toLowerCase();
      this.render();
    });
    this.render();
  }

  /** Replace the loaded index. `entries` are AssetEntry DTOs. */
  setEntries(entries) {
    this.entries = Array.isArray(entries) ? entries.slice() : [];
    const live = new Set(this.entries.map((e) => e.path));
    for (const path of [...this.selected]) {
      if (!live.has(path)) this.selected.delete(path);
    }
    this.render();
  }

  getIndex() {
    return this.entries.slice();
  }

  getSelection() {
    return this.entries.filter((e) => this.selected.has(e.path));
  }

  render() {
    this.renderPills();
    const shown = this.filtered();
    this.treeEl.replaceChildren();
    if (!this.entries.length) {
      const empty = document.createElement("p");
      empty.className = "vs-ex-empty";
      empty.textContent = "Point Studio at a runner or open a folder...";
      this.treeEl.appendChild(empty);
      if (this.onOpenFolder) {
        const open = document.createElement("button");
        open.type = "button";
        open.className = "vs-pill";
        open.textContent = "Open Folder";
        open.addEventListener("click", () => this.onOpenFolder());
        this.treeEl.appendChild(open);
      }
    } else if (!shown.length) {
      const empty = document.createElement("p");
      empty.className = "vs-ex-empty";
      empty.textContent = "No assets match this filter.";
      this.treeEl.appendChild(empty);
    } else {
      const groups = new Map();
      for (const entry of shown) {
        const key = assetRoot(entry);
        if (!groups.has(key)) groups.set(key, []);
        groups.get(key).push(entry);
      }
      const keys = [...groups.keys()].sort((a, b) => {
        const ia = ROOT_ORDER.indexOf(a);
        const ib = ROOT_ORDER.indexOf(b);
        if (ia !== -1 || ib !== -1) return (ia === -1 ? 99 : ia) - (ib === -1 ? 99 : ib);
        if (a === "project") return 1;
        if (b === "project") return -1;
        return a.localeCompare(b);
      });
      for (const key of keys) this.treeEl.appendChild(this.renderGroup(key, groups.get(key)));
    }
    const n = this.selected.size;
    this.countEl.textContent = `${n} selected`;
  }

  renderPills() {
    const kinds = [...new Set(this.entries.map((e) => e.kind).filter(Boolean))].sort();
    const items = ["all", ...kinds];
    if (this.kind !== "all" && !kinds.includes(this.kind)) this.kind = "all";
    this.pillsEl.replaceChildren();
    for (const kind of items) {
      const btn = document.createElement("button");
      btn.type = "button";
      btn.className = "vs-pill";
      btn.textContent = kind === "all" ? "All" : kind;
      btn.setAttribute("aria-pressed", String(this.kind === kind));
      btn.addEventListener("click", () => {
        this.kind = kind;
        this.render();
      });
      this.pillsEl.appendChild(btn);
    }
  }

  filtered() {
    const q = this.query;
    return this.entries.filter((entry) => {
      if (this.kind !== "all" && entry.kind !== this.kind) return false;
      if (!q) return true;
      const names = rageNames(entry.kind);
      const joaat = entry.joaat != null ? entry.joaat.toString(16) : "";
      const hay = [entry.name, entry.path, entry.kind, entry.archive, names.rage, names.loose, joaat, entry.conflict]
        .filter(Boolean)
        .join(" ")
        .toLowerCase();
      return hay.includes(q) || (q.startsWith("0x") && joaat && joaat.startsWith(q.slice(2)));
    });
  }

  renderGroup(label, entries) {
    const details = document.createElement("details");
    details.className = "vs-root";
    details.open = true;
    const summary = document.createElement("summary");
    summary.textContent = `${label}  (${entries.length})`;
    details.appendChild(summary);
    const sorted = entries.slice().sort((a, b) => String(a.name).localeCompare(String(b.name)));
    for (const entry of sorted) details.appendChild(this.renderFile(entry));
    return details;
  }

  renderFile(entry) {
    const row = document.createElement("div");
    row.className = "vs-file";
    row.setAttribute("role", "treeitem");
    row.tabIndex = 0;
    row.setAttribute("aria-selected", String(this.selected.has(entry.path)));
    const main = document.createElement("div");
    main.className = "vs-name";
    const stem = document.createElement("span");
    stem.className = "stem";
    stem.textContent = entry.name || entry.path;
    stem.title = entry.path || "";
    main.appendChild(stem);
    const names = rageNames(entry.kind);
    if (names.rage) main.appendChild(chip(names.rage, "rage"));
    if (names.loose) main.appendChild(chip(names.loose, "loose"));
    const badges = Array.isArray(entry.support) ? entry.support : [];
    for (const badge of badges) {
      const el = document.createElement("span");
      el.className = `vs-badge ${badge}`;
      el.textContent = BADGE_LABEL[badge] || badge;
      main.appendChild(el);
    }
    const outcome = conflictIndicator(entry);
    const conflict = document.createElement("span");
    conflict.className = `vs-conflict${outcome === "stock" ? " stock" : ""}`;
    conflict.textContent = outcome;
    conflict.title = `conflict: ${entry.conflict || "clean"}`;
    main.appendChild(conflict);
    const size = document.createElement("span");
    size.className = "vs-size";
    size.textContent = formatSize(entry.size);
    row.append(main, size);
    const select = (ev) => {
      if (ev.ctrlKey || ev.metaKey) {
        if (this.selected.has(entry.path)) this.selected.delete(entry.path);
        else this.selected.add(entry.path);
      } else if (ev.shiftKey) {
        this.selected.add(entry.path);
      } else {
        this.selected.clear();
        this.selected.add(entry.path);
      }
      this.render();
      const selection = this.getSelection();
      this.onSelect(selection, entry);
    };
    row.addEventListener("click", select);
    row.addEventListener("keydown", (ev) => {
      if (ev.key === "Enter" || ev.key === " ") {
        ev.preventDefault();
        select(ev);
      }
    });
    return row;
  }
}

function chip(text, kind) {
  const el = document.createElement("span");
  el.className = `vs-chip ${kind}`;
  el.textContent = text;
  return el;
}
