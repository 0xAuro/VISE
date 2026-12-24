"""Self-auto-updater for VISE Manager desktop app.

Checks the latest GitHub release for a ``VISE-Manager-<version>-windows-x64.zip``
asset, verifies its SHA-256 digest against the release's ``SHA256SUMS.txt`` asset,
stages the extracted update safely, and writes a detached Windows handoff script
that swaps the frozen app folder and relaunches ``VISE-Manager.exe`` after exit.
"""

from __future__ import annotations

import hashlib
import json
import os
import re
import shutil
import stat
import subprocess
import sys
import urllib.error
import urllib.request
import zipfile
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any, Callable, Mapping

from .models import APP_VERSION, UpdateError
from .updater import (
    DOWNLOAD_TIMEOUT,
    GITHUB_API_URL,
    SHA256SUMS_NAME,
    USER_AGENT,
    _compare_versions,
    _parse_checksums,
    _parse_version,
    _read_response,
    _validate_archive_entry_name,
)

MANAGER_ASSET_RE = re.compile(r"^VISE-Manager-(\d+(?:\.\d+){1,3})-windows-x64\.zip$")
MANAGER_EXE_NAME = "VISE-Manager.exe"


@dataclass(slots=True)
class ManagerReleaseInfo:
    """Latest VISE Manager app asset advertised by a GitHub release."""

    tag: str
    version: str
    asset_name: str
    asset_url: str
    asset_size: int = 0
    checksums_url: str = ""
    html_url: str = ""
    notes: str = ""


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


def _str_field(value: Any) -> str:
    return value if isinstance(value, str) else ""


def parse_manager_release_payload(data: Mapping[str, Any]) -> ManagerReleaseInfo | None:
    """Extract :class:`ManagerReleaseInfo` from a GitHub release JSON object.

    Returns ``None`` when the release does not publish a ``VISE-Manager-*.zip``
    asset yet (e.g. older releases before v1.0.0).
    """
    if not isinstance(data, Mapping):
        raise UpdateError("GitHub release response was not a JSON object")
    tag = _str_field(data.get("tag_name")).strip()
    if not tag:
        raise UpdateError("GitHub release is missing tag_name")
    version = tag[1:] if tag[:1] in ("v", "V") else tag
    version = version.strip()
    if not version or _parse_version(version) is None:
        raise UpdateError(f"GitHub release tag_name does not contain a valid version: {tag!r}")

    assets = data.get("assets")
    if not isinstance(assets, list):
        return None

    selected: Mapping[str, Any] | None = None
    checksums_url = ""
    for asset in assets:
        if not isinstance(asset, Mapping):
            continue
        name = _str_field(asset.get("name")).strip()
        if not name:
            continue
        if name == SHA256SUMS_NAME:
            checksums_url = _str_field(asset.get("browser_download_url")).strip()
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
        checksums_url=checksums_url,
        html_url=_str_field(data.get("html_url")),
        notes=_str_field(data.get("body")),
    )


def fetch_latest_manager_release(
    timeout: float = 15.0,
    opener: Callable[..., Any] | None = None,
) -> ManagerReleaseInfo | None:
    """Query GitHub for the latest VISE Manager app asset (or ``None`` if absent)."""
    request = urllib.request.Request(
        GITHUB_API_URL,
        headers={"Accept": "application/vnd.github+json", "User-Agent": USER_AGENT},
        method="GET",
    )
    try:
        response = (
            urllib.request.urlopen(request, timeout=timeout)
            if opener is None
            else opener.open(request, timeout=timeout)
        )
        payload = _read_response(response)
    except UpdateError:
        raise
    except urllib.error.HTTPError as exc:
        raise UpdateError(f"GitHub release lookup failed: HTTP {exc.code} {exc.reason}") from exc
    except urllib.error.URLError as exc:
        raise UpdateError(f"GitHub release lookup failed: {exc.reason}") from exc
    except Exception as exc:
        raise UpdateError(f"GitHub release lookup failed: {exc}") from exc

    if isinstance(payload, (bytes, bytearray)):
        try:
            text = bytes(payload).decode("utf-8-sig")
        except UnicodeError as exc:
            raise UpdateError(f"GitHub release response was not valid UTF-8: {exc}") from exc
    elif isinstance(payload, str):
        text = payload.lstrip("\ufeff")
    else:
        raise UpdateError("GitHub release response was empty")

    try:
        data = json.loads(text)
    except (ValueError, RecursionError) as exc:
        raise UpdateError(f"GitHub release response was not valid JSON: {exc}") from exc
    return parse_manager_release_payload(data)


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


def _download_url(url: str, timeout: float = DOWNLOAD_TIMEOUT) -> bytes:
    clean = (url or "").strip()
    if not clean:
        raise UpdateError("Download URL is missing.")
    request = urllib.request.Request(
        clean,
        headers={"User-Agent": USER_AGENT, "Accept": "application/octet-stream"},
        method="GET",
    )
    try:
        response = urllib.request.urlopen(request, timeout=timeout)
        data = _read_response(response)
    except Exception as exc:
        raise UpdateError(f"Download failed for {clean}: {exc}") from exc
    if not isinstance(data, (bytes, bytearray)) or not data:
        raise UpdateError(f"Download returned empty payload for {clean}")
    return bytes(data)


def _verify_asset_digest(asset_name: str, payload: bytes, checksums_raw: bytes) -> None:
    entries = _parse_checksums(checksums_raw)
    expected: str | None = None
    for digest, rel in entries:
        if Path(rel).name.lower() == asset_name.lower():
            expected = digest.lower()
            break
    if expected is None:
        raise UpdateError(f"{SHA256SUMS_NAME} does not list {asset_name}")
    actual = hashlib.sha256(payload).hexdigest().lower()
    if actual != expected:
        raise UpdateError(f"SHA-256 mismatch for {asset_name}")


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

        update_root = Path(work_dir) / "self-update"
        update_root.mkdir(parents=True, exist_ok=True)

        log(f"Downloading VISE Manager {release.version} ({release.asset_name})...")
        payload = (
            fetch_bytes(release)
            if fetch_bytes is not None
            else _download_url(release.asset_url)
        )
        if not isinstance(payload, (bytes, bytearray)) or not payload:
            raise UpdateError("Downloaded VISE Manager archive is empty.")
        payload = bytes(payload)

        if release.checksums_url:
            log(f"Verifying SHA-256 against {SHA256SUMS_NAME}...")
            checksums_raw = (
                fetch_checksums(release.checksums_url)
                if fetch_checksums is not None
                else _download_url(release.checksums_url)
            )
            _verify_asset_digest(release.asset_name, payload, checksums_raw)
        else:
            raise UpdateError(f"Release {release.tag} is missing {SHA256SUMS_NAME}; refusing unverified self-update.")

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
