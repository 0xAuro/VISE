"""Tests for VISE Manager self-auto-updater."""

from __future__ import annotations

import hashlib
import io
import json
import zipfile
from pathlib import Path

import pytest

from vise_manager.self_update import (
    MANAGER_EXE_NAME,
    ManagerReleaseInfo,
    fetch_latest_manager_release,
    is_manager_update_available,
    parse_manager_release_payload,
    stage_manager_update,
)


def _make_manager_zip(entries: dict[str, bytes]) -> bytes:
    buf = io.BytesIO()
    with zipfile.ZipFile(buf, "w", compression=zipfile.ZIP_DEFLATED) as zf:
        for name, data in entries.items():
            zf.writestr(name, data)
    return buf.getvalue()


def test_parse_manager_release_payload_and_version_check() -> None:
    # Older release without VISE-Manager asset returns None cleanly.
    older = {
        "tag_name": "v0.9.10",
        "assets": [
            {
                "name": "VISE-Runner-Bundle-0.9.10-windows-x64.zip",
                "browser_download_url": "https://example.invalid/bundle.zip",
                "size": 123,
            }
        ],
    }
    assert parse_manager_release_payload(older) is None

    v101 = {
        "tag_name": "v1.0.1",
        "html_url": "https://github.com/letilav0/VISE/releases/tag/v1.0.1",
        "body": "Bug fixes",
        "assets": [
            {
                "name": "SHA256SUMS.txt",
                "browser_download_url": "https://example.invalid/SHA256SUMS.txt",
            },
            {
                "name": "VISE-Manager-1.0.1-windows-x64.zip",
                "browser_download_url": "https://example.invalid/VISE-Manager-1.0.1-windows-x64.zip",
                "size": 42000,
            },
        ],
    }
    info = parse_manager_release_payload(v101)
    assert info is not None
    assert info.version == "1.0.1"
    assert info.checksums_url == "https://example.invalid/SHA256SUMS.txt"
    assert is_manager_update_available("1.0.0", info) is True
    assert is_manager_update_available("1.0.1", info) is False
    assert is_manager_update_available("1.1.0", info) is False


def test_fetch_latest_manager_release_injectable_opener() -> None:
    payload = json.dumps(
        {
            "tag_name": "v1.2.0",
            "assets": [
                {
                    "name": "VISE-Manager-1.2.0-windows-x64.zip",
                    "browser_download_url": "https://example.invalid/mgr.zip",
                    "size": 500,
                },
                {
                    "name": "SHA256SUMS.txt",
                    "browser_download_url": "https://example.invalid/sums.txt",
                },
            ],
        }
    ).encode("utf-8")

    class _FakeResp:
        def __enter__(self):
            return self

        def __exit__(self, *args):
            return False

        def read(self) -> bytes:
            return payload

    class _FakeOpener:
        def open(self, _req, timeout=None):
            return _FakeResp()

    rel = fetch_latest_manager_release(opener=_FakeOpener())
    assert rel is not None and rel.version == "1.2.0"


def test_stage_manager_update_verifies_sha256_and_writes_helper(tmp_path: Path) -> None:
    install_dir = tmp_path / "app"
    install_dir.mkdir()
    (install_dir / MANAGER_EXE_NAME).write_bytes(b"old exe")
    work_dir = tmp_path / "work"

    zip_bytes = _make_manager_zip(
        {
            "VISE-Manager/VISE-Manager.exe": b"MZ new exe",
            "VISE-Manager/_internal/app.dat": b"payload",
        }
    )
    digest = hashlib.sha256(zip_bytes).hexdigest()
    sums = f"{digest}  VISE-Manager-1.0.1-windows-x64.zip\n".encode("utf-8")

    release = ManagerReleaseInfo(
        tag="v1.0.1",
        version="1.0.1",
        asset_name="VISE-Manager-1.0.1-windows-x64.zip",
        asset_url="https://example.invalid/mgr.zip",
        checksums_url="https://example.invalid/SHA256SUMS.txt",
    )

    # Bad digest is rejected.
    bad = stage_manager_update(
        release,
        install_dir=install_dir,
        work_dir=work_dir,
        fetch_bytes=lambda _r: zip_bytes,
        fetch_checksums=lambda _u: ("0" * 64 + "  VISE-Manager-1.0.1-windows-x64.zip\n").encode(),
        pid=4321,
    )
    assert bad.ok is False
    assert bad.error is not None and "SHA-256 mismatch" in bad.error

    # Valid digest stages files and generates apply-update.cmd.
    ok = stage_manager_update(
        release,
        install_dir=install_dir,
        work_dir=work_dir,
        fetch_bytes=lambda _r: zip_bytes,
        fetch_checksums=lambda _u: sums,
        pid=4321,
    )
    assert ok.ok is True, ok.error
    assert ok.relaunch_required is True
    assert ok.staged_dir is not None
    assert (ok.staged_dir / MANAGER_EXE_NAME).read_bytes() == b"MZ new exe"
    assert (ok.staged_dir / "_internal" / "app.dat").read_bytes() == b"payload"
    assert ok.helper_script is not None and ok.helper_script.is_file()
    cmd_text = ok.helper_script.read_text(encoding="utf-8")
    assert "TARGET_PID=4321" in cmd_text
    assert "robocopy" in cmd_text


def test_stage_manager_update_rejects_traversal_and_missing_exe(tmp_path: Path) -> None:
    install_dir = tmp_path / "app"
    install_dir.mkdir()
    work_dir = tmp_path / "work"

    evil_zip = _make_manager_zip({"../escape.exe": b"bad"})
    evil_sums = f"{hashlib.sha256(evil_zip).hexdigest()}  VISE-Manager-1.0.1-windows-x64.zip\n".encode()
    release = ManagerReleaseInfo(
        tag="v1.0.1",
        version="1.0.1",
        asset_name="VISE-Manager-1.0.1-windows-x64.zip",
        asset_url="https://example.invalid/mgr.zip",
        checksums_url="https://example.invalid/SHA256SUMS.txt",
    )
    res = stage_manager_update(
        release,
        install_dir=install_dir,
        work_dir=work_dir,
        fetch_bytes=lambda _r: evil_zip,
        fetch_checksums=lambda _u: evil_sums,
    )
    assert res.ok is False and res.error is not None and "traversal" in res.error.lower()

    no_exe_zip = _make_manager_zip({"VISE-Manager/readme.txt": b"hi"})
    no_exe_sums = f"{hashlib.sha256(no_exe_zip).hexdigest()}  VISE-Manager-1.0.1-windows-x64.zip\n".encode()
    res2 = stage_manager_update(
        release,
        install_dir=install_dir,
        work_dir=work_dir,
        fetch_bytes=lambda _r: no_exe_zip,
        fetch_checksums=lambda _u: no_exe_sums,
    )
    assert res2.ok is False and res2.error is not None and MANAGER_EXE_NAME in res2.error
