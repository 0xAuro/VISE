// SPDX-License-Identifier: MIT. Synthetic v5 IPC responses; never game files.
import { Reader } from "./binary.js";
const archiveChain = ["F:/gta6/Preview/packs.rpf", "#12"];
const catalog = [
  ["comet7", "Pfister Comet S2", "sports", "Sports", 4],
  ["banshee", "Bravado Banshee", "sports", "Sports", 0],
  ["emerus", "Progen Emerus", "super", "Super", 2],
  ["dominator", "Vapid Dominator", "muscle", "Muscle", 0],
  ["granger", "Declasse Granger", "suv", "SUVs", 0],
  ["bati", "Pegassi Bati 801", "motorcycle", "Motorcycles", 0],
  ["luxor", "Buckingham Luxor", "plane", "Planes", 0],
  ["maverick", "Buckingham Maverick", "helicopter", "Helicopters", 0],
  ["dinghy", "Nagasaki Dinghy", "boat", "Boats", 0],
  ["police", "Police Cruiser", "emergency", "Police & Emergency", 0],
].map(([model, displayName, id, classLabel, modPartCount], i) => ({
  model,
  displayName,
  classId: "veh_cat_" + id,
  classLabel,
  modPartCount,
  foundInGame: true,
  hash64: "0xf061c09618df81" + i.toString().padStart(2, "0"),
  archiveChain,
  entryIndex: i,
  entryName: model + ".zft",
  archiveLabel: "packs.rpf / vehicles.rpf",
  hasHandling: true,
}));
const fields = [
  {
    key: "fMass",
    label: "Vehicle Mass (kg)",
    group: "Body & Weight",
    kind: "float",
    value: 1520,
    min: 200,
    max: 12000,
    step: 10,
    description:
      "Heavier cars resist impacts but need more force to accelerate and brake.",
  },
  {
    key: "fInitialDriveForce",
    label: "Engine Pull",
    group: "Engine & Brakes",
    kind: "float",
    value: 0.32,
    min: 0.01,
    max: 2,
    step: 0.01,
    description:
      "Acceleration force at the wheels. Increase for a stronger launch.",
  },
  {
    key: "fBrakeForce",
    label: "Braking Strength",
    group: "Engine & Brakes",
    kind: "float",
    value: 1,
    min: 0.1,
    max: 4,
    step: 0.05,
    description:
      "How quickly the brakes slow the vehicle. Excessive force can lock the wheels.",
  },
  {
    key: "fTractionCurveMax",
    label: "Peak Grip",
    group: "Tires & Suspension",
    kind: "float",
    value: 2.4,
    min: 0.1,
    max: 5,
    step: 0.05,
    description:
      "Maximum tire grip before sliding. Higher values hold corners more firmly.",
  },
  {
    key: "bABS",
    label: "Anti-lock Brakes",
    group: "Tires & Suspension",
    kind: "bool",
    value: true,
    description: "Reduces wheel lockup while braking.",
  },
];
const configs = [
  "handling.meta",
  "vehicles.meta",
  "weapons.meta",
  "carcols.meta",
  "carvariations.meta",
  "timecycle.xml",
  "content.xml",
].map((name, i) => ({
  name,
  category:
    i < 2 ? "Vehicles & Physics" : i === 2 ? "Weapons" : "World & Content",
  archiveChain: ["F:/gta6/Preview/data.rpf"],
  entryIndex: i + 42,
  archiveLabel: "data.rpf",
  size: 524288,
  format: "PSO / XML",
  summary:
    i === 0
      ? "Defines mass, acceleration, braking, traction, suspension, and collision physics."
      : i === 1
        ? "Links vehicle models with handling, audio, and vehicle metadata."
        : i === 2
          ? "Controls weapon damage, range, recoil, and firing behavior."
          : "Controls " + name.replace(/\..*/, "") + " game parameters.",
  interactsWith: [
    "vehicles.meta (handlingId link)",
    "In-game systems",
    "VISE staged mods",
  ],
}));
let configItems = [
  { key: "COMET7", label: "Pfister Comet S2", fields: structuredClone(fields) },
  { key: "BANSHEE", label: "Bravado Banshee", fields: structuredClone(fields) },
];
const xml = () =>
  "<CHandlingDataMgr>\n  <HandlingData>\n" +
  configItems
    .map(
      (item) =>
        "    <Item>\n      <handlingName>" +
        item.key +
        "</handlingName>\n" +
        item.fields
          .map((f) => "      <" + f.key + ' value="' + f.value + '" />')
          .join("\n") +
        "\n    </Item>",
    )
    .join("\n") +
  "\n  </HandlingData>\n</CHandlingDataMgr>";
const state = (id, label, x, clip) => ({
  id,
  label,
  x,
  y: 100,
  dict: "custom@loco",
  clip,
  speed: 1,
  loopClip: true,
  upperBody: false,
  secondary: false,
  blendIn: 0.2,
  blendOut: 0.2,
  easing: "smoothstep",
  poseScale: 1,
  duration: 1.5,
});
const loco = {
  name: "Locomotion",
  defaultState: "idle",
  signals: [{ name: "speed", kind: "float", defaultValue: 0, min: 0, max: 1 }],
  states: [
    state("idle", "Idle", 40, "idle"),
    state("walk", "Walk", 300, "walk"),
  ],
  transitions: [
    {
      id: "t1",
      from: "idle",
      to: "walk",
      event: "",
      guards: [{ signal: "speed", op: ">", value: 0.15 }],
      blendTime: 0.25,
      priority: 1,
      exitTime: null,
      interruptible: true,
    },
    {
      id: "t2",
      from: "walk",
      to: "idle",
      event: "",
      guards: [{ signal: "speed", op: "<=", value: 0.15 }],
      blendTime: 0.25,
      priority: 1,
      exitTime: null,
      interruptible: true,
    },
  ],
};
const wave = {
  name: "Wave / Salute",
  defaultState: "idle",
  signals: [{ name: "wave", kind: "event", defaultValue: 0 }],
  states: [
    { ...state("idle", "Idle", 40, "idle"), dict: "vise_anim_smoke" },
    {
      ...state("wave", "Wave", 300, "wave"),
      dict: "vise_anim_smoke",
      upperBody: true,
      loopClip: false,
    },
  ],
  transitions: [
    {
      id: "wave",
      from: "idle",
      to: "wave",
      event: "wave",
      guards: [],
      blendTime: 0.2,
      priority: 1,
      exitTime: null,
      interruptible: true,
    },
  ],
};
const animAssets = [
  {
    name: "amb_idle_stand.zcd",
    ext: "zcd",
    archiveChain: ["F:/gta6/Preview/anim.rpf", "#3"],
    entryIndex: 12,
    archiveLabel: "anim.rpf / clip_amb.rpf",
    size: 98304,
  },
  {
    name: "locomotion.mrf",
    ext: "mrf",
    archiveChain: ["F:/gta6/Preview/anim.rpf", "#4"],
    entryIndex: 13,
    archiveLabel: "anim.rpf / networks.rpf",
    size: 32768,
  },
];
const page = (items, a) => ({
  total: items.length,
  offset: a.offset || 0,
  limit: a.limit || 80,
  items: items.slice(a.offset || 0, (a.offset || 0) + (a.limit || 80)),
});
const match = (item, q) =>
  !q || JSON.stringify(item).toLowerCase().includes(q.toLowerCase());
function aligned(payload, a) {
  const bytes = new Uint8Array(payload.slice(0)),
    r = new Reader(bytes),
    d = new DataView(bytes.buffer);
  r.text(6);
  r.u16();
  const flags = r.u32();
  r.u32();
  r.str();
  r.str();
  const n = r.u32(),
    start = r.offset,
    points = Array.from(r.floats(n * 3));
  if (flags & 1) r.floats(n * 3);
  if (flags & 2) r.floats(n * 2);
  if (flags & 4) {
    r.take(n * 8);
    r.floats(n * 4);
  }
  const count = r.u32();
  r.take(count * 4);
  const boundOffset = r.offset;
  const min = [Infinity, Infinity, Infinity],
    max = [-Infinity, -Infinity, -Infinity];
  const originalMin = [0, 1, 2].map((k) =>
      Math.min(...points.filter((_, i) => i % 3 === k)),
    ),
    originalMax = [0, 1, 2].map((k) =>
      Math.max(...points.filter((_, i) => i % 3 === k)),
    );
  const fit = a.autoFit
    ? Math.min(
        2.36 / (originalMax[0] - originalMin[0] || 1),
        4 / (originalMax[1] - originalMin[1] || 1),
        1.55 / (originalMax[2] - originalMin[2] || 1),
      )
    : 1;
  for (let i = 0; i < n; i++) {
    let v = points
      .slice(i * 3, i * 3 + 3)
      .map(
        (v, k) =>
          (v -
            (a.autoFit
              ? k === 2
                ? originalMin[k]
                : (originalMin[k] + originalMax[k]) / 2
              : 0)) *
          fit *
          (a.scale?.[k] ?? 1),
      );
    for (let axis = 0; axis < 3; axis++) {
      const angle = ((a.rotationDeg?.[axis] || 0) * Math.PI) / 180,
        c = Math.cos(angle),
        s = Math.sin(angle),
        j = (axis + 1) % 3,
        k = (axis + 2) % 3,
        t = v[j];
      v[j] = t * c - v[k] * s;
      v[k] = t * s + v[k] * c;
    }
    v = v.map((v, k) => v + (a.offset?.[k] || 0));
    for (let k = 0; k < 3; k++) {
      d.setFloat32(start + (i * 3 + k) * 4, v[k], true);
      min[k] = Math.min(min[k], v[k]);
      max[k] = Math.max(max[k], v[k]);
    }
  }
  [...min, ...max].forEach((v, i) =>
    d.setFloat32(boundOffset + i * 4, v, true),
  );
  return bytes.buffer;
}
export function partFixture(payload) {
  return aligned(payload, {
    scale: [0.85, 0.12, 0.12],
    offset: [0, 0, 0],
    rotationDeg: [0, 0, 0],
    autoFit: false,
  });
}
function lua(value) {
  if (value == null) return "nil";
  if (Array.isArray(value)) return "{ " + value.map(lua).join(", ") + " }";
  if (typeof value === "object")
    return (
      "{ " +
      Object.entries(value)
        .map(([k, v]) => "[" + JSON.stringify(k) + "] = " + lua(v))
        .join(", ") +
      " }"
    );
  return JSON.stringify(value);
}
function graphLuau(graph) {
  const params = Object.fromEntries(
    graph.signals.map((s) => [
      s.name,
      {
        type:
          s.kind === "event"
            ? "trigger"
            : s.kind === "bool"
              ? "boolean"
              : "number",
        ...(s.kind === "event" ? {} : { default: s.defaultValue }),
      },
    ]),
  );
  const states = Object.fromEntries(
    graph.states.map((s) => [
      s.id,
      {
        clip: { dict: s.dict, name: s.clip },
        loop: s.loopClip,
        rate: s.speed,
        duration: s.duration,
        blend_in: s.blendIn,
        blend_out: s.blendOut,
        ease: s.easing,
        upper_body: s.upperBody,
        secondary: s.secondary,
        pose_scale: s.poseScale,
      },
    ]),
  );
  const transitions = graph.transitions.map((t) => ({
    from: t.from,
    to: t.to,
    ...(t.event ? { trigger: t.event } : {}),
    when: t.guards.map((g) => ({ param: g.signal, op: g.op, value: g.value })),
    priority: t.priority,
    blend: t.blendTime,
    interruptible: t.interruptible,
    ...(t.exitTime == null
      ? {}
      : { has_exit_time: true, exit_time: t.exitTime }),
  }));
  return (
    '--!strict\n-- Synthetic browser preview export\nlocal AnimGraph = require("anim_graph")\nlocal graph = AnimGraph.new(' +
    lua({
      name: graph.name,
      default: graph.defaultState,
      params,
      states,
      transitions,
    }) +
    ")\nreturn graph\n-- studio-graph " +
    JSON.stringify(graph)
  );
}
export function v5Fixture(command, a, stage, mesh) {
  switch (command) {
    case "studio_list_vehicles": {
      const classes = [
        { id: "all", label: "All", count: catalog.length },
        ...catalog
          .filter(
            (v, i) => catalog.findIndex((x) => x.classId === v.classId) === i,
          )
          .map((v) => ({
            id: v.classId,
            label: v.classLabel,
            count: catalog.filter((x) => x.classId === v.classId).length,
          })),
      ];
      return {
        ...page(
          catalog.filter(
            (v) =>
              (!a.classId || a.classId === "all" || v.classId === a.classId) &&
              match(v, a.query),
          ),
          a,
        ),
        classes,
      };
    }
    case "studio_inspect_vehicle_workbench": {
      const v = catalog.find((v) => v.model === a.model) || catalog[0];
      return {
        ...v,
        parts: Array.from({ length: v.modPartCount }, (_, i) => ({
          id: "part_" + i,
          name: v.model + "_bumper_" + i + ".zdr",
          label:
            i === 0
              ? "Front Bumper 1"
              : i === 1
                ? "Rear Spoiler"
                : "Side Skirt " + i,
          slot: i === 1 ? "Spoiler" : "Bumper",
          attachBone: i === 1 ? "spoiler" : "bumper_f",
          attachPos: i === 1 ? [0, -1.7, 1.1] : [0, 2.12, 0.34],
          archiveChain: [...archiveChain, "#mods"],
          entryIndex: 18 + i,
          archiveLabel: "packs.rpf / " + v.model + "_mods.rpf",
          size: 184320,
        })),
        bones: [
          { index: 0, name: "chassis", parent: -1, pos: [0, 0, 0.65] },
          { index: 1, name: "bumper_f", parent: 0, pos: [0, 2.12, 0.34] },
          { index: 2, name: "spoiler", parent: 0, pos: [0, -1.7, 1.1] },
        ],
        configs: [
          {
            ...configs[0],
            id: "handling",
            title: "Handling Physics",
            fileName: "handling.meta",
            entryKey: "COMET7",
            fields: structuredClone(configItems[0].fields),
          },
        ],
      };
    }
    case "studio_preview_glb_vmesh1":
      return aligned(mesh(), a);
    case "studio_stage_model_replace_aligned":
      return stage(
        "model",
        a.entryIndex >= 18
          ? "Aligned vehicle part"
          : "Aligned vehicle replacement",
        a.archiveChain.join("/") + "#" + a.entryIndex,
        a.glbPath,
      );
    case "studio_list_named_entities": {
      const names =
        a.category === "peds"
          ? [
              ["jason", "Jason"],
              ["lucia", "Lucia"],
            ]
          : [
              ["w_pi_pistol", "Pistol"],
              ["w_ar_carbinerifle", "Carbine Rifle"],
            ];
      const items = names.map(([model, displayName], i) => ({
        model,
        displayName,
        classId: a.category,
        classLabel: a.category === "peds" ? "Story Characters" : "Weapons",
        foundInGame: true,
        archiveChain,
        entryIndex: i,
        entryName: model + ".zdr",
        archiveLabel: "packs.rpf / " + a.category + ".rpf",
      }));
      return {
        ...page(
          items.filter((x) => match(x, a.query)),
          a,
        ),
        classes: [{ id: "all", label: "All", count: items.length }],
      };
    }
    case "studio_list_game_configs":
      return configs.filter((c) => match(c, a.query));
    case "studio_inspect_config_doc":
      return {
        title: "Handling Physics",
        category: configs[0].category,
        summary: configs[0].summary,
        interactsWith: configs[0].interactsWith,
        tips: [
          "Stage edits to keep the original install untouched until you install the mod.",
        ],
        editable: true,
        totalItems: configItems.length,
        items: structuredClone(
          configItems.filter((i) => match(i, a.itemQuery)),
        ),
        rawXml: xml(),
      };
    case "studio_apply_config_fields": {
      const item = configItems.find((i) => i.key === a.itemKey);
      for (const u of a.updates) {
        const f = item?.fields.find((f) => f.key === u.key);
        if (f) f.value = u.value;
      }
      return {
        xmlText: xml(),
        staged: a.stage
          ? stage(
              "meta",
              "Handling config edit",
              a.archiveChain.join("/") + "#" + a.entryIndex,
              xml(),
            )
          : null,
      };
    }
    case "studio_index_anim_assets":
      return {
        ...page(
          animAssets.filter(
            (x) =>
              (!a.kind || a.kind === "all" || x.ext === a.kind) &&
              match(x, a.query),
          ),
          a,
        ),
        zcdCount: 1,
        mrfCount: 1,
      };
    case "studio_inspect_local_zcd":
    case "studio_inspect_rpf_zcd":
      return {
        name: "amb_idle_stand.zcd",
        valid: true,
        clipCount: 3,
        clips: ["idle_a", "idle_b", "look_around"].map((name, i) => ({
          name,
          hashHex: "0x1a2b3c4" + i,
          duration: 3.2 + i,
          frameCount: 96 + i * 30,
          trackCount: 42,
          boneIds: [0, 11816, 23553],
        })),
      };
    case "studio_inspect_local_mrf":
    case "studio_inspect_rpf_mrf":
      return {
        name: "locomotion.mrf",
        valid: true,
        nodeCount: 2,
        transitionCount: 2,
        parameterCount: 1,
        reportSummary: "MoVE v19 · 2 states · 2 transitions",
        graph: structuredClone(loco),
      };
    case "studio_anim_presets":
      return structuredClone([wave, loco]);
    case "studio_export_anim_graph_luau":
      return {
        ok: true,
        warnings: [],
        filename: "anim_graph.luau",
        luau: graphLuau(a.graph),
      };
    case "studio_stage_anim_graph":
      return stage(
        "script",
        "anim_graph.luau",
        "scripts/anim_graph.luau",
        graphLuau(a.graph),
      );
    case "studio_anim_live_sync":
      return {
        reachable: false,
        action: a.action,
        message: "Synthetic preview: DevBridge offline",
      };
    case "studio_build_fk_pose_luau":
      return (
        "--!strict\n-- Synthetic FK preview\nlocal bones = " +
        lua(a.bones) +
        "\nreturn bones"
      );
    case "studio_stage_fk_pose":
      if (!/^[a-zA-Z0-9_-]{1,80}$/.test(a.name))
        throw Error("Invalid pose name");
      return stage(
        "script",
        a.name + ".luau",
        "scripts/" + a.name + ".luau",
        "--!strict\n-- Synthetic FK preview\nlocal bones = " +
          lua(a.bones) +
          "\nreturn bones",
      );
    default:
      return undefined;
  }
}
