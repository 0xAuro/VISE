// SPDX-License-Identifier: MIT. Browser-only synthetic fixtures; no game assets or file writes.
const root = "F:\\gta6\\Preview";
let enabled = new URLSearchParams(location.search).get("demo") === "1";
let staged = [];
export const previewCalls = [];
const formats = [
  "BC7_UNORM",
  "BC7_UNORM_SRGB",
  "BC1_UNORM",
  "BC3_UNORM",
  "BC5_UNORM",
];
const texture = (i) => ({
  index: i,
  keyHex: "0x" + (0x7186c9c800000000n + BigInt(i) * 7919n).toString(16),
  width: 512 >> i % 3,
  height: 256 >> i % 3,
  mipCount: 9 - (i % 3),
  formatName: formats[i % formats.length],
  dxgiFormat: 98,
  byteSize: 131072,
});
function image(args) {
  const mip = args.mipLevel || 0;
  const dim = Math.min(args.maxDim || 512, 512 >> mip);
  const h = Math.max(1, dim >> 1),
    fmt = new TextEncoder().encode("BC7_UNORM · synthetic preview");
  const out = new Uint8Array(28 + fmt.length + dim * h * 4),
    d = new DataView(out.buffer);
  out.set(new TextEncoder().encode("VIMG"));
  [1, dim, h, mip, 9, fmt.length].forEach((v, i) =>
    d.setUint32(4 + i * 4, v, true),
  );
  out.set(fmt, 28);
  for (let y = 0; y < h; y++)
    for (let x = 0; x < dim; x++) {
      const o = 28 + fmt.length + (y * dim + x) * 4;
      const ring =
        Math.abs(Math.hypot(x - dim / 2, (y - h / 2) * 1.4) - dim * 0.22) <
        dim * 0.035;
      out.set(
        ring
          ? [255, 118, 170, 255]
          : [
              Math.round(25 + (x / dim) * 35),
              Math.round(24 + (y / h) * 35),
              55,
              Math.min(255, Math.round((x / dim) * 400)),
            ],
        o,
      );
    }
  return out.buffer;
}
export function fixtureMesh() {
  const chunks = [];
  const push = (v, n) => {
    const a = new Uint8Array(n),
      d = new DataView(a.buffer);
    n === 2 ? d.setUint16(0, v, true) : d.setUint32(0, v, true);
    chunks.push(a);
  };
  const str = (s) => {
    const a = new TextEncoder().encode(s);
    push(a.length, 2);
    chunks.push(a);
  };
  const floats = (a) => {
    const b = new Uint8Array(a.length * 4),
      d = new DataView(b.buffer);
    a.forEach((v, i) => d.setFloat32(i * 4, v, true));
    chunks.push(b);
  };
  chunks.push(new TextEncoder().encode("VMESH1"));
  push(1, 2);
  push(0, 4);
  push(0, 4);
  str("Synthetic octahedron");
  str("Preview clay");
  push(6, 4);
  floats([0, 0, 1.4, 1, 0, 0, 0, 1, 0, -1, 0, 0, 0, -1, 0, 0, 0, -1.4]);
  const indices = [
    0, 1, 2, 0, 2, 3, 0, 3, 4, 0, 4, 1, 5, 2, 1, 5, 3, 2, 5, 4, 3, 5, 1, 4,
  ];
  push(indices.length, 4);
  indices.forEach((v) => push(v, 4));
  floats([-1, -1, -1.4, 1, 1, 1.4]);
  const out = new Uint8Array(chunks.reduce((n, a) => n + a.length, 0));
  let o = 0;
  chunks.forEach((a) => {
    out.set(a, o);
    o += a.length;
  });
  return out.buffer;
}

const runners = [
  {
    id: "darner-native",
    label: "Darner Native (1.1.0)",
    version: "1.1.0",
    path: "F:/VISE/Darner-Native/native",
  },
  {
    id: "darner-dev",
    label: "Darner Dev (1.2.0)",
    version: "1.2.0",
    path: "F:/VISE/Darner-Dev/native",
  },
];
const pools = [
  {
    path: root + "/data/ttdb_ui.ttpf",
    name: "ttdb_ui.ttpf",
    category: "ui",
    textureCount: 10013,
  },
  {
    path: root + "/data/ttdb_props_2_3.ttpf",
    name: "ttdb_props_2_3.ttpf",
    category: "props",
    textureCount: 10796,
  },
  {
    path: root + "/data/ttdb_peds.ttpf",
    name: "ttdb_peds.ttpf",
    category: "peds",
    textureCount: 8402,
  },
  {
    path: root + "/data/ttdb_terrain.ttpf",
    name: "ttdb_terrain.ttpf",
    category: "terrain",
    textureCount: 6219,
  },
];
const archives = [
  "levels",
  "common",
  "packs",
  "textures",
  "anim",
  "audio",
  "data",
  "update",
].map((n, i) => ({
  name: n + ".rpf",
  path: root + "/" + n + ".rpf",
  size: (i + 1) * 94837200,
  entryCount: 240 + i * 40,
}));
const models = Array.from({ length: 164 }, (_, i) => ({
  name:
    ["comet", "adder", "banshee", "s_m_y_beach", "prop_palm", "w_pi_pistol"][
      i % 6
    ] +
    (i > 5 ? "_" + i : "") +
    ["zft", "zdr", "zdd"][i % 3].replace(/^/, "."),
  ext: ["zft", "zdr", "zdd"][i % 3],
  category: ["vehicles", "vehicles", "vehicles", "peds", "props", "weapons"][
    i % 6
  ],
  archiveChain: [archives[0].path, "vehicles.rpf"],
  archiveLabel: "levels.rpf / vehicles.rpf",
  entryIndex: i,
  size: 1820400 + i * 1024,
}));
function bootstrap() {
  return {
    version: "0.3.0",
    build: "1.0.2.1",
    gameDir: enabled ? root : null,
    exeFound: enabled,
    rpfUnlocked: enabled,
    rpfCount: enabled ? 22 : 0,
    ttpfCount: enabled ? 14 : 0,
    runners,
    featuredModels: enabled
      ? models.slice(0, 3).map((m) => ({ ...m, label: m.name }))
      : [],
    ttpfPools: enabled ? pools : [],
    rpfArchives: enabled ? archives : [],
    demo: true,
  };
}
function stage(kind, title, target, source) {
  const id = kind + ":" + target;
  const item = { id, kind, title, target, source, sizeBytes: 24680 };
  staged = staged.filter((c) => c.id !== id);
  staged.push(item);
  return item;
}
export async function demoInvoke(command, args = {}) {
  previewCalls.push({ command, args });
  switch (command) {
    case "studio_bootstrap":
      return bootstrap();
    case "pick_folder":
      enabled = true;
      return root;
    case "set_game_folder":
      enabled = true;
      return bootstrap();
    case "pick_file":
      return "C:/Preview/replacement." + (args.extensions?.[0] || "glb");
    case "studio_index_models": {
      const items = models.filter(
        (m) =>
          (!args.category ||
            args.category === "all" ||
            m.category === args.category) &&
          (!args.query || m.name.includes(args.query)),
      );
      return {
        total: items.length,
        offset: args.offset,
        limit: args.limit,
        indexing: false,
        items: items.slice(args.offset, args.offset + args.limit),
      };
    }
    case "studio_inspect_rpf_model":
      return {
        name: models[args.entryIndex]?.name || "comet.zft",
        ext: "zft",
        archiveLabel: args.archiveChain.join(" / "),
        size: 1820400,
        drawableCount: 1,
        vertexCount: 6,
        triangleCount: 8,
        boneCount: 0,
        shaders: ["preview_clay"],
        textureNames: ["synthetic_preview"],
        boundsMin: [-1, -1, -1.4],
        boundsMax: [1, 1, 1.4],
      };
    case "studio_load_rpf_model_vmesh1":
    case "load_mesh_vmesh1":
      return fixtureMesh();
    case "studio_rpf_tree":
      return {
        archiveChain: args.archiveChain,
        total: 7,
        entries: [
          {
            name: "vehicles.rpf",
            ext: "rpf",
            kind: "archive",
            isArchive: true,
            entryIndex: 0,
            size: 44820123,
          },
          {
            name: "comet.zft",
            ext: "zft",
            kind: "model",
            entryIndex: 1,
            size: 1820400,
          },
          {
            name: "city_props.zdr",
            ext: "zdr",
            kind: "model",
            entryIndex: 2,
            size: 612400,
          },
          {
            name: "handling.meta",
            ext: "meta",
            kind: "meta",
            entryIndex: 3,
            size: 84200,
          },
          {
            name: "downtown.zmap",
            ext: "zmap",
            kind: "meta",
            entryIndex: 4,
            size: 32400,
          },
          {
            name: "vehicle_badges.ztd",
            ext: "ztd",
            kind: "texture",
            entryIndex: 5,
            size: 954200,
          },
          {
            name: "engine.awc",
            ext: "awc",
            kind: "audio",
            entryIndex: 6,
            size: 245000,
          },
        ],
      };
    case "studio_read_rpf_xml":
      return {
        name: args.entryIndex === 4 ? "downtown.zmap" : "handling.meta",
        ext: "meta",
        format: "XML (PSO) \u00b7 synthetic preview",
        size: 84200,
        editable: true,
        text: '<?xml version="1.0" encoding="UTF-8"?>\n<CHandlingDataMgr>\n  <HandlingData>\n    <Item type="CHandlingData">\n      <handlingName>COMET</handlingName>\n      <fMass value="1450.0" />\n      <fInitialDriveForce value="0.32" />\n      <fInitialDriveMaxFlatVel value="156.0" />\n      <fBrakeForce value="0.85" />\n    </Item>\n  </HandlingData>\n</CHandlingDataMgr>',
        hexBytes: Array.from({ length: 256 }, (_, i) => i),
      };
    case "studio_list_ztd_textures":
      return {
        textures: [
          { index: 0, name: "vehicle_badge" },
          { index: 1, name: "vehicle_normal" },
        ],
      };
    case "open_ttpf_pool":
      return { textureCount: args.path.includes("props") ? 10796 : 10013 };
    case "list_ttpf_entries": {
      let entries = Array.from(
        { length: args.path.includes("props") ? 10796 : 10013 },
        (_, i) => texture(i),
      );
      if (args.query)
        entries = entries.filter((e) =>
          e.keyHex.includes(args.query.toLowerCase().replace(/^0x/, "")),
        );
      if (args.formatFilter)
        entries = entries.filter((e) => e.formatName === args.formatFilter);
      return {
        total: entries.length,
        offset: args.offset,
        limit: args.limit,
        formats,
        entries: entries.slice(args.offset, args.offset + args.limit),
      };
    }
    case "studio_decode_ztd_texture_vimg1":
    case "decode_ttpf_entry_vimg1":
    case "load_image_vimg1":
      return image(args);
    case "studio_stage_model_replace":
      return stage(
        "model",
        "Model replacement",
        args.archiveChain.join("/") + "#" + args.entryIndex,
        args.glbPath,
      );
    case "studio_stage_texture_replace":
      return stage(
        "texture",
        "Texture replacement.dgtex",
        args.poolPath + ":" + args.keyHex,
        args.pngPath,
      );
    case "studio_stage_xml_edit":
      return stage(
        "meta",
        "handling.meta",
        args.archiveChain.join("/") + "#" + args.entryIndex,
        "Staged XML",
      );
    case "studio_list_staged":
      return [...staged];
    case "studio_remove_staged":
      staged = staged.filter((c) => c.id !== args.id);
      return [...staged];
    case "studio_clear_staged":
      staged = [];
      return [];
    case "list_runner_mods":
      return [
        {
          id: "vice-lighting",
          name: "Vice Lighting",
          version: "1.0.0",
          fileCount: 3,
        },
      ];
    case "studio_install_staged":
      return {
        installed: false,
        message: "Browser preview: install simulated. No files were written.",
      };
    case "studio_export_staged_zip":
    case "studio_export_rpf_model_glb":
    case "export_mesh_glb":
    case "export_ttpf_png":
    case "studio_export_ztd_png":
    case "studio_extract_rpf_entry":
      return { saved: false, message: "Browser preview: no files written." };
    case "devbridge_ping":
      return { connected: false };
    default:
      throw Error(command + " requires the desktop backend.");
  }
}
