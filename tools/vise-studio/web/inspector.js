/**
 * VISE Studio Inspector — fixed 7-card Vice Dusk stack.
 * Transform commits a TransformDto: translation[3], rotation quaternion xyzw, scale[3].
 * Resource fields follow Rsc8HeaderInfo (version, virtualSize, physicalSize, resourceType).
 */

const STYLE_ID = "vs-inspector-style";

const STREAM_STATES = ["not_mounted", "replaced_late", "skipped_loaded"];

function injectStyle() {
  if (document.getElementById(STYLE_ID)) return;
  const style = document.createElement("style");
  style.id = STYLE_ID;
  style.textContent = `
    .vs-inspector {
      --bg: #191826; --card: #1e1c2e; --fg: #faf8fc; --muted: #9b93ad;
      --line: rgba(255,255,255,.13); --accent: #ff76aa;
      height: 100%; overflow: auto; background: var(--bg); color: var(--fg);
      font: 13px/1.35 "Outfit", "Segoe UI", system-ui, sans-serif;
      display: flex; flex-direction: column; gap: 8px; padding: 8px;
    }
    .vs-inspector * { box-sizing: border-box; }
    .vs-card {
      background: var(--card); border: 1px solid var(--line); border-radius: 10px; padding: 10px 12px;
    }
    .vs-card h3 {
      margin: 0 0 8px; font: 600 11px/1 "Oswald", "Segoe UI", sans-serif;
      letter-spacing: .12em; text-transform: uppercase; color: #ffb3cc;
    }
    .vs-kv { display: grid; grid-template-columns: 92px minmax(0,1fr); gap: 4px 8px; align-items: center; }
    .vs-kv .k { color: var(--muted); }
    .vs-kv .v { font-family: "Cascadia Code", Consolas, monospace; overflow: hidden; text-overflow: ellipsis; }
    .vs-actions { display: flex; flex-wrap: wrap; gap: 6px; margin-top: 8px; }
    .vs-btn {
      border: 1px solid var(--line); background: rgba(255,255,255,.04); color: var(--fg);
      border-radius: 6px; padding: 4px 8px; font: inherit; cursor: pointer;
    }
    .vs-btn:hover { border-color: rgba(255,118,170,.55); }
    .vs-btn.primary { background: var(--accent); color: #171524; border-color: transparent; }
    .vs-axes { display: grid; grid-template-columns: repeat(3, minmax(0,1fr)); gap: 6px; }
    .vs-axes label, .vs-scale label { display: flex; flex-direction: column; gap: 2px; color: var(--muted); font-size: 11px; }
    .vs-axes input, .vs-scale input {
      width: 100%; background: rgba(18,17,29,.85); color: var(--fg);
      border: 1px solid var(--line); border-radius: 6px; padding: 4px 6px;
      font: 12px "Cascadia Code", Consolas, monospace;
    }
    .vs-scale { margin-top: 6px; }
    .vs-hex {
      margin: 0; white-space: pre; overflow: auto; font: 11px/1.45 "Cascadia Code", Consolas, monospace;
      color: #dad4e4;
    }
    .vs-empty-card { color: var(--muted); }
  `;
  document.head.appendChild(style);
}

function hex32(n) {
  if (n == null || n === "") return "—";
  const v = Number(n) >>> 0;
  return `0x${v.toString(16).padStart(8, "0")}`;
}

function hex64(value) {
  if (value == null || value === "") return "—";
  try {
    const v = BigInt(value);
    return `0x${v.toString(16).padStart(16, "0")}`;
  } catch {
    return String(value);
  }
}

/** Quaternion xyzw → XYZ Euler degrees. */
export function quatToEulerDeg(rotation) {
  const x = Number(rotation?.[0]) || 0;
  const y = Number(rotation?.[1]) || 0;
  const z = Number(rotation?.[2]) || 0;
  const w = rotation?.[3] == null ? 1 : Number(rotation[3]);
  const roll = Math.atan2(2 * (w * x + y * z), 1 - 2 * (x * x + y * y));
  const sinp = 2 * (w * y - z * x);
  const pitch = Math.abs(sinp) >= 1 ? Math.sign(sinp) * (Math.PI / 2) : Math.asin(sinp);
  const yaw = Math.atan2(2 * (w * z + x * y), 1 - 2 * (y * y + z * z));
  const d = 180 / Math.PI;
  return [roll * d, pitch * d, yaw * d];
}

/** XYZ Euler degrees → quaternion xyzw. */
export function eulerDegToQuat(rx, ry, rz) {
  const r = Math.PI / 180;
  const x = Number(rx) * r;
  const y = Number(ry) * r;
  const z = Number(rz) * r;
  const cx = Math.cos(x / 2);
  const sx = Math.sin(x / 2);
  const cy = Math.cos(y / 2);
  const sy = Math.sin(y / 2);
  const cz = Math.cos(z / 2);
  const sz = Math.sin(z / 2);
  return [
    sx * cy * cz - cx * sy * sz,
    cx * sy * cz + sx * cy * sz,
    cx * cy * sz - sx * sy * cz,
    cx * cy * cz + sx * sy * sz,
  ];
}

function fmt(n) {
  if (!Number.isFinite(n)) return "";
  const rounded = Math.round(n * 1000) / 1000;
  return String(rounded);
}

/** RSC8 version byte: the studio shows the low nibble. */
export function rsc8VersionNibble(version) {
  if (version == null || version === "") return "—";
  return String(Number(version) & 0xf);
}

export function hexDump(bytes, limit = 256) {
  const src = bytes instanceof Uint8Array ? bytes : Uint8Array.from(bytes || []);
  const slice = src.subarray(0, limit);
  const lines = [];
  for (let i = 0; i < slice.length; i += 16) {
    const chunk = slice.subarray(i, i + 16);
    const hex = [...chunk].map((b) => b.toString(16).padStart(2, "0")).join(" ");
    const ascii = [...chunk].map((b) => (b >= 32 && b < 127 ? String.fromCharCode(b) : ".")).join("");
    lines.push(`${i.toString(16).padStart(4, "0")}  ${hex.padEnd(16 * 3 - 1, " ")}  ${ascii}`);
  }
  return lines.join("\n");
}

function row(key, value) {
  const k = document.createElement("div");
  k.className = "k";
  k.textContent = key;
  const v = document.createElement("div");
  v.className = "v";
  v.textContent = value == null || value === "" ? "—" : String(value);
  v.title = v.textContent;
  return [k, v];
}

function card(title) {
  const section = document.createElement("section");
  section.className = "vs-card";
  const h = document.createElement("h3");
  h.textContent = title;
  section.appendChild(h);
  return section;
}

function button(label, className, onClick) {
  const btn = document.createElement("button");
  btn.type = "button";
  btn.className = `vs-btn${className ? ` ${className}` : ""}`;
  btn.textContent = label;
  btn.addEventListener("click", onClick);
  return btn;
}

export class InspectorPanel {
  /**
   * @param {HTMLElement} host
   * @param {{
   *   onTransform?: (dto: { translation: number[], rotation: number[], scale: number[] }) => void,
   *   onPushLive?: () => void,
   *   onOpenMeta?: () => void,
   *   onBlenderExport?: () => void,
   *   onBlenderSync?: () => void,
   * }} [opts]
   */
  constructor(host, opts = {}) {
    injectStyle();
    this.opts = opts;
    this.model = null;
    this.root = document.createElement("div");
    this.root.className = "vs-inspector";
    host.replaceChildren(this.root);
    this.render();
  }

  /**
   * @param {object|null} model
   * identity: { name, ext, joaat, hash64, sourcePath }
   * transform: TransformDto
   * archetype: { name, lodDistance, flags }  (lod may be EntityDefDto.lod)
   * resource: Rsc8HeaderInfo & { magic?, compression? }
   * draw: DrawableSummary & { lodIndex? }
   * streaming: { state }
   * raw: { bytes }
   */
  setModel(model) {
    this.model = model;
    this.render();
  }

  render() {
    const m = this.model || {};
    this.root.replaceChildren(
      this.identityCard(m.identity),
      this.transformCard(m.transform),
      this.archetypeCard(m.archetype),
      this.resourceCard(m.resource),
      this.drawCard(m.draw, m.identity),
      this.streamingCard(m.streaming),
      this.rawCard(m.raw),
    );
  }

  identityCard(id) {
    const section = card("Identity");
    const grid = document.createElement("div");
    grid.className = "vs-kv";
    const joaat = hex32(id?.joaat ?? id?.joaat32);
    const hash = hex64(id?.hash64);
    grid.append(
      ...row("Name", id?.name),
      ...row("Ext", id?.ext),
      ...row("joaat32", joaat),
      ...row("hash64", hash),
      ...row("Source", id?.sourcePath || id?.path),
    );
    section.appendChild(grid);
    const actions = document.createElement("div");
    actions.className = "vs-actions";
    actions.appendChild(button("Copy hash", "", async () => {
      const text = [joaat !== "—" ? joaat : null, hash !== "—" ? hash : null].filter(Boolean).join(" ");
      try {
        await navigator.clipboard.writeText(text || "");
      } catch {
        /* clipboard may be blocked; the button still exists for the shell to bind */
      }
    }));
    section.appendChild(actions);
    return section;
  }

  transformCard(dto) {
    const section = card("Transform");
    const t = dto?.translation || [0, 0, 0];
    const euler = quatToEulerDeg(dto?.rotation || [0, 0, 0, 1]);
    const scale = dto?.scale || [1, 1, 1];
    const axes = document.createElement("div");
    axes.className = "vs-axes";
    const inputs = {};
    const add = (parent, key, label, value) => {
      const lab = document.createElement("label");
      lab.textContent = label;
      const input = document.createElement("input");
      input.type = "number";
      input.step = "any";
      input.value = fmt(Number(value) || 0);
      input.addEventListener("keydown", (ev) => {
        if (ev.key === "Enter") {
          ev.preventDefault();
          input.blur();
        }
      });
      input.addEventListener("blur", () => this.commitTransform(inputs));
      lab.appendChild(input);
      parent.appendChild(lab);
      inputs[key] = input;
    };
    add(axes, "x", "X m", t[0]);
    add(axes, "y", "Y m", t[1]);
    add(axes, "z", "Z m", t[2]);
    const rot = document.createElement("div");
    rot.className = "vs-axes";
    add(rot, "rx", "Rot X °", euler[0]);
    add(rot, "ry", "Rot Y °", euler[1]);
    add(rot, "rz", "Rot Z °", euler[2]);
    const sc = document.createElement("div");
    sc.className = "vs-axes vs-scale";
    add(sc, "sx", "Scale X", scale[0]);
    add(sc, "sy", "Scale Y", scale[1]);
    add(sc, "sz", "Scale Z", scale[2]);
    section.append(axes, rot, sc);
    return section;
  }

  commitTransform(inputs) {
    const num = (el) => {
      const n = Number(el.value);
      return Number.isFinite(n) ? n : 0;
    };
    const dto = {
      translation: [num(inputs.x), num(inputs.y), num(inputs.z)],
      rotation: eulerDegToQuat(num(inputs.rx), num(inputs.ry), num(inputs.rz)),
      scale: [num(inputs.sx), num(inputs.sy), num(inputs.sz)],
    };
    if (!this.model) this.model = {};
    this.model.transform = dto;
    if (this.opts.onTransform) this.opts.onTransform(dto);
  }

  archetypeCard(arch) {
    const section = card("Archetype");
    const grid = document.createElement("div");
    grid.className = "vs-kv";
    grid.append(
      ...row("Name", arch?.name || arch?.archetype),
      ...row("LOD distance", arch?.lodDistance ?? arch?.lod),
      ...row("Flags", arch?.flags != null ? `0x${(Number(arch.flags) >>> 0).toString(16)}` : "—"),
    );
    section.appendChild(grid);
    return section;
  }

  resourceCard(res) {
    const section = card("Resource");
    const grid = document.createElement("div");
    grid.className = "vs-kv";
    const magic = res?.magic || (res ? "RSC8" : "—");
    grid.append(
      ...row("Magic", res ? magic : "—"),
      ...row("Version", res ? rsc8VersionNibble(res.version) : "—"),
      ...row("Sys", res?.virtualSize != null ? String(res.virtualSize) : "—"),
      ...row("Gfx", res?.physicalSize != null ? String(res.physicalSize) : "—"),
      ...row("Compression", res?.compression || "—"),
      ...row("Type", res?.resourceType),
    );
    section.appendChild(grid);
    return section;
  }

  drawCard(draw, identity) {
    const section = card("Draw");
    const grid = document.createElement("div");
    grid.className = "vs-kv";
    grid.append(
      ...row("Materials", draw?.materialCount),
      ...row("LOD index", draw?.lodIndex ?? draw?.lodCount),
      ...row("Bones", draw?.boneCount),
    );
    section.appendChild(grid);
    const ext = String(identity?.ext || "").toLowerCase();
    const kind = String(identity?.kind || draw?.kind || "").toLowerCase();
    const showBlender = Boolean(draw) && (
      draw.skinned ||
      ["zdr", "zdd", "glb", ".zdr", ".glb", "#dr"].includes(kind) ||
      [".zdr", ".glb", ".ydd"].includes(ext)
    );
    if (showBlender) {
      const actions = document.createElement("div");
      actions.className = "vs-actions";
      actions.append(
        button("Blender Export", "primary", () => this.opts.onBlenderExport && this.opts.onBlenderExport()),
        button("Blender Sync", "", () => this.opts.onBlenderSync && this.opts.onBlenderSync()),
      );
      section.appendChild(actions);
    }
    return section;
  }

  streamingCard(stream) {
    const section = card("Streaming");
    const grid = document.createElement("div");
    grid.className = "vs-kv";
    const state = stream?.state && STREAM_STATES.includes(stream.state) ? stream.state : (stream?.state || "not_mounted");
    grid.append(...row("State", state));
    section.appendChild(grid);
    const actions = document.createElement("div");
    actions.className = "vs-actions";
    actions.appendChild(button("Push Live", "primary", () => this.opts.onPushLive && this.opts.onPushLive()));
    section.appendChild(actions);
    return section;
  }

  rawCard(raw) {
    const section = card("Raw");
    const pre = document.createElement("pre");
    pre.className = "vs-hex";
    const bytes = raw?.bytes;
    pre.textContent = bytes && (bytes.length || bytes.byteLength) ? hexDump(bytes, 256) : "—";
    section.appendChild(pre);
    const actions = document.createElement("div");
    actions.className = "vs-actions";
    actions.appendChild(button("Open in Meta Dock", "", () => this.opts.onOpenMeta && this.opts.onOpenMeta()));
    section.appendChild(actions);
    return section;
  }
}
