"""Per-user Windows deep links for the Hub confirmation dialog."""

import re
import subprocess
import sys
from pathlib import Path

from .hub import HubError, validate_slug


def parse_vise_uri(uri: str) -> str:
    if not isinstance(uri, str):
        raise ValueError("Expected an install link.")
    match = re.fullmatch(r"vise://install/([^/]+)", uri)
    if not match:
        raise ValueError("Expected vise://install/<slug>")
    try:
        return validate_slug(match[1])
    except HubError as exc:
        raise ValueError("Invalid install slug.") from exc


def register_protocol_handler() -> None:
    if sys.platform != "win32":
        raise OSError("Protocol registration requires Windows.")
    import winreg

    args = [sys.executable]
    if not getattr(sys, "frozen", False):
        args.append(str(Path(__file__).with_name("__main__.py").resolve()))
    command = subprocess.list2cmdline(args) + ' "%1"'
    with winreg.CreateKey(winreg.HKEY_CURRENT_USER, r"Software\Classes\vise") as key:
        winreg.SetValueEx(key, "", 0, winreg.REG_SZ, "URL:VISE Manager")
        winreg.SetValueEx(key, "URL Protocol", 0, winreg.REG_SZ, "")
        with winreg.CreateKey(key, r"shell\open\command") as action:
            winreg.SetValueEx(action, "", 0, winreg.REG_SZ, command)
