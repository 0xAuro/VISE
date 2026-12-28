/**
 * Headless boot smoke. Stubs WebGL so StudioViewport fails closed,
 * then checks panels and modes 1–5 mount with zero uncaught errors.
 */
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { parseHTML } from "file:///C:/Users/GHOST/AppData/Local/Temp/vise-linkedom/node_modules/linkedom/esm/index.js";

const html = readFileSync(new URL("./index.html", import.meta.url), "utf8");
const { window, document } = parseHTML(html);
const errors = [];

window.addEventListener("error", (ev) => {
  errors.push(String(ev.message || ev.error || "error"));
});
window.addEventListener("unhandledrejection", (ev) => {
  errors.push("rejection " + String(ev.reason));
});

const canvas = document.getElementById("gl");
canvas.getContext = () => {
  throw new Error("headless webgl stub");
};
window.devicePixelRatio = 1;
window.requestAnimationFrame = () => 1;
window.cancelAnimationFrame = () => {};

globalThis.window = window;
globalThis.document = document;
globalThis.HTMLElement = window.HTMLElement;
globalThis.Element = window.Element;
globalThis.Node = window.Node;
globalThis.Event = window.Event;
globalThis.KeyboardEvent = window.KeyboardEvent;
globalThis.getComputedStyle = () => ({ position: "relative" });
for (const Ctor of [window.HTMLSelectElement, window.HTMLInputElement, window.HTMLTextAreaElement]) {
  if (!Ctor) continue;
  const desc = Object.getOwnPropertyDescriptor(Ctor.prototype, "value");
  if (desc && desc.set) continue;
  Object.defineProperty(Ctor.prototype, "value", {
    configurable: true,
    get() { return this.getAttribute("value") || ""; },
    set(v) { this.setAttribute("value", String(v)); },
  });
}

await import("./app.js");
await new Promise((resolve) => setTimeout(resolve, 40));

function assert(cond, msg) {
  if (!cond) throw new Error(msg);
}

assert(document.querySelector("#explorer .vs-explorer"), "ExplorerPanel did not mount");
assert(document.querySelector("#inspector .vs-inspector"), "InspectorPanel did not mount");
assert(document.querySelector(".vs-pal"), "CommandPalette did not mount");
assert(document.getElementById("console-log").textContent.includes("console ready"), "console empty");
assert(errors.length === 0, "uncaught during boot: " + errors.join(" | "));

for (const mode of [1, 2, 3, 4, 5]) {
  const btn = document.querySelector(`.mode[data-mode="${mode}"]`);
  btn.click();
  assert(btn.classList.contains("is-active"), "mode " + mode + " did not activate");
  if (mode === 3) assert(document.querySelector("#mode-stage .tstp"), "mode 3 texture panel missing");
  if (mode === 4) assert(document.querySelector("#mode-stage .ansp"), "mode 4 animation panel missing");
  if (mode === 5) assert(document.querySelector("#mode-stage .wt-stack"), "mode 5 world panel missing");
}
document.querySelector('[data-dock="textures"]').click();
assert(!document.getElementById("dock-textures").hidden, "textures dock hidden");
document.querySelector('[data-gizmo="rotate"]').click();
document.querySelector("#wire-btn").click();
document.querySelector('[data-calib="cube"]').click();

const consoleText = document.getElementById("console-log").textContent;
assert(!/Cannot read properties of undefined/.test(consoleText), consoleText);
assert(errors.length === 0, "uncaught after clicks: " + errors.join(" | "));
console.log("boot-smoke OK");
console.log(consoleText.split("\n").slice(0, 12).join("\n"));
process.exit(0);
