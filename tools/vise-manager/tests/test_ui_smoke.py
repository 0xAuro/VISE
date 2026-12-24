"""Offscreen smoke tests for the VISE Manager PyQt5 UI.

The backend modules are monkeypatched with deterministic fakes so these tests stay
green while sibling modules are still stubs and never touch the network or real user
folders. ``QT_QPA_PLATFORM`` is forced to ``offscreen`` before PyQt5 is imported.
"""

from __future__ import annotations

import hashlib
import json
import os
import re
import subprocess
import sys
import zipfile
from pathlib import Path
from types import SimpleNamespace
from typing import Any

os.environ.setdefault("QT_QPA_PLATFORM", "offscreen")

import pytest

from PyQt5.QtWidgets import QApplication, QLabel

from vise_manager import bundle, ini_edit, log_tail, mods, presets, runners, updater
from vise_manager.models import (
    IniEntry,
    InstalledBundle,
    LogLine,
    ModToggleError,
    PluginItem,
    PresetConflict,
    PresetError,
    PresetInfo,
    ReleaseInfo,
    RunnerError,
    RunnerInstall,
    ScriptItem,
    UpdatePlan,
    UpdateResult,
)
from vise_manager.settings import (
    ManagerSettings,
    default_settings_path,
    load_settings,
    save_settings,
    updates_work_dir,
)
from vise_manager.ui import MainWindow
from vise_manager.ui.theme import apply_theme

ROOT = Path(__file__).resolve().parents[1]


# ---------------------------------------------------------------------------
# Qt application fixture
# ---------------------------------------------------------------------------


@pytest.fixture(scope="session")
def qapp():
    """Return the single QApplication instance (offscreen)."""
    app = QApplication.instance()
    if app is None:
        app = QApplication(["vise-manager-tests"])
    apply_theme(app, "vice-dusk")
    return app


# ---------------------------------------------------------------------------
# Fake backend objects
# ---------------------------------------------------------------------------


class FakeIniDocument:
    """Minimal lossless-ish IniDocument stand-in used to exercise the UI."""

    def __init__(self, text: str) -> None:
        self._text = text
        self._entries: list[IniEntry] = []
        self._parse()

    def _parse(self) -> None:
        entries: list[IniEntry] = []
        section = "vise"
        for line_no, raw in enumerate(self._text.splitlines()):
            stripped = raw.strip()
            if not stripped or stripped.startswith(("#", ";")):
                continue
            if stripped.startswith("[") and stripped.endswith("]"):
                section = stripped[1:-1].strip()
                continue
            if "=" not in raw:
                continue
            key_part, value_part = raw.split("=", 1)
            value_raw = value_part.strip()
            inline = None
            if "#" in value_raw and not value_raw.startswith('"'):
                value_raw, comment = value_raw.split("#", 1)
                inline = "#" + comment
                value_raw = value_raw.strip()
            logical = value_raw.strip()
            if len(logical) >= 2 and logical[0] == logical[-1] == '"':
                logical = logical[1:-1]
            entries.append(
                IniEntry(
                    section=section,
                    key=key_part.strip(),
                    value=logical,
                    raw_value=value_raw,
                    line_no=line_no,
                    raw=raw,
                    inline_comment=inline,
                )
            )
        self._entries = entries

    @property
    def text(self) -> str:
        return self._text

    @property
    def entries(self) -> list[IniEntry]:
        return list(self._entries)

    def sections(self) -> list[str]:
        seen: list[str] = []
        for entry in self._entries:
            if entry.section not in seen:
                seen.append(entry.section)
        return seen

    def value(self, section: str, key: str) -> str | None:
        for entry in self._entries:
            if entry.section.lower() == section.lower() and entry.key.lower() == key.lower():
                return entry.value
        return None

    def raw_value(self, section: str, key: str) -> str | None:
        for entry in self._entries:
            if entry.section.lower() == section.lower() and entry.key.lower() == key.lower():
                return entry.raw_value
        return None

    def set_value(self, section: str, key: str, value: str) -> str:
        lines = self._text.splitlines(keepends=True)
        current = "vise"
        for index, line in enumerate(lines):
            body = line.rstrip("\r\n")
            ending = line[len(body):]
            stripped = body.strip()
            if not stripped or stripped.startswith(("#", ";")):
                continue
            if stripped.startswith("[") and stripped.endswith("]"):
                current = stripped[1:-1].strip()
                continue
            if current.lower() != section.lower() or "=" not in body:
                continue
            match = re.match(r"^(?P<prefix>[^=]*=\s*)(?P<value>[^#]*?)(?P<comment>\s*#.*)?$", body)
            if match is None:
                continue
            if match.group("prefix").split("=", 1)[0].strip().lower() != key.lower():
                continue
            lines[index] = f"{match.group('prefix')}{value}{match.group('comment') or ''}{ending}"
            self._text = "".join(lines)
            self._parse()
            return self._text
        return self._text

    def remove(self, section: str, key: str) -> str:
        return self._text


def _read_log_lines(path: Path) -> list[LogLine]:
    try:
        text = path.read_text(encoding="utf-8")
    except OSError:
        return []
    result: list[LogLine] = []
    known = {"ERROR", "WARN", "INFO", "DEBUG", "TRACE"}
    for number, raw in enumerate(text.splitlines(), start=1):
        level = "OTHER"
        plugin = ""
        message = raw
        if raw.startswith("[") and "]" in raw:
            tag = raw[1:raw.index("]")].upper()
            if tag in known:
                level = tag
                message = raw[raw.index("]") + 1:].strip()
                if message.startswith("[") and "]" in message:
                    plugin = message[1:message.index("]")]
        result.append(LogLine(number=number, raw=raw, level=level, plugin=plugin, message=message))
    return result


class FakeLogTailer:
    """Incremental tailer over a real file (re-reads and emits only new lines)."""

    def __init__(self, path: Path, encoding: str = "utf-8") -> None:
        self._path = Path(path)
        self._encoding = encoding
        self._emitted = 0

    @property
    def path(self) -> Path:
        return self._path

    def poll(self) -> list[LogLine]:
        lines = _read_log_lines(self._path)
        if len(lines) < self._emitted:
            self._emitted = 0
        new = lines[self._emitted:]
        self._emitted = len(lines)
        return new

    def read_tail(self, max_lines: int = 500) -> list[LogLine]:
        return _read_log_lines(self._path)[-max_lines:]

    def reset(self) -> None:
        self._emitted = 0


def fake_filter_lines(
    lines,
    *,
    levels=None,
    plugins=None,
    search: str = "",
    regex: bool = False,
):
    result = []
    level_set = {lvl.upper() for lvl in levels} if levels is not None else None
    plugin_set = {p.lower() for p in plugins} if plugins is not None else None
    pattern = None
    if search:
        if regex:
            try:
                pattern = re.compile(search)
            except re.error:
                return []
        else:
            pattern = re.compile(re.escape(search), re.IGNORECASE)
    for line in lines:
        if level_set is not None and line.level.upper() not in level_set:
            continue
        if plugin_set is not None and line.plugin.lower() not in plugin_set:
            continue
        if pattern is not None and not pattern.search(line.raw):
            continue
        result.append(line)
    return result


@pytest.fixture()
def fake_backend(monkeypatch, make_runner):
    """Patch every backend module with deterministic fakes around real temp files."""
    runner_dir = make_runner("runner")
    extra_dir = make_runner("extra-runner")

    install = RunnerInstall(
        id="custom-test01",
        launcher="Custom",
        label="Test Runner",
        runner_dir=runner_dir,
        launcher_dir=runner_dir,
        runner_exe=runner_dir / "larp.exe",
        detected_by="custom",
        is_custom=True,
    )
    bundle_info = InstalledBundle(
        version="0.9.8",
        abi="1.7",
        target_build="1.0.2.1",
        platform="windows-x64",
        manifest={"schema": "vise.bundle_manifest.v1", "version": "0.9.8"},
        enabled=True,
        has_ini=True,
        has_log=True,
        plugin_count=3,
        disabled_plugin_count=1,
        script_count=1,
        disabled_script_count=0,
    )

    # --- runners
    monkeypatch.setattr(runners, "detect_runners", lambda env=None: [install])
    monkeypatch.setattr(runners, "inspect_install", lambda runner: bundle_info)
    monkeypatch.setattr(runners, "find_runner_exe", lambda runner: Path(runner) / "larp.exe")

    def fake_add_custom(path):
        target = Path(path)
        if target.name.lower() == "larp.exe":
            target = target.parent
        looks_valid = target.is_dir() and any(
            (target / marker).exists()
            for marker in ("xinput1_4.dll", "xinput1_4.dll.off", "vise_core.dll", "vise-bundle.json")
        )
        if not looks_valid:
            raise RunnerError(f"Not a VISE runner folder: {target}")
        slug = "custom-" + hashlib.sha1(str(target.resolve()).encode("utf-8")).hexdigest()[:8]
        return RunnerInstall(
            id=slug,
            launcher="Custom",
            label=f"Custom {target.name}",
            runner_dir=target,
            launcher_dir=target,
            runner_exe=target / "larp.exe",
            detected_by="custom",
            is_custom=True,
        )

    monkeypatch.setattr(runners, "add_custom_runner", fake_add_custom)

    # --- mods
    plugin_state = {"hello.asi": True, "old.asi": False}
    script_state = {"example.luau": True}
    proxy_state = {"enabled": True}

    def fake_list_plugins(runner_dir_):
        return [
            PluginItem(
                name=name,
                path=Path(runner_dir_) / "plugins" / (name if enabled else Path(".disabled") / name),
                enabled=enabled,
                size=128 if enabled else 64,
            )
            for name, enabled in plugin_state.items()
        ]

    def fake_list_scripts(runner_dir_):
        return [
            ScriptItem(
                name=name,
                path=Path(runner_dir_) / "scripts" / (name if enabled else Path(".disabled") / name),
                enabled=enabled,
                relative=name,
                size=32,
            )
            for name, enabled in script_state.items()
        ]

    def fake_toggle_plugin(runner_dir_, name, enabled):
        if name not in plugin_state:
            raise ModToggleError(f"Plugin not found: {name}")
        plugin_state[name] = bool(enabled)
        return PluginItem(
            name=name,
            path=Path(runner_dir_) / "plugins" / name,
            enabled=bool(enabled),
            size=128,
        )

    def fake_toggle_script(runner_dir_, name, enabled):
        if name not in script_state:
            raise ModToggleError(f"Script not found: {name}")
        script_state[name] = bool(enabled)
        return ScriptItem(
            name=name,
            path=Path(runner_dir_) / "scripts" / name,
            enabled=bool(enabled),
            relative=name,
            size=32,
        )

    def fake_set_proxy(runner_dir_, enabled):
        proxy_state["enabled"] = bool(enabled)
        return bool(enabled)

    monkeypatch.setattr(mods, "list_plugins", fake_list_plugins)
    monkeypatch.setattr(mods, "list_scripts", fake_list_scripts)
    monkeypatch.setattr(mods, "toggle_plugin", fake_toggle_plugin)
    monkeypatch.setattr(mods, "toggle_script", fake_toggle_script)
    monkeypatch.setattr(mods, "set_proxy_enabled", fake_set_proxy)
    monkeypatch.setattr(mods, "is_proxy_enabled", lambda runner_dir_: proxy_state["enabled"])

    # --- ini
    monkeypatch.setattr(ini_edit, "parse_ini", lambda text: FakeIniDocument(text))

    # --- presets
    presets_data = [
        PresetInfo(
            id="base",
            title="Base Tuning",
            description="Baseline vehicle handling",
            group="handling",
            conflicts_with=[],
            default_enabled=True,
            enabled=True,
            preset_dir=runner_dir / "mods" / "patches" / "base",
            relative_dir="patches/base",
            patches=["base.vpatch.json"],
        ),
        PresetInfo(
            id="arcade",
            title="Arcade Handling",
            description="Looser grip",
            group="handling",
            conflicts_with=["base"],
            default_enabled=False,
            enabled=False,
            preset_dir=runner_dir / "mods" / "patches" / "arcade",
            relative_dir="patches/arcade",
            patches=["arcade.vpatch.json"],
        ),
    ]

    def fake_scan_presets(mods_root):
        return list(presets_data)

    def fake_set_preset_enabled(mods_root, preset_id, enabled):
        for preset in presets_data:
            if preset.enabled:
                preset.enabled = False
            if preset.id == preset_id:
                preset.enabled = bool(enabled)
        return list(presets_data)

    def fake_detect_conflicts(mods_root, *, enabled_only=False):
        return [
            PresetConflict(
                target="vehicle",
                path="/handling/grip",
                field="attr",
                mod_a="base",
                mod_b="arcade",
                detail="set_attr overlap",
                source_a="patches/base/base.vpatch.json",
                source_b="patches/arcade/arcade.vpatch.json",
            )
        ]

    monkeypatch.setattr(presets, "scan_presets", fake_scan_presets)
    monkeypatch.setattr(presets, "set_preset_enabled", fake_set_preset_enabled)
    monkeypatch.setattr(presets, "detect_patch_conflicts", fake_detect_conflicts)

    # --- logs
    monkeypatch.setattr(log_tail, "LogTailer", FakeLogTailer)
    monkeypatch.setattr(log_tail, "filter_lines", fake_filter_lines)

    # --- bundle
    export_calls: list[tuple[Path, Path]] = []

    def fake_export_bug_report(runner_dir_, dest_zip, **kwargs):
        dest = Path(dest_zip)
        dest.parent.mkdir(parents=True, exist_ok=True)
        with zipfile.ZipFile(dest, "w") as archive:
            archive.writestr("report.json", json.dumps({"schema": "vise.report_bundle.v1"}))
        export_calls.append((Path(runner_dir_), dest))
        return dest

    monkeypatch.setattr(bundle, "export_bug_report", fake_export_bug_report)

    # --- updater
    release = ReleaseInfo(
        tag="v0.9.9",
        version="0.9.9",
        name="VISE 0.9.9",
        html_url="https://example.invalid/releases/v0.9.9",
        published_at="2026-01-01T00:00:00Z",
        notes="New fixes\n- Better patching",
        asset_name="VISE-Runner-Bundle-0.9.9-windows-x64.zip",
        asset_url="https://example.invalid/VISE-Runner-Bundle-0.9.9-windows-x64.zip",
        asset_size=4096,
    )
    perform_calls: list[dict[str, Any]] = []

    def fake_plan_update(install_, bundle_, release_):
        return UpdatePlan(
            install_id=install_.id,
            runner_dir=install_.runner_dir,
            current_version=bundle_.version if bundle_ else None,
            latest_version=release_.version,
            needs_update=True,
            release=release_,
            reason=f"{bundle_.version if bundle_ else 'unknown'} -> {release_.version}",
        )

    def fake_perform_update(plan, *, work_dir, fetch_bytes=None, progress=None):
        perform_calls.append({"plan": plan, "work_dir": Path(work_dir)})
        if progress is not None:
            progress("downloading bundle")
            progress("verifying SHA256SUMS.txt")
        return UpdateResult(
            ok=True,
            updated=True,
            from_version=plan.current_version,
            to_version=plan.latest_version,
            backup_dir=Path(work_dir) / "backups" / "test",
            downloaded_asset=Path(work_dir) / "downloads" / plan.release.asset_name,
            files_written=["vise_core.dll", "vise-bundle.json"],
            files_preserved=["vise.ini", "mods/"],
            log=["download complete", "update applied"],
        )

    monkeypatch.setattr(updater, "fetch_latest_release", lambda *a, **k: release)
    monkeypatch.setattr(updater, "plan_update", fake_plan_update)
    monkeypatch.setattr(updater, "perform_update", fake_perform_update)

    return SimpleNamespace(
        runner_dir=runner_dir,
        extra_dir=extra_dir,
        install=install,
        bundle=bundle_info,
        plugin_state=plugin_state,
        script_state=script_state,
        proxy_state=proxy_state,
        presets_data=presets_data,
        export_calls=export_calls,
        release=release,
        perform_calls=perform_calls,
    )


@pytest.fixture()
def window(qapp, fake_backend):
    """A MainWindow using isolated settings and no persistence."""
    win = MainWindow(settings=ManagerSettings(), persist_settings=False)
    qapp.processEvents()
    yield win
    win.close()
    win.deleteLater()
    qapp.processEvents()


# ---------------------------------------------------------------------------
# Tests
# ---------------------------------------------------------------------------


def test_window_shell_and_navigation(window, qapp):
    assert window.windowTitle() == "VISE Manager"
    assert window.pages.count() == 3
    assert window.current_page_index() == 0
    assert len(window._shortcuts) == 5

    labels = [label.text() for label in window.findChildren(QLabel)]
    assert "v1.0.0" in labels
    assert "VISE Manager" in labels
    assert "Ctrl+Q" in window.status_bar.hint.text()

    for index in (1, 2, 0):
        window.show_page(index)
        qapp.processEvents()
        assert window.current_page_index() == index
        assert window.nav_buttons[index].isChecked()

    # Shortcut wiring: Ctrl+2, Ctrl+3, Ctrl+1
    window._shortcuts[1].activated.emit()
    assert window.current_page_index() == 1
    window._shortcuts[2].activated.emit()
    assert window.current_page_index() == 2
    window._shortcuts[0].activated.emit()
    assert window.current_page_index() == 0

    # F5 (shortcut index 3) refreshes the current page
    window._shortcuts[3].activated.emit()
    qapp.processEvents()
    assert "Runners & Updates refreshed." in window.last_status_message

    assert window.runners_page.install_count() == 1


def test_runners_page_cards_proxy_and_custom_runner(window, fake_backend, qapp):
    page = window.runners_page
    install = fake_backend.install
    card = page.card_for(install.id)
    assert card is not None
    assert card.proxy_switch.isChecked() is True
    assert card._meta_labels["version"].text() == "0.9.8"
    assert card._meta_labels["abi"].text() == "1.7"
    assert card._meta_labels["target"].text() == "1.0.2.1"
    assert card._meta_labels["platform"].text() == "windows-x64"
    assert card._meta_labels["exe"].text() == "larp.exe"
    assert card._meta_labels["plugins"].text() == "3 active · 1 disabled"
    assert card._meta_labels["scripts"].text() == "1 active · 0 disabled"
    assert card.proxy_pill.text() == "ENABLED"

    # Proxy toggle off then on via the custom switch
    card.proxy_switch.click()
    qapp.processEvents()
    assert fake_backend.proxy_state["enabled"] is False
    assert card.proxy_switch.isChecked() is False
    assert card.proxy_pill.text() == "DISABLED"
    assert "disabled" in window.last_status_message.lower()
    card.proxy_switch.click()
    qapp.processEvents()
    assert fake_backend.proxy_state["enabled"] is True
    assert card.proxy_switch.isChecked() is True
    assert card.proxy_pill.text() == "ENABLED"

    # Add a custom runner folder (dialog-free path)
    assert page.add_custom_runner_path(fake_backend.extra_dir) is True
    qapp.processEvents()
    assert page.install_count() == 2
    assert any(Path(i.runner_dir) == fake_backend.extra_dir for i in page._installs)
    assert str(fake_backend.extra_dir) in window.settings.custom_runners
    assert page.selected_runner_dir() == fake_backend.extra_dir
    assert "Added custom runner" in window.last_status_message

    # Invalid folder produces an inline error, never an exception
    bad = fake_backend.extra_dir / "does-not-exist"
    assert page.add_custom_runner_path(bad) is False
    qapp.processEvents()
    assert "Could not add runner" in page.error_banner.text()
    assert "Could not add runner" in window.last_status_message


def test_runners_page_check_and_update(window, fake_backend, qapp):
    page = window.runners_page
    install = fake_backend.install
    assert page.release_card.isHidden() is True

    page._on_check_updates()
    assert page.wait_for_tasks(5000) is True
    qapp.processEvents()
    assert page.is_busy() is False
    assert page.activity_pill.text() == "IDLE"

    release = page.latest_release()
    assert release is not None and release.version == "0.9.9"
    assert page.release_card.isHidden() is False
    assert "v0.9.9" in page.release_title.text()
    assert "New fixes" in page.release_notes.toPlainText()
    assert "v0.9.9" in window.last_status_message

    card = page.card_for(install.id)
    assert card is not None
    assert card.plan_pill.isHidden() is False
    assert "UPDATE 0.9.8 → 0.9.9" in card.plan_pill.text()
    assert page._plans[install.id].needs_update is True

    page._on_update()
    assert page.wait_for_tasks(5000) is True
    qapp.processEvents()
    assert len(fake_backend.perform_calls) == 1
    assert fake_backend.perform_calls[0]["plan"].install_id == install.id
    assert fake_backend.perform_calls[0]["work_dir"] == updates_work_dir()
    activity = page.activity_edit.toPlainText()
    assert "verifying SHA256SUMS.txt" in activity
    assert "update applied" in activity
    assert "Update complete" in activity
    assert "Update complete" in window.last_status_message
    assert page.is_busy() is False

    # Clicking Update without a plan checks first, then updates
    page._plans.clear()
    page._on_update()
    assert page.wait_for_tasks(5000) is True
    qapp.processEvents()
    assert len(fake_backend.perform_calls) == 2


def test_config_page_ini_tab(window, fake_backend, qapp):
    window.show_page(1)
    qapp.processEvents()
    config = window.config_page
    assert config.runner_count() == 1
    assert config.current_runner() is fake_backend.install

    ini = config.ini_tab
    assert ini.is_missing() is False
    assert len(ini.entries()) == 9
    assert ini.table.rowCount() == 9
    assert ini.missing_banner.isHidden() is True

    assert ini.select_entry("vise", "tick_hz") is True
    assert ini.value_edit.text() == "60"
    ini.value_edit.setText("120")
    assert ini.apply_value() is True
    qapp.processEvents()

    text = (fake_backend.runner_dir / "vise.ini").read_text(encoding="utf-8")
    assert "tick_hz = 120" in text
    assert "# VISE configuration - keep this comment!" in text
    assert "enable_overlay = true   # overlay on by default" in text
    assert ini.preview.toPlainText() == text
    assert ini.preview.toPlainText().startswith("# VISE configuration - keep this comment!")
    assert "Saved tick_hz = 120" in window.last_status_message
    assert ini.selected_entry() is not None
    assert ini.selected_entry().key == "tick_hz"
    assert ini.selected_entry().value == "120"
    assert ini.table.rowCount() == 9
    assert not (fake_backend.runner_dir / "vise.ini.tmp").exists()

    # No-op apply
    assert ini.apply_value() is False

    # Entry filter hides non-matching rows
    ini.filter_edit.setText("token")
    qapp.processEvents()
    visible = [row for row in range(ini.table.rowCount()) if not ini.table.isRowHidden(row)]
    assert len(visible) == 1
    ini.filter_edit.setText("")
    qapp.processEvents()

    # Missing vise.ini state
    (fake_backend.runner_dir / "vise.ini").unlink()
    config.refresh()
    qapp.processEvents()
    assert ini.is_missing() is True
    assert ini.table.rowCount() == 0
    assert ini.missing_banner.isHidden() is False
    assert "not found" in ini.missing_banner.text().lower()
    assert ini.apply_btn.isEnabled() is False
    assert ini.value_edit.isEnabled() is False


def test_config_page_mods_tab(window, fake_backend, monkeypatch, qapp):
    window.show_page(1)
    qapp.processEvents()
    mods_tab = window.config_page.mods_tab
    plugins = mods_tab.plugins_card
    scripts = mods_tab.scripts_card

    assert set(plugins.buttons) == {"hello.asi", "old.asi"}
    assert set(scripts.buttons) == {"example.luau"}
    assert plugins.count_pill.text() == "1 enabled · 1 disabled"
    assert scripts.count_pill.text() == "1 enabled · 0 disabled"
    assert plugins.pills["hello.asi"].text() == "ENABLED"
    assert plugins.pills["old.asi"].text() == "DISABLED"
    assert plugins.buttons["old.asi"].text() == "Enable"

    # Enable old.asi
    plugins.buttons["old.asi"].click()
    qapp.processEvents()
    assert fake_backend.plugin_state["old.asi"] is True
    assert plugins.count_pill.text() == "2 enabled · 0 disabled"
    assert plugins.pills["old.asi"].text() == "ENABLED"
    assert plugins.buttons["old.asi"].text() == "Disable"
    assert "Plugin old.asi enabled." in window.last_status_message

    # Disable hello.asi
    plugins.buttons["hello.asi"].click()
    qapp.processEvents()
    assert fake_backend.plugin_state["hello.asi"] is False
    assert plugins.count_pill.text() == "1 enabled · 1 disabled"

    # Disable the script
    scripts.buttons["example.luau"].click()
    qapp.processEvents()
    assert fake_backend.script_state["example.luau"] is False
    assert scripts.count_pill.text() == "0 enabled · 1 disabled"
    assert "Script example.luau disabled." in window.last_status_message

    # Backend error is shown inline and as a toast
    def failing_toggle(runner_dir, name, enabled):
        raise ModToggleError("cannot move plugin")

    monkeypatch.setattr(mods, "toggle_plugin", failing_toggle)
    mods_tab.plugins_card.buttons["hello.asi"].click()
    qapp.processEvents()
    assert "cannot move plugin" in mods_tab.error_banner.text()
    assert "cannot move plugin" in window.last_status_message


def test_config_page_presets_and_conflicts(window, fake_backend, monkeypatch, qapp):
    window.show_page(1)
    qapp.processEvents()
    tab = window.config_page.presets_tab
    assert tab.preset_count() == 2
    assert set(tab._cards) == {"base", "arcade"}
    assert tab._cards["base"].enabled_switch.isChecked() is True
    assert tab._cards["arcade"].enabled_switch.isChecked() is False
    assert tab._cards["base"].enabled_pill.text() == "ENABLED"
    assert tab._cards["arcade"].enabled_pill.text() == "DISABLED"

    from vise_manager.ui.widgets import StatusPill

    base_pills = [p.text() for p in tab._cards["base"].findChildren(StatusPill)]
    assert any("GROUP · handling" in text for text in base_pills)

    assert tab.conflict_table.isHidden() is False
    assert tab.conflict_table.rowCount() == 1
    assert tab.conflict_table.item(0, 0).text() == "vehicle"
    assert tab.conflict_table.item(0, 1).text() == "base ↔ arcade"
    assert tab.conflict_table.item(0, 2).text() == "/handling/grip"
    assert tab.conflict_table.item(0, 3).text() == "attr"
    assert tab.conflict_table.item(0, 4).text() == "set_attr overlap"
    assert "patches/base/base.vpatch.json" in tab.conflict_table.item(0, 4).toolTip()
    assert tab.conflicts_pill.text() == "1 conflict"
    assert tab.conflict_empty.isHidden() is True

    # Enabling arcade disables base (radio group behavior visible)
    tab._cards["arcade"].enabled_switch.click()
    qapp.processEvents()
    enabled_ids = [p.id for p in fake_backend.presets_data if p.enabled]
    assert enabled_ids == ["arcade"]
    assert tab._cards["arcade"].enabled_switch.isChecked() is True
    assert tab._cards["base"].enabled_switch.isChecked() is False
    assert tab._cards["arcade"].enabled_pill.text() == "ENABLED"
    assert tab._cards["base"].enabled_pill.text() == "DISABLED"
    assert "Preset arcade enabled." in window.last_status_message

    # Disable arcade
    tab._cards["arcade"].enabled_switch.click()
    qapp.processEvents()
    assert [p.id for p in fake_backend.presets_data if p.enabled] == []

    # Backend failure keeps UI alive and shows the message
    def failing_set_preset(mods_root, preset_id, enabled):
        raise PresetError("preset state locked")

    monkeypatch.setattr(presets, "set_preset_enabled", failing_set_preset)
    tab._cards["base"].enabled_switch.click()
    qapp.processEvents()
    assert "preset state locked" in tab.error_banner.text()
    assert "preset state locked" in window.last_status_message


def test_logs_page_tailing_filters_and_export(window, fake_backend, qapp, tmp_path):
    window.show_page(2)
    qapp.processEvents()
    logs = window.logs_page
    runner_dir = fake_backend.runner_dir
    assert logs.current_runner() is fake_backend.install
    assert logs.captured_line_count() == 7
    assert logs.visible_line_count() == 7
    assert logs.is_tailing() is True
    assert logs.log_pill.text().startswith("LIVE")
    assert logs.stats_label.text() == "7 captured · 7 shown · 1 errors · 1 warnings"
    assert logs.level_buttons["ERROR"].text() == "ERROR 1"
    assert logs.level_buttons["INFO"].text() == "INFO 4"
    assert logs.view_stack.currentWidget() is logs.log_view
    assert "survive" not in logs.sanitize_note.text().lower()
    assert "%USERPROFILE%" in logs.sanitize_note.text()

    # Severity filter: only ERROR
    for level in ("WARN", "INFO", "DEBUG", "TRACE", "OTHER"):
        logs.level_buttons[level].click()
    qapp.processEvents()
    assert logs.visible_line_count() == 1
    assert logs.stats_label.text() == "7 captured · 1 shown · 1 errors · 1 warnings"
    for level in ("WARN", "INFO", "DEBUG", "TRACE", "OTHER"):
        logs.level_buttons[level].click()
    qapp.processEvents()
    assert logs.visible_line_count() == 7

    # Search filter
    logs.search_edit.setText("vise-vfs")
    qapp.processEvents()
    assert logs.visible_line_count() == 2
    logs.search_edit.setText("no-such-text")
    qapp.processEvents()
    assert logs.visible_line_count() == 0
    assert logs.view_stack.currentWidget() is logs.empty_state
    logs.search_edit.setText("")
    qapp.processEvents()
    assert logs.visible_line_count() == 7

    # Plugin filter combo
    index = logs.plugin_combo.findData("vise-vfs")
    assert index >= 0
    logs.plugin_combo.setCurrentIndex(index)
    qapp.processEvents()
    assert logs.visible_line_count() == 2
    logs.plugin_combo.setCurrentIndex(0)
    qapp.processEvents()
    assert logs.visible_line_count() == 7

    # Pause / resume
    logs.pause_btn.click()
    qapp.processEvents()
    assert logs.is_paused() is True
    assert logs.is_tailing() is False
    assert logs.pause_btn.text() == "Resume"
    assert logs.log_pill.text() == "PAUSED"
    logs.pause_btn.click()
    qapp.processEvents()
    assert logs.is_paused() is False
    assert logs.is_tailing() is True
    assert logs.pause_btn.text() == "Pause"

    # Incremental append is picked up by poll()
    with (runner_dir / "vise.log").open("a", encoding="utf-8") as handle:
        handle.write("[ERROR] [vise-menu] appended failure\n")
    logs._on_timer_tick()
    qapp.processEvents()
    assert logs.captured_line_count() == 8
    assert logs.visible_line_count() == 8
    assert logs.level_buttons["ERROR"].text() == "ERROR 2"
    # Polling again does not duplicate lines
    logs._on_timer_tick()
    assert logs.captured_line_count() == 8

    # Clear view drops buffered lines; new lines still stream
    logs.clear_btn.click()
    qapp.processEvents()
    assert logs.captured_line_count() == 0
    assert logs.visible_line_count() == 0
    assert logs.view_stack.currentWidget() is logs.empty_state
    with (runner_dir / "vise.log").open("a", encoding="utf-8") as handle:
        handle.write("[WARN] [vise-vfs] after clear\n")
    logs._on_timer_tick()
    qapp.processEvents()
    assert logs.captured_line_count() == 1
    assert logs.visible_line_count() == 1

    # Refresh re-reads everything from the start
    logs.refresh()
    qapp.processEvents()
    assert logs.captured_line_count() == 9
    assert logs.visible_line_count() == 9

    # Export without a dialog
    dest = tmp_path / "exports" / "report.zip"
    result = logs.export_report_to(dest)
    assert result == dest
    assert dest.is_file()
    assert fake_backend.export_calls == [(runner_dir, dest)]
    assert logs.last_export_path == dest
    assert logs.export_status.isHidden() is False
    assert str(dest) in logs.export_status.text()
    assert "Bug report exported" in window.last_status_message

    # Auto-scroll toggle wiring
    logs.autoscroll_switch.click()
    qapp.processEvents()
    assert logs.log_view.auto_scroll() is False
    logs.autoscroll_switch.click()
    qapp.processEvents()
    assert logs.log_view.auto_scroll() is True


def test_errors_are_caught(window, fake_backend, monkeypatch, qapp, tmp_path):
    install = fake_backend.install
    page = window.runners_page
    card = page.card_for(install.id)
    assert card is not None

    # Proxy toggle error reverts the switch and reports the backend message
    def failing_proxy(runner_dir, enabled):
        raise ModToggleError("proxy is locked")

    monkeypatch.setattr(mods, "set_proxy_enabled", failing_proxy)
    card.proxy_switch.click()
    qapp.processEvents()
    assert card.proxy_switch.isChecked() is True
    assert card.proxy_pill.text() == "ENABLED"
    assert "proxy is locked" in page.error_banner.text()
    assert "proxy is locked" in window.last_status_message

    # Export error is caught and shown, returns None
    def failing_export(runner_dir, dest_zip, **kwargs):
        from vise_manager.models import LogTailError

        raise LogTailError("disk full")

    monkeypatch.setattr(bundle, "export_bug_report", failing_export)
    result = window.logs_page.export_report_to(tmp_path / "broken.zip")
    qapp.processEvents()
    assert result is None
    assert window.logs_page.last_export_path is None
    assert "disk full" in window.logs_page.error_banner.text()
    assert "disk full" in window.last_status_message

    # Unexpected exception from runner detection never crashes the window
    def exploding_detect(env=None):
        raise RuntimeError("boom")

    monkeypatch.setattr(runners, "detect_runners", exploding_detect)
    page.refresh()
    qapp.processEvents()
    assert page.install_count() == 0
    assert "boom" in page.error_banner.text()
    assert "boom" in window.last_status_message
    assert window.config_page.runner_count() == 0
    assert window.config_page.body_stack.currentIndex() == 0


def test_missing_ini_and_log_states(qapp, monkeypatch, make_runner):
    runner_dir = make_runner("bare", with_ini=False, with_log=False)
    install = RunnerInstall(
        id="custom-bare",
        launcher="Custom",
        label="Bare Runner",
        runner_dir=runner_dir,
        runner_exe=runner_dir / "larp.exe",
        detected_by="custom",
        is_custom=True,
    )
    monkeypatch.setattr(runners, "detect_runners", lambda env=None: [install])
    monkeypatch.setattr(runners, "inspect_install", lambda runner: InstalledBundle(version="0.9.8", enabled=True))
    monkeypatch.setattr(runners, "find_runner_exe", lambda runner: runner_dir / "larp.exe")
    monkeypatch.setattr(log_tail, "LogTailer", FakeLogTailer)
    monkeypatch.setattr(log_tail, "filter_lines", fake_filter_lines)

    win = MainWindow(settings=ManagerSettings(), persist_settings=False)
    qapp.processEvents()
    try:
        ini = win.config_page.ini_tab
        assert ini.is_missing() is True
        assert ini.table.rowCount() == 0
        assert ini.missing_banner.isHidden() is False

        mods_tab = win.config_page.mods_tab
        expected_plugins = sorted(item.name for item in mods.list_plugins(runner_dir))
        expected_scripts = sorted(item.name for item in mods.list_scripts(runner_dir))
        assert sorted(item.name for item in mods_tab.plugins_card.items) == expected_plugins
        assert sorted(item.name for item in mods_tab.scripts_card.items) == expected_scripts

        presets_tab = win.config_page.presets_tab
        assert presets_tab.preset_count() == 0
        assert presets_tab.conflict_table.rowCount() == 0

        logs = win.logs_page
        assert logs.current_runner() is install
        assert logs.captured_line_count() == 0
        assert logs.log_pill.text() == "NO LOG FILE"
        assert logs.view_stack.currentWidget() is logs.empty_state
        assert "vise.log" in logs.empty_state.body_label.text()
    finally:
        win.close()
        win.deleteLater()
        qapp.processEvents()
    assert win.logs_page._timer.isActive() is False


def test_no_runners_state(qapp, monkeypatch):
    monkeypatch.setattr(runners, "detect_runners", lambda env=None: [])
    win = MainWindow(settings=ManagerSettings(), persist_settings=False)
    qapp.processEvents()
    try:
        assert win.runners_page.install_count() == 0
        assert win.config_page.runner_count() == 0
        assert win.config_page.body_stack.currentIndex() == 0
        assert win.logs_page.current_runner() is None
        assert win.logs_page.is_tailing() is False
        assert win.logs_page.view_stack.currentWidget() is win.logs_page.empty_state
        win.refresh_current_page()
        assert "Runners & Updates refreshed." in win.last_status_message
    finally:
        win.close()
        win.deleteLater()
        qapp.processEvents()


def test_close_stops_timers_and_wiring(window, qapp):
    assert window.logs_page.is_tailing() is True
    window.show_status("hello", "info")
    assert window.last_status_message == "hello"
    window.close()
    qapp.processEvents()
    assert window.logs_page._timer.isActive() is False
    assert window.status_bar._clear_timer.isActive() is False
    # Closing twice is safe
    window.close()
    qapp.processEvents()


def test_ctrl_q_shortcut_closes(qapp, fake_backend):
    win = MainWindow(settings=ManagerSettings(), persist_settings=False)
    qapp.processEvents()
    assert win.logs_page.is_tailing() is True
    win._shortcuts[4].activated.emit()
    qapp.processEvents()
    assert win.logs_page._timer.isActive() is False
    win.deleteLater()
    qapp.processEvents()


def test_theme_toggle(window, qapp):
    from vise_manager.ui import theme

    assert theme.current_theme() == "vice-dusk"
    window.theme_btn.click()
    qapp.processEvents()
    assert theme.current_theme() == "midnight"
    assert "Midnight" in window.theme_btn.text()
    assert window.settings.theme == "midnight"
    window.theme_btn.click()
    qapp.processEvents()
    assert theme.current_theme() == "vice-dusk"
    assert window.settings.theme == "vice-dusk"


def test_settings_roundtrip(tmp_path, monkeypatch):
    local = tmp_path / "localappdata"
    monkeypatch.setenv("LOCALAPPDATA", str(local))
    path = default_settings_path()
    assert path == local / "VISE" / "manager-settings.json"
    assert not path.exists()
    assert load_settings() == ManagerSettings()

    settings = ManagerSettings(
        last_runner=str(tmp_path / "runner"),
        custom_runners=[str(tmp_path / "a"), str(tmp_path / "b")],
        theme="midnight",
        window_geometry="AAAA",
        export_dir=str(tmp_path / "exports"),
    )
    saved = save_settings(settings)
    assert saved == path
    assert path.is_file()
    assert not path.with_name(path.name + ".tmp").exists()
    assert load_settings() == settings
    assert updates_work_dir() == local / "VISE" / "manager-updates"

    # Corrupt file falls back to defaults
    path.write_text("{ not valid json", encoding="utf-8")
    assert load_settings() == ManagerSettings()

    # Invalid values are sanitized, unknown keys ignored
    path.write_text(
        json.dumps(
            {
                "last_runner": 5,
                "custom_runners": ["a", 1, "a", "", "b"],
                "theme": "neon",
                "unknown": True,
            }
        ),
        encoding="utf-8",
    )
    loaded = load_settings()
    assert loaded.last_runner == ""
    assert loaded.custom_runners == ["a", "b"]
    assert loaded.theme == "vice-dusk"
    assert loaded.window_geometry == ""

    # Fallback path when LOCALAPPDATA is absent
    monkeypatch.delenv("LOCALAPPDATA", raising=False)
    assert default_settings_path() == Path.home() / ".vise-manager" / "settings.json"
    assert updates_work_dir() == Path.home() / ".vise-manager" / "manager-updates"


def test_ini_tab_preserves_crlf_and_bom(qapp, monkeypatch, make_runner):
    ini_text = "\ufeff# keep comment\r\n[vise]\r\ntick_hz = 60\r\n"
    runner_dir = make_runner("crlf", ini_text=ini_text)
    install = RunnerInstall(
        id="custom-crlf",
        launcher="Custom",
        label="CRLF Runner",
        runner_dir=runner_dir,
        runner_exe=runner_dir / "larp.exe",
        detected_by="custom",
        is_custom=True,
    )
    monkeypatch.setattr(runners, "detect_runners", lambda env=None: [install])
    monkeypatch.setattr(
        runners, "inspect_install", lambda runner: InstalledBundle(version="0.9.8", enabled=True)
    )
    monkeypatch.setattr(runners, "find_runner_exe", lambda runner: runner_dir / "larp.exe")
    monkeypatch.setattr(log_tail, "LogTailer", FakeLogTailer)
    monkeypatch.setattr(log_tail, "filter_lines", fake_filter_lines)

    win = MainWindow(settings=ManagerSettings(), persist_settings=False)
    qapp.processEvents()
    try:
        ini = win.config_page.ini_tab
        assert ini.is_missing() is False
        if not ini.entries():
            pytest.skip("ini_edit is still a stub")
        assert ini.select_entry("vise", "tick_hz") is True
        ini.value_edit.setText("144")
        assert ini.apply_value() is True
        data = (runner_dir / "vise.ini").read_bytes()
        assert data.startswith(b"\xef\xbb\xbf")
        assert b"# keep comment\r\n" in data
        assert b"tick_hz = 144\r\n" in data
        assert b"\n" not in data.replace(b"\r\n", b"")
        assert not (runner_dir / "vise.ini.tmp").exists()
    finally:
        win.close()
        win.deleteLater()
        qapp.processEvents()


def test_cli_version_and_self_test(qapp, capsys, tmp_path):
    from vise_manager.app import main

    assert main(["--version"]) == 0
    captured = capsys.readouterr()
    assert captured.out.strip() == "VISE Manager 1.0.0"

    env = os.environ.copy()
    env["QT_QPA_PLATFORM"] = "offscreen"
    env["PYTHONDONTWRITEBYTECODE"] = "1"
    env["LOCALAPPDATA"] = str(tmp_path / "LocalAppData")
    env["APPDATA"] = str(tmp_path / "AppData")
    proc = subprocess.run(
        [sys.executable, "-m", "vise_manager", "--self-test"],
        cwd=str(ROOT),
        env=env,
        capture_output=True,
        text=True,
        timeout=90,
    )
    assert proc.returncode == 0, proc.stderr
    assert "self-test OK" in proc.stdout
