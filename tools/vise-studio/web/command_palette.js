/**
 * VISE Studio command palette. Ctrl+K.
 * Asset hits read AssetEntry (path, name, kind, joaat) from the Explorer index.
 */

const STYLE_ID = "vs-palette-style";

/** Jenkins one-at-a-time, ASCII lowercased. Matches vise::game::joaat32. */
export function joaat32(text) {
  let hash = 0;
  const s = String(text);
  for (let i = 0; i < s.length; i += 1) {
    let c = s.charCodeAt(i);
    if (c >= 65 && c <= 90) c += 32;
    hash = (hash + c) >>> 0;
    hash = (hash + ((hash << 10) >>> 0)) >>> 0;
    hash ^= hash >>> 6;
  }
  hash = (hash + ((hash << 3) >>> 0)) >>> 0;
  hash ^= hash >>> 11;
  hash = (hash + ((hash << 15) >>> 0)) >>> 0;
  return hash >>> 0;
}

export const STUDIO_COMMANDS = [
  { id: "mode-1", label: "Switch Mode 1", group: "Mode", keys: "1" },
  { id: "mode-2", label: "Switch Mode 2", group: "Mode", keys: "2" },
  { id: "mode-3", label: "Switch Mode 3", group: "Mode", keys: "3" },
  { id: "mode-4", label: "Switch Mode 4", group: "Mode", keys: "4" },
  { id: "mode-5", label: "Switch Mode 5", group: "Mode", keys: "5" },
  { id: "push-live", label: "Push Live", group: "Ship" },
  { id: "package-mod", label: "Package Mod", group: "Ship" },
  { id: "export-glb", label: "Export GLB", group: "Bridge" },
  { id: "open-blender", label: "Open in Blender", group: "Bridge" },
  { id: "toggle-wireframe", label: "Toggle Wireframe", group: "View" },
  { id: "toggle-grid", label: "Toggle Grid", group: "View" },
  { id: "reload-devbridge", label: "Reload DevBridge", group: "Bridge" },
];

/** Higher is better. Subsequence match, favouring a prefix and a tight span. */
export function fuzzyScore(query, text) {
  const q = String(query || "").toLowerCase();
  const t = String(text || "").toLowerCase();
  if (!q) return 1;
  if (t === q) return 1000;
  if (t.startsWith(q)) return 800 - Math.min(t.length, 200);
  let qi = 0;
  let first = -1;
  let last = -1;
  let streak = 0;
  let bonus = 0;
  for (let i = 0; i < t.length && qi < q.length; i += 1) {
    if (t[i] !== q[qi]) {
      streak = 0;
      continue;
    }
    if (first < 0) first = i;
    last = i;
    qi += 1;
    streak += 1;
    bonus += streak * 3;
    if (i === 0 || /[^a-z0-9]/.test(t[i - 1])) bonus += 6;
  }
  if (qi < q.length) return 0;
  const span = last - first + 1;
  return 200 + bonus - span;
}

function injectStyle() {
  if (document.getElementById(STYLE_ID)) return;
  const style = document.createElement("style");
  style.id = STYLE_ID;
  style.textContent = `
    .vs-pal-back {
      position: fixed; inset: 0; z-index: 80;
      background: rgba(12, 10, 20, .55);
      display: flex; justify-content: center; padding-top: 12vh;
    }
    .vs-pal-back[hidden] { display: none !important; }
    .vs-pal {
      width: min(640px, calc(100vw - 32px)); max-height: min(480px, 70vh);
      background: #1e1c2e; color: #faf8fc; border: 1px solid rgba(255,255,255,.16);
      border-radius: 12px; box-shadow: 0 24px 80px rgba(0,0,0,.45);
      display: flex; flex-direction: column; overflow: hidden;
      font: 13px/1.35 "Outfit", "Segoe UI", system-ui, sans-serif;
    }
    .vs-pal input {
      border: 0; border-bottom: 1px solid rgba(255,255,255,.12);
      background: transparent; color: inherit; padding: 12px 14px; outline: none;
      font: inherit;
    }
    .vs-pal-list { overflow: auto; padding: 6px; }
    .vs-pal-item {
      display: grid; grid-template-columns: minmax(0,1fr) auto; gap: 8px;
      padding: 7px 8px; border-radius: 8px; cursor: pointer;
    }
    .vs-pal-item[aria-selected="true"] { background: #ff76aa; color: #171524; }
    .vs-pal-item small { opacity: .7; }
    .vs-pal-empty { color: #9b93ad; padding: 16px; text-align: center; }
  `;
  document.head.appendChild(style);
}

function parseJoaatQuery(query) {
  const raw = String(query || "").trim().toLowerCase();
  const hex = raw.startsWith("0x") ? raw.slice(2) : raw;
  if (!/^[0-9a-f]{1,8}$/.test(hex)) return null;
  if (raw.startsWith("0x") || hex.length >= 6) return Number.parseInt(hex, 16) >>> 0;
  return null;
}

export class CommandPalette {
  /**
   * @param {{
   *   getAssets?: () => object[],
   *   commands?: { id: string, label: string, group?: string }[],
   *   onCommand?: (cmd: { id: string, label: string }, asset: object|null) => void,
   *   onAsset?: (asset: object) => void,
   * }} [opts]
   */
  constructor(opts = {}) {
    injectStyle();
    this.getAssets = opts.getAssets || (() => []);
    this.commands = opts.commands || STUDIO_COMMANDS;
    this.onCommand = opts.onCommand || (() => {});
    this.onAsset = opts.onAsset || (() => {});
    this.open = false;
    this.active = 0;
    this.rows = [];
    this.back = document.createElement("div");
    this.back.className = "vs-pal-back";
    this.back.hidden = true;
    this.back.innerHTML = `
      <div class="vs-pal" role="dialog" aria-modal="true" aria-label="Command palette">
        <input type="text" aria-label="Command" placeholder="Mode, Push Live, asset, or JOAAT hex…" autocomplete="off" spellcheck="false">
        <div class="vs-pal-list" role="listbox"></div>
      </div>
    `;
    this.input = this.back.querySelector("input");
    this.list = this.back.querySelector(".vs-pal-list");
    document.body.appendChild(this.back);
    this.onKey = (ev) => this.handleKey(ev);
    document.addEventListener("keydown", this.onKey, true);
    this.input.addEventListener("input", () => {
      this.active = 0;
      this.refresh();
    });
    this.card = this.back.querySelector(".vs-pal");
    this.back.addEventListener("mousedown", (ev) => {
      if (ev.target === this.back) this.closePalette();
    });
    this.back.addEventListener("click", (ev) => {
      if (ev.target === this.back) this.closePalette();
    });
    this.card.addEventListener("mousedown", (ev) => ev.stopPropagation());
    this.closePalette();
  }

  destroy() {
    document.removeEventListener("keydown", this.onKey, true);
    this.back.remove();
  }

  handleKey(ev) {
    const meta = ev.ctrlKey || ev.metaKey;
    if (meta && (ev.key === "k" || ev.key === "K")) {
      ev.preventDefault();
      if (this.open) this.closePalette();
      else this.openPalette();
      return;
    }
    if (!this.open) return;
    if (ev.key === "Escape") {
      ev.preventDefault();
      this.closePalette();
      return;
    }
    if (ev.key === "ArrowDown") {
      ev.preventDefault();
      this.move(1);
      return;
    }
    if (ev.key === "ArrowUp") {
      ev.preventDefault();
      this.move(-1);
      return;
    }
    if (ev.key === "Enter") {
      ev.preventDefault();
      this.commit(this.rows[this.active]);
    }
  }

  openPalette() {
    this.open = true;
    this.back.hidden = false;
    this.input.value = "";
    this.active = 0;
    this.refresh();
    this.input.focus();
  }

  closePalette() {
    this.open = false;
    this.back.hidden = true;
  }

  move(delta) {
    if (!this.rows.length) return;
    this.active = (this.active + delta + this.rows.length) % this.rows.length;
    this.paint();
    const el = this.list.querySelector('[aria-selected="true"]');
    if (el) el.scrollIntoView({ block: "nearest" });
  }

  refresh() {
    const q = this.input.value.trim();
    const rows = [];
    for (const cmd of this.commands) {
      const score = fuzzyScore(q, `${cmd.label} ${cmd.group || ""} ${cmd.id}`);
      if (score > 0) rows.push({ kind: "command", score, cmd });
    }
    const joaat = parseJoaatQuery(q);
    const named = q && joaat == null ? joaat32(q) : null;
    const assets = this.getAssets() || [];
    if (q) {
      for (const asset of assets) {
        const nameScore = Math.max(
          fuzzyScore(q, asset.name || ""),
          fuzzyScore(q, asset.path || ""),
        );
        let score = nameScore;
        if (asset.joaat != null) {
          const value = Number(asset.joaat) >>> 0;
          if (joaat != null && value === joaat) score = Math.max(score, 900);
          if (named != null && value === named) score = Math.max(score, 700);
          const hex = value.toString(16);
          if (q.toLowerCase().replace(/^0x/, "") === hex) score = Math.max(score, 900);
        }
        if (score > 0) rows.push({ kind: "asset", score: score - 1, asset });
      }
    }
    rows.sort((a, b) => b.score - a.score || String(a.cmd?.label || a.asset?.name).localeCompare(String(b.cmd?.label || b.asset?.name)));
    this.rows = rows.slice(0, 40);
    if (this.active >= this.rows.length) this.active = 0;
    this.paint();
  }

  paint() {
    this.list.replaceChildren();
    if (!this.rows.length) {
      const empty = document.createElement("div");
      empty.className = "vs-pal-empty";
      empty.textContent = "No matches.";
      this.list.appendChild(empty);
      return;
    }
    this.rows.forEach((row, index) => {
      const el = document.createElement("div");
      el.className = "vs-pal-item";
      el.setAttribute("role", "option");
      el.setAttribute("aria-selected", String(index === this.active));
      const title = document.createElement("span");
      const hint = document.createElement("small");
      if (row.kind === "command") {
        title.textContent = row.cmd.label;
        hint.textContent = row.cmd.group || "Command";
      } else {
        const hex = row.asset.joaat != null ? `0x${(Number(row.asset.joaat) >>> 0).toString(16).padStart(8, "0")}` : "";
        title.textContent = row.asset.name || row.asset.path;
        hint.textContent = [row.asset.kind, hex].filter(Boolean).join(" ");
      }
      el.append(title, hint);
      el.addEventListener("mousemove", () => {
        if (this.active !== index) {
          this.active = index;
          this.paint();
        }
      });
      el.addEventListener("click", () => this.commit(row));
      this.list.appendChild(el);
    });
  }

  commit(row) {
    if (!row) return;
    this.closePalette();
    if (row.kind === "asset") {
      this.onAsset(row.asset);
      this.onCommand({ id: "open-asset", label: "Open asset" }, row.asset);
      return;
    }
    this.onCommand(row.cmd, null);
  }
}
