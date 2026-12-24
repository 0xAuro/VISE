/* VISE Manager — Clean Native Split-Pane Controller */
(() => {
  "use strict";

  const state = {
    data: null,
    tab: "mods",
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
    dragDepth: 0,
  };

  const $ = (sel) => document.querySelector(sel);
  const $$ = (sel) => Array.from(document.querySelectorAll(sel));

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
    const dotCls = tone === "success" ? "dot-ok" : tone === "error" ? "dot-accent" : tone === "warn" ? "dot-warn" : "dot-dim";
    el.innerHTML = `<span class="dot ${dotCls}"></span><span>${esc(message)}</span>`;
    stack.appendChild(el);
    setTimeout(() => el.remove(), 3200);
  }

  function activeRunner() {
    if (!state.data || !state.data.installs.length) return null;
    return state.data.installs.find((i) => i.id === state.data.active_id) || state.data.installs[0];
  }

  function dotClass(status) {
    if (status === "up_to_date" || status === "installed") return "dot-ok";
    if (status === "update_available") return "dot-warn";
    return "dot-dim";
  }

  function applyTheme(theme) {
    document.documentElement.setAttribute("data-theme", theme === "midnight" ? "midnight" : "vice-dusk");
  }

  // ---------------------------------------------------------------------------
  // Global Rendering (Sidebar + Header + Statusbar)
  // ---------------------------------------------------------------------------

  function renderAll() {
    const data = state.data;
    if (!data) return;

    $("#app-version").textContent = data.app.version;
    applyTheme(data.settings.theme);

    // Self-update strip
    const mrel = data.manager_release;
    $("#self-update-banner").hidden = !mrel;
    if (mrel) {
      $("#self-update-text").textContent = `VISE Manager ${mrel.version} is available`;
      $("#btn-apply-self-update").textContent = mrel.is_frozen ? "Update & Restart" : "View Release";
    }

    // Busy & status bar
    $("#status-spinner").hidden = !data.busy;
    $("#activity-pulse").hidden = !data.busy;
    $("#btn-check-updates").classList.toggle("spinning", data.busy && /check|update/i.test(data.busy_label || ""));
    $("#drawer-status").textContent = data.busy ? data.busy_label || "Working..." : "Idle";
    $("#status-text").textContent = data.busy
      ? data.busy_label || "Working..."
      : `${data.installs.length} installation${data.installs.length === 1 ? "" : "s"} detected`;

    // Release link in statusbar
    const relBtn = $("#btn-status-release");
    const relSep = $("#status-sep");
    if (data.release) {
      relBtn.textContent = `Release ${data.release.tag}`;
      relBtn.hidden = false;
      relSep.hidden = false;
    } else {
      relBtn.hidden = true;
      relSep.hidden = true;
    }

    renderSidebar();
    renderRunnerHeader();
    renderActivity();

    // Conflicts badge on Presets tab
    const cBadge = $("#tab-count-conflicts");
    if (data.conflict_count > 0) {
      cBadge.textContent = `${data.conflict_count}`;
      cBadge.hidden = false;
    } else {
      cBadge.hidden = true;
    }
  }

  function renderSidebar() {
    const data = state.data;
    const list = $("#runner-list");
    const installs = data.installs || [];
    const rel = data.release;

    if (!installs.length) {
      list.innerHTML = `<div class="empty-block" style="padding:20px 10px;font-size:12px">No runners detected</div>`;
    } else {
      list.innerHTML = installs
        .map((inst) => {
          const isAct = inst.id === data.active_id;
          let verText = inst.version ? inst.version : "Not installed";
          let verCls = "ver-mono";
          if (inst.needs_update && rel) {
            if (!inst.version) verText = `Install ${rel.version}`;
            else if (inst.version === rel.version) verText = `Repair ${rel.version}`;
            else verText = `${inst.version} → ${rel.version}`;
            verCls = "ver-mono ver-warn";
          }
          return `
            <button type="button" class="runner-item ${isAct ? "active" : ""}" data-select-runner="${esc(inst.id)}" role="option" aria-selected="${isAct}">
              <span class="dot ${dotClass(inst.status)}"></span>
              <div class="runner-item-body">
                <div class="runner-item-name">${esc(inst.title)}</div>
                <div class="runner-item-meta">
                  <span>${esc(inst.launcher)}</span>
                  <span>·</span>
                  <span class="${verCls}">${esc(verText)}</span>
                </div>
              </div>
            </button>`;
        })
        .join("");
    }

    const updWrap = $("#update-all-wrap");
    updWrap.hidden = data.update_count < 2;
    $("#btn-update-all").disabled = data.busy;
    $("#btn-update-all-label").textContent = `Update all (${data.update_count})`;
  }

  function renderRunnerHeader() {
    const data = state.data;
    const active = activeRunner();
    const rel = data.release;

    $("#empty-workspace").hidden = Boolean(active);
    $("#runner-workspace").hidden = !active;
    if (!active) return;

    $("#tab-count-mods").textContent = String(
      active.plugin_count + active.disabled_plugin_count + active.script_count + active.disabled_script_count
    );

    const needsUpdate = !active.installed || active.needs_update;
    const isRepair = Boolean(active.installed && active.needs_update && rel && active.version === rel.version);
    const verLabel = !active.installed
      ? rel
        ? `VISE not installed (${rel.version} available)`
        : "VISE not installed"
      : isRepair && rel
      ? `VISE ${active.version} (reinstall recommended)`
      : active.needs_update && rel
      ? `VISE ${active.version || "?"} → ${rel.version}`
      : `VISE ${active.version || "installed"}`;

    const metaParts = [active.launcher];
    if (active.is_default) metaParts.push("Default");
    if (active.is_custom) metaParts.push("Custom");

    const updateBtn = needsUpdate
      ? `<button type="button" class="btn btn-accent" id="hdr-update-btn" ${data.busy ? "disabled" : ""}>
           ${esc(
             !active.installed
               ? rel
                 ? `Install ${rel.version}`
                 : "Install VISE"
               : isRepair && rel
               ? `Repair ${rel.version}`
               : rel
               ? `Update to ${rel.version}`
               : "Update"
           )}
         </button>`
      : "";

    const launchBtnCls = needsUpdate ? "btn-subtle" : "btn-solid";

    $("#runner-header").innerHTML = `
      <div class="rh-left">
        <div class="rh-title-row">
          <h1 class="rh-title">${esc(active.title)}</h1>
          <span class="rh-launcher">${esc(metaParts.join(" · "))}</span>
        </div>
        <div class="rh-meta-row">
          <button type="button" class="path-btn" id="hdr-copy-path" title="Copy runner path">
            <span>${esc(active.runner_dir)}</span>
          </button>
          <span class="meta-sep">·</span>
          <button type="button" class="version-link ${active.needs_update ? "has-update" : ""}" id="hdr-version-btn" title="View release notes">
            <span class="dot ${dotClass(active.status)}"></span>
            <span>${esc(verLabel)}</span>
          </button>
        </div>
        ${active.manifest_error && active.installed ? `<div class="rh-error">${esc(active.manifest_error)}</div>` : ""}
      </div>

      <div class="rh-right">
        <label class="proxy-inline" title="Enable or disable xinput1_4.dll">
          <span>Proxy</span>
          <span class="switch switch-sm">
            <input type="checkbox" id="hdr-proxy-toggle" ${active.proxy_enabled ? "checked" : ""} ${!active.has_proxy_files ? "disabled" : ""}>
            <span class="switch-track"></span>
          </span>
        </label>
        ${updateBtn}
        <button type="button" class="btn ${launchBtnCls}" id="hdr-launch-btn" ${!active.has_exe ? "disabled" : ""}>
          <svg class="ic ic-13" viewBox="0 0 24 24"><polygon points="6 4 20 12 6 20 6 4" fill="currentColor" stroke="none"/></svg>
          Launch
        </button>
        <div class="menu-wrap">
          <button type="button" class="icon-btn" id="hdr-more-btn" title="More actions">
            <svg class="ic ic-15" viewBox="0 0 24 24"><circle cx="5" cy="12" r="1.5" fill="currentColor"/><circle cx="12" cy="12" r="1.5" fill="currentColor"/><circle cx="19" cy="12" r="1.5" fill="currentColor"/></svg>
          </button>
          <div class="dropdown-menu" id="hdr-menu" hidden>
            <button type="button" class="menu-item" id="act-open-folder">Open folder in Explorer</button>
            <button type="button" class="menu-item" id="act-release-notes" ${!rel ? "disabled" : ""}>Release notes</button>
            <button type="button" class="menu-item" id="act-reinstall" ${!active.installed || data.busy ? "disabled" : ""}>Reinstall VISE</button>
            <div class="menu-sep"></div>
            <button type="button" class="menu-item danger" id="act-uninstall" ${!active.installed || data.busy ? "disabled" : ""}>Uninstall VISE...</button>
            ${active.is_custom ? `<button type="button" class="menu-item danger" id="act-remove-custom">Remove custom folder</button>` : ""}
          </div>
        </div>
      </div>
    `;

    $("#hdr-copy-path").onclick = () => copyPath(active.runner_dir);
    $("#hdr-version-btn").onclick = () => showReleaseNotes();
    const uBtn = $("#hdr-update-btn");
    if (uBtn) uBtn.onclick = () => runUpdate(active.id, false);
    $("#hdr-launch-btn").onclick = () => runLaunch(active.id);
    $("#hdr-proxy-toggle").onchange = async (e) => {
      const res = await callApi("set_proxy_enabled", e.target.checked, active.id);
      if (!res.ok) {
        e.target.checked = !e.target.checked;
        showToast(res.error || "Failed to toggle proxy", "error");
      } else {
        state.data = res.state;
        renderAll();
      }
    };
    $("#hdr-more-btn").onclick = (e) => {
      e.stopPropagation();
      $("#hdr-menu").hidden = !$("#hdr-menu").hidden;
    };
    $("#act-open-folder").onclick = () => {
      $("#hdr-menu").hidden = true;
      callApi("open_path", active.runner_dir);
    };
    $("#act-release-notes").onclick = () => {
      $("#hdr-menu").hidden = true;
      showReleaseNotes();
    };
    $("#act-reinstall").onclick = () => {
      $("#hdr-menu").hidden = true;
      runUpdate(active.id, true);
    };
    $("#act-uninstall").onclick = () => {
      $("#hdr-menu").hidden = true;
      confirmUninstall(active);
    };
    const rm = $("#act-remove-custom");
    if (rm) {
      rm.onclick = async () => {
        $("#hdr-menu").hidden = true;
        const res = await callApi("remove_custom_runner", active.id);
        if (res.ok) {
          state.data = res.state;
          renderAll();
          await refreshActiveTab();
        }
      };
    }
  }

  // ---------------------------------------------------------------------------
  // Tab: Mods
  // ---------------------------------------------------------------------------

  async function loadMods() {
    const res = await callApi("get_mods");
    if (res.ok) {
      state.mods = { plugins: res.plugins || [], scripts: res.scripts || [] };
      renderMods();
    }
  }

  function renderMods() {
    const all = [...state.mods.plugins, ...state.mods.scripts];
    const q = state.modsQuery.trim().toLowerCase();
    const filtered = all.filter((item) => {
      if (state.modsFilter !== "all" && item.kind !== state.modsFilter) return false;
      if (q && !item.name.toLowerCase().includes(q)) return false;
      return true;
    });

    const listEl = $("#mod-list");
    if (!filtered.length) {
      listEl.innerHTML = all.length
        ? `<div class="empty-block"><strong>No matching mods</strong>Try a different search or filter.</div>`
        : `<div class="empty-block"><strong>No mods installed</strong>Drag &amp; drop any .asi, .luau, .dgtex, .vpatch.json, or .zip onto this window, or click Install mod.</div>`;
    } else {
      listEl.innerHTML = filtered
        .map((item) => {
          const icon =
            item.kind === "plugin"
              ? `<svg class="ic ic-14" viewBox="0 0 24 24"><path d="m12 2 9 5v10l-9 5-9-5V7z"/><path d="m3 7 9 5 9-5M12 12v10"/></svg>`
              : `<svg class="ic ic-14" viewBox="0 0 24 24"><path d="m16 18 6-6-6-6M8 6l-6 6 6 6"/></svg>`;
          const typeLabel = item.kind === "plugin" ? "Plugin (.asi)" : "Script (.luau)";
          return `
            <div class="mod-row ${item.enabled ? "" : "disabled"}">
              <div class="mod-name-cell">
                ${icon}
                <span class="mod-name">${esc(item.name)}</span>
              </div>
              <span class="mod-type">${typeLabel}</span>
              <span class="mod-size">${esc(item.size_label)}</span>
              <div class="mod-ctrl">
                <button type="button" class="icon-btn icon-btn-xs reveal-btn" data-reveal-file="${esc(item.path)}" title="Reveal in Explorer">
                  <svg class="ic ic-13" viewBox="0 0 24 24"><path d="M22 19a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h5l2 3h9a2 2 0 0 1 2 2z"/></svg>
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

    const enabledCount = all.filter((x) => x.enabled).length;
    $("#mods-foot").innerHTML = `<span>${all.length} items · ${enabledCount} enabled (${state.mods.plugins.length} plugins, ${state.mods.scripts.length} scripts)</span><span>Drag &amp; drop files anywhere to install</span>`;
  }

  // ---------------------------------------------------------------------------
  // Tab: Presets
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
    const card = $("#conflict-card");
    card.hidden = conflicts.length === 0;
    if (conflicts.length > 0) {
      $("#conflict-summary").textContent = `${conflicts.length} overlapping patch conflict${conflicts.length === 1 ? "" : "s"}`;
      $("#conflict-list").hidden = !state.conflictsExpanded;
      $("#btn-toggle-conflicts").textContent = state.conflictsExpanded ? "Hide details" : "Show details";
      $("#conflict-list").innerHTML = conflicts
        .map(
          (c) => `<div class="conflict-row"><strong>${esc(c.target)}</strong> · <code>${esc(c.path)}</code> (${esc(c.field)}) — ${esc(c.mod_a)} vs ${esc(c.mod_b)}</div>`
        )
        .join("");
    }

    const wrap = $("#preset-groups");
    if (!presets.length) {
      wrap.innerHTML = `<div class="empty-block"><strong>No XML tuning presets</strong>Place preset packs in <code>mods/patches/</code> or drop a preset archive onto the window.</div>`;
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
        const rows = items
          .map(
            (p) => `
            <div class="preset-row">
              <div>
                <h4>${esc(p.title)}</h4>
                <p>${esc(p.description || p.relative_dir)}</p>
              </div>
              <div class="preset-row-meta">
                <span>${p.patch_count} patch${p.patch_count === 1 ? "" : "es"}</span>
                ${p.missing_patches && p.missing_patches.length ? `<span class="warn-text">${p.missing_patches.length} missing</span>` : ""}
                <label class="switch">
                  <input type="checkbox" data-preset-id="${esc(p.id)}" ${p.enabled ? "checked" : ""}>
                  <span class="switch-track"></span>
                </label>
              </div>
            </div>`
          )
          .join("");
        return `
          <div class="preset-section">
            <div class="preset-section-head">
              <h3>${esc(isRadio ? group : "Independent Presets")}</h3>
              <span>${isRadio ? "Mutually exclusive" : "Mix & match"}</span>
            </div>
            ${rows}
          </div>`;
      })
      .join("");
  }

  // ---------------------------------------------------------------------------
  // Tab: Config (vise.ini)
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

  function updateDirtyUI() {
    $("#btn-config-save").hidden = !state.configDirty;
    $("#btn-config-revert").hidden = !state.configDirty;
    $("#tab-dirty-dot").hidden = !state.configDirty;
  }

  function renderConfig() {
    const cfg = state.config;
    updateDirtyUI();
    if (!cfg || !cfg.has_runner) return;

    $("#raw-ini-path").textContent = cfg.path;
    if ($("#raw-ini-editor").value !== state.rawDraft) {
      $("#raw-ini-editor").value = state.rawDraft;
    }

    const groups = new Map();
    (cfg.fields || []).forEach((f) => {
      if (!groups.has(f.group)) groups.set(f.group, []);
      groups.get(f.group).push(f);
    });

    $("#config-guided-groups").innerHTML = Array.from(groups.entries())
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
              ctrl = `<select class="ctrl-input" data-ini-key="${esc(k)}">${opts
                .map((o) => `<option value="${esc(o)}" ${o === cur ? "selected" : ""}>${esc(o)}</option>`)
                .join("")}</select>`;
            } else {
              ctrl = `<input type="number" class="ctrl-input" data-ini-key="${esc(k)}" min="${f.min}" max="${f.max}" value="${esc(cur)}">`;
            }
            return `
              <div class="cfg-row">
                <div>
                  <div class="cfg-title">${esc(f.title)}</div>
                  <div class="cfg-desc">${esc(f.description)}</div>
                </div>
                ${ctrl}
              </div>`;
          })
          .join("");
        return `<div class="cfg-section"><h3>${esc(group)}</h3>${rows}</div>`;
      })
      .join("");
  }

  async function saveConfig() {
    if (!state.config || !state.config.has_runner) return;
    const res =
      state.configSubtab === "raw"
        ? await callApi("save_config_raw", state.rawDraft)
        : await callApi("save_config_guided", state.guidedDraft);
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
  // Tab: Logs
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
    const foot = $("#log-footer");
    if (!state.logs.exists) {
      term.innerHTML = `<div class="empty-block"><strong>No vise.log found</strong>Run the game once with VISE enabled to generate diagnostic logs.</div>`;
      foot.textContent = state.logs.path || "";
      return;
    }

    const q = state.logsQuery.trim().toLowerCase();
    const lines = (state.logs.lines || []).filter((l) => {
      if (state.logsLevel !== "ALL" && l.level !== state.logsLevel) return false;
      if (q && !l.raw.toLowerCase().includes(q)) return false;
      return true;
    });

    if (!lines.length) {
      term.innerHTML = `<div class="empty-block"><strong>No matching lines</strong>Clear the search or level filter.</div>`;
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
    foot.innerHTML = `<span>${lines.length} shown · ${s.ERROR || 0} errors · ${s.WARN || 0} warnings</span><span class="mono-muted">${esc(state.logs.path)}</span>`;
  }

  function setLiveTail(enabled) {
    state.logsLive = Boolean(enabled);
    if (state.logsTimer) {
      clearInterval(state.logsTimer);
      state.logsTimer = null;
    }
    if (state.logsLive && state.tab === "logs") {
      state.logsTimer = setInterval(loadLogs, 1500);
    }
  }

  // ---------------------------------------------------------------------------
  // Activity, Modals, Preferences
  // ---------------------------------------------------------------------------

  function renderActivity() {
    const list = $("#activity-list");
    const items = (state.data && state.data.activity) || [];
    if (!items.length) {
      list.innerHTML = `<div class="empty-block" style="padding:24px 12px">No activity yet.</div>`;
      return;
    }
    list.innerHTML = items
      .slice()
      .reverse()
      .map(
        (e) => `<div class="act-row ${esc(e.level)}"><span class="act-time">${esc(e.time)}</span>${esc(e.message)}</div>`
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

  function openModal(title, bodyHtml, buttons = []) {
    $("#modal-title").textContent = title;
    $("#modal-body").innerHTML = bodyHtml;
    const footer = $("#modal-footer");
    footer.innerHTML = "";
    buttons.forEach((b) => {
      const btn = document.createElement("button");
      btn.type = "button";
      btn.className = `btn btn-sm ${b.cls || "btn-subtle"}`;
      btn.textContent = b.label;
      btn.onclick = b.onClick;
      footer.appendChild(btn);
    });
    $("#modal-backdrop").hidden = false;
  }

  function closeModal() {
    $("#modal-backdrop").hidden = true;
  }

  function showReleaseNotes() {
    const rel = state.data && state.data.release;
    if (!rel) {
      callApi("check_updates");
      showToast("Checking GitHub for release notes...", "info");
      return;
    }
    openModal(`VISE ${rel.tag} Release Notes`, rel.notes_html, [
      { label: "Open on GitHub", cls: "btn-subtle", onClick: () => callApi("open_external_url", rel.html_url) },
      { label: "Close", cls: "btn-solid", onClick: closeModal },
    ]);
  }

  function openPreferencesModal() {
    const curTheme = (state.data && state.data.settings.theme) || "vice-dusk";
    const autoCheck = state.data ? Boolean(state.data.settings.auto_check_updates) : true;
    openModal(
      "Preferences",
      `
      <div class="cfg-row" style="padding-top:2px">
        <div>
          <div class="cfg-title">Appearance</div>
          <div class="cfg-desc">Choose the application color palette.</div>
        </div>
        <select class="ctrl-input" id="pref-modal-theme">
          <option value="vice-dusk" ${curTheme === "vice-dusk" ? "selected" : ""}>Graphite</option>
          <option value="midnight" ${curTheme === "midnight" ? "selected" : ""}>Midnight Slate</option>
        </select>
      </div>
      <div class="cfg-row">
        <div>
          <div class="cfg-title">Check for updates on launch</div>
          <div class="cfg-desc">Checks GitHub for new VISE and VISE Manager builds.</div>
        </div>
        <label class="switch">
          <input type="checkbox" id="pref-modal-auto" ${autoCheck ? "checked" : ""}>
          <span class="switch-track"></span>
        </label>
      </div>
      <div class="cfg-row" style="border-bottom:none">
        <div>
          <div class="cfg-title">Settings folder</div>
          <div class="cfg-desc">Open the folder storing manager-settings.json.</div>
        </div>
        <button type="button" class="btn btn-sm btn-subtle" id="pref-modal-folder">Open folder</button>
      </div>
      `,
      [{ label: "Done", cls: "btn-solid", onClick: closeModal }]
    );

    $("#pref-modal-theme").onchange = async (e) => {
      const res = await callApi("update_preferences", { theme: e.target.value });
      if (res.ok) {
        state.data = res.state;
        renderAll();
      }
    };
    $("#pref-modal-auto").onchange = async (e) => {
      const res = await callApi("update_preferences", { auto_check_updates: e.target.checked });
      if (res.ok) state.data = res.state;
    };
    $("#pref-modal-folder").onclick = () => callApi("open_settings_folder");
  }

  function confirmUninstall(install) {
    openModal(
      "Uninstall VISE",
      `<p style="margin-top:0">Remove VISE runtime DLLs from <strong>${esc(install.title)}</strong>?</p>
       <p>Your <code>vise.ini</code>, plugins, Luau scripts, and <code>mods/</code> folder will stay untouched, and any backed-up original <code>xinput1_4.dll</code> will be restored.</p>`,
      [
        { label: "Cancel", cls: "btn-subtle", onClick: closeModal },
        {
          label: "Uninstall",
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

  // ---------------------------------------------------------------------------
  // Actions
  // ---------------------------------------------------------------------------

  async function refreshActiveTab() {
    if (state.tab === "mods") await loadMods();
    else if (state.tab === "presets") await loadPresets();
    else if (state.tab === "config") await loadConfig();
    else if (state.tab === "logs") await loadLogs();
  }

  async function switchTab(tab) {
    state.tab = tab;
    $$(".tab-btn").forEach((b) => b.classList.toggle("active", b.dataset.tab === tab));
    $$(".tab-panel").forEach((p) => p.classList.toggle("active", p.id === `tab-${tab}`));
    await refreshActiveTab();
    setLiveTail(tab === "logs" && state.logsLive);
  }

  async function selectRunner(id) {
    const res = await callApi("select_runner", id);
    if (res.ok) {
      state.data = res.state;
      renderAll();
      await refreshActiveTab();
    }
  }

  async function addCustomRunner() {
    const res = await callApi("add_custom_runner_dialog");
    if (res.cancelled) return;
    if (res.ok) {
      state.data = res.state;
      renderAll();
      await refreshActiveTab();
      showToast("Added runner folder", "success");
    } else if (res.error) {
      showToast(res.error, "error");
    }
  }

  async function runUpdate(runnerId, force = false) {
    const res = await callApi("update_runner", runnerId, force);
    if (!res.ok && res.error) showToast(res.error, "error");
  }

  async function runLaunch(runnerId) {
    const res = await callApi("launch_runner", runnerId);
    if (res.ok) showToast(`Launched ${res.exe}`, "success");
    else showToast(res.error || "Could not launch runner", "error");
  }

  async function copyPath(text) {
    try {
      await navigator.clipboard.writeText(text);
      showToast("Copied folder path", "info");
    } catch (_) {}
  }

  async function handleDroppedFiles(fileList) {
    const active = activeRunner();
    if (!active) return;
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
      renderAll();
      renderMods();
      showToast(`Installed ${total} file${total === 1 ? "" : "s"}`, "success");
    }
  }

  window.__viseEvent = (event, payload) => {
    if (event === "state" && payload) {
      state.data = payload;
      renderAll();
      refreshActiveTab();
    } else if (event === "busy" && payload && state.data) {
      state.data.busy = payload.busy;
      state.data.busy_label = payload.label;
      renderAll();
    } else if (event === "activity" && payload && state.data) {
      state.data.activity = [...(state.data.activity || []), payload].slice(-250);
      renderActivity();
      $("#status-text").textContent = payload.message;
    } else if (event === "toast" && payload) {
      showToast(payload.message, payload.tone || "info");
    }
  };

  function bindEvents() {
    $("#win-min").onclick = () => callApi("window_minimize");
    $("#win-max").onclick = () => callApi("window_toggle_maximize");
    $("#win-close").onclick = () => callApi("window_close");

    // Sidebar
    $("#btn-refresh-runners").onclick = async () => {
      const res = await callApi("refresh_runners");
      if (res.ok) {
        state.data = res.state;
        renderAll();
        await refreshActiveTab();
      }
    };
    $("#btn-add-folder").onclick = addCustomRunner;
    $("#btn-empty-add").onclick = addCustomRunner;
    $("#runner-list").onclick = (e) => {
      const item = e.target.closest("[data-select-runner]");
      if (item) selectRunner(item.dataset.selectRunner);
    };
    $("#btn-update-all").onclick = () => callApi("update_all_runners");
    $("#btn-check-updates").onclick = () => callApi("check_updates");
    $("#btn-activity").onclick = () => toggleDrawer();
    $("#btn-open-prefs").onclick = openPreferencesModal;

    // Self-update strip
    $("#btn-apply-self-update").onclick = () => callApi("apply_manager_update");
    $("#btn-dismiss-self-update").onclick = async () => {
      const res = await callApi("dismiss_manager_update");
      if (res.ok) {
        state.data = res.state;
        renderAll();
      }
    };

    // Tabs
    $$(".tab-btn").forEach((btn) => {
      btn.onclick = () => switchTab(btn.dataset.tab);
    });

    // Mods
    $("#mods-filter").onclick = (e) => {
      const btn = e.target.closest("[data-filter]");
      if (!btn) return;
      state.modsFilter = btn.dataset.filter;
      $$("#mods-filter .filter-btn").forEach((b) => b.classList.toggle("active", b === btn));
      renderMods();
    };
    $("#mods-search").oninput = (e) => {
      state.modsQuery = e.target.value;
      renderMods();
    };
    $("#btn-open-mods-folder").onclick = () => {
      const act = activeRunner();
      if (act) callApi("open_path", act.runner_dir);
    };
    $("#btn-browse-mod").onclick = async () => {
      const res = await callApi("browse_and_install_mod");
      if (res.cancelled) return;
      if (res.mods) state.mods = { plugins: res.mods.plugins || [], scripts: res.mods.scripts || [] };
      if (res.state) state.data = res.state;
      renderAll();
      renderMods();
      if (res.installed && res.installed.length) showToast(`Installed ${res.installed.length} file(s)`, "success");
      if (res.errors && res.errors.length) showToast(res.errors[0], "error");
    };
    $("#mod-list").addEventListener("change", async (e) => {
      const input = e.target.closest("[data-toggle-kind]");
      if (!input) return;
      const method = input.dataset.toggleKind === "plugin" ? "toggle_plugin" : "toggle_script";
      const res = await callApi(method, input.dataset.toggleName, input.checked);
      if (res.ok) {
        state.mods = { plugins: res.mods.plugins || [], scripts: res.mods.scripts || [] };
        state.data = res.state;
        renderAll();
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

    // Whole-pane drag & drop
    const mainPane = $("#main-pane");
    mainPane.addEventListener("dragenter", (e) => {
      e.preventDefault();
      state.dragDepth += 1;
      const act = activeRunner();
      if (act) {
        $("#drop-overlay-title").textContent = `Drop to install into ${act.title}`;
        $("#drop-overlay").hidden = false;
      }
    });
    mainPane.addEventListener("dragover", (e) => e.preventDefault());
    mainPane.addEventListener("dragleave", () => {
      state.dragDepth = Math.max(0, state.dragDepth - 1);
      if (state.dragDepth === 0) $("#drop-overlay").hidden = true;
    });
    mainPane.addEventListener("drop", (e) => {
      e.preventDefault();
      state.dragDepth = 0;
      $("#drop-overlay").hidden = true;
      handleDroppedFiles(e.dataTransfer && e.dataTransfer.files);
    });

    // Presets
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
      const res = await callApi("toggle_preset", input.dataset.presetId, input.checked);
      if (res.ok) {
        state.presets = { presets: res.data.presets || [], conflicts: res.data.conflicts || [] };
        state.data = res.state;
        renderAll();
        renderPresets();
      } else {
        input.checked = !input.checked;
        showToast(res.error || "Failed to update preset", "error");
      }
    });

    // Config
    $("#config-mode-tabs").onclick = (e) => {
      const btn = e.target.closest("[data-subtab]");
      if (!btn) return;
      state.configSubtab = btn.dataset.subtab;
      $$("#config-mode-tabs .filter-btn").forEach((b) => b.classList.toggle("active", b === btn));
      $$(".subview").forEach((v) => v.classList.toggle("active", v.id === `subview-${state.configSubtab}`));
    };
    $("#config-guided-groups").addEventListener("change", (e) => {
      const el = e.target.closest("[data-ini-key]");
      if (!el) return;
      state.guidedDraft[el.dataset.iniKey] = el.type === "checkbox" ? (el.checked ? "true" : "false") : el.value;
      state.configDirty = true;
      updateDirtyUI();
    });
    $("#raw-ini-editor").oninput = (e) => {
      state.rawDraft = e.target.value;
      state.configDirty = true;
      updateDirtyUI();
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
    };

    // Logs
    $("#logs-level-filter").onclick = (e) => {
      const btn = e.target.closest("[data-level]");
      if (!btn) return;
      state.logsLevel = btn.dataset.level;
      $$("#logs-level-filter .filter-btn").forEach((b) => b.classList.toggle("active", b === btn));
      renderLogs();
    };
    $("#logs-search").oninput = (e) => {
      state.logsQuery = e.target.value;
      renderLogs();
    };
    $("#logs-live-toggle").onchange = (e) => setLiveTail(e.target.checked);
    $("#btn-reload-logs").onclick = () => loadLogs();
    $("#btn-export-bundle").onclick = async () => {
      const res = await callApi("export_support_bundle");
      if (res.cancelled) return;
      if (res.ok) showToast(`Exported ${res.filename}`, "success");
      else showToast(res.error || "Export failed", "error");
    };

    // Statusbar / Drawer / Modal / Global clicks
    $("#btn-status-release").onclick = showReleaseNotes;
    $("#btn-close-drawer").onclick = () => toggleDrawer(false);
    $("#drawer-backdrop").onclick = () => toggleDrawer(false);
    $("#btn-clear-activity").onclick = async () => {
      await callApi("clear_activity");
      if (state.data) state.data.activity = [];
      renderActivity();
    };
    $("#modal-close").onclick = closeModal;
    $("#modal-backdrop").onclick = (e) => {
      if (e.target === $("#modal-backdrop")) closeModal();
    };

    document.addEventListener("click", (e) => {
      const ext = e.target.closest("[data-external]");
      if (ext) {
        e.preventDefault();
        callApi("open_external_url", ext.dataset.external);
      }
      const menu = $("#hdr-menu");
      if (menu && !menu.hidden && !e.target.closest(".menu-wrap")) menu.hidden = true;
    });

    document.addEventListener("keydown", (e) => {
      if (e.key === "Escape") {
        closeModal();
        toggleDrawer(false);
      } else if (e.ctrlKey && e.key.toLowerCase() === "s" && state.tab === "config" && state.configDirty) {
        e.preventDefault();
        saveConfig();
      } else if (e.key === "F5") {
        e.preventDefault();
        callApi("check_updates");
      } else if (e.ctrlKey && ["1", "2", "3", "4"].includes(e.key)) {
        switchTab(["mods", "presets", "config", "logs"][Number(e.key) - 1]);
      }
    });
  }

  async function boot() {
    bindEvents();
    const initial = await callApi("get_state");
    if (initial && initial.app) {
      state.data = initial;
      renderAll();
      await refreshActiveTab();
    }
  }

  if (window.pywebview && window.pywebview.api) {
    boot();
  } else {
    window.addEventListener("pywebviewready", boot, { once: true });
    setTimeout(() => {
      if (!state.data && window.pywebview && window.pywebview.api) boot();
    }, 120);
  }
})();
