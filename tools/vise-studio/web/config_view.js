// SPDX-License-Identifier: MIT
import { el, button, scope } from "./ui.js";
export function guide(doc) {
  const banner = el("section", "config-guide");
  banner.append(
    el("div", "eyebrow", doc.category || "CONFIG GUIDE"),
    el("h3", "", doc.title || "Game configuration"),
    el(
      "p",
      "muted",
      doc.summary || "Inspect game parameters and their original XML.",
    ),
  );
  const links = el("div", "interaction-pills");
  if (doc.interactsWith?.length) {
    links.append(el("small", "", "Interacts with:"));
    for (const text of doc.interactsWith)
      links.append(el("span", "pill", text));
  }
  banner.append(links);
  if (doc.tips?.length) {
    const tips = el("details");
    tips.append(el("summary", "", "Editing tips"));
    for (const tip of doc.tips) tips.append(el("p", "muted", tip));
    banner.append(tips);
  }
  return banner;
}
export function fieldsEditor(fields, onChange = () => {}) {
  const root = el("div", "config-fields"),
    inputs = new Map();
  let group = "";
  for (const f of fields || []) {
    if (group !== f.group) {
      group = f.group;
      root.append(el("h3", "field-group", group || "Parameters"));
    }
    const row = el("label", "explained-field"),
      input = el("input");
    input.setAttribute("aria-label", f.label || f.key);
    input.dataset.field = f.key;
    input.type =
      f.kind === "bool" ? "checkbox" : f.kind === "string" ? "text" : "number";
    if (["float", "int"].includes(f.kind)) {
      input.required = true;
      input.step = f.kind === "int" ? "1" : "any";
    }
    if (f.kind === "bool") input.checked = !!f.value;
    else input.value = f.value ?? "";
    for (const key of ["min", "max", "step"])
      if (f[key] != null) input[key] = f[key];
    if (f.kind === "int") input.step = "1";
    const initial = f.kind === "bool" ? !!f.value : (f.value ?? "");
    const markDirty = () => {
      const current = f.kind === "bool" ? input.checked : input.value;
      row.classList.toggle("is-dirty", String(current) !== String(initial));
    };
    let slider;
    if (["float", "int"].includes(f.kind) && f.min != null && f.max != null) {
      slider = el("input");
      slider.type = "range";
      slider.min = f.min;
      slider.max = f.max;
      slider.step = f.step ?? (f.kind === "int" ? 1 : 0.01);
      slider.value = f.value;
      slider.setAttribute("aria-label", (f.label || f.key) + " slider");
      slider.oninput = () => {
        input.value = slider.value;
        markDirty();
        onChange();
      };
    }
    input.oninput = () => {
      if (slider) slider.value = input.value;
      markDirty();
      onChange();
    };
    row.append(el("span", "", f.label || f.key), input);
    if (slider) row.append(slider);
    row.append(el("small", "muted", f.description || f.key));
    root.append(row);
    inputs.set(f.key, { f, input, slider, row, initial });
  }
  return {
    root,
    updates: () =>
      [...inputs].map(([key, { f, input }]) => ({
        key,
        value:
          f.kind === "bool"
            ? input.checked
            : f.kind === "string"
              ? input.value
              : Number(input.value),
      })),
    reset: () => {
      for (const { f, input, slider, row, initial } of inputs.values()) {
        if (f.kind === "bool") input.checked = !!initial;
        else input.value = initial;
        if (slider) slider.value = initial;
        row.classList.remove("is-dirty");
      }
      onChange();
    },
    valid: () =>
      [...inputs.values()].every(({ input }) => input.checkValidity()),
  };
}
export function mountConfig(ctx, host, doc, args, onXml = () => {}) {
  const life = scope(host),
    search = el("input"),
    items = el("div", "config-items"),
    panel = el("div", "config-parameters"),
    layout = el("div", "config-layout");
  let request = 0,
    timer;
  search.placeholder = "Find a vehicle, weapon, or Item";
  search.setAttribute("aria-label", "Search config items");
  items.append(search);
  layout.append(items, panel);
  host.append(layout);
  function select(item) {
    panel.replaceChildren(el("h3", "", item.label || item.title || item.key));
    const fields = fieldsEditor(item.fields);
    panel.append(fields.root);
    const status = el("p", "inline-feedback"),
      stage = button(
        "Stage Config Edit",
        () =>
          ctx.run(async () => {
            if (!fields.valid()) {
              status.textContent = "Check parameter ranges before staging.";
              return;
            }
            stage.disabled = true;
            try {
              const result = await ctx.invoke("studio_apply_config_fields", {
                ...args,
                itemKey: item.key,
                updates: fields.updates(),
                stage: true,
              });
              if (!life.alive) return;
              onXml(result.xmlText);
              await ctx.refreshStaged();
              status.textContent = "Config edit staged.";
            } finally {
              stage.disabled = false;
            }
          }),
        "accent",
      );
    stage.disabled = doc.editable === false;
    const reset = button("Reset to Stock", () => {
      fields.reset();
      status.textContent = "Reverted fields to stock values.";
    });
    panel.append(stage, reset, status);
  }
  function render(data) {
    items.querySelectorAll("button,p").forEach((n) => n.remove());
    items.append(
      el(
        "p",
        "muted",
        `${data.items?.length || 0} of ${data.totalItems || 0} Items`,
      ),
    );
    for (const item of data.items || [])
      items.append(
        button(
          item.label || item.title || item.key,
          () => select(item),
          "model-row",
        ),
      );
    if (data.items?.length) select(data.items[0]);
    else
      panel.replaceChildren(
        el(
          "p",
          "muted",
          "No matching editable Items. Raw XML remains available.",
        ),
      );
  }
  search.oninput = () => {
    clearTimeout(timer);
    const id = ++request;
    timer = setTimeout(
      () =>
        ctx.run(async () => {
          const data = await ctx.invoke("studio_inspect_config_doc", {
            ...args,
            itemQuery: search.value || null,
          });
          if (life.alive && id === request) render(data);
        }),
      180,
    );
  };
  life.add(() => {
    ++request;
    clearTimeout(timer);
  });
  render(doc);
  return life;
}
