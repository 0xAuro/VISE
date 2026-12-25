"""Tests for VISE Manager self-auto-updater."""

from __future__ import annotations

import hashlib
import io
import json
import urllib.error
import zipfile
from pathlib import Path
from unittest.mock import Mock

import pytest

from vise_manager.models import UpdateError
from vise_manager.self_update import (
    MANAGER_EXE_NAME,
    ManagerReleaseInfo,
    fetch_latest_manager_release,
    is_manager_update_available,
    parse_manager_release_payload,
    stage_manager_update,
)
from vise_manager.updater import GITHUB_API_URL


def _manager_mirror_release(hub_url: str, archive: bytes, sums: bytes) -> dict:
    return {
        "tag_name": "v1.0.1",
        "name": "VISE 1.0.1",
        "body": "Bug fixes",
        "published_at": "2026-12-25T00:00:00.000Z",
        "html_url": f"{hub_url}/releases/v1.0.1",
        "draft": False,
        "prerelease": False,
        "assets": [
            {
                "name": name,
                "size": len(payload),
                "sha256": hashlib.sha256(payload).hexdigest(),
                "content_type": content_type,
                "browser_download_url": f"{hub_url}/api/v1/releases/v1.0.1/{name}",
            }
            for name, payload, content_type in (
                ("VISE-Manager-1.0.1-windows-x64.zip", archive, "application/zip"),
                ("SHA256SUMS.txt", sums, "text/plain; charset=utf-8"),
            )
        ],
    }


def _response(payload: bytes, digest: str | None = None) -> io.BytesIO:
    response = io.BytesIO(payload)
    response.headers = {} if digest is None else {"X-Release-SHA256": digest}
    return response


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

    opener = Mock()
    opener.open.side_effect = [_response(payload)]
    rel = fetch_latest_manager_release(opener=opener, hub_url="https://mirror.example")
    assert rel is not None and rel.version == "1.2.0"
    assert rel.source == "github"
    opener.open.assert_called_once()
    assert opener.open.call_args.args[0].full_url == GITHUB_API_URL


@pytest.mark.parametrize("failure", [403, 404, 451, 500, 503, urllib.error.URLError("offline"), TimeoutError()])
def test_fetch_latest_manager_release_falls_back_to_configured_hub(failure) -> None:
    hub_url = "https://mirror.example"
    data = _manager_mirror_release(hub_url, b"archive", b"sums")
    if isinstance(failure, int):
        failure = urllib.error.HTTPError(GITHUB_API_URL, failure, "unavailable", None, None)
    opener = Mock()
    opener.open.side_effect = [failure, _response(json.dumps(data).encode())]

    release = fetch_latest_manager_release(timeout=8.0, opener=opener, hub_url=hub_url + "/")

    assert release is not None and release.source == "mirror"
    assert release.tag == "v1.0.1" and release.version == "1.0.1"
    assert release.asset_size == len(b"archive")
    assert release.notes == "Bug fixes"
    assert release.sha256 == data["assets"][0]["sha256"]
    assert release.checksums_sha256 == data["assets"][1]["sha256"]
    calls = opener.open.call_args_list
    assert [call.args[0].full_url for call in calls] == [GITHUB_API_URL, hub_url + "/api/v1/releases/latest"]
    assert [call.kwargs["timeout"] for call in calls] == [8.0, 8.0]
    assert calls[1].args[0].get_header("Accept") == "application/json"


def test_fetch_latest_manager_release_keeps_github_response_without_manager_asset() -> None:
    opener = Mock()
    opener.open.side_effect = [_response(b'{"tag_name":"v1.0.1","assets":[]}')]

    assert fetch_latest_manager_release(opener=opener) is None
    opener.open.assert_called_once()


def test_fetch_latest_manager_release_unauthorized_does_not_fall_back() -> None:
    opener = Mock()
    opener.open.side_effect = [urllib.error.HTTPError(GITHUB_API_URL, 401, "unauthorized", None, None)]

    with pytest.raises(UpdateError, match="HTTP 401"):
        fetch_latest_manager_release(opener=opener)
    opener.open.assert_called_once()


@pytest.mark.parametrize(
    ("case", "error"),
    [
        ("matching", None),
        ("zip-mismatch", "SHA-256 mismatch for VISE-Manager"),
        ("sums-mismatch", "SHA-256 mismatch for SHA256SUMS.txt"),
        ("sums-line", "in SHA256SUMS.txt"),
        ("untrusted-url", "outside its allowed source"),
    ],
)
def test_stage_manager_update_verifies_mirror_download(tmp_path, monkeypatch, case, error) -> None:
    install_dir = tmp_path / "app"
    install_dir.mkdir()
    (install_dir / MANAGER_EXE_NAME).write_bytes(b"old exe")
    work_dir = tmp_path / "work"
    hub_url = "https://mirror.example"
    archive = _make_manager_zip({MANAGER_EXE_NAME: b"MZ new exe"})
    expected = "0" * 64 if case == "sums-line" else hashlib.sha256(archive).hexdigest()
    sums = f"{expected}  VISE-Manager-1.0.1-windows-x64.zip\n".encode()
    data = _manager_mirror_release(hub_url, archive, sums)
    asset, checksums = data["assets"]
    if case == "untrusted-url":
        asset["browser_download_url"] = "https://other.example/api/v1/releases/v1.0.1/archive.zip"
    lookup = Mock()
    lookup.open.side_effect = [urllib.error.URLError("offline"), _response(json.dumps(data).encode())]
    release = fetch_latest_manager_release(opener=lookup, hub_url=hub_url)
    assert release is not None

    downloads = Mock()
    downloads.open.side_effect = [
        _response(archive + b"changed" if case == "zip-mismatch" else archive, asset["sha256"]),
        _response(sums + b"changed" if case == "sums-mismatch" else sums, checksums["sha256"]),
    ]
    monkeypatch.setattr("urllib.request.build_opener", lambda _handler: downloads)

    result = stage_manager_update(release, install_dir=install_dir, work_dir=work_dir)

    assert (install_dir / MANAGER_EXE_NAME).read_bytes() == b"old exe"
    if error is None:
        assert result.ok and result.relaunch_required
        assert (result.staged_dir / MANAGER_EXE_NAME).read_bytes() == b"MZ new exe"
        assert [call.args[0].full_url for call in downloads.open.call_args_list] == [
            release.asset_url, release.checksums_url,
        ]
    else:
        assert not result.ok and error in result.error
        assert result.staged_dir is None and result.helper_script is None
        assert not list(work_dir.rglob("*"))
        if case == "untrusted-url":
            downloads.open.assert_not_called()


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
