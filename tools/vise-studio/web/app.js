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

window.addEventListener("error", (ev) => {
  log("error: " + (ev.message || "unknown") + (ev.filename ? " @ " + ev.filename + ":" + ev.lineno : ""));
});
window.addEventListener("unhandledrejection", (ev) => {
  const reason = ev.reason;
  log("unhandled: " + (reason && reason.message ? reason.message : String(reason)));
});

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
  if (!app.gizmo) return;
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

let bridgeState = "";

async function refreshBridge(forceLog) {
  const health = await invoke("devbridge_health", { target: null });
  const dot = document.getElementById("bridge-dot");
  const live = !!(health && health.reachable);
  dot.style.color = live ? "var(--ok)" : "var(--fg-dim)";
  const state = live ? ("live " + (health.version || health.detail || "ok")) : (health?.detail || "unreachable");
  document.getElementById("bridge-status").title = state;
  if (forceLog || state !== bridgeState) {
    if (forceLog || bridgeState) log("DevBridge " + state);
    bridgeState = state;
  }
}

function askFolderPath() {
  return new Promise((resolve) => {
    const scrim = document.createElement("div");
    scrim.className = "modal-scrim";
    scrim.innerHTML = '<div class="modal palette-card"><p class="kicker">Open folder</p><input class="field" placeholder="Game dir, mods, .rpf, or .glb folder" aria-label="Folder path"><div style="display:flex;gap:8px;margin-top:10px"><button type="button" class="btn btn-accent" data-ok>Open</button><button type="button" class="btn" data-cancel>Cancel</button></div></div>';
    const input = scrim.querySelector("input");
    const finish = (value) => {
      scrim.remove();
      resolve(value || "");
    };
    scrim.querySelector("[data-ok]").addEventListener("click", () => finish(input.value.trim()));
    scrim.querySelector("[data-cancel]").addEventListener("click", () => finish(""));
    scrim.addEventListener("mousedown", (ev) => {
      if (ev.target === scrim) finish("");
    });
    input.addEventListener("keydown", (ev) => {
      if (ev.key === "Enter") finish(input.value.trim());
      if (ev.key === "Escape") finish("");
    });
    document.body.appendChild(scrim);
    input.focus();
  });
}

async function chooseFolder() {
  try {
    const picked = await invoke("pick_folder");
    if (picked) return picked;
  } catch (err) {
    log(String(err));
  }
  return askFolderPath();
}

async function scanRunner(path, gameDir) {
  app.runner = path || "";
  if (!app.runner) return;
  try {
    const entries = await invoke("browse_folder", { path: app.runner, gameDir: gameDir || null });
    app.entries = entries || [];
    app.explorer.setEntries(app.entries);
    log("scanned " + app.entries.length + " assets");
  } catch (err) {
    log(String(err));
  }
}

async function openFolder() {
  const path = await chooseFolder();
  if (!path) return;
  const select = document.getElementById("runner-select");
  let opt = [...select.options].find((item) => item.value === path);
  if (!opt) {
    opt = document.createElement("option");
    opt.value = path;
    opt.textContent = path;
    select.appendChild(opt);
  }
  select.value = path;
  await scanRunner(path, opt.dataset.game || "");
}

async function showCalib(kind) {
  document.querySelectorAll("[data-calib]").forEach((btn) => {
    btn.classList.toggle("is-on", btn.dataset.calib === kind);
  });
  viewportReady();
  try {
    const bytes = await invoke("load_mesh_vmesh1", { req: { kind } });
    if (bytes && bytes.length) {
      for (const id of [...app.viewport._nodes.keys()]) {
        if (String(id).startsWith("calib")) app.viewport.remove(id);
      }
      app.viewport.addMesh("calib:" + kind, new Uint8Array(bytes).buffer);
      app.viewport.select("calib:" + kind);
      app.viewport.frameSelection();
      app.viewport.setShading("lit");
      return;
    }
  } catch (err) {
    log(String(err));
  }
  app.viewport?.showProcedural(kind);
}

function viewportReady() {
  const canvas = document.getElementById("gl");
  canvas.style.visibility = "visible";
  const stage = document.getElementById("mode-stage");
  if (app.mode >= 3) {
    stage.style.display = "none";
    app.mode = 2;
    document.querySelectorAll(".mode").forEach((btn) => {
      btn.classList.toggle("is-active", Number(btn.dataset.mode) === 2);
    });
  }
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

function showDock(which) {
  const panes = {
    console: "console-log",
    textures: "dock-textures",
    timeline: "dock-timeline",
    meta: "meta-tree",
  };
  if (which === "textures") fillDockTextures();
  if (which === "timeline") fillDockTimeline();
  for (const [key, id] of Object.entries(panes)) {
    const el = document.getElementById(id);
    if (el) el.hidden = key !== which;
  }
}

function fillDockTextures() {
  const host = document.getElementById("dock-textures");
  if (!host) return;
  const rows = (app.entries || []).filter((e) => /\.(ttpf|dgtex|png)$/i.test(e.name || e.path || ""));
  host.replaceChildren();
  const title = document.createElement("div");
  title.textContent = rows.length ? rows.length + " texture files in the open folder" : "No .ttpf / .dgtex yet. Open a runner, then use Textures mode (3) to decode into a canvas.";
  host.appendChild(title);
  for (const entry of rows.slice(0, 80)) {
    const row = document.createElement("button");
    row.type = "button";
    row.className = "dock-asset";
    row.textContent = (entry.name || entry.path) + "";
    row.addEventListener("click", () => {
      setMode(3);
      log("texture " + (entry.name || entry.path));
    });
    host.appendChild(row);
  }
}

function fillDockTimeline() {
  const host = document.getElementById("dock-timeline");
  if (!host) return;
  host.textContent = "Timeline — open Animation (4) for the bone tree, clip lanes, and FK pose. Clips in the scanned folder: " +
    (app.entries || []).filter((e) => /\.(zcd|mrf|clip)$/i.test(e.name || "")).map((e) => e.name).slice(0, 12).join(", ");
}

async function boot() {
  log("VISE Studio console ready");

  app.explorer = new ExplorerPanel(document.getElementById("explorer"), {
    onOpenFolder: () => openFolder(),
    onSelect: async (entries, primary) => {
      app.selected = primary;
      if (!primary) return;
      app.inspector?.setModel({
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
          if (bytes && app.viewport) app.viewport.addMesh(primary.path, new Uint8Array(bytes).buffer);
        } catch (err) {
          log(String(err));
        }
      }
    },
  });

  app.inspector = new InspectorPanel(document.getElementById("inspector"), {
    onPushLive: () => pushLive(),
    onTransform: (dto) => {
      const id = app.viewport?.selectedId;
      if (!id) return;
      app.viewport.setTransform(id, { position: dto.translation, rotation: dto.rotation, scale: dto.scale });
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
      if (cmd.id === "toggle-wireframe" && app.viewport) app.viewport.setDebugFlag("wireframe", !app.viewport.wireframe);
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
  document.getElementById("frame-btn").addEventListener("click", () => app.viewport?.frameSelection());
  document.getElementById("wire-btn").addEventListener("click", () => {
    if (!app.viewport) return;
    app.viewport.wireframe = !app.viewport.wireframe;
    app.viewport.setDebugFlag("wireframe", app.viewport.wireframe);
  });
  document.querySelectorAll("[data-calib]").forEach((btn) => {
    btn.addEventListener("click", () => showCalib(btn.dataset.calib));
  });
  document.getElementById("open-mesh-btn").addEventListener("click", () => {
    document.getElementById("open-mesh").click();
  });
  document.getElementById("open-mesh").addEventListener("change", async (ev) => {
    const file = ev.target.files && ev.target.files[0];
    ev.target.value = "";
    if (!file) return;
    viewportReady();
    try {
      const buf = await file.arrayBuffer();
      const lower = file.name.toLowerCase();
      let bytes = null;
      if (lower.endsWith(".obj")) {
        bytes = await invoke("load_mesh_vmesh1", { req: { objText: new TextDecoder().decode(buf) } });
      } else {
        bytes = await invoke("import_glb", { bytes: Array.from(new Uint8Array(buf)) });
      }
      if (!bytes || !bytes.length) {
        log("could not read " + file.name);
        return;
      }
      if (!app.viewport) return;
      app.viewport.addMesh("calib:" + file.name, new Uint8Array(bytes).buffer);
      app.viewport.select("calib:" + file.name);
      app.viewport.frameSelection();
      app.viewport.setShading("lit");
    } catch (err) {
      log(String(err));
    }
  });
  document.getElementById("open-folder").addEventListener("click", () => openFolder());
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
      showDock(tab.dataset.dock);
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
      app.viewport?.frameSelection();
    } else if (ev.key >= "1" && ev.key <= "5" && !ev.altKey && !ev.__viseGizmo) {
      setMode(Number(ev.key));
    } else if (ev.key === "F5") {
      ev.preventDefault();
      refreshBridge(true);
    } else if (!ev.ctrlKey && !ev.__viseGizmo && ev.code === "KeyW") setGizmo("translate");
    else if (!ev.ctrlKey && !ev.__viseGizmo && ev.code === "KeyE") setGizmo("rotate");
    else if (!ev.ctrlKey && !ev.__viseGizmo && ev.code === "KeyR") setGizmo("scale");
  });

  document.getElementById("runner-select").addEventListener("change", (ev) => {
    const opt = ev.target.selectedOptions && ev.target.selectedOptions[0];
    scanRunner(ev.target.value, opt?.dataset.game || "");
  });

  const canvas = document.getElementById("gl");
  let viewport = null;
  try {
    viewport = new StudioViewport(canvas, {
      demo: true,
      onHud: (hud) => {
        const hudEl = document.getElementById("hud");
        if (!hudEl) return;
        hudEl.textContent = [
          hud.mode,
          hud.shading,
          hud.triangles + " tris",
          Math.round(hud.fps) + " fps",
        ].join(" · ");
      },
      onPick: (id) => {
        if (!id || !viewport) return;
        const trs = viewport.getTransform(id);
        app.inspector?.setModel({
          identity: { name: id, ext: "vmesh", joaat: joaat32(String(id)) },
          transform: trs ? { translation: trs.position, rotation: trs.rotation, scale: trs.scale } : undefined,
        });
      },
    });
    app.viewport = viewport;
    app.gizmo = new TransformGizmo(viewport, {
      onCommit: () => pushUndo("transform"),
    });
    viewport.showProcedural("vehicle_proxy");
  } catch (err) {
    log("viewport: " + err);
  }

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
      opt.dataset.game = runner.gameDir || "";
      opt.textContent = runner.runnerId + " " + runner.version;
      select.appendChild(opt);
    }
    const first = (bootInfo.runners || [])[0];
    if (first && first.path) {
      select.value = first.path;
      await scanRunner(first.path, first.gameDir || "");
    }
    log((tauriInvoke ? "desktop" : "browser preview") + " · " + bootInfo.name + " " + bootInfo.version);
  }
  await refreshBridge(false);
  showCalib("vehicle_proxy");
  setInterval(() => {
    refreshBridge(false);
  }, 5000);
}

boot();
