// SPDX-License-Identifier: MIT. Synthetic fixtures, explicitly labeled; no game assets.
import { basename, parentPath } from "./ui.js";
const root = "F:\\gta6\\GTA6.Xbox.v1.0.2.1-CYBERLEEK";
let enabled =
  new URLSearchParams(window.location?.search || "").get("demo") === "1";
const file = (name, kind, size, path = root) => ({
  name,
  path: path + "\\" + name,
  kind,
  size,
  isDir: kind === "folder",
  ext: name.split(".").pop(),
});
const fixtures = [
  file("data", "folder", 0),
  file("update", "folder", 0),
  file("anim.rpf", "rpf9", 4401234567),
  file("common.rpf", "rpf9", 42533120),
  file("ttdb_ui.ttpf", "ttpf", 845115648),
  file("preview.obj", "model", 1824),
  file("settings.json", "meta", 320),
  file("boot.bin", "other", 8192),
];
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
  width: 512 >> (i % 3),
  height: 256 >> (i % 3),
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
export async function demoInvoke(command, args = {}) {
  switch (command) {
    case "studio_bootstrap":
      return {
        build: "1.0.2.1",
        runners: [],
        defaultRoot: enabled ? root : null,
        gameDir: enabled ? root : null,
        quickPlaces: enabled
          ? [
              { id: "game", label: "Game Install", path: root },
              {
                id: "ttdb",
                label: "Texture Pools",
                path: root + "\\data\\ttdb",
              },
              { id: "mods", label: "Runner Mods", path: root + "\\mods" },
            ]
          : [],
        demo: enabled,
      };
    case "pick_folder":
      enabled = true;
      return root;
    case "pick_file":
      throw new Error(
        "Browser preview: double-click preview.obj in the sample folder, or use the desktop app to choose a local model.",
      );
    case "browse_directory":
      return {
        cwd: args.path,
        parent: parentPath(args.path),
        entries:
          args.path === root
            ? fixtures
            : args.path.endsWith("ttdb")
              ? [
                  file("ttdb_ui.ttpf", "ttpf", 845115648, args.path),
                  file("ttdb_props_2_3.ttpf", "ttpf", 958123008, args.path),
                ]
              : args.path.endsWith("data")
                ? [
                    file("ttdb", "folder", 0, args.path),
                    file("levels.rpf", "rpf9", 756212600, args.path),
                  ]
                : [],
      };
    case "inspect_asset": {
      const a =
        fixtures.find((a) => a.path === args.path) ||
        file(
          basename(args.path),
          "other",
          8192,
          parentPath(args.path)?.replace(/[\\/]$/, "") || root,
        );
      const ext = args.path.split(".").pop();
      return {
        ...a,
        joaat32: "0x0a802776",
        hash64: "0x7186c9c8a23bd001",
        magic: ext === "rpf" ? "9FPR" : ext === "ttpf" ? "RDS5" : undefined,
        version: ext === "rpf" ? "RPF9" : undefined,
        platform: ext === "rpf" ? "Xbox Series (z)" : undefined,
        summaryFields: [
          { label: "Source", value: "Synthetic browser fixture" },
        ],
        rpf:
          ext === "rpf"
            ? {
                entryCount: 265,
                tocSize: 12345,
                cryptFlag: 9,
                isEncrypted: true,
                platform: "Xbox Series (z)",
                openEntries: [],
                nestedArchives: Array.from({ length: 8 }, (_, i) => ({
                  offset: 4096 + i * 983040,
                  entryCount: 722 + i * 31,
                  tocSize: 8192 + i * 512,
                  isEncrypted: true,
                  cryptFlag: 9,
                  platform: "Xbox Series (z)",
                })),
              }
            : undefined,
        textPreview:
          ext === "json"
            ? JSON.stringify(
                {
                  build: "1.0.2.1",
                  studio: "VISE Studio v2",
                  source: "Synthetic browser preview",
                  editor: { theme: "Vice Dusk", autoFrame: true },
                },
                null,
                2,
              )
            : null,
        hexBytes: [
          57,
          70,
          80,
          82,
          ...Array.from({ length: 252 }, (_, i) => (i * 31) % 256),
        ],
        detailError: null,
      };
    }
    case "open_ttpf_pool":
      return {
        textureCount: args.path.includes("props") ? 10796 : 10013,
        magic: "RDS5",
        version: 2,
      };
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
    case "decode_ttpf_entry_vimg1":
    case "load_image_vimg1":
      return image(args);
    case "load_mesh_vmesh1":
      return fixtureMesh();
    case "read_file_hex":
      return {
        offset: args.offset,
        totalSize: 8192,
        bytes: Array.from(
          { length: Math.min(args.length, 8192 - args.offset) },
          (_, i) => (i + args.offset) % 256,
        ),
      };
    case "devbridge_ping":
      return {
        connected: false,
        detail: "Browser preview has no DevBridge connection.",
      };
    case "hash_lookup":
      return { input: args.input };
    default:
      throw new Error(
        `${command} requires the desktop backend. Browser preview does not write files or claim exports.`,
      );
  }
}
