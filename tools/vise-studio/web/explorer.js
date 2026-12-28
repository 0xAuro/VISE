// SPDX-License-Identifier: MIT
import { el, button, icon, category, bytes } from "./ui.js";
export function createExplorer(host, ctx) {
  host.replaceChildren();
  const head = el("div", "explorer-head");
  head.append(el("h2", "section-title", "Quick Places"));
  const places = el("div", "quick-places");
  head.append(places);
  const search = el("input");
  search.id = "file-search";
  search.placeholder = "Search name or hex hash…";
  search.setAttribute("aria-label", "Search current directory");
  const filters = el("div", "type-filters");
  head.append(search, filters);
  const caption = el("div", "explorer-caption");
  const count = el("span");
  caption.append(el("span", "", "Explorer"), count);
  const list = el("div", "file-list pane-scroll");
  host.append(head, caption, list);
  let query = "",
    filter = "All",
    entries = [],
    selected = null,
    seq = 0;
  const hashCache = new Map();
  let directory = "";
  const types = {
    All: null,
    Archives: "archive",
    Textures: "texture",
    Models: "model",
    Meta: "meta",
  };
  Object.entries(types).forEach(([label]) => {
    const b = button(label, () => {
      filter = label;
      paint();
      ctx.onFilter();
    });
    filters.append(b);
  });
  const filtered = () =>
    entries.filter((e) => {
      const name = String(e.name).toLowerCase(),
        q = query.toLowerCase().replace(/^0x/, "");
      const cached = hashCache.get(e.path);
      const hashes = [
        e.hash64,
        e.joaat32,
        e.joaat,
        e.name,
        cached?.hash64,
        cached?.joaat32,
      ]
        .filter((v) => v !== undefined)
        .map((v) =>
          typeof v === "number" ? v.toString(16) : String(v).toLowerCase(),
        );
      const match =
        !query ||
        name.includes(query.toLowerCase()) ||
        hashes.some((h) => h.includes(q));
      return match && (!types[filter] || category(e) === types[filter]);
    });
  function paint() {
    list.replaceChildren();
    filters.querySelectorAll("button").forEach((b) => {
      b.classList.toggle("active", b.textContent === filter);
      b.setAttribute("aria-pressed", String(b.textContent === filter));
    });
    const rows = filtered();
    count.textContent = rows.length;
    rows.forEach((entry) => {
      const row = button("", () => ctx.select(entry), "file-row");
      row.title = entry.name;
      row.dataset.path = entry.path;
      row.classList.toggle("selected", selected === entry.path);
      row.append(
        icon(category(entry)),
        el("span", "name", entry.name),
        el("span", "size", entry.isDir ? "" : bytes(entry.size)),
      );
      row.ondblclick = () => ctx.open(entry);
      row.onkeydown = (ev) => {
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
      };
      list.append(row);
    });
    if (!rows.length)
      list.append(
        el(
          "div",
          "inspector-empty",
          entries.length
            ? "No matching entries."
            : "Open a folder to explore assets.",
        ),
      );
  }
  search.oninput = async () => {
    query = search.value;
    paint();
    ctx.onFilter();
    const id = ++seq;
    if (/^(?:0x)?[a-f0-9]{8,16}$/i.test(query)) {
      try {
        const queue = entries.filter((entry) => !hashCache.has(entry.path));
        // Hash only the current folder, lazily, with four IPC requests in flight.
        await Promise.all(
          Array.from({ length: 4 }, async () => {
            while (queue.length && id === seq) {
              const entry = queue.shift();
              const result = await ctx.invoke("hash_lookup", {
                input: entry.name,
              });
              if (id !== seq) return;
              hashCache.set(entry.path, result);
            }
          }),
        );
        if (id === seq) {
          paint();
          ctx.onFilter();
        }
      } catch (e) {
        ctx.log(String(e));
      }
    }
  };
  return {
    filtered,
    focus: () => search.focus(),
    update(state) {
      if (directory !== state.cwd) {
        directory = state.cwd;
        hashCache.clear();
        seq++;
      }
      entries = state.entries;
      selected = state.selected?.path;
      places.replaceChildren();
      (state.quickPlaces || []).forEach((p) => {
        const b = button("", () => ctx.navigate(p.path));
        b.title = p.path;
        b.append(
          icon(p.id === "ttdb" ? "texture" : "folder"),
          el("span", "", p.label),
        );
        places.append(b);
      });
      paint();
    },
    select(path) {
      selected = path;
      list
        .querySelectorAll(".file-row")
        .forEach((r) =>
          r.classList.toggle("selected", r.dataset.path === path),
        );
    },
    clearFilter() {
      query = "";
      filter = "All";
      search.value = "";
      seq++;
    },
    move(delta) {
      const rows = filtered();
      if (!rows.length) return;
      const i = rows.findIndex((e) => e.path === selected);
      ctx.select(rows[Math.max(0, Math.min(rows.length - 1, i + delta))]);
    },
  };
}
