// SPDX-License-Identifier: MIT
import { el, button } from "./ui.js";
export function createPalette(actions) {
  const root = document.getElementById("palette"),
    search = document.getElementById("palette-search"),
    results = document.getElementById("palette-results");
  let active = 0,
    filtered = [],
    previous;
  function close() {
    root.hidden = true;
    previous?.focus?.();
  }
  function paint() {
    results.replaceChildren();
    filtered = actions.filter((a) =>
      a.label.toLowerCase().includes(search.value.toLowerCase()),
    );
    active = Math.min(active, Math.max(0, filtered.length - 1));
    filtered.forEach((action, i) => {
      const b = button(
        "",
        () => {
          close();
          action.run();
        },
        "palette-command",
      );
      b.classList.toggle("active", i === active);
      b.append(el("span", "", action.label), el("kbd", "", action.hint || ""));
      results.append(b);
    });
    if (!filtered.length)
      results.append(el("p", "palette-hint", "No matching commands."));
  }
  search.oninput = () => {
    active = 0;
    paint();
  };
  root.onclick = (e) => {
    if (e.target === root) close();
  };
  root.onkeydown = (e) => {
    if (e.key === "Escape") {
      e.preventDefault();
      close();
    }
    if (["ArrowDown", "ArrowUp"].includes(e.key)) {
      e.preventDefault();
      active =
        (active + (e.key === "ArrowDown" ? 1 : -1) + filtered.length) %
        Math.max(1, filtered.length);
      paint();
    }
    if (e.key === "Enter" && filtered[active]) {
      e.preventDefault();
      const action = filtered[active];
      close();
      action.run();
    }
  };
  return {
    open() {
      previous = document.activeElement;
      root.hidden = false;
      search.value = "";
      active = 0;
      paint();
      search.focus();
    },
    close,
  };
}
