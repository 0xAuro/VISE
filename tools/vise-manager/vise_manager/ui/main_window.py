"""Main window shell: sidebar navigation, stacked pages, shortcuts and status bar."""

from __future__ import annotations

from PyQt5.QtCore import QByteArray, Qt
from PyQt5.QtGui import QIcon, QKeySequence
from PyQt5.QtWidgets import (
    QApplication,
    QButtonGroup,
    QFrame,
    QHBoxLayout,
    QMainWindow,
    QShortcut,
    QStackedWidget,
    QVBoxLayout,
    QWidget,
)

from ..models import APP_NAME, APP_VERSION
from ..settings import ManagerSettings, load_settings, save_settings
from . import theme
from .config_page import ConfigPage
from .logs_page import LogsPage
from .runners_page import RunnersPage
from .widgets import NavButton, StatusBar, ToggleSwitch, make_button, make_label
from .workers import friendly_error

PAGE_TITLES = ("Runners & Updates", "Config & Presets", "Logs & Reports")
_NAV_ITEMS = (
    ("Runners & Updates", "Ctrl+1"),
    ("Config & Presets", "Ctrl+2"),
    ("Logs & Reports", "Ctrl+3"),
)


class MainWindow(QMainWindow):
    """VISE Manager main window.

    Owns the sidebar navigation, the three pages and the bottom status/toast bar.
    Construction performs local runner detection only - never network access and never
    a modal dialog - so it is safe for ``--self-test`` and offscreen tests.
    """

    def __init__(
        self,
        *,
        settings: ManagerSettings | None = None,
        persist_settings: bool = True,
        preselect_runner: str | None = None,
        auto_check_on_start: bool = False,
        parent: QWidget | None = None,
    ) -> None:
        super().__init__(parent)
        self._persist_settings = bool(persist_settings)
        self.settings = settings if settings is not None else load_settings()
        theme_name = theme.normalize_theme(self.settings.theme)
        self.settings.theme = theme_name
        app = QApplication.instance()
        if app is not None:
            theme.apply_theme(app, theme_name)

        self._preselect_runner = preselect_runner or (self.settings.last_runner or None)
        self._preselect_applied = False
        self._shortcuts: list[QShortcut] = []
        self._runners: list = []
        self.last_status_message = ""
        self._status_seq = 0
        self._closed = False

        self.setWindowTitle(APP_NAME)
        icon_path = theme.app_icon_path()
        if icon_path.is_file():
            self.setWindowIcon(QIcon(str(icon_path)))
        self.setMinimumSize(1120, 720)
        self.resize(1280, 820)

        self._build_ui()
        self._restore_geometry()
        self._wire_shortcuts()

        self.runners_page.runners_changed.connect(self._on_runners_changed)
        for page in (self.runners_page, self.config_page, self.logs_page):
            page.notify.connect(self.show_status)

        self.show_page(0)
        self.runners_page.refresh()
        if auto_check_on_start and self.settings.auto_check_updates:
            self.runners_page.schedule_startup_update_check()

    # ------------------------------------------------------------------ build

    def _build_ui(self) -> None:
        central = QWidget()
        central.setObjectName("AppRoot")
        root = QHBoxLayout(central)
        root.setContentsMargins(0, 0, 0, 0)
        root.setSpacing(0)

        root.addWidget(self._build_sidebar())

        right = QVBoxLayout()
        right.setContentsMargins(0, 0, 0, 0)
        right.setSpacing(0)
        self.pages = QStackedWidget()
        self.pages.setObjectName("PageStack")
        self.runners_page = RunnersPage(
            self.settings,
            persist_settings=self._persist_settings,
            preselect_runner=self._preselect_runner,
        )
        self.config_page = ConfigPage(self.settings, persist_settings=self._persist_settings)
        self.logs_page = LogsPage(self.settings, persist_settings=self._persist_settings)
        self.pages.addWidget(self.runners_page)
        self.pages.addWidget(self.config_page)
        self.pages.addWidget(self.logs_page)
        right.addWidget(self.pages, 1)

        self.status_bar = StatusBar()
        right.addWidget(self.status_bar)
        root.addLayout(right, 1)
        self.setCentralWidget(central)

    def _build_sidebar(self) -> QFrame:
        sidebar = QFrame()
        sidebar.setObjectName("Sidebar")
        sidebar.setFixedWidth(252)
        layout = QVBoxLayout(sidebar)
        layout.setContentsMargins(16, 20, 16, 14)
        layout.setSpacing(8)

        brand_row = QHBoxLayout()
        brand_row.setSpacing(8)
        brand_row.addWidget(make_label("VISE", "brand"))
        brand_row.addWidget(make_label("MANAGER", "brandAccent"), 0, Qt.AlignBottom)
        brand_row.addStretch(1)
        layout.addLayout(brand_row)
        layout.addWidget(make_label("GTA VI 1.0.2.1 companion", "caption"))

        accent_line = QFrame()
        accent_line.setProperty("role", "accentLine")
        accent_line.setFixedHeight(2)
        layout.addSpacing(8)
        layout.addWidget(accent_line)
        layout.addSpacing(14)

        self.nav_buttons: list[NavButton] = []
        self.nav_group = QButtonGroup(self)
        self.nav_group.setExclusive(True)
        nav_layout = QVBoxLayout()
        nav_layout.setSpacing(6)
        for index, (title, hint) in enumerate(_NAV_ITEMS):
            button = NavButton(title, hint)
            button.clicked.connect(lambda _checked=False, i=index: self.show_page(i))
            self.nav_group.addButton(button, index)
            self.nav_buttons.append(button)
            nav_layout.addWidget(button)
        layout.addLayout(nav_layout)

        layout.addStretch(1)

        divider = QFrame()
        divider.setProperty("role", "divider")
        divider.setFixedHeight(1)
        layout.addWidget(divider)
        layout.addSpacing(6)

        self.auto_update_btn = make_button(
            f"Auto-check updates · {'ON' if self.settings.auto_check_updates else 'OFF'}",
            variant="ghost",
            tooltip="Automatically check GitHub for VISE and VISE Manager updates on startup",
            object_name="AutoUpdateButton",
        )
        self.auto_update_btn.clicked.connect(self._on_auto_update_toggled)
        layout.addWidget(self.auto_update_btn)

        self.theme_btn = make_button(
            f"Theme · {theme.theme_label(self.settings.theme)}",
            variant="ghost",
            tooltip="Switch between Vice Dusk and Midnight",
            object_name="ThemeButton",
        )
        self.theme_btn.clicked.connect(self._on_theme_toggled)
        layout.addWidget(self.theme_btn)

        version_row = QHBoxLayout()
        version_row.setSpacing(6)
        version_row.addWidget(make_label(f"v{APP_VERSION}", "caption"))
        version_row.addStretch(1)
        version_row.addWidget(make_label("VISE Manager", "caption"))
        layout.addLayout(version_row)

        shortcuts = make_label(
            "Ctrl+1 · Ctrl+2 · Ctrl+3  Switch page\nF5  Refresh current page\nCtrl+Q  Quit",
            "caption",
        )
        layout.addWidget(shortcuts)
        return sidebar

    def _wire_shortcuts(self) -> None:
        for index in range(3):
            shortcut = QShortcut(QKeySequence(f"Ctrl+{index + 1}"), self)
            shortcut.setContext(Qt.ApplicationShortcut)
            shortcut.activated.connect(lambda i=index: self.show_page(i))
            self._shortcuts.append(shortcut)
        refresh_shortcut = QShortcut(QKeySequence("F5"), self)
        refresh_shortcut.setContext(Qt.ApplicationShortcut)
        refresh_shortcut.activated.connect(self.refresh_current_page)
        self._shortcuts.append(refresh_shortcut)
        quit_shortcut = QShortcut(QKeySequence("Ctrl+Q"), self)
        quit_shortcut.setContext(Qt.ApplicationShortcut)
        quit_shortcut.activated.connect(self.close)
        self._shortcuts.append(quit_shortcut)

    def _restore_geometry(self) -> None:
        raw = self.settings.window_geometry
        if not raw:
            return
        try:
            data = QByteArray.fromBase64(raw.encode("ascii"))
            if not data.isEmpty():
                self.restoreGeometry(data)
        except Exception:  # noqa: BLE001 - corrupt geometry must never block startup
            return

    # ------------------------------------------------------------------ navigation

    def show_page(self, index: int) -> None:
        """Show page ``index`` (0 = Runners, 1 = Config, 2 = Logs)."""
        try:
            index = int(index)
        except (TypeError, ValueError):
            return
        if index < 0 or index >= self.pages.count():
            return
        self.pages.setCurrentIndex(index)
        if 0 <= index < len(self.nav_buttons):
            self.nav_buttons[index].setChecked(True)

    def current_page_index(self) -> int:
        """Index of the visible page."""
        return self.pages.currentIndex()

    def refresh_current_page(self) -> None:
        """Refresh the active page (F5)."""
        index = self.current_page_index()
        before = self._status_seq
        try:
            if index == 0:
                self.runners_page.refresh()
            elif index == 1:
                self.config_page.refresh()
            elif index == 2:
                self.logs_page.refresh()
        except Exception as exc:  # noqa: BLE001 - never crash on refresh
            self.show_status(f"Refresh failed: {friendly_error(exc)}", "error")
            return
        # Keep any error/message the page itself emitted during refresh.
        if self._status_seq == before:
            title = PAGE_TITLES[index] if 0 <= index < len(PAGE_TITLES) else "Page"
            self.show_status(f"{title} refreshed.", "info")

    def _on_runners_changed(self, installs: list) -> None:
        self._runners = list(installs)
        preferred = None
        if not self._preselect_applied:
            preferred = self._preselect_runner
            self._preselect_applied = True
        self.config_page.set_runners(self._runners, preferred=preferred)
        self.logs_page.set_runners(self._runners, preferred=preferred)

    def selected_runner(self):
        """Runner install currently selected on the Runners & Updates page."""
        return self.runners_page.selected_install()

    # ------------------------------------------------------------------ status

    def show_status(self, message: str, tone: str = "info") -> None:
        """Show a toast/status message in the bottom bar."""
        self._status_seq += 1
        self.last_status_message = str(message)
        self.status_bar.set_message(str(message), tone)

    # ------------------------------------------------------------------ theme

    def _on_auto_update_toggled(self) -> None:
        self.settings.auto_check_updates = not bool(self.settings.auto_check_updates)
        state = "ON" if self.settings.auto_check_updates else "OFF"
        self.auto_update_btn.setText(f"Auto-check updates · {state}")
        if self._persist_settings:
            try:
                save_settings(self.settings)
            except OSError:
                pass
        self.show_status(f"Startup auto-update check turned {state}.", "info")

    def _on_theme_toggled(self) -> None:
        new_theme = "midnight" if theme.current_theme() == "vice-dusk" else "vice-dusk"
        theme.apply_theme(QApplication.instance(), new_theme)
        self.settings.theme = new_theme
        self.theme_btn.setText(f"Theme · {theme.theme_label(new_theme)}")
        for switch in self.findChildren(ToggleSwitch):
            switch.update()
        self.show_status(f"Theme switched to {theme.theme_label(new_theme)}.", "info")

    # ------------------------------------------------------------------ teardown

    def closeEvent(self, event) -> None:  # noqa: N802 - Qt override
        if not self._closed:
            self._closed = True
            for page in (self.runners_page, self.config_page, self.logs_page):
                try:
                    page.shutdown()
                except Exception:  # noqa: BLE001 - never block closing
                    pass
            try:
                self.status_bar.stop()
            except Exception:  # noqa: BLE001
                pass
            if self._persist_settings:
                try:
                    selected_dir = self.runners_page.selected_runner_dir()
                    if selected_dir is not None:
                        self.settings.last_runner = str(selected_dir)
                    self.settings.theme = theme.current_theme()
                    self.settings.window_geometry = bytes(self.saveGeometry().toBase64()).decode("ascii")
                    save_settings(self.settings)
                except Exception:  # noqa: BLE001 - saving settings must never block exit
                    pass
        super().closeEvent(event)
