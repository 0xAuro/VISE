"""Plugin/script inventory, enable/disable toggles and proxy switch.

Layout rules follow ``docs/launcher-integration.md`` and ``scripts/vise-manage.py``:

* Plugins live in ``plugins/*.asi`` and ``plugins/.disabled/*.asi``.
* Scripts live in ``scripts/*.luau`` and ``scripts/.disabled/*.luau`` (the
  ``scripts/lib`` module tree is never listed).
* Toggling moves a file between the active folder and ``.disabled/``; the
  destination is never clobbered and ``name`` must be a bare basename.
* The VISE proxy is enabled by the presence of ``xinput1_4.dll`` and disabled
  by renaming it to ``xinput1_4.dll.off``.
"""

from __future__ import annotations

import os
import shutil
from pathlib import Path

from .models import ModToggleError, PluginItem, ScriptItem

__all__ = [
    "list_plugins",
    "toggle_plugin",
    "list_scripts",
    "toggle_script",
    "is_proxy_enabled",
    "set_proxy_enabled",
]

PLUGIN_EXTENSIONS: tuple[str, ...] = (".asi",)
SCRIPT_EXTENSIONS: tuple[str, ...] = (".luau",)
DISABLED_DIR_NAME = ".disabled"
PROXY_NAME = "xinput1_4.dll"
PROXY_DISABLED_NAME = "xinput1_4.dll.off"

_WINDOWS_RESERVED_NAMES: frozenset[str] = frozenset(
    {
        "con",
        "prn",
        "aux",
        "nul",
        *(f"com{i}" for i in range(1, 10)),
        *(f"lpt{i}" for i in range(1, 10)),
    }
)


def _safe_size(path: Path) -> int:
    """Return the file size, or 0 when it cannot be read."""
    try:
        return path.stat().st_size
    except OSError:
        return 0


def _absolute(path: Path) -> Path:
    """Return ``path`` as an absolute path without resolving symlinks/casing."""
    return path if path.is_absolute() else path.resolve()


def _list_files(directory: Path, extensions: tuple[str, ...]) -> list[Path]:
    """List regular top-level files with an allowed extension, sorted by name."""
    if directory.is_symlink() or not directory.is_dir():
        return []
    try:
        entries = sorted(directory.iterdir(), key=lambda p: p.name.lower())
    except OSError:
        return []
    found: list[Path] = []
    for entry in entries:
        if entry.is_symlink() or not entry.is_file():
            continue
        if entry.suffix.lower() not in extensions:
            continue
        found.append(entry)
    return found


def _validate_basename(
    raw_name: str, kind: str, extensions: tuple[str, ...]
) -> str:
    """Validate a bare plugin/script basename and complete a missing extension.

    Refuses empty names, control characters, path separators, drive letters,
    traversal segments, hidden names, reserved Windows device names and
    extensions outside ``extensions``.
    """
    if not isinstance(raw_name, str):
        raise ModToggleError(f"Invalid {kind} name: expected a string")
    name = raw_name.strip()
    if not name:
        raise ModToggleError(f"Invalid {kind} name: name must not be empty")
    if any(ord(ch) < 0x20 or ord(ch) == 0x7F for ch in name):
        raise ModToggleError(
            f"Invalid {kind} name '{raw_name}': control characters are not allowed"
        )
    if any(ch in name for ch in "/\\:"):
        raise ModToggleError(
            f"Invalid {kind} name '{raw_name}': path separators and drive letters are not allowed"
        )
    if name in (".", "..", DISABLED_DIR_NAME) or ".." in name:
        raise ModToggleError(
            f"Invalid {kind} name '{raw_name}': path traversal segments are not allowed"
        )
    if name.startswith("."):
        raise ModToggleError(
            f"Invalid {kind} name '{raw_name}': hidden filenames are not allowed"
        )
    if name.endswith((".", " ")):
        raise ModToggleError(
            f"Invalid {kind} name '{raw_name}': trailing dots or spaces are not allowed"
        )
    stem = name.split(".", 1)[0].lower()
    if name.lower() in _WINDOWS_RESERVED_NAMES or stem in _WINDOWS_RESERVED_NAMES:
        raise ModToggleError(f"Invalid {kind} name '{raw_name}': reserved filename")

    lowered = name.lower()
    if not any(lowered.endswith(ext) for ext in extensions):
        if "." not in name:
            name = name + extensions[0]
        else:
            allowed = ", ".join(extensions)
            raise ModToggleError(
                f"Invalid {kind} name '{raw_name}': expected extension {allowed}"
            )
    return name


def _check_toggle_dirs(src_dir: Path, dst_dir: Path, kind: str) -> None:
    """Refuse to move files through symlinked plugin/script directories."""
    for directory in (src_dir, dst_dir):
        if directory.is_symlink():
            raise ModToggleError(
                f"Refusing to operate on symlinked {kind} directory: '{directory}'"
            )


def _move_item(
    runner_dir: Path,
    name: str,
    enabled: bool,
    *,
    kind: str,
    folder: str,
    extensions: tuple[str, ...],
) -> tuple[Path, str]:
    """Move one plugin/script between the active folder and ``.disabled/``."""
    safe_name = _validate_basename(name, kind, extensions)
    active_dir = runner_dir / folder
    disabled_dir = active_dir / DISABLED_DIR_NAME
    if enabled:
        src_dir, dst_dir = disabled_dir, active_dir
    else:
        src_dir, dst_dir = active_dir, disabled_dir

    _check_toggle_dirs(src_dir, dst_dir, kind)
    src = src_dir / safe_name
    dst = dst_dir / safe_name
    if src.is_symlink():
        raise ModToggleError(f"Refusing to move symlinked {kind}: '{src}'")
    if not src.is_file():
        state = "disabled" if enabled else "enabled"
        raise ModToggleError(
            f"{kind.capitalize()} '{safe_name}' was not found among {state} {kind}s in '{src_dir}'"
        )
    if dst.exists() or dst.is_symlink():
        raise ModToggleError(
            f"Cannot move {kind} '{safe_name}': destination already exists: '{dst}'"
        )
    try:
        dst_dir.mkdir(parents=True, exist_ok=True)
        shutil.move(str(src), str(dst))
    except OSError as exc:
        raise ModToggleError(
            f"Failed to move {kind} '{safe_name}': {exc}"
        ) from exc
    return dst, safe_name


def list_plugins(runner_dir: Path) -> list[PluginItem]:
    """List ``plugins/*.asi`` (enabled) and ``plugins/.disabled/*.asi`` (disabled)."""
    runner_dir = Path(runner_dir)
    items: list[PluginItem] = []
    for directory, enabled in (
        (runner_dir / "plugins", True),
        (runner_dir / "plugins" / DISABLED_DIR_NAME, False),
    ):
        for path in _list_files(directory, PLUGIN_EXTENSIONS):
            items.append(
                PluginItem(
                    name=path.name,
                    path=_absolute(path),
                    enabled=enabled,
                    size=_safe_size(path),
                )
            )
    return items


def toggle_plugin(runner_dir: Path, name: str, enabled: bool) -> PluginItem:
    """Enable or disable one plugin by moving it to/from ``plugins/.disabled/``."""
    dst, safe_name = _move_item(
        Path(runner_dir),
        name,
        bool(enabled),
        kind="plugin",
        folder="plugins",
        extensions=PLUGIN_EXTENSIONS,
    )
    return PluginItem(
        name=dst.name or safe_name,
        path=_absolute(dst),
        enabled=bool(enabled),
        size=_safe_size(dst),
    )


def list_scripts(runner_dir: Path) -> list[ScriptItem]:
    """List ``scripts/*.luau`` (enabled) and ``scripts/.disabled/*.luau`` (disabled).

    Nested module trees such as ``scripts/lib/**`` are intentionally ignored.
    """
    runner_dir = Path(runner_dir)
    items: list[ScriptItem] = []
    for directory, enabled in (
        (runner_dir / "scripts", True),
        (runner_dir / "scripts" / DISABLED_DIR_NAME, False),
    ):
        for path in _list_files(directory, SCRIPT_EXTENSIONS):
            items.append(
                ScriptItem(
                    name=path.name,
                    path=_absolute(path),
                    enabled=enabled,
                    relative=path.name,
                    size=_safe_size(path),
                    is_module=False,
                )
            )
    return items


def toggle_script(runner_dir: Path, name: str, enabled: bool) -> ScriptItem:
    """Enable or disable one script by moving it to/from ``scripts/.disabled/``."""
    dst, safe_name = _move_item(
        Path(runner_dir),
        name,
        bool(enabled),
        kind="script",
        folder="scripts",
        extensions=SCRIPT_EXTENSIONS,
    )
    return ScriptItem(
        name=dst.name or safe_name,
        path=_absolute(dst),
        enabled=bool(enabled),
        relative=dst.name or safe_name,
        size=_safe_size(dst),
        is_module=False,
    )


def is_proxy_enabled(runner_dir: Path) -> bool:
    """True when ``xinput1_4.dll`` is active and no ``xinput1_4.dll.off`` lingers."""
    runner_dir = Path(runner_dir)
    return (runner_dir / PROXY_NAME).is_file() and not (
        runner_dir / PROXY_DISABLED_NAME
    ).exists()


def set_proxy_enabled(runner_dir: Path, enabled: bool) -> bool:
    """Enable or disable the VISE proxy and return the resulting enabled state.

    Disabling renames ``xinput1_4.dll`` to ``xinput1_4.dll.off``; enabling
    renames it back and refuses to clobber an existing ``xinput1_4.dll``.
    """
    runner_dir = Path(runner_dir)
    active = runner_dir / PROXY_NAME
    disabled = runner_dir / PROXY_DISABLED_NAME
    if not runner_dir.is_dir():
        raise ModToggleError(f"Runner directory does not exist: '{runner_dir}'")

    for candidate in (active, disabled):
        if candidate.is_symlink():
            raise ModToggleError(
                f"Refusing to toggle symlinked proxy file: '{candidate}'"
            )
        if candidate.exists() and not candidate.is_file():
            raise ModToggleError(
                f"Proxy path is not a regular file: '{candidate}'"
            )

    if enabled:
        if active.exists() and disabled.exists():
            raise ModToggleError(
                "Both xinput1_4.dll and xinput1_4.dll.off exist; "
                "refusing to clobber xinput1_4.dll"
            )
        if active.is_file():
            return True
        if not disabled.is_file():
            raise ModToggleError(
                f"No {PROXY_DISABLED_NAME} found in '{runner_dir}' to enable VISE"
            )
        try:
            os.rename(disabled, active)
        except OSError as exc:
            raise ModToggleError(f"Failed to enable VISE proxy: {exc}") from exc
        return is_proxy_enabled(runner_dir)

    if active.exists() and disabled.exists():
        raise ModToggleError(
            "Both xinput1_4.dll and xinput1_4.dll.off exist; "
            "refusing to overwrite xinput1_4.dll.off"
        )
    if disabled.exists() and not active.exists():
        return False
    if not active.is_file():
        raise ModToggleError(
            f"No {PROXY_NAME} found in '{runner_dir}' to disable VISE"
        )
    try:
        os.rename(active, disabled)
    except OSError as exc:
        raise ModToggleError(f"Failed to disable VISE proxy: {exc}") from exc
    return is_proxy_enabled(runner_dir)
