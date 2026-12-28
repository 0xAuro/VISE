// SPDX-License-Identifier: MIT
import { el, button, icon, category, bytes, copy, notice } from "./ui.js";
export function renderInspector(host, report, texture, ctx) {
  host.replaceChildren(el("h2", "section-title", "Inspector"));
  if (!report) {
    host.append(
      el(
        "div",
        "inspector-empty",
        "Select an asset to inspect its identity, format and header.",
      ),
    );
    return;
  }
  const mark = el("div", "asset-icon");
  mark.append(icon(category(report)));
  host.append(
    mark,
    el("h2", "inspector-name", report.name),
    el("div", "inspector-kind", report.kind),
  );
  function section(title, fields) {
    const valid = fields.filter(
      ([, v]) => v !== undefined && v !== null && v !== "",
    );
    if (!valid.length) return;
    const block = el("section", "inspector-section"),
      dl = el("dl");
    block.append(el("h3", "", title), dl);
    valid.forEach(([label, value, canCopy]) => {
      const dd = el(
        "dd",
        /Hash|JOAAT|Key/.test(label)
          ? "hash"
          : label === "Path"
            ? "path-value"
            : "",
        value,
      );
      if (canCopy) dd.append(button("Copy", () => ctx.run(() => copy(value))));
      dl.append(el("dt", "", label), dd);
    });
    host.append(block);
  }
  section("IDENTITY", [
    ["Name", report.name],
    ["Kind", report.kind],
    ["Size", report.size !== undefined ? bytes(report.size) : null],
    ["JOAAT32", report.joaat32],
    ["Hash64", report.hash64],
    ["Path", report.path, true],
  ]);
  section("FORMAT & HEADER", [
    ["Magic", report.magic],
    ["Version", report.version],
    ["Platform", report.platform],
    ...(report.summaryFields || []).map((f) => [f.label, f.value]),
  ]);
  if (texture)
    section("TEXTURE", [
      ["Key64", texture.keyHex, true],
      [
        "Dimensions",
        texture.width && texture.height
          ? `${texture.width} × ${texture.height}`
          : null,
      ],
      ["Format", texture.formatName || texture.format],
      ["Mip Count", texture.mipCount],
      ["Decoded Mip", texture.decodedMip],
    ]);
  if (report.detailError) {
    const n = notice(report.detailError, true);
    n.classList.add("inspector-notice");
    host.append(n);
  }
  const actions = el("div", "inspector-actions");
  actions.append(button("Copy Path", () => ctx.run(() => copy(report.path))));
  const hash = report.hash64 || report.joaat32;
  if (hash)
    actions.append(button("Copy Hash", () => ctx.run(() => copy(hash))));
  actions.append(
    button("Reveal in Explorer", () =>
      ctx.run(() => ctx.invoke("reveal_in_explorer", { path: report.path })),
    ),
  );
  host.append(actions);
}
