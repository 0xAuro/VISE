"""Tests for vise_manager.bundle (Contract 3)."""

from __future__ import annotations

import json
import zipfile
from datetime import datetime, timezone
from pathlib import Path

import pytest

from vise_manager.bundle import (
    DEFAULT_REPORT_SCHEMA,
    default_report_name,
    export_bug_report,
    sanitize_line,
    sanitize_text,
)
from vise_manager.models import LogTailError


# ---------------------------------------------------------------------------
# Sanitization
# ---------------------------------------------------------------------------


def test_sanitize_windows_home_paths() -> None:
    text = (
        "config loaded from C:\\Users\\Aryan\\AppData\\Local\\VIctoryBogdy\\launcher\\versions\\1.0.2.1\\vise.ini"
    )
    out = sanitize_text(text)
    assert out == (
        "config loaded from %USERPROFILE%\\AppData\\Local\\VIctoryBogdy\\launcher\\versions\\1.0.2.1\\vise.ini"
    )
    assert "Aryan" not in out

    assert sanitize_text("c:/users/aryan/AppData") == "%USERPROFILE%/AppData"
    assert sanitize_text("C:\\Users\\Bob") == "%USERPROFILE%"
    assert sanitize_text("D:\\USERS\\ALICE\\x") == "%USERPROFILE%\\x"

    multi = "C:\\Users\\Aryan\\a and C:\\Users\\Bob\\b"
    assert sanitize_text(multi) == "%USERPROFILE%\\a and %USERPROFILE%\\b"


def test_sanitize_posix_home_paths() -> None:
    assert sanitize_text("/home/deck/vise/log.txt") == "%USERPROFILE%/vise/log.txt"
    assert sanitize_text("/Users/alice/Library/x") == "%USERPROFILE%/Library/x"
    assert sanitize_text("path='/home/deck' ok") == "path='%USERPROFILE%' ok"


def test_sanitize_explicit_home(tmp_path: Path) -> None:
    home = tmp_path / "custom-home"
    home.mkdir()
    text = f"{home}\\vise.log and {home}/other.log"
    out = sanitize_text(text, home=home)
    assert out == "%USERPROFILE%\\vise.log and %USERPROFILE%/other.log"
    assert str(home) not in out
    # Does not eat a sibling directory sharing the prefix.
    synthetic_home = Path(r"F:\fake-profile\custom-home")
    assert (
        sanitize_text(
            r"F:\fake-profile\custom-home\a F:\fake-profile\custom-home2\b",
            home=synthetic_home,
        )
        == r"%USERPROFILE%\a F:\fake-profile\custom-home2\b"
    )


def test_sanitize_extra_secrets() -> None:
    text = "alpha s3cr3t.$+ beta s3cr3t.$+ gamma abcdef abc"
    out = sanitize_text(text, extra_secrets=["abc", "s3cr3t.$+", "abcdef"])
    assert out == "alpha REDACTED beta REDACTED gamma REDACTED REDACTED"
    assert sanitize_text(out, extra_secrets=["abc", "s3cr3t.$+", "abcdef"]) == out


def test_sanitize_credentials() -> None:
    text = "\n".join(
        [
            '[INFO] token = "ab#cd;ef"',
            "[INFO] token=abc123",
            "[DEBUG] Authorization: Bearer super-secret",
            "[DEBUG] authorization: Basic xyz",
            "[WARN] using Bearer tok_999",
            "[INFO] Authorization: Bearer second-token in log",
            "[INFO] access_token = zzz999",
            "[INFO] password=hidden",
        ]
    )
    out = sanitize_text(text)
    lines = out.splitlines()
    assert lines == [
        "[INFO] token = REDACTED",
        "[INFO] token=REDACTED",
        "[DEBUG] Authorization: REDACTED",
        "[DEBUG] authorization: REDACTED",
        "[WARN] using Bearer REDACTED",
        "[INFO] Authorization: REDACTED",
        "[INFO] access_token = REDACTED",
        "[INFO] password=REDACTED",
    ]
    for secret in ("ab#cd;ef", "abc123", "super-secret", "Basic xyz", "tok_999", "second-token", "zzz999", "hidden"):
        assert secret not in out
    # idempotent
    assert sanitize_text(out) == out


def test_sanitize_json_secret_fields() -> None:
    text = '{"token": "abc123", "password": "hunter2", "max_tokens": 5}'
    out = sanitize_text(text)
    assert out == '{"token": "REDACTED", "password": "REDACTED", "max_tokens": 5}'
    assert sanitize_text(out) == out


def test_sanitize_leaves_unrelated_text_untouched() -> None:
    text = "\n".join(
        [
            "[INFO] VISE 0.9.8 starting",
            "[INFO] loaded plugin 'vise-menu.asi'",
            "[DEBUG] max_tokens = 5",
            "[DEBUG] tokenizer = fast",
            "[INFO] no token here",
            "[INFO] [vitext-vfs] rescan complete: 3 patches",
        ]
    )
    assert sanitize_text(text) == text


def test_sanitize_idempotent_composite() -> None:
    text = (
        "C:\\Users\\Aryan\\AppData\\Local\\x\\vise.ini\n"
        "/home/deck/vise/log.txt\n"
        'token = "ab#cd;ef"\n'
        "Authorization: Bearer s3cr3t-token\n"
        "notes: /Users/alice/y\n"
    )
    once = sanitize_text(text)
    twice = sanitize_text(once)
    assert once == twice
    assert "Aryan" not in once
    assert "deck" not in once
    assert "alice" not in once
    assert "ab#cd;ef" not in once
    assert "s3cr3t-token" not in once
    assert "%USERPROFILE%" in once
    assert "REDACTED" in once


def test_sanitize_line_matches_sanitize_text() -> None:
    line = r"[ERROR] [vise-menu] failed for C:\Users\Aryan\Games\runner token = abc123"
    assert sanitize_line(line) == sanitize_text(line)
    assert "Aryan" not in sanitize_line(line)
    assert "abc123" not in sanitize_line(line)
    assert sanitize_line(line + "\r\n").endswith("\r\n")


# ---------------------------------------------------------------------------
# default_report_name
# ---------------------------------------------------------------------------


def test_default_report_name() -> None:
    now = datetime(2026, 1, 2, 3, 4, 5)
    assert (
        default_report_name(Path(r"C:\some\runner"), now)
        == "vise-report-runner-20260102-030405.zip"
    )
    assert (
        default_report_name(Path("foo/bar/"), now)
        == "vise-report-bar-20260102-030405.zip"
    )

    generated = default_report_name(Path("runner"))
    assert generated.startswith("vise-report-runner-")
    assert generated.endswith(".zip")
    stamp = generated[len("vise-report-runner-") : -len(".zip")]
    assert len(stamp) == 15
    assert stamp[8] == "-"


# ---------------------------------------------------------------------------
# export_bug_report
# ---------------------------------------------------------------------------


def _read_zip(path: Path) -> dict[str, bytes]:
    with zipfile.ZipFile(path) as archive:
        assert archive.testzip() is None
        return {info.filename: archive.read(info.filename) for info in archive.infolist()}


def _preset_json(preset_id: str, title: str, group: str, default_enabled: bool) -> str:
    return json.dumps(
        {
            "schema": "vise.xml_preset.v1",
            "id": preset_id,
            "title": title,
            "group": group,
            "default_enabled": default_enabled,
            "patches": [f"{preset_id}.vpatch.json"],
        },
        indent=2,
    )


def test_export_bug_report_basic(make_runner, tmp_path: Path) -> None:
    log_text = "\n".join(
        [
            "[INFO] VISE 0.9.8 starting",
            "[DEBUG] config loaded from C:\\Users\\Aryan\\AppData\\Local\\VIctoryBogdy\\launcher\\versions\\1.0.2.1\\vise.ini",
            "[INFO] [vise-vfs] rescan complete: 3 patches",
            "[WARN] [vise-vfs] patch 'wanted.vpatch.json' target not found yet",
            "[ERROR] [vise-menu] sample failure near C:\\Users\\Aryan\\Games\\runner",
            "[ERROR] [vise-luau] Authorization: Bearer topsecret123",
            '[WARN] [vise-launcher] token = "ab#cd;ef"',
            "[INFO] loaded plugin 'vise-menu.asi'",
        ]
    ) + "\n"
    runner = make_runner(
        "myrunner",
        log_text=log_text,
        extra_files={
            "plugins/.disabled/old.asi": b"asi:old",
            "scripts/.disabled/off.luau": "print('off')\n",
            "mods/patches/demo/preset.json": _preset_json(
                "demo", "Demo Preset", "graphics", True
            ),
            "mods/patches/other/preset.json": _preset_json(
                "other", "Other Preset", "ui", False
            ),
        },
    )
    now = datetime(2026, 1, 2, 3, 4, 5, tzinfo=timezone.utc)
    dest = tmp_path / "out" / "nested" / "report.zip"
    result = export_bug_report(
        runner,
        dest,
        now=now,
        app_version="9.9.9",
        extra_notes="see C:\\Users\\Aryan\\notes token = mynote-token",
    )

    assert result == dest
    assert dest.is_file()
    assert not (dest.parent / "report.zip.tmp").exists()
    assert list(dest.parent.glob("*.tmp")) == []

    contents = _read_zip(dest)
    assert list(contents.keys()) == ["vise.log", "vise-bundle.json", "report.json"]
    assert "vise.ini" not in contents

    # Raw vise.ini token must never leak into any archive entry.
    ini_text = (runner / "vise.ini").read_text(encoding="utf-8")
    assert "ab#cd;ef" in ini_text
    for payload in contents.values():
        assert b"ab#cd;ef" not in payload

    # Sanitized log copy
    bundle_log = contents["vise.log"].decode("utf-8")
    assert "Aryan" not in bundle_log
    assert "C:\\Users\\Aryan" not in bundle_log
    assert "%USERPROFILE%" in bundle_log
    assert "topsecret123" not in bundle_log
    assert "[ERROR] [vise-luau] Authorization: REDACTED" in bundle_log
    assert '[WARN] [vise-launcher] token = REDACTED' in bundle_log
    assert "[INFO] [vise-vfs] rescan complete: 3 patches" in bundle_log
    assert bundle_log.count("\n") == 8

    # Manifest copy preserved (no secrets in the default manifest)
    original_manifest = json.loads((runner / "vise-bundle.json").read_text(encoding="utf-8"))
    assert json.loads(contents["vise-bundle.json"].decode("utf-8")) == original_manifest

    report = json.loads(contents["report.json"].decode("utf-8"))
    assert report["schema"] == DEFAULT_REPORT_SCHEMA == "vise.report_bundle.v1"
    assert report["app_version"] == "9.9.9"
    assert report["generated_at"] == "2026-01-02T03:04:05Z"
    assert datetime.fromisoformat(
        report["generated_at"].replace("Z", "+00:00")
    ) == now
    assert str(runner.resolve()) not in report["runner_dir"]
    assert "Aryan" not in report["runner_dir"]
    assert "myrunner" in report["runner_dir"]

    assert report["log_summary"] == {
        "total": 8,
        "ERROR": 2,
        "WARN": 2,
        "INFO": 3,
        "DEBUG": 1,
        "TRACE": 0,
        "OTHER": 0,
    }
    assert report["bundled_manifest"]["schema"] == "vise.bundle_manifest.v1"
    assert report["bundled_manifest"]["version"] == "0.9.8"
    assert report["bundled_manifest"]["abi"] == "1.7"
    assert report["bundled_manifest"]["target_build"] == "1.0.2.1"

    assert set(report["active_plugins"]) == {
        "hello.asi",
        "vise-menu.asi",
        "vise-luau.asi",
    }
    assert report["disabled_plugins"] == ["old.asi"]
    assert report["active_scripts"] == ["example.luau"]
    assert report["disabled_scripts"] == ["off.luau"]

    presets = {entry["id"]: entry for entry in report["presets"]}
    assert set(presets) >= {"demo", "other"}
    assert presets["demo"] == {
        "id": "demo",
        "title": "Demo Preset",
        "enabled": True,
        "group": "graphics",
    }
    assert presets["other"] == {
        "id": "other",
        "title": "Other Preset",
        "enabled": False,
        "group": "ui",
    }
    assert report["preset_conflicts"] == 0
    assert "Aryan" not in report["notes"]
    assert "mynote-token" not in report["notes"]
    assert report["notes"] == "see %USERPROFILE%\\notes token = REDACTED"
    assert report["files"] == ["vise.log", "vise-bundle.json", "report.json"]


def test_export_missing_log_placeholder(make_runner, tmp_path: Path) -> None:
    runner = make_runner("nolog", with_log=False)
    dest = tmp_path / "nolog.zip"
    export_bug_report(runner, dest, now=datetime(2026, 1, 2, 3, 4, 5, tzinfo=timezone.utc))

    contents = _read_zip(dest)
    assert list(contents.keys()) == ["vise.log", "vise-bundle.json", "report.json"]
    log_text = contents["vise.log"].decode("utf-8")
    assert "vise.log" in log_text
    assert "not found" in log_text.lower()

    report = json.loads(contents["report.json"].decode("utf-8"))
    assert report["log_summary"]["total"] == 0
    assert all(value == 0 for value in report["log_summary"].values())


def test_export_missing_manifest(make_runner, tmp_path: Path) -> None:
    runner = make_runner("nomanifest")
    (runner / "vise-bundle.json").unlink()
    dest = tmp_path / "nomanifest.zip"
    export_bug_report(runner, dest)

    contents = _read_zip(dest)
    assert list(contents.keys()) == ["vise.log", "report.json"]
    report = json.loads(contents["report.json"].decode("utf-8"))
    assert report["bundled_manifest"] == {}
    assert report["files"] == ["vise.log", "report.json"]


def test_export_invalid_manifest_still_copied_sanitized(make_runner, tmp_path: Path) -> None:
    runner = make_runner("badmanifest")
    (runner / "vise-bundle.json").write_text(
        'not json but C:\\Users\\Aryan token = abc123\n', encoding="utf-8"
    )
    dest = tmp_path / "badmanifest.zip"
    export_bug_report(runner, dest)

    contents = _read_zip(dest)
    raw = contents["vise-bundle.json"].decode("utf-8")
    assert "Aryan" not in raw
    assert "abc123" not in raw
    assert "%USERPROFILE%" in raw
    assert "token = REDACTED" in raw
    report = json.loads(contents["report.json"].decode("utf-8"))
    assert report["bundled_manifest"] == {}
    assert "vise-bundle.json" in report["files"]


def test_export_sanitizes_manifest_values(make_runner, tmp_path: Path) -> None:
    runner = make_runner(
        "secretmanifest",
        manifest_override={"note": "path C:\\Users\\Aryan token = abc123"},
    )
    dest = tmp_path / "secretmanifest.zip"
    export_bug_report(runner, dest)

    contents = _read_zip(dest)
    raw_manifest = contents["vise-bundle.json"].decode("utf-8")
    assert "Aryan" not in raw_manifest
    assert "abc123" not in raw_manifest
    parsed_copy = json.loads(raw_manifest)
    assert "%USERPROFILE%" in parsed_copy["note"]
    assert "REDACTED" in parsed_copy["note"]

    report = json.loads(contents["report.json"].decode("utf-8"))
    note = report["bundled_manifest"]["note"]
    assert "Aryan" not in note
    assert "abc123" not in note
    assert "%USERPROFILE%" in note
    assert "REDACTED" in note


def test_export_manifest_with_auth_header_secret_stays_valid_json(
    make_runner, tmp_path: Path
) -> None:
    runner = make_runner(
        "authmanifest",
        manifest_override={"note": "Authorization: Bearer abc123"},
    )
    dest = tmp_path / "authmanifest.zip"
    export_bug_report(runner, dest)

    contents = _read_zip(dest)
    raw_manifest = contents["vise-bundle.json"].decode("utf-8")
    assert "abc123" not in raw_manifest
    parsed = json.loads(raw_manifest)
    assert parsed["note"] == "Authorization: REDACTED"

    report = json.loads(contents["report.json"].decode("utf-8"))
    assert report["bundled_manifest"]["note"] == "Authorization: REDACTED"


def test_export_log_limit(make_runner, tmp_path: Path) -> None:
    log_text = "\n".join(
        [
            "[INFO] line 1",
            "[DEBUG] line 2",
            "[INFO] line 3",
            "[WARN] line 4",
            "[ERROR] line 5 near C:\\Users\\Aryan",
        ]
    ) + "\n"
    runner = make_runner("limited", log_text=log_text)
    dest = tmp_path / "limited.zip"
    export_bug_report(runner, dest, log_limit=2)

    contents = _read_zip(dest)
    bundled_log = contents["vise.log"].decode("utf-8")
    assert bundled_log == "[WARN] line 4\n[ERROR] line 5 near %USERPROFILE%\n"
    report = json.loads(contents["report.json"].decode("utf-8"))
    assert report["log_summary"] == {
        "total": 2,
        "ERROR": 1,
        "WARN": 1,
        "INFO": 0,
        "DEBUG": 0,
        "TRACE": 0,
        "OTHER": 0,
    }


def test_export_atomic_replace_overwrites_existing(make_runner, tmp_path: Path) -> None:
    runner = make_runner("atomic", log_text="[INFO] first version\n")
    dest = tmp_path / "reports" / "report.zip"

    export_bug_report(runner, dest)
    with zipfile.ZipFile(dest) as archive:
        assert "first version" in archive.read("vise.log").decode("utf-8")

    (runner / "vise.log").write_text("[INFO] second version\n", encoding="utf-8")
    export_bug_report(runner, dest)
    with zipfile.ZipFile(dest) as archive:
        assert "second version" in archive.read("vise.log").decode("utf-8")
        assert "first version" not in archive.read("vise.log").decode("utf-8")
    assert list(dest.parent.glob("*.tmp")) == []


def test_export_missing_runner_raises(tmp_path: Path) -> None:
    dest = tmp_path / "nope.zip"
    with pytest.raises(LogTailError):
        export_bug_report(tmp_path / "does-not-exist", dest)
    assert not dest.exists()
    assert not dest.with_name(dest.name + ".tmp").exists()
