/**
 * Texture studio: VIMG1 decode, gallery, canvas stage, PNG → .dgtex push.
 * ImageRgba fields match vise-studio-api (serde camelCase).
 */

const VIMG_MAGIC = [0x56, 0x49, 0x4d, 0x47, 0x31]; // VIMG1
const VIMG_VERSION = 1;
const BC_FORMATS = ["bc7", "bc1", "bc3", "bc5"];
const GALLERY_EXTS = new Set(["ttpf", "dgtex", "png"]);

export class VimgError extends Error {
  constructor(message, offset = 0) {
    super(message);
    this.name = "VimgError";
    this.offset = offset;
  }
}

function need(view, offset, size) {
  if (offset + size > view.byteLength) {
    throw new VimgError(
      `need ${size} bytes at ${offset}, have ${Math.max(0, view.byteLength - offset)}`,
      offset,
    );
  }
}

function readU16(view, offset) {
  need(view, offset, 2);
  return view.getUint16(offset, true);
}

function readU32(view, offset) {
  need(view, offset, 4);
  return view.getUint32(offset, true);
}

function readStr(view, offset) {
  const start = offset;
  const len = readU16(view, offset);
  offset += 2;
  need(view, offset, len);
  const bytes = new Uint8Array(view.buffer, view.byteOffset + offset, len);
  let text;
  try {
    text = new TextDecoder("utf-8", { fatal: true }).decode(bytes);
  } catch {
    throw new VimgError("string is not utf-8", start);
  }
  return { text, offset: offset + len };
}

/**
 * Decode a frozen VIMG1 little-endian blob into an ImageRgba DTO.
 * @param {ArrayBuffer|ArrayBufferView} arrayBuffer
 * @returns {{name:string,width:number,height:number,mip:number,mipCount:number,codec:string,fallback:string,rgba:Uint8Array}}
 */
export function parseVimg1(arrayBuffer) {
  const bytes = arrayBuffer instanceof ArrayBuffer
    ? new Uint8Array(arrayBuffer)
    : new Uint8Array(arrayBuffer.buffer, arrayBuffer.byteOffset, arrayBuffer.byteLength);
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  if (bytes.length < 5 || VIMG_MAGIC.some((b, i) => bytes[i] !== b)) {
    throw new VimgError("VIMG1 magic mismatch", 0);
  }
  const version = readU16(view, 5);
  if (version !== VIMG_VERSION) {
    throw new VimgError(`unsupported VIMG1 version ${version}`, 5);
  }
  let offset = 7;
  const width = readU32(view, offset); offset += 4;
  const height = readU32(view, offset); offset += 4;
  const mip = readU32(view, offset); offset += 4;
  const mipCount = readU32(view, offset); offset += 4;
  const codecR = readStr(view, offset); offset = codecR.offset;
  const fallbackR = readStr(view, offset); offset = fallbackR.offset;
  const nameR = readStr(view, offset); offset = nameR.offset;
  const rgbaLen = readU32(view, offset); offset += 4;
  need(view, offset, rgbaLen);
  const rgba = bytes.slice(offset, offset + rgbaLen);
  offset += rgbaLen;
  if (offset !== bytes.length) {
    throw new VimgError(`${bytes.length - offset} trailing VIMG1 bytes`, offset);
  }
  if (mipCount === 0) throw new VimgError("mip_count must be >= 1", 0);
  if (mip >= mipCount) throw new VimgError(`mip ${mip} is outside 0..${mipCount}`, 0);
  if (codecR.text === "rgba8") {
    const expected = width * height * 4;
    if (!Number.isSafeInteger(expected) || rgba.length !== expected) {
      throw new VimgError(`rgba8 payload is ${rgba.length} bytes, expected ${expected}`, 0);
    }
  }
  return {
    name: nameR.text,
    width,
    height,
    mip,
    mipCount,
    codec: codecR.text,
    fallback: fallbackR.text,
    rgba,
  };
}

function extOf(name) {
  const i = String(name || "").lastIndexOf(".");
  return i >= 0 ? name.slice(i + 1).toLowerCase() : "";
}

function validPoolRel(rel) {
  if (!rel || rel.length > 300) return false;
  if (rel[0] === "\\" || rel[0] === "/" || rel.endsWith("\\") || rel.endsWith("/")) return false;
  const parts = rel.split(/[\\/]/);
  for (const part of parts) {
    if (!part || part === "..") return false;
    for (const ch of part) {
      const code = ch.codePointAt(0);
      if (code < 0x20 || code >= 0x7f || ch === ":") return false;
    }
  }
  return true;
}

function parseKey(text) {
  const raw = String(text || "").trim();
  if (!raw) throw new Error("key is empty");
  const hex = raw.replace(/^0x/i, "");
  if (/^[0-9a-f]+$/i.test(hex) && /[a-f]/i.test(raw + (raw.startsWith("0x") ? "a" : ""))) {
    if (hex.length > 16) throw new Error("key must fit in 64 bits");
    return BigInt(`0x${hex}`);
  }
  if (/^\d+$/.test(raw)) {
    const n = BigInt(raw);
    if (n > 0xFFFFFFFFFFFFFFFFn) throw new Error("key must fit in 64 bits");
    return n;
  }
  if (/^(0x)?[0-9a-f]+$/i.test(raw)) {
    const h = raw.replace(/^0x/i, "");
    if (h.length > 16) throw new Error("key must fit in 64 bits");
    return BigInt(`0x${h}`);
  }
  throw new Error("key must be decimal or hex");
}

function hex64(n) {
  if (typeof n === "bigint") return `0x${n.toString(16).padStart(16, "0")}`;
  if (typeof n === "number" && Number.isFinite(n)) {
    return `0x${(n >>> 0).toString(16).padStart(8, "0")}`;
  }
  return n == null || n === "" ? "—" : String(n);
}

function boxDown(src, w, h) {
  const nw = Math.max(1, w >> 1);
  const nh = Math.max(1, h >> 1);
  const out = new Uint8Array(nw * nh * 4);
  for (let y = 0; y < nh; y++) {
    for (let x = 0; x < nw; x++) {
      const acc = [0, 0, 0, 0];
      let n = 0;
      for (let oy = 0; oy < 2; oy++) {
        for (let ox = 0; ox < 2; ox++) {
          const sx = Math.min(w - 1, x * 2 + ox);
          const sy = Math.min(h - 1, y * 2 + oy);
          const i = (sy * w + sx) * 4;
          acc[0] += src[i]; acc[1] += src[i + 1]; acc[2] += src[i + 2]; acc[3] += src[i + 3];
          n++;
        }
      }
      const o = (y * nw + x) * 4;
      out[o] = acc[0] / n; out[o + 1] = acc[1] / n; out[o + 2] = acc[2] / n; out[o + 3] = acc[3] / n;
    }
  }
  return { rgba: out, width: nw, height: nh };
}

function isolateChannels(src, channels, normal) {
  const out = new Uint8ClampedArray(src.length);
  const showR = channels.r;
  const showG = channels.g;
  const showB = channels.b;
  const showA = channels.a;
  const anyRgb = showR || showG || showB;
  const solo = [showR, showG, showB, showA].filter(Boolean).length === 1;
  for (let i = 0; i < src.length; i += 4) {
    let r = src[i];
    let g = src[i + 1];
    let b = src[i + 2];
    let a = src[i + 3];
    if (normal) {
      const nx = (r / 255) * 2 - 1;
      const ny = (g / 255) * 2 - 1;
      const nz = Math.sqrt(Math.max(0, 1 - nx * nx - ny * ny));
      r = (nx * 0.5 + 0.5) * 255;
      g = (ny * 0.5 + 0.5) * 255;
      b = (nz * 0.5 + 0.5) * 255;
      a = 255;
    }
    if (solo && showA && !normal) {
      out[i] = out[i + 1] = out[i + 2] = a;
      out[i + 3] = 255;
      continue;
    }
    if (solo && showR) { out[i] = out[i + 1] = out[i + 2] = r; out[i + 3] = 255; continue; }
    if (solo && showG) { out[i] = out[i + 1] = out[i + 2] = g; out[i + 3] = 255; continue; }
    if (solo && showB) { out[i] = out[i + 1] = out[i + 2] = b; out[i + 3] = 255; continue; }
    if (!anyRgb && !showA) {
      out[i] = r; out[i + 1] = g; out[i + 2] = b; out[i + 3] = a;
      continue;
    }
    out[i] = showR ? r : 0;
    out[i + 1] = showG ? g : 0;
    out[i + 2] = showB ? b : 0;
    out[i + 3] = showA || !anyRgb ? a : 255;
  }
  return out;
}

const CSS = `
.tstp{display:grid;grid-template-columns:280px 1fr 240px;grid-template-rows:auto 1fr auto;gap:8px;height:100%;min-height:420px;background:#12141a;color:#e7e4dc;font:13px/1.4 "Segoe UI",sans-serif}
.tstp *{box-sizing:border-box}
.tstp-bar,.tstp-side,.tstp-stage,.tstp-meta,.tstp-drop{background:#1b1e27;border:1px solid #2c3140;border-radius:8px}
.tstp-bar{grid-column:1/-1;display:flex;gap:8px;align-items:center;padding:8px}
.tstp-bar input,.tstp-bar select,.tstp-drop input,.tstp-drop select{background:#0e1016;color:#e7e4dc;border:1px solid #3a4154;border-radius:4px;padding:4px 6px}
.tstp-side{overflow:auto;position:relative;min-height:0}
.tstp-row{position:absolute;left:0;right:0;height:36px;display:flex;align-items:center;gap:8px;padding:0 8px;cursor:pointer}
.tstp-row:hover,.tstp-row.on{background:#2a3144}
.tstp-ext{font-size:10px;letter-spacing:.04em;color:#9aa3b8;width:42px}
.tstp-stage{position:relative;min-height:0;overflow:hidden}
.tstp-stage canvas{width:100%;height:100%;display:block;cursor:grab}
.tstp-meta{padding:10px;overflow:auto}
.tstp-meta dt{color:#9aa3b8;font-size:11px}
.tstp-meta dd{margin:0 0 8px}
.tstp-mips{display:flex;gap:4px;flex-wrap:wrap;margin-top:8px}
.tstp-mips button,.tstp button{background:#2a3144;color:#e7e4dc;border:1px solid #3a4154;border-radius:4px;padding:3px 8px;cursor:pointer}
.tstp-mips button.on,.tstp button.on{background:#c4a574;color:#1a140c}
.tstp-drop{grid-column:1/-1;display:flex;flex-wrap:wrap;gap:8px;align-items:center;padding:8px}
.tstp-drop.hot{outline:1px dashed #c4a574}
.tstp-err{color:#ff8d7a;white-space:pre-wrap;flex:1 1 100%}
.tstp-ch{display:flex;gap:4px}
`;

export class TextureStudioPanel {
  /**
   * @param {HTMLElement} root
   * @param {{entries?:object[], bridge?:object}} [options]
   * bridge.loadBytes(entry) -> ArrayBuffer
   * bridge.loadMip(entry, mip) -> ArrayBuffer VIMG1
   * bridge.encodeDgtex(request) -> PushResultDto {ok, written, skipped, errors}
   *   request: {format, pool, key, templateId, width, height, png:Uint8Array}
   */
  constructor(root, options = {}) {
    this.root = root;
    this.bridge = options.bridge || {};
    this.entries = [];
    this.query = "";
    this.format = "all";
    this.channels = { r: true, g: true, b: true, a: true };
    this.normal = false;
    this.zoom = 1;
    this.panX = 0;
    this.panY = 0;
    this.image = null;
    this.mip = 0;
    this.selected = null;
    this.pngFile = null;
    this._drag = null;
    this.setEntries(options.entries || []);
  }

  setEntries(entries) {
    this.entries = (entries || []).filter((e) => GALLERY_EXTS.has(extOf(e.name || e.path)));
    this.render();
  }

  filtered() {
    const q = this.query.trim().toLowerCase();
    return this.entries.filter((e) => {
      const ext = extOf(e.name || e.path);
      if (this.format !== "all" && ext !== this.format) return false;
      if (!q) return true;
      return `${e.name || ""} ${e.path || ""}`.toLowerCase().includes(q);
    });
  }

  render() {
    if (!this.root) return;
    if (!document.getElementById("tstp-css")) {
      const style = document.createElement("style");
      style.id = "tstp-css";
      style.textContent = CSS;
      document.head.appendChild(style);
    }
    this.root.innerHTML = "";
    const wrap = document.createElement("div");
    wrap.className = "tstp";
    wrap.innerHTML = `
      <div class="tstp-bar">
        <input data-search placeholder="search textures" />
        <select data-format>
          <option value="all">all</option>
          <option value="ttpf">.ttpf</option>
          <option value="dgtex">.dgtex</option>
          <option value="png">.png</option>
        </select>
        <div class="tstp-ch" data-ch></div>
        <button type="button" data-normal>Normal</button>
      </div>
      <div class="tstp-side" data-side></div>
      <div class="tstp-stage"><canvas data-stage></canvas></div>
      <div class="tstp-meta" data-meta></div>
      <div class="tstp-drop" data-drop>
        <strong>PNG → .dgtex</strong>
        <select data-bc>
          <option>bc7</option><option>bc1</option><option>bc3</option><option>bc5</option>
        </select>
        <input data-pool placeholder="pool  data\\ttdb\\props\\ttdb_props_1_3.ttpf" size="42" />
        <input data-key placeholder="key (hex or decimal)" />
        <input data-template placeholder="template id" />
        <button type="button" data-filebtn>choose PNG</button>
        <input data-file type="file" accept="image/png,.png" hidden />
        <button type="button" data-push>convert & push</button>
        <div class="tstp-err" data-err></div>
      </div>`;
    this.root.appendChild(wrap);
    this.els = {
      search: wrap.querySelector("[data-search]"),
      format: wrap.querySelector("[data-format]"),
      ch: wrap.querySelector("[data-ch]"),
      normal: wrap.querySelector("[data-normal]"),
      side: wrap.querySelector("[data-side]"),
      canvas: wrap.querySelector("[data-stage]"),
      meta: wrap.querySelector("[data-meta]"),
      drop: wrap.querySelector("[data-drop]"),
      bc: wrap.querySelector("[data-bc]"),
      pool: wrap.querySelector("[data-pool]"),
      key: wrap.querySelector("[data-key]"),
      template: wrap.querySelector("[data-template]"),
      file: wrap.querySelector("[data-file]"),
      err: wrap.querySelector("[data-err]"),
    };
    this.els.format.value = this.format;
    this.els.search.value = this.query;
    for (const id of ["r", "g", "b", "a"]) {
      const b = document.createElement("button");
      b.type = "button";
      b.textContent = id.toUpperCase();
      b.classList.toggle("on", this.channels[id]);
      b.addEventListener("click", () => {
        this.channels[id] = !this.channels[id];
        b.classList.toggle("on", this.channels[id]);
        this.paint();
      });
      this.els.ch.appendChild(b);
    }
    this.els.normal.classList.toggle("on", this.normal);
    this.els.normal.addEventListener("click", () => {
      this.normal = !this.normal;
      this.els.normal.classList.toggle("on", this.normal);
      this.paint();
    });
    this.els.search.addEventListener("input", () => {
      this.query = this.els.search.value;
      this.paintList();
    });
    this.els.format.addEventListener("change", () => {
      this.format = this.els.format.value;
      this.paintList();
    });
    this.els.side.addEventListener("scroll", () => this.paintList());
    const c = this.els.canvas;
    c.addEventListener("wheel", (ev) => {
      ev.preventDefault();
      const prev = this.zoom;
      this.zoom = Math.min(32, Math.max(0.05, this.zoom * (ev.deltaY < 0 ? 1.1 : 0.9)));
      const rect = c.getBoundingClientRect();
      const x = ev.clientX - rect.left;
      const y = ev.clientY - rect.top;
      this.panX = x - ((x - this.panX) * this.zoom) / prev;
      this.panY = y - ((y - this.panY) * this.zoom) / prev;
      this.paint();
    }, { passive: false });
    c.addEventListener("pointerdown", (ev) => {
      this._drag = { x: ev.clientX, y: ev.clientY, panX: this.panX, panY: this.panY };
      c.setPointerCapture(ev.pointerId);
    });
    c.addEventListener("pointermove", (ev) => {
      if (!this._drag) return;
      this.panX = this._drag.panX + (ev.clientX - this._drag.x);
      this.panY = this._drag.panY + (ev.clientY - this._drag.y);
      this.paint();
    });
    c.addEventListener("pointerup", () => { this._drag = null; });
    this.els.drop.addEventListener("dragover", (ev) => { ev.preventDefault(); this.els.drop.classList.add("hot"); });
    this.els.drop.addEventListener("dragleave", () => this.els.drop.classList.remove("hot"));
    this.els.drop.addEventListener("drop", (ev) => {
      ev.preventDefault();
      this.els.drop.classList.remove("hot");
      const file = ev.dataTransfer?.files?.[0];
      if (file) this.pngFile = file;
      this.els.err.textContent = file ? file.name : "";
    });
    wrap.querySelector("[data-filebtn]").addEventListener("click", () => this.els.file.click());
    this.els.file.addEventListener("change", () => {
      this.pngFile = this.els.file.files?.[0] || null;
      this.els.err.textContent = this.pngFile ? this.pngFile.name : "";
    });
    wrap.querySelector("[data-push]").addEventListener("click", () => this.convertAndPush());
    this.paintList();
    this.paintMeta();
    this.paint();
  }

  paintList() {
    const side = this.els?.side;
    if (!side) return;
    const items = this.filtered();
    const rowH = 36;
    const total = items.length * rowH;
    let spacer = side.querySelector("[data-spacer]");
    if (!spacer) {
      side.innerHTML = "";
      spacer = document.createElement("div");
      spacer.dataset.spacer = "1";
      side.appendChild(spacer);
    }
    spacer.style.height = `${total}px`;
    const viewTop = side.scrollTop;
    const viewH = side.clientHeight || 400;
    const start = Math.max(0, Math.floor(viewTop / rowH) - 2);
    const end = Math.min(items.length, Math.ceil((viewTop + viewH) / rowH) + 2);
    for (const node of [...side.querySelectorAll(".tstp-row")]) node.remove();
    for (let i = start; i < end; i++) {
      const e = items[i];
      const row = document.createElement("div");
      row.className = "tstp-row" + (e === this.selected ? " on" : "");
      row.style.top = `${i * rowH}px`;
      const ext = extOf(e.name || e.path);
      row.innerHTML = `<span class="tstp-ext">.${ext}</span><span></span>`;
      row.lastChild.textContent = e.name || e.path || "";
      row.addEventListener("click", () => this.select(e));
      side.appendChild(row);
    }
  }

  async select(entry) {
    this.selected = entry;
    this.zoom = 1;
    this.panX = 0;
    this.panY = 0;
    this.image = null;
    this.mip = 0;
    this.paintList();
    this.paintMeta();
    try {
      let buf = entry.vimg || entry.bytes;
      if (!buf && this.bridge.loadBytes) buf = await this.bridge.loadBytes(entry);
      if (buf) {
        const bytes = buf instanceof Uint8Array ? buf : new Uint8Array(buf);
        if (bytes[0] === 0x56) this.image = parseVimg1(bytes);
        else if (extOf(entry.name) === "png" || bytes[0] === 0x89) await this.decodePngBytes(bytes);
      } else if (entry.rgba && entry.width && entry.height) {
        this.image = {
          name: entry.name || "",
          width: entry.width,
          height: entry.height,
          mip: entry.mip || 0,
          mipCount: entry.mipCount || entry.mip_count || 1,
          codec: entry.codec || "rgba8",
          fallback: entry.fallback || "",
          rgba: entry.rgba,
        };
      }
      this.mip = this.image?.mip || 0;
    } catch (err) {
      this.els.err.textContent = err.message || String(err);
    }
    this.paintMeta();
    this.paint();
  }

  async decodePngBytes(bytes) {
    const blob = new Blob([bytes], { type: "image/png" });
    const bmp = await createImageBitmap(blob);
    const canvas = document.createElement("canvas");
    canvas.width = bmp.width;
    canvas.height = bmp.height;
    const ctx = canvas.getContext("2d", { willReadFrequently: true });
    ctx.drawImage(bmp, 0, 0);
    const data = ctx.getImageData(0, 0, bmp.width, bmp.height).data;
    this.image = {
      name: this.selected?.name || "png",
      width: bmp.width,
      height: bmp.height,
      mip: 0,
      mipCount: 1,
      codec: "rgba8",
      fallback: "",
      rgba: new Uint8Array(data.buffer.slice(0)),
    };
  }

  levels() {
    if (!this.image || this.image.codec !== "rgba8") return this.image ? [this.image] : [];
    const levels = [{ ...this.image }];
    let cur = this.image;
    while (levels.length < this.image.mipCount && (cur.width > 1 || cur.height > 1)) {
      const next = boxDown(cur.rgba, cur.width, cur.height);
      cur = { ...cur, ...next, mip: levels.length };
      levels.push(cur);
    }
    return levels;
  }

  async selectMip(index) {
    this.mip = index;
    if (this.bridge.loadMip && this.selected) {
      try {
        const buf = await this.bridge.loadMip(this.selected, index);
        if (buf) this.image = parseVimg1(buf instanceof Uint8Array ? buf : new Uint8Array(buf));
      } catch (err) {
        this.els.err.textContent = err.message || String(err);
      }
    }
    this.paintMeta();
    this.paint();
  }

  paintMeta() {
    const meta = this.els?.meta;
    if (!meta) return;
    const img = this.image;
    const e = this.selected || {};
    const key = e.key ?? e.joaat;
    const templateId = e.templateId ?? e.template ?? img?.fallback ?? "—";
    meta.innerHTML = "";
    const dl = document.createElement("dl");
    const rows = [
      ["name", img?.name || e.name || "—"],
      ["dimensions", img ? `${img.width} × ${img.height}` : "—"],
      ["codec", img?.codec || "—"],
      ["mip count", img ? String(img.mipCount) : "—"],
      ["key hash", hex64(key)],
      ["template id", String(templateId)],
    ];
    for (const [k, v] of rows) {
      const dt = document.createElement("dt");
      dt.textContent = k;
      const dd = document.createElement("dd");
      dd.textContent = v;
      dl.append(dt, dd);
    }
    meta.appendChild(dl);
    const mips = document.createElement("div");
    mips.className = "tstp-mips";
    const count = img?.mipCount || 0;
    for (let i = 0; i < count; i++) {
      const b = document.createElement("button");
      b.type = "button";
      b.textContent = `m${i}`;
      b.classList.toggle("on", i === this.mip);
      b.addEventListener("click", () => this.selectMip(i));
      mips.appendChild(b);
    }
    meta.appendChild(mips);
  }

  paint() {
    const canvas = this.els?.canvas;
    if (!canvas) return;
    const rect = canvas.getBoundingClientRect();
    const dpr = window.devicePixelRatio || 1;
    const w = Math.max(1, Math.floor(rect.width * dpr) || 640);
    const h = Math.max(1, Math.floor(rect.height * dpr) || 360);
    if (canvas.width !== w || canvas.height !== h) {
      canvas.width = w;
      canvas.height = h;
    }
    const ctx = canvas.getContext?.("2d");
    if (!ctx) return;
    const cell = 8 * dpr;
    for (let y = 0; y < h; y += cell) {
      for (let x = 0; x < w; x += cell) {
        ctx.fillStyle = ((x / cell + y / cell) & 1) ? "#2a2a2a" : "#1a1a1a";
        ctx.fillRect(x, y, cell, cell);
      }
    }
    const levels = this.levels();
    const level = levels[Math.min(this.mip, levels.length - 1)];
    if (!level || level.codec !== "rgba8") return;
    const pixels = isolateChannels(level.rgba, this.channels, this.normal);
    const off = document.createElement("canvas");
    off.width = level.width;
    off.height = level.height;
    const octx = off.getContext("2d");
    const imageData = new ImageData(new Uint8ClampedArray(pixels), level.width, level.height);
    octx.putImageData(imageData, 0, 0);
    ctx.imageSmoothingEnabled = this.zoom < 2;
    ctx.setTransform(this.zoom * dpr, 0, 0, this.zoom * dpr, this.panX * dpr, this.panY * dpr);
    ctx.drawImage(off, 0, 0);
    ctx.setTransform(1, 0, 0, 1, 0, 0);
  }

  async convertAndPush() {
    const errEl = this.els.err;
    errEl.textContent = "";
    try {
      const format = this.els.bc.value;
      if (!BC_FORMATS.includes(format)) throw new Error(`unsupported codec ${format}`);
      const pool = this.els.pool.value.trim().replaceAll("/", "\\");
      if (!validPoolRel(pool)) throw new Error(`bad pool path '${pool}'`);
      const key = parseKey(this.els.key.value);
      const templateId = this.els.template.value.trim();
      if (!templateId) throw new Error("template id is required");
      if (!this.pngFile) throw new Error("drop or choose a PNG first");
      const png = new Uint8Array(await this.pngFile.arrayBuffer());
      if (png.length < 8 || png[0] !== 0x89 || png[1] !== 0x50) throw new Error("file is not a PNG");
      const blob = new Blob([png], { type: "image/png" });
      const bmp = await createImageBitmap(blob);
      if (bmp.width % 4 || bmp.height % 4) {
        throw new Error(`BC blocks need width and height divisible by 4 (got ${bmp.width}×${bmp.height})`);
      }
      const request = {
        format,
        pool,
        key: `0x${key.toString(16).padStart(16, "0")}`,
        templateId,
        width: bmp.width,
        height: bmp.height,
        png,
        name: this.pngFile.name,
      };
      if (typeof this.bridge.encodeDgtex !== "function") {
        throw new Error("No dgtex encoder is connected. BC encode runs in vise-studio, not in the page.");
      }
      const result = await this.bridge.encodeDgtex(request);
      const errors = result?.errors || [];
      if (!result || result.ok === false || errors.length) {
        throw new Error(errors.join("\n") || "encoder failed");
      }
      const written = (result.written || []).join(", ") || "(encoder returned ok)";
      errEl.style.color = "#b7d7a8";
      errEl.textContent = `pushed ${written}`;
    } catch (err) {
      errEl.style.color = "#ff8d7a";
      errEl.textContent = err?.message || String(err);
    }
  }
}
