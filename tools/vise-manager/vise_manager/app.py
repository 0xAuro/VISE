"""Application entry point for VISE Manager (native Windows Edge WebView2).

Usage::

    python -m vise_manager [--version] [--self-test] [--runner DIR]

- ``--version`` prints ``VISE Manager <ver>`` and exits 0.
- ``--self-test`` validates bundled web assets, bridge state, and Edge WebView2
  runtime availability without opening a visible window or touching the network,
  prints ``self-test OK`` and exits 0.
- ``--runner DIR`` preselects a runner folder on startup.
"""

from __future__ import annotations

import argparse
import sys
import traceback
from pathlib import Path
from typing import Sequence

from .protocol import (
    SingleInstanceServer,
    ensure_protocol_handler,
    parse_vise_uri,
    register_protocol_handler,
    try_forward_deep_link,
)
from .bridge import ManagerBridge
from .models import APP_NAME, APP_VERSION
from .settings import load_settings


def web_root() -> Path:
    """Resolve the bundled ``web/`` directory in both source and frozen builds."""
    frozen_base = getattr(sys, "_MEIPASS", None)
    if frozen_base:
        candidate = Path(frozen_base) / "web"
        if candidate.is_dir():
            return candidate
    return Path(__file__).resolve().parent / "web"


def app_icon_path() -> Path:
    """Resolve ``assets/vise-manager.ico`` in both source and frozen builds."""
    frozen_base = getattr(sys, "_MEIPASS", None)
    if frozen_base:
        candidate = Path(frozen_base) / "assets" / "vise-manager.ico"
        if candidate.is_file():
            return candidate
    return Path(__file__).resolve().parents[1] / "assets" / "vise-manager.ico"


def _parse_args(argv: Sequence[str] | None) -> argparse.Namespace:
    parser = argparse.ArgumentParser(
        prog="vise-manager",
        description=f"{APP_NAME} desktop companion",
    )
    parser.add_argument(
        "--version",
        action="store_true",
        help="Print the application version and exit",
    )
    parser.add_argument(
        "--self-test",
        action="store_true",
        dest="self_test",
        help="Validate assets, bridge state, and runtime without showing a window",
    )
    parser.add_argument(
        "--runner",
        metavar="DIR",
        default=None,
        help="Preselect a runner folder",
    )
    parser.add_argument("--register-protocol", action="store_true", help="Register vise:// for this user")
    parser.add_argument("uri", nargs="?", type=parse_vise_uri)
    return parser.parse_args(list(argv) if argv is not None else None)


def _set_windows_app_id() -> None:
    """Give the process its own Windows taskbar identity (best effort)."""
    if sys.platform != "win32":
        return
    try:
        import ctypes

        ctypes.windll.shell32.SetCurrentProcessExplicitAppUserModelID("letilav.VISEManager")
    except Exception:
        pass


def _run_self_test(runner: str | None) -> int:
    """Verify bundled web assets, pywebview import, and offline bridge startup."""
    try:
        import webview  # noqa: F401

        root = web_root()
        required = ("index.html", "styles.css", "app.js")
        for filename in required:
            target = root / filename
            if not target.is_file() or target.stat().st_size == 0:
                raise FileNotFoundError(f"Missing required web asset: {target}")

        settings = load_settings()
        bridge = ManagerBridge(
            settings=settings,
            persist_settings=False,
            preselect_runner=runner,
        )
        state = bridge.get_state()
        if state["app"]["version"] != APP_VERSION:
            raise RuntimeError("Unexpected app version in bridge state")
        print("self-test OK", flush=True)
        return 0
    except Exception:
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

    if args.register_protocol:
        try:
            register_protocol_handler(icon_path=app_icon_path())
            return 0
        except OSError as exc:
            print(exc, file=sys.stderr)
            return 1

    _set_windows_app_id()

    if args.self_test:
        return _run_self_test(args.runner)

    if args.uri and try_forward_deep_link(args.uri):
        return 0

    icon = app_icon_path()
    ensure_protocol_handler(icon_path=icon)

    import webview

    settings = load_settings()
    bridge = ManagerBridge(
        settings=settings,
        persist_settings=True,
        preselect_runner=args.runner,
        startup_slug=args.uri,
    )

    ipc_server: SingleInstanceServer | None = None
    try:
        ipc_server = SingleInstanceServer(
            on_install=bridge.handle_deep_link,
            on_focus=bridge.focus_window,
        )
        ipc_server.start()
    except OSError:
        ipc_server = None

    index_path = web_root() / "index.html"
    bg_color = "#0f1426" if settings.theme == "midnight" else "#191826"

    window = webview.create_window(
        title=APP_NAME,
        url=str(index_path),
        js_api=bridge,
        width=1240,
        height=760,
        min_size=(1024, 660),
        resizable=True,
        frameless=True,
        easy_drag=False,
        shadow=True,
        background_color=bg_color,
        text_select=True,
    )
    bridge.attach_window(window)

    def _on_loaded() -> None:
        if settings.auto_check_updates:
            bridge.check_updates()

    window.events.loaded += _on_loaded
    if ipc_server is not None:
        window.events.closed += ipc_server.close

    start_kwargs: dict[str, object] = {
        "http_server": True,
        "private_mode": True,
    }
    if sys.platform == "win32":
        start_kwargs["gui"] = "edgechromium"
    if icon.is_file():
        start_kwargs["icon"] = str(icon)

    try:
        webview.start(**start_kwargs)  # type: ignore[arg-type]
    finally:
        if ipc_server is not None:
            ipc_server.close()
    return 0
