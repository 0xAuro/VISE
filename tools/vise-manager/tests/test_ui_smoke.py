"""Offline construction, navigation, controls, persistence and CLI checks."""
import os
from pathlib import Path
import subprocess
import sys
import threading

os.environ.setdefault("QT_QPA_PLATFORM", "offscreen")

import pytest
from PyQt5.QtCore import QCoreApplication, QEvent, QThread, QTimer, Qt
from PyQt5.QtGui import QFontDatabase
from PyQt5.QtWidgets import QApplication, QDialog, QMessageBox

from vise_manager import runners, self_update, updater
from vise_manager.models import APP_VERSION, ReleaseInfo
from vise_manager.settings import ManagerSettings, default_settings_path, load_settings
from vise_manager.ui import theme
from vise_manager.ui.components import ToggleSwitch
from vise_manager.ui.icons import icon
from vise_manager.ui.main_window import MainWindow
from vise_manager.ui.overview_page import ReleaseNotesDialog, release_highlights, release_notes_html


@pytest.fixture(scope="session")
def qapp():
    from vise_manager.app import _create_application
    app = _create_application()
    app.setStyle("Fusion")
    theme.apply_theme(app, "vice-dusk")
    yield app


@pytest.fixture
def window(qapp, monkeypatch, make_runner, tmp_path):
    path = make_runner()
    install = runners.add_custom_runner(path)
    install.label = "Bogdy v3.0.0"
    install.launcher = "Bogdy"
    install.is_custom = False
    monkeypatch.setattr(runners, "detect_runners", lambda: [install])
    monkeypatch.setenv("LOCALAPPDATA", str(tmp_path / "appdata"))

    def offline(*args, **kwargs):
        raise AssertionError("Unexpected network request")

    monkeypatch.setattr(updater, "fetch_latest_release", offline)
    monkeypatch.setattr(self_update, "fetch_latest_manager_release", offline)
    monkeypatch.setattr(updater, "find_running_runner_processes", lambda path: [])
    w = MainWindow(ManagerSettings(auto_check_updates=False), persist_settings=False)
    w.resize(1200, 760)
    w.show()
    settle(w)
    yield w
    w.settings_page.drafts.clear()
    w.settings_page.original = w.settings_page.document.text
    w.logs_page.timer.stop()
    assert w.tasks.wait_for_idle()
    w.close()
    qapp.processEvents()
    QCoreApplication.sendPostedEvents(None, QEvent.DeferredDelete)
    theme.apply_theme(qapp, "vice-dusk")


def settle(window):
    assert window.tasks.wait_for_idle(5000)
    QApplication.processEvents()
    QCoreApplication.sendPostedEvents(None, QEvent.DeferredDelete)


def release():
    return ReleaseInfo("v0.9.10", "0.9.10", notes="## Improvements\n- Faster reloads\n- Better compatibility",
                       asset_name="VISE-Runner-Bundle-0.9.10-windows-x64.zip",
                       asset_url="https://example.invalid/bundle.zip")


@pytest.mark.parametrize("index", range(5))
def test_construct_and_navigate_all_views(window, index):
    window.nav_buttons[index].click()
    settle(window)
    assert window.stack.currentIndex() == index
    assert window.nav_buttons[index].isChecked()
    assert sum(b.isChecked() for b in window.nav_buttons) == 1
    assert window.pages[index].width() > 900
    assert window.pages[index].height() > 600
    assert window.pages[index].isVisible()
    assert not window.grab().isNull()
    assert not window.activity_dialog.isVisible()


def test_empty_installation_state(qapp, monkeypatch):
    monkeypatch.setattr(runners, "detect_runners", lambda: [])
    w = MainWindow(ManagerSettings(), persist_settings=False)
    assert w.active_runner is None
    assert not w.mods_page.dropzone.isEnabled()
    assert not w.settings_page.stack.widget(0).isEnabled()
    for index in range(5):
        w.navigate(index)
    w.close()


def test_add_switch_remove_custom_runner(window, make_runner):
    first = window.active_runner
    second = make_runner("second")
    window.add_runner(second)
    settle(window)
    assert len(window.installs) == 2
    assert window.active_runner.runner_dir == second
    assert window.settings_page.path == second / "vise.ini"
    assert window.logs_page.runner.runner_dir == second
    assert str(second) in window.settings.custom_runners
    window.runner_combo.setCurrentIndex(0)
    settle(window)
    assert window.active_runner.id == first.id
    window.runner_combo.setCurrentIndex(1)
    settle(window)
    window.remove_custom_runner()
    settle(window)
    assert window.active_runner.id == first.id
    assert not window.settings.custom_runners
    assert second.is_dir()


def test_duplicate_runner_not_added(window):
    window.add_runner(window.active_runner.runner_dir)
    assert len(window.installs) == 1
    assert not window.settings.custom_runners


def test_invalid_runner_nonmodal_error(window, tmp_path):
    window.add_runner(tmp_path / "absent")
    assert "does not exist" in window.last_error
    assert window.error_banner.isVisible()
    assert len(window.installs) == 1


def test_refresh_preserves_selection(window, make_runner):
    second = make_runner("second")
    window.add_runner(second)
    window.refresh_runners()
    settle(window)
    assert window.active_runner.runner_dir == second


def test_preselect_cli_runner(qapp, monkeypatch, make_runner):
    path = make_runner("preselected")
    monkeypatch.setattr(runners, "detect_runners", lambda: [])
    w = MainWindow(ManagerSettings(), persist_settings=False, preselect_runner=str(path))
    settle(w)
    assert w.active_runner.runner_dir == path
    w.close()


@pytest.mark.parametrize("name,index", [("midnight", 1), ("vice-dusk", 0)])
def test_live_theme_and_settings_persistence(window, qapp, name, index):
    window.persist_settings = True
    window.settings_page.theme_combo.setCurrentIndex(index)
    window.set_theme(name)
    window.settings_page.auto_check.setChecked(True)
    assert qapp.property("theme") == name
    saved = load_settings(default_settings_path())
    assert saved.theme == name
    assert saved.auto_check_updates
    assert theme.app_icon_path().is_file()


def test_toggle_keyboard_focus_and_icons(qapp):
    switch = ToggleSwitch(False, "Enable feature")
    assert switch.focusPolicy() == Qt.StrongFocus
    assert switch.accessibleName() == "Enable feature"
    switch.click()
    assert switch.isChecked()
    switch.setEnabled(False)
    switch.click()
    assert switch.isChecked()
    for name in ("overview", "mods", "presets", "settings", "logs", "play", "download", "upload", "folder", "copy", "refresh", "plus", "more", "chevron", "check", "close", "search", "script", "external", "activity", "warning", "trash", "vise"):
        assert not icon(name).pixmap(20, 20).isNull()
    assert QFontDatabase().families()


def test_release_notes_remove_tables_and_escape_html(window, monkeypatch):
    notes = "## Highlights\n- **Faster** reloads\n| Download | File |\n|---|---|\n| Windows | archive.zip |\n<script>unsafe()</script>\n[Details](https://example.invalid)\n```\nboilerplate\n```"
    formatted = release_notes_html(notes)
    assert "<script>" not in formatted
    assert "&lt;script&gt;" in formatted
    assert "|" not in formatted
    assert "archive.zip" not in formatted
    assert "boilerplate" not in formatted
    assert "Faster reloads" in release_highlights(notes)
    info = release()
    info.notes = notes
    window.release = info
    called = []
    monkeypatch.setattr(ReleaseNotesDialog, "exec_", lambda self: called.append(self.windowTitle()))
    window.show_release_notes()
    assert called == ["Release notes"]


def test_activity_drawer_is_on_demand(window):
    window.activity("Installed a mod")
    assert not window.activity_dialog.isVisible()
    window.show_activity()
    assert window.activity_dialog.isVisible()
    assert "Installed a mod" in window.activity_log.toPlainText()


def test_task_callbacks_on_ui_thread_and_close_waits(window, monkeypatch):
    gate = threading.Event()
    seen = []

    def work(progress):
        seen.append(QThread.currentThread() != QApplication.instance().thread())
        gate.wait(2)
        return 7

    window.run_task("Test operation", work, lambda value: seen.append(QThread.currentThread() == QApplication.instance().thread()))
    assert not window.run_task("Duplicate", lambda p: None)
    window.close()
    assert window.isVisible()
    assert window.closing
    gate.set()
    settle(window)
    window.close()
    assert seen == [True, True]
    assert not window.isVisible()


@pytest.mark.parametrize("flag,expected", [("--version", f"VISE Manager {APP_VERSION}"), ("--self-test", "self-test OK")])
def test_cli_subprocess(tmp_path, flag, expected):
    env = dict(os.environ, PYTHONDONTWRITEBYTECODE="1", QT_QPA_PLATFORM="offscreen", LOCALAPPDATA=str(tmp_path / "appdata"))
    result = subprocess.run([sys.executable, "-m", "vise_manager", flag], cwd=Path(__file__).resolve().parents[1], env=env, capture_output=True, text=True, timeout=20)
    assert result.returncode == 0, result.stderr
    assert expected in result.stdout
    assert not (tmp_path / "appdata" / "VISE" / "manager.json").exists()


def test_self_test_never_calls_network_or_modals(qapp, monkeypatch):
    from vise_manager import app

    def forbidden(*args, **kwargs):
        pytest.fail("Self-test attempted an external interaction")

    monkeypatch.setattr(updater, "fetch_latest_release", forbidden)
    monkeypatch.setattr(self_update, "fetch_latest_manager_release", forbidden)
    monkeypatch.setattr(QMessageBox, "question", forbidden)
    monkeypatch.setattr(QDialog, "exec_", forbidden)
    monkeypatch.setattr(runners, "detect_runners", lambda: [])
    assert app.main(["--self-test"]) == 0


def test_launch_uses_runner_working_directory(window, monkeypatch):
    calls = []
    monkeypatch.setattr(subprocess, "Popen", lambda args, **kw: calls.append((args, kw)))
    window.launch_active()
    assert calls[0][0] == [str(window.active_runner.runner_exe)]
    assert calls[0][1]["cwd"] == str(window.active_runner.runner_dir)


def test_copy_path_and_shortcuts(window, qapp):
    path = window.active_runner.runner_dir
    window.copy_path(path)
    assert qapp.clipboard().text() == str(path)
    assert {s.key().toString() for s in window.shortcuts} == {"Ctrl+1", "Ctrl+2", "Ctrl+3", "Ctrl+4", "Ctrl+5", "F5", "Ctrl+S", "Ctrl+Q"}
