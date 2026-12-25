"""Self-auto-updater for VISE Manager desktop app.

Checks the latest release for a ``VISE-Manager-<version>-windows-x64.zip``
asset, verifies its SHA-256 digest against the release's ``SHA256SUMS.txt`` asset,
stages the extracted update safely, and writes a detached Windows handoff script
that swaps the frozen app folder and relaunches ``VISE-Manager.exe`` after exit.
"""

from __future__ import annotations

import os
import re
import shutil
import stat
import subprocess
import sys
import zipfile
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any, Callable, Mapping

from .models import APP_VERSION, UpdateError
from .updater import (
    SHA256SUMS_NAME,
    _asset_sha256,
    _compare_versions,
    _download_verified_archive,
    _fetch_release,
    _parse_version,
    _str_field,
    _validate_archive_entry_name,
)

MANAGER_ASSET_RE = re.compile(r"^VISE-Manager-(\d+(?:\.\d+){1,3})-windows-x64\.zip$")
MANAGER_EXE_NAME = "VISE-Manager.exe"


@dataclass(slots=True)
class ManagerReleaseInfo:
    """Latest VISE Manager app asset advertised by GitHub or the hub."""

    tag: str
    version: str
    asset_name: str
    asset_url: str
    asset_size: int = 0
    checksums_url: str = ""
    html_url: str = ""
    notes: str = ""
    sha256: str = ""
    checksums_sha256: str = ""
    mirror_url: str = ""

    @property
    def source(self) -> str:
        return "mirror" if self.mirror_url else "github"


@dataclass(slots=True)
class SelfUpdateResult:
    """Outcome of staging a VISE Manager self-update."""

    ok: bool = False
    from_version: str = APP_VERSION
    to_version: str = ""
    staged_dir: Path | None = None
    helper_script: Path | None = None
    relaunch_required: bool = False
    error: str | None = None
    log: list[str] = field(default_factory=list)


def is_frozen_app() -> bool:
    """Return True when running from a PyInstaller-frozen ``VISE-Manager.exe``."""
    return bool(getattr(sys, "frozen", False))


def current_app_dir() -> Path:
    """Return the installation folder containing ``VISE-Manager.exe`` (or repo root in dev)."""
    if is_frozen_app():
        return Path(sys.executable).resolve().parent
    return Path(__file__).resolve().parent.parent


def parse_manager_release_payload(
    data: Mapping[str, Any], mirror_url: str = "",
) -> ManagerReleaseInfo | None:
    """Extract :class:`ManagerReleaseInfo` from a release JSON object.

    Returns ``None`` when the release does not publish a ``VISE-Manager-*.zip``
    asset yet (e.g. older releases before v1.0.0).
    """
    if not isinstance(data, Mapping):
        raise UpdateError("Release response was not a JSON object")
    tag = _str_field(data.get("tag_name")).strip()
    if not tag:
        raise UpdateError("Release is missing tag_name")
    version = tag[1:] if tag[:1] in ("v", "V") else tag
    version = version.strip()
    if not version or _parse_version(version) is None:
        raise UpdateError(f"Release tag_name does not contain a valid version: {tag!r}")

    assets = data.get("assets")
    if not isinstance(assets, list):
        return None

    selected: Mapping[str, Any] | None = None
    checksums: Mapping[str, Any] = {}
    for asset in assets:
        if not isinstance(asset, Mapping):
            continue
        name = _str_field(asset.get("name")).strip()
        if not name:
            continue
        if name == SHA256SUMS_NAME:
            checksums = asset
        elif selected is None and MANAGER_ASSET_RE.match(name):
            selected = asset

    if selected is None:
        return None

    asset_name = _str_field(selected.get("name")).strip()
    asset_url = _str_field(selected.get("browser_download_url")).strip()
    if not asset_url:
        raise UpdateError(f"Manager asset {asset_name!r} has no browser_download_url")
    raw_size = selected.get("size")
    asset_size = (
        raw_size if isinstance(raw_size, int) and not isinstance(raw_size, bool) and raw_size >= 0 else 0
    )
    return ManagerReleaseInfo(
        tag=tag,
        version=version,
        asset_name=asset_name,
        asset_url=asset_url,
        asset_size=asset_size,
        checksums_url=_str_field(checksums.get("browser_download_url")).strip(),
        html_url=_str_field(data.get("html_url")),
        notes=_str_field(data.get("body")),
        sha256=_asset_sha256(selected, mirror_url),
        checksums_sha256=_asset_sha256(checksums, mirror_url),
        mirror_url=mirror_url,
    )


def fetch_latest_manager_release(
    timeout: float = 15.0,
    opener: Any = None,
    *,
    hub_url: str | None = None,
    on_fallback: Callable[[str], None] | None = None,
) -> ManagerReleaseInfo | None:
    """Fetch the latest Manager asset from GitHub or the hub, if one is published."""
    return _fetch_release(parse_manager_release_payload, timeout, opener, hub_url, on_fallback)


def is_manager_update_available(
    current_version: str,
    release: ManagerReleaseInfo | None,
) -> bool:
    """Return True when ``release`` is strictly newer than ``current_version``."""
    if release is None:
        return False
    cur = _parse_version(current_version)
    latest = _parse_version(release.version)
    if cur is None or latest is None:
        return False
    return _compare_versions(latest, cur) > 0


def _extract_manager_zip(zip_path: Path, stage_dir: Path) -> None:
    try:
        archive = zipfile.ZipFile(zip_path, "r")
    except (zipfile.BadZipFile, OSError, ValueError) as exc:
        raise UpdateError(f"Downloaded manager archive is invalid: {exc}") from exc

    with archive:
        parsed: list[tuple[zipfile.ZipInfo, tuple[str, ...], bool]] = []
        for info in archive.infolist():
            parts = _validate_archive_entry_name(info.filename)
            mode = (info.external_attr >> 16) & 0xFFFF
            if stat.S_ISLNK(mode):
                raise UpdateError(f"unsafe archive entry (symlink): {info.filename!r}")
            is_dir = info.is_dir() or info.filename.endswith("/")
            parsed.append((info, parts, is_dir))

        file_entries = [(info, parts) for info, parts, is_dir in parsed if not is_dir]
        if not file_entries:
            raise UpdateError("Downloaded manager archive is empty.")

        # Strip a single top-level directory (e.g. VISE-Manager/) when all entries share it.
        tops = {parts[0] for _info, parts in file_entries}
        strip_prefix = 1 if len(tops) == 1 and all(len(parts) > 1 for _info, parts in file_entries) else 0

        has_exe = False
        if stage_dir.exists():
            shutil.rmtree(stage_dir)
        stage_dir.mkdir(parents=True, exist_ok=True)

        seen: set[str] = set()
        for info, parts in file_entries:
            logical = parts[strip_prefix:]
            rel = "/".join(logical)
            if rel.lower() in seen:
                raise UpdateError(f"Duplicate entry in manager archive: {rel!r}")
            seen.add(rel.lower())
            if len(logical) == 1 and logical[0].lower() == MANAGER_EXE_NAME.lower():
                has_exe = True
            dest = stage_dir.joinpath(*logical)
            dest.parent.mkdir(parents=True, exist_ok=True)
            dest.write_bytes(archive.read(info))

        if not has_exe:
            raise UpdateError(f"Manager archive does not contain {MANAGER_EXE_NAME}.")


def _write_apply_script(script_path: Path, *, pid: int, stage_dir: Path, install_dir: Path) -> None:
    exe_path = install_dir / MANAGER_EXE_NAME
    script = "\r\n".join(
        [
            "@echo off",
            "setlocal EnableExtensions",
            f'set "TARGET_PID={int(pid)}"',
            f'set "STAGE_DIR={stage_dir}"',
            f'set "INSTALL_DIR={install_dir}"',
            f'set "APP_EXE={exe_path}"',
            "set /a TRIES=0",
            ":wait_exit",
            'tasklist /FI "PID eq %TARGET_PID%" 2>nul | find "%TARGET_PID%" >nul',
            "if not errorlevel 1 (",
            "    set /a TRIES+=1",
            "    if %TRIES% GEQ 60 goto apply_now",
            "    ping -n 2 127.0.0.1 >nul",
            "    goto wait_exit",
            ")",
            ":apply_now",
            'robocopy "%STAGE_DIR%" "%INSTALL_DIR%" /E /R:5 /W:1 /NFL /NDL /NJH /NJS /NP >nul',
            "if errorlevel 8 exit /b 1",
            'rmdir /S /Q "%STAGE_DIR%" >nul 2>&1',
            'start "" "%APP_EXE%"',
            'del "%~f0" >nul 2>&1',
            "exit /b 0",
            "",
        ]
    )
    script_path.parent.mkdir(parents=True, exist_ok=True)
    script_path.write_text(script, encoding="utf-8", newline="")


def stage_manager_update(
    release: ManagerReleaseInfo,
    *,
    install_dir: Path,
    work_dir: Path,
    fetch_bytes: Callable[[ManagerReleaseInfo], bytes] | None = None,
    fetch_checksums: Callable[[str], bytes] | None = None,
    pid: int | None = None,
    progress: Callable[[str], None] | None = None,
) -> SelfUpdateResult:
    """Download, verify SHA-256, stage, and prepare the Windows relaunch updater script."""
    result = SelfUpdateResult(from_version=APP_VERSION, to_version=release.version)

    def log(message: str) -> None:
        result.log.append(message)
        if progress is not None:
            try:
                progress(message)
            except Exception:
                pass

    try:
        target_install = Path(install_dir).resolve()
        if not target_install.is_dir():
            raise UpdateError(f"VISE Manager install directory does not exist: {target_install}")

        if not release.checksums_url:
            raise UpdateError(f"Release {release.tag} is missing {SHA256SUMS_NAME}; refusing unverified self-update.")

        log(f"Downloading and verifying VISE Manager {release.version} ({release.asset_name})...")
        payload = _download_verified_archive(
            release.asset_name,
            release.asset_url,
            checksums_url=release.checksums_url,
            mirror_url=release.mirror_url,
            sha256=release.sha256,
            checksums_sha256=release.checksums_sha256,
            fetch_asset=(lambda: fetch_bytes(release)) if fetch_bytes is not None else None,
            fetch_checksums=fetch_checksums,
        )

        update_root = Path(work_dir) / "self-update"
        update_root.mkdir(parents=True, exist_ok=True)
        zip_path = update_root / release.asset_name
        zip_path.write_bytes(payload)

        stage_dir = update_root / f"stage-{release.version}"
        log("Extracting verified VISE Manager update...")
        _extract_manager_zip(zip_path, stage_dir)

        helper_script = update_root / "apply-update.cmd"
        _write_apply_script(
            helper_script,
            pid=os.getpid() if pid is None else int(pid),
            stage_dir=stage_dir,
            install_dir=target_install,
        )

        result.ok = True
        result.staged_dir = stage_dir
        result.helper_script = helper_script
        result.relaunch_required = True
        log(f"VISE Manager {release.version} staged and ready to apply on restart.")
        return result
    except Exception as exc:
        result.ok = False
        result.error = str(exc) or exc.__class__.__name__
        log(f"Self-update failed: {result.error}")
        return result


def launch_self_update_helper(helper_script: Path) -> None:
    """Spawn the staged updater script detached so the app can exit and swap binaries."""
    if os.name != "nt":
        raise UpdateError("Self-update relaunch is only supported on Windows.")
    script = Path(helper_script).resolve()
    if not script.is_file():
        raise UpdateError(f"Self-update helper script not found: {script}")
    creationflags = (
        getattr(subprocess, "DETACHED_PROCESS", 0)
        | getattr(subprocess, "CREATE_NEW_PROCESS_GROUP", 0)
        | getattr(subprocess, "CREATE_NO_WINDOW", 0)
    )
    subprocess.Popen(
        ["cmd.exe", "/c", str(script)],
        cwd=str(script.parent),
        close_fds=True,
        creationflags=creationflags,
    )
