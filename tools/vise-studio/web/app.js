import { ExplorerPanel } from "./explorer.js";
import { StudioViewport } from "./viewport.js";
import { TransformGizmo } from "./gizmos.js";
import { InspectorPanel } from "./inspector.js";
import { CommandPalette } from "./command_palette.js";
import { TextureStudioPanel } from "./textures.js";
import { AnimationStudioPanel } from "./timeline.js";
import { WorldTuningPanel } from "./world_tuning.js";
import { joaat32 } from "./command_palette.js";

const MODES = {
  1: "Explorer & Archive",
  2: "Model / Vehicle / Prop",
  3: "Texture & Material",
  4: "Animation & Rig",
  5: "World / Map & Tuning",
};

const tauriInvoke = window.__TAURI__?.core?.invoke || window.__TAURI__?.invoke || null;

function log(line) {
  const el = document.getElementById("console-log");
  if (!el) return;
  const row = document.createElement("div");
  row.textContent = line;
  el.appendChild(row);
  el.scrollTop = el.scrollHeight;
}

async function invoke(cmd, args) {
  if (tauriInvoke) {
    return tauriInvoke(cmd, args || {});
  }
  return previewFallback(cmd, args || {});
}

function previewFallback(cmd, args) {
  if (cmd === "studio_bootstrap") {
    return {
      name: "VISE Studio",
      version: "0.1.0",
      gameBuild: "1.0.2.1",
      runners: [],
      project: { name: "Browser preview", root: "", packages: [] },
      scene: { name: "root", transform: { translation: [0, 0, 0], rotation: [0, 0, 0, 1], scale: [1, 1, 1] }, children: [] },
      calibration: ["cube", "pillar", "vehicle_proxy"],
    };
  }
  if (cmd === "detect_runners") return [];
  if (cmd === "hash_lookup") {
    const q = args.query || "";
    return { query: q, joaat32: joaat32(q), joaatHex: "0x" + joaat32(q).toString(16).padStart(8, "0"), hash64: "0", murmur3: "0", matches: [] };
  }
  if (cmd === "devbridge_health") return { reachable: false, detail: "browser preview" };
  if (cmd === "load_mesh_vmesh1") return null;
  log("preview: " + cmd);
  return null;
}

const undo = [];
const redo = [];

function pushUndo(label) {
  undo.push(label);
  if (undo.length > 200) undo.shift();
  redo.length = 0;
}

const app = {
  mode: 1,
  entries: [],
  selected: null,
  runner: "",
};

function setMode(mode) {
  app.mode = mode;
  document.querySelectorAll(".mode").forEach((btn) => {
    btn.classList.toggle("is-active", Number(btn.dataset.mode) === mode);
  });
  const stage = document.getElementById("mode-stage");
  const canvas = document.getElementById("gl");
  const showStage = mode >= 3;
  stage.style.display = showStage ? "block" : "none";
  canvas.style.visibility = showStage ? "hidden" : "visible";
  stage.replaceChildren();
  if (mode === 3) {
    const textures = new TextureStudioPanel(stage, {
      entries: app.entries,
      bridge: {
        loadBytes: async (entry) => invoke("inspect_asset", { path: entry.path }),
        loadMip: async (entry) => invoke("load_texture_vimg1", { path: entry.path }),
        encodeDgtex: async (req) => invoke("encode_dgtex", {
          rgba: req.png ? null : Array.from(req.rgba || []),
          png: req.png ? Array.from(req.png) : null,
          width: req.width,
          height: req.height,
          format: req.format,
          poolRel: req.pool || "data\\ttdb\\ui\\ttdb_ui.ttpf",
          key: Number(req.key || 0),
        }),
      },
    });
    app.textures = textures;
  } else if (mode === 4) {
    const anim = new AnimationStudioPanel(stage, {
      bridge: {
        health: () => invoke("devbridge_health", { target: null }),
        eval: (code) => invoke("devbridge_eval", { args: { code } }),
        pushPose: (pose) => {
          const bone = pose[0] || { boneId: 0, pitch: 0, yaw: 0, roll: 0 };
          return invoke("send_fk_pose", { args: { boneId: Number(bone.boneId) || 0, pitch: bone.pitch, yaw: bone.yaw, roll: bone.roll, eval: false } });
        },
      },
    });
    anim.mount();
    app.anim = anim;
  } else if (mode === 5) {
    const world = new WorldTuningPanel(stage, {
      invoke: (cmd, args) => invoke(cmd, args),
      onLog: log,
    });
    world.mount();
    app.world = world;
  }
  log("mode " + mode + " " + MODES[mode]);
}

function setGizmo(mode) {
  app.gizmo.setMode(mode);
  document.querySelectorAll("[data-gizmo]").forEach((btn) => {
    btn.classList.toggle("is-on", btn.dataset.gizmo === mode);
  });
}

function bindResize(gutter, pane, edge) {
  gutter.addEventListener("pointerdown", (ev) => {
    gutter.setPointerCapture(ev.pointerId);
    gutter.classList.add("is-drag");
    const startX = ev.clientX;
    const start = pane.getBoundingClientRect().width;
    function move(e) {
      const dx = e.clientX - startX;
      const next = Math.max(200, Math.min(560, edge === "left" ? start + dx : start - dx));
      pane.style.width = next + "px";
      pane.style.flexBasis = next + "px";
    }
    function up() {
      gutter.classList.remove("is-drag");
      gutter.removeEventListener("pointermove", move);
      gutter.removeEventListener("pointerup", up);
    }
    gutter.addEventListener("pointermove", move);
    gutter.addEventListener("pointerup", up);
  });
}

async function refreshBridge() {
  const health = await invoke("devbridge_health", { target: null });
  const dot = document.getElementById("bridge-dot");
  const live = !!(health && health.reachable);
  dot.style.color = live ? "var(--ok)" : "var(--fg-dim)";
  document.getElementById("bridge-status").title = health?.detail || (live ? health.version || "live" : "offline");
}

async function pushLive() {
  if (!app.selected) {
    log("Push Live: nothing selected");
    return;
  }
  if (!app.runner) {
    log("Push Live: pick a runner folder first");
    return;
  }
  const rel = app.selected.path || "";
  if (/\.rpf($|\/)/i.test(rel)) {
    log("Push Live refused: .rpf");
    return;
  }
  try {
    const result = await invoke("push_live", {
      args: { runnerRoot: app.runner, relTarget: rel, bytes: [], liveLoaded: false },
    });
    log("push " + JSON.stringify(result));
    pushUndo("push " + rel);
  } catch (err) {
    log("push failed: " + err);
  }
}

async function boot() {
  const dock = document.getElementById("dock-body");
  dock.innerHTML = '<pre id="console-log" style="margin:0;font-family:var(--font-mono);white-space:pre-wrap"></pre><pre id="meta-tree" hidden style="margin:0;white-space:pre-wrap"></pre>';

  const canvas = document.getElementById("gl");
  const viewport = new StudioViewport(canvas, {
    demo: true,
    onHud: (hud) => {
      document.getElementById("hud").textContent = [
        hud.mode,
        hud.shading,
        hud.triangles + " tris",
        Math.round(hud.fps) + " fps",
      ].join(" · ");
    },
    onPick: (id) => {
      if (!id) return;
      const trs = viewport.getTransform(id);
      app.inspector.setModel({
        identity: { name: id, ext: "vmesh", joaat: joaat32(String(id)) },
        transform: trs ? { translation: trs.position, rotation: trs.rotation, scale: trs.scale } : undefined,
      });
    },
  });
  app.viewport = viewport;
  app.gizmo = new TransformGizmo(viewport, {
    onCommit: () => pushUndo("transform"),
  });

  app.explorer = new ExplorerPanel(document.getElementById("explorer"), {
    onSelect: async (entries, primary) => {
      app.selected = primary;
      if (!primary) return;
      app.inspector.setModel({
        identity: {
          name: primary.name,
          ext: (primary.name || "").split(".").pop(),
          joaat: primary.joaat,
          sourcePath: primary.path,
        },
        streaming: { state: primary.conflict === "conflict" ? "skipped_loaded" : "not_mounted" },
      });
      if (tauriInvoke && primary.path && /\.(obj|glb|zdr|zdd)$/i.test(primary.name || "")) {
        try {
          const bytes = await invoke("load_mesh_vmesh1", { req: { path: primary.path } });
          if (bytes) viewport.addMesh(primary.path, new Uint8Array(bytes).buffer);
        } catch (err) {
          log(String(err));
        }
      }
    },
  });

  app.inspector = new InspectorPanel(document.getElementById("inspector"), {
    onPushLive: () => pushLive(),
    onTransform: (dto) => {
      const id = viewport.selectedId;
      if (!id) return;
      viewport.setTransform(id, { position: dto.translation, rotation: dto.rotation, scale: dto.scale });
      pushUndo("inspector transform");
    },
    onOpenMeta: () => document.querySelector('[data-dock="meta"]').click(),
    onBlenderExport: async () => {
      try {
        const glb = await invoke("export_glb", { req: { kind: "cube" } });
        log("export glb " + (glb ? glb.length : "preview") + " bytes");
      } catch (err) {
        log(String(err));
      }
    },
  });

  new CommandPalette({
    getAssets: () => app.entries,
    onCommand: (cmd) => {
      if (cmd.id.startsWith("mode-")) setMode(Number(cmd.id.slice(5)));
      if (cmd.id === "push-live") pushLive();
      if (cmd.id === "toggle-wireframe") viewport.setDebugFlag("wireframe", !viewport.wireframe);
      if (cmd.id === "toggle-grid") log("grid stays on in the calibration viewport");
      if (cmd.id === "export-glb") document.querySelector(".vs-inspector")?.dispatchEvent(new Event("vise-export"));
      if (cmd.id === "reload-devbridge") invoke("devbridge_reload", { target: null }).then((r) => log("reload " + r)).catch((err) => log(String(err)));
    },
    onAsset: (asset) => app.explorer.setEntries(app.entries.concat([asset])),
  });

  document.querySelectorAll(".mode").forEach((btn) => {
    btn.addEventListener("click", () => setMode(Number(btn.dataset.mode)));
  });
  document.querySelectorAll("[data-gizmo]").forEach((btn) => {
    btn.addEventListener("click", () => setGizmo(btn.dataset.gizmo));
  });
  document.getElementById("frame-btn").addEventListener("click", () => viewport.frameSelection());
  document.getElementById("wire-btn").addEventListener("click", () => {
    viewport.wireframe = !viewport.wireframe;
    viewport.setDebugFlag("wireframe", viewport.wireframe);
  });
  document.getElementById("push-live").addEventListener("click", () => pushLive());
  document.getElementById("theme-toggle").addEventListener("click", () => {
    const html = document.documentElement;
    const next = html.dataset.theme === "midnight" ? "vice-dusk" : "midnight";
    html.dataset.theme = next;
    document.getElementById("theme-toggle").textContent = next === "midnight" ? "Vice Dusk" : "Midnight";
  });
  document.getElementById("dock-collapse").addEventListener("click", () => {
    const dockEl = document.getElementById("dock");
    dockEl.classList.toggle("is-collapsed");
    document.getElementById("dock-collapse").textContent = dockEl.classList.contains("is-collapsed") ? "Show" : "Hide";
  });
  document.querySelectorAll("[data-dock]").forEach((tab) => {
    tab.addEventListener("click", () => {
      document.querySelectorAll(".dock-tab").forEach((t) => t.classList.remove("is-active"));
      tab.classList.add("is-active");
      const which = tab.dataset.dock;
      document.getElementById("console-log").hidden = which !== "console";
      document.getElementById("meta-tree").hidden = which !== "meta";
    });
  });

  bindResize(document.getElementById("gutter-left"), document.getElementById("explorer"), "left");
  bindResize(document.getElementById("gutter-right"), document.getElementById("inspector"), "right");

  document.addEventListener("keydown", (ev) => {
    if (ev.target && /INPUT|TEXTAREA|SELECT/.test(ev.target.tagName)) return;
    if (ev.ctrlKey && ev.key === "Enter") {
      ev.preventDefault();
      pushLive();
    } else if (ev.ctrlKey && !ev.shiftKey && ev.key.toLowerCase() === "z") {
      ev.preventDefault();
      const item = undo.pop();
      if (item) {
        redo.push(item);
        log("undo " + item);
      }
    } else if (ev.ctrlKey && (ev.key.toLowerCase() === "y" || (ev.shiftKey && ev.key.toLowerCase() === "z"))) {
      ev.preventDefault();
      const item = redo.pop();
      if (item) {
        undo.push(item);
        log("redo " + item);
      }
    } else if (!ev.ctrlKey && !ev.altKey && ev.key.toLowerCase() === "f") {
      viewport.frameSelection();
    } else if (ev.key >= "1" && ev.key <= "5" && !ev.altKey && !ev.__viseGizmo) {
      setMode(Number(ev.key));
    } else if (ev.key === "F5") {
      ev.preventDefault();
      refreshBridge();
      log("DevBridge poll");
    } else if (!ev.ctrlKey && !ev.__viseGizmo && ev.code === "KeyW") setGizmo("translate");
    else if (!ev.ctrlKey && !ev.__viseGizmo && ev.code === "KeyE") setGizmo("rotate");
    else if (!ev.ctrlKey && !ev.__viseGizmo && ev.code === "KeyR") setGizmo("scale");
  });

  document.getElementById("runner-select").addEventListener("change", (ev) => {
    app.runner = ev.target.value;
    if (!app.runner) return;
    invoke("browse_folder", { path: app.runner }).then((entries) => {
      app.entries = entries || [];
      app.explorer.setEntries(app.entries);
      log("scanned " + app.entries.length + " assets");
    }).catch((err) => log(String(err)));
  });

  let bootInfo = null;
  try {
    bootInfo = await invoke("studio_bootstrap");
  } catch (err) {
    log(String(err));
  }
  if (bootInfo) {
    document.getElementById("project-chip").textContent = bootInfo.project?.name || "Untitled";
    document.getElementById("build-badge").textContent = bootInfo.gameBuild || "1.0.2.1";
    const select = document.getElementById("runner-select");
    select.innerHTML = '<option value="">No runner</option>';
    for (const runner of bootInfo.runners || []) {
      const opt = document.createElement("option");
      opt.value = runner.path;
      opt.textContent = runner.runnerId + " " + runner.version;
      select.appendChild(opt);
    }
    log((tauriInvoke ? "desktop" : "browser preview") + " · " + bootInfo.name + " " + bootInfo.version);
  }
  await refreshBridge();
  if (viewport.selectedId == null) viewport.select("__demo");
}

boot();
