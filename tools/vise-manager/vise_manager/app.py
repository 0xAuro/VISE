"""Application entry point for VISE Manager.

Usage::

    python -m vise_manager [--version] [--self-test] [--runner DIR]

- ``--version`` prints ``VISE Manager <ver>`` and exits 0.
- ``--self-test`` builds the Qt application and :class:`MainWindow` offscreen without
  blocking on dialogs/network, processes events, closes the window, prints
  ``self-test OK`` and exits 0.
- ``--runner DIR`` preselects a runner folder on startup.
"""

from __future__ import annotations

import argparse
import os
import sys
import traceback
from typing import Sequence

from .models import APP_NAME, APP_VERSION
from .settings import load_settings


def _parse_args(argv: Sequence[str] | None) -> argparse.Namespace:
    parser = argparse.ArgumentParser(prog="vise-manager", description=f"{APP_NAME} desktop companion")
    parser.add_argument("--version", action="store_true", help="Print the application version and exit")
    parser.add_argument(
        "--self-test",
        action="store_true",
        dest="self_test",
        help="Construct the UI without showing or blocking, then exit 0",
    )
    parser.add_argument("--runner", metavar="DIR", default=None, help="Preselect a runner folder")
    return parser.parse_args(list(argv) if argv is not None else None)


def _configure_high_dpi() -> None:
    """Enable high-DPI scaling before a ``QApplication`` exists (best effort)."""
    try:
        from PyQt5.QtCore import Qt
        from PyQt5.QtWidgets import QApplication

        if QApplication.instance() is None:
            QApplication.setAttribute(Qt.AA_EnableHighDpiScaling, True)
            QApplication.setAttribute(Qt.AA_UseHighDpiPixmaps, True)
    except Exception:  # noqa: BLE001 - older Qt or headless platform
        pass


def _set_windows_app_id() -> None:
    """Give the process its own Windows taskbar identity (best effort)."""
    if sys.platform != "win32":
        return
    try:
        import ctypes

        ctypes.windll.shell32.SetCurrentProcessExplicitAppUserModelID("letilav.VISEManager")
    except Exception:  # noqa: BLE001
        pass


def _create_application():
    """Create (or return) the styled ``QApplication``."""
    if sys.platform == "win32" and os.environ.get("QT_QPA_PLATFORM") == "offscreen":
        os.environ.setdefault("QT_QPA_FONTDIR", os.path.join(os.environ.get("WINDIR", "C:\\Windows"), "Fonts"))
    from PyQt5.QtWidgets import QApplication

    from .ui import theme

    app = QApplication.instance()
    if app is None:
        _configure_high_dpi()
        app = QApplication([sys.argv[0] or "vise-manager"])
    app.setApplicationName(APP_NAME)
    app.setApplicationVersion(APP_VERSION)
    app.setOrganizationName("letilav")
    app.setStyle("Fusion")
    icon_path = theme.app_icon_path()
    if icon_path.is_file():
        from PyQt5.QtGui import QIcon

        app.setWindowIcon(QIcon(str(icon_path)))
    return app


def _run_self_test(app, runner: str | None) -> int:
    """Build the main window offscreen, process events, close it and report success."""
    from PyQt5.QtCore import Qt

    from .ui import theme
    from .ui.main_window import MainWindow

    try:
        settings = load_settings()
        theme.apply_theme(app, settings.theme)
        window = MainWindow(
            settings=settings,
            persist_settings=False,
            preselect_runner=runner,
        )
        window.setAttribute(Qt.WA_DontShowOnScreen, True)
        window.show()
        app.processEvents()
        app.processEvents()
        if not window.tasks.wait_for_idle(15000):
            raise RuntimeError("Background file reads did not finish during self-test")
        window.close()
        app.processEvents()
        print("self-test OK", flush=True)
        return 0
    except Exception:  # noqa: BLE001 - self-test must report failure with exit code 1
        traceback.print_exc()
        print("self-test FAILED", file=sys.stderr, flush=True)
        return 1


def main(argv: Sequence[str] | None = None) -> int:
    """Run VISE Manager; returns the process exit code."""
    try:
        args = _parse_args(argv)
    except SystemExit as exc:
        return int(exc.code or 0)

    if args.version:
        print(f"{APP_NAME} {APP_VERSION}", flush=True)
        return 0

    if args.self_test:
        os.environ["QT_QPA_PLATFORM"] = "offscreen"
    _set_windows_app_id()
    app = _create_application()

    if args.self_test:
        return _run_self_test(app, args.runner)

    from .ui import theme
    from .ui.main_window import MainWindow

    settings = load_settings()
    theme.apply_theme(app, settings.theme)
    window = MainWindow(
        settings=settings,
        preselect_runner=args.runner,
        auto_check_on_start=settings.auto_check_updates,
    )
    window.show()
    theme.apply_dark_title_bar(window)
    return int(app.exec_())
