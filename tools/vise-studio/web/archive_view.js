// SPDX-License-Identifier: MIT
import { el, button, bytes, makeTable, notice, scope, viewRoot } from "./ui.js";
export function mount(ctx) {
  const root = viewRoot("archive_view"),
    life = scope(root),
    a = ctx.asset,
    r = a.rpf;
  const head = el("div", "view-head");
  head.append(
    el("div", "eyebrow", "Archive · " + (a.magic || "RPF")),
    el("h1", "", a.name),
  );
  const actions = el("div", "toolbar");
  actions.append(
    button("View Hex", () => ctx.switchView("document_view", "hex")),
    button("Reveal in Explorer", () =>
      ctx.run(() => ctx.invoke("reveal_in_explorer", { path: a.path })),
    ),
  );
  root.append(head, actions);
  if (r) {
    const facts = el("div", "facts");
    [
      ["Entries", r.entryCount?.toLocaleString()],
      ["TOC Size", r.tocSize !== undefined ? bytes(r.tocSize) : null],
      ["Platform", r.platform],
      [
        "Encryption",
        r.isEncrypted
          ? `Sealed 0x${Number(r.cryptFlag ?? 9)
              .toString(16)
              .padStart(2, "0")}`
          : "Open",
      ],
    ]
      .filter(([, v]) => v !== null && v !== undefined)
      .forEach(([k, v]) => {
        const f = el("div", "fact");
        f.append(el("small", "", k), el("span", "", v));
        facts.append(f);
      });
    head.append(facts);
    if (r.isEncrypted) {
      const n = notice(
        "The archive table of contents is sealed. Entry names and contents are unavailable. Embedded RPF9 headers discovered by the backend are listed below.",
      );
      n.prepend(el("strong", "", "Sealed archive"));
      root.append(n);
    }
    const wrap = el("div", "table-wrap pane-scroll");
    if (r.openEntries?.length) {
      let key = "name",
        direction = 1;
      const entries = [...r.openEntries];
      const table = makeTable([], []),
        thead = el("thead"),
        tr = el("tr"),
        body = table.querySelector("tbody");
      function paint() {
        body.replaceChildren();
        entries.sort(
          (a, b) =>
            direction *
            (typeof a[key] === "number"
              ? a[key] - b[key]
              : String(a[key] ?? "").localeCompare(String(b[key] ?? ""))),
        );
        entries.forEach((e) => {
          const row = el("tr");
          [
            e.name || e.hash64,
            e.isDir ? "Folder" : e.type || "",
            e.offset !== undefined ? "0x" + Number(e.offset).toString(16) : "",
            e.storedSize,
            e.uncompressedSize,
            e.codec,
          ].forEach((v) => row.append(el("td", "mono", v ?? "")));
          body.append(row);
        });
      }
      [
        ["Name / Hash64", "name"],
        ["Type", "type"],
        ["Offset", "offset"],
        ["Stored", "storedSize"],
        ["Uncompressed", "uncompressedSize"],
        ["Codec", "codec"],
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
      table.querySelector("thead").replaceWith(thead);
      wrap.append(table);
      paint();
    } else if (r.nestedArchives?.length) {
      wrap.append(
        el(
          "h2",
          "list-summary",
          `Nested RPF9 Archives · ${r.nestedArchives.length}`,
        ),
        makeTable(
          ["Offset", "Entry Count", "TOC Size", "Platform", "Encryption"],
          r.nestedArchives.map((n) => [
            "0x" + Number(n.offset).toString(16).padStart(8, "0"),
            n.entryCount?.toLocaleString(),
            bytes(n.tocSize),
            n.platform,
            n.isEncrypted
              ? `Sealed 0x${Number(n.cryptFlag ?? 9)
                  .toString(16)
                  .padStart(2, "0")}`
              : "Open",
          ]),
        ),
      );
    } else
      wrap.append(
        notice(
          r.isEncrypted
            ? "No nested archive headers were returned."
            : "No readable entries were returned by the backend.",
        ),
      );
    root.append(wrap);
  } else
    root.append(
      notice(
        a.detailError || "No archive header was returned by the backend.",
        true,
      ),
    );
  ctx.stage.append(root);
  return life;
}
