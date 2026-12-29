// SPDX-License-Identifier: MIT
import { el, button, scope, viewRoot, bytes } from "./ui.js";
export function mount(ctx, options = {}) {
  const root = viewRoot("staged"),
    life = scope(root);
  root.classList.add("pane-scroll");
  const content = el("div", "staged-content"),
    name = el("input"),
    changes = el("div", "staged-changes"),
    feedback = el("div", "inline-feedback"),
    installed = el("section", "installed-mods"),
    actions = el("div", "build-actions");
  name.value = localStorage.getItem("vise.modName") || "my-vise-mod";
  name.setAttribute("aria-label", "Mod Name");
  name.oninput = () => {
    localStorage.setItem("vise.modName", name.value);
    update();
  };
  content.append(
    el("div", "eyebrow", "MOD BUILDER"),
    el("h1", "", "Build something unboring."),
    el(
      "p",
      "home-status",
      "Your edits stay staged until you install or export them.",
    ),
  );
  const form = el("div", "mod-form"),
    label = el("label", "", "Mod Name");
  label.append(name);
  form.append(
    label,
    el(
      "div",
      "runner-target",
      "Target VISE Runner: " +
        (ctx.runner()?.label || "Choose a runner in the top bar"),
    ),
  );
  content.append(form, changes, actions, feedback, installed);
  root.append(content);
  ctx.stage.append(root);
  let busy = false;
  async function build(zip) {
    const r = ctx.runner();
    if (!/^[a-zA-Z0-9][a-zA-Z0-9_-]{0,79}$/.test(name.value)) {
      feedback.textContent =
        "Use a mod name with letters, numbers, hyphens or underscores.";
      return;
    }
    busy = true;
    update();
    feedback.textContent = zip ? "Exporting mod..." : "Installing mod...";
    try {
      const result = await ctx.invoke(
        zip ? "studio_export_staged_zip" : "studio_install_staged",
        zip
          ? { modName: name.value, outPath: null }
          : { runnerPath: r.path, modName: name.value },
      );
      if (!life.alive) return;
      if (
        result.saved === false ||
        result.installed === false ||
        result.success === false
      ) {
        feedback.textContent =
          result.error || result.message || "Canceled. No files installed.";
      } else {
        feedback.textContent = zip
          ? "Saved: " + (result.path || "VISE Mod .zip")
          : "Installed: " + name.value + " \u00b7 " + r.label;
        ctx.toast(feedback.textContent);
        if (!zip) {
          feedback.textContent +=
            " \u00b7 " + (result.reload || "DevBridge status unavailable");
          await loadInstalled();
        }
      }
    } catch (e) {
      if (life.alive) feedback.textContent = String(e.message || e);
    } finally {
      busy = false;
      if (life.alive) update();
    }
  }
  const install = button("Install & Push Live", () => build(false), "accent"),
    zip = button("Export Mod ZIP", () => build(true));
  actions.append(install, zip);
  function update() {
    install.disabled =
      busy || !ctx.state.staged.length || !ctx.runner() || !name.value.trim();
    zip.disabled = busy || !ctx.state.staged.length || !name.value.trim();
    install.textContent = busy ? "Working..." : "Install & Push Live";
  }
  function paint() {
    changes.replaceChildren();
    if (!ctx.state.staged.length) {
      const empty = el("div", "staged-empty");
      empty.append(
        el("h2", "", "No staged edits yet"),
        el(
          "p",
          "",
          "Stage vehicle parts, models, textures, configs, or animation scripts to build your VISE mod.",
        ),
      );
      const links = el("div", "card-actions");
      for (const [v, label] of [
        ["vehicles", "Vehicles"],
        ["models", "Models"],
        ["animations", "Animations"],
        ["textures", "Textures"],
        ["archives", "Archives"],
      ])
        links.append(button(label, () => ctx.show(v)));
      empty.append(links);
      changes.append(empty);
    } else {
      const header = el("div", "head-line");
      header.append(
        el("h2", "", `${ctx.state.staged.length} staged changes`),
        button("Clear All", () =>
          ctx.run(async () => {
            ctx.state.staged = await ctx.invoke("studio_clear_staged");
            await ctx.refreshStaged();
            paint();
          }),
        ),
      );
      changes.append(header);
      for (const c of ctx.state.staged) {
        const row = el("div", "staged-row"),
          text = el("div");
        text.append(el("strong", "", c.title), el("small", "muted", c.target));
        row.append(
          el(
            "span",
            "kind-chip" + (c.kind === "anim" ? " is-addon" : ""),
            c.kind === "anim"
              ? c.target.endsWith(".mrf")
                ? "MRF ADD-ON"
                : "ZCD ADD-ON"
              : c.kind === "script"
                ? "LUAU"
                : c.kind === "texture"
                  ? "DGTEX"
                  : c.kind === "model"
                    ? "GLB"
                    : "XML",
          ),
          text,
          el("span", "mono", bytes(c.sizeBytes)),
          button("Remove", () =>
            ctx.run(async () => {
              await ctx.invoke("studio_remove_staged", { id: c.id });
              await ctx.refreshStaged();
              paint();
            }),
          ),
        );
        changes.append(row);
      }
    }
    update();
  }
  async function loadInstalled() {
    installed.replaceChildren(
      el("h2", "", "Installed in " + (ctx.runner()?.label || "active runner")),
    );
    if (!ctx.runner()) {
      installed.append(
        el("p", "muted", "Select a VISE runner to inspect its mods."),
      );
      return;
    }
    try {
      const mods = await ctx.invoke("list_runner_mods", {
        runnerPath: ctx.runner().path,
      });
      if (!life.alive) return;
      if (!mods.length)
        installed.append(el("p", "muted", "No mods installed."));
      for (const m of mods) {
        const row = el("div", "installed-row");
        const meta = [
          m.kind === "package" ? "Package" : null,
          m.version ? `v${m.version}` : null,
          `${m.fileCount || 0} files`,
        ]
          .filter(Boolean)
          .join(" \u00b7 ");
        const info = el("div");
        info.append(el("strong", "", m.name || m.id), el("small", "muted", meta));
        row.append(info);
        if (m.path) {
          row.append(
            button("Open Folder", () =>
              ctx.run(() =>
                ctx.invoke("reveal_in_explorer", { path: m.path }),
              ),
            ),
          );
        }
        installed.append(row);
      }
    } catch (e) {
      if (life.alive)
        installed.append(el("p", "muted", String(e.message || e)));
    }
  }
  life.ready = (async () => {
    await ctx.refreshStaged();
    if (!life.alive) return;
    paint();
    await loadInstalled();
    if (options.installed && life.alive)
      installed.scrollIntoView({ block: "nearest" });
  })();
  return life;
}
