"""Page 1 - Runners & Updates.

Detects VISE runner installs (auto-detected + saved custom folders), shows bundle
metadata, toggles the VISE proxy (``xinput1_4.dll`` <-> ``.off``), checks the latest
GitHub release and performs atomic updates on a background thread.
"""

from __future__ import annotations

from datetime import datetime
import os
from pathlib import Path
import subprocess
from typing import Any

from PyQt5.QtCore import Qt, QTimer, pyqtSignal
from PyQt5.QtWidgets import (
    QApplication,
    QFileDialog,
    QFrame,
    QGridLayout,
    QHBoxLayout,
    QMessageBox,
    QPlainTextEdit,
    QProgressBar,
    QScrollArea,
    QVBoxLayout,
    QWidget,
)

from .. import mods, runners, self_update, updater
from ..models import APP_VERSION, InstalledBundle, ReleaseInfo, RunnerInstall, UpdatePlan, UpdateResult
from ..settings import ManagerSettings, save_settings, updates_work_dir
from .file_utils import same_path
from .widgets import (
    Card,
    EmptyState,
    ErrorBanner,
    SelectableCard,
    StatusPill,
    ToggleSwitch,
    clear_layout,
    format_size,
    make_button,
    make_label,
)
from .workers import TaskManager, friendly_error


class RunnerCard(SelectableCard):
    """One runner install: identity, metadata, proxy toggle and update state."""

    proxy_toggled = pyqtSignal(object, bool)
    selected_requested = pyqtSignal(object)
    launch_requested = pyqtSignal(object)
    open_folder_requested = pyqtSignal(object)

    def __init__(
        self,
        install: RunnerInstall,
        bundle: InstalledBundle,
        *,
        selected: bool = False,
        plan: UpdatePlan | None = None,
        parent: QWidget | None = None,
    ) -> None:
        super().__init__(parent, selected=selected)
        self.install = install
        self.bundle = bundle
        self._meta_labels: dict[str, Any] = {}
        self._build()
        self.set_bundle(bundle)
        self.set_plan(plan)

    # ------------------------------------------------------------------ build

    def _build(self) -> None:
        root = QVBoxLayout(self)
        root.setContentsMargins(16, 14, 16, 14)
        root.setSpacing(10)

        header = QHBoxLayout()
        header.setSpacing(8)
        self.title_label = make_label(self.install.label or self.install.id, "h2")
        header.addWidget(self.title_label)
        self.launcher_pill = StatusPill((self.install.launcher or "Runner").upper(), "accent")
        header.addWidget(self.launcher_pill)
        self.selected_pill = StatusPill("SELECTED", "accent")
        self.selected_pill.setVisible(self.is_selected())
        header.addWidget(self.selected_pill)
        self.plan_pill = StatusPill("", "warn")
        self.plan_pill.setVisible(False)
        header.addWidget(self.plan_pill)
        header.addStretch(1)
        root.addLayout(header)

        self.path_label = make_label(str(self.install.runner_dir), "mono", wrap=True, selectable=True)
        root.addWidget(self.path_label)

        meta_grid = QGridLayout()
        meta_grid.setHorizontalSpacing(8)
        meta_grid.setVerticalSpacing(8)
        specs = (
            ("version", "VERSION"),
            ("abi", "ABI"),
            ("target", "TARGET BUILD"),
            ("platform", "PLATFORM"),
            ("exe", "RUNNER EXE"),
            ("plugins", "PLUGINS"),
            ("scripts", "SCRIPTS"),
        )
        for index, (key, label) in enumerate(specs):
            box, value_label = self._make_meta_box(label)
            self._meta_labels[key] = value_label
            meta_grid.addWidget(box, index // 4, index % 4)
        for column in range(4):
            meta_grid.setColumnStretch(column, 1)
        root.addLayout(meta_grid)

        proxy_row = QHBoxLayout()
        proxy_row.setSpacing(10)
        self.proxy_switch = ToggleSwitch(
            checked=bool(self.bundle.enabled),
            accessible_name="VISE proxy (xinput1_4.dll)",
        )
        self.proxy_switch.toggled.connect(self._on_proxy_switch_toggled)
        proxy_row.addWidget(self.proxy_switch)
        proxy_row.addWidget(make_label("VISE proxy", "h3"))
        self.proxy_pill = StatusPill("", "muted")
        proxy_row.addWidget(self.proxy_pill)
        self.proxy_note = make_label("", "caption")
        proxy_row.addWidget(self.proxy_note)
        proxy_row.addStretch(1)
        self.open_folder_btn = make_button(
            "Open Folder",
            variant="ghost",
            tooltip="Open this runner directory in File Explorer",
        )
        self.open_folder_btn.clicked.connect(lambda _c=False: self.open_folder_requested.emit(self.install))
        proxy_row.addWidget(self.open_folder_btn)
        self.launch_btn = make_button(
            "Launch",
            variant="ghost",
            tooltip="Launch this runner executable",
        )
        self.launch_btn.setEnabled(self.install.runner_exe is not None)
        self.launch_btn.clicked.connect(lambda _c=False: self.launch_requested.emit(self.install))
        proxy_row.addWidget(self.launch_btn)
        root.addLayout(proxy_row)

        self.bundle_error = make_label("", "warning", wrap=True)
        self.bundle_error.setVisible(False)
        root.addWidget(self.bundle_error)

        self.meta_line = make_label(
            f"id: {self.install.id}  ·  detected by: {self.install.detected_by or 'unknown'}",
            "caption",
        )
        root.addWidget(self.meta_line)

    def _make_meta_box(self, label: str) -> tuple[QFrame, Any]:
        box = QFrame()
        box.setProperty("role", "metaBox")
        layout = QVBoxLayout(box)
        layout.setContentsMargins(10, 7, 10, 7)
        layout.setSpacing(2)
        layout.addWidget(make_label(label, "metaLabel"))
        value = make_label("—", "metaValue")
        layout.addWidget(value)
        return box, value

    def _on_proxy_switch_toggled(self, checked: bool) -> None:
        self.proxy_toggled.emit(self.install, bool(checked))

    # ------------------------------------------------------------------ state

    def set_bundle(self, bundle: InstalledBundle) -> None:
        """Refresh every metadata label and the proxy switch from ``bundle``."""
        self.bundle = bundle
        self._meta_labels["version"].setText(bundle.version or "unknown")
        self._meta_labels["abi"].setText(bundle.abi or "—")
        self._meta_labels["target"].setText(bundle.target_build or "—")
        self._meta_labels["platform"].setText(bundle.platform or "—")
        self._meta_labels["plugins"].setText(
            f"{bundle.plugin_count} active · {bundle.disabled_plugin_count} disabled"
        )
        self._meta_labels["scripts"].setText(
            f"{bundle.script_count} active · {bundle.disabled_script_count} disabled"
        )
        exe = self.install.runner_exe
        self._meta_labels["exe"].setText(exe.name if exe else "not found")
        self._meta_labels["exe"].setToolTip(str(exe) if exe else "No runner executable detected")
        if hasattr(self, "launch_btn"):
            self.launch_btn.setEnabled(exe is not None)

        self.proxy_switch.blockSignals(True)
        self.proxy_switch.setChecked(bool(bundle.enabled))
        self.proxy_switch.blockSignals(False)
        self.proxy_pill.set_status("ENABLED" if bundle.enabled else "DISABLED", "ok" if bundle.enabled else "muted")
        self.proxy_note.setText(
            "xinput1_4.dll active" if bundle.enabled else "xinput1_4.dll.off · proxy bypassed"
        )

        if bundle.error:
            self.bundle_error.setText(f"Manifest: {bundle.error}")
            self.bundle_error.setVisible(True)
        else:
            self.bundle_error.setText("")
            self.bundle_error.setVisible(False)

    def set_plan(self, plan: UpdatePlan | None) -> None:
        """Show update availability for this install (or hide the pill)."""
        if plan is None:
            self.plan_pill.setVisible(False)
            return
        if plan.needs_update:
            self.plan_pill.set_status(
                f"UPDATE {plan.current_version or '?'} → {plan.latest_version}", "warn"
            )
        else:
            self.plan_pill.set_status(f"UP TO DATE · {plan.latest_version}", "ok")
        self.plan_pill.setToolTip(plan.reason or "")
        self.plan_pill.setVisible(True)

    def set_selected(self, selected: bool) -> None:
        super().set_selected(selected)
        if hasattr(self, "selected_pill"):
            self.selected_pill.setVisible(selected)

    # ------------------------------------------------------------------ events

    def mousePressEvent(self, event) -> None:  # noqa: N802 - Qt override
        super().mousePressEvent(event)
        if event.button() == Qt.LeftButton:
            self.selected_requested.emit(self.install)

    def keyPressEvent(self, event) -> None:  # noqa: N802 - Qt override
        if event.key() in (Qt.Key_Return, Qt.Key_Enter, Qt.Key_Space):
            self.selected_requested.emit(self.install)
            event.accept()
            return
        super().keyPressEvent(event)


class RunnersPage(QWidget):
    """Runners & Updates page."""

    runners_changed = pyqtSignal(list)
    notify = pyqtSignal(str, str)

    def __init__(
        self,
        settings: ManagerSettings,
        *,
        persist_settings: bool = True,
        preselect_runner: str | None = None,
        parent: QWidget | None = None,
    ) -> None:
        super().__init__(parent)
        self.settings = settings
        self._persist_settings = persist_settings
        self._preselect_runner = preselect_runner
        self._tasks = TaskManager(self)
        self._installs: list[RunnerInstall] = []
        self._bundles: dict[str, InstalledBundle] = {}
        self._cards: dict[str, RunnerCard] = {}
        self._plans: dict[str, UpdatePlan] = {}
        self._release: ReleaseInfo | None = None
        self._manager_release: self_update.ManagerReleaseInfo | None = None
        self._selected_id: str | None = None
        self._pending_selected_path: str | None = None
        self._pending_update_after_check: str | None = None
        self._active_update_plan: UpdatePlan | None = None
        self._update_queue: list[UpdatePlan] = []
        self._busy = False
        self._build_ui()

    # ------------------------------------------------------------------ build

    def _build_ui(self) -> None:
        layout = QVBoxLayout(self)
        layout.setContentsMargins(22, 18, 22, 18)
        layout.setSpacing(12)

        header = QHBoxLayout()
        header.setSpacing(8)
        title_col = QVBoxLayout()
        title_col.setSpacing(2)
        title_col.addWidget(make_label("Runners & Updates", "h1"))
        title_col.addWidget(
            make_label(
                "Detected VISE installs, VISE proxy state, and GitHub release updates.",
                "subtitle",
                wrap=True,
            )
        )
        header.addLayout(title_col, 1)

        self.refresh_btn = make_button("Refresh", tooltip="Re-detect runner installs (F5)")
        self.refresh_btn.clicked.connect(self.refresh)
        self.add_btn = make_button(
            "Add custom folder…", variant="ghost", tooltip="Register a custom VISE runner folder"
        )
        self.add_btn.clicked.connect(self._on_add_custom)
        self.check_btn = make_button("Check for updates", tooltip="Query the latest VISE release on GitHub")
        self.check_btn.clicked.connect(self._on_check_updates)
        self.update_all_btn = make_button(
            "Update All",
            variant="ghost",
            tooltip="Update every outdated runner to the latest release",
        )
        self.update_all_btn.clicked.connect(self._on_update_all)
        self.update_all_btn.setVisible(False)
        self.uninstall_btn = make_button(
            "Uninstall",
            variant="ghost",
            tooltip="Remove VISE runtime files from the selected runner (keeps configs & mods)",
        )
        self.uninstall_btn.clicked.connect(self._on_uninstall)
        self.update_btn = make_button(
            "Update", variant="primary", tooltip="Update the selected runner to the latest release"
        )
        self.update_btn.clicked.connect(self._on_update)
        for button in (
            self.refresh_btn,
            self.add_btn,
            self.check_btn,
            self.update_all_btn,
            self.uninstall_btn,
            self.update_btn,
        ):
            header.addWidget(button)
        layout.addLayout(header)

        self.error_banner = ErrorBanner()
        layout.addWidget(self.error_banner)

        # Self-update banner for VISE Manager itself (hidden until a newer app release is found)
        self.manager_update_card = Card()
        mgr_layout = QHBoxLayout(self.manager_update_card)
        mgr_layout.setContentsMargins(14, 10, 14, 10)
        mgr_layout.setSpacing(10)
        self.manager_update_pill = StatusPill("APP UPDATE", "warn")
        mgr_layout.addWidget(self.manager_update_pill)
        self.manager_update_label = make_label("", "h3")
        mgr_layout.addWidget(self.manager_update_label, 1)
        self.manager_update_btn = make_button(
            "Update App & Restart",
            variant="primary",
            tooltip="Download, verify SHA-256, and update VISE Manager",
        )
        self.manager_update_btn.clicked.connect(self._on_self_update)
        mgr_layout.addWidget(self.manager_update_btn)
        self.manager_update_card.setVisible(False)
        layout.addWidget(self.manager_update_card)

        # Latest release panel (hidden until the user checks for updates)
        self.release_card = Card()
        release_layout = QVBoxLayout(self.release_card)
        release_layout.setContentsMargins(14, 12, 14, 12)
        release_layout.setSpacing(6)
        release_header = QHBoxLayout()
        release_header.setSpacing(8)
        self.release_title = make_label("Latest release", "h3")
        release_header.addWidget(self.release_title)
        self.release_pill = StatusPill("LATEST", "accent")
        release_header.addWidget(self.release_pill)
        self.release_asset_label = make_label("", "caption")
        release_header.addWidget(self.release_asset_label)
        release_header.addStretch(1)
        release_layout.addLayout(release_header)
        self.release_name = make_label("", "muted")
        release_layout.addWidget(self.release_name)
        self.release_notes = QPlainTextEdit()
        self.release_notes.setProperty("role", "code")
        self.release_notes.setReadOnly(True)
        self.release_notes.setFixedHeight(74)
        self.release_notes.setLineWrapMode(QPlainTextEdit.WidgetWidth)
        release_layout.addWidget(self.release_notes)
        self.release_url = make_label("", "caption", selectable=True)
        release_layout.addWidget(self.release_url)
        self.release_card.setVisible(False)
        layout.addWidget(self.release_card)

        # Install cards
        self.scroll = QScrollArea()
        self.scroll.setWidgetResizable(True)
        self.scroll.setFrameShape(QFrame.NoFrame)
        self.scroll.setHorizontalScrollBarPolicy(Qt.ScrollBarAlwaysOff)
        self.cards_container = QWidget()
        self.cards_layout = QVBoxLayout(self.cards_container)
        self.cards_layout.setContentsMargins(0, 0, 4, 0)
        self.cards_layout.setSpacing(12)
        self.scroll.setWidget(self.cards_container)
        layout.addWidget(self.scroll, 1)

        # Activity / progress panel
        activity = Card()
        activity_layout = QVBoxLayout(activity)
        activity_layout.setContentsMargins(14, 12, 14, 12)
        activity_layout.setSpacing(8)
        activity_header = QHBoxLayout()
        activity_header.setSpacing(8)
        activity_header.addWidget(make_label("Activity", "h3"))
        self.activity_pill = StatusPill("IDLE", "muted")
        activity_header.addWidget(self.activity_pill)
        activity_header.addStretch(1)
        activity_layout.addLayout(activity_header)
        self.progress_bar = QProgressBar()
        self.progress_bar.setTextVisible(False)
        self.progress_bar.setFixedHeight(6)
        self.progress_bar.setRange(0, 1)
        self.progress_bar.setValue(0)
        activity_layout.addWidget(self.progress_bar)
        self.activity_edit = QPlainTextEdit()
        self.activity_edit.setProperty("role", "code")
        self.activity_edit.setReadOnly(True)
        self.activity_edit.setMaximumBlockCount(400)
        self.activity_edit.setPlaceholderText("Update progress and logs will appear here.")
        self.activity_edit.setFixedHeight(118)
        activity_layout.addWidget(self.activity_edit)
        layout.addWidget(activity)

    # ------------------------------------------------------------------ state helpers

    def install_count(self) -> int:
        """Number of runner installs currently listed."""
        return len(self._installs)

    def selected_install(self) -> RunnerInstall | None:
        """The currently highlighted runner install."""
        for install in self._installs:
            if install.id == self._selected_id:
                return install
        return None

    def selected_runner_dir(self) -> Path | None:
        """Runner directory of the selected install, if any."""
        install = self.selected_install()
        return Path(install.runner_dir) if install is not None else None

    def card_for(self, runner_id: str) -> RunnerCard | None:
        """Return the rendered card for ``runner_id`` (useful for tests)."""
        return self._cards.get(runner_id)

    def latest_release(self) -> ReleaseInfo | None:
        """Latest release fetched by the last update check, if any."""
        return self._release

    def wait_for_tasks(self, timeout_ms: int = 15000) -> bool:
        """Process events until background tasks finish (test helper)."""
        return self._tasks.wait_for_idle(timeout_ms)

    def is_busy(self) -> bool:
        """True while a background check/update is running."""
        return self._busy

    # ------------------------------------------------------------------ loading

    def _load_installs(self) -> tuple[list[RunnerInstall], list[str]]:
        installs: list[RunnerInstall] = []
        errors: list[str] = []
        try:
            detected = runners.detect_runners()
        except Exception as exc:  # noqa: BLE001 - backend boundary
            errors.append(f"Runner detection failed: {friendly_error(exc)}")
            detected = []
        if detected:
            installs.extend(list(detected))

        custom_paths: list[str] = []
        for raw in list(self.settings.custom_runners):
            if raw and all(not same_path(raw, existing) for existing in custom_paths):
                custom_paths.append(raw)
        if self._preselect_runner and all(
            not same_path(self._preselect_runner, existing) for existing in custom_paths
        ):
            custom_paths.append(self._preselect_runner)

        for raw in custom_paths:
            try:
                install = runners.add_custom_runner(raw)
            except Exception as exc:  # noqa: BLE001 - backend boundary
                errors.append(f"Custom runner {raw}: {friendly_error(exc)}")
                continue
            if install is not None:
                installs.append(install)

        unique: list[RunnerInstall] = []
        seen: list[Path] = []
        for install in installs:
            runner_dir = Path(install.runner_dir)
            if any(same_path(runner_dir, existing) for existing in seen):
                continue
            seen.append(runner_dir)
            unique.append(install)
        return unique, errors

    def _inspect(self, install: RunnerInstall) -> InstalledBundle:
        try:
            bundle = runners.inspect_install(install.runner_dir)
        except Exception as exc:  # noqa: BLE001 - backend boundary
            bundle = InstalledBundle(error=friendly_error(exc))
        if bundle is None:
            bundle = InstalledBundle(error="inspect_install returned no data")
        if install.runner_exe is None:
            try:
                install.runner_exe = runners.find_runner_exe(install.runner_dir)
            except Exception:  # noqa: BLE001 - best effort only
                install.runner_exe = None
        return bundle

    def refresh(self) -> None:
        """Re-detect runner installs, re-inspect them and redraw the cards."""
        self.error_banner.clear_error()
        installs, errors = self._load_installs()
        self._installs = installs
        self._bundles = {install.id: self._inspect(install) for install in installs}

        if self._pending_selected_path and any(
            same_path(install.runner_dir, self._pending_selected_path) for install in installs
        ):
            match = next(
                install
                for install in installs
                if same_path(install.runner_dir, self._pending_selected_path)
            )
            self._selected_id = match.id
            self._pending_selected_path = None
        elif self._selected_id and any(install.id == self._selected_id for install in installs):
            pass
        elif self._preselect_runner:
            match = next(
                (i for i in installs if same_path(i.runner_dir, self._preselect_runner)), None
            )
            self._selected_id = match.id if match is not None else (installs[0].id if installs else None)
        else:
            self._selected_id = installs[0].id if installs else None

        self._render_cards()
        if errors:
            message = " · ".join(errors)
            self.error_banner.show_error(message)
            self.notify.emit(message, "error")
        self.runners_changed.emit(list(self._installs))

    # ------------------------------------------------------------------ rendering

    def _render_cards(self) -> None:
        clear_layout(self.cards_layout)
        self._cards = {}
        if not self._installs:
            self.cards_layout.addWidget(
                EmptyState(
                    "No VISE runners detected",
                    "VISE Manager looks for VIctory/Bogdy, VODKA and ReVictory installs. "
                    "Use \"Add custom folder…\" to point at a runner directory.",
                )
            )
            self.cards_layout.addStretch(1)
            return
        for install in self._installs:
            bundle = self._bundles.get(install.id, InstalledBundle())
            card = RunnerCard(
                install,
                bundle,
                selected=(install.id == self._selected_id),
                plan=self._plans.get(install.id),
            )
            card.selected_requested.connect(self._on_card_selected)
            card.proxy_toggled.connect(self._on_proxy_toggled)
            card.launch_requested.connect(self._on_launch_runner)
            card.open_folder_requested.connect(self._on_open_folder)
            card.proxy_switch.setEnabled(not self._busy)
            self.cards_layout.addWidget(card)
            self._cards[install.id] = card
        self.cards_layout.addStretch(1)

    def _on_card_selected(self, install: RunnerInstall) -> None:
        if install is None or self._selected_id == install.id:
            return
        self._selected_id = install.id
        for runner_id, card in self._cards.items():
            card.set_selected(runner_id == self._selected_id)

    # ------------------------------------------------------------------ actions

    def _on_add_custom(self) -> None:
        start_dir = str(Path.home())
        for raw in self.settings.custom_runners:
            candidate = Path(raw)
            if candidate.is_dir():
                start_dir = str(candidate)
                break
        folder = QFileDialog.getExistingDirectory(self, "Add custom VISE runner folder", start_dir)
        if not folder:
            return
        self.add_custom_runner_path(folder)

    def add_custom_runner_path(self, folder: str | Path) -> bool:
        """Validate and register a custom runner folder (dialog-free, testable)."""
        try:
            install = runners.add_custom_runner(folder)
        except Exception as exc:  # noqa: BLE001 - backend boundary
            message = f"Could not add runner: {friendly_error(exc)}"
            self.error_banner.show_error(message)
            self.notify.emit(message, "error")
            return False
        if install is None:
            message = "Could not add runner: add_custom_runner returned no data"
            self.error_banner.show_error(message)
            self.notify.emit(message, "error")
            return False
        resolved = str(Path(install.runner_dir))
        if not any(same_path(existing, resolved) for existing in self.settings.custom_runners):
            self.settings.custom_runners.append(resolved)
            if self._persist_settings:
                try:
                    save_settings(self.settings)
                except OSError as exc:
                    self.notify.emit(f"Could not save settings: {exc}", "warning")
        self._pending_selected_path = resolved
        self._preselect_runner = resolved
        self.refresh()
        self.notify.emit(f"Added custom runner: {install.label}", "success")
        return True

    def _on_proxy_toggled(self, install: RunnerInstall, desired: bool) -> None:
        bundle = self._bundles.get(install.id)
        card = self._cards.get(install.id)
        try:
            result = mods.set_proxy_enabled(install.runner_dir, desired)
        except Exception as exc:  # noqa: BLE001 - backend boundary
            if card is not None and bundle is not None:
                card.set_bundle(bundle)
            message = (
                f"Could not {'enable' if desired else 'disable'} VISE proxy for {install.label}: "
                f"{friendly_error(exc)}"
            )
            self.error_banner.show_error(message)
            self.notify.emit(message, "error")
            return
        new_state = bool(result) if result is not None else bool(desired)
        if bundle is not None:
            bundle.enabled = new_state
            self._bundles[install.id] = bundle
            if card is not None:
                card.set_bundle(bundle)
        self.error_banner.clear_error()
        self.notify.emit(
            f"VISE proxy {'enabled' if new_state else 'disabled'} for {install.label}.",
            "success",
        )

    def schedule_startup_update_check(self) -> None:
        """Schedule a non-blocking update check shortly after the window opens."""
        QTimer.singleShot(600, self._on_check_updates)

    def _on_open_folder(self, install: RunnerInstall) -> None:
        folder = Path(install.runner_dir)
        if not folder.is_dir():
            self.notify.emit(f"Folder not found: {folder}", "error")
            return
        try:
            if os.name == "nt":
                os.startfile(str(folder))  # type: ignore[attr-defined]
            else:
                subprocess.Popen(["xdg-open", str(folder)])
        except Exception as exc:  # noqa: BLE001
            self.notify.emit(f"Could not open folder: {friendly_error(exc)}", "error")

    def _on_launch_runner(self, install: RunnerInstall) -> None:
        runner_dir = Path(install.runner_dir)
        start_cmd = runner_dir.parent / "START.cmd"
        if (runner_dir / "hustler_game.dll").is_file() and start_cmd.is_file():
            target = start_cmd
            cwd = start_cmd.parent
            cmd = ["cmd.exe", "/c", str(start_cmd)]
        elif install.runner_exe is not None and Path(install.runner_exe).is_file():
            target = Path(install.runner_exe)
            cwd = runner_dir
            cmd = [str(target)]
        else:
            self.notify.emit(f"No runner executable found in {runner_dir}.", "error")
            return
        try:
            flags = getattr(subprocess, "DETACHED_PROCESS", 0) | getattr(
                subprocess, "CREATE_NEW_PROCESS_GROUP", 0
            )
            subprocess.Popen(cmd, cwd=str(cwd), close_fds=True, creationflags=flags)
            self._append_log(f"Launched {target.name} in {cwd}")
            self.notify.emit(f"Launched {target.name}.", "success")
        except Exception as exc:  # noqa: BLE001
            self.notify.emit(f"Could not launch {target.name}: {friendly_error(exc)}", "error")

    def _on_uninstall(self) -> None:
        if self._busy:
            return
        install = self.selected_install()
        if install is None:
            self.notify.emit("Select a runner before uninstalling.", "error")
            return
        reply = QMessageBox.question(
            self,
            "Uninstall VISE",
            f"Remove VISE runtime files from:\n{install.runner_dir}\n\n"
            "Your vise.ini, mods, scripts, and third-party plugins will be preserved.",
            QMessageBox.Yes | QMessageBox.No,
            QMessageBox.No,
        )
        if reply != QMessageBox.Yes:
            return
        self.uninstall_runner(install)

    def uninstall_runner(self, install: RunnerInstall) -> None:
        """Uninstall VISE from ``install`` in the background (dialog-free, testable)."""
        if self._busy:
            return
        self.error_banner.clear_error()
        self._set_busy(True)
        self._append_log(f"Uninstalling VISE from {install.runner_dir}…")

        def job(progress):
            return updater.uninstall_vise(install.runner_dir, progress=progress)

        self._tasks.start(
            job,
            on_success=self._on_uninstall_ok,
            on_error=self._on_update_failed,
            on_progress=self._append_log,
            label="uninstall",
        )

    def _on_uninstall_ok(self, result: Any) -> None:
        self._set_busy(False)
        if result is not None and getattr(result, "ok", False):
            removed = len(getattr(result, "removed", []) or [])
            msg = f"Uninstalled VISE ({removed} file(s) removed; configs & mods preserved)."
            self._append_log(msg)
            self.error_banner.clear_error()
            self.notify.emit(msg, "success")
            self.refresh()
        else:
            err = getattr(result, "error", "unknown error") if result is not None else "no result"
            msg = f"Uninstall failed: {err}"
            self.error_banner.show_error(msg)
            self._append_log(msg)
            self.notify.emit(msg, "error")

    def _on_check_updates(self) -> None:
        if self._busy:
            return
        self._start_check_updates()

    def _start_check_updates(self) -> None:
        self.error_banner.clear_error()
        installs = list(self._installs)
        bundles = dict(self._bundles)
        self._set_busy(True)
        self._append_log("Checking for VISE updates…")

        def job(progress):
            endpoint = getattr(updater, "GITHUB_API_URL", "GitHub releases API")
            progress(f"Requesting latest release from {endpoint}")
            release = updater.fetch_latest_release()
            progress(f"Latest release: {release.tag or release.version} ({release.asset_name or 'no asset'})")
            plans: dict[str, UpdatePlan] = {}
            for install in installs:
                try:
                    plans[install.id] = updater.plan_update(install, bundles.get(install.id), release)
                except Exception as exc:  # noqa: BLE001 - backend boundary
                    progress(f"Could not plan update for {install.label}: {friendly_error(exc)}")
            mgr_release = None
            try:
                mgr_release = self_update.fetch_latest_manager_release()
            except Exception:  # noqa: BLE001 - non-fatal if manager asset is absent
                mgr_release = None
            return release, plans, mgr_release

        self._tasks.start(
            job,
            on_success=self._on_check_updates_ok,
            on_error=self._on_check_updates_failed,
            on_progress=self._append_log,
            label="check-updates",
        )

    def _update_release_panel(self) -> None:
        release = self._release
        if release is None:
            self.release_card.setVisible(False)
            return
        self.release_title.setText(f"Latest release · {release.tag or ('v' + release.version)}")
        self.release_name.setText(release.name or f"VISE {release.version}")
        self.release_notes.setPlainText(release.notes.strip() or "No release notes provided.")
        asset_bits = [release.asset_name or "no Windows asset"]
        if release.asset_size:
            asset_bits.append(format_size(release.asset_size))
        self.release_asset_label.setText(" · ".join(asset_bits))
        self.release_url.setText(release.html_url or "")
        self.release_url.setVisible(bool(release.html_url))
        self.release_card.setVisible(True)

    def _on_check_updates_ok(self, result: Any) -> None:
        if not isinstance(result, tuple) or len(result) < 2 or result[0] is None:
            self._on_check_updates_failed("release lookup returned no data")
            return
        release = result[0]
        plans = result[1]
        mgr_release = result[2] if len(result) >= 3 else None
        self._release = release
        self._plans = dict(plans)
        self._manager_release = mgr_release
        self._set_busy(False)
        self._update_release_panel()
        self._update_manager_banner()
        outdated_count = sum(1 for p in self._plans.values() if p.needs_update)
        self.update_all_btn.setVisible(outdated_count >= 2)
        self.update_all_btn.setText(f"Update All ({outdated_count})")
        for runner_id, card in self._cards.items():
            card.set_plan(self._plans.get(runner_id))
        self._append_log(f"Latest VISE release: {release.tag or release.version}")
        self.notify.emit(
            f"Latest VISE release: {release.tag or release.version} "
            f"({len(plans)} runner{'s' if len(plans) != 1 else ''} checked)",
            "info",
        )
        pending = self._pending_update_after_check
        self._pending_update_after_check = None
        if pending:
            plan = self._plans.get(pending)
            if plan is not None and plan.needs_update:
                self._start_update(plan)
            elif plan is not None:
                message = f"Already up to date ({plan.latest_version})."
                self._append_log(message)
                self.notify.emit(message, "info")

    def _update_manager_banner(self) -> None:
        rel = self._manager_release
        if rel is not None and self_update.is_manager_update_available(APP_VERSION, rel):
            self.manager_update_label.setText(
                f"VISE Manager {rel.version} is available (installed: {APP_VERSION})."
            )
            self.manager_update_card.setVisible(True)
        else:
            self.manager_update_card.setVisible(False)

    def _on_self_update(self) -> None:
        if self._busy or self._manager_release is None:
            return
        release = self._manager_release
        self.error_banner.clear_error()
        self._set_busy(True)
        work_dir = updates_work_dir()
        install_dir = self_update.current_app_dir()
        self._append_log(f"Staging VISE Manager self-update: {APP_VERSION} → {release.version}")

        def job(progress):
            return self_update.stage_manager_update(
                release,
                install_dir=install_dir,
                work_dir=work_dir,
                progress=progress,
            )

        self._tasks.start(
            job,
            on_success=self._on_self_update_ok,
            on_error=self._on_update_failed,
            on_progress=self._append_log,
            label="self-update",
        )

    def _on_self_update_ok(self, result: Any) -> None:
        self._set_busy(False)
        if result is None or not getattr(result, "ok", False):
            err = getattr(result, "error", "unknown error") if result is not None else "no result"
            msg = f"Self-update failed: {err}"
            self.error_banner.show_error(msg)
            self._append_log(msg)
            self.notify.emit(msg, "error")
            return
        if self_update.is_frozen_app() and result.helper_script is not None:
            try:
                self_update.launch_self_update_helper(result.helper_script)
                self.notify.emit(f"Restarting to finish VISE Manager {result.to_version} update…", "success")
                app = QApplication.instance()
                if app is not None:
                    QTimer.singleShot(250, app.quit)
                return
            except Exception as exc:  # noqa: BLE001
                msg = f"Staged update but failed to launch updater: {friendly_error(exc)}"
                self.error_banner.show_error(msg)
                self.notify.emit(msg, "error")
                return
        msg = f"VISE Manager {result.to_version} staged at {result.staged_dir} (running from source; relaunch skipped)."
        self._append_log(msg)
        self.notify.emit(msg, "success")

    def _on_update_all(self) -> None:
        if self._busy:
            return
        queue = [plan for plan in self._plans.values() if plan.needs_update]
        if not queue:
            self.notify.emit("All detected runners are already up to date.", "info")
            return
        self._update_queue = queue[1:]
        self._start_update(queue[0])

    def _on_check_updates_failed(self, message: str) -> None:
        self._set_busy(False)
        self._pending_update_after_check = None
        full = f"Update check failed: {message}"
        self.error_banner.show_error(full)
        self._append_log(full)
        self.notify.emit(full, "error")

    def _on_update(self) -> None:
        if self._busy:
            return
        self.error_banner.clear_error()
        install = self.selected_install()
        if install is None:
            self.notify.emit("Select a runner before updating.", "error")
            return
        plan = self._plans.get(install.id)
        if plan is None:
            self._pending_update_after_check = install.id
            self._append_log(f"No update plan yet for {install.label}; checking first…")
            self._start_check_updates()
            return
        if not plan.needs_update:
            message = f"{install.label} is already up to date ({plan.reason or plan.latest_version})."
            self._append_log(message)
            self.notify.emit(message, "info")
            return
        self._start_update(plan)

    def _start_update(self, plan: UpdatePlan) -> None:
        self._active_update_plan = plan
        self._set_busy(True)
        work_dir = updates_work_dir()
        self._append_log(
            f"Updating {plan.install_id}: {plan.current_version or 'unknown'} → {plan.latest_version}"
        )
        self._append_log(f"Work directory: {work_dir}")

        def job(progress):
            return updater.perform_update(plan, work_dir=work_dir, progress=progress)

        self._tasks.start(
            job,
            on_success=self._on_update_ok,
            on_error=self._on_update_failed,
            on_progress=self._append_log,
            label="update",
        )

    def _on_update_ok(self, result: UpdateResult) -> None:
        self._set_busy(False)
        plan = self._active_update_plan
        self._active_update_plan = None
        if result is None:
            result = UpdateResult(ok=False, error="perform_update returned no result")
        for line in list(getattr(result, "log", []) or []):
            self._append_log(str(line))
        if result.ok:
            from_version = result.from_version or (plan.current_version if plan else None) or "?"
            to_version = result.to_version or (plan.latest_version if plan else None) or "?"
            message = f"Update complete: {from_version} → {to_version}"
            self._append_log(message)
            if result.backup_dir:
                self._append_log(f"Backup: {result.backup_dir}")
            self._append_log(
                f"Files written: {len(result.files_written)} · preserved: {len(result.files_preserved)}"
            )
            self.error_banner.clear_error()
            self.notify.emit(message, "success")
            if plan is not None:
                self._plans.pop(plan.install_id, None)
            self.refresh()
            if self._update_queue:
                next_plan = self._update_queue.pop(0)
                self._start_update(next_plan)
                return
            outdated_count = sum(1 for p in self._plans.values() if p.needs_update)
            self.update_all_btn.setVisible(outdated_count >= 2)
        else:
            self._update_queue.clear()
            message = f"Update failed: {result.error or 'unknown error'}"
            self.error_banner.show_error(message)
            self._append_log(message)
            self.notify.emit(message, "error")

    def _on_update_failed(self, message: str) -> None:
        self._set_busy(False)
        self._active_update_plan = None
        full = f"Update failed: {message}"
        self.error_banner.show_error(full)
        self._append_log(full)
        self.notify.emit(full, "error")

    def _set_busy(self, busy: bool) -> None:
        self._busy = bool(busy)
        for button in (
            self.refresh_btn,
            self.add_btn,
            self.check_btn,
            self.update_all_btn,
            self.uninstall_btn,
            self.update_btn,
            self.manager_update_btn,
        ):
            button.setEnabled(not busy)
        for card in self._cards.values():
            card.proxy_switch.setEnabled(not busy)
        if busy:
            self.progress_bar.setRange(0, 0)
            self.activity_pill.set_status("WORKING", "warn")
        else:
            self.progress_bar.setRange(0, 1)
            self.progress_bar.setValue(0)
            self.activity_pill.set_status("IDLE", "muted")

    def _append_log(self, text: str) -> None:
        stamp = datetime.now().strftime("%H:%M:%S")
        lines = str(text).splitlines() or [""]
        for line in lines:
            self.activity_edit.appendPlainText(f"[{stamp}] {line}")
        scrollbar = self.activity_edit.verticalScrollBar()
        scrollbar.setValue(scrollbar.maximum())

    # ------------------------------------------------------------------ teardown

    def shutdown(self) -> None:
        """Stop background workers and release resources."""
        self._tasks.shutdown()
