"""Page 2 - Config & Presets.

Three sub-tabs for the selected runner:

- ``vise.ini`` - structured entries table, value editor and live raw preview. Saving uses
  :class:`vise_manager.ini_edit.IniDocument` and an atomic temp-file + ``os.replace`` write.
- ``Plugins & Scripts`` - ``.asi`` plugins and ``.luau`` scripts with enable/disable
  toggles through ``mods.list_plugins`` / ``mods.toggle_plugin`` and the script twins.
- ``Tuning Presets`` - ``vise.xml_preset.v1`` presets from ``mods/patches`` with radio
  group toggles and a ``.vpatch.json`` conflict panel.
"""

from __future__ import annotations

from pathlib import Path
from typing import Any, Sequence

from PyQt5.QtCore import Qt, pyqtSignal
from PyQt5.QtGui import QColor
from PyQt5.QtWidgets import (
    QAbstractItemView,
    QFileDialog,
    QFrame,
    QHBoxLayout,
    QLineEdit,
    QPlainTextEdit,
    QScrollArea,
    QSizePolicy,
    QSplitter,
    QStackedWidget,
    QTabWidget,
    QTableWidget,
    QTableWidgetItem,
    QVBoxLayout,
    QWidget,
)

from .. import ini_edit, mods, presets
from ..models import IniEntry, PresetConflict, PresetInfo, RunnerInstall
from ..settings import ManagerSettings
from . import theme
from .file_utils import atomic_write_text, read_text_preserving
from .widgets import (
    Card,
    ComboBox,
    EmptyState,
    ErrorBanner,
    StatusPill,
    ToggleSwitch,
    clear_layout,
    format_size,
    make_button,
    make_label,
    populate_runner_combo,
)
from .workers import friendly_error


# ---------------------------------------------------------------------------
# vise.ini
# ---------------------------------------------------------------------------


class IniTab(QWidget):
    """Structured editor + live raw preview for a runner's ``vise.ini``."""

    notify = pyqtSignal(str, str)

    def __init__(self, parent: QWidget | None = None) -> None:
        super().__init__(parent)
        self._runner: RunnerInstall | None = None
        self._path: Path | None = None
        self._doc: Any = None
        self._entries: list[IniEntry] = []
        self._row_entries: list[IniEntry | None] = []
        self._selected_entry: IniEntry | None = None
        self._missing = True
        self._build_ui()

    # ------------------------------------------------------------------ build

    def _build_ui(self) -> None:
        layout = QVBoxLayout(self)
        layout.setContentsMargins(0, 0, 0, 0)
        layout.setSpacing(10)

        top = QHBoxLayout()
        top.setSpacing(10)
        self.path_label = make_label("No runner selected", "mono", selectable=True)
        self.path_label.setSizePolicy(QSizePolicy.Expanding, QSizePolicy.Preferred)
        top.addWidget(self.path_label, 1)
        self.file_pill = StatusPill("vise.ini", "muted")
        top.addWidget(self.file_pill)
        self.filter_edit = QLineEdit()
        self.filter_edit.setPlaceholderText("Filter entries…")
        self.filter_edit.setFixedWidth(190)
        self.filter_edit.textChanged.connect(self._apply_filter)
        top.addWidget(self.filter_edit)
        layout.addLayout(top)

        self.missing_banner = make_label("", "warningBanner", wrap=True)
        self.missing_banner.setVisible(False)
        layout.addWidget(self.missing_banner)
        self.error_banner = ErrorBanner()
        layout.addWidget(self.error_banner)

        splitter = QSplitter(Qt.Horizontal)
        splitter.setChildrenCollapsible(False)

        # Left: table + edit row
        left = QWidget()
        left_layout = QVBoxLayout(left)
        left_layout.setContentsMargins(0, 0, 0, 0)
        left_layout.setSpacing(10)

        self.table = QTableWidget(0, 3)
        self.table.setHorizontalHeaderLabels(["Section", "Key", "Value"])
        self.table.setSelectionBehavior(QAbstractItemView.SelectRows)
        self.table.setSelectionMode(QAbstractItemView.SingleSelection)
        self.table.setEditTriggers(QAbstractItemView.NoEditTriggers)
        self.table.setAlternatingRowColors(True)
        self.table.verticalHeader().setVisible(False)
        self.table.verticalHeader().setDefaultSectionSize(30)
        self.table.horizontalHeader().setStretchLastSection(True)
        self.table.horizontalHeader().setDefaultAlignment(Qt.AlignLeft | Qt.AlignVCenter)
        self.table.setColumnWidth(0, 130)
        self.table.setColumnWidth(1, 180)
        self.table.itemSelectionChanged.connect(self._on_selection_changed)
        left_layout.addWidget(self.table, 1)

        edit_card = QFrame()
        edit_card.setProperty("role", "metaBox")
        edit_layout = QVBoxLayout(edit_card)
        edit_layout.setContentsMargins(12, 10, 12, 10)
        edit_layout.setSpacing(6)
        edit_row = QHBoxLayout()
        edit_row.setSpacing(8)
        self.edit_target = make_label("Select a row to edit", "monoStrong")
        self.edit_target.setMinimumWidth(170)
        edit_row.addWidget(self.edit_target)
        self.value_edit = QLineEdit()
        self.value_edit.setPlaceholderText("New value")
        self.value_edit.setEnabled(False)
        self.value_edit.returnPressed.connect(self.apply_value)
        edit_row.addWidget(self.value_edit, 1)
        self.revert_btn = make_button("Revert", variant="ghost", tooltip="Restore the current value")
        self.revert_btn.setEnabled(False)
        self.revert_btn.clicked.connect(self._on_revert)
        edit_row.addWidget(self.revert_btn)
        self.apply_btn = make_button("Apply", variant="primary", tooltip="Write the value to vise.ini")
        self.apply_btn.setEnabled(False)
        self.apply_btn.clicked.connect(self.apply_value)
        edit_row.addWidget(self.apply_btn)
        edit_layout.addLayout(edit_row)
        self.edit_hint = make_label(
            "Changes are written atomically. Comments, blank lines, quoting and line endings are preserved.",
            "caption",
            wrap=True,
        )
        edit_layout.addWidget(self.edit_hint)
        left_layout.addWidget(edit_card)

        splitter.addWidget(left)

        # Right: raw preview
        right = QWidget()
        right_layout = QVBoxLayout(right)
        right_layout.setContentsMargins(0, 0, 0, 0)
        right_layout.setSpacing(6)
        preview_header = QHBoxLayout()
        preview_header.addWidget(make_label("Raw preview", "h3"))
        self.preview_meta = make_label("", "caption")
        preview_header.addWidget(self.preview_meta)
        preview_header.addStretch(1)
        right_layout.addLayout(preview_header)
        self.preview = QPlainTextEdit()
        self.preview.setProperty("role", "code")
        self.preview.setReadOnly(True)
        self.preview.setLineWrapMode(QPlainTextEdit.NoWrap)
        self.preview.setPlaceholderText("vise.ini contents will appear here.")
        right_layout.addWidget(self.preview, 1)
        splitter.addWidget(right)

        splitter.setStretchFactor(0, 3)
        splitter.setStretchFactor(1, 2)
        splitter.setSizes([560, 380])
        layout.addWidget(splitter, 1)

    # ------------------------------------------------------------------ api

    def is_missing(self) -> bool:
        """True when no ``vise.ini`` is available for the selected runner."""
        return self._missing

    def entries(self) -> list[IniEntry]:
        """Parsed entries currently shown in the table."""
        return list(self._entries)

    def selected_entry(self) -> IniEntry | None:
        """Entry currently selected in the table."""
        return self._selected_entry

    def load(self, runner: RunnerInstall | None) -> None:
        """Load ``vise.ini`` for ``runner`` (or show the missing/no-runner state)."""
        self._runner = runner
        self._doc = None
        self._entries = []
        self._row_entries = []
        self._selected_entry = None
        self._missing = True
        self._path = None
        self.error_banner.clear_error()
        self.missing_banner.setVisible(False)
        self.table.setRowCount(0)
        self.preview.clear()
        self.preview_meta.setText("")
        self.value_edit.clear()
        self.value_edit.setEnabled(False)
        self.apply_btn.setEnabled(False)
        self.revert_btn.setEnabled(False)
        self.edit_target.setText("Select a row to edit")
        self.filter_edit.blockSignals(True)
        self.filter_edit.clear()
        self.filter_edit.blockSignals(False)

        if runner is None:
            self.path_label.setText("No runner selected")
            self.file_pill.set_status("NO RUNNER", "muted")
            self.missing_banner.setText("No runner selected. Choose a runner to edit its vise.ini.")
            self.missing_banner.setVisible(True)
            return

        path = Path(runner.runner_dir) / "vise.ini"
        self._path = path
        self.path_label.setText(str(path))
        if not path.is_file():
            self.file_pill.set_status("MISSING", "warn")
            self.missing_banner.setText(
                f"vise.ini was not found in {runner.runner_dir}. Nothing to edit yet."
            )
            self.missing_banner.setVisible(True)
            return

        try:
            text = read_text_preserving(path)
            doc = ini_edit.parse_ini(text)
        except Exception as exc:  # noqa: BLE001 - backend boundary
            self.file_pill.set_status("ERROR", "error")
            message = f"Could not read vise.ini: {friendly_error(exc)}"
            self.error_banner.show_error(message)
            self.preview.setPlainText(f"[error] {message}")
            return

        self._missing = False
        self._doc = doc
        self._entries = list(doc.entries)
        self.file_pill.set_status("vise.ini", "ok")
        self.preview.setPlainText(doc.text)
        self.preview_meta.setText(
            f"{len(self._entries)} entries · {len(doc.text.splitlines())} lines · live"
        )
        self._populate_table()

    # ------------------------------------------------------------------ table

    def _populate_table(self) -> None:
        toks = theme.active_tokens()
        section_color = QColor(toks["accent_text"])
        key_color = QColor(toks["text"])
        value_color = QColor(toks["muted"])
        mono_font = theme.make_font("mono", 9.5)
        self.table.blockSignals(True)
        self.table.setRowCount(0)
        self._row_entries = []
        for entry in self._entries:
            row = self.table.rowCount()
            self.table.insertRow(row)
            for column, text in enumerate((entry.section, entry.key, entry.value)):
                item = QTableWidgetItem(text)
                item.setFlags(item.flags() & ~Qt.ItemIsEditable)
                item.setFont(mono_font)
                if column == 0:
                    item.setForeground(section_color)
                elif column == 1:
                    item.setForeground(key_color)
                else:
                    item.setForeground(value_color)
                tooltip = f"line {entry.line_no + 1}"
                if entry.inline_comment:
                    tooltip += f" · comment: {entry.inline_comment}"
                item.setToolTip(tooltip)
                self.table.setItem(row, column, item)
            self._row_entries.append(entry)
        self.table.blockSignals(False)
        self._apply_filter()

    def _apply_filter(self) -> None:
        query = self.filter_edit.text().strip().lower()
        for row, entry in enumerate(self._row_entries):
            if entry is None:
                continue
            visible = (
                not query
                or query in entry.section.lower()
                or query in entry.key.lower()
                or query in entry.value.lower()
            )
            self.table.setRowHidden(row, not visible)

    def select_entry(self, section: str, key: str) -> bool:
        """Select the row matching ``section``/``key`` (case-insensitive)."""
        want_section = section.lower()
        want_key = key.lower()
        for row, entry in enumerate(self._row_entries):
            if entry is None:
                continue
            if entry.section.lower() == want_section and entry.key.lower() == want_key:
                self.table.selectRow(row)
                self._on_selection_changed()
                return True
        return False

    def _on_selection_changed(self) -> None:
        row = self.table.currentRow()
        entry = self._row_entries[row] if 0 <= row < len(self._row_entries) else None
        self._selected_entry = entry
        if entry is None:
            self.edit_target.setText("Select a row to edit")
            self.value_edit.clear()
            self.value_edit.setEnabled(False)
            self.apply_btn.setEnabled(False)
            self.revert_btn.setEnabled(False)
            return
        self.edit_target.setText(f"[{entry.section}]  {entry.key}")
        self.value_edit.setEnabled(True)
        self.value_edit.setText(entry.value)
        self.apply_btn.setEnabled(True)
        self.revert_btn.setEnabled(True)

    def _on_revert(self) -> None:
        if self._selected_entry is not None:
            self.value_edit.setText(self._selected_entry.value)

    # ------------------------------------------------------------------ apply

    def apply_value(self) -> bool:
        """Write the edited value through ``IniDocument.set_value`` and save atomically."""
        self.error_banner.clear_error()
        entry = self._selected_entry
        doc = self._doc
        path = self._path
        if entry is None or doc is None or path is None:
            return False
        new_value = self.value_edit.text()
        if new_value == entry.value:
            self.notify.emit(f"{entry.key} already has that value.", "info")
            return False
        old_text = doc.text
        try:
            new_text = doc.set_value(entry.section, entry.key, new_value)
        except Exception as exc:  # noqa: BLE001 - backend boundary
            message = f"Could not update {entry.key}: {friendly_error(exc)}"
            self.error_banner.show_error(message)
            self.notify.emit(message, "error")
            return False
        if not isinstance(new_text, str) or new_text == old_text:
            self.notify.emit("No changes were written.", "info")
            return False
        try:
            atomic_write_text(path, new_text, encoding="utf-8", errors="surrogateescape")
        except OSError as exc:
            message = f"Could not save vise.ini: {friendly_error(exc)}"
            self.error_banner.show_error(message)
            self.notify.emit(message, "error")
            return False
        try:
            new_doc = ini_edit.parse_ini(new_text)
        except Exception as exc:  # noqa: BLE001 - backend boundary
            message = f"Saved, but could not re-parse vise.ini: {friendly_error(exc)}"
            self.error_banner.show_error(message)
            self.notify.emit(message, "warning")
            return True
        self._doc = new_doc
        self._entries = list(new_doc.entries)
        self.preview.setPlainText(new_doc.text)
        self.preview_meta.setText(
            f"{len(self._entries)} entries · {len(new_doc.text.splitlines())} lines · live"
        )
        self._populate_table()
        self.select_entry(entry.section, entry.key)
        self.notify.emit(f"Saved {entry.key} = {new_value} to vise.ini.", "success")
        return True


# ---------------------------------------------------------------------------
# Plugins & Scripts
# ---------------------------------------------------------------------------


class ToggleListCard(Card):
    """Card listing named items with an enabled/disabled pill and a toggle button."""

    toggle_requested = pyqtSignal(str, bool)

    def __init__(self, title: str, subtitle: str, parent: QWidget | None = None) -> None:
        super().__init__(parent)
        self.buttons: dict[str, Any] = {}
        self.pills: dict[str, StatusPill] = {}
        self.items: list[Any] = []
        self._empty_text = "Nothing found."

        layout = QVBoxLayout(self)
        layout.setContentsMargins(14, 12, 14, 12)
        layout.setSpacing(8)
        header = QHBoxLayout()
        header.setSpacing(8)
        header.addWidget(make_label(title, "h2"))
        self.count_pill = StatusPill("0 enabled · 0 disabled", "muted")
        header.addWidget(self.count_pill)
        header.addStretch(1)
        layout.addLayout(header)
        layout.addWidget(make_label(subtitle, "caption", wrap=True))

        self.scroll = QScrollArea()
        self.scroll.setWidgetResizable(True)
        self.scroll.setFrameShape(QFrame.NoFrame)
        self.scroll.setHorizontalScrollBarPolicy(Qt.ScrollBarAlwaysOff)
        self.scroll.setMinimumHeight(260)
        self.content = QWidget()
        self.items_layout = QVBoxLayout(self.content)
        self.items_layout.setContentsMargins(0, 4, 4, 0)
        self.items_layout.setSpacing(6)
        self.scroll.setWidget(self.content)
        layout.addWidget(self.scroll, 1)

    def set_empty_text(self, text: str) -> None:
        """Text shown when the list has no items."""
        self._empty_text = text

    def set_items(self, items: Sequence[Any], *, empty_text: str | None = None) -> None:
        """Render ``items`` (anything with ``name``, ``enabled`` and optional ``size``)."""
        if empty_text is not None:
            self._empty_text = empty_text
        clear_layout(self.items_layout)
        self.buttons = {}
        self.pills = {}
        self.items = list(items or [])
        active = sum(1 for item in self.items if getattr(item, "enabled", False))
        disabled = len(self.items) - active
        self.count_pill.set_status(
            f"{active} enabled · {disabled} disabled",
            "ok" if active else "muted",
        )
        if not self.items:
            empty = make_label(self._empty_text, "muted", wrap=True)
            empty.setContentsMargins(4, 10, 4, 10)
            self.items_layout.addWidget(empty)
            self.items_layout.addStretch(1)
            return
        for item in self.items:
            name = str(getattr(item, "name", ""))
            enabled = bool(getattr(item, "enabled", False))
            row = QFrame()
            row.setProperty("role", "row")
            row_layout = QHBoxLayout(row)
            row_layout.setContentsMargins(10, 6, 10, 6)
            row_layout.setSpacing(10)
            pill = StatusPill("ENABLED" if enabled else "DISABLED", "ok" if enabled else "muted")
            row_layout.addWidget(pill)
            name_label = make_label(name, "monoStrong")
            name_label.setToolTip(str(getattr(item, "path", name)))
            row_layout.addWidget(name_label, 1)
            size = getattr(item, "size", 0)
            if size:
                row_layout.addWidget(make_label(format_size(size), "caption"))
            button = make_button(
                "Disable" if enabled else "Enable",
                variant="ghost",
                tooltip=("Disable " if enabled else "Enable ") + name,
            )
            button.clicked.connect(
                lambda _checked=False, n=name, en=enabled: self.toggle_requested.emit(n, not en)
            )
            row_layout.addWidget(button)
            self.items_layout.addWidget(row)
            self.buttons[name] = button
            self.pills[name] = pill
        self.items_layout.addStretch(1)


class ModsTab(QWidget):
    """Plugins (.asi) and scripts (.luau) lists with enable/disable actions."""

    notify = pyqtSignal(str, str)

    def __init__(self, parent: QWidget | None = None) -> None:
        super().__init__(parent)
        self._runner: RunnerInstall | None = None
        self.setAcceptDrops(True)
        layout = QVBoxLayout(self)
        layout.setContentsMargins(0, 0, 0, 0)
        layout.setSpacing(10)

        install_bar = QHBoxLayout()
        install_bar.setSpacing(8)
        self.install_mod_btn = make_button(
            "Install Mod…",
            variant="primary",
            tooltip="Install .asi, .luau, .dgtex, .vpatch.json, streaming assets, or .zip mod archives",
        )
        self.install_mod_btn.clicked.connect(self._on_install_mod_clicked)
        install_bar.addWidget(self.install_mod_btn)
        install_bar.addWidget(
            make_label(
                "Or drag & drop .asi, .luau, .dgtex, .vpatch.json, streaming files, or .zip packs here",
                "caption",
                wrap=True,
            ),
            1,
        )
        layout.addLayout(install_bar)

        self.error_banner = ErrorBanner()
        layout.addWidget(self.error_banner)
        self.plugins_card = ToggleListCard(
            "Plugins", ".asi plugins in plugins/ (enabled) and plugins/.disabled/"
        )
        self.scripts_card = ToggleListCard(
            "Scripts", ".luau scripts in scripts/ (enabled) and scripts/.disabled/"
        )
        self.plugins_card.toggle_requested.connect(self.toggle_plugin)
        self.scripts_card.toggle_requested.connect(self.toggle_script)
        columns = QHBoxLayout()
        columns.setSpacing(12)
        columns.addWidget(self.plugins_card, 1)
        columns.addWidget(self.scripts_card, 1)
        layout.addLayout(columns, 1)

    def load(self, runner: RunnerInstall | None) -> None:
        """Read plugins and scripts for ``runner``."""
        self._runner = runner
        self.error_banner.clear_error()
        if runner is None:
            self.plugins_card.set_items([], empty_text="No runner selected.")
            self.scripts_card.set_items([], empty_text="No runner selected.")
            return
        runner_dir = Path(runner.runner_dir)
        errors: list[str] = []
        try:
            plugins = mods.list_plugins(runner_dir)
        except Exception as exc:  # noqa: BLE001 - backend boundary
            plugins = []
            errors.append(f"Plugins: {friendly_error(exc)}")
        try:
            scripts = mods.list_scripts(runner_dir)
        except Exception as exc:  # noqa: BLE001 - backend boundary
            scripts = []
            errors.append(f"Scripts: {friendly_error(exc)}")
        self.plugins_card.set_items(
            plugins or [], empty_text="No .asi plugins found in plugins/."
        )
        self.scripts_card.set_items(
            scripts or [], empty_text="No .luau scripts found in scripts/."
        )
        self.install_mod_btn.setEnabled(True)
        if errors:
            message = " · ".join(errors)
            self.error_banner.show_error(message)
            self.notify.emit(message, "error")

    def _on_install_mod_clicked(self) -> None:
        if self._runner is None:
            self.notify.emit("Select a runner before installing a mod.", "error")
            return
        files, _ = QFileDialog.getOpenFileNames(
            self,
            "Install VISE Mod(s)",
            str(Path.home()),
            "VISE Mods (*.asi *.luau *.dgtex *.json *.zip *.zft *.zdr *.ztd *.zdd *.zmt);;All files (*.*)",
        )
        if files:
            self.install_mod_paths([Path(f) for f in files])

    def install_mod_paths(self, paths: Sequence[Path], *, overwrite: bool = False) -> list[str]:
        """Install one or more mod files/archives into the selected runner (dialog-free, testable)."""
        if self._runner is None:
            self.notify.emit("Select a runner before installing a mod.", "error")
            return []
        installed: list[str] = []
        errors: list[str] = []
        for path in paths:
            try:
                installed.extend(mods.install_mod_file(Path(self._runner.runner_dir), path, overwrite=overwrite))
            except Exception as exc:  # noqa: BLE001
                errors.append(f"{Path(path).name}: {friendly_error(exc)}")
        self.load(self._runner)
        if errors:
            msg = " · ".join(errors)
            self.error_banner.show_error(msg)
            self.notify.emit(msg, "error")
        if installed:
            self.notify.emit(f"Installed {len(installed)} mod file(s).", "success")
        return installed

    def dragEnterEvent(self, event) -> None:  # noqa: N802 - Qt override
        if event.mimeData().hasUrls():
            event.acceptProposedAction()
        else:
            event.ignore()

    def dropEvent(self, event) -> None:  # noqa: N802 - Qt override
        urls = event.mimeData().urls()
        paths = [Path(url.toLocalFile()) for url in urls if url.isLocalFile()]
        if paths:
            self.install_mod_paths(paths)
            event.acceptProposedAction()

    def toggle_plugin(self, name: str, enabled: bool) -> bool:
        """Enable/disable ``name`` via ``mods.toggle_plugin`` and refresh the list."""
        runner = self._runner
        if runner is None:
            message = "No runner selected."
            self.error_banner.show_error(message)
            self.notify.emit(message, "error")
            return False
        try:
            item = mods.toggle_plugin(Path(runner.runner_dir), name, enabled)
        except Exception as exc:  # noqa: BLE001 - backend boundary
            message = f"Could not {'enable' if enabled else 'disable'} plugin {name}: {friendly_error(exc)}"
            self.error_banner.show_error(message)
            self.notify.emit(message, "error")
            return False
        result_enabled = bool(getattr(item, "enabled", enabled))
        self.notify.emit(
            f"Plugin {name} {'enabled' if result_enabled else 'disabled'}.", "success"
        )
        self.load(runner)
        return True

    def toggle_script(self, name: str, enabled: bool) -> bool:
        """Enable/disable ``name`` via ``mods.toggle_script`` and refresh the list."""
        runner = self._runner
        if runner is None:
            message = "No runner selected."
            self.error_banner.show_error(message)
            self.notify.emit(message, "error")
            return False
        try:
            item = mods.toggle_script(Path(runner.runner_dir), name, enabled)
        except Exception as exc:  # noqa: BLE001 - backend boundary
            message = f"Could not {'enable' if enabled else 'disable'} script {name}: {friendly_error(exc)}"
            self.error_banner.show_error(message)
            self.notify.emit(message, "error")
            return False
        result_enabled = bool(getattr(item, "enabled", enabled))
        self.notify.emit(
            f"Script {name} {'enabled' if result_enabled else 'disabled'}.", "success"
        )
        self.load(runner)
        return True


# ---------------------------------------------------------------------------
# Tuning Presets
# ---------------------------------------------------------------------------


class PresetRow(Card):
    """One tuning preset row: title, id, group badge, description and enabled switch."""

    toggle_requested = pyqtSignal(str, bool)

    def __init__(self, preset: PresetInfo, parent: QWidget | None = None) -> None:
        super().__init__(parent)
        self.preset = preset
        layout = QVBoxLayout(self)
        layout.setContentsMargins(14, 10, 14, 10)
        layout.setSpacing(4)

        header = QHBoxLayout()
        header.setSpacing(8)
        header.addWidget(make_label(preset.title or preset.id, "h3"))
        if preset.group:
            group_pill = StatusPill(f"GROUP · {preset.group}", "accent")
            group_pill.setToolTip("Radio group: only one preset in this group can be enabled at a time")
            header.addWidget(group_pill)
        self.enabled_pill = StatusPill(
            "ENABLED" if preset.enabled else "DISABLED", "ok" if preset.enabled else "muted"
        )
        header.addWidget(self.enabled_pill)
        header.addStretch(1)
        self.enabled_switch = ToggleSwitch(
            checked=preset.enabled, accessible_name=f"Enable preset {preset.title or preset.id}"
        )
        self.enabled_switch.toggled.connect(self._on_toggled)
        header.addWidget(self.enabled_switch)
        layout.addLayout(header)

        meta = QHBoxLayout()
        meta.setSpacing(8)
        meta.addWidget(make_label(f"id: {preset.id}", "caption"))
        if preset.relative_dir:
            meta.addWidget(make_label(f"mods/{preset.relative_dir}", "caption"))
        meta.addStretch(1)
        layout.addLayout(meta)

        if preset.description:
            layout.addWidget(make_label(preset.description, "muted", wrap=True))
        if preset.conflicts_with:
            layout.addWidget(
                make_label(
                    "Advisory conflicts with: " + ", ".join(preset.conflicts_with),
                    "caption",
                    wrap=True,
                )
            )
        if preset.missing_patches:
            warning = make_label(
                "Missing patches: " + ", ".join(preset.missing_patches), "warning", wrap=True
            )
            layout.addWidget(warning)

    def _on_toggled(self, checked: bool) -> None:
        self.toggle_requested.emit(self.preset.id, bool(checked))


class PresetsTab(QWidget):
    """Preset toggles with radio-group behavior plus a patch conflict panel."""

    notify = pyqtSignal(str, str)

    def __init__(self, parent: QWidget | None = None) -> None:
        super().__init__(parent)
        self._runner: RunnerInstall | None = None
        self._mods_root: Path | None = None
        self._presets: list[PresetInfo] = []
        self._conflicts: list[PresetConflict] = []
        self._cards: dict[str, PresetRow] = {}
        self._build_ui()

    def _build_ui(self) -> None:
        layout = QVBoxLayout(self)
        layout.setContentsMargins(0, 0, 0, 0)
        layout.setSpacing(10)

        toolbar = QHBoxLayout()
        toolbar.setSpacing(8)
        toolbar.addWidget(make_label("Tuning Presets", "h3"))
        self.presets_pill = StatusPill("0 presets", "muted")
        toolbar.addWidget(self.presets_pill)
        toolbar.addStretch(1)
        self.enabled_only_switch = ToggleSwitch(checked=True, accessible_name="Only enabled presets for conflicts")
        self.enabled_only_switch.toggled.connect(lambda _checked: self._load_conflicts())
        toolbar.addWidget(self.enabled_only_switch)
        toolbar.addWidget(make_label("Conflicts: enabled only", "caption"))
        self.refresh_btn = make_button("Refresh presets", variant="ghost", tooltip="Rescan presets and conflicts")
        self.refresh_btn.clicked.connect(self._reload)
        toolbar.addWidget(self.refresh_btn)
        layout.addLayout(toolbar)

        self.mods_root_label = make_label("No runner selected", "caption")
        layout.addWidget(self.mods_root_label)
        self.error_banner = ErrorBanner()
        layout.addWidget(self.error_banner)

        # Presets list (scrollable)
        self.presets_scroll = QScrollArea()
        self.presets_scroll.setWidgetResizable(True)
        self.presets_scroll.setFrameShape(QFrame.NoFrame)
        self.presets_scroll.setHorizontalScrollBarPolicy(Qt.ScrollBarAlwaysOff)
        self.presets_scroll.setMinimumHeight(200)
        self.presets_container = QWidget()
        self.presets_layout = QVBoxLayout(self.presets_container)
        self.presets_layout.setContentsMargins(0, 0, 4, 0)
        self.presets_layout.setSpacing(8)
        self.presets_scroll.setWidget(self.presets_container)
        layout.addWidget(self.presets_scroll, 3)

        # Conflicts panel
        conflict_card = Card()
        conflict_layout = QVBoxLayout(conflict_card)
        conflict_layout.setContentsMargins(14, 10, 14, 12)
        conflict_layout.setSpacing(8)
        conflict_header = QHBoxLayout()
        conflict_header.setSpacing(8)
        conflict_header.addWidget(make_label("Patch Conflicts", "h3"))
        self.conflicts_pill = StatusPill("0 conflicts", "ok")
        conflict_header.addWidget(self.conflicts_pill)
        conflict_header.addStretch(1)
        conflict_layout.addLayout(conflict_header)
        self.conflict_error = ErrorBanner()
        conflict_layout.addWidget(self.conflict_error)
        self.conflict_empty = EmptyState(
            "No conflicts detected",
            "Active patch targets do not destructively overlap.",
        )
        conflict_layout.addWidget(self.conflict_empty)
        self.conflict_table = QTableWidget(0, 5)
        self.conflict_table.setHorizontalHeaderLabels(["Target", "Mods", "Path", "Field", "Detail"])
        self.conflict_table.setEditTriggers(QAbstractItemView.NoEditTriggers)
        self.conflict_table.setSelectionBehavior(QAbstractItemView.SelectRows)
        self.conflict_table.setAlternatingRowColors(True)
        self.conflict_table.verticalHeader().setVisible(False)
        self.conflict_table.verticalHeader().setDefaultSectionSize(28)
        self.conflict_table.horizontalHeader().setStretchLastSection(True)
        self.conflict_table.horizontalHeader().setDefaultAlignment(Qt.AlignLeft | Qt.AlignVCenter)
        self.conflict_table.setColumnWidth(0, 130)
        self.conflict_table.setColumnWidth(1, 160)
        self.conflict_table.setColumnWidth(2, 170)
        self.conflict_table.setColumnWidth(3, 70)
        self.conflict_table.setMinimumHeight(120)
        self.conflict_table.setMaximumHeight(180)
        self.conflict_table.setVisible(False)
        conflict_layout.addWidget(self.conflict_table)
        layout.addWidget(conflict_card, 2)

    # ------------------------------------------------------------------ api

    def preset_count(self) -> int:
        """Number of presets currently listed."""
        return len(self._presets)

    def card_for(self, preset_id: str) -> PresetRow | None:
        """Rendered row for ``preset_id`` (useful for tests)."""
        return self._cards.get(preset_id)

    def conflicts(self) -> list[PresetConflict]:
        """Conflicts shown by the last conflict scan."""
        return list(self._conflicts)

    def _reload(self) -> None:
        self.load(self._runner)

    def load(self, runner: RunnerInstall | None) -> None:
        """Scan presets and conflicts for ``runner``."""
        self._runner = runner
        self.error_banner.clear_error()
        self.conflict_error.clear_error()
        clear_layout(self.presets_layout)
        self._cards = {}
        self._presets = []
        if runner is None:
            self._mods_root = None
            self.mods_root_label.setText("No runner selected")
            self.presets_layout.addWidget(
                EmptyState("No runner selected", "Choose a runner to inspect its tuning presets.")
            )
            self.presets_layout.addStretch(1)
            self._show_conflicts([])
            self.presets_pill.set_status("0 presets", "muted")
            self.conflicts_pill.set_status("0 conflicts", "muted")
            return

        mods_root = Path(runner.runner_dir) / "mods"
        self._mods_root = mods_root
        self.mods_root_label.setText(f"Preset root: {mods_root}")
        try:
            found = presets.scan_presets(mods_root)
        except Exception as exc:  # noqa: BLE001 - backend boundary
            found = []
            message = f"Could not scan presets: {friendly_error(exc)}"
            self.error_banner.show_error(message)
            self.notify.emit(message, "error")
        self._presets = list(found or [])
        self._render_presets()
        self._load_conflicts()

    def _render_presets(self) -> None:
        clear_layout(self.presets_layout)
        self._cards = {}
        if not self._presets:
            root_text = str(self._mods_root) if self._mods_root is not None else "mods"
            self.presets_layout.addWidget(
                EmptyState(
                    "No tuning presets found",
                    f"Place vise.xml_preset.v1 presets under {root_text}\\patches\\<name>\\preset.json.",
                )
            )
            self.presets_layout.addStretch(1)
            self.presets_pill.set_status("0 presets", "muted")
            return
        enabled = 0
        for preset in self._presets:
            row = PresetRow(preset)
            row.toggle_requested.connect(self.toggle_preset)
            self.presets_layout.addWidget(row)
            self._cards[preset.id] = row
            if preset.enabled:
                enabled += 1
        self.presets_layout.addStretch(1)
        self.presets_pill.set_status(
            f"{len(self._presets)} presets · {enabled} enabled", "ok" if enabled else "muted"
        )

    def _load_conflicts(self) -> None:
        self.conflict_error.clear_error()
        if self._mods_root is None:
            self._show_conflicts([])
            return
        try:
            conflicts = presets.detect_patch_conflicts(
                self._mods_root, enabled_only=self.enabled_only_switch.isChecked()
            )
        except Exception as exc:  # noqa: BLE001 - backend boundary
            conflicts = []
            message = f"Conflict detection failed: {friendly_error(exc)}"
            self.conflict_error.show_error(message)
            self.notify.emit(message, "error")
        self._show_conflicts(list(conflicts or []))

    def _show_conflicts(self, conflicts: list[PresetConflict]) -> None:
        self._conflicts = conflicts
        self.conflict_table.setRowCount(0)
        if not conflicts:
            self.conflict_table.setVisible(False)
            self.conflict_empty.set_content(
                "No conflicts detected",
                "Enabled patches do not destructively overlap."
                if self.enabled_only_switch.isChecked()
                else "No destructive patch overlaps were found.",
            )
            self.conflict_empty.setVisible(True)
            self.conflicts_pill.set_status("0 conflicts", "ok")
            return
        self.conflict_empty.setVisible(False)
        self.conflict_table.setVisible(True)
        self.conflict_table.setRowCount(len(conflicts))
        for row, conflict in enumerate(conflicts):
            values = (
                str(conflict.target),
                f"{conflict.mod_a} ↔ {conflict.mod_b}",
                str(conflict.path),
                str(conflict.field),
                str(conflict.detail),
            )
            tooltip = f"{conflict.detail}\nsource A: {conflict.source_a}\nsource B: {conflict.source_b}"
            for column, text in enumerate(values):
                item = QTableWidgetItem(text)
                item.setFlags(item.flags() & ~Qt.ItemIsEditable)
                item.setToolTip(tooltip)
                self.conflict_table.setItem(row, column, item)
        self.conflicts_pill.set_status(
            f"{len(conflicts)} conflict{'s' if len(conflicts) != 1 else ''}", "error"
        )

    def toggle_preset(self, preset_id: str, enabled: bool) -> bool:
        """Toggle a preset through ``presets.set_preset_enabled`` and refresh the UI."""
        mods_root = self._mods_root
        if mods_root is None:
            message = "No runner selected."
            self.error_banner.show_error(message)
            self.notify.emit(message, "error")
            return False
        try:
            updated = presets.set_preset_enabled(mods_root, preset_id, enabled)
        except Exception as exc:  # noqa: BLE001 - backend boundary
            message = f"Could not {'enable' if enabled else 'disable'} preset {preset_id}: {friendly_error(exc)}"
            self.notify.emit(message, "error")
            self._render_presets()
            self._load_conflicts()
            self.error_banner.show_error(message)
            return False
        if updated is None:
            try:
                updated = presets.scan_presets(mods_root)
            except Exception:  # noqa: BLE001 - backend boundary
                updated = []
        self._presets = list(updated)
        self._render_presets()
        self._load_conflicts()
        self.notify.emit(
            f"Preset {preset_id} {'enabled' if enabled else 'disabled'}.", "success"
        )
        return True


# ---------------------------------------------------------------------------
# Config page
# ---------------------------------------------------------------------------


class ConfigPage(QWidget):
    """Config & Presets page with a runner selector and three sub-tabs."""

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
        self._build_ui()

    def _build_ui(self) -> None:
        layout = QVBoxLayout(self)
        layout.setContentsMargins(22, 18, 22, 18)
        layout.setSpacing(12)

        header = QHBoxLayout()
        header.setSpacing(10)
        title_col = QVBoxLayout()
        title_col.setSpacing(2)
        title_col.addWidget(make_label("Config & Presets", "h1"))
        title_col.addWidget(
            make_label(
                "Edit vise.ini, toggle plugins and scripts, and manage tuning presets.",
                "subtitle",
                wrap=True,
            )
        )
        header.addLayout(title_col, 1)
        header.addWidget(make_label("Runner", "caption"))
        self.runner_combo = ComboBox()
        self.runner_combo.setMinimumWidth(290)
        self.runner_combo.setToolTip("Runner whose configuration is shown")
        self.runner_combo.currentIndexChanged.connect(self._on_runner_combo_changed)
        header.addWidget(self.runner_combo)
        self.refresh_btn = make_button("Refresh", tooltip="Reload config, plugins and presets (F5)")
        self.refresh_btn.clicked.connect(self.refresh)
        header.addWidget(self.refresh_btn)
        layout.addLayout(header)

        self.body_stack = QStackedWidget()
        self.no_runner_state = EmptyState(
            "No VISE runners detected",
            "Install VISE or add a custom runner folder on the Runners & Updates page.",
        )
        self.body_stack.addWidget(self.no_runner_state)

        self.tabs = QTabWidget()
        self.tabs.setDocumentMode(True)
        self.ini_tab = IniTab()
        self.mods_tab = ModsTab()
        self.presets_tab = PresetsTab()
        self.ini_tab.notify.connect(self.notify)
        self.mods_tab.notify.connect(self.notify)
        self.presets_tab.notify.connect(self.notify)
        self.tabs.addTab(self._wrap_tab(self.ini_tab), "vise.ini")
        self.tabs.addTab(self._wrap_tab(self.mods_tab), "Plugins && Scripts")
        self.tabs.addTab(self._wrap_tab(self.presets_tab), "Tuning Presets")
        self.body_stack.addWidget(self.tabs)
        layout.addWidget(self.body_stack, 1)

    @staticmethod
    def _wrap_tab(widget: QWidget) -> QWidget:
        holder = QWidget()
        holder_layout = QVBoxLayout(holder)
        holder_layout.setContentsMargins(14, 14, 14, 14)
        holder_layout.setSpacing(8)
        holder_layout.addWidget(widget)
        return holder

    # ------------------------------------------------------------------ api

    def current_runner(self) -> RunnerInstall | None:
        """Runner currently selected in the combo box."""
        return self._runner

    def runner_count(self) -> int:
        """Number of runners offered in the combo box."""
        return len(self._runners)

    def set_runners(
        self, installs: Sequence[RunnerInstall], preferred: str | Path | None = None
    ) -> None:
        """Update the runner combo (keeping selection when possible) and reload tabs."""
        self._runners = list(installs or [])
        current_dir = self._runner.runner_dir if self._runner is not None else None
        wanted: str | Path | None = None
        if preferred is not None:
            wanted = preferred
        elif current_dir is not None:
            wanted = current_dir
        selected = populate_runner_combo(self.runner_combo, self._runners, wanted)
        self._runner = selected
        self.body_stack.setCurrentIndex(1 if self._runners else 0)
        self._reload()

    def refresh(self) -> None:
        """Reload the selected runner's config files."""
        self._reload()

    def _reload(self) -> None:
        runner = self._runner
        self.runner_combo.setEnabled(bool(self._runners))
        self.ini_tab.load(runner)
        self.mods_tab.load(runner)
        self.presets_tab.load(runner)

    def _on_runner_combo_changed(self, index: int) -> None:
        if not self._runners:
            return
        if 0 <= index < len(self._runners):
            self._runner = self._runners[index]
            self._reload()

    def shutdown(self) -> None:
        """Nothing async to stop for the config page."""
        return None
