"""UI-to-backend workflows against real files and offline release payloads."""
import json
from pathlib import Path
import zipfile

import pytest
from PyQt5.QtCore import QMimeData, QPoint, QPointF, QThread, Qt, QUrl
from PyQt5.QtGui import QDragEnterEvent, QDropEvent
from PyQt5.QtWidgets import QApplication, QDialog, QMessageBox

from test_ui_smoke import qapp, window, release, settle
from test_updater import build_bundle_zip
from vise_manager import mods, presets, runners, self_update, updater
from vise_manager.ini_edit import IniDocument
from vise_manager.models import UpdateResult
from vise_manager.ui.file_utils import read_text_preserving
from vise_manager.ui.settings_page import merge_editor_text


def manager_release():
    return self_update.ManagerReleaseInfo("v1.0.1", "1.0.1", "VISE-Manager-1.0.1-windows-x64.zip", "https://example.invalid/manager.zip")


def write_presets(root):
    for ident, group, enabled, target in (("drift", "handling", True, "handling"), ("grip", "handling", False, "handling"), ("sunset", "", True, "weather"), ("night", "", True, "weather")):
        directory = root / "mods" / "patches" / ident
        directory.mkdir(parents=True, exist_ok=True)
        (directory / "preset.json").write_text(json.dumps({"schema": "vise.xml_preset.v1", "id": ident, "title": ident.title(), "description": f"Tune {target}", "group": group, "default_enabled": enabled, "patches": ["tune.vpatch.json"]}), encoding="utf-8")
        (directory / "tune.vpatch.json").write_text(json.dumps({"schema": "vise.xml_patch.v1", "mod": ident, "target": f"common:/data/{target}.meta", "ops": [{"op": "set_text", "path": "Settings/Intensity", "value": "2" if ident == "night" else "1"}]}), encoding="utf-8")


def offline_update(window, monkeypatch):
    window.release = release()
    payload = build_bundle_zip("0.9.10")
    threads = []

    def download(info, **kwargs):
        threads.append(QThread.currentThread() != QApplication.instance().thread())
        return payload

    monkeypatch.setattr(updater, "_download_asset", download)
    return threads


def test_update_real_bundle_preserves_configuration(window, monkeypatch):
    threads = offline_update(window, monkeypatch)
    runner = window.active_runner.runner_dir
    before = (runner / "vise.ini").read_bytes()
    window.update_active()
    settle(window)
    assert threads == [True]
    assert runners.inspect_install(runner).version == "0.9.10"
    assert (runner / "vise.ini").read_bytes() == before
    assert not window.needs_update(window.active_runner)
    assert "ready" in window.activity_text.full_text


def test_install_without_cached_release_runs_fetch_in_worker(window, monkeypatch):
    runner = window.active_runner.runner_dir
    (runner / "vise-bundle.json").unlink()
    offline_update(window, monkeypatch)
    window.release = None
    threads = []

    def fetch():
        threads.append(QThread.currentThread() != QApplication.instance().thread())
        return release()

    monkeypatch.setattr(updater, "fetch_latest_release", fetch)
    window.update_active()
    settle(window)
    assert threads == [True]
    assert runners.inspect_install(runner).version == "0.9.10"


def test_update_all_only_outdated_and_legacy_manifest(window, make_runner, monkeypatch):
    first = window.active_runner
    data = json.loads((first.runner_dir / "vise-bundle.json").read_text())
    data["schema"] = "vise.runner_bundle.v1"
    (first.runner_dir / "vise-bundle.json").write_text(json.dumps(data))
    second = make_runner("second", version="0.9.7")
    current = make_runner("current", version="0.9.10")
    window.add_runner(second)
    window.add_runner(current)
    offline_update(window, monkeypatch)
    window.refresh_views()
    assert window.overview.update_all_button.isVisible()
    assert "(2)" in window.overview.update_all_button.text()
    current_bytes = (current / "vise-bundle.json").read_bytes()
    window.update_all()
    settle(window)
    assert all(runners.inspect_install(i.runner_dir).version == "0.9.10" for i in window.installs)
    assert (current / "vise-bundle.json").read_bytes() == current_bytes
    assert not window.overview.update_all_button.isVisible()


def test_update_all_continues_after_one_running_runner(window, make_runner, monkeypatch):
    blocked = window.active_runner.runner_dir
    second = make_runner("second")
    window.add_runner(second)
    offline_update(window, monkeypatch)
    monkeypatch.setattr(updater, "find_running_runner_processes", lambda path: ["larp.exe"] if path == blocked else [])
    window.update_all()
    settle(window)
    assert runners.inspect_install(blocked).version == "0.9.8"
    assert runners.inspect_install(second).version == "0.9.10"
    assert "Close the game" in window.last_error


def test_force_reinstall_even_when_current(window, monkeypatch):
    offline_update(window, monkeypatch)
    window.update_active()
    settle(window)
    calls = []
    monkeypatch.setattr(updater, "perform_update", lambda plan, **kwargs: calls.append(plan.needs_update) or UpdateResult(ok=True))
    window.update_active(force=True)
    settle(window)
    assert calls == [True]


@pytest.mark.parametrize("operation", ["update", "uninstall"])
def test_running_process_guard_prevents_mutation(window, monkeypatch, operation):
    calls = []
    window.release = release()
    monkeypatch.setattr(updater, "find_running_runner_processes", lambda path: ["larp.exe (42)"])
    monkeypatch.setattr(updater, "perform_update", lambda *a, **kw: calls.append("update"))
    monkeypatch.setattr(updater, "uninstall_vise", lambda *a, **kw: calls.append("uninstall"))
    monkeypatch.setattr(QMessageBox, "question", lambda *a, **kw: QMessageBox.Yes)
    (window.update_active if operation == "update" else window.uninstall_active)()
    settle(window)
    assert calls == []
    assert "Close the game" in window.last_error
    assert "larp.exe" in window.last_error


def test_real_uninstall_keeps_user_files(window, monkeypatch):
    runner = window.active_runner.runner_dir
    user_mod = runner / "plugins" / "user-mod.asi"
    user_mod.write_bytes(b"user")
    monkeypatch.setattr(QMessageBox, "question", lambda *a, **kw: QMessageBox.Yes)
    window.uninstall_active()
    settle(window)
    assert not (runner / "vise_core.dll").exists()
    assert not (runner / "xinput1_4.dll").exists()
    assert (runner / "vise.ini").exists()
    assert (runner / "scripts" / "example.luau").exists()
    assert user_mod.read_bytes() == b"user"


def test_cancel_uninstall_does_nothing(window, monkeypatch):
    monkeypatch.setattr(QMessageBox, "question", lambda *a, **kw: QMessageBox.Cancel)
    window.uninstall_active()
    assert not window.operation_active
    assert (window.active_runner.runner_dir / "vise_core.dll").is_file()


def test_failed_update_reported_and_controls_restored(window, monkeypatch):
    window.release = release()
    monkeypatch.setattr(updater, "perform_update", lambda *a, **kw: UpdateResult(ok=False, error="Download unavailable"))
    window.update_active()
    settle(window)
    assert "Download unavailable" in window.last_error
    assert window.stack.isEnabled()
    assert not window.operation_active


def test_release_checks_in_worker_and_manager_banner(window, monkeypatch):
    threads = []

    def checked(value):
        threads.append(QThread.currentThread() != QApplication.instance().thread())
        return value

    monkeypatch.setattr(updater, "fetch_latest_release", lambda: checked(release()))
    monkeypatch.setattr(self_update, "fetch_latest_manager_release", lambda: checked(manager_release()))
    window.check_updates()
    settle(window)
    assert threads == [True, True]
    assert window.overview.manager_banner.isVisible()
    assert window.manager_indicator.isVisible()
    window.dismiss_manager_update()
    assert not window.overview.manager_banner.isVisible()
    assert window.manager_indicator.isVisible()
    window.show_manager_update()
    assert window.overview.manager_banner.isVisible()


def test_manager_check_independent_of_bundle_failure(window, monkeypatch):
    monkeypatch.setattr(updater, "fetch_latest_release", lambda: (_ for _ in ()).throw(OSError("Offline")))
    monkeypatch.setattr(self_update, "fetch_latest_manager_release", manager_release)
    window.check_updates()
    settle(window)
    assert window.manager_release.version == "1.0.1"
    assert "Offline" in window.last_error


def test_manager_self_update_stages_on_worker_and_launches_helper(window, monkeypatch, tmp_path):
    window.set_manager_release(manager_release())
    threads = []
    helper = tmp_path / "apply.cmd"
    monkeypatch.setattr(self_update, "is_frozen_app", lambda: True)

    def stage(info, **kw):
        threads.append(QThread.currentThread() != QApplication.instance().thread())
        kw["progress"]("Verified update")
        return self_update.SelfUpdateResult(ok=True, helper_script=helper)

    launches = []
    closes = []
    monkeypatch.setattr(self_update, "stage_manager_update", stage)
    monkeypatch.setattr(self_update, "launch_self_update_helper", lambda path: launches.append(path))
    original_close = window.close
    monkeypatch.setattr(window, "close", lambda: closes.append(True))
    window.update_manager()
    settle(window)
    assert threads == [True]
    assert launches == [helper]
    assert closes
    monkeypatch.setattr(window, "close", original_close)


def test_manager_failed_staging_does_not_launch(window, monkeypatch):
    window.set_manager_release(manager_release())
    monkeypatch.setattr(self_update, "is_frozen_app", lambda: True)
    monkeypatch.setattr(self_update, "stage_manager_update", lambda *a, **kw: self_update.SelfUpdateResult(error="Download failed"))
    calls = []
    monkeypatch.setattr(self_update, "launch_self_update_helper", lambda path: calls.append(path))
    window.update_manager()
    settle(window)
    assert not calls
    assert "Download failed" in window.last_error


def test_plugin_script_proxy_toggles_and_filters(window):
    page = window.mods_page
    original_switch = page.switches["hello.asi"]
    page.switches["hello.asi"].click()
    assert page.switches["hello.asi"] is original_switch
    assert not next(p for p in mods.list_plugins(window.active_runner.runner_dir) if p.name == "hello.asi").enabled
    page.switches["example.luau"].click()
    assert not mods.list_scripts(window.active_runner.runner_dir)[0].enabled
    window.overview.proxy_switch.click()
    assert not runners.inspect_install(window.active_runner.runner_dir).enabled
    window.overview.proxy_switch.click()
    assert runners.inspect_install(window.active_runner.runner_dir).enabled
    page.filters.setCurrentIndex(2)
    assert set(page.switches) == {"example.luau"}
    page.search.setText("missing")
    assert not page.switches
    page.search.clear()
    assert len(page.switches) == 1


@pytest.mark.parametrize("suffix,destination", [(".asi", "plugins"), (".luau", "scripts"), (".dgtex", "mods/textures"), (".vpatch.json", "mods/patches"), (".ztd", "mods/stream")])
def test_drop_install_routes_supported_files(window, tmp_path, suffix, destination):
    source = tmp_path / ("new-mod" + suffix)
    source.write_bytes(b"mod data")
    mime = QMimeData()
    mime.setUrls([QUrl.fromLocalFile(str(source))])
    enter = QDragEnterEvent(QPoint(10, 10), Qt.CopyAction, mime, Qt.LeftButton, Qt.NoModifier)
    window.mods_page.dropzone.dragEnterEvent(enter)
    assert enter.isAccepted()
    drop = QDropEvent(QPointF(10, 10), Qt.CopyAction, mime, Qt.LeftButton, Qt.NoModifier)
    window.mods_page.dropzone.dropEvent(drop)
    settle(window)
    assert drop.isAccepted()
    assert (window.active_runner.runner_dir / destination / source.name).read_bytes() == b"mod data"


def test_zip_mod_pack_install_and_existing_file_protection(window, tmp_path):
    source = tmp_path / "mod-pack.zip"
    with zipfile.ZipFile(source, "w") as zf:
        zf.writestr("plugins/custom.asi", b"mod")
        zf.writestr("scripts/custom.luau", "print('hello')")
    window.mods_page.install_files([str(source)])
    settle(window)
    assert "custom.asi" in window.mods_page.switches
    assert "custom.luau" in window.mods_page.switches
    window.mods_page.install_files([str(source)])
    settle(window)
    assert "already exists" in window.last_error


def test_presets_mutual_exclusion_conflict_details_and_toggle(window, monkeypatch):
    root = window.active_runner.runner_dir
    write_presets(root)
    page = window.presets_page
    page.refresh()
    assert len(page.presets) == 4
    assert len(page.conflicts) == 1
    window.navigate(2)
    assert page.warning.isVisible()
    assert page.conflicts[0].target == "common:/data/weather.meta"
    page.switches["grip"].click()
    enabled = {p.id for p in presets.scan_presets(root / "mods") if p.enabled}
    assert "grip" in enabled and "drift" not in enabled
    page.switches["night"].click()
    assert not page.conflicts
    assert not page.warning.isVisible()
    page.switches["night"].click()
    inspected = []
    monkeypatch.setattr(QDialog, "exec_", lambda dialog: inspected.append(dialog.windowTitle()))
    page.show_conflicts()
    assert inspected == ["Patch conflicts"]


def test_missing_patch_information(window):
    root = window.active_runner.runner_dir
    write_presets(root)
    (root / "mods/patches/drift/tune.vpatch.json").unlink()
    window.presets_page.refresh()
    assert next(p for p in window.presets_page.presets if p.id == "drift").missing_patches == ["tune.vpatch.json"]


def test_guided_and_raw_lossless_round_trip(window):
    page = window.settings_page
    path = page.path
    original = '\ufeff; preserved\r\n[vise]\r\ntick_hz = 60 ; keep\r\nlog_level = info\nunknown = "a#b;c"\r\n[overlay]\r\ncustom = unchanged\r\n'
    path.write_bytes(original.encode("utf-8"))
    page.revert()
    page.controls[("vise", "tick_hz")].setValue(90)
    assert page.dirty
    assert "tick_hz = 90 ; keep\r\n" in page.document.text
    page.tabs.setCurrentIndex(1)
    assert "tick_hz = 90" in page.raw_editor.toPlainText()
    page.raw_editor.setPlainText(page.raw_editor.toPlainText().replace("log_level = info", "log_level = debug"))
    assert page.save()
    saved = read_text_preserving(path)
    assert saved == original.replace("tick_hz = 60", "tick_hz = 90").replace("log_level = info", "log_level = debug")
    page.tabs.setCurrentIndex(0)
    assert page.controls[("vise", "log_level")].currentText() == "debug"
    assert not page.dirty
    page.controls[("vise", "tick_hz")].setValue(120)
    page.revert()
    assert page.controls[("vise", "tick_hz")].value() == 90


@pytest.mark.parametrize("text", ["[vise]\r\nx = 1\r\n", "\ufeff[custom]\nx=1\r\ny=2", "# first\n\n[vise]\r\n", "", "[vise]\nx=1"])
def test_raw_noop_preserves_bytes(text):
    visible = text.removeprefix("\ufeff").replace("\r\n", "\n")
    assert merge_editor_text(text, visible) == text


def test_raw_append_to_unterminated_file_keeps_line_boundary():
    assert merge_editor_text("[vise]\r\nx=1", "[vise]\nx=1\ny=2\n") == "[vise]\r\nx=1\r\ny=2\r\n"


def test_unsaved_drafts_survive_runner_switch(window, make_runner):
    first = window.active_runner
    page = window.settings_page
    page.set_value("vise", "tick_hz", "90")
    second = make_runner("second")
    window.add_runner(second)
    page.set_value("vise", "tick_hz", "120")
    window.select_runner(first.id)
    settle(window)
    assert page.document.value("vise", "tick_hz") == "90"
    assert page.has_unsaved()
    assert page.save_all()
    assert IniDocument(read_text_preserving(first.runner_dir / "vise.ini")).value("vise", "tick_hz") == "90"
    assert IniDocument(read_text_preserving(second / "vise.ini")).value("vise", "tick_hz") == "120"
    assert not page.has_unsaved()


def test_external_ini_change_never_silently_overwritten(window):
    page = window.settings_page
    page.set_value("vise", "tick_hz", "90")
    page.path.write_text("[vise]\ntick_hz = 120\n")
    assert not page.save()
    assert "outside Manager" in window.last_error
    assert "120" in page.path.read_text()
    page.revert()
    assert page.document.value("vise", "tick_hz") == "120"


def test_logs_filter_search_tail_pause_and_rotation(window):
    page = window.logs_page
    window.navigate(4)
    settle(window)
    assert page.lines
    page.filters.setCurrentIndex(1)
    assert all(line.level == "ERROR" for line in page.filtered_lines)
    page.filters.setCurrentIndex(2)
    assert all(line.level == "WARN" for line in page.filtered_lines)
    page.filters.setCurrentIndex(3)
    assert all(line.level == "INFO" for line in page.filtered_lines)
    page.filters.setCurrentIndex(0)
    page.search.setText("vise-vfs")
    assert all("vise-vfs" in line.raw for line in page.filtered_lines)
    page.search.clear()
    count = len(page.lines)
    path = window.active_runner.runner_dir / "vise.log"
    with path.open("a", encoding="utf-8") as handle:
        handle.write("[INFO] Live appended line\n")
    page.live.setChecked(False)
    page.poll()
    settle(window)
    assert len(page.lines) == count
    page.live.setChecked(True)
    page.poll()
    settle(window)
    assert len(page.lines) == count + 1
    assert "Live appended line" in page.viewer.toPlainText()
    path.write_text("[WARN] Rotated log\n")
    page.poll()
    settle(window)
    assert len(page.lines) == 1
    assert "Rotated log" in page.viewer.toPlainText()


def test_support_export_real_archive(window, tmp_path):
    destination = tmp_path / "support.zip"
    window.logs_page.export_bundle(destination)
    settle(window)
    with zipfile.ZipFile(destination) as archive:
        assert {"report.json", "vise.log", "vise-bundle.json"} <= set(archive.namelist())
        assert "vise.ini" not in archive.namelist()
        report = json.loads(archive.read("report.json"))
        assert report["schema"] == "vise.report_bundle.v1"
        assert "hello.asi" in report["active_plugins"]
    assert str(destination) in window.activity_text.full_text


def test_real_detection_populates_shell(qapp, monkeypatch, make_runner, tmp_path):
    from vise_manager.settings import ManagerSettings
    from vise_manager.ui.main_window import MainWindow
    path = make_runner("local/VIctoryBogdy/launcher/versions/3.0.0")
    detect = runners.detect_runners
    monkeypatch.setattr(runners, "detect_runners", lambda: detect({"LOCALAPPDATA": str(tmp_path / "local")}))
    w = MainWindow(ManagerSettings(), persist_settings=False)
    settle(w)
    assert w.active_runner.launcher == "Bogdy"
    assert w.active_runner.runner_dir == path
    assert "3.0.0" in w.runner_combo.currentText()
    w.close()


def test_task_exception_recovers_window(window):
    def fail(progress):
        raise OSError("The destination is read only")

    window.run_task("Install", fail, mutate=True)
    settle(window)
    assert not window.operation_active
    assert window.stack.isEnabled()
    assert "read only" in window.last_error


def test_config_close_cancel_and_save(window, monkeypatch):
    page = window.settings_page
    page.set_value("vise", "tick_hz", "100")
    monkeypatch.setattr(QMessageBox, "question", lambda *a, **kw: QMessageBox.Cancel)
    window.close()
    assert window.isVisible()
    assert page.dirty
    monkeypatch.setattr(QMessageBox, "question", lambda *a, **kw: QMessageBox.Save)
    window.close()
    settle(window)
    assert IniDocument(read_text_preserving(page.path)).value("vise", "tick_hz") == "100"
    assert not page.has_unsaved()
