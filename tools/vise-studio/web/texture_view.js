// SPDX-License-Identifier: MIT
import { decodeImage } from "./binary.js";
import { el, button, scope, viewRoot, notice, basename } from "./ui.js";
export function mount(ctx) {
  const root = viewRoot("texture_view"),
    life = scope(root),
    isPool = /\.ttpf$/i.test(ctx.asset.path),
    layout = el("div", isPool ? "texture-layout" : "view"),
    main = el("div", "texture-main");
  let offset = 0,
    total = 0,
    query = "",
    formatFilter = "",
    pageSeq = 0,
    decodeSeq = 0,
    thumbSeq = 0,
    selected = null,
    image = null,
    channel = "RGBA",
    zoom = 1,
    pan = { x: 0, y: 0 },
    fitting = true,
    drag = null,
    gridMode = true,
    pngPath = null,
    thumbObserver = null,
    resizeObserver = null,
    queryTimer;
  const rail = el("div", "texture-rail"),
    railHead = el("div", "texture-rail-head"),
    count = el("h2", "", "Loading texture pool…"),
    search = el("input"),
    formats = el("select"),
    entries = el("div", "texture-entries pane-scroll"),
    paging = el("div", "texture-paging"),
    pageLabel = el("span");
  search.placeholder = "Search 64-bit key…";
  search.setAttribute("aria-label", "Search texture key");
  formats.setAttribute("aria-label", "DXGI format filter");
  const allFormat = el("option", "", "All DXGI formats");
  allFormat.value = "";
  formats.append(allFormat);
  const modes = el("div", "segments");
  const listBtn = button("List", () => {
      gridMode = false;
      paintEntries();
    }),
    gridBtn = button("Grid", () => {
      gridMode = true;
      paintEntries();
    });
  modes.append(listBtn, gridBtn);
  const prev = button("Prev", () => {
      offset = Math.max(0, offset - 100);
      life.ready = loadPage();
    }),
    next = button("Next", () => {
      offset += 100;
      life.ready = loadPage();
    });
  paging.append(prev, pageLabel, next);
  railHead.append(
    el("div", "eyebrow", "Texture Pool"),
    count,
    search,
    formats,
    modes,
    paging,
  );
  rail.append(railHead, entries);
  if (isPool) layout.append(rail);
  layout.append(main);
  root.append(layout);
  ctx.stage.append(root);
  const toolbar = el("div", "toolbar"),
    mip = el("select");
  mip.setAttribute("aria-label", "Mip level");
  const mipLabel = el("label", "", "Mip");
  mipLabel.append(mip);
  const channels = el("div", "channel-group");
  ["RGBA", "RGB", "R", "G", "B", "A", "Normal"].forEach((c) => {
    const b = button(c, () => {
      channel = c;
      paintChannels();
      updatePixels();
      draw();
    });
    b.setAttribute("aria-label", `${c} channel`);
    channels.append(b);
  });
  const fitBtn = button("Fit", () => {
      fitting = true;
      pan = { x: 0, y: 0 };
      draw();
    }),
    actualBtn = button("1:1", () => {
      fitting = false;
      zoom = 1;
      pan = { x: 0, y: 0 };
      draw();
    }),
    exportBtn = button("Export PNG", () => ctx.run(exportPng), "accent"),
    encodeBtn = button("Replace with PNG", () => {
      encodeDrawer.hidden = !encodeDrawer.hidden;
    });
  toolbar.append(mipLabel, channels, fitBtn, actualBtn, exportBtn, encodeBtn);
  encodeBtn.disabled = !isPool;
  encodeBtn.title = isPool
    ? "Stage a PNG replacement for this texture"
    : "Choose a game pool texture to replace";
  const encodeDrawer = el("div", "encode-drawer");
  encodeDrawer.hidden = true;
  const fields = el("div", "encode-fields");
  const png = button(
    "Choose PNG...",
    () =>
      ctx.run(async () => {
        const path = await ctx.invoke("pick_file", {
          title: "Choose PNG to encode",
          extensions: ["png"],
        });
        if (path && life.alive) {
          pngPath = path;
          png.textContent = basename(path);
          png.title = path;
        }
      }),
    "encode-png",
  );
  const encodeFormat = el("select");
  ["BC1", "BC3", "BC5", "BC7"].forEach((f) => {
    const o = el("option", "", f);
    o.value = f;
    encodeFormat.append(o);
  });
  encodeFormat.value = "BC7";
  const pool = el("input");
  pool.value = isPool ? ctx.asset.path : "";
  pool.placeholder = "Target texture pool";
  pool.readOnly = true;
  const key = el("input");
  key.readOnly = true;
  key.placeholder = "0x0000000000000000";
  [
    ["Source PNG", png],
    ["Format", encodeFormat],
    ["Pool", pool],
    ["Key64", key],
  ].forEach(([label, node]) => {
    const l = el("label", "", label);
    l.append(node);
    fields.append(l);
  });
  const encodeError = notice("", true),
    encodeActions = el("div", "encode-actions");
  const saveEncode = button(
    "Stage Replacement",
    () =>
      ctx.run(async () => {
        if (
          !pngPath ||
          !pool.value.trim() ||
          !/^(?:0x)?[a-f0-9]{16}$/i.test(key.value.trim())
        ) {
          encodeError.textContent =
            "Choose a PNG, enter the target pool and a 16-digit hex key.";
          return;
        }
        saveEncode.disabled = true;
        encodeError.textContent = "";
        try {
          const result = await ctx.invoke("studio_stage_texture_replace", {
            pngPath,
            format: encodeFormat.value,
            poolPath: pool.value.trim(),
            keyHex: key.value.trim(),
          });
          if (!life.alive) return;
          await ctx.refreshStaged();
          ctx.toast("Staged: " + key.value.trim());
          encodeDrawer.hidden = true;
        } catch (e) {
          if (life.alive) encodeError.textContent = String(e.message || e);
        } finally {
          saveEncode.disabled = false;
        }
      }),
    "accent",
  );
  encodeActions.append(
    button("Cancel", () => (encodeDrawer.hidden = true)),
    saveEncode,
  );
  encodeDrawer.append(fields, encodeError, encodeActions);
  const error = notice("", true),
    surface = el("div", "image-surface"),
    canvas = el("canvas"),
    info = el("div", "image-info"),
    dimensions = el("span", "", "Loading decoded pixels…"),
    scaleInfo = el("span");
  surface.append(canvas);
  info.append(dimensions, scaleInfo);
  main.append(toolbar, encodeDrawer, error, surface, info);
  const source = el("canvas");
  const off = () => source.getContext("2d");
  const target = () => canvas.getContext("2d");
  let pageEntries = [];
  exportBtn.disabled = true;
  mip.disabled = true;
  function paintChannels() {
    channels.querySelectorAll("button").forEach((b) => {
      b.classList.toggle("active", b.textContent === channel);
      b.setAttribute("aria-pressed", String(b.textContent === channel));
    });
  }
  function updatePixels() {
    if (!image) return;
    source.width = image.width;
    source.height = image.height;
    const context = off();
    if (!context) return;
    const out = context.createImageData(image.width, image.height);
    out.data.set(image.rgba);
    if (channel !== "RGBA") {
      for (let i = 0; i < out.data.length; i += 4) {
        if (["R", "G", "B", "A"].includes(channel)) {
          const value = image.rgba[i + { R: 0, G: 1, B: 2, A: 3 }[channel]];
          out.data[i] = out.data[i + 1] = out.data[i + 2] = value;
        } else if (channel === "Normal") {
          const x = image.rgba[i] / 127.5 - 1,
            y = image.rgba[i + 1] / 127.5 - 1;
          out.data[i + 2] = Math.round(
            (Math.sqrt(Math.max(0, 1 - x * x - y * y)) * 0.5 + 0.5) * 255,
          );
        }
        out.data[i + 3] = 255;
      }
    }
    context.putImageData(out, 0, 0);
  }
  function draw() {
    if (!life.alive) return;
    const dpr = Math.min(2, window.devicePixelRatio || 1),
      w = Math.max(1, surface.clientWidth || 1),
      h = Math.max(1, surface.clientHeight || 1);
    canvas.width = Math.round(w * dpr);
    canvas.height = Math.round(h * dpr);
    const context = target();
    if (!context) return;
    context.setTransform(dpr, 0, 0, dpr, 0, 0);
    context.clearRect(0, 0, w, h);
    if (!image) return;
    if (fitting)
      zoom = Math.max(
        0.001,
        Math.min((w - 32) / image.width, (h - 32) / image.height),
      );
    context.imageSmoothingEnabled = zoom < 2;
    context.drawImage(
      source,
      (w - image.width * zoom) / 2 + pan.x,
      (h - image.height * zoom) / 2 + pan.y,
      image.width * zoom,
      image.height * zoom,
    );
    scaleInfo.textContent = `${Math.round(zoom * 100)}%`;
    fitBtn.classList.toggle("active", fitting);
    actualBtn.classList.toggle("active", !fitting && zoom === 1);
  }
  function fail(e) {
    if (!life.alive) return;
    error.textContent = String(e.message || e);
    ctx.log(error.textContent);
    dimensions.textContent = "Decode unavailable";
  }
  function setMips(entry, img) {
    mip.replaceChildren();
    const count = entry?.mipCount || img.mipCount,
      width = entry?.width || img.width * 2 ** img.mip,
      height = entry?.height || img.height * 2 ** img.mip;
    for (let i = 0; i < count; i++) {
      const o = el(
        "option",
        "",
        `Mip ${i} (${Math.max(1, width >> i)}×${Math.max(1, height >> i)})`,
      );
      o.value = String(i);
      mip.append(o);
    }
    mip.value = String(img.mip);
    mip.disabled = !isPool;
  }
  async function selectEntry(entry, mipLevel = 0, reset = true) {
    selected = entry;
    const id = ++decodeSeq;
    entries
      .querySelectorAll(".texture-entry")
      .forEach((n) =>
        n.classList.toggle(
          "selected",
          Number(n.dataset.index) === entry?.index,
        ),
      );
    if (entry) {
      key.value = entry.keyHex;
      ctx.texture({ ...entry, decodedMip: undefined });
    }
    error.textContent = "";
    dimensions.textContent = "Decoding…";
    exportBtn.disabled = mip.disabled = true;
    try {
      const payload = await ctx.invoke(
        isPool ? "decode_ttpf_entry_vimg1" : "load_image_vimg1",
        isPool
          ? {
              path: ctx.asset.path,
              index: entry.index,
              mipLevel,
              maxDim: reset ? 2048 : null,
            }
          : { path: ctx.asset.path },
      );
      if (!life.alive || id !== decodeSeq) return;
      image = decodeImage(payload);
      if (reset) {
        pan = { x: 0, y: 0 };
        fitting = true;
      }
      setMips(entry, image);
      updatePixels();
      draw();
      exportBtn.disabled = false;
      dimensions.textContent = `${image.width} × ${image.height} · ${entry?.formatName || image.format}`;
      ctx.texture({
        ...image,
        ...entry,
        rgba: undefined,
        decodedMip: image.mip,
      });
      ctx.log(
        `Decoded ${entry?.keyHex || ctx.asset.name} · ${image.width} × ${image.height} · Mip ${image.mip}`,
      );
    } catch (e) {
      if (life.alive && id === decodeSeq) {
        image = null;
        draw();
        fail(e);
      }
    }
  }
  async function exportPng() {
    if (!image) return;
    if (isPool) {
      const r = await ctx.invoke("export_ttpf_png", {
        path: ctx.asset.path,
        index: selected.index,
        mipLevel: image.mip,
        outPath: null,
      });
      if (life.alive)
        ctx.log(r.saved ? `Exported ${r.path}` : "PNG export canceled");
    } else {
      const a = el("a");
      a.download = ctx.asset.name.replace(/\.[^.]+$/, ".png");
      a.href = source.toDataURL("image/png");
      a.click();
      ctx.log("PNG download started");
    }
  }
  let thumbQueue = [],
    thumbBusy = 0;
  const thumbCache = new Map();
  function pump() {
    while (thumbBusy < 4 && thumbQueue.length && life.alive) {
      const task = thumbQueue.shift();
      if (task.generation !== thumbSeq) continue;
      thumbBusy++;
      (async () => {
        try {
          const cacheKey = task.entry.index;
          let img = thumbCache.get(cacheKey);
          if (!img) {
            img = decodeImage(
              await ctx.invoke("decode_ttpf_entry_vimg1", {
                path: ctx.asset.path,
                index: task.entry.index,
                mipLevel: null,
                maxDim: 96,
              }),
            );
            if (thumbCache.size > 200)
              thumbCache.delete(thumbCache.keys().next().value);
            thumbCache.set(cacheKey, img);
          }
          if (!life.alive || task.generation !== thumbSeq) return;
          const c = task.canvas;
          c.width = img.width;
          c.height = img.height;
          const c2 = c.getContext("2d");
          if (c2) {
            const pixels = c2.createImageData(img.width, img.height);
            pixels.data.set(img.rgba);
            c2.putImageData(pixels, 0, 0);
          }
        } catch (e) {
          if (life.alive && task.generation === thumbSeq)
            task.canvas.title = String(e.message || e);
        } finally {
          thumbBusy--;
          pump();
        }
      })();
    }
  }
  function paintEntries() {
    thumbSeq++;
    thumbQueue = [];
    thumbObserver?.disconnect();
    entries.replaceChildren();
    entries.classList.toggle("grid", gridMode);
    listBtn.classList.toggle("active", !gridMode);
    gridBtn.classList.toggle("active", gridMode);
    listBtn.setAttribute("aria-pressed", String(!gridMode));
    gridBtn.setAttribute("aria-pressed", String(gridMode));
    const generation = thumbSeq;
    if (gridMode && window.IntersectionObserver) {
      thumbObserver = new window.IntersectionObserver(
        (items) => {
          items.forEach((item) => {
            if (item.isIntersecting) {
              const c = item.target;
              thumbObserver.unobserve(c);
              const entry = pageEntries.find(
                (e) => e.index === Number(c.dataset.index),
              );
              thumbQueue.push({ entry, canvas: c, generation });
            }
          });
          pump();
        },
        { root: entries, rootMargin: "120px" },
      );
    }
    pageEntries.forEach((entry, i) => {
      const row = button(
        "",
        () => {
          life.ready = selectEntry(entry);
        },
        "texture-entry",
      );
      row.title = `${entry.keyHex} | ${entry.width} x ${entry.height} | ${entry.formatName} | ${entry.mipCount} mips`;
      row.dataset.index = String(entry.index);
      row.classList.toggle("selected", entry.index === selected?.index);
      if (gridMode) {
        const thumb = el("canvas");
        thumb.setAttribute("aria-label", `Texture ${entry.keyHex}`);
        thumb.dataset.index = String(entry.index);
        row.append(thumb);
        if (thumbObserver) thumbObserver.observe(thumb);
        else if (i < 12) thumbQueue.push({ entry, canvas: thumb, generation });
      }
      row.append(
        el("span", "key", entry.keyHex),
        el("small", "", `${entry.width}×${entry.height} · ${entry.formatName}`),
      );
      entries.append(row);
    });
    if (!pageEntries.length)
      entries.append(el("div", "inspector-empty", "No matching texture keys."));
    pump();
  }
  async function loadPage() {
    const id = ++pageSeq;
    prev.disabled = next.disabled = true;
    count.textContent = "Loading texture pool…";
    try {
      const p = await ctx.invoke("list_ttpf_entries", {
        path: ctx.asset.path,
        offset,
        limit: 100,
        query: query || null,
        formatFilter: formatFilter || null,
      });
      if (!life.alive || id !== pageSeq) return;
      total = p.total;
      pageEntries = p.entries;
      count.textContent = `${total.toLocaleString()} textures`;
      const value = formats.value;
      formats.replaceChildren();
      const o = el("option", "", "All DXGI formats");
      o.value = "";
      formats.append(o);
      p.formats.forEach((f) => {
        const opt = el("option", "", f);
        opt.value = f;
        formats.append(opt);
      });
      formats.value = value;
      pageLabel.textContent = `Page ${Math.floor(offset / 100) + 1} of ${Math.max(1, Math.ceil(total / 100))}`;
      prev.disabled = offset === 0;
      next.disabled = offset + 100 >= total;
      paintEntries();
      if (pageEntries.length) await selectEntry(pageEntries[0]);
      else {
        ++decodeSeq;
        selected = null;
        image = null;
        exportBtn.disabled = true;
        ctx.texture(null);
        draw();
        dimensions.textContent = "No matching textures";
      }
    } catch (e) {
      if (life.alive && id === pageSeq) {
        count.textContent = "Pool unavailable";
        fail(e);
      }
    }
  }
  search.oninput = () => {
    clearTimeout(queryTimer);
    queryTimer = setTimeout(() => {
      query = search.value.trim().toLowerCase();
      offset = 0;
      life.ready = loadPage();
    }, 180);
  };
  formats.onchange = () => {
    formatFilter = formats.value;
    offset = 0;
    life.ready = loadPage();
  };
  mip.onchange = () => {
    life.ready = selectEntry(selected, Number(mip.value), false);
  };
  life.on(
    canvas,
    "wheel",
    (e) => {
      e.preventDefault();
      if (!image) return;
      const before = zoom;
      fitting = false;
      zoom = Math.max(0.02, Math.min(64, zoom * Math.exp(-e.deltaY * 0.0015)));
      const rect = canvas.getBoundingClientRect(),
        x = e.clientX - rect.left - surface.clientWidth / 2,
        y = e.clientY - rect.top - surface.clientHeight / 2;
      pan = {
        x: x - ((x - pan.x) * zoom) / before,
        y: y - ((y - pan.y) * zoom) / before,
      };
      draw();
    },
    { passive: false },
  );
  life.on(canvas, "pointerdown", (e) => {
    drag = { x: e.clientX, y: e.clientY };
    canvas.setPointerCapture?.(e.pointerId);
  });
  life.on(canvas, "pointermove", (e) => {
    if (!drag) return;
    fitting = false;
    pan.x += e.clientX - drag.x;
    pan.y += e.clientY - drag.y;
    drag = { x: e.clientX, y: e.clientY };
    draw();
  });
  ["pointerup", "pointercancel", "lostpointercapture"].forEach((type) =>
    life.on(canvas, type, () => (drag = null)),
  );
  if (window.ResizeObserver) {
    resizeObserver = new window.ResizeObserver(draw);
    resizeObserver.observe(surface);
  } else life.on(window, "resize", draw);
  life.add(() => {
    ++decodeSeq;
    ++pageSeq;
    ++thumbSeq;
    clearTimeout(queryTimer);
    thumbQueue = [];
    thumbCache.clear();
    thumbObserver?.disconnect();
    resizeObserver?.disconnect();
    image = null;
    source.width = source.height = 1;
    canvas.width = canvas.height = 1;
  });
  paintChannels();
  life.ready = (async () => {
    try {
      if (isPool) {
        await ctx.invoke("open_ttpf_pool", { path: ctx.asset.path });
        if (life.alive) await loadPage();
      } else await selectEntry(null);
    } catch (e) {
      fail(e);
    }
  })();
  return life;
}
