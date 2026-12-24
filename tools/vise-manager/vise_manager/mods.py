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
    "install_mod_file",
]

PLUGIN_EXTENSIONS: tuple[str, ...] = (".asi",)
SCRIPT_EXTENSIONS: tuple[str, ...] = (".luau",)
TEXTURE_EXTENSIONS: tuple[str, ...] = (".dgtex",)
STREAM_EXTENSIONS: tuple[str, ...] = (
    ".zft",
    ".zdr",
    ".ztd",
    ".zcd",
    ".zdd",
    ".zbn",
    ".zmap",
    ".ztyp",
    ".zmt",
)
_PROTECTED_CORE_NAMES: frozenset[str] = frozenset(
    {"xinput1_4.dll", "xinput1_4.dll.off", "vise_core.dll", "vicehook.dll", "vise.ini", "vise-bundle.json"}
)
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


def _validate_zip_rel(name: str) -> tuple[str, ...]:
    if not name or "\x00" in name or "\\" in name or name.startswith("/"):
        raise ModToggleError(f"Unsafe archive entry: {name!r}")
    if len(name) >= 2 and name[1] == ":" and name[0].isalpha():
        raise ModToggleError(f"Unsafe archive entry (drive letter): {name!r}")
    parts: list[str] = []
    for part in name.split("/"):
        if part in ("", "."):
            continue
        if part == ".." or ":" in part:
            raise ModToggleError(f"Unsafe archive entry (traversal): {name!r}")
        if any(ord(ch) < 0x20 or ord(ch) == 0x7F for ch in part):
            raise ModToggleError(f"Unsafe archive entry (control char): {name!r}")
        parts.append(part)
    if not parts:
        raise ModToggleError(f"Unsafe archive entry: {name!r}")
    return tuple(parts)


def _route_single_mod_name(filename: str) -> Path | None:
    low = filename.lower()
    if low in _PROTECTED_CORE_NAMES:
        raise ModToggleError(f"Refusing to overwrite protected VISE runtime file: {filename}")
    if low.endswith(".asi"):
        return Path("plugins") / filename
    if low.endswith(".luau"):
        return Path("scripts") / filename
    if low.endswith(".dgtex"):
        return Path("mods") / "textures" / filename
    if low.endswith(".vpatch.json"):
        return Path("mods") / "patches" / filename
    ext = Path(low).suffix
    if ext in STREAM_EXTENSIONS:
        return Path("mods") / "stream" / filename
    return None


def install_mod_file(
    runner_dir: Path,
    source: str | Path,
    *,
    overwrite: bool = False,
) -> list[str]:
    """Install a single mod file or ``.zip`` archive into ``runner_dir``.

    Routes ``.asi`` -> ``plugins/``, ``.luau`` -> ``scripts/``, ``.dgtex`` ->
    ``mods/textures/``, ``.vpatch.json`` -> ``mods/patches/``, RAGE streaming
    assets -> ``mods/stream/``, and ``.zip`` archives by inspecting their layout
    (VISE mod package, XML preset pack, structured ``plugins/``/``scripts/``/``mods/``,
    or flat mod files). Refuses path traversal, symlinks, and core runtime overwrites.
    """
    import stat
    import zipfile

    root = Path(runner_dir)
    if not root.is_dir():
        raise ModToggleError(f"Runner directory does not exist: {root}")
    src = Path(source)
    if src.is_symlink() or not src.is_file():
        raise ModToggleError(f"Mod file does not exist: {src}")

    low_name = src.name.lower()
    if low_name.endswith(".zip"):
        try:
            archive = zipfile.ZipFile(src, "r")
        except (zipfile.BadZipFile, OSError, ValueError) as exc:
            raise ModToggleError(f"Invalid mod archive '{src.name}': {exc}") from exc

        planned: list[tuple[Path, bytes]] = []
        with archive:
            entries: list[tuple[zipfile.ZipInfo, tuple[str, ...]]] = []
            for info in archive.infolist():
                parts = _validate_zip_rel(info.filename)
                mode = (info.external_attr >> 16) & 0xFFFF
                if stat.S_ISLNK(mode):
                    raise ModToggleError(f"Unsafe symlink in mod archive: {info.filename!r}")
                if info.is_dir() or info.filename.endswith("/"):
                    continue
                entries.append((info, parts))

            if not entries:
                raise ModToggleError(f"Mod archive '{src.name}' contains no files.")

            tops = {parts[0] for _info, parts in entries}
            known_roots = {"plugins", "scripts", "mods", "packages"}
            strip = (
                1
                if len(tops) == 1
                and next(iter(tops)).lower() not in known_roots
                and all(len(parts) > 1 for _info, parts in entries)
                else 0
            )
            logical_entries = [(info, parts[strip:]) for info, parts in entries]
            top_files = {parts[0].lower() for _info, parts in logical_entries if len(parts) == 1}
            top_dirs = {parts[0].lower() for _info, parts in logical_entries if len(parts) > 1}
            slug = "".join(ch if ch.isalnum() or ch in "-_." else "-" for ch in src.stem).strip("-.") or "mod"

            if "vise-package.json" in top_files or "vise.mod.json" in top_files:
                import json as _json

                pkg_slug = slug
                for info, parts in logical_entries:
                    if len(parts) == 1 and parts[0].lower() in ("vise.mod.json", "vise-package.json"):
                        try:
                            meta = _json.loads(archive.read(info).decode("utf-8"))
                            raw_id = meta.get("id") if isinstance(meta, dict) else None
                            if isinstance(raw_id, str):
                                cleaned = "".join(
                                    ch if ch.isalnum() or ch in "-_" else "" for ch in raw_id.strip()
                                )
                                if cleaned and cleaned.lower() not in _WINDOWS_RESERVED_NAMES:
                                    pkg_slug = cleaned
                        except (OSError, ValueError, UnicodeDecodeError):
                            pass
                        break
                for info, parts in logical_entries:
                    if parts[-1].lower() in _PROTECTED_CORE_NAMES:
                        raise ModToggleError(f"Refusing to overwrite protected file: {parts[-1]}")
                    payload = archive.read(info)
                    planned.append((Path("packages") / pkg_slug / Path(*parts), payload))
                    # Project package stream/ add-ons and textures/*.dgtex into VISE's
                    # runtime folders so ped rigs and asset packs work on 1-click install.
                    if len(parts) >= 2 and parts[0].lower() == "stream":
                        ext = Path(parts[-1].lower()).suffix
                        if ext in STREAM_EXTENSIONS:
                            planned.append((Path("mods") / "stream" / pkg_slug / Path(*parts[1:]), payload))
                    elif len(parts) >= 2 and parts[0].lower() == "textures":
                        if parts[-1].lower().endswith(TEXTURE_EXTENSIONS):
                            planned.append((Path("mods") / "textures" / parts[-1], payload))
            elif "preset.json" in top_files:
                for info, parts in logical_entries:
                    planned.append((Path("mods") / "patches" / slug / Path(*parts), archive.read(info)))
            elif top_dirs & known_roots:
                for info, parts in logical_entries:
                    first = parts[0].lower()
                    if first not in known_roots:
                        continue
                    if len(parts) == 1 and parts[0].lower() in _PROTECTED_CORE_NAMES:
                        raise ModToggleError(f"Refusing to overwrite protected file: {parts[0]}")
                    planned.append((Path(*parts), archive.read(info)))
            else:
                for info, parts in logical_entries:
                    if len(parts) == 1:
                        rel_dest = _route_single_mod_name(parts[0])
                        if rel_dest is not None:
                            planned.append((rel_dest, archive.read(info)))

        if not planned:
            raise ModToggleError(
                f"No supported mod files found in '{src.name}' "
                "(expected .asi, .luau, .dgtex, .vpatch.json, preset.json, or plugins/scripts/mods/packages)."
            )

        written: list[str] = []
        for rel_dest, data in planned:
            dest = root / rel_dest
            if dest.exists() and not overwrite:
                raise ModToggleError(
                    f"Destination already exists: {rel_dest.as_posix()} (enable overwrite to replace)."
                )
        for rel_dest, data in planned:
            dest = root / rel_dest
            dest.parent.mkdir(parents=True, exist_ok=True)
            dest.write_bytes(data)
            written.append(rel_dest.as_posix())
        return written

    rel_dest = _route_single_mod_name(src.name)
    if rel_dest is None:
        raise ModToggleError(
            f"Unsupported mod file '{src.name}' "
            "(supported: .asi, .luau, .dgtex, .vpatch.json, streaming assets, or .zip)."
        )
    dest = root / rel_dest
    if dest.exists() and not overwrite:
        raise ModToggleError(f"Destination already exists: {rel_dest.as_posix()}")
    dest.parent.mkdir(parents=True, exist_ok=True)
    shutil.copy2(src, dest)
    return [rel_dest.as_posix()]
