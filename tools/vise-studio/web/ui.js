// SPDX-License-Identifier: MIT
export const $ = (selector, root = document) => root.querySelector(selector);
export function el(tag, className = "", text) {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text !== undefined) node.textContent = String(text);
  return node;
}
export function button(text, action, className = "") {
  const node = el("button", className, text);
  node.type = "button";
  node.onclick = action;
  return node;
}
export function icon(kind = "other") {
  const paths = {
    folder: "M2 5h7l2 2h11v13H2z",
    archive: "M4 3h16v18H4z M10 3v3h4v3h-4v3h4v3h-4v3",
    texture: "M3 3h18v18H3z M3 16l5-6 4 5 3-3 6 8 M15 7h.01",
    model: "m12 2 10 5v10l-10 5-10-5V7z M2 7l10 5 10-5 M12 12v10",
    meta: "m8 7-5 5 5 5 M16 7l5 5-5 5 M14 4l-4 16",
    other: "M5 2h9l5 5v15H5z M14 2v6h5 M8 13h8 M8 17h6",
  };
  const node = document.createElementNS("http://www.w3.org/2000/svg", "svg");
  node.setAttribute("viewBox", "0 0 24 24");
  node.setAttribute("class", "icon");
  node.setAttribute("aria-hidden", "true");
  const path = document.createElementNS(node.namespaceURI, "path");
  path.setAttribute("d", paths[kind] || paths.other);
  node.append(path);
  return node;
}
export function category(entry) {
  if (entry.isDir || entry.kind === "folder") return "folder";
  const ext = (entry.ext || entry.path?.split(".").pop() || "").toLowerCase();
  if (ext === "rpf" || entry.kind === "rpf9") return "archive";
  if (
    [
      "ttpf",
      "dgtex",
      "png",
      "jpg",
      "jpeg",
      "webp",
      "bmp",
      "tga",
      "ztd",
    ].includes(ext)
  )
    return "texture";
  if (["glb", "gltf", "obj", "zdr", "zdd", "zft"].includes(ext)) return "model";
  if (
    [
      "json",
      "luau",
      "lua",
      "xml",
      "txt",
      "ini",
      "psin",
      "rbf",
      "rbf0",
      "ztyp",
      "zmap",
      "meta",
    ].includes(ext)
  )
    return "meta";
  return "other";
}
export const basename = (path) =>
  String(path || "")
    .split(/[\\/]/)
    .filter(Boolean)
    .pop() || path;
export function parentPath(path) {
  const s = String(path || "").replace(/[\\/]+$/, "");
  const i = Math.max(s.lastIndexOf("\\"), s.lastIndexOf("/"));
  return i < 0 ? null : s.slice(0, i + 1);
}
export function bytes(n) {
  if (n === undefined || n === null) return "";
  if (!n) return "0 B";
  const k = Math.min(4, Math.floor(Math.log(n) / Math.log(1024)));
  return `${(n / 1024 ** k).toFixed(k ? 1 : 0)} ${["B", "KB", "MB", "GB", "TB"][k]}`;
}
export function notice(message, error = false) {
  return el("div", `notice${error ? " error" : ""}`, message);
}
export function scope(root) {
  const cleanup = [];
  let alive = true;
  return {
    root,
    get alive() {
      return alive;
    },
    on(target, event, fn, options) {
      target.addEventListener(event, fn, options);
      cleanup.push(() => target.removeEventListener(event, fn, options));
    },
    add(fn) {
      cleanup.push(fn);
    },
    dispose() {
      if (!alive) return;
      alive = false;
      cleanup
        .splice(0)
        .reverse()
        .forEach((fn) => fn());
      root.querySelectorAll("button,input,select").forEach((n) => {
        n.onclick = n.onchange = n.oninput = null;
      });
      root.remove();
    },
  };
}
export function viewRoot(name) {
  const root = el("div", `view ${name.replaceAll("_", "-")}`);
  root.dataset.view = name;
  return root;
}
export function download(data, filename, mime = "application/octet-stream") {
  const url = URL.createObjectURL(new Blob([data], { type: mime }));
  const a = el("a");
  a.href = url;
  a.download = filename;
  a.click();
  setTimeout(() => URL.revokeObjectURL(url), 1000);
}
export async function copy(text) {
  if (!navigator.clipboard)
    throw new Error("Clipboard access requires a secure browser context.");
  await navigator.clipboard.writeText(String(text));
}
export function makeTable(headers, rows) {
  const table = el("table");
  const head = el("thead");
  const tr = el("tr");
  headers.forEach((h) => tr.append(el("th", "", h)));
  head.append(tr);
  const body = el("tbody");
  rows.forEach((values) => {
    const row = el("tr");
    values.forEach((v) => row.append(el("td", "mono", v ?? "")));
    body.append(row);
  });
  table.append(head, body);
  return table;
}
export function reportError(ctx, err) {
  ctx.log(String(err?.message || err));
}
