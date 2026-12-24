"""Lossless configuration drafts and application preferences."""
import difflib
import re
from pathlib import Path

from PyQt5.QtCore import Qt
from PyQt5.QtWidgets import (QComboBox, QPlainTextEdit, QSpinBox, QStackedWidget, QVBoxLayout, QWidget)

from ..ini_edit import IniDocument
from ..settings import default_settings_path
from .components import Page, SegmentedControl, SelectBox, ToggleSwitch, button, card, label, row, scroll_column
from .file_utils import atomic_write_text, read_text_preserving


def merge_editor_text(original, edited):
    """Keep each untouched line's terminator, including mixed CRLF/LF files."""
    bom = "\ufeff" if original.startswith("\ufeff") else ""
    original = original.removeprefix("\ufeff")
    edited = edited.removeprefix("\ufeff").replace("\r\n", "\n").replace("\r", "\n")
    old = original.splitlines(keepends=True)
    old_content = [line.rstrip("\r\n") for line in old]
    new = edited.splitlines(keepends=True)
    new_content = [line.rstrip("\n") for line in new]
    endings = re.findall(r"\r\n|\r|\n", original)
    ending = max(set(endings), key=endings.count) if endings else "\n"
    output = []
    for tag, a, b, c, d in difflib.SequenceMatcher(a=old_content, b=new_content, autojunk=False).get_opcodes():
        if tag == "equal":
            for offset, line in enumerate(old[a:b]):
                index = c + offset
                content = line.rstrip("\r\n")
                suffix = line[len(content):]
                suffix = (suffix or ending) if new[index].endswith("\n") else ""
                output.append(content + suffix)
        else:
            for index in range(c, d):
                old_index = a + index - c
                suffix = ending
                if old_index < b:
                    old_line = old[old_index]
                    suffix = old_line[len(old_line.rstrip("\r\n")):] or ending
                output.append(new_content[index] + (suffix if new[index].endswith("\n") else ""))
    return bom + "".join(output)


FIELDS = [
    ("Runtime", "vise", "log_level", "Log detail", "How much VISE writes to the log.", ["trace", "debug", "info", "warn", "error"], "info"),
    ("Runtime", "vise", "tick_hz", "Tick rate", "Updates per second when using a fixed game tick.", (1, 240), "60"),
    ("Runtime", "vise", "game_tick", "Game tick", "Follow each frame or use a fixed update rate.", ["frame", "fixed"], "frame"),
    ("Runtime", "vise", "check_updates", "VISE update checks", "Let VISE check for releases inside the game.", bool, "true"),
    ("In game", "vise", "enable_overlay", "In-game overlay", "Show the VISE overlay while playing.", bool, "true"),
    ("In game", "vise", "hide_cursor", "Hide cursor", "Hide the system cursor during gameplay.", bool, "false"),
    ("In game", "vise", "auto_skip_intro", "Skip intro", "Continue into the game automatically.", bool, "false"),
    ("Scripts", "vise", "enable_luau_watch", "Watch scripts", "Reload Luau scripts when their files change.", bool, "true"),
    ("Scripts", "luau", "max_scripts", "Script limit", "Maximum number of loaded Luau scripts.", (1, 256), "64"),
]


class SettingsPage(Page):
    def __init__(self, window):
        super().__init__("Settings", "Your setup, just the way you like it.")
        self.window = window
        self.path = None
        self.drafts = {}
        self.document = IniDocument("")
        self.original = ""
        self.loading = False
        self.tabs = SegmentedControl(["VISE config", "Raw vise.ini", "App preferences"])
        self.tabs.changed.connect(self.change_tab)
        self.layout.addLayout(row(self.tabs, None))
        self.stack = QStackedWidget()
        self.layout.addWidget(self.stack, 1)
        guided, content = scroll_column()
        self.controls = {}
        self.groups = {}
        for group, section, key, title, description, kind, default in FIELDS:
            if group not in self.groups:
                frame, inner = card(padding=18)
                inner.addWidget(label(group, "heading"))
                content.addWidget(frame)
                self.groups[group] = inner
            inner = self.groups[group]
            words = QVBoxLayout()
            words.setSpacing(3)
            words.addWidget(label(title))
            words.addWidget(label(description, "muted", True))
            if kind is bool:
                control = ToggleSwitch(name=title)
                control.toggled.connect(lambda value, s=section, k=key: self.set_value(s, k, "true" if value else "false"))
            elif isinstance(kind, list):
                control = SelectBox()
                control.addItems(kind)
                control.setMinimumWidth(125)
                control.currentTextChanged.connect(lambda value, s=section, k=key: self.set_value(s, k, value))
            else:
                control = QSpinBox()
                control.setRange(*kind)
                control.setFixedWidth(125)
                control.valueChanged.connect(lambda value, s=section, k=key: self.set_value(s, k, str(value)))
            control.setAccessibleName(title)
            control.setToolTip(f"[{section}] {key}")
            self.controls[(section, key)] = control
            line = row(words, control)
            line.setStretch(0, 1)
            inner.addLayout(line)
        content.addStretch()
        self.stack.addWidget(guided)
        raw_host = QWidget()
        raw_layout = QVBoxLayout(raw_host)
        raw_layout.setContentsMargins(0, 0, 0, 0)
        raw_layout.addLayout(row(label("vise.ini", "mono"), None,
            button("Open externally", "external", self.open_external, "quiet")))
        self.raw_editor = QPlainTextEdit()
        self.raw_editor.setLineWrapMode(QPlainTextEdit.NoWrap)
        self.raw_editor.setPlaceholderText("Select a runner to edit its configuration.")
        self.raw_editor.setAccessibleName("Raw vise.ini editor")
        self.raw_editor.textChanged.connect(self.raw_changed)
        raw_layout.addWidget(self.raw_editor)
        self.stack.addWidget(raw_host)
        preferences, prefs = scroll_column()
        frame, inner = card()
        inner.addWidget(label("Appearance", "heading"))
        self.theme_combo = SelectBox()
        self.theme_combo.addItems(["Vice Dusk", "Midnight"])
        self.theme_combo.setCurrentIndex(1 if window.settings.theme == "midnight" else 0)
        self.theme_combo.currentIndexChanged.connect(lambda index: window.set_theme("midnight" if index else "vice-dusk"))
        inner.addLayout(row(label("Theme", "muted"), None, self.theme_combo))
        prefs.addWidget(frame)
        frame, inner = card()
        inner.addWidget(label("Updates", "heading"))
        self.auto_check = ToggleSwitch(window.settings.auto_check_updates, "Check for updates on startup")
        self.auto_check.toggled.connect(self.set_auto_check)
        inner.addLayout(row(label("Check for updates on startup"), None, self.auto_check))
        inner.addWidget(label("Checks both VISE and VISE Manager for new releases.", "muted", True))
        inner.addWidget(button("Check Manager update", "refresh", window.check_manager_update), 0, Qt.AlignLeft)
        prefs.addWidget(frame)
        prefs.addWidget(button("Open settings folder", "folder", lambda: window.open_path(default_settings_path().parent), "quiet"), 0, Qt.AlignLeft)
        prefs.addStretch()
        self.stack.addWidget(preferences)
        self.save_bar, save = card("banner", 12)
        save.addLayout(row(label("Unsaved changes", "heading"), None,
                           button("Revert", "refresh", self.revert, "quiet"),
                           button("Save changes", "check", self.save, "primary")))
        self.layout.addWidget(self.save_bar)
        self.save_bar.hide()

    @property
    def dirty(self):
        return self.document.text != self.original

    def has_unsaved(self):
        return self.dirty or any(text != original for original, text in self.drafts.values())

    def bind_runner(self, runner):
        new_path = runner.runner_dir / "vise.ini" if runner else None
        self.stack.widget(0).setEnabled(bool(runner))
        self.stack.widget(1).setEnabled(bool(runner))
        if new_path == self.path:
            return
        if self.path:
            self.drafts[self.path] = (self.original, self.document.text)
        self.path = new_path
        if new_path in self.drafts:
            self.original, text = self.drafts[new_path]
        else:
            try:
                text = read_text_preserving(new_path) if new_path and new_path.exists() else ""
            except OSError as exc:
                text = ""
                self.window.report_error(str(exc))
            self.original = text
        self.document = IniDocument(text)
        self.sync_controls()

    def sync_controls(self):
        self.loading = True
        for _, section, key, _, _, kind, default in FIELDS:
            control = self.controls[(section, key)]
            value = self.document.value(section, key) or default
            if kind is bool:
                control.setChecked(value.lower() in ("true", "1", "yes", "on"))
            elif isinstance(kind, list):
                if control.findText(value) < 0:
                    control.addItem(value)
                control.setCurrentText(value)
            else:
                try:
                    number = int(value)
                except ValueError:
                    number = int(default)
                control.setRange(min(kind[0], number), max(kind[1], number))
                control.setValue(number)
        self.raw_editor.setPlainText(self.document.text.removeprefix("\ufeff"))
        self.loading = False
        self.update_dirty()

    def set_value(self, section, key, value):
        if self.loading or not self.path:
            return
        self.document.set_value(section, key, value)
        self.loading = True
        self.raw_editor.setPlainText(self.document.text.removeprefix("\ufeff"))
        self.loading = False
        self.update_dirty()

    def raw_changed(self):
        if self.loading or not self.path:
            return
        self.document = IniDocument(merge_editor_text(self.document.text, self.raw_editor.toPlainText()))
        self.update_dirty()

    def update_dirty(self):
        self.save_bar.setVisible(self.dirty and self.tabs.currentIndex() != 2)
        if self.path:
            self.drafts[self.path] = (self.original, self.document.text)

    def change_tab(self, index):
        if index == 0:
            self.sync_controls()
        self.stack.setCurrentIndex(index)
        self.update_dirty()

    def save(self):
        if not self.path or not self.dirty:
            return True
        try:
            disk = read_text_preserving(self.path) if self.path.exists() else ""
            if disk != self.original:
                self.window.report_error("vise.ini changed outside Manager. Revert to load the current file before saving.")
                return False
            atomic_write_text(self.path, self.document.text)
            self.original = self.document.text
            self.update_dirty()
            self.window.activity("Configuration saved")
            return True
        except OSError as exc:
            self.window.report_error(str(exc))
            return False

    def save_all(self):
        self.update_dirty()
        try:
            for path, (original, text) in list(self.drafts.items()):
                if original == text:
                    continue
                disk = read_text_preserving(path) if path.exists() else ""
                if disk != original:
                    raise OSError(f"{path} changed outside Manager. Revert that runner’s draft before saving.")
                atomic_write_text(path, text)
                self.drafts[path] = (text, text)
                if path == self.path:
                    self.original = text
            self.update_dirty()
            return True
        except OSError as exc:
            self.window.report_error(str(exc))
            return False

    def revert(self):
        if self.path:
            try:
                self.original = read_text_preserving(self.path) if self.path.exists() else ""
            except OSError as exc:
                self.window.report_error(str(exc))
                return
            self.document = IniDocument(self.original)
            self.sync_controls()

    def open_external(self):
        if self.path:
            self.window.open_path(self.path)

    def set_auto_check(self, enabled):
        self.window.settings.auto_check_updates = enabled
        self.window.persist()
