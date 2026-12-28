// SPDX-License-Identifier: MIT
import { el, button, scope, viewRoot, notice } from "./ui.js";
export function mount(ctx) {
  const root = viewRoot("document_view"),
    life = scope(root),
    a = ctx.asset;
  const hasText = a.textPreview !== undefined && a.textPreview !== null;
  let mode = ctx.mode || (hasText ? "text" : "hex"),
    offset = 0,
    total = a.size || 0,
    seq = 0;
  const head = el("div", "view-head");
  head.append(el("div", "eyebrow", "Document"), el("h1", "", a.name));
  const toolbar = el("div", "toolbar"),
    content = el("div", "document-content pane-scroll"),
    footer = el("div", "document-footer"),
    info = el("span"),
    paging = el("div");
  const error = notice("", true);
  let textButton;
  if (a.textPreview !== undefined && a.textPreview !== null) {
    textButton = button("Text / Meta", () => {
      mode = "text";
      paint();
    });
    toolbar.append(textButton);
  }
  const hexButton = button("Hex + ASCII", () => {
      mode = "hex";
      paint();
    }),
    wrapButton = button("Wrap", () => {
      content.classList.toggle("wrap");
      wrapButton.classList.toggle("active");
    });
  toolbar.append(hexButton, wrapButton);
  const prev = button("Prev 2KB", () => {
      offset = Math.max(0, offset - 2048);
      load();
    }),
    next = button("Next 2KB", () => {
      offset += 2048;
      load();
    });
  paging.append(prev, next);
  footer.append(info, paging);
  root.append(head, toolbar, error, content, footer);
  ctx.stage.append(root);
  let page = {
    offset: a.hexOffset || 0,
    totalSize: total,
    bytes: a.hexBytes || [],
  };
  function renderHex() {
    content.replaceChildren();
    const data = page.bytes || [];
    for (let i = 0; i < data.length; i += 16) {
      const row = el("div", "hex-line"),
        line = data.slice(i, i + 16);
      row.append(
        el(
          "span",
          "hex-offset",
          (page.offset + i).toString(16).padStart(8, "0"),
        ),
        el(
          "span",
          "hex-bytes",
          Array.from(line, (b) => b.toString(16).padStart(2, "0")).join(" "),
        ),
        el(
          "span",
          "hex-ascii",
          Array.from(line, (b) =>
            b >= 32 && b <= 126 ? String.fromCharCode(b) : ".",
          ).join(""),
        ),
      );
      content.append(row);
    }
    if (!data.length && a.hexPreview) {
      content.textContent = a.hexPreview;
      info.textContent = "Backend hex prefix · range reading unavailable";
    } else
      info.textContent = `${page.offset.toLocaleString()}–${(page.offset + data.length).toLocaleString()} of ${(page.totalSize || total).toLocaleString()} bytes`;
    prev.disabled = offset === 0;
    next.disabled = offset + data.length >= page.totalSize || !data.length;
  }
  async function load() {
    const id = ++seq;
    prev.disabled = next.disabled = true;
    try {
      const result = await ctx.invoke("read_file_hex", {
        path: a.path,
        offset,
        length: 2048,
      });
      if (!life.alive || id !== seq) return;
      page = result;
      error.textContent = "";
      renderHex();
    } catch (e) {
      if (!life.alive || id !== seq) return;
      error.textContent = String(e.message || e);
      offset = page.offset;
      renderHex();
      next.disabled = true;
    }
  }
  function paint() {
    seq++;
    life.mode = mode;
    textButton?.classList.toggle("active", mode === "text");
    hexButton.classList.toggle("active", mode === "hex");
    paging.hidden = mode !== "hex";
    wrapButton.hidden = mode !== "text";
    if (mode === "text") {
      content.textContent =
        typeof a.textPreview === "string"
          ? a.textPreview
          : JSON.stringify(a.textPreview, null, 2);
      info.textContent = "Text preview from inspect_asset";
      error.textContent = "";
    } else {
      renderHex();
      life.ready = load();
    }
    queueMicrotask(() => {
      if (life.alive) ctx.refreshChrome?.();
    });
  }
  paint();
  return life;
}
