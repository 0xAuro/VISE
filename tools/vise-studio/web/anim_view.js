// SPDX-License-Identifier: MIT. Native MoVE v19 graph DTOs throughout.
import { el, button, scope, viewRoot, download, copy } from "./ui.js";
import { mountPose, pedBones } from "./fk_pose.js";
export function mount(ctx, options = {}) {
  const root = viewRoot("animations"),
    life = scope(root),
    rail = el("section", "catalog"),
    head = el("div", "catalog-head"),
    tabs = el("div", "filter-pills"),
    left = el("div", "anim-library pane-scroll"),
    center = el("section", "anim-center"),
    toolbar = el("div", "anim-toolbar"),
    stage = el("div", "graph-stage"),
    world = el("div", "graph-world"),
    edges = document.createElementNS("http://www.w3.org/2000/svg", "svg"),
    cards = el("div", "graph-cards"),
    edgeLabels = document.createElementNS("http://www.w3.org/2000/svg", "svg"),
    drawer = el("section", "clip-drawer pane-scroll"),
    status = el("div", "anim-status");
  edges.classList.add("graph-edges");
  edgeLabels.classList.add("graph-edges", "graph-labels");
  world.append(edges, cards, edgeLabels);
  stage.append(world);
  head.append(
    el("div", "eyebrow", "ANIMATION TOOLKIT"),
    el("h2", "", "MoVE v19"),
    tabs,
  );
  rail.append(head, left);
  center.append(toolbar, stage, status, drawer);
  root.append(rail, center);
  ctx.stage.append(root);
  drawer.hidden = true;
  const inspector = document.querySelector("#inspector");
  const modes = el("div", "anim-modes"),
    graphLayout = el("div", "anim-graph-layout"),
    poseHost = el("section", "fk-studio");
  graphLayout.append(rail, center);
  root.append(modes, graphLayout, poseHost);
  poseHost.hidden = true;
  let mode = "graph";
  const pose = mountPose(ctx, poseHost, inspector, life);
  for (const [id, label] of [
    ["graph", "State Machine (MoVE v19)"],
    ["pose", "3D FK Pose Studio"],
  ]) {
    const tab = button(label, () => {
      mode = id;
      graphLayout.hidden = id !== "graph";
      poseHost.hidden = id !== "pose";
      for (const b of modes.children)
        b.setAttribute("aria-pressed", String(b === tab));
      if (id === "pose") {
        sim = false;
        simulate.textContent = "Simulate";
        simulate.setAttribute("aria-pressed", "false");
        pose.activate();
      } else {
        inspect();
        frameGraph();
      }
    });
    tab.setAttribute("aria-pressed", String(id === mode));
    modes.append(tab);
  }
  let graph = {
      name: "anim_graph",
      defaultState: "",
      signals: [],
      states: [],
      transitions: [],
    },
    presets = [],
    selection = null,
    library = "Game Anims",
    assetsKind = "all",
    query = "",
    offset = 0,
    searchTimer,
    seq = 0,
    assetSeq = 0,
    live = false,
    liveBusy = false,
    sim = false,
    active = "",
    elapsed = 0,
    blend = 0,
    blendDuration = 0,
    blendInterruptible = true,
    events = new Set(),
    values = {},
    last = 0,
    raf,
    drag = null,
    port = null,
    pan = [0, 0],
    zoom = 1,
    exportResult = null;
  const safe = (fn) => () => ctx.run(fn);
  function stateTemplate(id, x = 80, y = 100) {
    return {
      id,
      label: id,
      x,
      y,
      dict: "",
      clip: "",
      speed: 1,
      loopClip: true,
      upperBody: false,
      secondary: false,
      blendIn: 0.2,
      blendOut: 0.2,
      easing: "smoothstep",
      poseScale: 1,
      duration: 1.5,
    };
  }
  function setGraph(g) {
    graph = structuredClone(g);
    selection = null;
    active = graph.defaultState || graph.states[0]?.id || "";
    elapsed = 0;
    values = Object.fromEntries(
      graph.signals.map((s) => [s.name, s.defaultValue]),
    );
    pan = [0, 0];
    zoom = 1;
    draw();
    frameGraph();
    inspect();
  }
  function addState() {
    let n = graph.states.length + 1;
    while (graph.states.some((s) => s.id === "state_" + n)) n++;
    const s = stateTemplate(
      "state_" + n,
      80 + ((n - 1) % 3) * 230,
      90 + Math.floor((n - 1) / 3) * 140,
    );
    graph.states.push(s);
    if (!graph.defaultState) graph.defaultState = s.id;
    selection = { kind: "state", id: s.id };
    draw();
    frameGraph();
    inspect();
    return s;
  }
  const add = button("Add State", addState),
    simulate = button("Simulate", () => {
      sim = !sim;
      simulate.textContent = sim ? "Stop Simulation" : "Simulate";
      simulate.setAttribute("aria-pressed", String(sim));
      active = graph.defaultState;
      elapsed = 0;
      last = performance.now();
      draw();
    }),
    liveBtn = button(
      "Live DevBridge",
      safe(async () => {
        live = !live;
        liveBtn.setAttribute("aria-pressed", String(live));
        await sync();
      }),
    );
  let lastOpenedAsset = null;
  async function importLocalAnim() {
    const path = await ctx.invoke("pick_file", {
      title: "Import custom .mrf, .zcd, or .vanim.json",
      extensions: ["mrf", "zcd", "json"],
    });
    if (!path) return;
    const ext = path.split(".").pop()?.toLowerCase() || "";
    if (ext === "json") {
      await openAsset({ path, ext: "vanim" });
    } else {
      await openAsset({ path, ext });
    }
  }
  async function exportMrf() {
    if (!graph.states.length) throw Error("Add a state before exporting .mrf.");
    const res = await ctx.invoke("studio_export_anim_mrf", { graph });
    if (!life.alive) return;
    if (res.saved) {
      ctx.toast(`Exported add-on ${res.filename} (${res.byteSize} bytes)`);
    }
  }
  async function stageAddonMrf() {
    if (!graph.states.length) throw Error("Add a state before staging add-on .mrf.");
    const staged = await ctx.invoke("studio_stage_addon_mrf", { graph });
    await ctx.refreshStaged();
    if (life.alive) {
      ctx.toast(`Staged non-replacing add-on ${staged.target}`);
    }
  }
  const importBtn = button("Import .mrf / .zcd", safe(importLocalAnim));
  importBtn.title = "Import custom .mrf MoVE graph, .zcd clip dictionary, or Blender .vanim.json";
  const exportMrfBtn = button("Export .mrf", safe(exportMrf));
  exportMrfBtn.title = "Compile current MoVE v19 graph to a standalone add-on .mrf binary";
  const stageAddonBtn = button("Stage Add-on .mrf", safe(stageAddonMrf), "accent");
  stageAddonBtn.title = "Stage compiled .mrf into stream/addon/ (mounts without replacing original animations)";
  toolbar.append(
    add,
    importBtn,
    el("span", "anim-sep"),
    exportMrfBtn,
    stageAddonBtn,
    el("span", "anim-sep"),
    simulate,
    liveBtn,
    el("span", "anim-sep"),
    button("Export Luau", safe(exportGraph)),
    button("Stage into Mod", safe(stageGraph)),
    button("Frame Graph", frameGraph),
  );
  const connection = el("span", "pill", "DevBridge · Offline"),
    progress = el("progress");
  progress.max = 1;
  progress.value = 0;
  status.append(
    connection,
    el("span", "muted", "Drag states or ports · Wheel to zoom"),
    progress,
  );
  for (const label of ["Game Anims", "Signals", "Presets"]) {
    const b = button(label, () => {
      library = label;
      ctx.run(renderLibrary);
    });
    b.dataset.library = label;
    tabs.append(b);
  }
  function frameGraph() {
    if (!graph.states.length) return;
    const wildcard = graph.transitions.some((t) => t.from === "*");
    const minX = Math.min(
        ...graph.states.map((s) => s.x),
        ...(wildcard ? [40] : []),
      ),
      minY = Math.min(
        ...graph.states.map((s) => s.y),
        ...(wildcard ? [0] : []),
      ),
      maxX = Math.max(...graph.states.map((s) => s.x + 206)),
      maxY = Math.max(...graph.states.map((s) => s.y + 116));
    const gw = Math.max(220, maxX - minX),
      gh = Math.max(120, maxY - minY),
      sw = Math.max(320, stage.clientWidth || 800),
      sh = Math.max(220, stage.clientHeight || 500);
    zoom = Math.max(
      0.2,
      Math.min(1, (sw - 80) / gw, (sh - 80) / gh),
    );
    pan = [
      (sw - gw * zoom) * 0.5 - minX * zoom,
      (sh - gh * zoom) * 0.5 - minY * zoom,
    ];
    transform();
  }
  function transform() {
    world.style.transform = `translate(${pan[0]}px,${pan[1]}px) scale(${zoom})`;
  }
  function edgeSummary(t) {
    const parts = [];
    if (t.event) parts.push(t.event);
    for (const g of t.guards || []) {
      const val = typeof g.value === "boolean" ? (g.value ? "true" : "false") : g.value;
      parts.push(`${g.signal} ${g.op} ${val}`);
    }
    if (t.exitTime != null) parts.push(`exit ${t.exitTime}`);
    if (t.blendTime > 0) parts.push(`${t.blendTime}s`);
    const text = parts.join(" · ");
    return text.length > 28 ? text.slice(0, 26) + "…" : text;
  }
  function ensureMarkers() {
    const defs = document.createElementNS(edges.namespaceURI, "defs");
    for (const [id, fill] of [
      ["edge-arrow", "var(--fg-3)"],
      ["edge-arrow-selected", "var(--accent)"],
    ]) {
      const m = document.createElementNS(edges.namespaceURI, "marker");
      m.setAttribute("id", id);
      m.setAttribute("viewBox", "0 0 10 10");
      m.setAttribute("refX", "9");
      m.setAttribute("refY", "5");
      m.setAttribute("markerWidth", "6");
      m.setAttribute("markerHeight", "6");
      m.setAttribute("orient", "auto-start-reverse");
      const p = document.createElementNS(edges.namespaceURI, "path");
      p.setAttribute("d", "M 0 1 L 10 5 L 0 9 z");
      p.setAttribute("fill", fill);
      m.append(p);
      defs.append(m);
    }
    edges.append(defs);
  }
  function wires() {
    edges.replaceChildren();
    edgeLabels.replaceChildren();
    ensureMarkers();
    const pairCount = new Map();
    for (const t of graph.transitions) {
      const a =
          t.from === "*"
            ? { x: 40, y: 0, label: "Any State" }
            : graph.states.find((s) => s.id === t.from),
        b = graph.states.find((s) => s.id === t.to);
      if (!a || !b) continue;
      const key = `${t.from}->${t.to}`;
      const dupIdx = pairCount.get(key) || 0;
      pairCount.set(key, dupIdx + 1);
      const isSelected = selection?.kind === "transition" && selection.id === t.id;
      const path = document.createElementNS(edges.namespaceURI, "path");
      const x = a.x + 204,
        y = a.y + 48 + dupIdx * 10,
        tx = b.x,
        ty = b.y + 48 + dupIdx * 10;
      let d, midX, midY;
      if (tx >= x - 24) {
        const dx = Math.max(55, Math.min(130, Math.abs(tx - x) * 0.45));
        d = `M ${x} ${y} C ${x + dx} ${y},${tx - dx} ${ty},${tx} ${ty}`;
        midX = (x + tx) * 0.5;
        midY = (y + ty) * 0.5 - 12;
      } else {
        // Cycle / back-edge: arc smoothly below the nodes instead of cutting across cards.
        const loopY = Math.max(a.y, b.y) + 138 + dupIdx * 24;
        d = `M ${x} ${y} C ${x + 56} ${loopY},${tx - 56} ${loopY},${tx} ${ty}`;
        midX = (x + tx) * 0.5;
        midY = loopY - 8;
      }
      path.setAttribute("d", d);
      path.setAttribute(
        "marker-end",
        `url(#${isSelected ? "edge-arrow-selected" : "edge-arrow"})`,
      );
      path.setAttribute("tabindex", "0");
      path.setAttribute("role", "button");
      path.setAttribute("aria-label", `${a.label} to ${b.label}`);
      path.classList.toggle("selected", isSelected);
      path.onclick = () => {
        selection = { kind: "transition", id: t.id };
        draw();
        inspect();
      };
      path.onkeydown = (e) => {
        if (e.key === "Enter") path.onclick();
      };
      edges.append(path);
      const summary = edgeSummary(t);
      if (summary) {
        const label = document.createElementNS(edges.namespaceURI, "text");
        label.setAttribute("x", String(Math.round(midX)));
        label.setAttribute("y", String(Math.round(midY)));
        label.setAttribute("text-anchor", "middle");
        label.classList.add("edge-label");
        if (isSelected) label.classList.add("selected");
        label.textContent = summary;
        label.onclick = path.onclick;
        edgeLabels.append(label);
      }
    }
  }
  function cardEyebrow(s) {
    if (graph.defaultState === s.id || s.nodeKind === "entry") return "ENTRY STATE";
    switch (s.nodeKind) {
      case "statemachine":
        return "STATE MACHINE";
      case "submachine":
        return "SUB-MACHINE";
      case "motiontree":
        return "MOTION TREE";
      case "leaf":
        return "MOTION LEAF";
      case "record":
        return "TREE BINDING";
      default:
        return "CLIP STATE";
    }
  }
  function draw() {
    cards.replaceChildren();
    if (graph.transitions.some((t) => t.from === "*"))
      cards.append(el("div", "graph-any-state", "Any State"));
    wires();
    transform();
    for (const s of graph.states) {
      const card = el("article", "graph-card");
      card.dataset.state = s.id;
      if (s.nodeKind) card.dataset.kind = s.nodeKind;
      card.style.left = s.x + "px";
      card.style.top = s.y + "px";
      card.classList.toggle(
        "selected",
        selection?.kind === "state" && selection.id === s.id,
      );
      card.classList.toggle("active", sim && active === s.id);
      card.tabIndex = 0;
      card.setAttribute("aria-label", "State " + s.label);
      card.title = [s.label, s.leafInfo, s.rawHash].filter(Boolean).join(" · ");
      const input = button("", () => {}),
        output = button("", () => {});
      input.className = "node-port in-port";
      output.className = "node-port out-port";
      input.setAttribute("aria-label", "Input " + s.label);
      output.setAttribute("aria-label", "Output " + s.label);
      output.onpointerdown = (e) => {
        e.stopPropagation();
        port = s.id;
      };
      input.onpointerup = (e) => {
        e.stopPropagation();
        if (port && port !== s.id) {
          const id = "t_" + Date.now();
          graph.transitions.push({
            id,
            from: port,
            to: s.id,
            event: "",
            guards: [],
            blendTime: 0.25,
            priority: 1,
            exitTime: null,
            interruptible: true,
          });
          selection = { kind: "transition", id };
          port = null;
          draw();
          inspect();
        }
      };
      card.append(
        input,
        el("small", "eyebrow", cardEyebrow(s)),
        el("strong", "", s.label),
        el("small", "muted", s.leafInfo || s.clip || "Choose a clip"),
        output,
      );
      card.onpointerdown = (e) => {
        if (e.target.closest("button")) return;
        selection = { kind: "state", id: s.id };
        drag = { s, x: e.clientX, y: e.clientY, ox: s.x, oy: s.y };
        card.setPointerCapture(e.pointerId);
        inspect();
        card.classList.add("selected");
      };
      card.onkeydown = (e) => {
        if (e.key === "Enter") {
          selection = { kind: "state", id: s.id };
          draw();
          inspect();
        }
      };
      cards.append(card);
    }
  }
  life.on(window, "pointermove", (e) => {
    if (port) {
      const source = graph.states.find((s) => s.id === port),
        rect = stage.getBoundingClientRect();
      edges.querySelector(".pending-wire")?.remove();
      if (source) {
        const path = document.createElementNS(edges.namespaceURI, "path"),
          x = source.x + 204,
          y = source.y + 48,
          tx = (e.clientX - rect.left - pan[0]) / zoom,
          ty = (e.clientY - rect.top - pan[1]) / zoom;
        path.classList.add("pending-wire");
        path.setAttribute(
          "d",
          `M ${x} ${y} C ${x + 60} ${y},${tx - 60} ${ty},${tx} ${ty}`,
        );
        edges.append(path);
      }
    }
    if (!drag) return;
    if (drag.s) {
      drag.s.x = Math.max(0, drag.ox + (e.clientX - drag.x) / zoom);
      drag.s.y = Math.max(0, drag.oy + (e.clientY - drag.y) / zoom);
      const card = cards.querySelector(
        `[data-state="${CSS.escape(drag.s.id)}"]`,
      );
      if (card) {
        card.style.left = drag.s.x + "px";
        card.style.top = drag.s.y + "px";
      }
      wires();
    } else {
      pan = [drag.ox + e.clientX - drag.x, drag.oy + e.clientY - drag.y];
      transform();
    }
  });
  life.on(window, "pointerup", () => {
    if (drag) {
      drag = null;
      draw();
    }
    port = null;
    edges.querySelector(".pending-wire")?.remove();
  });
  life.on(window, "keydown", (e) => {
    if (
      !["Delete", "Backspace"].includes(e.key) ||
      /^(INPUT|TEXTAREA|SELECT)$/.test(document.activeElement?.tagName) ||
      document.activeElement?.isContentEditable
    )
      return;
    const remove = inspector.querySelector("button.danger");
    if (remove) {
      e.preventDefault();
      remove.click();
    }
  });
  life.on(stage, "pointerdown", (e) => {
    if (e.target === stage || e.target === world || e.target === cards) {
      drag = { x: e.clientX, y: e.clientY, ox: pan[0], oy: pan[1] };
      stage.setPointerCapture(e.pointerId);
    }
  });
  life.on(stage, "dblclick", (e) => {
    if (e.target !== stage && e.target !== world && e.target !== cards) return;
    const rect = stage.getBoundingClientRect();
    const s = addState();
    s.x = Math.max(0, Math.round((e.clientX - rect.left - pan[0]) / zoom - 100));
    s.y = Math.max(0, Math.round((e.clientY - rect.top - pan[1]) / zoom - 48));
    draw();
    inspect();
  });
  life.on(
    stage,
    "wheel",
    (e) => {
      e.preventDefault();
      const r = stage.getBoundingClientRect(),
        x = e.clientX - r.left,
        y = e.clientY - r.top,
        next = Math.max(0.2, Math.min(2, zoom * Math.exp(-e.deltaY * 0.001)));
      pan = [
        x - ((x - pan[0]) * next) / zoom,
        y - ((y - pan[1]) * next) / zoom,
      ];
      zoom = next;
      transform();
    },
    { passive: false },
  );
  function field(host, obj, key, label, type = "text", choices = null) {
    const row = el("label", "anim-field"),
      input = el(
        choices ? "select" : type === "textarea" ? "textarea" : "input",
      );
    if (choices)
      for (const c of choices) {
        const o = el("option", "", c);
        o.value = c;
        input.append(o);
      }
    else input.type = type;
    if (type === "checkbox") input.checked = !!obj[key];
    else input.value = obj[key] ?? "";
    input.setAttribute("aria-label", label);
    input.onchange = () => {
      obj[key] =
        type === "checkbox"
          ? input.checked
          : type === "number"
            ? input.value === ""
              ? null
              : Number(input.value)
            : input.value;
      draw();
    };
    row.append(el("span", "", label), input);
    host.append(row);
    return input;
  }
  function inspect() {
    if (!life.alive || mode !== "graph") return;
    inspector.hidden = false;
    inspector.replaceChildren(el("div", "eyebrow", "ANIMATION INSPECTOR"));
    if (selection?.kind === "export" && exportResult) {
      inspector.append(el("h2", "", "Luau Export Preview"));
      const pre = el("pre", "luau-preview", exportResult.luau);
      inspector.append(pre);
      for (const warning of exportResult.warnings || [])
        inspector.append(el("p", "muted", warning));
      inspector.append(
        button(
          "Copy",
          safe(() => copy(exportResult.luau)),
        ),
        button("Download", () =>
          download(exportResult.luau, exportResult.filename, "text/plain"),
        ),
        button("Stage into Mod", safe(stageGraph), "accent"),
      );
      return;
    }
    const obj =
      selection?.kind === "state"
        ? graph.states.find((s) => s.id === selection.id)
        : selection?.kind === "transition"
          ? graph.transitions.find((t) => t.id === selection.id)
          : null;
    if (!obj) {
      inspector.append(
        el("h2", "", graph.name || "MoVE v19 Graph"),
        el(
          "p",
          "muted",
          `${graph.states.length} states · ${graph.transitions.length} transitions · ${graph.signals.length} signals. Click any node/wire to edit, or double-click the canvas to add a state.`,
        ),
      );
      field(inspector, graph, "name", "Graph name");
      const quick = el("div", "mrf-meta-box");
      quick.append(
        button("Export .mrf", safe(exportMrf)),
        button("Stage Add-on .mrf", safe(stageAddonMrf), "accent"),
      );
      inspector.append(quick);
      if (graph.states.length) {
        inspector.append(el("h3", "", "States"));
        const stateList = el("div", "mrf-overview-list");
        for (const s of graph.states) {
          const row = button(
            s.label,
            () => {
              selection = { kind: "state", id: s.id };
              draw();
              inspect();
            },
            "model-row",
          );
          row.title = s.leafInfo || s.rawHash || s.id;
          stateList.append(row);
        }
        inspector.append(stateList);
      }
      if (graph.signals.length) {
        inspector.append(el("h3", "", `Signals (${graph.signals.length})`));
        const sigs = el("div", "mrf-meta-box");
        for (const sig of graph.signals.slice(0, 12)) {
          const pill = button(
            `${sig.name} (${sig.kind})`,
            () => {
              library = "Signals";
              ctx.run(renderLibrary);
            },
            "pill",
          );
          sigs.append(pill);
        }
        inspector.append(sigs);
      }
      liveTools();
      return;
    }
    if (selection.kind === "state") {
      inspector.append(el("h2", "", "State properties"));
      if (obj.rawHash || obj.leafInfo || obj.nodeKind) {
        const meta = el("div", "mrf-meta-box");
        meta.append(
          el("span", "pill", cardEyebrow(obj)),
          ...(obj.rawHash ? [el("span", "pill mono", obj.rawHash)] : []),
          ...(obj.leafInfo ? [el("span", "pill", obj.leafInfo)] : []),
        );
        inspector.append(meta);
      }
      for (const [key, label, type] of [
        ["label", "Name", "text"],
        ["dict", "Dictionary", "text"],
        ["clip", "Clip", "text"],
        ["speed", "Speed", "number"],
        ["loopClip", "Loop", "checkbox"],
        ["upperBody", "Upper Body", "checkbox"],
        ["secondary", "Secondary", "checkbox"],
        ["blendIn", "Blend In", "number"],
        ["blendOut", "Blend Out", "number"],
        ["poseScale", "Pose Scale", "number"],
        ["duration", "Duration", "number"],
      ])
        field(inspector, obj, key, label, type);
      field(inspector, obj, "easing", "Easing", "text", [
        "linear",
        "smoothstep",
        "ease_in",
        "ease_out",
        "ease_in_out",
      ]);
      inspector.append(
        button("Make Entry State", () => {
          graph.defaultState = obj.id;
          draw();
        }),
        button(
          "Test Live Transition",
          safe(() =>
            ctx.invoke("studio_anim_live_sync", {
              action: "transition",
              payload: { state: obj.id, clipState: obj },
            }),
          ),
        ),
      );
    } else {
      inspector.append(el("h2", "", "Transition properties"));
      field(inspector, obj, "from", "From", "text", [
        "*",
        ...graph.states.map((s) => s.id),
      ]);
      field(
        inspector,
        obj,
        "to",
        "To",
        "text",
        graph.states.map((s) => s.id),
      );
      field(inspector, obj, "event", "Trigger event");
      for (const [key, label, type] of [
        ["blendTime", "Blend Time", "number"],
        ["priority", "Priority", "number"],
        ["exitTime", "Exit Time", "number"],
        ["interruptible", "Interruptible", "checkbox"],
      ])
        field(inspector, obj, key, label, type);
      inspector.append(el("h3", "", "Guards"));
      for (const guard of obj.guards) {
        const row = el("section", "part-card");
        field(row, guard, "signal", "Signal");
        field(row, guard, "op", "Operator", "text", [
          "==",
          "!=",
          ">",
          ">=",
          "<",
          "<=",
        ]);
        const input = field(row, guard, "value", "Value");
        input.onchange = () => {
          guard.value =
            input.value === "true"
              ? true
              : input.value === "false"
                ? false
                : input.value.trim() !== "" &&
                    Number.isFinite(Number(input.value))
                  ? Number(input.value)
                  : input.value;
        };
        row.append(
          button("Remove Guard", () => {
            obj.guards.splice(obj.guards.indexOf(guard), 1);
            inspect();
          }),
        );
        inspector.append(row);
      }
      inspector.append(
        button("Add Guard", () => {
          obj.guards.push({
            signal: graph.signals[0]?.name || "speed",
            op: ">",
            value: 0,
          });
          inspect();
        }),
      );
    }
    inspector.append(
      button(
        "Delete",
        () => {
          if (selection.kind === "state") {
            graph.states = graph.states.filter((s) => s !== obj);
            graph.transitions = graph.transitions.filter(
              (t) => t.from !== obj.id && t.to !== obj.id,
            );
            if (graph.defaultState === obj.id)
              graph.defaultState = graph.states[0]?.id || "";
          } else graph.transitions = graph.transitions.filter((t) => t !== obj);
          selection = null;
          draw();
          inspect();
        },
        "danger",
      ),
    );
    liveTools();
  }
  function liveTools() {
    const details = el("details", "live-tools"),
      code = el("textarea"),
      output = el("pre", "luau-preview");
    details.append(el("summary", "", "Expert Live Tools"));
    code.setAttribute("aria-label", "Live Luau");
    code.placeholder = "return vise.anim.graph";
    code.spellcheck = false;
    details.append(
      code,
      button(
        "Run Luau",
        safe(async () => {
          if (!code.value.trim()) return;
          const result = await ctx.invoke("studio_anim_live_sync", {
            action: "eval",
            payload: { code: code.value, timeoutMs: 2000 },
          });
          if (life.alive) output.textContent = JSON.stringify(result, null, 2);
        }),
      ),
      output,
    );
    inspector.append(details);
  }
  async function renderLibrary() {
    const id = ++seq;
    left.replaceChildren();
    tabs
      .querySelectorAll("button")
      .forEach((b) =>
        b.classList.toggle("active", b.dataset.library === library),
      );
    if (library === "Presets") {
      for (const g of presets)
        left.append(
          button(
            g.name === "wave_salute"
              ? "Wave / Salute"
              : g.name === "locomotion"
                ? "Locomotion"
                : g.name,
            () => setGraph(g),
            "model-row",
          ),
        );
      for (const [label, exts, modeExt] of [
        ["Import Local .mrf", ["mrf"], "mrf"],
        ["Import Local .zcd", ["zcd"], "zcd"],
        ["Import Blender .vanim.json", ["json"], "vanim"],
      ])
        left.append(
          button(
            label,
            safe(async () => {
              const path = await ctx.invoke("pick_file", {
                title: "Import animation",
                extensions: exts,
              });
              if (path) await openAsset({ path, ext: modeExt });
            }),
          ),
        );
      return;
    }
    if (library === "Signals") {
      for (const signal of graph.signals) {
        const row = el("section", "part-card");
        const name = field(row, signal, "name", "Signal name");
        name.onchange = () => {
          const next = name.value.trim();
          if (
            !next ||
            graph.signals.some((s) => s !== signal && s.name === next)
          ) {
            name.value = signal.name;
            return;
          }
          values[next] = values[signal.name];
          delete values[signal.name];
          for (const t of graph.transitions)
            for (const g of t.guards)
              if (g.signal === signal.name) g.signal = next;
          signal.name = next;
        };
        const kind = field(row, signal, "kind", "Signal type", "text", [
          "bool",
          "float",
          "int",
          "hash",
          "event",
        ]);
        kind.onchange = () => {
          signal.kind = kind.value;
          signal.defaultValue = kind.value === "bool" ? false : 0;
          values[signal.name] = signal.defaultValue;
          renderLibrary();
        };
        if (signal.kind !== "event")
          field(
            row,
            signal,
            "defaultValue",
            "Default",
            signal.kind === "bool"
              ? "checkbox"
              : signal.kind === "hash"
                ? "text"
                : "number",
          );
        if (["float", "int", "hash"].includes(signal.kind)) {
          field(row, signal, "min", "Minimum", "number");
          field(row, signal, "max", "Maximum", "number");
        }
        if (signal.kind !== "event") {
          const obj = { value: values[signal.name] ?? signal.defaultValue },
            input = field(
              row,
              obj,
              "value",
              "Live value",
              signal.kind === "bool"
                ? "checkbox"
                : signal.kind === "hash"
                  ? "text"
                  : "number",
            );
          input.onchange = () => {
            const value =
              signal.kind === "bool" ? input.checked : Number(input.value);
            values[signal.name] = value;
            if (live)
              ctx.run(() =>
                ctx.invoke("studio_anim_live_sync", {
                  action: "set",
                  payload: { name: signal.name, type: signal.kind, value },
                }),
              );
          };
          input.dataset.signal = signal.name;
        } else
          row.append(
            button("Fire " + signal.name, () => {
              events.add(signal.name);
              if (live)
                ctx.run(() =>
                  ctx.invoke("studio_anim_live_sync", {
                    action: "event",
                    payload: { name: signal.name },
                  }),
                );
            }),
          );
        row.append(
          button("Delete Signal", () => {
            graph.signals.splice(graph.signals.indexOf(signal), 1);
            renderLibrary();
          }),
        );
        left.append(row);
      }
      left.append(
        button("Add Signal", () => {
          graph.signals.push({
            name: "signal_" + (graph.signals.length + 1),
            kind: "bool",
            defaultValue: false,
            min: 0,
            max: 1,
          });
          renderLibrary();
        }),
      );
      return;
    }
    const search = el("input"),
      filter = el("select");
    search.placeholder = "Search animation assets";
    search.setAttribute("aria-label", "Search animations");
    search.value = query;
    filter.setAttribute("aria-label", "Animation kind");
    for (const [v, t] of [
      ["all", "All"],
      ["zcd", "Clips (.zcd)"],
      ["mrf", "Graphs (.mrf)"],
    ]) {
      const o = el("option", "", t);
      o.value = v;
      filter.append(o);
    }
    filter.value = assetsKind;
    left.append(search, filter);
    search.oninput = () => {
      query = search.value;
      clearTimeout(searchTimer);
      searchTimer = setTimeout(() => {
        offset = 0;
        ctx.run(renderLibrary);
      }, 220);
    };
    filter.onchange = () => {
      assetsKind = filter.value;
      offset = 0;
      ctx.run(renderLibrary);
    };
    const page = await ctx.invoke("studio_index_anim_assets", {
      kind: assetsKind,
      query: query || null,
      offset,
      limit: 80,
    });
    if (!life.alive || id !== seq) return;
    left.append(
      el(
        "p",
        "muted",
        `${page.total} assets · ${page.zcdCount} clips · ${page.mrfCount} graphs`,
      ),
    );
    for (const a of page.items) {
      const row = button("", safe(() => openAsset(a)), "model-row anim-asset-row");
      const ext = (a.ext || a.name.split(".").pop() || "").toLowerCase();
      row.title = `${a.name} · ${a.archiveLabel}`;
      row.dataset.ext = ext.toUpperCase();
      row.dataset.assetKey = `${a.name}:${a.entryIndex ?? a.path ?? ""}`;
      row.classList.toggle("is-mrf", ext === "mrf");
      row.classList.toggle(
        "selected",
        !!lastOpenedAsset &&
          lastOpenedAsset.name === a.name &&
          lastOpenedAsset.entryIndex === a.entryIndex,
      );
      row.append(el("span", "anim-asset-name", a.name));
      left.append(row);
    }
    const prev = button("Prev", () => {
        offset = Math.max(0, offset - 80);
        ctx.run(renderLibrary);
      }),
      next = button("Next", () => {
        offset += 80;
        ctx.run(renderLibrary);
      });
    prev.disabled = !offset;
    next.disabled = offset + 80 >= page.total;
    left.append(prev, next);
  }
  async function openAsset(a) {
    const id = ++assetSeq;
    lastOpenedAsset = a;
    const matchKey = `${a.name}:${a.entryIndex ?? a.path ?? ""}`;
    left
      .querySelectorAll(".anim-asset-row")
      .forEach((r) => r.classList.toggle("selected", r.dataset.assetKey === matchKey));
    const kind = a.ext || a.name.split(".").pop();
    const d =
      kind === "vanim"
        ? await ctx.invoke("studio_import_vanim_json", { path: a.path })
        : await ctx.invoke(
            `studio_inspect_${a.path ? "local" : "rpf"}_${kind}`,
            a.path
              ? { path: a.path, ...(kind === "mrf" ? { dictName: null } : {}) }
              : {
                  archiveChain: a.archiveChain,
                  entryIndex: a.entryIndex,
                  ...(kind === "mrf" ? { dictName: null } : {}),
                },
          );
    if (!life.alive || id !== assetSeq) return;
    if (!d.valid) throw Error("Animation asset is invalid");
    if (kind === "mrf") {
      if (!d.graph)
        throw Error(d.reportSummary || "No editable state graph found");
      setGraph(d.graph);
      ctx.toast(d.reportSummary || "MoVE graph loaded");
      return;
    }
    drawer.hidden = false;
    drawer.replaceChildren();
    const header = el("div", "clip-header");
    const exportZcdBtn = button(
      "Export .zcd",
      safe(async () => {
        const res = a.path
          ? kind === "vanim"
            ? await ctx.invoke("studio_export_vanim_to_zcd", { path: a.path })
            : null
          : await ctx.invoke("studio_export_rpf_anim", {
              archiveChain: a.archiveChain,
              entryIndex: a.entryIndex,
              ext: "zcd",
            });
        if (res?.saved) ctx.toast(`Exported ${res.filename} (${res.byteSize} bytes)`);
      }),
    );
    const stageAddonZcdBtn = a.path
      ? button(
          "Stage Add-on .zcd",
          safe(async () => {
            const staged = await ctx.invoke("studio_stage_local_addon_anim", {
              path: a.path,
            });
            await ctx.refreshStaged();
            ctx.toast(`Staged non-replacing add-on ${staged.target}`);
          }),
          "accent",
        )
      : null;
    header.append(
      el("h3", "", `${d.name} · ${d.clipCount} clips`),
      ...(a.path && kind === "zcd" ? [] : [exportZcdBtn]),
      ...(stageAddonZcdBtn ? [stageAddonZcdBtn] : []),
      button("Collapse Clips", () => (drawer.hidden = true)),
      button("Export Clip JSON", () => {
        const ids = [...new Set(d.clips.flatMap((c) => c.boneIds))].sort(
          (a, b) => a - b,
        );
        const report = {
          schema: "vise.zcd-report.v1",
          ...d,
          source: a.path
            ? { path: a.path }
            : { archiveChain: a.archiveChain, entryIndex: a.entryIndex },
          boneManifest: ids.map((id) => {
            const b = pedBones.find((b) => b[1] === id);
            return {
              boneId: id,
              name: b?.[0] ?? null,
              parentId: b && b[2] >= 0 ? pedBones[b[2]][1] : null,
            };
          }),
          note: "Clip metadata and bone manifest; sampled keyframe transforms are not decoded.",
        };
        download(
          JSON.stringify(report, null, 2),
          d.name.replace(/\.zcd$/i, "") + ".json",
          "application/json",
        );
      }),
    );
    drawer.append(header);
    for (const clip of d.clips) {
      const row = el("div", "clip-row");
      row.append(
        el("strong", "", clip.name),
        el(
          "small",
          "muted",
          `${clip.duration}s · ${clip.frameCount} frames · ${clip.trackCount} tracks · ${clip.boneIds.length} bones`,
        ),
        button("Use", () => {
          const s =
            selection?.kind === "state"
              ? graph.states.find((s) => s.id === selection.id)
              : addState();
          s.dict = d.name.replace(/\.zcd$/i, "");
          s.clip = clip.name;
          s.duration = clip.duration;
          selection = { kind: "state", id: s.id };
          draw();
          inspect();
        }),
      );
      drawer.append(row);
    }
  }
  async function exportGraph() {
    exportResult = await ctx.invoke("studio_export_anim_graph_luau", { graph });
    if (!life.alive) return;
    selection = { kind: "export" };
    inspect();
  }
  async function stageGraph() {
    if (!graph.states.length) throw Error("Add a state before staging.");
    await ctx.invoke("studio_stage_anim_graph", { graph });
    await ctx.refreshStaged();
    ctx.toast("anim_graph.luau staged");
  }
  function compare(a, op, b) {
    switch (op) {
      case "==":
        return a == b;
      case "!=":
      case "~=":
        return a != b;
      case ">":
        return a > b;
      case ">=":
        return a >= b;
      case "<":
        return a < b;
      case "<=":
        return a <= b;
      default:
        return false;
    }
  }
  function tick(now) {
    if (!life.alive) return;
    const dt = Math.min(0.1, (now - (last || now)) / 1000);
    last = now;
    if (sim) {
      elapsed += dt;
      blend = Math.max(0, blend - dt);
      const state = graph.states.find((s) => s.id === active);
      const normalized = state
        ? (elapsed * Math.abs(state.speed)) / Math.max(0.001, state.duration)
        : 0;
      const transition = graph.transitions
        .filter(
          (t) =>
            (t.from === active || (t.from === "*" && t.to !== active)) &&
            (!t.event || events.has(t.event)) &&
            ((t.exitTime ?? (t.interruptible ? null : 1)) == null ||
              normalized >= (t.exitTime ?? 1)) &&
            (blend === 0 || blendInterruptible) &&
            t.guards.every((g) =>
              compare(
                values[g.signal] ??
                  graph.signals.find((s) => s.name === g.signal)?.defaultValue,
                g.op,
                g.value,
              ),
            ),
        )
        .sort((a, b) => b.priority - a.priority)[0];
      if (transition) {
        active = transition.to;
        elapsed = 0;
        blendDuration = Math.max(0, transition.blendTime);
        blendInterruptible = transition.interruptible;
        blend = blendDuration;
        draw();
      }
      events.clear();
      progress.value = blendDuration ? 1 - blend / blendDuration : 1;
      root.dataset.activeState = active;
    }
    raf = requestAnimationFrame(tick);
  }
  async function sync() {
    if (!life.alive || liveBusy) return;
    liveBusy = true;
    try {
      const data = await ctx.invoke("studio_anim_live_sync", {
        action: live ? "read" : "status",
        payload: live ? { graph } : {},
      });
      if (!life.alive) return;
      connection.textContent =
        "DevBridge · " + (data.reachable ? "Connected" : "Offline");
      connection.dataset.connected = String(!!data.reachable);
      if (live && data.reachable) {
        const result = data.result?.result || data.result || data;
        for (const [name, signal] of Object.entries(result.signals || {})) {
          if (signal && typeof signal === "object") {
            if (signal.ok !== false) values[name] = signal.value;
          } else values[name] = signal;
        }
        for (const input of left.querySelectorAll("[data-signal]")) {
          if (
            input === document.activeElement ||
            !(input.dataset.signal in values)
          )
            continue;
          if (input.type === "checkbox")
            input.checked = !!values[input.dataset.signal];
          else input.value = values[input.dataset.signal];
        }
        const playing =
          result.activeState ||
          Object.entries(result.playing || {}).find(([, v]) => v === true)?.[0];
        if (playing) {
          active = playing;
          cards
            .querySelectorAll(".graph-card")
            .forEach((n) =>
              n.classList.toggle("active", n.dataset.state === active),
            );
        }
      }
    } finally {
      liveBusy = false;
    }
  }
  const poll = setInterval(() => ctx.run(sync), 1500);
  raf = requestAnimationFrame(tick);
  life.add(() => {
    ++seq;
    ++assetSeq;
    clearTimeout(searchTimer);
    clearInterval(poll);
    cancelAnimationFrame(raf);
  });
  life.ready = ctx.run(async () => {
    const [data] = await Promise.all([
      ctx.invoke("studio_anim_presets"),
      sync(),
    ]);
    if (!life.alive) return;
    presets = data;
    if (presets.length) setGraph(presets[0]);
    else {
      draw();
      inspect();
    }
    await renderLibrary();
    if (options.asset) await openAsset(options.asset);
  });
  life.graph = () => graph;
  return life;
}
