// SPDX-License-Identifier: MIT
import { el, button, scope, viewRoot, basename } from "./ui.js";
import { mount as viewer } from "./texture_view.js";
export function mount(ctx, options = {}) {
  const root = viewRoot("textures"),
    life = scope(root),
    bar = el("div", "pool-bar"),
    pills = el("div", "filter-pills"),
    select = el("select"),
    host = el("div", "texture-host");
  select.setAttribute("aria-label", "Texture pool");
  let child,
    category = "all",
    active =
      options.pool ||
      ctx.state.bootstrap.ttpfPools.find((p) => p.category === "ui") ||
      ctx.state.bootstrap.ttpfPools[0];
  for (const c of ["All", "UI", "Props", "Peds", "Terrain"]) {
    const b = button(c, () => {
      category = c.toLowerCase();
      pills
        .querySelectorAll("button")
        .forEach((n) => n.classList.toggle("active", n === b));
      fill();
      if (select.value) {
        active = ctx.state.bootstrap.ttpfPools.find(
          (p) => p.path === select.value,
        );
        life.ready = open();
      } else {
        child?.dispose();
        host.replaceChildren(
          el("div", "empty", "No texture pools in this category."),
        );
        ctx.inspect(null);
      }
    });
    b.classList.toggle("active", c === "All");
    pills.append(b);
  }
  function fill() {
    select.replaceChildren();
    for (const pool of ctx.state.bootstrap.ttpfPools.filter(
      (p) => category === "all" || p.category === category,
    )) {
      const o = el(
        "option",
        "",
        `${pool.name} (${(pool.textureCount || 0).toLocaleString()})`,
      );
      o.value = pool.path;
      select.append(o);
    }
    if (active) select.value = active.path;
    if (!select.value && select.options.length) select.selectedIndex = 0;
  }
  bar.append(
    button("Browse .ztd Dictionaries", () =>
      ctx.show("archives", {
        archiveChain: [
          ctx.state.bootstrap.rpfArchives.find((a) =>
            /textures|packs/i.test(a.name),
          )?.path,
        ].filter(Boolean),
        filterKind: "texture",
      }),
    ),
    pills,
    select,
    button("Open Local .dgtex/.png", () =>
      ctx.run(async () => {
        const path = await ctx.invoke("pick_file", {
          title: "Open local texture",
          extensions: ["dgtex", "png"],
        });
        if (path) life.ready = open({ path, name: basename(path) });
      }),
    ),
  );
  root.append(bar, host);
  ctx.stage.append(root);
  async function open(local) {
    child?.dispose();
    host.replaceChildren();
    ctx.inspect(null);
    const asset = local || active;
    if (!asset) {
      host.append(
        el("div", "empty", "Choose a game folder to browse texture pools."),
      );
      return;
    }
    child = viewer({
      ...ctx,
      asset,
      stage: host,
      texture: (d) => {
        if (!life.alive) return;
        if (!d) {
          ctx.inspect(null);
          return;
        }
        ctx.inspect(
          d.keyHex || asset.name,
          {
            Pool: asset.name,
            Dimensions: `${d.width} \u00d7 ${d.height}`,
            Format: d.formatName || d.format,
            Mips: d.mipCount,
            Key: d.keyHex || "Local image",
          },
          [
            [
              "Export PNG",
              () => host.querySelector(".toolbar .accent").click(),
            ],
            ...(local
              ? []
              : [
                  [
                    "Replace with PNG",
                    () =>
                      [...host.querySelectorAll(".toolbar button")]
                        .find((b) => b.textContent === "Replace with PNG")
                        .click(),
                  ],
                ]),
          ],
        );
      },
    });
    await child.ready;
  }
  select.onchange = () => {
    active = ctx.state.bootstrap.ttpfPools.find((p) => p.path === select.value);
    life.ready = open();
  };
  fill();
  life.add(() => child?.dispose());
  life.ready = open();
  return life;
}
