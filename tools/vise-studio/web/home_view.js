// SPDX-License-Identifier: MIT
import { el, button, icon, scope, viewRoot } from "./ui.js";
export function mount(ctx) {
  const root = viewRoot("home"),
    life = scope(root),
    b = ctx.state.bootstrap;
  root.classList.add("pane-scroll");
  const content = el("div", "home-content");
  root.append(content);
  content.append(
    el("div", "eyebrow", "YOUR CREATIVE WORKSPACE"),
    el("h1", "", "What do you want to edit?"),
  );
  const unlocked = b.exeFound && b.rpfUnlocked;
  content.append(
    el(
      "p",
      "home-status",
      `GTA VI ${b.build || "1.0.2.1"} \u00b7 ${unlocked ? "RPF9 Unlocked" : "Select a game folder to get started"} \u00b7 ${b.rpfCount || 0} archives \u00b7 ${b.ttpfCount || 0} texture pools \u00b7 Runner: ${ctx.runner()?.label || "None selected"}`,
    ),
  );
  if (ctx.preview)
    content.append(
      el(
        "div",
        "preview-note",
        "Browser preview \u00b7 Synthetic demonstration assets",
      ),
    );
  const grid = el("div", "action-grid");
  const route = (v, o = {}) =>
    unlocked ? ctx.show(v, o) : ctx.run(ctx.pickFolder);
  const cards = [
    [
      "model",
      "Vehicles & 3D Models",
      "Find cars by real name, swap parts on parent bones, tune handling, or browse weapons, peds & props.",
      "Open Vehicles",
      () => route("vehicles"),
      [
        ["Open Weapons", () => route("models", { category: "weapons" })],
        ["All Models", () => route("models")],
      ],
    ],
    [
      "meta",
      "Animations",
      "Inspect & compile add-on MoVE v19 .mrf graphs, animate 3D FK keyframe .zcd clips (non-replacing), and export Luau.",
      "Open Animations",
      () => route("animations"),
    ],
    [
      "texture",
      "Browse & Replace Textures",
      "Search real textures across .ttpf pools, export PNGs, or give any texture a new look.",
      "Open Textures",
      () => route("textures"),
    ],
    [
      "archive",
      "Archives & Configs",
      "Find explained game configs, edit visual parameters, inspect placements, or explore raw RPF9 archives.",
      "Open Archives",
      () => route("archives"),
    ],
    [
      "folder",
      "Staged Mod",
      "Review vehicle parts, models, textures, config edits, and animation scripts. Install, push live, or export your mod.",
      "Open Staged Mod",
      () => route("staged"),
    ],
  ];
  for (const [kind, title, desc, label, fn, extra = []] of cards) {
    const card = el("article", "action-card");
    card.append(icon(kind), el("h2", "", title), el("p", "", desc));
    const actions = el("div", "card-actions");
    actions.append(button(label, fn, "accent"));
    for (const [eLabel, eFn] of extra) actions.append(button(eLabel, eFn));
    if (kind === "folder")
      actions.append(
        button("Open .glb / .obj", () => ctx.run(ctx.pickModel)),
        button("View Runner Mods", () =>
          ctx.show("staged", { installed: true }),
        ),
      );
    card.append(actions);
    grid.append(card);
  }
  content.append(grid, el("h2", "jump-title", "Jump right in"));
  const jumps = el("div", "jump-grid"),
    models = el("section"),
    pools = el("section");
  models.append(el("div", "eyebrow", "FEATURED GTA VI MODELS"));
  for (const m of b.featuredModels || [])
    models.append(button(m.label || m.name, () => routeModel(m), "jump-link"));
  if (!b.featuredModels?.length)
    models.append(
      el("p", "muted", "Models appear after the archives are indexed."),
    );
  function routeModel(m) {
    if (unlocked) ctx.show("models", { model: m });
    else ctx.run(ctx.pickFolder);
  }
  pools.append(el("div", "eyebrow", "QUICK TEXTURE POOLS"));
  for (const p of (b.ttpfPools || []).slice(0, 4))
    pools.append(
      button(
        `${p.category === "ui" ? "UI" : p.category === "props" ? "Prop" : p.category} Textures \u00b7 ${(p.textureCount || 0).toLocaleString()}`,
        () =>
          unlocked
            ? ctx.show("textures", { pool: p })
            : ctx.run(ctx.pickFolder),
        "jump-link",
      ),
    );
  jumps.append(models, pools);
  content.append(jumps);
  ctx.stage.append(root);
  life.ready = Promise.resolve();
  return life;
}
