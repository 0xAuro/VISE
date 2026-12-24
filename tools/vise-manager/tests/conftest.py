"""pytest configuration for VISE Manager tests.

Owned by the orchestrator. Subagents add test files under tests/ and may use
the ``make_runner`` fixture below.
"""

from __future__ import annotations

import json
import sys
from pathlib import Path

import pytest

sys.dont_write_bytecode = True

ROOT = Path(__file__).resolve().parents[1]
if str(ROOT) not in sys.path:
    sys.path.insert(0, str(ROOT))

DEFAULT_INI = """\
# VISE configuration - keep this comment!
[vise]
tick_hz = 60
game_tick = frame
log_level = info
enable_overlay = true   # overlay on by default
hide_cursor = false

[luau]
max_scripts = 64

[dev_bridge]
enabled = false
port = 19660
token = "ab#cd;ef"
"""

SAMPLE_LOG = """\
[INFO] VISE 0.9.8 starting
[INFO] matched target image: build='1.0.2.1'
[DEBUG] config loaded from C:\\Users\\Aryan\\AppData\\Local\\VIctoryBogdy\\launcher\\versions\\1.0.2.1\\vise.ini
[INFO] [vise-vfs] rescan complete: 3 patches
[WARN] [vise-vfs] patch 'wanted.vpatch.json' target not found yet
[ERROR] [vise-menu] sample failure near C:\\Users\\Aryan\\Games\\runner
[INFO] loaded plugin 'vise-menu.asi'
"""


def _write(path: Path, content: str | bytes) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    if isinstance(content, bytes):
        path.write_bytes(content)
    else:
        path.write_text(content, encoding="utf-8", newline="")


@pytest.fixture()
def make_runner(tmp_path: Path):
    """Factory that creates a realistic fake runner directory under tmp_path."""

    def _make(
        name: str = "runner",
        *,
        version: str = "0.9.8",
        abi: str = "1.7",
        target_build: str = "1.0.2.1",
        platform: str = "windows-x64",
        enabled: bool = True,
        with_ini: bool = True,
        with_log: bool = True,
        ini_text: str = DEFAULT_INI,
        log_text: str = SAMPLE_LOG,
        manifest_override: dict | None = None,
        extra_files: dict[str, str | bytes] | None = None,
    ) -> Path:
        runner = tmp_path / name
        runner.mkdir(parents=True, exist_ok=True)
        _write(runner / "larp.exe", b"MZ runner")
        _write(runner / "SDL3.dll", b"MZ sdl")
        manifest = {
            "schema": "vise.bundle_manifest.v1",
            "version": version,
            "platform": platform,
            "target_build": target_build,
            "abi": abi,
            "features": ["packages"],
            "entry_proxy": "xinput1_4.dll",
            "core_library": "vise_core.dll",
            "bundled_plugins": [
                "plugins/hello.asi",
                "plugins/vise-menu.asi",
                "plugins/vise-luau.asi",
            ],
            "preserved_user_files": [
                "vise.ini",
                "plugins/vise-menu-settings.json",
                "plugins/vise-mnk.ini",
            ],
        }
        if manifest_override:
            manifest.update(manifest_override)
        _write(runner / "vise-bundle.json", json.dumps(manifest, indent=2) + "\n")
        _write(runner / "vise_core.dll", b"MZ core")
        _write(runner / ("xinput1_4.dll" if enabled else "xinput1_4.dll.off"), b"MZ proxy")
        for plugin in ("hello.asi", "vise-menu.asi", "vise-luau.asi"):
            _write(runner / "plugins" / plugin, b"asi:" + plugin.encode())
        _write(runner / "scripts" / "example.luau", "print('hi')\n")
        if with_ini:
            _write(runner / "vise.ini", ini_text)
        if with_log:
            _write(runner / "vise.log", log_text)
        for rel, content in (extra_files or {}).items():
            _write(runner / rel, content)
        return runner

    return _make
