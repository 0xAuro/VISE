/**
 * VISE Studio — World / Map & Tuning Studio.
 * Place · Tune · Patch, plus Package as VISE Mod.
 * Wire contract: camelCase DTOs from vise-studio-api types.rs.
 */
const SUBTABS = ["place", "tune", "patch"];

const TC_CATEGORIES = [
  { id: "light", label: "Light", vars: ["light_dir_col_r", "light_dir_col_g", "light_dir_col_b", "light_dir_mult", "light_natural_amb_down_intensity"] },
  { id: "fog", label: "Fog", vars: ["fog_start", "fog_near_col_r", "fog_near_col_g", "fog_near_col_b", "fog_density"] },
  { id: "postfx", label: "PostFX", vars: ["postfx_vignette_intensity", "postfx_exposure", "postfx_bloom_intensity", "postfx_grad_top_col_mult", "color_temperature_target"] },
  { id: "sky", label: "Sky", vars: ["sky_zenith_transition", "sky_plane_r", "sky_plane_g", "sky_plane_b", "sun_disc_size"] },
];

const WEAPON_FIELDS = [
  { field: "recoil", label: "Recoil", min: 0, max: 4, step: 0.01 },
  { field: "damage", label: "Damage", min: 0, max: 500, step: 1 },
  { field: "range", label: "Range", min: 0, max: 400, step: 0.5 },
  { field: "spread", label: "Spread", min: 0, max: 12, step: 0.01 },
  { field: "fireRate", label: "Fire rate", min: 0, max: 1200, step: 1 },
];

const KIT_CATALOG = [
  { id: "full_street", name: "Street Full Kit", slots: ["spoiler", "skirt", "hood", "bumper_f", "bumper_r"], donor: "vigero" },
  { id: "track", name: "Track Kit", slots: ["splitter", "wing", "skirts", "rollcage"], donor: "dominator" },
  { id: "utility", name: "Utility Kit", slots: ["bullbar", "lights", "snorkel"], donor: "granger" },
];

function esc(s) {
  return String(s ?? "").replace(/[&<>"']/g, (c) => ({
    "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;",
  }[c]));
}

function uid(prefix) {
  return prefix + "-" + Math.random().toString(36).slice(2, 8);
}

function hash64(name) {
  let h = 0xcbf29ce484222325n;
  const s = String(name || "");
  for (let i = 0; i < s.length; i++) {
    h ^= BigInt(s.charCodeAt(i));
    h = (h * 0x100000001b3n) & 0xffffffffffffffffn;
  }
  return "0x" + h.toString(16).padStart(16, "0");
}

function blankEntity(partial) {
  const name = partial?.name || "prop_new";
  return {
    id: partial?.id || uid("ent"),
    name,
    archetype: partial?.archetype || name,
    modelHash64: partial?.modelHash64 || hash64(partial?.archetype || name),
    position: partial?.position || { x: 0, y: 0, z: 0 },
    rotation: partial?.rotation || { x: 0, y: 0, z: 0, w: 1 },
    scale: partial?.scale || { x: 1, y: 1, z: 1 },
    lodDist: partial?.lodDist ?? 120,
    project: !!partial?.project,
  };
}

function fromEntityDef(dto) {
  const t = dto.transform || {};
  const tr = t.translation || [0, 0, 0];
  const rot = t.rotation || [0, 0, 0, 1];
  const sc = t.scale || [1, 1, 1];
  return blankEntity({
    name: dto.name,
    archetype: dto.archetype,
    position: { x: tr[0], y: tr[1], z: tr[2] },
    rotation: { x: rot[0], y: rot[1], z: rot[2], w: rot[3] },
    scale: { x: sc[0], y: sc[1], z: sc[2] },
    lodDist: dto.lod ? Number(dto.lod) || 120 : 120,
    project: false,
  });
}

function toEntityDef(ent) {
  return {
    name: ent.name,
    archetype: ent.archetype,
    transform: {
      translation: [ent.position.x, ent.position.y, ent.position.z],
      rotation: [ent.rotation.x, ent.rotation.y, ent.rotation.z, ent.rotation.w],
      scale: [ent.scale.x, ent.scale.y, ent.scale.z],
    },
    lod: String(ent.lodDist),
    flags: 0,
  };
}

function demoMap() {
  return {
    name: "demo.zmap",
    version: 8,
    entityCount: 3,
    extents: { min: [-40, -12, 0], max: [80, 40, 18] },
    flags: "streaming",
  };
}

function demoEntities() {
  return [
    blankEntity({ name: "prop_bench_01", archetype: "prop_bench_01", position: { x: 12.4, y: -3.1, z: 1.02 }, lodDist: 80 }),
    blankEntity({ name: "prop_streetlight", archetype: "prop_streetlight_03", position: { x: 28, y: 6.5, z: 0 }, lodDist: 200 }),
    blankEntity({ name: "placement_sign", archetype: "prop_sign_road_01", position: { x: -8, y: 14, z: 0.2 }, project: true, lodDist: 150 }),
  ];
}

function demoTimecycle() {
  const out = {};
  TC_CATEGORIES.forEach((cat) => {
    cat.vars.forEach((name, i) => { out[name] = { name, value: +(0.2 + i * 0.15).toFixed(3), category: cat.id }; });
  });
  return out;
}

function demoWeapon() {
  return { name: "WEAPON_PISTOL", recoil: 0.42, damage: 26, range: 40, spread: 1.1, fireRate: 240 };
}

function demoTree() {
  return {
    name: "CMapData", kind: "xml", base: null,
    attributes: { name: "demo" },
    children: [
      { name: "entities", kind: "array", base: null, attributes: {}, children: [
        { name: "Item", kind: "CEntityDef", base: "archetype=prop_bench_01", attributes: { archetypeName: "prop_bench_01" }, children: [] },
      ]},
    ],
  };
}

export class WorldTuningPanel {
  /**
   * @param {HTMLElement} root
   * @param {{ invoke?: Function, onFrame?: Function, onLog?: Function }} [host]
   */
  constructor(root, host) {
    this.root = root;
    this.host = host || {};
    this.tab = "place";
    this.query = "";
    this.tuneQuery = "";
    this.entities = demoEntities();
    this.map = demoMap();
    this.selectedId = this.entities[0].id;
    this.shotOpen = false;
    this.shotUrl = "";
    this.timecycle = demoTimecycle();
    this.weapon = demoWeapon();
    this.kits = KIT_CATALOG.slice();
    this.kitId = KIT_CATALOG[0].id;
    this.tree = demoTree();
    this.treeSel = null;
    this.edits = [];
    this.pkg = { id: "vice.demo.map", name: "Demo Map", version: "0.1.0", author: "", summary: "" };
    this.pkgOpen = false;
    this.pkgBusy = false;
    this.pkgResult = null;
    this._onClick = (ev) => this._click(ev);
    this._onInput = (ev) => this._input(ev);
    this._onChange = (ev) => this._change(ev);
  }

  mount() {
    this.root.classList.add("wt-root");
    this.root.addEventListener("click", this._onClick);
    this.root.addEventListener("input", this._onInput);
    this.root.addEventListener("change", this._onChange);
    this.render();
    return this;
  }

  destroy() {
    this.root.removeEventListener("click", this._onClick);
    this.root.removeEventListener("input", this._onInput);
    this.root.removeEventListener("change", this._onChange);
  }

  setMap(header, entities) {
    if (header) this.map = Object.assign({}, this.map, header);
    if (Array.isArray(entities)) {
      this.entities = entities.map((e) => (e.archetype && e.transform ? fromEntityDef(e) : blankEntity(e)));
      this.selectedId = this.entities[0] ? this.entities[0].id : null;
    }
    this.render();
  }

  setTimecycle(vars) {
    (vars || []).forEach((v) => {
      const prev = this.timecycle[v.name] || { name: v.name, category: "postfx" };
      this.timecycle[v.name] = Object.assign(prev, { value: v.value, region: v.region });
    });
    this.render();
  }

  setTree(node) {
    if (node) this.tree = node;
    this.render();
  }

  selected() {
    return this.entities.find((e) => e.id === this.selectedId) || null;
  }

  render() {
    const tab = this.tab;
    this.root.innerHTML =
      '<div class="wt-stack">' +
        this._tabs(tab) +
        '<div class="wt-body">' +
          (tab === "place" ? this._place() : tab === "tune" ? this._tune() : this._patch()) +
        "</div>" +
        this._packageDialog() +
      "</div>";
  }

  _tabs(active) {
    return '<div class="wt-subtabs" role="tablist">' +
      SUBTABS.map((id) => {
        const label = id[0].toUpperCase() + id.slice(1);
        return '<button type="button" class="wt-subtab' + (id === active ? " is-active" : "") +
          '" data-action="tab" data-tab="' + id + '" role="tab" aria-selected="' + (id === active) + '">' + label + "</button>";
      }).join("") +
      '<span class="wt-subtabs-spacer"></span>' +
      '<button type="button" class="btn btn-accent" data-action="open-package">Package as VISE Mod</button>' +
    "</div>";
  }

  _place() {
    const q = this.query.trim().toLowerCase();
    const rows = this.entities.filter((e) => !q ||
      e.name.toLowerCase().includes(q) || e.archetype.toLowerCase().includes(q) || e.modelHash64.includes(q));
    const m = this.map;
    const sel = this.selected();
    return '<section class="wt-place">' +
      '<header class="wt-maphead">' +
        '<div><div class="kicker">.zmap</div><div class="wt-mapname">' + esc(m.name) + "</div></div>" +
        '<dl class="wt-stats">' +
          "<div><dt>Version</dt><dd>" + esc(m.version) + "</dd></div>" +
          "<div><dt>Entities</dt><dd>" + this.entities.length + "</dd></div>" +
          "<div><dt>Flags</dt><dd>" + esc(m.flags || "—") + "</dd></div>" +
          "<div><dt>Extents</dt><dd class=\"mono\">" + this._extents(m.extents) + "</dd></div>" +
        "</dl>" +
      "</header>" +
      '<div class="wt-toolbar">' +
        '<input class="field" type="search" data-field="entity-search" placeholder="Search archetype, name, hash64" value="' + esc(this.query) + '">' +
        '<button type="button" class="btn" data-action="add-entity">Add placement</button>' +
        '<button type="button" class="btn" data-action="remove-entity"' + (sel ? "" : " disabled") + ">Remove</button>" +
        '<button type="button" class="btn" data-action="preview-game">Preview in Game</button>' +
        '<button type="button" class="btn' + (this.shotOpen ? " is-on" : "") + '" data-action="toggle-shot">Screenshot inset</button>' +
      "</div>" +
      '<div class="wt-split">' +
        '<div class="wt-table-wrap">' +
          '<table class="wt-table">' +
            "<thead><tr><th>Archetype</th><th>Hash64</th><th>X</th><th>Y</th><th>Z</th><th>Rot</th><th>Scale</th><th>LOD</th></tr></thead>" +
            "<tbody>" + (rows.length ? rows.map((e) => this._row(e)).join("") : '<tr><td colspan="8" class="empty">No entities</td></tr>') + "</tbody>" +
          "</table>" +
        "</div>" +
        (sel ? this._inspector(sel) : '<aside class="wt-side empty">Select an entity</aside>') +
      "</div>" +
      (this.shotOpen ? '<figure class="wt-shot"><img alt="Live game screenshot" src="' + esc(this.shotUrl || "") + '"><figcaption>Live inset</figcaption></figure>' : "") +
    "</section>";
  }

  _extents(ext) {
    if (!ext) return "—";
    const f = (n) => Number(n).toFixed(1);
    return f(ext.min[0]) + " " + f(ext.min[1]) + " " + f(ext.min[2]) + " → " + f(ext.max[0]) + " " + f(ext.max[1]) + " " + f(ext.max[2]);
  }

  _row(e) {
    const on = e.id === this.selectedId ? " is-selected" : "";
    const proj = e.project ? " is-project" : "";
    const r = e.rotation;
    const rot = r.x.toFixed(2) + " " + r.y.toFixed(2) + " " + r.z.toFixed(2);
    const sc = e.scale.x.toFixed(2);
    return '<tr class="' + on + proj + '" data-action="select" data-id="' + esc(e.id) + '">' +
      "<td>" + esc(e.archetype) + (e.project ? ' <span class="type-chip">project</span>' : "") + "</td>" +
      '<td class="mono">' + esc(e.modelHash64) + "</td>" +
      "<td>" + e.position.x.toFixed(2) + "</td>" +
      "<td>" + e.position.y.toFixed(2) + "</td>" +
      "<td>" + e.position.z.toFixed(2) + "</td>" +
      '<td class="mono">' + rot + "</td>" +
      "<td>" + sc + "</td>" +
      "<td>" + e.lodDist + "</td></tr>";
  }

  _num(label, path, value, step) {
    return '<label class="wt-num"><span>' + label + "</span>" +
      '<input type="number" step="' + step + '" data-coord="' + path + '" value="' + value + '"></label>';
  }

  _inspector(e) {
    const p = e.position;
    const r = e.rotation;
    const s = e.scale;
    return '<aside class="wt-side">' +
      '<div class="kicker">CEntityDef</div>' +
      "<h3>" + esc(e.name) + "</h3>" +
      '<label class="wt-num"><span>Archetype</span><input data-meta="archetype" value="' + esc(e.archetype) + '"></label>' +
      '<div class="wt-grid3">' +
        this._num("X", "position.x", p.x, "0.01") +
        this._num("Y", "position.y", p.y, "0.01") +
        this._num("Z", "position.z", p.z, "0.01") +
      "</div>" +
      '<div class="wt-grid3">' +
        this._num("Rot X", "rotation.x", r.x, "0.001") +
        this._num("Rot Y", "rotation.y", r.y, "0.001") +
        this._num("Rot Z", "rotation.z", r.z, "0.001") +
      "</div>" +
      this._num("Rot W", "rotation.w", r.w, "0.001") +
      '<div class="wt-grid3">' +
        this._num("Scale X", "scale.x", s.x, "0.01") +
        this._num("Scale Y", "scale.y", s.y, "0.01") +
        this._num("Scale Z", "scale.z", s.z, "0.01") +
      "</div>" +
      this._num("LOD dist", "lodDist", e.lodDist, "1") +
      '<p class="hint mono">' + esc(e.modelHash64) + "</p>" +
      '<button type="button" class="btn btn-accent" data-action="frame">Frame in viewport</button>' +
    "</aside>";
  }

  _tune() {
    const q = this.tuneQuery.trim().toLowerCase();
    const groups = TC_CATEGORIES.map((cat) => {
      const vars = cat.vars.map((name) => this.timecycle[name]).filter((v) => v && (!q || v.name.includes(q)));
      if (!vars.length) return "";
      return '<section class="wt-cat"><h3>' + esc(cat.label) + "</h3>" +
        vars.map((v) => '<label class="wt-slider"><span>' + esc(v.name) + '</span><input type="range" min="0" max="4" step="0.001" data-tc="' + esc(v.name) + '" value="' + v.value + '"><b>' + Number(v.value).toFixed(3) + "</b></label>").join("") +
      "</section>";
    }).join("");
    const w = this.weapon;
    const kit = this.kits.find((k) => k.id === this.kitId) || this.kits[0];
    return '<section class="wt-tune">' +
      '<div class="wt-tune-col">' +
        '<header class="wt-blockhead"><h2>TimeCycle</h2>' +
          '<input class="field" type="search" data-field="tc-search" placeholder="Search TcVarInfo" value="' + esc(this.tuneQuery) + '">' +
          '<button type="button" class="btn" data-action="export-tc">Export .timecycle.json</button>' +
        "</header>" +
        '<div class="wt-scroll">' + (groups || '<p class="empty">No variables</p>') + "</div>" +
      "</div>" +
      '<div class="wt-tune-col">' +
        '<header class="wt-blockhead"><h2>Weapon Ballistics</h2>' +
          '<input class="field" data-field="weapon-name" value="' + esc(w.name) + '">' +
        "</header>" +
        '<div class="kicker">CWeaponInfo</div>' +
        WEAPON_FIELDS.map((f) => '<label class="wt-slider"><span>' + f.label + '</span><input type="range" min="' + f.min + '" max="' + f.max + '" step="' + f.step + '" data-weapon="' + f.field + '" value="' + w[f.field] + '"><b>' + w[f.field] + "</b></label>").join("") +
        '<header class="wt-blockhead"><h2>Vehicle Kits / ModShop</h2></header>' +
        '<ul class="wt-kits">' + this.kits.map((k) => '<li><button type="button" class="wt-kit' + (k.id === kit.id ? " is-selected" : "") + '" data-action="kit" data-id="' + esc(k.id) + '"><strong>' + esc(k.name) + "</strong><span>" + esc(k.donor) + "</span></button></li>").join("") + "</ul>" +
        (kit ? '<div class="wt-kit-preview"><div class="kicker">Slots</div><div class="chip-row">' + kit.slots.map((s) => '<span class="type-chip">' + esc(s) + "</span>").join("") + "</div></div>" : "") +
      "</div>" +
    "</section>";
  }

  _patch() {
    const base = this._flatten(this.tree, "", true);
    const edited = this._flatten(this.tree, "", false);
    return '<section class="wt-patch">' +
      '<div class="wt-tree-wrap"><div class="kicker">PSIN / RBF0 / XML</div>' + this._treeNode(this.tree, "root") + "</div>" +
      '<div class="wt-diff">' +
        '<header class="wt-blockhead"><h2>Base vs edited</h2>' +
          '<button type="button" class="btn btn-accent" data-action="gen-vpatch">Generate .vpatch.json</button>' +
        "</header>" +
        '<div class="wt-diff-grid"><pre class="diff-base">' + esc(base) + '</pre><pre class="diff-edit">' + esc(edited) + "</pre></div>" +
      "</div>" +
    "</section>";
  }

  _treeNode(node, path) {
    const kids = node.children || [];
    const open = path === "root" || path.split("/").length < 3;
    const attrs = Object.entries(node.attributes || {}).map(([k, v]) => " " + k + '="' + v + '"').join("");
    const mark = node.base != null && node.base !== node.name ? " is-edited" : "";
    return '<details class="wt-node' + mark + '"' + (open ? " open" : "") + ">" +
      '<summary data-action="tree" data-path="' + esc(path) + '"><span class="type-chip">' + esc(node.kind || "node") + "</span> " + esc(node.name) + '<span class="mono dim">' + esc(attrs) + "</span></summary>" +
      kids.map((ch, i) => this._treeNode(ch, path + "/" + i)).join("") +
    "</details>";
  }

  _flatten(node, indent, useBase) {
    const attrs = Object.entries(node.attributes || {}).map(([k, v]) => k + "=" + v).join(" ");
    const label = useBase && node.base ? node.base : node.name + (attrs ? " " + attrs : "");
    const line = indent + label;
    const kids = (node.children || []).map((ch) => this._flatten(ch, indent + "  ", useBase));
    const extra = !useBase ? this.edits.filter((op) => op.path.startsWith(node.name)).map((op) => indent + "  # " + op.op + " " + op.path) : [];
    return [line].concat(kids).concat(extra).join("\n");
  }

  _packageDialog() {
    if (!this.pkgOpen) return "";
    const p = this.pkg;
    const res = this.pkgResult;
    return '<div class="modal-scrim" data-action="close-package"><form class="modal wt-pkg" data-action="stop">' +
      "<h2>Package as VISE Mod</h2>" +
      '<p class="hint">Writes vise.mod.json and a .zip for vise.website and packages/.</p>' +
      this._field("id", "Id", p.id) +
      this._field("name", "Name", p.name) +
      this._field("version", "Version", p.version) +
      this._field("author", "Author", p.author) +
      '<label class="wt-num"><span>Summary</span><textarea data-pkg="summary" rows="3">' + esc(p.summary) + "</textarea></label>" +
      (res ? '<p class="' + (res.ok ? "ok" : "err") + '">' + esc(res.ok ? res.outputPath : (res.errors || []).join("; ")) + "</p>" : "") +
      '<div class="modal-actions">' +
        '<button type="button" class="btn" data-action="close-package">Cancel</button>' +
        '<button type="button" class="btn btn-accent" data-action="do-package"' + (this.pkgBusy ? " disabled" : "") + ">Package</button>" +
      "</div></form></div>";
  }

  _field(key, label, value) {
    return '<label class="wt-num"><span>' + label + '</span><input data-pkg="' + key + '" value="' + esc(value) + '"></label>';
  }

  _click(ev) {
    const el = ev.target.closest("[data-action]");
    if (!el || !this.root.contains(el)) return;
    const action = el.dataset.action;
    if (action === "stop") { ev.stopPropagation(); return; }
    if (action === "tab") { this.tab = el.dataset.tab; this.render(); return; }
    if (action === "select") { this.selectedId = el.dataset.id; this._frame(this.selected()); this.render(); return; }
    if (action === "add-entity") { this._add(); return; }
    if (action === "remove-entity") { this._remove(); return; }
    if (action === "frame") { this._frame(this.selected()); return; }
    if (action === "preview-game") { this._preview(); return; }
    if (action === "toggle-shot") { this.shotOpen = !this.shotOpen; if (this.shotOpen) this._preview(); else this.render(); return; }
    if (action === "export-tc") { this._exportTc(); return; }
    if (action === "kit") { this.kitId = el.dataset.id; this.render(); return; }
    if (action === "tree") { this.treeSel = el.dataset.path; return; }
    if (action === "gen-vpatch") { this._genVpatch(); return; }
    if (action === "open-package") { this.pkgOpen = true; this.render(); return; }
    if (action === "close-package") { this.pkgOpen = false; this.render(); return; }
    if (action === "do-package") { this._package(); }
  }

  _input(ev) {
    const t = ev.target;
    if (t.dataset.field === "entity-search") { this.query = t.value; this._paintRows(); return; }
    if (t.dataset.field === "tc-search") { this.tuneQuery = t.value; this.render(); return; }
    if (t.dataset.field === "weapon-name") { this.weapon.name = t.value; return; }
    if (t.dataset.tc) { this._applyTc(t.dataset.tc, Number(t.value)); return; }
    if (t.dataset.weapon) { this._applyWeapon(t.dataset.weapon, Number(t.value)); return; }
    if (t.dataset.coord) { this._applyCoord(t.dataset.coord, Number(t.value)); return; }
    if (t.dataset.meta === "archetype") { this._applyArchetype(t.value); return; }
    if (t.dataset.pkg) { this.pkg[t.dataset.pkg] = t.value; }
  }

  _change(ev) {
    this._input(ev);
  }

  _paintRows() {
    const body = this.root.querySelector(".wt-table tbody");
    if (!body) { this.render(); return; }
    const q = this.query.trim().toLowerCase();
    const rows = this.entities.filter((e) => !q || e.name.toLowerCase().includes(q) || e.archetype.toLowerCase().includes(q));
    body.innerHTML = rows.length ? rows.map((e) => this._row(e)).join("") : '<tr><td colspan="8" class="empty">No entities</td></tr>';
  }

  _add() {
    const ent = blankEntity({ name: "prop_new", project: true, position: { x: 0, y: 0, z: 0 } });
    this.entities.push(ent);
    this.selectedId = ent.id;
    this.edits.push({ op: "add", path: "entities/" + ent.archetype, payload: JSON.stringify(toEntityDef(ent)) });
    this.render();
  }

  _remove() {
    const ent = this.selected();
    if (!ent) return;
    this.entities = this.entities.filter((e) => e.id !== ent.id);
    this.edits.push({ op: "remove", path: "entities/" + ent.archetype, payload: null });
    this.selectedId = this.entities[0] ? this.entities[0].id : null;
    this.render();
  }

  _setPath(obj, path, value) {
    const bits = path.split(".");
    let cur = obj;
    for (let i = 0; i < bits.length - 1; i++) cur = cur[bits[i]];
    cur[bits[bits.length - 1]] = value;
  }

  _applyCoord(path, value) {
    const ent = this.selected();
    if (!ent || Number.isNaN(value)) return;
    this._setPath(ent, path, value);
    const b = this.root.querySelector('b, [data-coord="' + path + '"]');
    if (path === "lodDist" && b) b.value = value;
  }

  _applyArchetype(value) {
    const ent = this.selected();
    if (!ent) return;
    ent.archetype = value;
    ent.modelHash64 = hash64(value);
    const hint = this.root.querySelector(".wt-side .hint");
    if (hint) hint.textContent = ent.modelHash64;
  }

  _frame(ent) {
    if (!ent) return;
    const payload = toEntityDef(ent);
    if (typeof this.host.onFrame === "function") this.host.onFrame(payload);
    this._log("frame " + ent.archetype);
  }

  async _preview() {
    const ents = this.entities.map(toEntityDef);
    let url = "";
    if (typeof this.host.invoke === "function") {
      try {
        const res = await this.host.invoke("preview_in_game", { entities: ents });
        url = (res && (res.screenshot || res.url)) || "";
      } catch (err) {
        this._log(String(err && err.message || err));
      }
    }
    this.shotUrl = url;
    this.shotOpen = true;
    this.render();
  }

  _applyTc(name, value) {
    const row = this.timecycle[name];
    if (!row || Number.isNaN(value)) return;
    row.value = value;
    const label = this.root.querySelector('[data-tc="' + name + '"]');
    if (label && label.parentElement) {
      const b = label.parentElement.querySelector("b");
      if (b) b.textContent = value.toFixed(3);
    }
    const dto = { name, value, region: row.region };
    if (typeof this.host.invoke === "function") {
      this.host.invoke("apply_timecycle", dto).catch((err) => this._log(String(err.message || err)));
    }
  }

  _exportTc() {
    const vars = Object.values(this.timecycle).map((v) => ({ name: v.name, value: v.value, region: v.region || null }));
    const json = JSON.stringify({ variables: vars }, null, 2);
    this._download(this.map.name.replace(/\.zmap$/, "") + ".timecycle.json", json);
    if (typeof this.host.invoke === "function") {
      this.host.invoke("export_timecycle", { variables: vars }).catch(() => {});
    }
  }

  _applyWeapon(field, value) {
    if (Number.isNaN(value)) return;
    this.weapon[field] = value;
    const input = this.root.querySelector('[data-weapon="' + field + '"]');
    if (input && input.parentElement) {
      const b = input.parentElement.querySelector("b");
      if (b) b.textContent = String(value);
    }
    const dto = { name: this.weapon.name, field, value };
    if (typeof this.host.invoke === "function") {
      this.host.invoke("apply_weapon", dto).catch((err) => this._log(String(err.message || err)));
    }
  }

  _genVpatch() {
    const ops = this.edits.slice();
    const ent = this.selected();
    if (ent) ops.push({ op: "replace", path: "entities/" + ent.archetype, payload: JSON.stringify(toEntityDef(ent)) });
    const doc = { format: "vpatch", version: 1, ops };
    this._download((this.pkg.id || "mod") + ".vpatch.json", JSON.stringify(doc, null, 2));
    this._log("wrote .vpatch.json (" + ops.length + " ops)");
  }

  async _package() {
    this.pkgBusy = true;
    this.render();
    const spec = {
      id: this.pkg.id,
      name: this.pkg.name,
      version: this.pkg.version,
      author: this.pkg.author,
      summary: this.pkg.summary,
      assets: this.entities.filter((e) => e.project).map((e) => e.archetype),
    };
    let result = { ok: true, outputPath: "packages/" + spec.id + ".zip", bytes: 0, errors: [] };
    if (typeof this.host.invoke === "function") {
      try {
        const res = await this.host.invoke("package_mod", spec);
        result = {
          ok: !!(res && res.ok !== false),
          outputPath: (res && (res.outputPath || res.output_path)) || result.outputPath,
          bytes: res && res.bytes || 0,
          errors: (res && res.errors) || [],
        };
      } catch (err) {
        result = { ok: false, outputPath: "", bytes: 0, errors: [String(err.message || err)] };
      }
    } else {
      const manifest = { id: spec.id, name: spec.name, version: spec.version, author: spec.author, summary: spec.summary };
      this._download("vise.mod.json", JSON.stringify(manifest, null, 2));
    }
    this.pkgResult = result;
    this.pkgBusy = false;
    this.pkgOpen = true;
    this.render();
  }

  _download(filename, text) {
    const blob = new Blob([text], { type: "application/json" });
    const a = document.createElement("a");
    a.href = URL.createObjectURL(blob);
    a.download = filename;
    a.click();
    URL.revokeObjectURL(a.href);
  }

  _log(msg) {
    if (typeof this.host.onLog === "function") this.host.onLog(msg);
  }
}

if (typeof window !== "undefined") window.WorldTuningPanel = WorldTuningPanel;
