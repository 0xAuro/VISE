/**
 * Animation studio: bone tree, .zcd scrubber, MoVE v19 graph, live FK.
 * DTOs match vise-studio-api camelCase: ClipSummary, MrfGraph, DevBridgeHealthDto.
 */

const CSS = `
.ansp{display:grid;grid-template-columns:240px 1fr 220px;grid-template-rows:1fr 200px;gap:8px;height:100%;min-height:480px;background:#12141a;color:#e7e4dc;font:13px/1.4 "Segoe UI",sans-serif}
.ansp *{box-sizing:border-box}
.ansp-bones,.ansp-graph,.ansp-pose,.ansp-time{background:#1b1e27;border:1px solid #2c3140;border-radius:8px;min-height:0}
.ansp-bones,.ansp-pose{overflow:auto;padding:8px}
.ansp-graph{position:relative}
.ansp-graph canvas{width:100%;height:100%;display:block}
.ansp-time{grid-column:1/-1;display:grid;grid-template-rows:auto auto 1fr;padding:8px;gap:6px}
.ansp input,.ansp button{background:#0e1016;color:#e7e4dc;border:1px solid #3a4154;border-radius:4px;padding:3px 6px}
.ansp button.on{background:#c4a574;color:#1a140c}
.ansp-bone{padding:2px 4px;cursor:pointer;border-radius:4px}
.ansp-bone.on,.ansp-bone:hover{background:#2a3144}
.ansp-clip{display:flex;justify-content:space-between;gap:8px;padding:3px 4px;cursor:pointer;border-radius:4px}
.ansp-clip.on{background:#2a3144}
.ansp-row{display:flex;gap:8px;align-items:center}
.ansp-lanes{overflow:auto;font-family:ui-monospace,monospace;font-size:11px}
.ansp-lane{display:grid;grid-template-columns:140px 1fr;gap:6px;align-items:center;height:18px}
.ansp-lane i{display:block;height:8px;background:#c4a574;border-radius:4px;opacity:.85}
.ansp-status.live{color:#b7d7a8}
.ansp-status.file{color:#e0b15a}
.ansp-status.bad{color:#ff8d7a}
`;

function luaString(text) {
  return `"${String(text).replaceAll("\\", "\\\\").replaceAll("\"", "\\\"").replaceAll("\n", "\\n")}"`;
}

function buildTransitionLuau(stateName, clip) {
  const key = luaString(stateName);
  const lines = [
    "local ok_ped, ped = pcall(vise.native.call, \"PLAYER::PLAYER_PED_ID\", \"->h\")",
    "if not ok_ped or ped == nil then",
    "    return { ok = false, error = \"no player ped\" }",
    "end",
    "local board = vise.anim.graph",
    `local moved = board.request_transition(ped, ${key}, true)`,
  ];
  if (clip?.dict && clip?.clip) {
    const loop = clip.loop ? "true" : "false";
    lines.push(
      `local ok_play, result = pcall(vise.anim.play, ped, ${luaString(clip.dict)}, ${luaString(clip.clip)}, { blend_in = 0.2, blend_out = 0.2, rate = 1, loop = ${loop}, upper_body = false, secondary = false })`,
      "local play_status = nil",
      "if ok_play and type(result) == \"table\" then play_status = result.status end",
      "return { ok = true, transition = moved == true, play_status = play_status }",
    );
  } else {
    lines.push("return { ok = true, transition = moved == true, play_status = nil }");
  }
  return lines.join("\n");
}

function flattenBones(nodes, depth = 0, out = []) {
  for (const node of nodes || []) {
    out.push({ node, depth });
    flattenBones(node.children || [], depth + 1, out);
  }
  return out;
}

function layoutGraph(graph) {
  const nodes = (graph?.nodes || []).map((n, i) => ({
    ...n,
    x: n.x ?? 80 + (i % 4) * 160,
    y: n.y ?? 50 + Math.floor(i / 4) * 110,
  }));
  const byId = new Map(nodes.map((n) => [n.id, n]));
  return { nodes, byId, edges: graph?.edges || [] };
}

export class AnimationStudioPanel {
  /**
   * @param {HTMLElement} root
   * @param {{
   *   bones?: object[],
   *   clips?: object[],
   *   graph?: {name:string,nodes:object[],edges:object[]},
   *   bridge?: {
   *     eval?: (code:string, timeoutMs?:number) => Promise<object>,
   *     health?: () => Promise<{reachable:boolean,version?:string,latencyMs?:number,detail?:string}>,
   *     pushPose?: (pose:{boneId:string,pitch:number,yaw:number,roll:number}[]) => Promise<object>,
   *   }
   * }} [options]
   * Clip rows follow ClipSummary: {name, duration, frameCount, boneCount, additive, tracks?:[{boneId, channel}]}.
   * Graph follows MrfGraph: nodes {id, kind, label}, edges {from, to, label?}.
   */
  constructor(root, options = {}) {
    this.root = root;
    this.bridge = options.bridge || {};
    this.bones = options.bones || [];
    this.clips = options.clips || [];
    this.graph = options.graph || { name: "", nodes: [], edges: [] };
    this.boneQuery = "";
    this.selectedBone = null;
    this.selectedClip = 0;
    this.time = 0;
    this.playing = false;
    this.loop = true;
    this._raf = 0;
    this._last = 0;
    this.pose = new Map();
    this.syncMode = "file only";
    this.cam = { x: 0, y: 0, z: 1 };
    this._drag = null;
    this._hover = null;
  }

  mount() {
    this.render();
    return this;
  }

  setBones(bones) { this.bones = bones || []; this.paintBones(); }
  setClips(clips) { this.clips = clips || []; this.paintClips(); this.paintLanes(); }
  setGraph(graph) { this.graph = graph || { name: "", nodes: [], edges: [] }; this.paintGraph(); }

  render() {
    if (!this.root) return;
    if (!document.getElementById("ansp-css")) {
      const style = document.createElement("style");
      style.id = "ansp-css";
      style.textContent = CSS;
      document.head.appendChild(style);
    }
    this.root.innerHTML = "";
    const wrap = document.createElement("div");
    wrap.className = "ansp";
    wrap.innerHTML = `
      <div class="ansp-bones">
        <input data-bone-q placeholder="search bones" style="width:100%;margin-bottom:6px" />
        <div data-bones></div>
      </div>
      <div class="ansp-graph"><canvas data-graph></canvas></div>
      <div class="ansp-pose">
        <div class="ansp-row"><strong>FK</strong> <span data-bone-name>—</span></div>
        <label>Pitch <input data-pitch type="range" min="-180" max="180" value="0" /></label>
        <label>Yaw <input data-yaw type="range" min="-180" max="180" value="0" /></label>
        <label>Roll <input data-roll type="range" min="-180" max="180" value="0" /></label>
        <div class="ansp-row">
          <button type="button" data-reset>reset pose</button>
        </div>
        <div class="ansp-status file" data-sync>file only</div>
      </div>
      <div class="ansp-time">
        <div class="ansp-row">
          <strong>.zcd</strong>
          <div data-clips style="display:flex;gap:4px;flex-wrap:wrap"></div>
        </div>
        <div class="ansp-row">
          <button type="button" data-play>play</button>
          <button type="button" data-loop class="on">loop</button>
          <input data-scrub type="range" min="0" max="1" step="0.001" value="0" style="flex:1" />
          <span data-readout>0.00s · f0</span>
        </div>
        <div class="ansp-lanes" data-lanes></div>
      </div>`;
    this.root.appendChild(wrap);
    this.els = {
      boneQ: wrap.querySelector("[data-bone-q]"),
      bones: wrap.querySelector("[data-bones]"),
      canvas: wrap.querySelector("[data-graph]"),
      boneName: wrap.querySelector("[data-bone-name]"),
      pitch: wrap.querySelector("[data-pitch]"),
      yaw: wrap.querySelector("[data-yaw]"),
      roll: wrap.querySelector("[data-roll]"),
      sync: wrap.querySelector("[data-sync]"),
      clips: wrap.querySelector("[data-clips]"),
      play: wrap.querySelector("[data-play]"),
      loop: wrap.querySelector("[data-loop]"),
      scrub: wrap.querySelector("[data-scrub]"),
      readout: wrap.querySelector("[data-readout]"),
      lanes: wrap.querySelector("[data-lanes]"),
    };
    this.els.boneQ.addEventListener("input", () => {
      this.boneQuery = this.els.boneQ.value;
      this.paintBones();
    });
    for (const axis of ["pitch", "yaw", "roll"]) {
      this.els[axis].addEventListener("input", () => this.onPoseInput());
    }
    wrap.querySelector("[data-reset]").addEventListener("click", () => this.resetPose());
    this.els.play.addEventListener("click", () => this.togglePlay());
    this.els.loop.addEventListener("click", () => {
      this.loop = !this.loop;
      this.els.loop.classList.toggle("on", this.loop);
    });
    this.els.scrub.addEventListener("input", () => {
      const clip = this.currentClip();
      const dur = clip?.duration || 1;
      this.time = Number(this.els.scrub.value) * dur;
      this.paintReadout();
      this.paintLanes();
    });
    this._onKey = (ev) => {
      if (ev.code !== "Space") return;
      const tag = ev.target?.tagName;
      if (tag === "INPUT" || tag === "TEXTAREA") return;
      ev.preventDefault();
      this.togglePlay();
    };
    window.addEventListener("keydown", this._onKey);
    const c = this.els.canvas;
    c.addEventListener("wheel", (ev) => {
      ev.preventDefault();
      this.cam.z = Math.min(4, Math.max(0.25, this.cam.z * (ev.deltaY < 0 ? 1.1 : 0.9)));
      this.paintGraph();
    }, { passive: false });
    c.addEventListener("pointerdown", (ev) => {
      this._drag = { x: ev.clientX, y: ev.clientY, camX: this.cam.x, camY: this.cam.y };
      c.setPointerCapture(ev.pointerId);
    });
    c.addEventListener("pointermove", (ev) => {
      if (!this._drag) {
        this._hover = this.hitNode(ev);
        return;
      }
      this.cam.x = this._drag.camX + (ev.clientX - this._drag.x);
      this.cam.y = this._drag.camY + (ev.clientY - this._drag.y);
      this.paintGraph();
    });
    c.addEventListener("pointerup", () => { this._drag = null; });
    c.addEventListener("dblclick", (ev) => {
      const node = this.hitNode(ev);
      if (node) this.previewState(node);
    });
    this.paintBones();
    this.paintClips();
    this.paintReadout();
    this.paintLanes();
    this.paintGraph();
    this.refreshHealth();
  }

  destroy() {
    window.removeEventListener("keydown", this._onKey);
    cancelAnimationFrame(this._raf);
  }

  visibleBones() {
    const q = this.boneQuery.trim().toLowerCase();
    const flat = flattenBones(this.bones);
    if (!q) return flat;
    return flat.filter(({ node }) => `${node.name || ""} ${node.id || ""}`.toLowerCase().includes(q));
  }

  paintBones() {
    const host = this.els?.bones;
    if (!host) return;
    host.innerHTML = "";
    for (const { node, depth } of this.visibleBones()) {
      const row = document.createElement("div");
      row.className = "ansp-bone" + (node === this.selectedBone ? " on" : "");
      row.style.paddingLeft = `${4 + depth * 14}px`;
      row.textContent = node.name || node.id || "bone";
      row.addEventListener("click", () => this.focusBone(node));
      host.appendChild(row);
    }
  }

  focusBone(node) {
    this.selectedBone = node;
    this.els.boneName.textContent = node.name || node.id || "bone";
    const pose = this.pose.get(node.id) || { pitch: 0, yaw: 0, roll: 0 };
    this.els.pitch.value = pose.pitch;
    this.els.yaw.value = pose.yaw;
    this.els.roll.value = pose.roll;
    this.paintBones();
  }

  currentClip() {
    return this.clips[this.selectedClip] || null;
  }

  paintClips() {
    const host = this.els?.clips;
    if (!host) return;
    host.innerHTML = "";
    this.clips.forEach((clip, index) => {
      const b = document.createElement("button");
      b.type = "button";
      b.className = index === this.selectedClip ? "on" : "";
      b.textContent = clip.name || `clip ${index}`;
      b.title = `${clip.duration ?? 0}s · ${clip.frameCount ?? 0} frames · ${clip.boneCount ?? 0} bones${clip.additive ? " · additive" : ""}`;
      b.addEventListener("click", () => {
        this.selectedClip = index;
        this.time = 0;
        this.paintClips();
        this.paintReadout();
        this.paintLanes();
      });
      host.appendChild(b);
    });
  }

  paintReadout() {
    const clip = this.currentClip();
    const dur = Math.max(0.0001, clip?.duration || 0);
    const frames = clip?.frameCount || 0;
    const frame = frames ? Math.min(frames - 1, Math.floor((this.time / dur) * frames)) : 0;
    if (this.els) {
      this.els.readout.textContent = `${this.time.toFixed(2)}s / ${dur.toFixed(2)}s · f${frame} · ${frames ? (frames / dur).toFixed(1) : "0"} fps`;
      this.els.scrub.max = "1";
      this.els.scrub.value = String(Math.min(1, this.time / dur));
    }
  }

  paintLanes() {
    const host = this.els?.lanes;
    if (!host) return;
    const clip = this.currentClip();
    host.innerHTML = "";
    const tracks = clip?.tracks || [];
    const dur = Math.max(0.0001, clip?.duration || 1);
    const t = Math.min(1, this.time / dur);
    if (!tracks.length) {
      host.textContent = clip ? "no track lanes on this clip" : "no .zcd clip";
      return;
    }
    for (const track of tracks) {
      const lane = document.createElement("div");
      lane.className = "ansp-lane";
      const label = document.createElement("span");
      label.textContent = `${track.boneId ?? track.bone ?? "?"}  ${track.channel || "trs"}`;
      const bar = document.createElement("i");
      bar.style.width = `${Math.max(2, t * 100)}%`;
      lane.append(label, bar);
      host.appendChild(lane);
    }
  }

  togglePlay() {
    this.playing = !this.playing;
    if (this.els) this.els.play.textContent = this.playing ? "pause" : "play";
    if (this.playing) {
      this._last = performance.now();
      const tick = (now) => {
        if (!this.playing) return;
        const dt = Math.min(0.05, (now - this._last) / 1000);
        this._last = now;
        const dur = this.currentClip()?.duration || 1;
        this.time += dt;
        if (this.time >= dur) {
          if (this.loop) this.time = this.time % dur;
          else { this.time = dur; this.playing = false; if (this.els) this.els.play.textContent = "play"; }
        }
        this.paintReadout();
        this.paintLanes();
        this._raf = requestAnimationFrame(tick);
      };
      this._raf = requestAnimationFrame(tick);
    }
  }

  paintGraph() {
    const canvas = this.els?.canvas;
    if (!canvas) return;
    const rect = canvas.getBoundingClientRect();
    const dpr = window.devicePixelRatio || 1;
    const w = Math.max(1, Math.floor((rect.width || 640) * dpr));
    const h = Math.max(1, Math.floor((rect.height || 360) * dpr));
    if (canvas.width !== w || canvas.height !== h) {
      canvas.width = w;
      canvas.height = h;
    }
    const ctx = canvas.getContext?.("2d");
    if (!ctx) return;
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.clearRect(0, 0, w, h);
    ctx.fillStyle = "#141821";
    ctx.fillRect(0, 0, rect.width || 640, rect.height || 360);
    const laid = layoutGraph(this.graph);
    this._laid = laid;
    ctx.save();
    ctx.translate(this.cam.x, this.cam.y);
    ctx.scale(this.cam.z, this.cam.z);
    ctx.strokeStyle = "#6d7890";
    ctx.fillStyle = "#9aa3b8";
    ctx.font = "11px Segoe UI";
    for (const edge of laid.edges) {
      const a = laid.byId.get(edge.from);
      const b = laid.byId.get(edge.to);
      if (!a || !b) continue;
      ctx.beginPath();
      ctx.moveTo(a.x + 56, a.y + 18);
      ctx.lineTo(b.x + 56, b.y + 18);
      ctx.stroke();
      if (edge.label) ctx.fillText(edge.label, (a.x + b.x) / 2 + 40, (a.y + b.y) / 2 + 14);
    }
    for (const node of laid.nodes) {
      ctx.fillStyle = node.kind === "state" ? "#2c3548" : "#243428";
      ctx.strokeStyle = "#c4a574";
      ctx.beginPath();
      ctx.roundRect(node.x, node.y, 112, 36, 6);
      ctx.fill();
      ctx.stroke();
      ctx.fillStyle = "#e7e4dc";
      ctx.fillText(node.label || node.id, node.x + 8, node.y + 22);
    }
    ctx.restore();
    ctx.fillStyle = "#9aa3b8";
    ctx.fillText(this.graph?.name ? `MoVE ${this.graph.name}` : "MoVE v19", 8, 16);
  }

  hitNode(ev) {
    const canvas = this.els.canvas;
    const rect = canvas.getBoundingClientRect();
    const x = (ev.clientX - rect.left - this.cam.x) / this.cam.z;
    const y = (ev.clientY - rect.top - this.cam.y) / this.cam.z;
    const laid = this._laid || layoutGraph(this.graph);
    for (let i = laid.nodes.length - 1; i >= 0; i--) {
      const n = laid.nodes[i];
      if (x >= n.x && x <= n.x + 112 && y >= n.y && y <= n.y + 36) return n;
    }
    return null;
  }

  async previewState(node) {
    this.setSync("pose -> game", "live");
    const clip = node.dict && node.clip ? node : null;
    const code = buildTransitionLuau(node.label || node.id, clip);
    try {
      if (typeof this.bridge.previewState === "function") {
        const result = await this.bridge.previewState(node);
        if (result && result.ok === false) throw new Error(result.error || result.detail || "preview failed");
        return;
      }
      if (typeof this.bridge.eval !== "function") {
        this.setSync("file only", "file");
        return;
      }
      const result = await this.bridge.eval(code, 2000);
      if (!result || result.ok === false) {
        throw new Error(result?.error || result?.detail || "DevBridge preview failed");
      }
      this.setSync("pose -> game", "live");
    } catch (err) {
      this.setSync(err.message || "DevBridge error", "bad");
    }
  }

  poseList() {
    const list = [];
    for (const [boneId, value] of this.pose) {
      list.push({ boneId, pitch: value.pitch, yaw: value.yaw, roll: value.roll });
    }
    return list;
  }

  async onPoseInput() {
    if (!this.selectedBone) return;
    const value = {
      pitch: Number(this.els.pitch.value),
      yaw: Number(this.els.yaw.value),
      roll: Number(this.els.roll.value),
    };
    this.pose.set(this.selectedBone.id ?? this.selectedBone.name, value);
    if (typeof this.bridge.pushPose !== "function") {
      this.setSync("file only", "file");
      return;
    }
    try {
      const result = await this.bridge.pushPose(this.poseList());
      if (result && result.ok === false) throw new Error((result.errors || []).join("\n") || "pose push failed");
      this.setSync("pose -> game", "live");
    } catch (err) {
      this.setSync(err.message || "pose push failed", "bad");
    }
  }

  async resetPose() {
    this.pose.clear();
    if (this.els) {
      this.els.pitch.value = "0";
      this.els.yaw.value = "0";
      this.els.roll.value = "0";
    }
    if (typeof this.bridge.pushPose === "function") {
      try {
        await this.bridge.pushPose([]);
        this.setSync("pose -> game", "live");
        return;
      } catch (err) {
        this.setSync(err.message || "reset failed", "bad");
        return;
      }
    }
    this.setSync("file only", "file");
  }

  setSync(text, kind) {
    this.syncMode = text;
    if (!this.els) return;
    this.els.sync.textContent = text;
    this.els.sync.className = `ansp-status ${kind}`;
  }

  async refreshHealth() {
    if (typeof this.bridge.health !== "function") return;
    try {
      const health = await this.bridge.health();
      if (health?.reachable) this.setSync("pose -> game", "live");
      else this.setSync(health?.detail || "file only", "file");
    } catch (err) {
      this.setSync(err.message || "file only", "file");
    }
  }
}
