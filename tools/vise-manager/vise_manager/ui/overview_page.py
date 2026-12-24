"""Runner overview and release presentation."""
import html
import re

from PyQt5.QtCore import Qt
from PyQt5.QtWidgets import QDialog, QMenu, QTextBrowser, QVBoxLayout, QWidget

from .. import runners, updater
from .components import (ElidedLabel, Page, StatusPill, ToggleSwitch, button, card,
                         clear_layout, empty_state, label, row, scroll_column)
from .icons import icon


def release_highlights(notes):
    result = []
    fenced = False
    for line in notes.splitlines():
        text = line.strip()
        if text.startswith("```"):
            fenced = not fenced
            continue
        if fenced or not text or text.startswith(("|", "<!--", "![", "---")):
            continue
        if re.match(r"^#{1,6}\s*(downloads?|assets?|checksums?|installation)\b", text, re.I):
            continue
        if re.search(r"https?://\S+\.(zip|exe|sha256)\b", text):
            continue
        text = re.sub(r"\[([^]]+)\]\([^)]+\)", r"\1", text)
        text = re.sub(r"^[#>*\-\s]+", "", text)
        text = text.replace("**", "").replace("`", "")
        if text:
            result.append(text)
    return result


def release_notes_html(notes):
    items = release_highlights(notes)
    return "<html><body style='color:#D9E1EF;font-family:Segoe UI;font-size:14px;'><ul>" + "".join(
        f"<li style='margin-bottom:14px'>{html.escape(line)}</li>" for line in items
    ) + "</ul></body></html>"


class ReleaseNotesDialog(QDialog):
    def __init__(self, release, parent=None):
        super().__init__(parent)
        self.setWindowTitle("Release notes")
        self.resize(680, 520)
        layout = QVBoxLayout(self)
        layout.setContentsMargins(26, 24, 26, 24)
        layout.setSpacing(18)
        layout.addWidget(label(f"VISE {release.version}", "title"))
        layout.addWidget(label(release.published_at[:10] or "Latest release", "muted"))
        browser = QTextBrowser()
        browser.setOpenExternalLinks(False)
        browser.setHtml(release_notes_html(release.notes))
        layout.addWidget(browser)
        layout.addLayout(row(button("View on GitHub", "external", lambda: parent.open_url(release.html_url), "quiet"),
                             None, button("Done", "check", self.accept)))


class OverviewPage(Page):
    def __init__(self, window):
        super().__init__("Overview", "Your runners. Your mods. Ready when you are.")
        self.window = window
        self.header.addWidget(button("Check for updates", "refresh", window.check_updates, "quiet"))
        area, self.content = scroll_column()
        self.layout.addWidget(area)
        self.manager_banner, banner = card("banner", 16)
        self.manager_message = label("", "heading")
        banner.addLayout(row(self.manager_message, None,
                             button("Update Manager", "download", window.update_manager),
                             button("", "close", window.dismiss_manager_update, "quiet", "Dismiss manager update")))
        self.content.addWidget(self.manager_banner)
        self.hero, self.hero_layout = card("hero", 20)
        self.hero_layout.setSpacing(8)
        self.content.addWidget(self.hero)
        self.installations_header = row(label("All installations", "heading"), None)
        self.update_all_button = button("Update all", "download", window.update_all)
        self.installations_header.addWidget(self.update_all_button)
        self.installations_header.addWidget(button("", "refresh", window.refresh_runners, "quiet", "Refresh installations"))
        self.installations_header.addWidget(button("Add folder", "plus", window.browse_runner, "quiet"))
        self.content.addLayout(self.installations_header)
        self.runner_rows = QVBoxLayout()
        self.runner_rows.setSpacing(8)
        self.content.addLayout(self.runner_rows)
        self.release_card, self.release_layout = card(padding=18)
        self.content.addWidget(self.release_card)
        self.content.addStretch()

    def refresh(self):
        w = self.window
        release = w.release
        self.manager_banner.setVisible(bool(w.manager_release) and not w.manager_dismissed)
        if w.manager_release:
            self.manager_message.setText(f"Manager {w.manager_release.version} is ready")
        clear_layout(self.hero_layout)
        install = w.active_runner
        if not install:
            self.hero_layout.addWidget(empty_state("A home for your next session", "Add your GTA VI runner folder to install VISE and manage your mods.", "overview"))
            self.hero_layout.addWidget(button("Add runner folder", "plus", w.browse_runner, "primary"), 0, Qt.AlignLeft)
        else:
            state = runners.inspect_install(install.runner_dir)
            status, tone = w.runner_status(install)
            self.hero_status = StatusPill(status, tone)
            self.hero_layout.addLayout(row(label(install.launcher.upper(), "micro"), None, self.hero_status))
            self.hero_layout.addWidget(label(install.label, "heroTitle", True))
            path = ElidedLabel(str(install.runner_dir))
            path.setMinimumHeight(26)
            path.setProperty("role", "mono")
            self.hero_layout.addLayout(row(path,
                button("", "copy", lambda: w.copy_path(install.runner_dir), "quiet", "Copy runner path"),
                button("", "folder", lambda: w.open_path(install.runner_dir), "quiet", "Open runner folder")))
            version = f"VISE {state.version}" if state.version else "VISE is not installed"
            needs = release and updater.plan_update(install, state, release).needs_update
            if state.version and needs:
                version += f"  →  {release.version} available"
            self.hero_layout.addWidget(label(version, "heading"))
            self.hero_layout.addWidget(label(
                f"{state.plugin_count + state.disabled_plugin_count} plugins   ·   "
                f"{state.script_count + state.disabled_script_count} scripts   ·   GTA VI 1.0.2.1", "muted"))
            actions = row()
            if needs or not state.version:
                text = f"Update to {release.version}" if state.version and release else "Install VISE"
                actions.addWidget(button(text, "download", w.update_active, "primary"))
                actions.addWidget(button("Launch", "play", w.launch_active, "quiet"))
            else:
                actions.addWidget(button("Launch runner", "play", w.launch_active, "primary"))
            actions.addStretch()
            actions.addWidget(label("VISE proxy", "muted"))
            self.proxy_switch = ToggleSwitch(state.enabled, "Enable VISE proxy")
            self.proxy_switch.setEnabled((install.runner_dir / "xinput1_4.dll").exists() or (install.runner_dir / "xinput1_4.dll.off").exists())
            self.proxy_switch.toggled.connect(w.toggle_proxy)
            actions.addWidget(self.proxy_switch)
            overflow = button("", "more", variant="quiet", tooltip="Runner actions")
            menu = QMenu(overflow)
            for title, glyph, handler, enabled in (
                ("Reinstall VISE", "refresh", lambda: w.update_active(force=True), bool(state.version)),
                ("Release notes", "logs", w.show_release_notes, bool(release)),
                ("Uninstall VISE…", "trash", w.uninstall_active, bool(state.version or state.enabled)),
                ("Remove custom runner", "close", w.remove_custom_runner, install.is_custom),
            ):
                action = menu.addAction(icon(glyph), title)
                action.setEnabled(enabled)
                action.triggered.connect(lambda checked=False, fn=handler: fn())
            overflow.setMenu(menu)
            actions.addWidget(overflow)
            self.hero_layout.addSpacing(4)
            self.hero_layout.addLayout(actions)
        clear_layout(self.runner_rows)
        self.runner_pills = {}
        for install in w.installs:
            frame, layout = card(padding=8)
            selected = install is w.active_runner
            choose = button(install.label, "overview", lambda i=install: w.select_runner(i.id), "quiet")
            choose.setStyleSheet("text-align: left; font-weight: 600;" + ("color: #F0F3FA;" if selected else ""))
            status, tone = w.runner_status(install)
            pill = StatusPill(status, tone)
            self.runner_pills[install.id] = pill
            quick_update = w.needs_update(install)
            line = row(choose, None, pill,
                       button("", "download" if quick_update else "play",
                              lambda i=install, update=quick_update: w.update_runners([i]) if update else w.launch_runner(i),
                              "quiet", "Update VISE" if quick_update else "Launch runner"))
            layout.addLayout(line)
            self.runner_rows.addWidget(frame)
        count = sum(w.needs_update(i) for i in w.installs)
        self.update_all_button.setText(f"Update all ({count})")
        self.update_all_button.setVisible(count > 1)
        clear_layout(self.release_layout)
        if release:
            self.release_layout.addLayout(row(label(f"What’s new in VISE {release.version}", "heading"), None,
                                              button("Release notes", "external", w.show_release_notes, "quiet")))
            highlights = release_highlights(release.notes)
            self.release_layout.addWidget(label("  ·  ".join(highlights[:2])[:240] or "A new VISE release is available. Read the full release notes for details.", "muted", True))
        else:
            self.release_layout.addWidget(label("Stay in sync", "heading"))
            self.release_layout.addWidget(label("Check for updates to see the latest VISE release for all your runners.", "muted", True))

    def refresh_status(self):
        if self.window.active_runner:
            self.hero_status.set_status(*self.window.runner_status(self.window.active_runner))
        for install in self.window.installs:
            if install.id in self.runner_pills:
                self.runner_pills[install.id].set_status(*self.window.runner_status(install))
