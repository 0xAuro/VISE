"""Grouped XML presets and readable conflict inspection."""
from collections import defaultdict

from PyQt5.QtWidgets import QDialog, QVBoxLayout

from .. import presets
from .components import (Page, ToggleSwitch, button, card, clear_layout,
                         empty_state, label, row, scroll_column)


class PresetsPage(Page):
    def __init__(self, window):
        super().__init__("Tuning presets", "Fine-tune the world. Keep every change in harmony.")
        self.window = window
        self.header.addWidget(button("Open presets folder", "folder", self.open_folder, "quiet"))
        self.warning, layout = card("warning", 16)
        self.conflict_label = label("", "heading")
        layout.addLayout(row(self.conflict_label, None, button("Inspect conflicts", "warning", self.show_conflicts)))
        self.layout.addWidget(self.warning)
        area, self.items_layout = scroll_column()
        self.layout.addWidget(area, 1)
        self.presets = []
        self.conflicts = []
        self.switches = {}
        self.updating = False

    def open_folder(self):
        if self.window.active_runner:
            self.window.open_path(self.window.active_runner.runner_dir / "mods" / "patches")

    def refresh(self):
        clear_layout(self.items_layout)
        self.presets, self.conflicts = [], []
        self.switches = {}
        runner = self.window.active_runner
        if runner:
            try:
                self.presets = presets.scan_presets(runner.runner_dir / "mods")
                self.conflicts = presets.detect_patch_conflicts(runner.runner_dir / "mods", enabled_only=True)
            except Exception as exc:
                self.window.report_error(str(exc))
        self.warning.setVisible(bool(self.conflicts))
        self.conflict_label.setText(f"{len(self.conflicts)} overlapping patch{'es need' if len(self.conflicts) != 1 else ' needs'} a look")
        groups = defaultdict(list)
        for preset in self.presets:
            groups[preset.group or "Independent presets"].append(preset)
        for group, items in groups.items():
            self.items_layout.addLayout(row(label(group.replace("-", " ").title(), "heading"), None,
                label("Choose one" if items[0].group else "Mix & match", "muted")))
            for preset in items:
                frame, layout = card(padding=17)
                toggle = ToggleSwitch(preset.enabled, f"Enable {preset.title}")
                toggle.toggled.connect(lambda enabled, pid=preset.id: self.toggle_preset(pid, enabled))
                self.switches[preset.id] = toggle
                layout.addLayout(row(label(preset.title, "heading"), None, toggle))
                layout.addWidget(label(preset.description or "An XML tuning preset for this runner.", "muted", True))
                detail = f"{len(preset.patches)} patch{'es' if len(preset.patches) != 1 else ''}"
                if preset.missing_patches:
                    detail += f"   ·   {len(preset.missing_patches)} missing: " + ", ".join(preset.missing_patches)
                layout.addWidget(label(detail, "muted", True))
                self.items_layout.addWidget(frame)
        if not self.presets:
            self.items_layout.addWidget(empty_state("A new way to tune your game", "Install an XML preset pack from Mods to get started. Presets in the same group switch together.", "presets"))
        self.items_layout.addStretch()

    def toggle_preset(self, preset_id, enabled):
        if self.updating:
            return
        runner = self.window.active_runner
        if runner:
            if self.window.local_action(lambda: presets.set_preset_enabled(runner.runner_dir / "mods", preset_id, enabled), "Preset selection saved", refresh=False):
                self.presets = presets.scan_presets(runner.runner_dir / "mods")
                self.updating = True
                for preset in self.presets:
                    self.switches[preset.id].setChecked(preset.enabled)
                self.updating = False
                self.conflicts = presets.detect_patch_conflicts(runner.runner_dir / "mods", enabled_only=True)
                self.warning.setVisible(bool(self.conflicts))
                self.conflict_label.setText(f"{len(self.conflicts)} overlapping patch{'es need' if len(self.conflicts) != 1 else ' needs'} a look")

    def show_conflicts(self):
        dialog = QDialog(self)
        dialog.setWindowTitle("Patch conflicts")
        dialog.resize(720, 480)
        layout = QVBoxLayout(dialog)
        layout.setContentsMargins(24, 24, 24, 24)
        layout.addWidget(label("Overlapping patches", "title"))
        layout.addWidget(label("These enabled mods change the same field. Disable one preset to resolve the overlap.", "muted", True))
        area, content = scroll_column()
        for conflict in self.conflicts:
            frame, inner = card()
            inner.addWidget(label(f"{conflict.mod_a}  /  {conflict.mod_b}", "heading", True))
            for title, value in (("Target", conflict.target), ("Path", conflict.path), ("Field", conflict.field),
                                 ("Detail", conflict.detail), ("Sources", f"{conflict.source_a}\n{conflict.source_b}")):
                inner.addWidget(label(f"{title}   {value}", "muted", True))
            content.addWidget(frame)
        content.addStretch()
        layout.addWidget(area)
        layout.addWidget(button("Done", "check", dialog.accept))
        dialog.exec_()
