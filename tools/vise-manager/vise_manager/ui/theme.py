"""Application palette, typography and native window chrome."""
import ctypes
import os
import sys
from pathlib import Path

from PyQt5.QtGui import QColor, QFont, QFontDatabase, QPalette


def app_icon_path() -> Path:
    root = Path(getattr(sys, "_MEIPASS", Path(__file__).resolve().parents[2]))
    return root / "assets" / "vise-manager.ico"


def apply_dark_title_bar(window) -> None:
    if sys.platform == "win32":
        try:
            enabled = ctypes.c_int(1)
            for attr in (20, 19):
                result = ctypes.windll.dwmapi.DwmSetWindowAttribute(
                    int(window.winId()), attr, ctypes.byref(enabled), ctypes.sizeof(enabled))
                if result == 0:
                    break
        except (AttributeError, OSError):
            pass


def apply_theme(app, name="vice-dusk") -> None:
    if not QFontDatabase().families() and sys.platform == "win32":
        fonts = Path(os.environ.get("WINDIR", "C:/Windows")) / "Fonts"
        for filename in ("segoeui.ttf", "segoeuib.ttf", "seguisb.ttf", "consola.ttf"):
            if (fonts / filename).is_file():
                QFontDatabase.addApplicationFont(str(fonts / filename))
    midnight = name == "midnight"
    accent, warm = ("#7C9CFF", "#9B8AFF") if midnight else ("#FF5478", "#FF7A59")
    canvas = "#090D16" if midnight else "#0B0E14"
    app.setProperty("accent", accent)
    app.setProperty("theme", name)
    family = "Segoe UI Variable Text" if "Segoe UI Variable Text" in QFontDatabase().families() else "Segoe UI"
    font = QFont(family)
    font.setPixelSize(13)
    app.setFont(font)
    palette = QPalette()
    for role, color in ((QPalette.Window, canvas), (QPalette.WindowText, "#E9EDF5"),
                        (QPalette.Base, "#10141D"), (QPalette.AlternateBase, "#151A26"),
                        (QPalette.Text, "#E9EDF5"), (QPalette.Button, "#151A26"),
                        (QPalette.ButtonText, "#E9EDF5"), (QPalette.Highlight, accent),
                        (QPalette.HighlightedText, "#0B0E14"), (QPalette.ToolTipBase, "#22293A"),
                        (QPalette.ToolTipText, "#E9EDF5")):
        palette.setColor(role, QColor(color))
    palette.setColor(QPalette.Disabled, QPalette.Text, QColor("#647087"))
    palette.setColor(QPalette.Disabled, QPalette.ButtonText, QColor("#647087"))
    app.setPalette(palette)
    app.setStyleSheet(f"""
        QWidget {{ color: #E9EDF5; font-family: '{family}'; font-size: 13px; }}
        QMainWindow, QDialog, QWidget#canvas {{ background: {canvas}; }}
        QLabel {{ background: transparent; }}
        QLabel[role="title"] {{ font-size: 24px; font-weight: 600; }}
        QLabel[role="heroTitle"] {{ font-size: 28px; font-weight: 600; }}
        QLabel[role="heading"] {{ font-size: 15px; font-weight: 600; }}
        QLabel[role="muted"] {{ color: #8996AD; }}
        QLabel[role="micro"] {{ color: #7F8CA3; font-size: 11px; font-weight: 600; }}
        QLabel[role="mono"] {{ color: #8996AD; font-family: 'Cascadia Code', 'Consolas'; font-size: 11px; }}
        QFrame#sidebar {{ background: #10141D; border-right: 1px solid #22293A; }}
        QFrame#card, QFrame#runnerCard {{ background: #151A26; border: 1px solid #22293A; border-radius: 12px; }}
        QFrame#hero {{ background: qlineargradient(x1:0,y1:0,x2:1,y2:1,stop:0 #1D202E,stop:1 #121925); border: 1px solid #303247; border-radius: 14px; }}
        QFrame#banner {{ background: #182232; border: 1px solid #294259; border-radius: 10px; }}
        QFrame#warning {{ background: #2A231A; border: 1px solid #5B4425; border-radius: 10px; }}
        QFrame#strip {{ background: #10141D; border-top: 1px solid #22293A; }}
        QFrame#segments {{ background: #10141D; border: 1px solid #22293A; border-radius: 8px; }}
        QPushButton {{ background: #1A2130; border: 1px solid #2A3346; border-radius: 7px; padding: 8px 13px; font-weight: 500; }}
        QPushButton:hover {{ background: #252E41; border-color: #3A465E; }}
        QPushButton:pressed {{ background: #303B50; }}
        QPushButton:focus, QComboBox:focus, QLineEdit:focus, QSpinBox:focus {{ border: 1px solid {accent}; }}
        QPushButton:disabled {{ color: #58657B; background: #131925; border-color: #202737; }}
        QPushButton[variant="primary"] {{ background: qlineargradient(x1:0,y1:0,x2:1,y2:1,stop:0 {accent},stop:1 {warm}); color: #0B0E14; border: none; font-weight: 600; padding: 10px 16px; }}
        QPushButton[variant="primary"]:hover {{ background: {warm}; }}
        QPushButton[variant="primary"]:disabled {{ background: #30384B; color: #778197; }}
        QPushButton[variant="quiet"] {{ background: transparent; border: 1px solid transparent; color: #A5AFC2; }}
        QPushButton[variant="quiet"]:hover {{ background: #1A2130; color: #E9EDF5; }}
        QPushButton::menu-indicator {{ image: none; width: 0px; }}
        QPushButton[variant="nav"] {{ background: transparent; border: none; text-align: left; padding: 12px 16px; color: #8996AD; }}
        QPushButton[variant="nav"]:checked {{ background: #23212E; color: #F0F3FA; border-left: 3px solid {accent}; }}
        QPushButton[variant="nav"]:hover {{ background: #1A2130; color: #E9EDF5; }}
        QPushButton[variant="segment"] {{ background: transparent; border: none; color: #8996AD; padding: 7px 12px; }}
        QPushButton[variant="segment"]:checked {{ background: #263044; color: #F0F3FA; }}
        QLineEdit, QSpinBox, QComboBox {{ background: #10141D; border: 1px solid #293247; border-radius: 7px; padding: 8px 10px; selection-background-color: {accent}; }}
        QSpinBox::up-button, QSpinBox::down-button {{ background: transparent; border: none; width: 18px; }}
        QSpinBox::up-button:hover, QSpinBox::down-button:hover {{ background: #1D2536; border-radius: 3px; }}
        QComboBox::drop-down {{ border: none; width: 22px; }}
        QComboBox QAbstractItemView {{ background: #1A2130; selection-background-color: #303B50; padding: 6px; border: 1px solid #303B50; }}
        QPlainTextEdit, QTextBrowser {{ background: #0E131D; border: 1px solid #22293A; border-radius: 9px; padding: 12px; selection-background-color: #334562; font-family: 'Cascadia Code', 'Consolas'; font-size: 12px; }}
        QScrollArea {{ border: none; background: transparent; }}
        QScrollArea > QWidget > QWidget {{ background: transparent; }}
        QScrollBar:vertical {{ width: 7px; background: transparent; margin: 3px 0; }}
        QScrollBar::handle:vertical {{ background: #303B50; border-radius: 3px; min-height: 26px; }}
        QScrollBar::handle:vertical:hover {{ background: #4A5870; }}
        QScrollBar:horizontal {{ height: 7px; background: transparent; }}
        QScrollBar::handle:horizontal {{ background: #303B50; border-radius: 3px; min-width: 26px; }}
        QScrollBar::add-line, QScrollBar::sub-line {{ width: 0; height: 0; }}
        QScrollBar::add-page, QScrollBar::sub-page {{ background: transparent; }}
        QMenu {{ background: #171E2B; border: 1px solid #303B50; padding: 6px; }}
        QMenu::item {{ padding: 9px 24px; border-radius: 5px; }}
        QMenu::item:selected {{ background: #2A3449; }}
        QMenu::item:disabled {{ color: #58657B; }}
        QToolTip {{ background: #22293A; border: 1px solid #3A465E; padding: 6px; color: #E9EDF5; }}
        QProgressBar {{ background: #22293A; border: none; border-radius: 2px; max-height: 3px; }}
        QProgressBar::chunk {{ background: {accent}; }}
    """)
    for widget in app.allWidgets():
        widget.update()
