"""Unified plugin and script library."""
from pathlib import Path

from PyQt5.QtWidgets import QFileDialog, QLineEdit, QVBoxLayout

from .. import mods
from .components import (DropZone, ElidedLabel, Page, SegmentedControl, ToggleSwitch,
                         button, card, clear_layout, empty_state, label, row, scroll_column)


def file_size(size):
    return f"{size / 1048576:.1f} MB" if size >= 1048576 else f"{max(1, size / 1024):.0f} KB"


class ModsPage(Page):
    def __init__(self, window):
        super().__init__("Mods & scripts", "A little more possibility in every session.")
        self.window = window
        self.dropzone = DropZone()
        self.dropzone.browseRequested.connect(self.browse)
        self.dropzone.filesDropped.connect(self.install_files)
        self.layout.addWidget(self.dropzone)
        self.filters = SegmentedControl(["All", "Plugins", "Scripts"])
        self.filters.changed.connect(self.refresh)
        self.search = QLineEdit()
        self.search.setPlaceholderText("Search your library…")
        self.search.setClearButtonEnabled(True)
        self.search.textChanged.connect(self.refresh)
        self.layout.addLayout(row(self.filters, self.search,
            button("", "folder", lambda: window.open_runner_folder(), "quiet", "Open runner folder")))
        self.summary = label("", "micro")
        self.layout.addWidget(self.summary)
        area, self.items_layout = scroll_column()
        self.layout.addWidget(area, 1)
        self.items = []
        self.switches = {}

    def browse(self):
        extensions = " ".join("*" + ext for ext in (".asi", ".luau", ".dgtex", ".vpatch.json", ".zip", *mods.STREAM_EXTENSIONS))
        paths, _ = QFileDialog.getOpenFileNames(self, "Install mods", "", f"Mod files ({extensions});;All files (*)")
        if paths:
            self.install_files(paths)

    def install_files(self, paths):
        runner = self.window.active_runner
        if not runner:
            return
        sources = [Path(path) for path in paths]

        def install(progress):
            results = []
            for path in sources:
                progress(f"Installing {path.name}…")
                results.extend(mods.install_mod_file(runner.runner_dir, path))
            return results

        self.window.run_task("Installing mods", install,
                             lambda result: self.window.changed(f"Installed {len(result)} mod files"), mutate=True)

    def refresh(self, *_):
        clear_layout(self.items_layout)
        self.switches = {}
        runner = self.window.active_runner
        self.dropzone.setEnabled(bool(runner))
        self.items = []
        if runner:
            try:
                self.items = [("Plugin", p) for p in mods.list_plugins(runner.runner_dir)] + [("Script", s) for s in mods.list_scripts(runner.runner_dir)]
            except Exception as exc:
                self.window.report_error(str(exc))
        index = self.filters.currentIndex()
        query = self.search.text().casefold()
        visible = [(kind, item) for kind, item in self.items if (index == 0 or kind == ("Plugin" if index == 1 else "Script")) and query in item.name.casefold()]
        self.summary.setText(f"{len(visible)} ITEMS   /   {sum(item.enabled for _, item in self.items)} ENABLED")
        for kind, item in visible:
            frame, layout = card(padding=10)
            words = QVBoxLayout()
            words.setSpacing(3)
            title = ElidedLabel(item.name)
            title.setMinimumHeight(20)
            words.addWidget(title)
            words.addWidget(label(f"{kind}   ·   {file_size(item.size)}" + ("   ·   Module" if getattr(item, "is_module", False) else ""), "muted"))
            toggle = ToggleSwitch(item.enabled, f"Enable {item.name}")
            toggle.toggled.connect(lambda enabled, k=kind, i=item: self.toggle_item(k, i, enabled))
            self.switches[item.name] = toggle
            glyph = label()
            glyph.setFixedSize(30, 30)
            from .icons import icon
            glyph.setPixmap(icon("mods" if kind == "Plugin" else "script", "#7F91B1", 24).pixmap(24, 24))
            line = row(glyph, words, button("", "folder", lambda i=item: self.window.reveal_path(i.path), "quiet", "Reveal file"), toggle, spacing=16)
            line.setStretch(1, 1)
            layout.addLayout(line)
            self.items_layout.addWidget(frame)
        if not visible:
            self.items_layout.addWidget(empty_state("Your library starts here" if not self.items else "No matching mods",
                "Drop a mod above or browse for a file to install." if runner else "Select a runner to manage its plugins and scripts."))
        self.items_layout.addStretch()

    def toggle_item(self, kind, item, enabled):
        runner = self.window.active_runner
        if not runner:
            return
        fn = mods.toggle_plugin if kind == "Plugin" else mods.toggle_script
        name = getattr(item, "relative", "") or item.name
        if self.window.local_action(lambda: fn(runner.runner_dir, name, enabled), f"{item.name} {'enabled' if enabled else 'disabled'}", refresh=False):
            item.enabled = enabled
            item.path = runner.runner_dir / ("plugins" if kind == "Plugin" else "scripts") / ("" if enabled else ".disabled") / name
            self.summary.setText(f"{len(self.switches)} ITEMS   /   {sum(i.enabled for _, i in self.items)} ENABLED")
