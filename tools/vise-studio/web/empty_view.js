// SPDX-License-Identifier: MIT
import { el, button, icon, scope, viewRoot } from "./ui.js";
export function mount(ctx) {
  const root = viewRoot("empty_view"),
    empty = el("div", "empty");
  empty.append(
    icon("folder"),
    el("div", "eyebrow", "VISE Studio · 1.0.2.1"),
    el("h1", "", "Your assets, in focus."),
    el(
      "p",
      "",
      "Open your GTA VI install to explore archives, inspect texture pools and work with 3D models.",
    ),
    button("Open Folder", ctx.pickFolder, "accent"),
  );
  if (ctx.state.error) empty.append(el("p", "", ctx.state.error));
  root.append(empty);
  ctx.stage.append(root);
  return scope(root);
}
