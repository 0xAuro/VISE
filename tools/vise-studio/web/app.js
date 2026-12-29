// SPDX-License-Identifier: MIT
import { invoke, preview } from "./ipc.js";
import { el, button, icon } from "./ui.js";
import { mount as home } from "./home_view.js";
import { mount as vehicles } from "./vehicles_view.js";
import { mount as animations } from "./anim_view.js";
import { mount as models } from "./models_view.js";
import { mount as textures } from "./textures_view.js";
import { mount as archives } from "./archives_view.js";
import { mount as staged } from "./staged_view.js";
const $ = (s) => document.querySelector(s);
const state = {
  view: "home",
  booting: true,
  bootstrap: {
    runners: [],
    ttpfPools: [],
    rpfArchives: [],
    featuredModels: [],
  },
  staged: [],
  runnerId: localStorage.getItem("vise.runner") || "",
  modelCount: null,
};
let current,
  navigation = 0,
  toastTimer;
const destinations = [
  ["home", "Home", "folder"],
  ["models", "Models", "model"],
  ["animations", "Animations", "meta"],
  ["textures", "Textures", "texture"],
  ["archives", "Archives", "archive"],
  ["staged", "Staged Mod", "meta"],
];
function log(message) {
  const line = String(message?.message || message);
  $("#status-text").textContent = line;
  $("#console").append(el("div", "", line));
}
function toast(message) {
  $("#toast").textContent = message;
  $("#toast").hidden = false;
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => ($("#toast").hidden = true), 4500);
  log(message);
}
async function run(fn) {
  try {
    return await fn();
  } catch (e) {
    toast(String(e?.message || e));
  }
}
function runner() {
  return state.bootstrap.runners?.find((r) => r.id === state.runnerId) || null;
}
function nav() {
  $("#destinations").replaceChildren();
  for (const [id, label, kind] of destinations) {
    const b = button("", () => show(id), "nav-item");
    b.dataset.nav = id;
    b.setAttribute("aria-current", id === state.view ? "page" : "false");
    b.append(icon(kind), el("span", "", label));
    const count =
      id === "staged"
        ? state.staged.length
        : id === "models"
          ? state.modelCount
          : id === "textures"
            ? state.bootstrap.ttpfCount
            : id === "archives"
              ? state.bootstrap.rpfCount
              : null;
    if (count) {
      b.append(
        el(
          "small",
          "badge " + (id === "staged" ? "pink" : ""),
          count.toLocaleString(),
        ),
      );
    }
    $("#destinations").append(b);
  }
}
function inspect(title, facts, actions = []) {
  const node = $("#inspector");
  node.replaceChildren();
  node.hidden = !title;
  if (!title) return;
  node.append(
    el("div", "eyebrow", "ASSET INSPECTOR"),
    el("h2", "inspector-name", title),
  );
  const dl = el("dl", "inspector-facts");
  for (const [k, v] of Object.entries(facts)) {
    dl.append(
      el("dt", "", k),
      el("dd", "", Array.isArray(v) ? v.join(" \u00b7 ") : (v ?? "--")),
    );
  }
  node.append(dl);
  const a = el("div", "inspector-actions");
  actions.forEach(([text, fn]) =>
    a.append(
      button(text, () => run(fn), text.startsWith("Export") ? "accent" : ""),
    ),
  );
  node.append(a);
}
async function refreshStaged() {
  state.staged = await invoke("studio_list_staged");
  nav();
}
async function pickFolder() {
  const path = await invoke("pick_folder");
  if (!path) return;
  await bootstrap(await invoke("set_game_folder", { path }));
  await show("home");
}
async function pickModel() {
  const path = await invoke("pick_file", {
    title: "Open local 3D model",
    extensions: ["glb", "obj"],
  });
  if (path) await show("models", { external: path });
}
async function bootstrap(data) {
  state.bootstrap = {
    runners: [],
    ttpfPools: [],
    rpfArchives: [],
    featuredModels: [],
    ...data,
  };
  state.bootstrap.rpfArchives = state.bootstrap.rpfArchives.filter((a) =>
    /\.rpf$/i.test(a.name),
  );
  state.bootstrap.ttpfPools = state.bootstrap.ttpfPools.filter((a) =>
    /\.ttpf$/i.test(a.name),
  );
  const unlocked = data.exeFound && data.rpfUnlocked;
  $("#runtime").textContent = unlocked ? "RPF9 Unlocked" : "Select Game Folder";
  $("#runtime").className = unlocked ? "runtime-ok" : "runtime-cta";
  $("#runtime").onclick = () => run(pickFolder);
  $("#runner").replaceChildren();
  for (const r of state.bootstrap.runners) {
    const o = el("option", "", r.label);
    o.value = r.id;
    $("#runner").append(o);
  }
  if (!state.bootstrap.runners.some((r) => r.id === state.runnerId))
    state.runnerId = state.bootstrap.runners[0]?.id || "";
  $("#runner").value = state.runnerId;
  nav();
}
async function show(view = "home", options = {}) {
  const id = ++navigation;
  current?.dispose();
  current = null;
  $("#stage").replaceChildren();
  inspect(null);
  state.view = view === "vehicles" ? "models" : view;
  nav();
  const ctx = {
    state,
    invoke,
    run,
    log,
    toast,
    inspect,
    show,
    runner,
    refreshStaged,
    pickModel,
    pickFolder,
    stage: $("#stage"),
    preview,
    updateCounts: () => nav(),
  };
  const life = (
    { home, vehicles, models, animations, textures, archives, staged }[view] ||
    home
  )(ctx, options);
  current = life;
  window.__VISE_STUDIO__.current = life;
  await life.ready;
  if (id === navigation)
    log(
      preview
        ? "Browser preview \u00b7 Synthetic assets \u00b7 " +
            (view === "vehicles"
              ? "Vehicles"
              : destinations.find((d) => d[0] === state.view)?.[1])
        : "Ready \u00b7 " +
            (view === "vehicles"
              ? "Vehicles"
              : destinations.find((d) => d[0] === state.view)?.[1]),
    );
}
function palette(open) {
  $("#palette").hidden = !open;
  if (open) {
    $("#palette input").value = "";
    renderCommands("");
    $("#palette input").focus();
  }
}
function renderCommands(q) {
  $("#palette-results").replaceChildren();
  for (const [id, label] of destinations.filter((d) =>
    d[1].toLowerCase().includes(q.toLowerCase()),
  ))
    $("#palette-results").append(
      button(
        label,
        () => {
          palette(false);
          show(id);
        },
        "palette-command",
      ),
    );
}
$("#palette input").oninput = (e) => renderCommands(e.target.value);
$("#palette-close").onclick = () => palette(false);
$("#commands").onclick = () => palette(true);
document.addEventListener("keydown", (e) => {
  if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "k") {
    e.preventDefault();
    palette($("#palette").hidden);
  }
  if (e.key === "Escape") palette(false);
});
$("#console-toggle").onclick = () =>
  ($("#console").hidden = !$("#console").hidden);
$("#runner-mods").onclick = () => show("staged", { installed: true });
$("#theme").onclick = () => {
  const on = document.documentElement.dataset.theme !== "midnight";
  document.documentElement.dataset.theme = on ? "midnight" : "vice-dusk";
  $("#theme").setAttribute("aria-pressed", String(on));
};
$("#runner").onchange = () => {
  state.runnerId = $("#runner").value;
  localStorage.setItem("vise.runner", state.runnerId);
  show(state.view);
};
window.__VISE_STUDIO__ = { state, show, current: null, refreshStaged };
await show("home");
try {
  await bootstrap(await invoke("studio_bootstrap"));
} catch (e) {
  await bootstrap({});
  toast(String(e.message || e));
}
try {
  await refreshStaged();
} catch (e) {
  log(String(e.message || e));
}
state.booting = false;
await show(state.view);
invoke("devbridge_ping")
  .then((s) => {
    $("#bridge").textContent =
      "DevBridge \u00b7 " +
      (s.connected || s.live || s.status === "live" ? "Live" : "Offline");
  })
  .catch(() => {});
