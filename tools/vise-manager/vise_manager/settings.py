"""Persistent settings for VISE Manager.

Settings live at ``%LOCALAPPDATA%\\VISE\\manager-settings.json`` with a fallback to
``~/.vise-manager/settings.json`` when ``LOCALAPPDATA`` is not available. The environment
is resolved at call time so tests can inject ``LOCALAPPDATA`` via ``monkeypatch``.
"""

from __future__ import annotations

import json
import os
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any, Mapping

SETTINGS_DIR_NAME = "VISE"
SETTINGS_FILE_NAME = "manager-settings.json"
FALLBACK_DIR_NAME = ".vise-manager"
FALLBACK_FILE_NAME = "settings.json"
DEFAULT_THEME = "vice-dusk"
THEME_NAMES = ("vice-dusk", "midnight")
DEFAULT_HUB_URL = "https://vise.website"


@dataclass
class ManagerSettings:
    """User preferences persisted between sessions."""

    last_runner: str = ""
    custom_runners: list[str] = field(default_factory=list)
    theme: str = DEFAULT_THEME
    window_geometry: str = ""
    export_dir: str = ""
    auto_check_updates: bool = True
    hub_url: str = DEFAULT_HUB_URL

    def to_dict(self) -> dict[str, Any]:
        """Return a JSON-serialisable representation with stable key order."""
        return {
            "last_runner": self.last_runner,
            "custom_runners": list(self.custom_runners),
            "theme": self.theme,
            "window_geometry": self.window_geometry,
            "export_dir": self.export_dir,
            "auto_check_updates": bool(self.auto_check_updates),
            "hub_url": self.hub_url or DEFAULT_HUB_URL,
        }

    @classmethod
    def from_dict(cls, data: Mapping[str, Any]) -> "ManagerSettings":
        """Build settings from a decoded JSON mapping, ignoring unknown keys."""
        if not isinstance(data, Mapping):
            return cls()
        custom_raw = data.get("custom_runners")
        custom: list[str] = []
        if isinstance(custom_raw, list):
            for item in custom_raw:
                if isinstance(item, str):
                    text = item.strip()
                    if text and text not in custom:
                        custom.append(text)
        last_runner = data.get("last_runner")
        theme = data.get("theme")
        geometry = data.get("window_geometry")
        export_dir = data.get("export_dir")
        auto_check = data.get("auto_check_updates")
        hub_url = data.get("hub_url")
        return cls(
            last_runner=last_runner if isinstance(last_runner, str) else "",
            custom_runners=custom,
            theme=_normalize_theme(theme if isinstance(theme, str) else DEFAULT_THEME),
            window_geometry=geometry if isinstance(geometry, str) else "",
            export_dir=export_dir if isinstance(export_dir, str) else "",
            auto_check_updates=auto_check if isinstance(auto_check, bool) else True,
            hub_url=_normalize_hub_url(hub_url if isinstance(hub_url, str) else DEFAULT_HUB_URL),
        )


def _normalize_theme(theme: str) -> str:
    value = (theme or "").strip().lower()
    return value if value in THEME_NAMES else DEFAULT_THEME


def _normalize_hub_url(url: str) -> str:
    value = (url or "").strip().rstrip("/")
    if value.startswith(("https://", "http://")):
        return value
    return DEFAULT_HUB_URL


def default_settings_path(env: Mapping[str, str] | None = None) -> Path:
    """Resolve the settings path for ``env`` (defaults to ``os.environ``) at call time."""
    environment = os.environ if env is None else env
    local = (environment.get("LOCALAPPDATA") or "").strip()
    if local:
        return Path(local) / SETTINGS_DIR_NAME / SETTINGS_FILE_NAME
    return Path.home() / FALLBACK_DIR_NAME / FALLBACK_FILE_NAME


def updates_work_dir(env: Mapping[str, str] | None = None) -> Path:
    """Directory used for updater downloads/backups (``%LOCALAPPDATA%\\VISE\\manager-updates``)."""
    environment = os.environ if env is None else env
    local = (environment.get("LOCALAPPDATA") or "").strip()
    if local:
        return Path(local) / SETTINGS_DIR_NAME / "manager-updates"
    return Path.home() / FALLBACK_DIR_NAME / "manager-updates"


def load_settings(path: str | Path | None = None) -> ManagerSettings:
    """Load settings from ``path`` (or the default location); return defaults on any problem."""
    target = Path(path) if path is not None else default_settings_path()
    try:
        with target.open("r", encoding="utf-8-sig") as handle:
            payload = json.load(handle)
    except (OSError, ValueError, TypeError):
        return ManagerSettings()
    if not isinstance(payload, dict):
        return ManagerSettings()
    return ManagerSettings.from_dict(payload)


def save_settings(settings: ManagerSettings, path: str | Path | None = None) -> Path:
    """Atomically persist ``settings`` (temp file in the same folder + ``os.replace``)."""
    target = Path(path) if path is not None else default_settings_path()
    target.parent.mkdir(parents=True, exist_ok=True)
    payload = json.dumps(settings.to_dict(), indent=2, ensure_ascii=False) + "\n"
    tmp = target.with_name(target.name + ".tmp")
    try:
        with tmp.open("w", encoding="utf-8", newline="\n") as handle:
            handle.write(payload)
            handle.flush()
            os.fsync(handle.fileno())
        os.replace(tmp, target)
    except Exception:
        try:
            tmp.unlink()
        except OSError:
            pass
        raise
    return target
