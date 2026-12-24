"""Tests for VISE Mod Hub (vise.website) catalog browsing and SHA-256 verified installs."""

from __future__ import annotations

import hashlib
import json
import threading
from http.server import BaseHTTPRequestHandler, HTTPServer
from pathlib import Path

import pytest

from vise_manager import hub as hub_mod
from vise_manager.bridge import ManagerBridge
from vise_manager.models import RunnerInstall
from vise_manager.settings import DEFAULT_HUB_URL, ManagerSettings


def _start_mock_hub(mod_bytes: bytes, *, tamper_download: bool = False, bad_header_sha: str = ""):
    expected_sha = hashlib.sha256(mod_bytes).hexdigest()
    served_bytes = b"-- TAMPERED BYTES --" if tamper_download else mod_bytes

    class Handler(BaseHTTPRequestHandler):
        def log_message(self, _fmt, *_args):
            pass

        def do_GET(self):
            if self.path.startswith("/api/v1/manager/catalog"):
                body = json.dumps(
                    {
                        "schema": "vise.hub_catalog.v1",
                        "hub_url": f"http://127.0.0.1:{self.server.server_port}",
                        "page": 1,
                        "pages": 1,
                        "total": 1,
                        "items": [
                            {
                                "slug": "vice-tuner-suite",
                                "title": "Vice Custom Tuner Suite",
                                "summary": "In-game vehicle stance and tuning via VISE.",
                                "category": "tuning",
                                "mod_type": "script",
                                "tags": ["tuning", "luau"],
                                "featured": True,
                                "author": "letilav",
                                "author_display": "LetiLav",
                                "verified_author": True,
                                "latest_version": "1.4.2",
                                "min_vise_version": "1.0.0",
                                "target_build": "1.0.2.1",
                                "file_name": "vice_tuner_suite.luau",
                                "file_size": len(mod_bytes),
                                "sha256": expected_sha,
                                "downloads": 4820,
                                "likes": 612,
                                "risk_flags": [],
                                "cover_url": "/media/covers/tuner.png",
                                "download_url": "/api/v1/mods/vice-tuner-suite/download",
                                "page_url": "/mod/vice-tuner-suite",
                                "updated_at": "2026-12-24T12:00:00Z",
                            }
                        ],
                    }
                ).encode("utf-8")
                self.send_response(200)
                self.send_header("Content-Type", "application/json")
                self.send_header("Content-Length", str(len(body)))
                self.end_headers()
                self.wfile.write(body)
                return

            if self.path.startswith("/api/v1/mods/vice-tuner-suite/download"):
                self.send_response(200)
                self.send_header("Content-Type", "application/octet-stream")
                self.send_header("X-VISE-SHA256", bad_header_sha or expected_sha)
                self.send_header("Content-Length", str(len(served_bytes)))
                self.end_headers()
                self.wfile.write(served_bytes)
                return

            self.send_response(404)
            self.end_headers()

    srv = HTTPServer(("127.0.0.1", 0), Handler)
    th = threading.Thread(target=srv.serve_forever, daemon=True)
    th.start()
    return srv, f"http://127.0.0.1:{srv.server_port}", expected_sha


def test_normalize_hub_url_validation() -> None:
    assert hub_mod.normalize_hub_url("") == DEFAULT_HUB_URL
    assert hub_mod.normalize_hub_url("https://vise.website/") == "https://vise.website"
    assert hub_mod.normalize_hub_url("http://127.0.0.1:3419/") == "http://127.0.0.1:3419"
    with pytest.raises(hub_mod.HubError):
        hub_mod.normalize_hub_url("file:///C:/Windows/System32")
    with pytest.raises(hub_mod.HubError):
        hub_mod.normalize_hub_url("javascript:alert(1)")


def test_hub_catalog_and_verified_install_e2e(tmp_path: Path, make_runner) -> None:
    payload = b"-- Vice Tuner Suite v1.4.2\nprint('ok')\n"
    srv, url, sha = _start_mock_hub(payload)
    try:
        runner_dir = make_runner("bogdy_hub", version="1.0.0")
        install = RunnerInstall(id="r1", launcher="Bogdy", label="VIctory/Bogdy v3.0.0", runner_dir=runner_dir)
        settings_path = tmp_path / "settings.json"
        bridge = ManagerBridge(
            settings=ManagerSettings(hub_url=url),
            persist_settings=True,
            settings_path=settings_path,
            work_dir=tmp_path / "work",
            detect_fn=lambda _env=None: [install],
        )

        # Browse catalog before install -> installed is False
        cat = bridge.browse_hub_mods(query="tuner")
        assert cat["ok"] is True
        assert cat["total"] == 1
        item = cat["items"][0]
        assert item["slug"] == "vice-tuner-suite"
        assert item["sha256"] == sha
        assert item["installed"] is False
        assert item["download_url"] == f"{url}/api/v1/mods/vice-tuner-suite/download"

        # 1-click SHA-256 verified install
        res = bridge.install_hub_mod(
            item["slug"],
            item["download_url"],
            item["sha256"],
            item["file_name"],
            synchronous=True,
        )
        assert res["ok"] is True
        installed_script = runner_dir / "scripts" / "vice_tuner_suite.luau"
        assert installed_script.is_file()
        assert installed_script.read_bytes() == payload

        # Browse catalog after install -> installed flips to True!
        cat2 = bridge.browse_hub_mods()
        assert cat2["ok"] is True
        assert cat2["items"][0]["installed"] is True

        # Preferences update & persistence for hub_url
        pref = bridge.update_preferences({"hub_url": "https://staging.vise.website/"})
        assert pref["ok"] is True
        assert pref["state"]["settings"]["hub_url"] == "https://staging.vise.website"
        bad_pref = bridge.update_preferences({"hub_url": "ftp://bad.invalid"})
        assert bad_pref["ok"] is False
    finally:
        srv.shutdown()
        srv.server_close()


def test_hub_install_aborts_on_sha256_mismatch(tmp_path: Path, make_runner) -> None:
    payload = b"-- original clean script\n"
    srv, url, expected_sha = _start_mock_hub(payload, tamper_download=True)
    try:
        runner_dir = make_runner("bogdy_tamper", version="1.0.0")
        install = RunnerInstall(id="r1", launcher="Bogdy", label="VIctory/Bogdy v3.0.0", runner_dir=runner_dir)
        bridge = ManagerBridge(
            settings=ManagerSettings(hub_url=url),
            persist_settings=False,
            work_dir=tmp_path / "work",
            detect_fn=lambda _env=None: [install],
        )

        res = bridge.install_hub_mod(
            "vice-tuner-suite",
            f"{url}/api/v1/mods/vice-tuner-suite/download",
            expected_sha,
            "vice_tuner_suite.luau",
            synchronous=True,
        )
        assert res["ok"] is False
        assert "checksum mismatch" in res["error"].lower()
        assert not (runner_dir / "scripts" / "vice_tuner_suite.luau").exists()
    finally:
        srv.shutdown()
        srv.server_close()
