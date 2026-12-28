// SPDX-License-Identifier: MIT
export function createConsole() {
  const drawer = document.getElementById("console"),
    output = document.getElementById("console-log"),
    toggle = document.getElementById("console-toggle");
  const lines = [];
  function log(message) {
    const text = String(message);
    lines.push(`${new Date().toLocaleTimeString()}  ${text}`);
    if (lines.length > 500) lines.shift();
    output.textContent = lines.join("\n");
    document.getElementById("status-text").textContent = text;
    output.scrollTop = output.scrollHeight;
  }
  function toggleConsole() {
    drawer.hidden = !drawer.hidden;
    toggle.setAttribute("aria-expanded", String(!drawer.hidden));
    toggle.textContent = drawer.hidden ? "Console ↑" : "Console ↓";
  }
  toggle.onclick = toggleConsole;
  document.getElementById("clear-console").onclick = () => {
    lines.length = 0;
    output.textContent = "";
  };
  return { log, toggle: toggleConsole };
}
