"""Application shell and coordination of backend operations."""
from pathlib import Path
import subprocess
import sys

from PyQt5.QtCore import QByteArray, QTimer, Qt, QUrl
from PyQt5.QtGui import QDesktopServices, QKeySequence
from PyQt5.QtWidgets import (QApplication, QComboBox, QDialog, QFileDialog, QFrame,
                            QHBoxLayout, QMainWindow, QMessageBox, QPlainTextEdit,
                            QProgressBar, QShortcut, QStackedWidget, QVBoxLayout, QWidget)

from .. import mods, runners, self_update, updater
from ..models import APP_NAME, APP_VERSION, UpdateError
from ..settings import ManagerSettings, save_settings, updates_work_dir
from . import theme
from .components import ElidedLabel, SelectBox, StatusPill, button, card, label, row
from .file_utils import same_path
from .icons import icon
from .logs_page import LogsPage
from .mods_page import ModsPage
from .overview_page import OverviewPage, ReleaseNotesDialog
from .presets_page import PresetsPage
from .settings_page import SettingsPage
from .workers import TaskManager


class MainWindow(QMainWindow):
    def __init__(self, settings=None, *, persist_settings=True, preselect_runner=None,
                 auto_check_on_start=False):
        super().__init__()
        self.settings = settings or ManagerSettings()
        self.persist_settings = persist_settings
        self.installs = []
        self.active_runner = None
        self.release = None
        self.manager_release = None
        self.manager_dismissed = False
        self.operation_active = False
        self.closing = False
        self.last_error = ""
        self.tasks = TaskManager(self)
        self.setWindowTitle(APP_NAME)
        self.setWindowIcon(icon("vise", "#FF5478", 32))
        self.setMinimumSize(1000, 660)
        self.resize(1200, 760)
        shell = QWidget()
        shell.setObjectName("canvas")
        self.setCentralWidget(shell)
        outer = QHBoxLayout(shell)
        outer.setContentsMargins(0, 0, 0, 0)
        outer.setSpacing(0)
        self.sidebar = QFrame()
        self.sidebar.setObjectName("sidebar")
        self.sidebar.setFixedWidth(230)
        rail = QVBoxLayout(self.sidebar)
        rail.setContentsMargins(16, 27, 16, 18)
        rail.setSpacing(12)
        mark = label()
        mark.setPixmap(icon("vise", "#FF5478", 32).pixmap(32, 32))
        brand = QVBoxLayout()
        brand.setSpacing(0)
        brand.addWidget(label("VISE", "title"))
        brand.addWidget(label("MANAGER", "micro"))
        rail.addLayout(row(mark, brand, None, label(f"v{APP_VERSION}", "micro")))
        rail.addSpacing(23)
        rail.addWidget(label("ACTIVE RUNNER", "micro"))
        switcher, switch = card("runnerCard", 12)
        self.runner_combo = SelectBox()
        self.runner_combo.setMinimumWidth(0)
        self.runner_combo.setSizeAdjustPolicy(QComboBox.AdjustToMinimumContentsLengthWithIcon)
        self.runner_combo.setMinimumContentsLength(10)
        self.runner_combo.setAccessibleName("Active runner")
        self.runner_combo.currentIndexChanged.connect(self._combo_changed)
        self.runner_tag = label("No runner selected", "muted", True)
        self.runner_status_label = StatusPill("Add a folder")
        switch.addWidget(self.runner_combo)
        switch.addWidget(self.runner_tag)
        switch.addWidget(self.runner_status_label)
        rail.addWidget(switcher)
        self.add_folder_button = button("Add folder", "plus", self.browse_runner, "quiet")
        rail.addWidget(self.add_folder_button)
        rail.addSpacing(13)
        self.nav_buttons = []
        for index, (name, glyph) in enumerate((("Overview", "overview"), ("Mods", "mods"), ("Presets", "presets"), ("Settings", "settings"), ("Logs", "logs"))):
            b = button(name, glyph, lambda i=index: self.navigate(i), "nav")
            b.setCheckable(True)
            rail.addWidget(b)
            self.nav_buttons.append(b)
        rail.addStretch()
        self.manager_indicator = button("Manager update ready", "download", self.show_manager_update, "quiet")
        self.manager_indicator.hide()
        rail.addWidget(self.manager_indicator)
        rail.addLayout(row(button("Activity", "activity", self.show_activity, "quiet"), None,
                           button("", "refresh", self.check_updates, "quiet", "Check for updates")))
        outer.addWidget(self.sidebar)
        right = QVBoxLayout()
        right.setContentsMargins(0, 0, 0, 0)
        right.setSpacing(0)
        outer.addLayout(right, 1)
        self.error_banner, errors = card("warning", 12)
        self.error_label = label("", "", True)
        errors.addLayout(row(self.error_label, button("", "close", self.error_banner.hide, "quiet", "Dismiss message")))
        right.addWidget(self.error_banner)
        self.error_banner.hide()
        self.stack = QStackedWidget()
        right.addWidget(self.stack, 1)
        self.overview = OverviewPage(self)
        self.mods_page = ModsPage(self)
        self.presets_page = PresetsPage(self)
        self.settings_page = SettingsPage(self)
        self.logs_page = LogsPage(self)
        self.pages = [self.overview, self.mods_page, self.presets_page, self.settings_page, self.logs_page]
        for page in self.pages:
            self.stack.addWidget(page)
        self.progress = QProgressBar()
        self.progress.setRange(0, 0)
        self.progress.setTextVisible(False)
        self.progress.hide()
        right.addWidget(self.progress)
        strip = QFrame()
        strip.setObjectName("strip")
        strip_layout = QHBoxLayout(strip)
        strip_layout.setContentsMargins(24, 5, 18, 5)
        self.activity_text = ElidedLabel("Ready for your next session")
        self.activity_text.setMinimumHeight(22)
        self.activity_text.setProperty("role", "muted")
        strip_layout.addWidget(self.activity_text, 1)
        strip_layout.addWidget(button("", "activity", self.show_activity, "quiet", "Open activity drawer"))
        right.addWidget(strip)
        self.activity_dialog = QDialog(self)
        self.activity_dialog.setWindowTitle("Activity")
        self.activity_dialog.resize(740, 440)
        drawer = QVBoxLayout(self.activity_dialog)
        drawer.setContentsMargins(24, 24, 24, 24)
        drawer.addWidget(label("Activity", "title"))
        drawer.addWidget(label("Updates, installs and recent actions in this session.", "muted"))
        self.activity_log = QPlainTextEdit()
        self.activity_log.setReadOnly(True)
        self.activity_log.document().setMaximumBlockCount(2000)
        drawer.addWidget(self.activity_log)
        drawer.addWidget(button("Done", "check", self.activity_dialog.hide))
        self.shortcuts = []
        for index in range(5):
            self._shortcut(f"Ctrl+{index + 1}", lambda i=index: self.navigate(i))
        self._shortcut("F5", self.refresh_runners)
        self._shortcut("Ctrl+S", self.settings_page.save)
        self._shortcut("Ctrl+Q", self.close)
        self.refresh_runners()
        if preselect_runner:
            self.add_runner(preselect_runner)
        self.navigate(0)
        if self.settings.window_geometry:
            self.restoreGeometry(QByteArray.fromBase64(self.settings.window_geometry.encode("ascii", errors="ignore")))
        if auto_check_on_start:
            QTimer.singleShot(0, self.check_updates)

    def _shortcut(self, key, callback):
        shortcut = QShortcut(QKeySequence(key), self)
        shortcut.activated.connect(callback)
        self.shortcuts.append(shortcut)

    def navigate(self, index):
        self.stack.setCurrentIndex(index)
        for i, b in enumerate(self.nav_buttons):
            b.setChecked(i == index)
        if index == 4:
            self.logs_page.poll(force=True)

    def persist(self):
        if self.persist_settings:
            try:
                save_settings(self.settings)
            except OSError as exc:
                self.report_error(f"Could not save app preferences: {exc}")

    def refresh_runners(self):
        if self.operation_active:
            return
        selected = str(self.active_runner.runner_dir) if self.active_runner else self.settings.last_runner
        self.installs = runners.detect_runners()
        for path in self.settings.custom_runners:
            try:
                install = runners.add_custom_runner(path)
                if not any(same_path(i.runner_dir, install.runner_dir) for i in self.installs):
                    self.installs.append(install)
            except Exception as exc:
                self.activity(f"Custom runner unavailable: {path} · {exc}")
        self.active_runner = next((i for i in self.installs if same_path(i.runner_dir, selected)), self.installs[0] if self.installs else None)
        self.refresh_views()

    def refresh_views(self):
        self.runner_combo.blockSignals(True)
        self.runner_combo.clear()
        for install in self.installs:
            self.runner_combo.addItem(install.label, install.id)
        if self.active_runner:
            self.runner_combo.setCurrentIndex(self.runner_combo.findData(self.active_runner.id))
            self.runner_combo.setToolTip(self.active_runner.label)
            version = runners.inspect_install(self.active_runner.runner_dir).version
            self.runner_tag.setText(self.active_runner.launcher + (f" · {version}" if version else ""))
            self.runner_status_label.set_status(*self.runner_status(self.active_runner))
        else:
            self.runner_combo.addItem("No runners found")
            self.runner_tag.setText("Add your runner folder")
            self.runner_status_label.set_status("Not connected")
        self.runner_combo.blockSignals(False)
        self.overview.refresh()
        self.mods_page.refresh()
        self.presets_page.refresh()
        self.settings_page.bind_runner(self.active_runner)
        self.logs_page.bind_runner(self.active_runner)

    def _combo_changed(self, index):
        ident = self.runner_combo.itemData(index)
        if ident:
            self.select_runner(ident)

    def select_runner(self, ident):
        if self.operation_active:
            return
        runner = next((i for i in self.installs if i.id == ident), None)
        if runner:
            self.active_runner = runner
            self.settings.last_runner = str(runner.runner_dir)
            self.persist()
            self.refresh_views()

    def browse_runner(self):
        directory = QFileDialog.getExistingDirectory(self, "Choose a runner folder")
        if directory:
            self.add_runner(directory)

    def add_runner(self, path):
        if self.operation_active:
            return
        try:
            install = runners.add_custom_runner(path)
            existing = next((i for i in self.installs if same_path(i.runner_dir, install.runner_dir)), None)
            if not existing:
                self.installs.append(install)
                if not any(same_path(p, install.runner_dir) for p in self.settings.custom_runners):
                    self.settings.custom_runners.append(str(install.runner_dir))
            self.select_runner((existing or install).id)
        except Exception as exc:
            self.report_error(str(exc))

    def remove_custom_runner(self):
        install = self.active_runner
        if not install or not install.is_custom or self.operation_active:
            return
        self.settings.custom_runners = [p for p in self.settings.custom_runners if not same_path(p, install.runner_dir)]
        self.installs = [i for i in self.installs if i.id != install.id]
        self.active_runner = self.installs[0] if self.installs else None
        self.settings.last_runner = str(self.active_runner.runner_dir) if self.active_runner else ""
        self.persist()
        self.refresh_views()
        self.activity("Custom runner removed from Manager")

    def needs_update(self, install):
        return bool(self.release and updater.plan_update(install, runners.inspect_install(install.runner_dir), self.release).needs_update)

    def runner_status(self, install):
        state = runners.inspect_install(install.runner_dir)
        if not state.version:
            return "Not installed", "muted"
        if self.needs_update(install):
            return "Update available", "warn"
        if not state.enabled:
            return "Proxy off", "muted"
        return ("Up to date" if self.release else f"VISE {state.version}"), "good"

    def activity(self, message):
        self.activity_text.setText(str(message))
        self.activity_log.appendPlainText(str(message))

    def show_activity(self):
        self.activity_dialog.show()
        self.activity_dialog.raise_()
        self.activity_dialog.activateWindow()

    def report_error(self, message):
        self.last_error = str(message)
        self.error_label.setText(str(message))
        self.error_banner.show()
        self.activity(str(message))

    def run_task(self, title, fn, on_success=None, *, mutate=False):
        if self.operation_active or self.closing:
            self.activity("Please wait for the current operation to finish.")
            return False
        self.operation_active = True
        self.progress.show()
        self.error_banner.hide()
        self.activity(title + "…")
        self.runner_combo.setEnabled(False)
        self.add_folder_button.setEnabled(False)
        self.stack.setEnabled(False)

        def finish():
            self.operation_active = False
            self.progress.hide()
            self.runner_combo.setEnabled(True)
            self.add_folder_button.setEnabled(True)
            self.stack.setEnabled(True)

        def success(result):
            finish()
            try:
                if on_success:
                    on_success(result)
                else:
                    self.activity(title + " complete")
            except Exception as exc:
                self.report_error(str(exc))

        def failure(message):
            finish()
            self.report_error(message)
            if mutate:
                self.refresh_views()

        self.tasks.start(fn, on_success=success, on_error=failure, on_progress=self.activity, label=title)
        return True

    def changed(self, message):
        self.refresh_views()
        self.activity(message)

    def local_action(self, fn, message, *, refresh=True):
        if self.operation_active:
            return
        try:
            fn()
            if refresh:
                self.refresh_views()
            self.activity(message)
            return True
        except Exception as exc:
            self.report_error(str(exc))
            self.refresh_views()
            return False

    def check_updates(self):
        def check(progress):
            results = {}
            for key, fn in (("vise", updater.fetch_latest_release), ("manager", self_update.fetch_latest_manager_release)):
                progress(f"Checking {'VISE' if key == 'vise' else 'Manager'} releases…")
                try:
                    results[key] = fn()
                except Exception as exc:
                    results[key + "_error"] = str(exc)
            return results

        def complete(results):
            if "vise" in results:
                self.release = results["vise"]
            if "manager" in results:
                self.set_manager_release(results["manager"])
            self.refresh_views()
            errors = [value for key, value in results.items() if key.endswith("_error")]
            if errors:
                self.report_error(" · ".join(errors))
            else:
                self.activity("Release checks complete")

        self.run_task("Checking updates", check, complete)

    def check_manager_update(self):
        self.run_task("Checking Manager updates", lambda progress: self_update.fetch_latest_manager_release(),
                      lambda release: (self.set_manager_release(release), self.activity("Manager update available" if self.manager_release else "Manager is up to date")))

    def set_manager_release(self, release):
        self.manager_release = release if self_update.is_manager_update_available(APP_VERSION, release) else None
        self.manager_dismissed = False
        self.manager_indicator.setVisible(bool(self.manager_release))
        self.overview.refresh()

    def dismiss_manager_update(self):
        self.manager_dismissed = True
        self.overview.refresh()

    def show_manager_update(self):
        self.manager_dismissed = False
        self.overview.refresh()
        self.navigate(0)

    def update_manager(self):
        release = self.manager_release
        if not release:
            return
        if not self_update.is_frozen_app():
            self.open_url(release.html_url or "https://github.com/letilav0/VISE/releases")
            self.activity("Download the packaged Manager release to update this source checkout.")
            return
        if self.settings_page.has_unsaved() and not self.settings_page.save_all():
            return

        def ready(result):
            if not result.ok or not result.helper_script:
                self.report_error(result.error or "Manager update could not be staged.")
                return
            self_update.launch_self_update_helper(result.helper_script)
            self.activity("Restarting Manager to apply the update…")
            QTimer.singleShot(0, self.close)

        self.run_task("Updating Manager", lambda progress: self_update.stage_manager_update(
            release, install_dir=self_update.current_app_dir(), work_dir=updates_work_dir(), progress=progress), ready, mutate=True)

    @staticmethod
    def ensure_runner_closed(install):
        processes = updater.find_running_runner_processes(install.runner_dir)
        if processes:
            raise UpdateError(f"Close the game before changing {install.label}. Running: {', '.join(processes)}. Then try again.")

    def update_active(self, force=False):
        if self.active_runner:
            self.update_runners([self.active_runner], force=force)

    def update_all(self):
        self.update_runners([i for i in self.installs if self.needs_update(i)])

    def update_runners(self, installs, force=False):
        if not installs:
            return
        selected = list(installs)
        release = self.release

        def update(progress):
            latest = release or updater.fetch_latest_release()
            outcomes = []
            for install in selected:
                try:
                    self.ensure_runner_closed(install)
                    plan = updater.plan_update(install, runners.inspect_install(install.runner_dir), latest)
                    if force:
                        plan.needs_update = True
                    if not plan.needs_update:
                        outcomes.append((install.label, None))
                        continue
                    progress(f"Updating {install.label}…")
                    result = updater.perform_update(plan, work_dir=updates_work_dir(), progress=progress)
                    outcomes.append((install.label, None if result.ok else result.error or "Update failed"))
                except Exception as exc:
                    outcomes.append((install.label, str(exc)))
            return latest, outcomes

        def complete(result):
            self.release, outcomes = result
            self.refresh_views()
            failures = [f"{name}: {error}" for name, error in outcomes if error]
            if failures:
                self.report_error("\n".join(failures))
            else:
                self.activity(f"VISE is ready in {len(outcomes)} installation{'s' if len(outcomes) != 1 else ''}")

        self.run_task("Updating VISE", update, complete, mutate=True)

    def uninstall_active(self):
        install = self.active_runner
        if not install or self.operation_active:
            return
        answer = QMessageBox.question(self, "Uninstall VISE?",
            f"Remove VISE from {install.label}?\n\nYour configuration, mods and user scripts will be kept.",
            QMessageBox.Yes | QMessageBox.Cancel, QMessageBox.Cancel)
        if answer != QMessageBox.Yes:
            return

        def uninstall(progress):
            self.ensure_runner_closed(install)
            return updater.uninstall_vise(install.runner_dir, progress=progress)

        def complete(result):
            self.refresh_views()
            if result.ok:
                self.activity(f"VISE removed from {install.label}")
            else:
                self.report_error(result.error or "Uninstall did not complete.")

        self.run_task("Uninstalling VISE", uninstall, complete, mutate=True)

    def toggle_proxy(self, enabled):
        if self.active_runner:
            directory = self.active_runner.runner_dir
            if self.local_action(lambda: mods.set_proxy_enabled(directory, enabled), f"VISE proxy {'enabled' if enabled else 'disabled'}", refresh=False):
                self.overview.refresh_status()
                self.runner_status_label.set_status(*self.runner_status(self.active_runner))

    def launch_active(self):
        if self.active_runner:
            self.launch_runner(self.active_runner)

    def launch_runner(self, install):
        if self.operation_active:
            return
        try:
            exe = install.runner_exe or runners.find_runner_exe(install.runner_dir)
            if not exe or not exe.is_file():
                raise OSError("No runner executable was found. Open this folder in your launcher to start the game.")
            subprocess.Popen([str(exe)], cwd=str(install.runner_dir))
            self.activity(f"Launched {install.label}")
        except OSError as exc:
            self.report_error(str(exc))

    def show_release_notes(self):
        if self.release:
            ReleaseNotesDialog(self.release, self).exec_()

    def set_theme(self, name):
        self.settings.theme = name
        theme.apply_theme(QApplication.instance(), name)
        self.persist()

    def copy_path(self, path):
        QApplication.clipboard().setText(str(path))
        self.activity("Runner path copied")

    def open_runner_folder(self):
        if self.active_runner:
            self.open_path(self.active_runner.runner_dir)

    def open_path(self, path):
        if not Path(path).exists():
            self.report_error(f"This path does not exist yet: {path}")
        elif not QDesktopServices.openUrl(QUrl.fromLocalFile(str(Path(path).resolve()))):
            self.report_error(f"Could not open {path}")

    def reveal_path(self, path):
        if sys.platform == "win32":
            try:
                subprocess.Popen(["explorer.exe", "/select,", str(path)])
            except OSError as exc:
                self.report_error(str(exc))
        else:
            self.open_path(Path(path).parent)

    def open_url(self, url):
        value = QUrl(url)
        if value.scheme() in ("http", "https"):
            QDesktopServices.openUrl(value)

    def closeEvent(self, event):
        if self.settings_page.has_unsaved():
            answer = QMessageBox.question(self, "Unsaved configuration",
                "Save configuration changes before closing?", QMessageBox.Save | QMessageBox.Discard | QMessageBox.Cancel,
                QMessageBox.Save)
            if answer == QMessageBox.Cancel or (answer == QMessageBox.Save and not self.settings_page.save_all()):
                event.ignore()
                return
            if answer == QMessageBox.Discard:
                self.settings_page.drafts.clear()
                self.settings_page.original = self.settings_page.document.text
        self.logs_page.timer.stop()
        if self.tasks.is_busy():
            self.closing = True
            self.activity("Finishing current work before closing…")
            event.ignore()
            QTimer.singleShot(100, self.close)
            return
        self.tasks.shutdown()
        self.settings.window_geometry = bytes(self.saveGeometry().toBase64()).decode("ascii")
        self.persist()
        self.activity_dialog.close()
        event.accept()
