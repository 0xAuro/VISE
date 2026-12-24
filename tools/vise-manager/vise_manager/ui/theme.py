"""Vice Dusk visual language: colour tokens, Qt palette, QSS and typography.

Colours are derived from the VISE developer portal (``site/styles.css``) and the
VISE Manager contract: background ``#1d202e``, layered dark-glass panels, the
``#f08a4b`` -> ``#ff6b9d`` accent duo, ``#f5f2f8`` text, ``#a6a0b5`` muted text and
status colours red/yellow/green/blue.
"""

from __future__ import annotations

import string
import sys
from pathlib import Path
from typing import Any, Mapping

from PyQt5.QtCore import Qt
from PyQt5.QtGui import QColor, QFont, QPalette
from PyQt5.QtWidgets import QApplication, QWidget

FONT_SANS = '"Outfit", "Segoe UI Variable Text", "Segoe UI", "Arial"'
FONT_DISPLAY = '"Oswald", "Segoe UI Variable Display", "Segoe UI", "Arial"'
FONT_MONO = '"Cascadia Mono", "Consolas", "JetBrains Mono", "Courier New"'
FONT_STACK_SANS = ["Outfit", "Segoe UI Variable Text", "Segoe UI", "Arial"]
FONT_STACK_DISPLAY = ["Oswald", "Segoe UI Variable Display", "Segoe UI", "Arial"]
FONT_STACK_MONO = ["Cascadia Mono", "Consolas", "JetBrains Mono", "Courier New"]

VICE_DUSK: dict[str, str] = {
    "name": "Vice Dusk",
    "bg": "#1d202e",
    "bg_deep": "#151823",
    "sidebar": "#181b28",
    "panel": "#242838",
    "panel_alt": "#2a2e42",
    "panel_hover": "#31364e",
    "input": "#1a1d2b",
    "border": "#2f3348",
    "border_strong": "#3e435c",
    "text": "#f5f2f8",
    "muted": "#a6a0b5",
    "muted_dim": "#797589",
    "accent": "#f08a4b",
    "accent_2": "#ff6b9d",
    "accent_text": "#ffa6c0",
    "accent_soft": "#3a2c38",
    "accent_soft_border": "#6a4351",
    "accent_grad": "qlineargradient(x1:0, y1:0, x2:1, y2:0, stop:0 #f08a4b, stop:1 #ff6b9d)",
    "accent_grad_hover": "qlineargradient(x1:0, y1:0, x2:1, y2:0, stop:0 #ff9a5e, stop:1 #ff82ad)",
    "accent_grad_soft": "qlineargradient(x1:0, y1:0, x2:1, y2:0, stop:0 #332a3a, stop:1 #3d2a3c)",
    "toggle_off": "#343a52",
    "red": "#f47067",
    "red_bg": "#3a2930",
    "red_border": "#6b3b40",
    "yellow": "#daaa3f",
    "yellow_bg": "#3a3226",
    "yellow_border": "#645338",
    "green": "#6bc46d",
    "green_bg": "#26382f",
    "green_border": "#3f6348",
    "blue": "#539bf5",
    "blue_bg": "#233249",
    "blue_border": "#37587f",
    "violet": "#b083f0",
    "violet_bg": "#322a44",
    "violet_border": "#57447a",
    "teal": "#4cb0a6",
    "scrollbar": "#3a3f55",
    "scrollbar_hover": "#4e5472",
    "selection": "#3a2f3b",
}

MIDNIGHT: dict[str, str] = {
    **VICE_DUSK,
    "name": "Midnight",
    "bg": "#11162a",
    "bg_deep": "#0b0f1e",
    "sidebar": "#0e1324",
    "panel": "#182036",
    "panel_alt": "#1e2740",
    "panel_hover": "#27324f",
    "input": "#121828",
    "border": "#26314c",
    "border_strong": "#36446a",
    "accent": "#75e2d6",
    "accent_2": "#6cb6ff",
    "accent_text": "#9af0e6",
    "accent_soft": "#19333f",
    "accent_soft_border": "#2d5f6f",
    "accent_grad": "qlineargradient(x1:0, y1:0, x2:1, y2:0, stop:0 #75e2d6, stop:1 #6cb6ff)",
    "accent_grad_hover": "qlineargradient(x1:0, y1:0, x2:1, y2:0, stop:0 #8ff0e6, stop:1 #84c6ff)",
    "accent_grad_soft": "qlineargradient(x1:0, y1:0, x2:1, y2:0, stop:0 #16303d, stop:1 #1a2b46)",
    "toggle_off": "#2a3654",
    "scrollbar": "#2c3a5c",
    "scrollbar_hover": "#3f5079",
    "selection": "#1d3345",
}

THEMES: dict[str, dict[str, str]] = {"vice-dusk": VICE_DUSK, "midnight": MIDNIGHT}

_active_theme: str = "vice-dusk"


def normalize_theme(name: str | None) -> str:
    """Return a known theme key, falling back to ``vice-dusk``."""
    value = (name or "").strip().lower()
    return value if value in THEMES else "vice-dusk"


def current_theme() -> str:
    """Return the active theme key."""
    return _active_theme


def theme_label(name: str | None = None) -> str:
    """Human-readable label for a theme key (or the active theme)."""
    key = normalize_theme(name if name is not None else _active_theme)
    return THEMES[key]["name"]


def tokens(name: str | None = None) -> dict[str, str]:
    """Return a copy of the colour tokens for ``name`` (or the active theme)."""
    key = normalize_theme(name if name is not None else _active_theme)
    return dict(THEMES[key])


def active_tokens() -> dict[str, str]:
    """Return the colour tokens of the currently applied theme."""
    return THEMES[_active_theme]


def build_palette(toks: Mapping[str, str]) -> QPalette:
    """Create a dark ``QPalette`` matching ``toks``."""
    palette = QPalette()
    palette.setColor(QPalette.Window, QColor(toks["bg"]))
    palette.setColor(QPalette.WindowText, QColor(toks["text"]))
    palette.setColor(QPalette.Base, QColor(toks["input"]))
    palette.setColor(QPalette.AlternateBase, QColor(toks["panel_alt"]))
    palette.setColor(QPalette.ToolTipBase, QColor(toks["panel_alt"]))
    palette.setColor(QPalette.ToolTipText, QColor(toks["text"]))
    palette.setColor(QPalette.Text, QColor(toks["text"]))
    palette.setColor(QPalette.Button, QColor(toks["panel_alt"]))
    palette.setColor(QPalette.ButtonText, QColor(toks["text"]))
    palette.setColor(QPalette.BrightText, QColor("#ffffff"))
    palette.setColor(QPalette.Link, QColor(toks["accent"]))
    palette.setColor(QPalette.Highlight, QColor(toks["accent"]))
    palette.setColor(QPalette.HighlightedText, QColor("#1d1826"))
    palette.setColor(QPalette.Disabled, QPalette.Text, QColor(toks["muted_dim"]))
    palette.setColor(QPalette.Disabled, QPalette.ButtonText, QColor(toks["muted_dim"]))
    palette.setColor(QPalette.Disabled, QPalette.WindowText, QColor(toks["muted_dim"]))
    if hasattr(QPalette, "PlaceholderText"):
        palette.setColor(QPalette.PlaceholderText, QColor(toks["muted_dim"]))
    return palette


_QSS_TEMPLATE = string.Template(
    """
/* ---------- Base ---------- */
* {
    font-family: $font_sans;
    font-size: 13px;
    color: $text;
}
QWidget {
    background: transparent;
}
QMainWindow, QDialog, QWidget#AppRoot {
    background: $bg;
}
QLabel {
    background: transparent;
    border: none;
}
QLabel[role="brand"] {
    font-family: $font_display;
    font-size: 28px;
    font-weight: bold;
    letter-spacing: 4px;
    color: $text;
}
QLabel[role="brandAccent"] {
    font-family: $font_display;
    font-size: 13px;
    font-weight: bold;
    letter-spacing: 5px;
    color: $accent;
    padding-bottom: 4px;
}
QLabel[role="h1"] {
    font-family: $font_display;
    font-size: 25px;
    font-weight: bold;
    letter-spacing: 1px;
    color: $text;
}
QLabel[role="h2"] {
    font-family: $font_display;
    font-size: 17px;
    font-weight: bold;
    letter-spacing: 0.6px;
    color: $text;
}
QLabel[role="h3"] {
    font-size: 14px;
    font-weight: bold;
    color: $text;
}
QLabel[role="subtitle"] {
    font-size: 13px;
    color: $muted;
}
QLabel[role="muted"] {
    color: $muted;
}
QLabel[role="caption"] {
    font-size: 11px;
    color: $muted;
}
QLabel[role="mono"] {
    font-family: $font_mono;
    font-size: 12px;
    color: $muted;
}
QLabel[role="monoStrong"] {
    font-family: $font_mono;
    font-size: 12px;
    color: $text;
}
QLabel[role="error"] {
    color: $red;
    font-size: 12px;
}
QLabel[role="success"] {
    color: $green;
    font-size: 12px;
}
QLabel[role="warning"] {
    color: $yellow;
    font-size: 12px;
}
QLabel[role="accent"] {
    color: $accent_text;
}
QLabel[role="metaLabel"] {
    font-size: 10px;
    font-weight: bold;
    letter-spacing: 1px;
    color: $muted_dim;
}
QLabel[role="metaValue"] {
    font-family: $font_mono;
    font-size: 12px;
    color: $text;
}
QLabel[role="errorBanner"] {
    color: $red;
    background: $red_bg;
    border: 1px solid $red_border;
    border-radius: 8px;
    padding: 8px 12px;
    font-size: 12px;
}
QLabel[role="warningBanner"] {
    color: $yellow;
    background: $yellow_bg;
    border: 1px solid $yellow_border;
    border-radius: 8px;
    padding: 8px 12px;
    font-size: 12px;
}
QLabel[role="pill"] {
    border-radius: 10px;
    padding: 2px 10px;
    font-size: 10px;
    font-weight: bold;
    background: $panel_alt;
    color: $muted;
    border: 1px solid $border;
}
QLabel[role="pill"][tone="ok"] {
    color: $green;
    background: $green_bg;
    border: 1px solid $green_border;
}
QLabel[role="pill"][tone="warn"] {
    color: $yellow;
    background: $yellow_bg;
    border: 1px solid $yellow_border;
}
QLabel[role="pill"][tone="error"] {
    color: $red;
    background: $red_bg;
    border: 1px solid $red_border;
}
QLabel[role="pill"][tone="info"] {
    color: $blue;
    background: $blue_bg;
    border: 1px solid $blue_border;
}
QLabel[role="pill"][tone="accent"] {
    color: $accent_text;
    background: $accent_soft;
    border: 1px solid $accent_soft_border;
}
QLabel[role="pill"][tone="violet"] {
    color: $violet;
    background: $violet_bg;
    border: 1px solid $violet_border;
}

/* ---------- Frames / cards ---------- */
QFrame[role="card"] {
    background: $panel;
    border: 1px solid $border;
    border-radius: 10px;
}
QFrame[role="card"][selected="true"] {
    background: $panel_alt;
    border: 1px solid $accent;
}
QFrame[role="card"]:focus {
    border: 1px solid $accent_2;
}
QFrame[role="cardFlat"] {
    background: $panel_alt;
    border: 1px solid $border;
    border-radius: 8px;
}
QFrame[role="metaBox"] {
    background: $input;
    border: 1px solid $border;
    border-radius: 8px;
}
QFrame[role="row"] {
    background: $input;
    border: 1px solid $border;
    border-radius: 8px;
}
QFrame[role="divider"] {
    background: $border;
    border: none;
    min-height: 1px;
    max-height: 1px;
}
QFrame[role="accentLine"] {
    background: $accent_grad;
    border: none;
    min-height: 2px;
    max-height: 2px;
    border-radius: 1px;
}
QFrame#Sidebar {
    background: $sidebar;
    border-right: 1px solid $border;
}
QFrame#Sidebar QLabel[role="brand"],
QFrame#Sidebar QLabel[role="brandAccent"],
QFrame#Sidebar QLabel[role="caption"] {
    background: transparent;
}

/* ---------- Navigation ---------- */
QPushButton[role="nav"] {
    background: transparent;
    border: 1px solid transparent;
    border-left: 3px solid transparent;
    border-radius: 8px;
    text-align: left;
    padding: 11px 64px 11px 14px;
    font-size: 13px;
    font-weight: bold;
    color: $muted;
}
QPushButton[role="nav"]:hover {
    background: $panel;
    color: $text;
}
QPushButton[role="nav"]:checked {
    background: $accent_grad_soft;
    color: $text;
    border: 1px solid $accent_soft_border;
    border-left: 3px solid $accent;
}
QPushButton[role="nav"]:focus {
    border: 1px solid $accent_2;
    border-left: 3px solid $accent;
}

/* ---------- Buttons ---------- */
QPushButton {
    background: $panel_alt;
    border: 1px solid $border_strong;
    border-radius: 8px;
    padding: 7px 14px;
    color: $text;
    font-weight: bold;
    min-height: 16px;
}
QPushButton:hover {
    background: $panel_hover;
    border: 1px solid $muted_dim;
}
QPushButton:pressed {
    background: $panel;
}
QPushButton:focus {
    border: 1px solid $accent_2;
}
QPushButton:disabled {
    color: $muted_dim;
    background: $panel;
    border: 1px solid $border;
}
QPushButton[variant="primary"] {
    color: #1d1826;
    background: $accent_grad;
    border: 1px solid $accent_2;
}
QPushButton[variant="primary"]:hover {
    background: $accent_grad_hover;
    border: 1px solid #ffd0dc;
}
QPushButton[variant="primary"]:pressed {
    background: $accent;
}
QPushButton[variant="primary"]:focus {
    border: 2px solid #ffffff;
}
QPushButton[variant="primary"]:disabled {
    color: $muted_dim;
    background: $panel;
    border: 1px solid $border;
}
QPushButton[variant="ghost"] {
    background: transparent;
    border: 1px solid $border;
    color: $muted;
}
QPushButton[variant="ghost"]:hover {
    background: $panel;
    color: $text;
    border: 1px solid $border_strong;
}
QPushButton[variant="danger"] {
    background: $red_bg;
    border: 1px solid $red_border;
    color: $red;
}
QPushButton[variant="pill"] {
    background: transparent;
    border: 1px solid $border;
    border-radius: 12px;
    padding: 4px 12px;
    font-size: 11px;
    font-weight: bold;
    color: $muted;
    min-height: 12px;
}
QPushButton[variant="pill"]:hover {
    background: $panel_alt;
    color: $text;
    border: 1px solid $border_strong;
}
QPushButton[variant="pill"]:checked {
    background: $accent_soft;
    border: 1px solid $accent;
    color: $text;
}
QPushButton[variant="pill"]:focus {
    border: 1px solid $accent_2;
}
QPushButton[variant="pill"][level="ERROR"]:checked {
    color: $red;
    border: 1px solid $red;
    background: $red_bg;
}
QPushButton[variant="pill"][level="WARN"]:checked {
    color: $yellow;
    border: 1px solid $yellow;
    background: $yellow_bg;
}
QPushButton[variant="pill"][level="INFO"]:checked {
    color: $blue;
    border: 1px solid $blue;
    background: $blue_bg;
}
QPushButton[variant="pill"][level="DEBUG"]:checked {
    color: $violet;
    border: 1px solid $violet;
    background: $violet_bg;
}
QPushButton[variant="pill"][level="TRACE"]:checked {
    color: $muted;
    border: 1px solid $muted_dim;
    background: $panel_alt;
}
QPushButton[variant="pill"][level="OTHER"]:checked {
    color: $muted;
    border: 1px solid $muted_dim;
    background: $panel_alt;
}
QPushButton[variant="pill"][tone="warn"]:checked {
    color: $yellow;
    border: 1px solid $yellow;
    background: $yellow_bg;
}

/* ---------- Inputs ---------- */
QLineEdit, QComboBox, QSpinBox {
    background: $input;
    border: 1px solid $border;
    border-radius: 8px;
    padding: 7px 10px;
    color: $text;
    selection-background-color: $accent;
    selection-color: #1a1522;
}
QLineEdit:hover, QComboBox:hover {
    border: 1px solid $border_strong;
}
QLineEdit:focus, QComboBox:focus {
    border: 1px solid $accent;
    background: $bg_deep;
}
QLineEdit:disabled, QComboBox:disabled {
    color: $muted_dim;
    background: $panel;
    border: 1px solid $border;
}
QLineEdit[role="mono"] {
    font-family: $font_mono;
    font-size: 12px;
}
QComboBox {
    padding-right: 30px;
}
QComboBox::drop-down {
    border: none;
    width: 26px;
}
QComboBox::down-arrow {
    image: none;
    width: 0px;
    height: 0px;
}
QComboBox QAbstractItemView {
    background: $panel_alt;
    border: 1px solid $border_strong;
    border-radius: 6px;
    color: $text;
    selection-background-color: $accent_soft;
    selection-color: $text;
    outline: 0;
    padding: 4px;
}

QPlainTextEdit, QTextEdit {
    background: $bg_deep;
    color: $text;
    border: 1px solid $border;
    border-radius: 8px;
    padding: 8px;
    selection-background-color: $accent;
    selection-color: #1a1522;
    font-family: $font_mono;
    font-size: 12px;
}
QPlainTextEdit[role="log"] {
    background: $bg_deep;
    border: 1px solid $border;
    border-radius: 8px;
    padding: 10px;
    font-size: 12px;
}
QPlainTextEdit[role="code"] {
    background: $bg_deep;
    border: 1px solid $border;
    border-radius: 8px;
    padding: 10px;
    font-size: 12px;
}

/* ---------- Tables ---------- */
QTableWidget, QTableView {
    background: $panel;
    alternate-background-color: $panel_alt;
    border: 1px solid $border;
    border-radius: 8px;
    gridline-color: $border;
    color: $text;
    selection-background-color: $accent_soft;
    selection-color: $text;
    outline: 0;
}
QTableWidget::item, QTableView::item {
    padding: 6px 8px;
    border: none;
}
QTableWidget::item:selected, QTableView::item:selected {
    background: $accent_soft;
    color: $text;
}
QHeaderView::section {
    background: $sidebar;
    color: $muted;
    border: none;
    border-bottom: 1px solid $border;
    padding: 8px 10px;
    font-size: 11px;
    font-weight: bold;
    letter-spacing: 1px;
}
QTableCornerButton::section {
    background: $sidebar;
    border: none;
    border-bottom: 1px solid $border;
}

/* ---------- Tabs ---------- */
QTabWidget::pane {
    border: 1px solid $border;
    border-radius: 10px;
    background: $panel;
    top: -1px;
}
QTabBar {
    background: transparent;
}
QTabBar::tab {
    background: transparent;
    color: $muted;
    border: 1px solid transparent;
    border-radius: 8px;
    padding: 8px 16px;
    margin-right: 6px;
    margin-bottom: 8px;
    font-weight: bold;
    font-size: 12px;
}
QTabBar::tab:hover {
    background: $panel;
    color: $text;
}
QTabBar::tab:selected {
    background: $accent_soft;
    color: $text;
    border: 1px solid $accent_soft_border;
}
QTabBar::tab:focus {
    border: 1px solid $accent_2;
}

/* ---------- Lists / Scroll areas ---------- */
QListWidget, QListView {
    background: $input;
    border: 1px solid $border;
    border-radius: 8px;
    color: $text;
    outline: 0;
}
QScrollArea {
    background: transparent;
    border: none;
}
QSplitter::handle {
    background: transparent;
    width: 10px;
    height: 10px;
}

/* ---------- Scrollbars ---------- */
QScrollBar:vertical {
    background: transparent;
    width: 10px;
    margin: 2px;
}
QScrollBar::handle:vertical {
    background: $scrollbar;
    min-height: 28px;
    border-radius: 4px;
}
QScrollBar::handle:vertical:hover {
    background: $scrollbar_hover;
}
QScrollBar::add-line:vertical, QScrollBar::sub-line:vertical {
    height: 0px;
}
QScrollBar::add-page:vertical, QScrollBar::sub-page:vertical {
    background: transparent;
}
QScrollBar:horizontal {
    background: transparent;
    height: 10px;
    margin: 2px;
}
QScrollBar::handle:horizontal {
    background: $scrollbar;
    min-width: 28px;
    border-radius: 4px;
}
QScrollBar::handle:horizontal:hover {
    background: $scrollbar_hover;
}
QScrollBar::add-line:horizontal, QScrollBar::sub-line:horizontal {
    width: 0px;
}
QScrollBar::add-page:horizontal, QScrollBar::sub-page:horizontal {
    background: transparent;
}

/* ---------- Misc controls ---------- */
QCheckBox {
    spacing: 8px;
    color: $text;
    background: transparent;
}
QCheckBox::indicator {
    width: 15px;
    height: 15px;
    border-radius: 4px;
    border: 1px solid $border_strong;
    background: $input;
}
QCheckBox::indicator:hover {
    border: 1px solid $accent;
}
QCheckBox::indicator:checked {
    background: $accent;
    border: 1px solid $accent_2;
}
QProgressBar {
    background: $input;
    border: 1px solid $border;
    border-radius: 4px;
    height: 6px;
    text-align: center;
    color: transparent;
}
QProgressBar::chunk {
    background: $accent_grad;
    border-radius: 3px;
}
QToolTip {
    background: $panel_alt;
    color: $text;
    border: 1px solid $border_strong;
    border-radius: 6px;
    padding: 5px 8px;
    font-size: 12px;
}
QMenu {
    background: $panel_alt;
    color: $text;
    border: 1px solid $border_strong;
    padding: 4px;
}
QMenu::item {
    padding: 6px 18px;
    border-radius: 4px;
}
QMenu::item:selected {
    background: $accent_soft;
}
QMenu::separator {
    height: 1px;
    background: $border;
    margin: 4px 8px;
}
QMessageBox {
    background: $bg;
}
QMessageBox QLabel {
    color: $text;
}

/* ---------- Status bar ---------- */
QWidget#StatusBar {
    background: $sidebar;
    border-top: 1px solid $border;
}
QLabel#StatusDot {
    font-size: 12px;
    color: $muted;
    padding: 0px 2px;
}
QLabel#StatusDot[tone="info"] { color: $blue; }
QLabel#StatusDot[tone="success"] { color: $green; }
QLabel#StatusDot[tone="error"] { color: $red; }
QLabel#StatusDot[tone="warning"] { color: $yellow; }
QLabel#StatusDot[tone="muted"] { color: $muted_dim; }
QLabel#StatusText {
    color: $text;
    font-size: 12px;
}
QLabel#StatusHint {
    color: $muted_dim;
    font-size: 11px;
}
"""
)


def build_stylesheet(theme: str | None = None) -> str:
    """Return the complete application QSS for ``theme`` (defaults to the active theme)."""
    toks = tokens(theme)
    values: dict[str, Any] = dict(toks)
    values.update(
        {
            "font_sans": FONT_SANS,
            "font_display": FONT_DISPLAY,
            "font_mono": FONT_MONO,
        }
    )
    return _QSS_TEMPLATE.safe_substitute(values)


def make_font(kind: str = "sans", size: float | None = None, *, bold: bool = False) -> QFont:
    """Create a font from the Vice Dusk stacks (``sans`` | ``display`` | ``mono``)."""
    stacks = {"sans": FONT_STACK_SANS, "display": FONT_STACK_DISPLAY, "mono": FONT_STACK_MONO}
    families = stacks.get(kind, FONT_STACK_SANS)
    font = QFont(families[0])
    if hasattr(font, "setFamilies"):
        font.setFamilies(families)
    if size is not None:
        font.setPointSizeF(size)
    if bold:
        font.setBold(True)
    return font


def apply_theme(app: QApplication | None, theme: str | None = None) -> str:
    """Apply the Vice Dusk (or Midnight) palette + QSS to ``app`` and return the theme key."""
    global _active_theme
    key = normalize_theme(theme if theme is not None else _active_theme)
    _active_theme = key
    toks = THEMES[key]
    if app is not None:
        app.setStyle("Fusion")
        app.setPalette(build_palette(toks))
        app.setStyleSheet(build_stylesheet(key))
    return key


def resource_path(*parts: str) -> Path:
    """Resolve a bundled resource path both from source and from a PyInstaller build."""
    candidates: list[Path] = []
    source_root = Path(__file__).resolve().parent.parent.parent
    candidates.append(source_root.joinpath(*parts))
    meipass = getattr(sys, "_MEIPASS", None)
    if meipass:
        base = Path(meipass)
        candidates.append(base.joinpath(*parts))
        candidates.append(base.joinpath("vise_manager", *parts))
    for candidate in candidates:
        if candidate.exists():
            return candidate
    return candidates[0]


def app_icon_path() -> Path:
    """Path to the bundled multi-size application icon."""
    return resource_path("assets", "vise-manager.ico")


def apply_dark_title_bar(window: QWidget) -> bool:
    """Best-effort Windows 10/11 dark title bar via ``DwmSetWindowAttribute`` (attr 20).

    Returns ``True`` when the DWM call reported success. Never raises.
    """
    if sys.platform != "win32":
        return False
    try:
        import ctypes
        from ctypes import wintypes

        hwnd = wintypes.HWND(int(window.winId()))
        value = ctypes.c_int(1)
        size = ctypes.sizeof(value)
        dwmapi = ctypes.windll.dwmapi
        for attribute in (20, 19):  # DWMWA_USE_IMMERSIVE_DARK_MODE (20 on 20H1+, 19 older)
            try:
                result = dwmapi.DwmSetWindowAttribute(hwnd, attribute, ctypes.byref(value), size)
            except Exception:
                continue
            if result == 0:
                return True
        return False
    except Exception:
        return False
