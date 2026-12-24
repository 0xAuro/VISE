/* VISE Manager — Frontend Controller */
(() => {
  "use strict";

  const state = {
    data: null,
    view: "home",
    mods: { plugins: [], scripts: [] },
    modsFilter: "all",
    modsQuery: "",
    presets: { presets: [], conflicts: [] },
    conflictsExpanded: false,
    config: null,
    configSubtab: "guided",
    guidedDraft: {},
    rawDraft: "",
    configDirty: false,
    logs: { exists: false, path: "", lines: [], summary: {} },
    logsLevel: "ALL",
    logsQuery: "",
    logsLive: false,
    logsTimer: null,
    uiSounds: localStorage.getItem("vise_ui_sounds") !== "0",
  };

  let audioCtx = null;

  function playClick(pitch = 520, duration = 0.025) {
    if (!state.uiSounds) return;
    try {
      const Ctx = window.AudioContext || window.webkitAudioContext;
      if (!Ctx) return;
      if (!audioCtx) audioCtx = new Ctx();
      if (audioCtx.state === "suspended") audioCtx.resume();
      const osc = audioCtx.createOscillator();
      const gain = audioCtx.createGain();
      osc.type = "triangle";
      osc.frequency.setValueAtTime(pitch, audioCtx.currentTime);
      osc.frequency.exponentialRampToValueAtTime(pitch * 0.58, audioCtx.currentTime + duration);
      gain.gain.setValueAtTime(0.032, audioCtx.currentTime);
      gain.gain.exponentialRampToValueAtTime(0.0001, audioCtx.currentTime + duration);
      osc.connect(gain);
      gain.connect(audioCtx.destination);
      osc.start();
      osc.stop(audioCtx.currentTime + duration);
    } catch (_) {}
  }

  function api() {
    return window.pywebview && window.pywebview.api ? window.pywebview.api : null;
  }

  async function callApi(method, ...args) {
    const bridge = api();
    if (!bridge || typeof bridge[method] !== "function") {
      return { ok: false, error: "Desktop bridge unavailable" };
    }
    try {
      return await bridge[method](...args);
    } catch (err) {
      return { ok: false, error: String(err) };
    }
  }

  const $ = (sel) => document.querySelector(sel);
  const $$ = (sel) => Array.from(document.querySelectorAll(sel));

  function esc(str) {
    return String(str ?? "")
      .replace(/&/g, "&amp;")
      .replace(/</g, "&lt;")
      .replace(/>/g, "&gt;")
      .replace(/"/g, "&quot;");
  }

  function showToast(message, tone = "info") {
    const stack = $("#toast-stack");
    const el = document.createElement("div");
    el.className = `toast ${tone}`;
    el.innerHTML = `<span class="toast-dot"></span><span>${esc(message)}</span>`;
    stack.appendChild(el);
    setTimeout(() => {
      el.style.opacity = "0";
      el.style.transform = "translateY(8px)";
      el.style.transition = "all 180ms ease";
      setTimeout(() => el.remove(), 200);
    }, 3400);
  }

  function launcherAvatar(launcher) {
    const low = (launcher || "").toLowerCase();
    if (low.includes("bogdy") || low.includes("victory")) return { cls: "la-bogdy", text: "B" };
    if (low.includes("vodka")) return { cls: "la-vodka", text: "V" };
    if (low.includes("darner") || low.includes("larp") || low.includes("hustler")) return { cls: "la-darner", text: "N" };
    if (low.includes("revictory")) return { cls: "la-revictory", text: "R" };
    return { cls: "la-custom", text: (launcher || "C")[0].toUpperCase() };
  }

  function statusTone(status) {
    if (status === "up_to_date" || status === "installed") return "ok";
    if (status === "update_available") return "warn";
    return "none";
  }

  function activeRunner() {
    if (!state.data || !state.data.installs.length) return null;
    return state.data.installs.find((i) => i.id === state.data.active_id) || state.data.installs[0];
  }

  // ---------------------------------------------------------------------------
  // Theme & Global State Rendering
  // ---------------------------------------------------------------------------

  function applyTheme(theme) {
    const resolved = theme === "midnight" ? "midnight" : "vice-dusk";
    document.documentElement.setAttribute("data-theme", resolved);
    $("#theme-quick-label").textContent = resolved === "midnight" ? "Midnight" : "Vice Dusk";
    $$(".theme-option").forEach((btn) => {
      btn.classList.toggle("active", btn.dataset.themePick === resolved);
    });
  }

  function renderGlobalState() {
    const data = state.data;
    if (!data) return;

    $("#app-version").textContent = `v${data.app.version}`;
    applyTheme(data.settings.theme);
    $("#pref-auto-check").checked = Boolean(data.settings.auto_check_updates);
    $("#pref-ui-sounds").checked = state.uiSounds;

    // Busy indicators
    $("#rail-busy").hidden = !data.busy;
    $("#rail-busy-text").textContent = data.busy_label || "Working...";
    $("#activity-pulse").hidden = !data.busy;
    $("#drawer-status").textContent = data.busy ? data.busy_label || "Working..." : "Idle";
    $("#btn-check-updates").classList.toggle("spinning", data.busy && /update|check/i.test(data.busy_label || ""));

    // Manager self-update banner
    const mrel = data.manager_release;
    const banner = $("#self-update-banner");
    banner.hidden = !mrel;
    if (mrel) {
      $("#self-update-text").textContent = `VISE Manager v${mrel.version} is ready`;
      $("#btn-apply-self-update").textContent = mrel.is_frozen ? "Update & Relaunch" : "View Release";
    }

    // Active runner switcher in titlebar
    const active = activeRunner();
    const dot = $("#switcher-dot");
    if (active) {
      dot.className = `runner-pill-dot ${statusTone(active.status)}`;
      $("#switcher-name").textContent = active.title;
      $("#switcher-ver").textContent = active.version ? `v${active.version}` : "No VISE";
    } else {
      dot.className = "runner-pill-dot none";
      $("#switcher-name").textContent = "Add runner folder";
      $("#switcher-ver").textContent = "";
    }

    // Nav badges
    const modBadge = $("#badge-mods");
    if (active && active.plugin_count + active.script_count > 0) {
      modBadge.textContent = String(active.plugin_count + active.script_count);
      modBadge.hidden = false;
    } else {
      modBadge.hidden = true;
    }
    $("#badge-conflicts").hidden = !(data.conflict_count > 0);

    renderRunnerPopover();
    renderHome();
    renderActivity();
  }

  function renderRunnerPopover() {
    const list = $("#runner-popover-list");
    const installs = (state.data && state.data.installs) || [];
    if (!installs.length) {
      list.innerHTML = `<div class="empty-inline" style="padding:12px">No installations detected yet.</div>`;
      return;
    }
    list.innerHTML = installs
      .map((inst) => {
        const av = launcherAvatar(inst.launcher);
        const isAct = inst.id === state.data.active_id;
        const ver = inst.version ? `VISE ${inst.version}` : "VISE not installed";
        const tone = statusTone(inst.status);
        return `
          <button type="button" class="pop-runner-item ${isAct ? "active" : ""}" data-select-runner="${esc(inst.id)}">
            <span class="launcher-avatar ${av.cls}">${av.text}</span>
            <div class="pop-runner-info">
              <div class="pop-runner-title">${esc(inst.title)}</div>
              <div class="pop-runner-meta">${esc(inst.launcher)} · ${esc(ver)}</div>
            </div>
            <span class="runner-pill-dot ${tone}"></span>
          </button>`;
      })
      .join("");
  }

  // ---------------------------------------------------------------------------
  // View: Home
  // ---------------------------------------------------------------------------

  function renderHome() {
    const data = state.data;
    if (!data) return;
    const active = activeRunner();
    const release = data.release;
    const hero = $("#hero-card");

    if (!active) {
      hero.innerHTML = `
        <div class="empty-state" style="border:none;background:transparent;padding:24px 12px">
          <h3>Connect your GTA VI runner</h3>
          <p>Point VISE Manager to your Bogdy, VODKA, Darner, ReVictory, or custom runner folder to install and keep VISE updated.</p>
          <button type="button" class="btn btn-primary" id="hero-empty-add">
            <svg class="ic ic-15" viewBox="0 0 24 24"><path d="M12 5v14M5 12h14"/></svg>
            Add runner folder
          </button>
        </div>`;
      const addBtn = $("#hero-empty-add");
      if (addBtn) addBtn.onclick = () => addCustomRunner();
    } else {
      const tone = statusTone(active.status);
      const statusText =
        active.status === "update_available" && release
          ? `Update ${active.version || "?"} → ${release.version}`
          : active.status === "up_to_date"
          ? `Up to date · ${active.version}`
          : active.status === "installed"
          ? "Installed"
          : "Not installed";

      const primaryIsUpdate = !active.installed || active.needs_update;
      const primaryLabel = !active.installed
        ? release
          ? `Install VISE ${release.version}`
          : "Install VISE"
        : active.needs_update && release
        ? `Update to ${release.version}`
        : "Launch Runner";

      const primaryBtn = primaryIsUpdate
        ? `<button type="button" class="btn btn-primary" id="hero-primary-btn" ${data.busy ? "disabled" : ""}>
             <svg class="ic ic-16" viewBox="0 0 24 24"><path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4"/><path d="m7 10 5 5 5-5M12 15V3"/></svg>
             ${esc(primaryLabel)}
           </button>
           <button type="button" class="btn btn-secondary" id="hero-launch-btn" ${!active.has_exe ? "disabled" : ""}>
             <svg class="ic ic-15" viewBox="0 0 24 24"><polygon points="6 4 20 12 6 20 6 4"/></svg>
             Launch
           </button>`
        : `<button type="button" class="btn btn-primary" id="hero-launch-btn" ${!active.has_exe ? "disabled" : ""}>
             <svg class="ic ic-15" viewBox="0 0 24 24"><polygon points="6 4 20 12 6 20 6 4"/></svg>
             Launch Runner
           </button>`;

      const errorHtml =
        active.manifest_error && active.installed
          ? `<div class="hero-error">Manifest note: ${esc(active.manifest_error)}</div>`
          : "";

      hero.innerHTML = `
        <div class="hero-top">
          <div class="hero-badges">
            <span class="tag-pill accent">${esc(active.launcher)}</span>
            ${active.is_default ? `<span class="tag-pill">Default</span>` : ""}
            ${active.is_custom ? `<span class="tag-pill">Custom</span>` : ""}
          </div>
          <span class="status-chip ${tone}">${esc(statusText)}</span>
        </div>

        <h1 class="hero-title">${esc(active.title)}</h1>

        <div class="hero-path-row">
          <button type="button" class="path-chip" id="hero-copy-path" title="Click to copy path">
            <svg class="ic ic-13" viewBox="0 0 24 24"><rect x="9" y="9" width="13" height="13" rx="2"/><path d="M5 15H4a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h9a2 2 0 0 1 2 2v1"/></svg>
            <span>${esc(active.runner_dir)}</span>
          </button>
          <button type="button" class="icon-btn" id="hero-open-folder" title="Open runner folder">
            <svg class="ic ic-16" viewBox="0 0 24 24"><path d="M22 19a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h5l2 3h9a2 2 0 0 1 2 2z"/></svg>
          </button>
        </div>

        <div class="hero-stats">
          <span class="hero-stat"><strong>${active.version ? `v${esc(active.version)}` : "Not installed"}</strong> VISE</span>
          <span class="hero-stat-sep"></span>
          <span class="hero-stat"><strong>${active.plugin_count}</strong> active plugin${active.plugin_count === 1 ? "" : "s"}</span>
          <span class="hero-stat-sep"></span>
          <span class="hero-stat"><strong>${active.script_count}</strong> script${active.script_count === 1 ? "" : "s"}</span>
          <span class="hero-stat-sep"></span>
          <span class="hero-stat">GTA VI <strong>${esc(active.target_build)}</strong></span>
        </div>

        ${errorHtml}

        <div class="hero-actions">
          <div class="hero-actions-left">${primaryBtn}</div>
          <div class="hero-actions-right">
            <label class="proxy-control" title="Toggle xinput1_4.dll proxy">
              <span>VISE Proxy</span>
              <span class="switch switch-sm">
                <input type="checkbox" id="hero-proxy-toggle" ${active.proxy_enabled ? "checked" : ""} ${!active.has_proxy_files ? "disabled" : ""}>
                <span class="switch-track"></span>
              </span>
            </label>
            <div class="overflow-wrap">
              <button type="button" class="icon-btn" id="hero-more-btn" title="More actions">
                <svg class="ic ic-16" viewBox="0 0 24 24"><circle cx="5" cy="12" r="1.5" fill="currentColor"/><circle cx="12" cy="12" r="1.5" fill="currentColor"/><circle cx="19" cy="12" r="1.5" fill="currentColor"/></svg>
              </button>
              <div class="overflow-menu" id="hero-overflow-menu" hidden>
                <button type="button" class="overflow-item" id="ov-reinstall" ${!active.installed || data.busy ? "disabled" : ""}>
                  <svg class="ic ic-14" viewBox="0 0 24 24"><path d="M21 12a9 9 0 1 1-2.64-6.36"/><path d="M21 3v6h-6"/></svg>
                  Reinstall VISE
                </button>
                <button type="button" class="overflow-item danger" id="ov-uninstall" ${!active.installed || data.busy ? "disabled" : ""}>
                  <svg class="ic ic-14" viewBox="0 0 24 24"><path d="M3 6h18M8 6V4h8v2M19 6l-1 14H6L5 6"/></svg>
                  Uninstall VISE...
                </button>
                ${
                  active.is_custom
                    ? `<button type="button" class="overflow-item danger" id="ov-remove-custom">
                         <svg class="ic ic-14" viewBox="0 0 24 24"><path d="M18 6 6 18M6 6l12 12"/></svg>
                         Remove custom folder
                       </button>`
                    : ""
                }
              </div>
            </div>
          </div>
        </div>
      `;

      $("#hero-copy-path").onclick = () => copyPath(active.runner_dir);
      $("#hero-open-folder").onclick = () => callApi("open_path", active.runner_dir);
      const pBtn = $("#hero-primary-btn");
      if (pBtn) pBtn.onclick = () => runUpdate(active.id, false);
      const lBtn = $("#hero-launch-btn");
      if (lBtn) lBtn.onclick = () => runLaunch(active.id);
      $("#hero-proxy-toggle").onchange = async (e) => {
        playClick(e.target.checked ? 620 : 420);
        const res = await callApi("set_proxy_enabled", e.target.checked, active.id);
        if (!res.ok) {
          showToast(res.error || "Could not toggle proxy", "error");
          e.target.checked = !e.target.checked;
        } else {
          state.data = res.state;
          renderGlobalState();
          showToast(`VISE proxy ${res.enabled ? "enabled" : "disabled"}`, "success");
        }
      };
      $("#hero-more-btn").onclick = (e) => {
        e.stopPropagation();
        playClick(480);
        $("#hero-overflow-menu").hidden = !$("#hero-overflow-menu").hidden;
      };
      $("#ov-reinstall").onclick = () => {
        $("#hero-overflow-menu").hidden = true;
        runUpdate(active.id, true);
      };
      $("#ov-uninstall").onclick = () => {
        $("#hero-overflow-menu").hidden = true;
        confirmUninstall(active);
      };
      const rmBtn = $("#ov-remove-custom");
      if (rmBtn) {
        rmBtn.onclick = async () => {
          $("#hero-overflow-menu").hidden = true;
          const res = await callApi("remove_custom_runner", active.id);
          if (res.ok) {
            state.data = res.state;
            renderGlobalState();
            showToast("Custom runner removed", "info");
          }
        };
      }
    }

    // Installations Bento Card
    const installs = data.installs;
    $("#installs-count").textContent = String(installs.length);
    const updateAllBtn = $("#btn-update-all");
    updateAllBtn.hidden = data.update_count < 2;
    updateAllBtn.disabled = data.busy;
    $("#btn-update-all-label").textContent = `Update all (${data.update_count})`;

    const listEl = $("#install-list");
    if (!installs.length) {
      listEl.innerHTML = `<div class="empty-inline" style="padding:14px 8px">No GTA VI runner installations detected automatically.</div>`;
    } else {
      listEl.innerHTML = installs
        .map((inst) => {
          const av = launcherAvatar(inst.launcher);
          const isAct = inst.id === data.active_id;
          const tone = statusTone(inst.status);
          const verLabel = inst.version ? `v${inst.version}` : "No VISE";
          const actionBtn =
            !inst.installed || inst.needs_update
              ? `<button type="button" class="icon-btn" data-quick-update="${esc(inst.id)}" title="${inst.installed ? "Update VISE" : "Install VISE"}" ${data.busy ? "disabled" : ""}>
                   <svg class="ic ic-15" viewBox="0 0 24 24"><path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4"/><path d="m7 10 5 5 5-5M12 15V3"/></svg>
                 </button>`
              : `<button type="button" class="icon-btn" data-quick-launch="${esc(inst.id)}" title="Launch runner" ${!inst.has_exe ? "disabled" : ""}>
                   <svg class="ic ic-14" viewBox="0 0 24 24"><polygon points="6 4 20 12 6 20 6 4"/></svg>
                 </button>`;
          return `
            <div class="install-row ${isAct ? "active" : ""}" data-row-runner="${esc(inst.id)}">
              <span class="launcher-avatar ${av.cls}">${av.text}</span>
              <div class="install-info">
                <div class="install-name-line">
                  <span class="install-name">${esc(inst.title)}</span>
                  ${inst.is_default ? `<span class="tag-pill" style="font-size:9.5px;padding:1px 6px">Default</span>` : ""}
                </div>
                <div class="install-sub">
                  <span>${esc(inst.launcher)}</span>
                  <span>·</span>
                  <span class="install-ver">${esc(verLabel)}</span>
                </div>
              </div>
              <div class="install-right">
                <span class="runner-pill-dot ${tone}" title="${esc(inst.status_label)}"></span>
                ${actionBtn}
              </div>
            </div>`;
        })
        .join("");
    }

    // Latest Release Bento Card
    const tagEl = $("#release-tag");
    const metaEl = $("#release-meta");
    const bodyEl = $("#release-body");
    const footerEl = $("#release-footer");
    if (!release) {
      tagEl.hidden = true;
      metaEl.textContent = "";
      bodyEl.innerHTML = `<div class="empty-inline">Check for updates to load the latest VISE release details.</div>`;
      footerEl.hidden = true;
    } else {
      tagEl.textContent = release.tag;
      tagEl.hidden = false;
      metaEl.textContent = [release.published_at, release.asset_size_label].filter(Boolean).join(" · ");
      const items = release.highlights || [];
      if (items.length) {
        bodyEl.innerHTML = `<ul class="release-highlights">${items.map((x) => `<li>${esc(x)}</li>`).join("")}</ul>`;
      } else {
        bodyEl.innerHTML = `<div class="empty-inline">VISE ${esc(release.version)} Windows Runner Bundle is ready to install.</div>`;
      }
      footerEl.hidden = false;
    }
  }

  // ---------------------------------------------------------------------------
  // View: Mods
  // ---------------------------------------------------------------------------

  async function loadMods() {
    const res = await callApi("get_mods");
    if (res.ok) {
      state.mods = { plugins: res.plugins || [], scripts: res.scripts || [] };
      renderMods();
    }
  }

  function renderMods() {
    const active = activeRunner();
    $("#mods-sub").textContent = active
      ? `Managing plugins and Luau scripts in ${active.title}.`
      : "Select an installation to manage its mods.";

    const all = [...state.mods.plugins, ...state.mods.scripts];
    const q = state.modsQuery.trim().toLowerCase();
    const filtered = all.filter((item) => {
      if (state.modsFilter !== "all" && item.kind !== state.modsFilter) return false;
      if (q && !item.name.toLowerCase().includes(q)) return false;
      return true;
    });

    const enabledCount = all.filter((x) => x.enabled).length;
    $("#mods-summary").textContent = `${all.length} total · ${enabledCount} enabled`;

    const listEl = $("#mod-list");
    if (!active) {
      listEl.innerHTML = `<div class="empty-state"><h3>No installation selected</h3><p>Add or pick a runner folder from the top bar first.</p></div>`;
      return;
    }
    if (!filtered.length) {
      listEl.innerHTML = all.length
        ? `<div class="empty-state"><h3>No matching mods</h3><p>Try clearing your search or switching the filter tab.</p></div>`
        : `<div class="empty-state"><h3>No mods installed yet</h3><p>Drag and drop any <code>.asi</code>, <code>.luau</code>, <code>.dgtex</code>, <code>.vpatch.json</code>, or <code>.zip</code> onto the box above to install it automatically.</p></div>`;
      return;
    }

    listEl.innerHTML = filtered
      .map((item) => {
        const iconSvg =
          item.kind === "plugin"
            ? `<svg class="ic ic-16" viewBox="0 0 24 24"><path d="m12 2 9 5v10l-9 5-9-5V7z"/><path d="m3 7 9 5 9-5M12 12v10"/></svg>`
            : `<svg class="ic ic-16" viewBox="0 0 24 24"><path d="m16 18 6-6-6-6M8 6l-6 6 6 6"/></svg>`;
        const kindLabel = item.kind === "plugin" ? "Plugin (.asi)" : "Luau Script (.luau)";
        return `
          <div class="mod-row ${item.enabled ? "" : "disabled"}">
            <span class="mod-icon ${item.kind}">${iconSvg}</span>
            <div class="mod-meta">
              <div class="mod-name">${esc(item.name)}</div>
              <div class="mod-sub">${kindLabel} · ${esc(item.size_label)}</div>
            </div>
            <div class="mod-actions">
              <button type="button" class="icon-btn" data-reveal-file="${esc(item.path)}" title="Reveal in Explorer">
                <svg class="ic ic-15" viewBox="0 0 24 24"><path d="M22 19a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h5l2 3h9a2 2 0 0 1 2 2z"/></svg>
              </button>
              <label class="switch">
                <input type="checkbox" data-toggle-kind="${item.kind}" data-toggle-name="${esc(item.name)}" ${item.enabled ? "checked" : ""}>
                <span class="switch-track"></span>
              </label>
            </div>
          </div>`;
      })
      .join("");
  }

  // ---------------------------------------------------------------------------
  // View: Presets
  // ---------------------------------------------------------------------------

  async function loadPresets() {
    const res = await callApi("get_presets");
    if (res.ok) {
      state.presets = { presets: res.presets || [], conflicts: res.conflicts || [] };
      renderPresets();
    }
  }

  function renderPresets() {
    const { presets, conflicts } = state.presets;
    const conflictCard = $("#conflict-card");
    conflictCard.hidden = conflicts.length === 0;
    if (conflicts.length > 0) {
      $("#conflict-summary").textContent = `${conflicts.length} overlapping patch conflict${conflicts.length === 1 ? "" : "s"} detected`;
      const clist = $("#conflict-list");
      clist.hidden = !state.conflictsExpanded;
      $("#btn-toggle-conflicts").textContent = state.conflictsExpanded ? "Hide" : "Inspect";
      clist.innerHTML = conflicts
        .map(
          (c) => `
          <div class="conflict-item">
            <strong>${esc(c.target)}</strong> · <code>${esc(c.path)}</code> (${esc(c.field)})
            <p>${esc(c.mod_a)} overlaps with ${esc(c.mod_b)} — ${esc(c.detail)}</p>
          </div>`
        )
        .join("");
    }

    const wrap = $("#preset-groups");
    if (!presets.length) {
      wrap.innerHTML = `<div class="empty-state"><h3>No XML presets found</h3><p>Install preset packs under <code>mods/patches/</code> (or drag a preset <code>.zip</code> into the Mods tab) to manage them here.</p></div>`;
      return;
    }

    const groups = new Map();
    presets.forEach((p) => {
      const key = p.group || "__independent__";
      if (!groups.has(key)) groups.set(key, []);
      groups.get(key).push(p);
    });

    wrap.innerHTML = Array.from(groups.entries())
      .map(([group, items]) => {
        const isRadio = group !== "__independent__";
        const heading = isRadio ? group : "Independent Presets";
        const hint = isRadio ? "Choose one" : "Mix & match";
        const cards = items
          .map(
            (p) => `
            <div class="preset-card ${p.enabled ? "enabled" : ""}">
              <div class="preset-card-top">
                <div>
                  <h4>${esc(p.title)}</h4>
                  <p>${esc(p.description || "XML tuning preset")}</p>
                </div>
                <label class="switch">
                  <input type="checkbox" data-preset-id="${esc(p.id)}" ${p.enabled ? "checked" : ""}>
                  <span class="switch-track"></span>
                </label>
              </div>
              <div class="preset-meta">
                <span>${p.patch_count} patch${p.patch_count === 1 ? "" : "es"}</span>
                ${
                  p.missing_patches && p.missing_patches.length
                    ? `<span class="tag-pill warn">${p.missing_patches.length} missing</span>`
                    : ""
                }
              </div>
            </div>`
          )
          .join("");
        return `
          <div class="preset-group">
            <div class="preset-group-head">
              <h3>${esc(heading)}</h3>
              <span>${hint}</span>
            </div>
            <div class="preset-grid">${cards}</div>
          </div>`;
      })
      .join("");
  }

  // ---------------------------------------------------------------------------
  // View: Config
  // ---------------------------------------------------------------------------

  async function loadConfig() {
    const res = await callApi("get_config");
    if (res.ok) {
      state.config = res;
      state.guidedDraft = { ...(res.values || {}) };
      state.rawDraft = res.raw || "";
      state.configDirty = false;
      renderConfig();
    }
  }

  function renderConfig() {
    const cfg = state.config;
    const container = $("#config-guided-groups");
    $("#config-save-bar").hidden = !state.configDirty || state.configSubtab === "prefs";

    if (!cfg || !cfg.has_runner) {
      container.innerHTML = `<div class="empty-state"><h3>No installation selected</h3><p>Select a runner installation to edit its <code>vise.ini</code>.</p></div>`;
      $("#raw-ini-path").textContent = "vise.ini";
      $("#raw-ini-editor").value = "";
      $("#raw-ini-editor").disabled = true;
      return;
    }

    $("#raw-ini-path").textContent = cfg.path;
    $("#raw-ini-editor").disabled = false;
    if ($("#raw-ini-editor").value !== state.rawDraft) {
      $("#raw-ini-editor").value = state.rawDraft;
    }

    const groups = new Map();
    (cfg.fields || []).forEach((f) => {
      if (!groups.has(f.group)) groups.set(f.group, []);
      groups.get(f.group).push(f);
    });

    container.innerHTML = Array.from(groups.entries())
      .map(([group, fields]) => {
        const rows = fields
          .map((f) => {
            const k = `${f.section}.${f.key}`;
            const cur = state.guidedDraft[k] ?? f.default;
            let ctrl = "";
            if (f.kind === "bool") {
              const checked = ["true", "1", "yes", "on"].includes(String(cur).toLowerCase());
              ctrl = `<label class="switch"><input type="checkbox" data-ini-key="${esc(k)}" ${checked ? "checked" : ""}><span class="switch-track"></span></label>`;
            } else if (f.kind === "select") {
              const opts = f.options.includes(cur) ? f.options : [...f.options, cur];
              ctrl = `<select class="ctrl-select" data-ini-key="${esc(k)}">${opts
                .map((o) => `<option value="${esc(o)}" ${o === cur ? "selected" : ""}>${esc(o)}</option>`)
                .join("")}</select>`;
            } else {
              ctrl = `<input type="number" class="ctrl-number" data-ini-key="${esc(k)}" min="${f.min}" max="${f.max}" value="${esc(cur)}">`;
            }
            return `
              <div class="setting-row">
                <div>
                  <div class="setting-title">${esc(f.title)}</div>
                  <div class="setting-desc">${esc(f.description)}</div>
                </div>
                ${ctrl}
              </div>`;
          })
          .join("");
        return `<div class="glass-card config-group"><h3>${esc(group)}</h3>${rows}</div>`;
      })
      .join("");
  }

  async function saveConfig() {
    if (!state.config || !state.config.has_runner) return;
    let res;
    if (state.configSubtab === "raw") {
      res = await callApi("save_config_raw", state.rawDraft);
    } else {
      res = await callApi("save_config_guided", state.guidedDraft);
    }
    if (res.ok) {
      state.config = res.config;
      state.guidedDraft = { ...(res.config.values || {}) };
      state.rawDraft = res.config.raw || "";
      state.configDirty = false;
      renderConfig();
      showToast("Saved vise.ini", "success");
    } else {
      showToast(res.error || "Could not save vise.ini", "error");
    }
  }

  // ---------------------------------------------------------------------------
  // View: Logs
  // ---------------------------------------------------------------------------

  async function loadLogs() {
    const res = await callApi("get_logs");
    if (res.ok) {
      state.logs = res;
      renderLogs();
    }
  }

  function renderLogs() {
    const term = $("#log-terminal");
    const footer = $("#log-footer");
    if (!state.logs.exists) {
      term.innerHTML = `<div class="empty-inline" style="padding:26px;text-align:center">No <code>vise.log</code> found yet. Launch the game once with VISE enabled to generate logs.</div>`;
      footer.textContent = state.logs.path || "";
      return;
    }

    const q = state.logsQuery.trim().toLowerCase();
    const lines = (state.logs.lines || []).filter((l) => {
      if (state.logsLevel !== "ALL" && l.level !== state.logsLevel) return false;
      if (q && !l.raw.toLowerCase().includes(q)) return false;
      return true;
    });

    if (!lines.length) {
      term.innerHTML = `<div class="empty-inline" style="padding:24px;text-align:center">No log lines match the current filter.</div>`;
    } else {
      term.innerHTML = lines
        .map(
          (l) => `
          <div class="log-line ${esc(l.level)}">
            <span class="log-num">${l.number}</span>
            <span class="log-lvl ${esc(l.level)}">${esc(l.level)}</span>
            <span class="log-msg">${l.plugin ? `<span class="log-plugin">[${esc(l.plugin)}]</span>` : ""}${esc(l.message || l.raw)}</span>
          </div>`
        )
        .join("");
      term.scrollTop = term.scrollHeight;
    }

    const s = state.logs.summary || {};
    footer.innerHTML = `<span>${lines.length} shown · ${s.ERROR || 0} errors · ${s.WARN || 0} warnings</span><span>${esc(state.logs.path)}</span>`;
  }

  function setLiveTail(enabled) {
    state.logsLive = Boolean(enabled);
    if (state.logsTimer) {
      clearInterval(state.logsTimer);
      state.logsTimer = null;
    }
    if (state.logsLive && state.view === "logs") {
      state.logsTimer = setInterval(loadLogs, 1500);
    }
  }

  // ---------------------------------------------------------------------------
  // Activity Drawer & Modals
  // ---------------------------------------------------------------------------

  function renderActivity() {
    const list = $("#activity-list");
    const items = (state.data && state.data.activity) || [];
    if (!items.length) {
      list.innerHTML = `<div class="empty-inline" style="padding:18px;text-align:center">No recent operations yet.</div>`;
      return;
    }
    list.innerHTML = items
      .slice()
      .reverse()
      .map(
        (e) => `<div class="act-entry ${esc(e.level)}"><span class="act-time">${esc(e.time)}</span>${esc(e.message)}</div>`
      )
      .join("");
  }

  function toggleDrawer(forceOpen) {
    const drawer = $("#activity-drawer");
    const backdrop = $("#drawer-backdrop");
    const next = typeof forceOpen === "boolean" ? forceOpen : !drawer.classList.contains("open");
    drawer.classList.toggle("open", next);
    backdrop.hidden = !next;
  }

  function openModal(title, bodyHtml, footerButtons = []) {
    $("#modal-title").textContent = title;
    $("#modal-body").innerHTML = bodyHtml;
    const footer = $("#modal-footer");
    footer.innerHTML = "";
    footerButtons.forEach((b) => {
      const btn = document.createElement("button");
      btn.type = "button";
      btn.className = `btn btn-sm ${b.cls || "btn-ghost"}`;
      btn.textContent = b.label;
      btn.onclick = b.onClick;
      footer.appendChild(btn);
    });
    $("#modal-backdrop").hidden = false;
  }

  function closeModal() {
    $("#modal-backdrop").hidden = true;
  }

  // ---------------------------------------------------------------------------
  // Actions
  // ---------------------------------------------------------------------------

  async function switchView(view) {
    playClick(540);
    state.view = view;
    $$(".nav-item").forEach((b) => b.classList.toggle("active", b.dataset.view === view));
    $$(".view").forEach((v) => v.classList.toggle("active", v.id === `view-${view}`));
    if (view === "mods") await loadMods();
    if (view === "presets") await loadPresets();
    if (view === "config") await loadConfig();
    if (view === "logs") {
      await loadLogs();
      setLiveTail(state.logsLive);
    } else {
      setLiveTail(false);
    }
  }

  async function selectRunner(id) {
    playClick(580);
    closeRunnerPopover();
    const res = await callApi("select_runner", id);
    if (res.ok) {
      state.data = res.state;
      renderGlobalState();
      if (state.view === "mods") await loadMods();
      if (state.view === "presets") await loadPresets();
      if (state.view === "config") await loadConfig();
      if (state.view === "logs") await loadLogs();
    }
  }

  async function addCustomRunner() {
    closeRunnerPopover();
    const res = await callApi("add_custom_runner_dialog");
    if (res.cancelled) return;
    if (res.ok) {
      state.data = res.state;
      renderGlobalState();
      showToast("Added custom runner folder", "success");
    } else if (res.error) {
      showToast(res.error, "error");
    }
  }

  async function runUpdate(runnerId, force = false) {
    playClick(640);
    const res = await callApi("update_runner", runnerId, force);
    if (!res.ok && res.error) {
      showToast(res.error, "error");
    }
  }

  async function runLaunch(runnerId) {
    playClick(680);
    const res = await callApi("launch_runner", runnerId);
    if (res.ok) {
      showToast(`Launched ${res.exe}`, "success");
    } else {
      showToast(res.error || "Could not launch runner", "error");
    }
  }

  function confirmUninstall(install) {
    openModal(
      "Uninstall VISE",
      `<p>Remove VISE runtime DLLs from <strong>${esc(install.title)}</strong>?</p>
       <p>Your <code>vise.ini</code>, custom plugins, Luau scripts, and <code>mods/</code> folder will be preserved, and any backed-up original <code>xinput1_4.dll</code> will be restored.</p>`,
      [
        { label: "Cancel", cls: "btn-ghost", onClick: closeModal },
        {
          label: "Uninstall VISE",
          cls: "btn-danger",
          onClick: async () => {
            closeModal();
            const res = await callApi("uninstall_runner", install.id);
            if (!res.ok && res.error) showToast(res.error, "error");
          },
        },
      ]
    );
  }

  async function copyPath(text) {
    playClick(600);
    try {
      await navigator.clipboard.writeText(text);
      showToast("Path copied to clipboard", "info");
    } catch (_) {
      showToast("Could not copy to clipboard", "warn");
    }
  }

  function closeRunnerPopover() {
    $("#runner-popover").hidden = true;
    $("#runner-switcher-btn").setAttribute("aria-expanded", "false");
  }

  async function handleDroppedFiles(fileList) {
    const files = Array.from(fileList || []);
    if (!files.length) return;
    let total = 0;
    for (const file of files) {
      const b64 = await new Promise((resolve, reject) => {
        const reader = new FileReader();
        reader.onload = () => {
          const result = String(reader.result || "");
          resolve(result.includes(",") ? result.split(",")[1] : result);
        };
        reader.onerror = reject;
        reader.readAsDataURL(file);
      });
      const res = await callApi("install_mod_upload", file.name, b64, true);
      if (res.ok) {
        total += (res.installed || []).length;
        state.mods = { plugins: res.mods.plugins || [], scripts: res.mods.scripts || [] };
        state.data = res.state;
      } else {
        showToast(`${file.name}: ${res.error || "Install failed"}`, "error");
      }
    }
    if (total > 0) {
      renderGlobalState();
      renderMods();
      showToast(`Installed ${total} mod file${total === 1 ? "" : "s"}`, "success");
    }
  }

  // ---------------------------------------------------------------------------
  // Backend Push Event Handler
  // ---------------------------------------------------------------------------

  window.__viseEvent = (event, payload) => {
    if (event === "state" && payload) {
      state.data = payload;
      renderGlobalState();
      if (state.view === "mods") loadMods();
      if (state.view === "presets") loadPresets();
    } else if (event === "busy" && payload && state.data) {
      state.data.busy = payload.busy;
      state.data.busy_label = payload.label;
      renderGlobalState();
    } else if (event === "activity" && payload && state.data) {
      state.data.activity = [...(state.data.activity || []), payload].slice(-250);
      renderActivity();
    } else if (event === "toast" && payload) {
      showToast(payload.message, payload.tone || "info");
    }
  };

  // ---------------------------------------------------------------------------
  // Event Binding
  // ---------------------------------------------------------------------------

  function bindEvents() {
    // Window controls
    $("#win-min").onclick = () => callApi("window_minimize");
    $("#win-max").onclick = () => callApi("window_toggle_maximize");
    $("#win-close").onclick = () => callApi("window_close");

    // Titlebar switcher & actions
    $("#runner-switcher-btn").onclick = (e) => {
      e.stopPropagation();
      playClick(500);
      const pop = $("#runner-popover");
      const open = pop.hidden;
      pop.hidden = !open;
      $("#runner-switcher-btn").setAttribute("aria-expanded", String(open));
    };
    $("#runner-popover-list").onclick = (e) => {
      const btn = e.target.closest("[data-select-runner]");
      if (btn) selectRunner(btn.dataset.selectRunner);
    };
    $("#popover-add-runner").onclick = addCustomRunner;
    $("#btn-check-updates").onclick = () => {
      playClick(560);
      callApi("check_updates");
    };
    $("#btn-activity").onclick = () => {
      playClick(480);
      toggleDrawer();
    };
    $("#btn-close-drawer").onclick = () => toggleDrawer(false);
    $("#drawer-backdrop").onclick = () => toggleDrawer(false);
    $("#btn-clear-activity").onclick = async () => {
      await callApi("clear_activity");
      if (state.data) state.data.activity = [];
      renderActivity();
    };

    // Nav rail
    $$(".nav-item").forEach((btn) => {
      btn.onclick = () => switchView(btn.dataset.view);
    });
    $("#btn-theme-quick").onclick = async () => {
      playClick(520);
      const next = (state.data && state.data.settings.theme === "midnight") ? "vice-dusk" : "midnight";
      const res = await callApi("update_preferences", { theme: next });
      if (res.ok) {
        state.data = res.state;
        renderGlobalState();
      }
    };

    // External links
    document.addEventListener("click", (e) => {
      const ext = e.target.closest("[data-external]");
      if (ext) {
        e.preventDefault();
        callApi("open_external_url", ext.dataset.external);
      }
      if (!e.target.closest(".runner-switcher-wrap")) closeRunnerPopover();
      const ov = $("#hero-overflow-menu");
      if (ov && !ov.hidden && !e.target.closest(".overflow-wrap")) ov.hidden = true;
    });

    // Self-update banner
    $("#btn-apply-self-update").onclick = () => callApi("apply_manager_update");
    $("#btn-dismiss-self-update").onclick = async () => {
      const res = await callApi("dismiss_manager_update");
      if (res.ok) {
        state.data = res.state;
        renderGlobalState();
      }
    };

    // Home bento actions
    $("#btn-add-folder").onclick = addCustomRunner;
    $("#btn-update-all").onclick = () => {
      playClick(640);
      callApi("update_all_runners");
    };
    $("#install-list").onclick = (e) => {
      const upd = e.target.closest("[data-quick-update]");
      if (upd) {
        e.stopPropagation();
        runUpdate(upd.dataset.quickUpdate, false);
        return;
      }
      const launch = e.target.closest("[data-quick-launch]");
      if (launch) {
        e.stopPropagation();
        runLaunch(launch.dataset.quickLaunch);
        return;
      }
      const row = e.target.closest("[data-row-runner]");
      if (row) selectRunner(row.dataset.rowRunner);
    };
    $("#btn-release-notes").onclick = () => {
      const rel = state.data && state.data.release;
      if (!rel) return;
      playClick(520);
      openModal(`VISE ${rel.tag} Release Notes`, rel.notes_html, [
        {
          label: "Open on GitHub",
          cls: "btn-ghost",
          onClick: () => callApi("open_external_url", rel.html_url),
        },
        { label: "Close", cls: "btn-primary", onClick: closeModal },
      ]);
    };
    $("#btn-release-github").onclick = () => {
      const rel = state.data && state.data.release;
      if (rel && rel.html_url) callApi("open_external_url", rel.html_url);
    };

    // Mods view
    $("#btn-open-mods-folder").onclick = () => {
      const act = activeRunner();
      if (act) callApi("open_path", act.runner_dir);
    };
    $("#btn-browse-mod").onclick = async () => {
      playClick(560);
      const res = await callApi("browse_and_install_mod");
      if (res.cancelled) return;
      if (res.mods) {
        state.mods = { plugins: res.mods.plugins || [], scripts: res.mods.scripts || [] };
      }
      if (res.state) state.data = res.state;
      renderGlobalState();
      renderMods();
      if (res.installed && res.installed.length) {
        showToast(`Installed ${res.installed.length} file(s)`, "success");
      }
      if (res.errors && res.errors.length) {
        showToast(res.errors[0], "error");
      }
    };
    const dz = $("#mod-dropzone");
    ["dragenter", "dragover"].forEach((ev) =>
      dz.addEventListener(ev, (e) => {
        e.preventDefault();
        dz.classList.add("drag-over");
      })
    );
    ["dragleave", "drop"].forEach((ev) =>
      dz.addEventListener(ev, (e) => {
        e.preventDefault();
        dz.classList.remove("drag-over");
      })
    );
    dz.addEventListener("drop", (e) => handleDroppedFiles(e.dataTransfer && e.dataTransfer.files));

    $("#mods-filter").onclick = (e) => {
      const btn = e.target.closest("[data-filter]");
      if (!btn) return;
      playClick(500);
      state.modsFilter = btn.dataset.filter;
      $$("#mods-filter .seg-btn").forEach((b) => b.classList.toggle("active", b === btn));
      renderMods();
    };
    $("#mods-search").oninput = (e) => {
      state.modsQuery = e.target.value;
      renderMods();
    };
    $("#mod-list").addEventListener("change", async (e) => {
      const input = e.target.closest("[data-toggle-kind]");
      if (!input) return;
      playClick(input.checked ? 620 : 420);
      const method = input.dataset.toggleKind === "plugin" ? "toggle_plugin" : "toggle_script";
      const res = await callApi(method, input.dataset.toggleName, input.checked);
      if (res.ok) {
        state.mods = { plugins: res.mods.plugins || [], scripts: res.mods.scripts || [] };
        state.data = res.state;
        renderGlobalState();
        renderMods();
      } else {
        input.checked = !input.checked;
        showToast(res.error || "Toggle failed", "error");
      }
    });
    $("#mod-list").addEventListener("click", (e) => {
      const btn = e.target.closest("[data-reveal-file]");
      if (btn) callApi("reveal_file", btn.dataset.revealFile);
    });

    // Presets view
    $("#btn-open-presets-folder").onclick = () => {
      const act = activeRunner();
      if (act) callApi("open_path", `${act.runner_dir}\\mods`);
    };
    $("#conflict-toggle").onclick = () => {
      state.conflictsExpanded = !state.conflictsExpanded;
      renderPresets();
    };
    $("#preset-groups").addEventListener("change", async (e) => {
      const input = e.target.closest("[data-preset-id]");
      if (!input) return;
      playClick(input.checked ? 620 : 420);
      const res = await callApi("toggle_preset", input.dataset.presetId, input.checked);
      if (res.ok) {
        state.presets = { presets: res.data.presets || [], conflicts: res.data.conflicts || [] };
        state.data = res.state;
        renderGlobalState();
        renderPresets();
      } else {
        input.checked = !input.checked;
        showToast(res.error || "Could not update preset", "error");
      }
    });

    // Config view
    $("#config-tabs").onclick = (e) => {
      const btn = e.target.closest("[data-subtab]");
      if (!btn) return;
      playClick(500);
      state.configSubtab = btn.dataset.subtab;
      $$("#config-tabs .seg-btn").forEach((b) => b.classList.toggle("active", b === btn));
      $$(".subview").forEach((v) => v.classList.toggle("active", v.id === `subview-${state.configSubtab}`));
      $("#config-save-bar").hidden = !state.configDirty || state.configSubtab === "prefs";
    };
    $("#config-guided-groups").addEventListener("change", (e) => {
      const el = e.target.closest("[data-ini-key]");
      if (!el) return;
      const val = el.type === "checkbox" ? (el.checked ? "true" : "false") : el.value;
      state.guidedDraft[el.dataset.iniKey] = val;
      state.configDirty = true;
      $("#config-save-bar").hidden = false;
    });
    $("#raw-ini-editor").oninput = (e) => {
      state.rawDraft = e.target.value;
      state.configDirty = true;
      $("#config-save-bar").hidden = false;
    };
    $("#btn-open-ini-ext").onclick = () => {
      if (state.config && state.config.path) callApi("open_path", state.config.path);
    };
    $("#btn-config-save").onclick = saveConfig;
    $("#btn-config-revert").onclick = () => {
      if (!state.config) return;
      state.guidedDraft = { ...(state.config.values || {}) };
      state.rawDraft = state.config.raw || "";
      state.configDirty = false;
      renderConfig();
      showToast("Reverted unsaved changes", "info");
    };

    // Preferences
    $$(".theme-option").forEach((btn) => {
      btn.onclick = async () => {
        playClick(540);
        const res = await callApi("update_preferences", { theme: btn.dataset.themePick });
        if (res.ok) {
          state.data = res.state;
          renderGlobalState();
        }
      };
    });
    $("#pref-auto-check").onchange = async (e) => {
      playClick(e.target.checked ? 620 : 420);
      const res = await callApi("update_preferences", { auto_check_updates: e.target.checked });
      if (res.ok) state.data = res.state;
    };
    $("#pref-ui-sounds").onchange = (e) => {
      state.uiSounds = e.target.checked;
      localStorage.setItem("vise_ui_sounds", state.uiSounds ? "1" : "0");
      if (state.uiSounds) playClick(620);
    };
    $("#btn-pref-check-now").onclick = () => callApi("check_updates");
    $("#btn-pref-settings-dir").onclick = () => callApi("open_settings_folder");

    // Logs view
    $("#logs-level-filter").onclick = (e) => {
      const btn = e.target.closest("[data-level]");
      if (!btn) return;
      playClick(500);
      state.logsLevel = btn.dataset.level;
      $$("#logs-level-filter .seg-btn").forEach((b) => b.classList.toggle("active", b === btn));
      renderLogs();
    };
    $("#logs-search").oninput = (e) => {
      state.logsQuery = e.target.value;
      renderLogs();
    };
    $("#logs-live-toggle").onchange = (e) => setLiveTail(e.target.checked);
    $("#btn-reload-logs").onclick = () => {
      playClick(520);
      loadLogs();
    };
    $("#btn-export-bundle").onclick = async () => {
      playClick(600);
      const res = await callApi("export_support_bundle");
      if (res.cancelled) return;
      if (res.ok) showToast(`Saved ${res.filename}`, "success");
      else showToast(res.error || "Export failed", "error");
    };

    // Modal
    $("#modal-close").onclick = closeModal;
    $("#modal-backdrop").onclick = (e) => {
      if (e.target === $("#modal-backdrop")) closeModal();
    };

    // Keyboard shortcuts
    document.addEventListener("keydown", (e) => {
      if (e.key === "Escape") {
        closeModal();
        toggleDrawer(false);
        closeRunnerPopover();
      } else if (e.ctrlKey && e.key.toLowerCase() === "s" && state.view === "config" && state.configDirty) {
        e.preventDefault();
        saveConfig();
      } else if (e.key === "F5") {
        e.preventDefault();
        callApi("check_updates");
      } else if (e.ctrlKey && ["1", "2", "3", "4", "5"].includes(e.key)) {
        const order = ["home", "mods", "presets", "config", "logs"];
        switchView(order[Number(e.key) - 1]);
      }
    });
  }

  async function boot() {
    bindEvents();
    const initial = await callApi("get_state");
    if (initial && initial.app) {
      state.data = initial;
      renderGlobalState();
    }
  }

  if (window.pywebview && window.pywebview.api) {
    boot();
  } else {
    window.addEventListener("pywebviewready", boot, { once: true });
    // Support preview/mock harness when running in a standard browser
    setTimeout(() => {
      if (!state.data && window.pywebview && window.pywebview.api) boot();
    }, 120);
  }
})();
