// SPDX-License-Identifier: MIT
import {
  el,
  button,
  icon,
  category,
  bytes,
  basename,
  scope,
  viewRoot,
} from "./ui.js";
export function mount(ctx) {
  const root = viewRoot("explorer_list"),
    life = scope(root);
  const head = el("div", "view-head");
  head.append(
    el("div", "eyebrow", "Asset Explorer"),
    el(
      "h1",
      "",
      ctx.state.cwd === ctx.state.gameDir
        ? "Game Install"
        : basename(ctx.state.cwd),
    ),
    el(
      "div",
      "view-subtitle",
      ctx.state.demo
        ? "Synthetic preview workspace · no game files are loaded"
        : "Browse archives, texture pools, models and metadata.",
    ),
  );
  if (
    ctx.state.cwd.replace(/[\\/]$/, "") ===
    ctx.state.gameDir?.replace(/[\\/]$/, "")
  ) {
    const cards = el("div", "quick-cards");
    const texturePlace = ctx.state.quickPlaces.find((p) => p.id === "ttdb");
    const choices = [];
    if (texturePlace)
      choices.push([
        "Open Texture Pools",
        "Browse texture dictionaries",
        "texture",
        () => ctx.navigate(texturePlace.path),
      ]);
    const archive = ctx.state.entries.find((e) => category(e) === "archive");
    if (archive)
      choices.push([
        "Inspect Archives",
        "RPF9 headers & entries",
        "archive",
        () => ctx.open(archive),
      ]);
    choices.push([
      "Open 3D Model",
      "GLB, OBJ & drawables",
      "model",
      ctx.pickModel,
    ]);
    choices.forEach(([title, sub, kind, action]) => {
      const b = button("", action, "quick-card");
      const text = el("span");
      text.append(el("strong", "", title), el("small", "", sub));
      b.append(icon(kind), text);
      cards.append(b);
    });
    head.append(cards);
  }
  const summary = el("div", "list-summary");
  summary.append(
    el("span", "", `${ctx.entries.length.toLocaleString()} entries`),
    el("span", "", "Double-click to open"),
  );
  const wrap = el("div", "table-wrap pane-scroll"),
    table = el("table", "detail-table");
  const thead = el("thead"),
    tr = el("tr"),
    body = el("tbody");
  let key = "name",
    direction = 1;
  function paint() {
    body.replaceChildren();
    [...ctx.entries]
      .sort(
        (a, b) =>
          Number(b.isDir) - Number(a.isDir) ||
          direction *
            (key === "size"
              ? (a.size || 0) - (b.size || 0)
              : String(key === "kind" ? category(a) : a.name).localeCompare(
                  key === "kind" ? category(b) : b.name,
                )),
      )
      .forEach((entry) => {
        const row = el("tr", "detail-row");
        row.tabIndex = 0;
        row.dataset.path = entry.path;
        row.classList.toggle(
          "selected",
          ctx.state.selected?.path === entry.path,
        );
        const name = el("td"),
          line = el("div", "table-name");
        line.append(icon(category(entry)), el("span", "", entry.name));
        name.append(line);
        row.append(
          name,
          el(
            "td",
            "muted",
            entry.isDir
              ? "Folder"
              : (entry.ext || entry.name.split(".").pop()).toUpperCase(),
          ),
          el("td", "mono", entry.isDir ? "" : bytes(entry.size)),
        );
        life.on(row, "click", () => ctx.select(entry));
        life.on(row, "dblclick", () => ctx.open(entry));
        life.on(row, "keydown", (ev) => {
          if (ev.key === "ArrowDown" || ev.key === "ArrowUp") {
            ev.preventDefault();
            const next =
              ev.key === "ArrowDown"
                ? row.nextElementSibling
                : row.previousElementSibling;
            next?.click();
            next?.focus();
          }
          if (ev.key === "Enter") {
            ev.preventDefault();
            ctx.open(entry);
          }
        });
        body.append(row);
      });
  }
  [
    ["Name", "name"],
    ["Type", "kind"],
    ["Size", "size"],
  ].forEach(([label, k]) => {
    const th = el("th");
    th.append(
      button(label, () => {
        direction = key === k ? -direction : 1;
        key = k;
        paint();
      }),
    );
    tr.append(th);
  });
  thead.append(tr);
  table.append(thead, body);
  wrap.append(table);
  root.append(head, summary, wrap);
  paint();
  ctx.stage.append(root);
  return {
    ...life,
    select(path) {
      root
        .querySelectorAll(".detail-row")
        .forEach((n) =>
          n.classList.toggle("selected", n.dataset.path === path),
        );
    },
  };
}
