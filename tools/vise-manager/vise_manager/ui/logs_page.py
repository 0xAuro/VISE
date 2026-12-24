"""Page 3 - Logs & Reports.

Tails ``vise.log`` with a ``QTimer`` (~400 ms) + :class:`LogTailer`, colours lines by
severity, filters by level / plugin / search through ``filter_lines`` and exports
sanitized bug report bundles via ``bundle.export_bug_report``.
"""

from __future__ import annotations

from collections import Counter
from pathlib import Path
from typing import Any, Sequence

from PyQt5.QtCore import QTimer, pyqtSignal
from PyQt5.QtWidgets import (
    QFileDialog,
    QHBoxLayout,
    QLineEdit,
    QStackedWidget,
    QVBoxLayout,
    QWidget,
)

from .. import bundle, log_tail
from ..models import LogLine, RunnerInstall
from ..settings import ManagerSettings, save_settings
from .log_view import LogView
from .widgets import (
    Card,
    ComboBox,
    EmptyState,
    ErrorBanner,
    StatusPill,
    ToggleSwitch,
    make_button,
    make_label,
    populate_runner_combo,
    set_button_variant,
)
from .workers import friendly_error

LOG_LEVELS = ("ERROR", "WARN", "INFO", "DEBUG", "TRACE", "OTHER")
TIMER_INTERVAL_MS = 400
MAX_BUFFERED_LINES = 5000


class LogsPage(QWidget):
    """Logs & Reports page."""

    notify = pyqtSignal(str, str)

    def __init__(
        self,
        settings: ManagerSettings,
        *,
        persist_settings: bool = True,
        parent: QWidget | None = None,
    ) -> None:
        super().__init__(parent)
        self.settings = settings
        self._persist_settings = persist_settings
        self._runners: list[RunnerInstall] = []
        self._runner: RunnerInstall | None = None
        self._tailer: Any = None
        self._lines: list[LogLine] = []
        self._visible_count = 0
        self._paused = False
        self._log_missing = True
        self._known_plugins: tuple[str, ...] = ()
        self._closing = False
        self.last_export_path: Path | None = None

        self._timer = QTimer(self)
        self._timer.setInterval(TIMER_INTERVAL_MS)
        self._timer.timeout.connect(self._on_timer_tick)
        self._build_ui()

    # ------------------------------------------------------------------ build

    def _build_ui(self) -> None:
        layout = QVBoxLayout(self)
        layout.setContentsMargins(22, 18, 22, 18)
        layout.setSpacing(12)

        header = QHBoxLayout()
        header.setSpacing(10)
        title_col = QVBoxLayout()
        title_col.setSpacing(2)
        title_col.addWidget(make_label("Logs & Reports", "h1"))
        title_col.addWidget(
            make_label(
                "Tail vise.log live, filter lines, and export sanitized bug reports.",
                "subtitle",
                wrap=True,
            )
        )
        header.addLayout(title_col, 1)
        header.addWidget(make_label("Runner", "caption"))
        self.runner_combo = ComboBox()
        self.runner_combo.setMinimumWidth(290)
        self.runner_combo.setToolTip("Runner whose vise.log is shown")
        self.runner_combo.currentIndexChanged.connect(self._on_runner_combo_changed)
        header.addWidget(self.runner_combo)
        self.refresh_btn = make_button("Refresh", tooltip="Re-read vise.log from the start (F5)")
        self.refresh_btn.clicked.connect(self.refresh)
        header.addWidget(self.refresh_btn)
        self.export_btn = make_button(
            "Export bug report",
            variant="primary",
            tooltip="Save a sanitized bug report zip for the selected runner",
        )
        self.export_btn.clicked.connect(self._on_export_clicked)
        header.addWidget(self.export_btn)
        layout.addLayout(header)

        self.error_banner = ErrorBanner()
        layout.addWidget(self.error_banner)

        # Filters
        filter_card = Card()
        filter_layout = QVBoxLayout(filter_card)
        filter_layout.setContentsMargins(14, 10, 14, 10)
        filter_layout.setSpacing(8)

        level_row = QHBoxLayout()
        level_row.setSpacing(6)
        level_row.addWidget(make_label("LEVELS", "caption"))
        self.level_buttons: dict[str, Any] = {}
        for level in LOG_LEVELS:
            button = make_button(level, variant="pill", tooltip=f"Show/hide {level} lines")
            button.setCheckable(True)
            button.setChecked(True)
            button.setProperty("level", level)
            button.setMinimumWidth(70)
            button.toggled.connect(self._on_filter_changed)
            self.level_buttons[level] = button
            level_row.addWidget(button)
        level_row.addStretch(1)
        self.stats_label = make_label("0 captured · 0 shown · 0 errors · 0 warnings", "caption")
        level_row.addWidget(self.stats_label)
        self.log_pill = StatusPill("NO RUNNER", "muted")
        level_row.addWidget(self.log_pill)
        filter_layout.addLayout(level_row)

        search_row = QHBoxLayout()
        search_row.setSpacing(8)
        search_row.addWidget(make_label("PLUGIN", "caption"))
        self.plugin_combo = ComboBox()
        self.plugin_combo.setMinimumWidth(170)
        self.plugin_combo.addItem("All plugins", "")
        self.plugin_combo.currentIndexChanged.connect(self._on_filter_changed)
        search_row.addWidget(self.plugin_combo)
        search_row.addStretch(1)
        self.search_edit = QLineEdit()
        self.search_edit.setPlaceholderText("Search log…")
        self.search_edit.setClearButtonEnabled(True)
        self.search_edit.setMinimumWidth(240)
        self.search_edit.textChanged.connect(self._on_filter_changed)
        search_row.addWidget(self.search_edit)
        self.regex_btn = make_button(".*", variant="pill", tooltip="Treat search text as a regular expression")
        self.regex_btn.setCheckable(True)
        self.regex_btn.setFixedWidth(38)
        self.regex_btn.toggled.connect(self._on_filter_changed)
        search_row.addWidget(self.regex_btn)
        filter_layout.addLayout(search_row)

        action_row = QHBoxLayout()
        action_row.setSpacing(8)
        self.pause_btn = make_button("Pause", tooltip="Pause / resume live log tailing")
        self.pause_btn.clicked.connect(self.toggle_pause)
        action_row.addWidget(self.pause_btn)
        self.clear_btn = make_button(
            "Clear view", variant="ghost", tooltip="Clear displayed lines (new lines keep streaming)"
        )
        self.clear_btn.clicked.connect(self.clear_view)
        action_row.addWidget(self.clear_btn)
        self.autoscroll_switch = ToggleSwitch(checked=True, accessible_name="Auto-scroll to newest line")
        self.autoscroll_switch.toggled.connect(self._on_autoscroll_toggled)
        action_row.addWidget(self.autoscroll_switch)
        action_row.addWidget(make_label("Auto-scroll", "caption"))
        action_row.addStretch(1)
        filter_layout.addLayout(action_row)
        layout.addWidget(filter_card)

        # Log area
        log_card = Card()
        log_layout = QVBoxLayout(log_card)
        log_layout.setContentsMargins(10, 10, 10, 10)
        log_layout.setSpacing(0)
        self.view_stack = QStackedWidget()
        self.empty_state = EmptyState(
            "No runner selected", "Choose a runner above to tail its vise.log."
        )
        self.log_view = LogView()
        self.log_view.setMinimumHeight(280)
        self.view_stack.addWidget(self.empty_state)
        self.view_stack.addWidget(self.log_view)
        self.view_stack.setCurrentWidget(self.empty_state)
        log_layout.addWidget(self.view_stack)
        layout.addWidget(log_card, 1)

        # Footer: sanitize note + export status
        footer = QHBoxLayout()
        footer.setSpacing(12)
        self.sanitize_note = make_label(
            "Exported reports are sanitized: user profile paths become %USERPROFILE%, tokens and "
            "authorization headers are redacted, and vise.ini is never included.",
            "caption",
            wrap=True,
        )
        footer.addWidget(self.sanitize_note, 1)
        self.export_status = make_label("", "success", wrap=True, selectable=True)
        self.export_status.setVisible(False)
        footer.addWidget(self.export_status, 1)
        layout.addLayout(footer)

    # ------------------------------------------------------------------ state helpers

    def current_runner(self) -> RunnerInstall | None:
        """Runner currently selected in the combo box."""
        return self._runner

    def log_path(self) -> Path | None:
        """Path of the currently watched ``vise.log``."""
        if self._runner is None:
            return None
        return Path(self._runner.runner_dir) / "vise.log"

    def is_paused(self) -> bool:
        """True when live tailing is paused."""
        return self._paused

    def is_tailing(self) -> bool:
        """True when the poll timer is active."""
        return self._timer.isActive()

    def visible_line_count(self) -> int:
        """Number of lines rendered in the log view."""
        return self.log_view.line_count

    def captured_line_count(self) -> int:
        """Number of buffered log lines (before filtering)."""
        return len(self._lines)

    # ------------------------------------------------------------------ runners / tailer

    def set_runners(
        self, installs: Sequence[RunnerInstall], preferred: str | Path | None = None
    ) -> None:
        """Update the runner combo (keeping selection when possible) and reset the tailer."""
        self._runners = list(installs or [])
        current_dir = self._runner.runner_dir if self._runner is not None else None
        wanted: str | Path | None = None
        if preferred is not None:
            wanted = preferred
        elif current_dir is not None:
            wanted = current_dir
        self._runner = populate_runner_combo(self.runner_combo, self._runners, wanted)
        self._reload_tailer()

    def refresh(self) -> None:
        """Re-read ``vise.log`` from the beginning for the selected runner."""
        self._reload_tailer()

    def _on_runner_combo_changed(self, index: int) -> None:
        if not self._runners:
            return
        if 0 <= index < len(self._runners):
            self._runner = self._runners[index]
            self._reload_tailer()

    def _reload_tailer(self) -> None:
        self.error_banner.clear_error()
        self._tailer = None
        self._lines = []
        self._visible_count = 0
        self._reset_plugin_combo()
        self.log_view.clear_lines()

        runner = self._runner
        if runner is None:
            self._timer.stop()
            self._log_missing = True
            self._show_empty("No runner selected", "Choose a runner above to tail its vise.log.")
            self._update_counts()
            self._update_status_pill()
            return

        path = Path(runner.runner_dir) / "vise.log"
        self._log_missing = not path.is_file()
        try:
            self._tailer = log_tail.LogTailer(path)
        except Exception as exc:  # noqa: BLE001 - backend boundary
            self._timer.stop()
            self._fail(f"Could not open {path}: {friendly_error(exc)}")
            self._show_empty("Log unavailable", str(path))
            self._update_counts()
            self._update_status_pill()
            return

        try:
            initial = self._tailer.poll()
        except Exception as exc:  # noqa: BLE001 - backend boundary
            self._timer.stop()
            self._tailer = None
            self._fail(f"Could not read {path}: {friendly_error(exc)}")
            self._show_empty("Log unavailable", str(path))
            self._update_counts()
            self._update_status_pill()
            return

        self._lines = list(initial or [])[-MAX_BUFFERED_LINES:]
        self._rebuild_plugin_combo()
        self._log_missing = (not path.is_file()) and not self._lines
        self._refresh_view()
        self._update_status_pill()
        if not self._paused:
            self._timer.start()

    def _on_timer_tick(self) -> None:
        if self._paused or self._tailer is None or self._runner is None:
            return
        try:
            new_lines = self._tailer.poll()
        except Exception as exc:  # noqa: BLE001 - backend boundary
            self._timer.stop()
            self._fail(f"Log tailing stopped: {friendly_error(exc)}")
            self._update_status_pill()
            return
        if not new_lines:
            return
        self.error_banner.clear_error()
        self._log_missing = False
        self._lines.extend(new_lines)
        if len(self._lines) > MAX_BUFFERED_LINES:
            self._lines = self._lines[-MAX_BUFFERED_LINES:]
            self._rebuild_plugin_combo(force=True)
            self._refresh_view()
            self._update_status_pill()
            return
        self._rebuild_plugin_combo()
        levels = self._selected_levels()
        plugin = self._selected_plugin()
        search = self._search_text()
        regex = self._search_regex()
        if self.view_stack.currentWidget() is self.log_view:
            if levels == set():
                matching: list[LogLine] = []
            else:
                try:
                    matching = log_tail.filter_lines(
                        new_lines,
                        levels=levels,
                        plugins={plugin} if plugin else None,
                        search=search,
                        regex=regex,
                    )
                except Exception as exc:  # noqa: BLE001 - backend boundary
                    self._fail(f"Filter failed: {friendly_error(exc)}")
                    matching = []
            if matching:
                self.log_view.append_lines(matching)
                self._visible_count += len(matching)
        else:
            self._refresh_view()
        self._update_counts()
        self._update_status_pill()

    # ------------------------------------------------------------------ filters

    def _selected_levels(self) -> set[str] | None:
        selected = {level for level, button in self.level_buttons.items() if button.isChecked()}
        if len(selected) == len(LOG_LEVELS):
            return None
        return selected

    def _selected_plugin(self) -> str:
        data = self.plugin_combo.currentData()
        return str(data or "")

    def _search_text(self) -> str:
        return self.search_edit.text().strip()

    def _search_regex(self) -> bool:
        return bool(self.regex_btn.isChecked())

    def _on_filter_changed(self, *_args: Any) -> None:
        self._refresh_view()

    def _available_plugins(self) -> list[str]:
        return sorted({line.plugin for line in self._lines if line.plugin}, key=str.lower)

    def _reset_plugin_combo(self) -> None:
        self._known_plugins = ()
        self.plugin_combo.blockSignals(True)
        self.plugin_combo.clear()
        self.plugin_combo.addItem("All plugins", "")
        self.plugin_combo.setCurrentIndex(0)
        self.plugin_combo.blockSignals(False)

    def _rebuild_plugin_combo(self, *, force: bool = False) -> None:
        available = tuple(self._available_plugins())
        if not force and available == self._known_plugins:
            return
        current = self.plugin_combo.currentData() or ""
        self._known_plugins = available
        self.plugin_combo.blockSignals(True)
        self.plugin_combo.clear()
        self.plugin_combo.addItem("All plugins", "")
        for plugin in available:
            self.plugin_combo.addItem(f"[{plugin}]", plugin)
        index = self.plugin_combo.findData(current)
        self.plugin_combo.setCurrentIndex(index if index >= 0 else 0)
        self.plugin_combo.blockSignals(False)

    def _refresh_view(self) -> None:
        if self._runner is None or self._tailer is None:
            self._visible_count = 0
            self._show_empty("No runner selected", "Choose a runner above to tail its vise.log.")
            self._update_counts()
            return
        if not self._lines:
            self._visible_count = 0
            if self._log_missing:
                self._show_empty(
                    "No vise.log yet",
                    f"Waiting for {self._runner.runner_dir / 'vise.log'} to be created.",
                )
            else:
                self._show_empty(
                    "vise.log is empty",
                    "Start the game or runner; new lines will appear here automatically.",
                )
            self._update_counts()
            return
        levels = self._selected_levels()
        if levels == set():
            filtered: list[LogLine] = []
        else:
            plugin = self._selected_plugin()
            try:
                filtered = log_tail.filter_lines(
                    self._lines,
                    levels=levels,
                    plugins={plugin} if plugin else None,
                    search=self._search_text(),
                    regex=self._search_regex(),
                )
            except Exception as exc:  # noqa: BLE001 - backend boundary
                self._fail(f"Filter failed: {friendly_error(exc)}")
                filtered = []
        if not filtered:
            self._visible_count = 0
            self.log_view.clear_lines()
            self._show_empty("No lines match", "Adjust the level, plugin or search filters.")
            self._update_counts()
            return
        self._visible_count = len(filtered)
        self.view_stack.setCurrentWidget(self.log_view)
        self.log_view.set_lines(filtered)
        self._update_counts()

    # ------------------------------------------------------------------ actions

    def toggle_pause(self) -> None:
        """Pause or resume live tailing."""
        self._paused = not self._paused
        self.pause_btn.setText("Resume" if self._paused else "Pause")
        set_button_variant(self.pause_btn, "primary" if self._paused else None)
        if self._paused:
            self._timer.stop()
        elif self._runner is not None and self._tailer is not None:
            self._timer.start()
        self._update_status_pill()
        self.notify.emit("Log tailing paused." if self._paused else "Log tailing resumed.", "info")

    def clear_view(self) -> None:
        """Clear the displayed lines; new lines keep streaming from the current position."""
        self._lines = []
        self._visible_count = 0
        self.log_view.clear_lines()
        self._reset_plugin_combo()
        self._show_empty("View cleared", "New log lines will appear here as vise.log grows.")
        self._update_counts()
        self._update_status_pill()

    def _on_autoscroll_toggled(self, checked: bool) -> None:
        self.log_view.set_auto_scroll(bool(checked))
        if checked and self.view_stack.currentWidget() is self.log_view:
            bar = self.log_view.verticalScrollBar()
            bar.setValue(bar.maximum())

    # ------------------------------------------------------------------ export

    def _default_export_dir(self) -> Path:
        if self.settings.export_dir:
            candidate = Path(self.settings.export_dir)
            if candidate.is_dir():
                return candidate
        if self._runner is not None:
            return Path(self._runner.runner_dir)
        return Path.home()

    def _on_export_clicked(self) -> None:
        runner = self._runner
        if runner is None:
            message = "No runner selected for export."
            self.error_banner.show_error(message)
            self.notify.emit(message, "error")
            return
        base_dir = self._default_export_dir()
        try:
            default_name = bundle.default_report_name(runner.runner_dir)
        except Exception:  # noqa: BLE001 - backend boundary
            default_name = "vise-report.zip"
        path, _ = QFileDialog.getSaveFileName(
            self,
            "Export bug report",
            str(base_dir / default_name),
            "Zip archive (*.zip);;All files (*)",
        )
        if not path:
            return
        if not Path(path).suffix:
            path += ".zip"
        self.export_report_to(path)

    def export_report_to(self, path: str | Path) -> Path | None:
        """Export a sanitized bug report to ``path`` without any dialog (testable)."""
        runner = self._runner
        if runner is None:
            message = "No runner selected for export."
            self.error_banner.show_error(message)
            self.notify.emit(message, "error")
            return None
        destination = Path(path)
        try:
            result = bundle.export_bug_report(runner.runner_dir, destination)
        except Exception as exc:  # noqa: BLE001 - backend boundary
            message = f"Bug report export failed: {friendly_error(exc)}"
            self.error_banner.show_error(message)
            self.export_status.setVisible(False)
            self.notify.emit(message, "error")
            return None
        output = Path(result) if result is not None else destination
        self.last_export_path = output
        self.error_banner.clear_error()
        self.export_status.setText(f"Exported: {output}")
        self.export_status.setVisible(True)
        if self._persist_settings:
            self.settings.export_dir = str(output.parent)
            try:
                save_settings(self.settings)
            except OSError:
                pass
        self.notify.emit(f"Bug report exported: {output}", "success")
        return output

    # ------------------------------------------------------------------ misc helpers

    def _show_empty(self, title: str, body: str) -> None:
        self.empty_state.set_content(title, body)
        self.view_stack.setCurrentWidget(self.empty_state)

    def _fail(self, message: str) -> None:
        self.error_banner.show_error(message)
        self.notify.emit(message, "error")

    def _update_counts(self) -> None:
        counts = Counter((line.level or "OTHER").upper() for line in self._lines)
        for level, button in self.level_buttons.items():
            button.setText(f"{level} {counts.get(level, 0)}")
        self.stats_label.setText(
            f"{len(self._lines)} captured · {self._visible_count} shown · "
            f"{counts.get('ERROR', 0)} errors · {counts.get('WARN', 0)} warnings"
        )

    def _update_status_pill(self) -> None:
        if self._runner is None:
            self.log_pill.set_status("NO RUNNER", "muted")
        elif self._paused:
            self.log_pill.set_status("PAUSED", "warn")
        elif self._log_missing:
            self.log_pill.set_status("NO LOG FILE", "warn")
        else:
            self.log_pill.set_status(f"LIVE · {TIMER_INTERVAL_MS} ms", "ok")

    # ------------------------------------------------------------------ teardown

    def shutdown(self) -> None:
        """Stop the polling timer and release the tailer."""
        self._closing = True
        self._timer.stop()
        self._tailer = None
