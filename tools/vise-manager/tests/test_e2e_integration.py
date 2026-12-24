"""End-to-end integration flow across the real VISE Manager backend modules.

Uses only the public APIs documented in ARCHITECTURE.md and a fake runner built
under pytest's ``tmp_path`` by the ``make_runner`` fixture. Fully offline.
"""

from __future__ import annotations

import json
import os
import re
import subprocess
import sys
import zipfile
from datetime import datetime, timezone
from pathlib import Path

import pytest

from vise_manager import APP_VERSION
from vise_manager.bundle import (
    DEFAULT_REPORT_SCHEMA,
    default_report_name,
    export_bug_report,
    sanitize_text,
)
from vise_manager.ini_edit import parse_ini, set_ini_value
from vise_manager.log_tail import LogTailer, filter_lines, log_summary, parse_log_line
from vise_manager.models import ModToggleError, RunnerError
from vise_manager.mods import (
    is_proxy_enabled,
    list_plugins,
    list_scripts,
    set_proxy_enabled,
    toggle_plugin,
    toggle_script,
)
from vise_manager.presets import (
    detect_patch_conflicts,
    patch_conflicts,
    scan_presets,
    set_preset_enabled,
)
from vise_manager.runners import (
    add_custom_runner,
    detect_runners,
    find_runner_exe,
    inspect_install,
)

ROOT = Path(__file__).resolve().parents[1]

E2E_INI = """\
# VISE configuration - user comment, keep me!
; another comment style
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

QUIET_PRESET = {
    "schema": "vise.xml_preset.v1",
    "id": "quiet-wanted",
    "title": "Quiet Wanted",
    "description": "Keeps the wanted level at zero.",
    "group": "wanted-witness",
    "conflicts_with": ["loud-wanted"],
    "default_enabled": True,
    "patches": ["quiet.vpatch.json"],
}

QUIET_PATCH = {
    "schema": "vise.xml_patch.v1",
    "mod": "quiet-wanted",
    "priority": 100,
    "target": "common:/data/tune/wanted.meta",
    "ops": [
        {"op": "set_text", "path": "WitnessInformation/NumWitnesses", "value": "0"},
    ],
}

LOUD_PRESET = {
    "schema": "vise.xml_preset.v1",
    "id": "loud-wanted",
    "title": "Loud Wanted",
    "description": "Maxes out the wanted level.",
    "group": "wanted-witness",
    "conflicts_with": ["quiet-wanted"],
    "default_enabled": False,
    "patches": ["loud.vpatch.json"],
}

LOUD_PATCH = {
    "schema": "vise.xml_patch.v1",
    "mod": "loud-wanted",
    "priority": 110,
    "target": "common:/data/tune/wanted.meta",
    "ops": [
        {"op": "set_text", "path": "WitnessInformation/NumWitnesses", "value": "4"},
    ],
}

DRIFT_PRESET = {
    "schema": "vise.xml_preset.v1",
    "id": "drift",
    "title": "Arcade Drift",
    "description": "Scales handling values.",
    "default_enabled": False,
    "patches": ["handling.vpatch.json"],
}

DRIFT_PATCH = {
    "schema": "vise.xml_patch.v1",
    "mod": "drift",
    "priority": 200,
    "target": "common:/data/handling.meta",
    "ops": [
        {
            "op": "scale_attr",
            "path": "CHandlingData/fInitialDriveMaxFlatVel",
            "attr": "value",
            "factor": 1.15,
        },
    ],
}

# A standalone .vpatch.json that is not declared by any preset; always active.
STANDALONE_PATCH = {
    "schema": "vise.xml_patch.v1",
    "mod": "standalone-tune",
    "priority": 50,
    "target": "common:/data/tune/wanted.meta",
    "ops": [
        {"op": "set_text", "path": "WitnessInformation/NumWitnesses", "value": "2"},
    ],
}


def _log_text() -> str:
    home = Path.home()
    lines = [
        "[INFO] VISE 0.9.8 starting",
        "[INFO] matched target image: build='1.0.2.1'",
        (
            "[DEBUG] config loaded from "
            + str(
                home
                / "AppData"
                / "Local"
                / "VIctoryBogdy"
                / "launcher"
                / "versions"
                / "1.0.2.1"
                / "vise.ini"
            )
        ),
        "[INFO] [vise-vfs] rescan complete: 3 patches",
        "[WARN] [vise-vfs] patch 'wanted.vpatch.json' target not found yet",
        "[ERROR] [vise-menu] sample failure near " + str(home / "Games" / "runner"),
        "[INFO] loaded plugin 'vise-menu.asi'",
        "[INFO] [dev_bridge] token = super-secret-token",
        "[WARN] [updater] Authorization: Bearer sk-live-secret",
    ]
    return "\n".join(lines) + "\n"


def _basenames(values: object) -> list[str]:
    if not isinstance(values, (list, tuple)):
        return []
    names: list[str] = []
    for value in values:
        if isinstance(value, str):
            raw = value
        elif isinstance(value, dict):
            raw = str(value.get("name") or value.get("path") or "")
        else:
            raw = str(value)
        if raw:
            names.append(raw.replace("\\", "/").rsplit("/", 1)[-1])
    return names


@pytest.fixture()
def runner(make_runner):
    """A realistic fake runner with ini, plugins/scripts (incl. disabled), presets and log."""
    extra = {
        "plugins/extra.asi": b"asi:extra",
        "plugins/.disabled/old.asi": b"asi:old",
        "scripts/second.luau": "print('second')\n",
        "scripts/.disabled/off.luau": "print('off')\n",
        "scripts/lib/helper.luau": "return {}\n",
        "mods/patches/quiet-wanted/preset.json": json.dumps(QUIET_PRESET, indent=2) + "\n",
        "mods/patches/quiet-wanted/quiet.vpatch.json": json.dumps(QUIET_PATCH, indent=2) + "\n",
        "mods/patches/loud-wanted/preset.json": json.dumps(LOUD_PRESET, indent=2) + "\n",
        "mods/patches/loud-wanted/loud.vpatch.json": json.dumps(LOUD_PATCH, indent=2) + "\n",
        "mods/patches/drift/preset.json": json.dumps(DRIFT_PRESET, indent=2) + "\n",
        "mods/patches/drift/handling.vpatch.json": json.dumps(DRIFT_PATCH, indent=2) + "\n",
        "mods/patches/standalone.vpatch.json": json.dumps(STANDALONE_PATCH, indent=2) + "\n",
    }
    return make_runner(
        "runner",
        ini_text=E2E_INI,
        log_text=_log_text(),
        extra_files=extra,
    )


def test_full_end_to_end_flow(runner: Path, tmp_path: Path) -> None:
    mods_root = runner / "mods"

    # 1. Inspect the runner install -------------------------------------------------
    install = inspect_install(runner)
    assert install.error is None
    assert install.version == "0.9.8"
    assert install.abi == "1.7"
    assert install.target_build == "1.0.2.1"
    assert install.platform == "windows-x64"
    assert install.enabled is True
    assert install.has_ini is True
    assert install.has_log is True
    assert install.plugin_count == 4
    assert install.disabled_plugin_count == 1
    assert install.script_count == 2
    assert install.disabled_script_count == 1

    exe = find_runner_exe(runner)
    assert exe is not None and Path(exe).name == "larp.exe"

    # 2. Edit vise.ini while preserving comments/formatting ------------------------
    ini_path = runner / "vise.ini"
    original = ini_path.read_text(encoding="utf-8")
    doc = parse_ini(original)
    assert doc.value("vise", "tick_hz") == "60"
    assert doc.value("vise", "log_level") == "info"
    assert doc.value("dev_bridge", "token") == "ab#cd;ef"
    assert {"vise", "luau", "dev_bridge"} <= set(doc.sections())

    edited = doc.set_value("vise", "tick_hz", "120")
    assert set_ini_value(original, "vise", "tick_hz", "120") == edited
    old_lines = original.splitlines(keepends=True)
    new_lines = edited.splitlines(keepends=True)
    assert len(old_lines) == len(new_lines)
    changed = [i for i, (a, b) in enumerate(zip(old_lines, new_lines)) if a != b]
    assert len(changed) == 1
    assert new_lines[changed[0]].strip() == "tick_hz = 120"
    assert "# VISE configuration - user comment, keep me!" in edited
    assert "enable_overlay = true   # overlay on by default" in edited
    assert 'token = "ab#cd;ef"' in edited

    quoted = parse_ini(edited).set_value("dev_bridge", "token", "new#secret;value")
    reparsed = parse_ini(quoted)
    assert reparsed.value("dev_bridge", "token") == "new#secret;value"
    assert reparsed.value("vise", "tick_hz") == "120"
    assert "# VISE configuration - user comment, keep me!" in quoted

    # Atomic save (temp + replace) as the UI does.
    tmp_ini = ini_path.with_name("vise.ini.tmp")
    tmp_ini.write_text(quoted, encoding="utf-8", newline="")
    os.replace(tmp_ini, ini_path)
    saved = ini_path.read_text(encoding="utf-8")
    assert parse_ini(saved).value("vise", "tick_hz") == "120"
    assert "# VISE configuration - user comment, keep me!" in saved

    # 3. Toggle plugins, scripts and the proxy -------------------------------------
    plugins = {item.name: item for item in list_plugins(runner)}
    assert set(plugins) == {
        "hello.asi",
        "vise-menu.asi",
        "vise-luau.asi",
        "extra.asi",
        "old.asi",
    }
    assert plugins["extra.asi"].enabled is True
    assert plugins["old.asi"].enabled is False

    toggled = toggle_plugin(runner, "extra.asi", False)
    assert toggled.name == "extra.asi"
    assert toggled.enabled is False
    assert (runner / "plugins" / ".disabled" / "extra.asi").is_file()
    assert not (runner / "plugins" / "extra.asi").exists()
    assert {p.name: p.enabled for p in list_plugins(runner)}["extra.asi"] is False

    toggled = toggle_plugin(runner, "extra.asi", True)
    assert toggled.enabled is True
    assert (runner / "plugins" / "extra.asi").is_file()
    assert not (runner / "plugins" / ".disabled" / "extra.asi").exists()

    with pytest.raises(ModToggleError):
        toggle_plugin(runner, "../vise_core.dll", True)
    assert (runner / "vise_core.dll").is_file()

    scripts = {item.name: item for item in list_scripts(runner)}
    # scripts/lib/** modules must not be listed.
    assert set(scripts) == {"example.luau", "second.luau", "off.luau"}
    assert scripts["second.luau"].enabled is True
    assert scripts["off.luau"].enabled is False

    toggled_script = toggle_script(runner, "second.luau", False)
    assert toggled_script.name == "second.luau"
    assert toggled_script.enabled is False
    assert (runner / "scripts" / ".disabled" / "second.luau").is_file()
    assert toggle_script(runner, "second.luau", True).enabled is True
    assert (runner / "scripts" / "second.luau").is_file()

    assert is_proxy_enabled(runner) is True
    assert set_proxy_enabled(runner, False) is False
    assert (runner / "xinput1_4.dll.off").is_file()
    assert not (runner / "xinput1_4.dll").exists()
    assert set_proxy_enabled(runner, True) is True
    assert (runner / "xinput1_4.dll").is_file()
    assert not (runner / "xinput1_4.dll.off").exists()

    # 4. Presets, radio group and conflict detection --------------------------------
    presets = {preset.id: preset for preset in scan_presets(mods_root)}
    assert set(presets) == {"quiet-wanted", "loud-wanted", "drift"}
    assert presets["quiet-wanted"].enabled is True
    assert presets["loud-wanted"].enabled is False
    assert presets["drift"].enabled is False
    assert presets["quiet-wanted"].group == "wanted-witness"
    assert presets["loud-wanted"].group == "wanted-witness"
    assert presets["drift"].group == ""
    assert presets["quiet-wanted"].relative_dir == "patches/quiet-wanted"
    assert presets["quiet-wanted"].missing_patches == []
    assert presets["loud-wanted"].conflicts_with == ["quiet-wanted"]

    conflicts_all = detect_patch_conflicts(mods_root)
    # tools/vpatch_check.py semantics: each writer is compared with the
    # immediately preceding writer for the same (path, field), so in sorted
    # load order (standalone-tune 50, quiet-wanted 100, loud-wanted 110) the
    # pairs are standalone/quiet and quiet/loud.
    assert [(c.mod_a, c.mod_b) for c in conflicts_all] == [
        ("standalone-tune", "quiet-wanted"),
        ("quiet-wanted", "loud-wanted"),
    ]
    for conflict in conflicts_all:
        assert conflict.target == "common:/data/tune/wanted.meta"
        assert conflict.path == "WitnessInformation/NumWitnesses"
        assert conflict.field == "#text"
        assert conflict.detail == "set_text"

    conflicts_enabled = detect_patch_conflicts(mods_root, enabled_only=True)
    assert [(c.mod_a, c.mod_b) for c in conflicts_enabled] == [
        ("standalone-tune", "quiet-wanted")
    ]

    docs = [
        (
            "mods/patches/quiet-wanted/quiet.vpatch.json",
            json.loads((mods_root / "patches" / "quiet-wanted" / "quiet.vpatch.json").read_text(encoding="utf-8")),
        ),
        (
            "mods/patches/loud-wanted/loud.vpatch.json",
            json.loads((mods_root / "patches" / "loud-wanted" / "loud.vpatch.json").read_text(encoding="utf-8")),
        ),
        (
            "mods/patches/standalone.vpatch.json",
            json.loads((mods_root / "patches" / "standalone.vpatch.json").read_text(encoding="utf-8")),
        ),
    ]
    direct_conflicts = patch_conflicts(docs)
    assert [(c.mod_a, c.mod_b) for c in direct_conflicts] == [
        ("standalone-tune", "quiet-wanted"),
        ("quiet-wanted", "loud-wanted"),
    ]

    refreshed = {preset.id: preset for preset in set_preset_enabled(mods_root, "loud-wanted", True)}
    assert refreshed["loud-wanted"].enabled is True
    assert refreshed["quiet-wanted"].enabled is False
    assert refreshed["drift"].enabled is False

    state_path = mods_root / ".vise_presets.json"
    assert state_path.is_file()
    raw_state = state_path.read_text(encoding="utf-8")
    state = json.loads(raw_state)
    assert state["schema"] == "vise.xml_preset_state.v1"
    assert state["enabled"]["loud-wanted"] is True
    assert state["enabled"]["quiet-wanted"] is False
    assert list(state["enabled"]) == sorted(state["enabled"])
    assert ", " not in raw_state
    assert '": ' not in raw_state

    rescanned = {preset.id: preset for preset in scan_presets(mods_root)}
    assert rescanned["loud-wanted"].enabled is True
    assert rescanned["quiet-wanted"].enabled is False

    # 5. Tail and filter the log ---------------------------------------------------
    log_path = runner / "vise.log"
    tailer = LogTailer(log_path)
    initial = tailer.poll()
    assert len(initial) == 9
    assert [line.number for line in initial] == list(range(1, 10))
    assert [line.level for line in initial] == [
        "INFO",
        "INFO",
        "DEBUG",
        "INFO",
        "WARN",
        "ERROR",
        "INFO",
        "INFO",
        "WARN",
    ]
    assert initial[3].plugin == "vise-vfs"
    assert initial[4].plugin == "vise-vfs"
    assert initial[5].plugin == "vise-menu"
    assert "rescan complete" in initial[3].message

    parsed = parse_log_line("[ERROR] [vise-menu] boom", 42)
    assert parsed.number == 42
    assert parsed.level == "ERROR"
    assert parsed.plugin == "vise-menu"
    assert "boom" in parsed.message

    with log_path.open("a", encoding="utf-8", newline="") as handle:
        handle.write("[WARN] [vise-vfs] hot reload detected\n")
    appended = tailer.poll()
    assert len(appended) == 1
    assert appended[0].number == 10
    assert appended[0].level == "WARN"
    assert appended[0].plugin == "vise-vfs"
    assert "hot reload detected" in appended[0].raw

    # Partial last line is buffered until the newline arrives.
    with log_path.open("a", encoding="utf-8", newline="") as handle:
        handle.write("[ERROR] [vise-luau] partial line")
    assert tailer.poll() == []
    with log_path.open("a", encoding="utf-8", newline="") as handle:
        handle.write(" complete\n")
    completed = tailer.poll()
    assert len(completed) == 1
    assert completed[0].raw == "[ERROR] [vise-luau] partial line complete"
    assert completed[0].level == "ERROR"
    assert completed[0].plugin == "vise-luau"

    tail = tailer.read_tail(max_lines=3)
    assert len(tail) == 3
    assert tail[-1].number == 11
    assert tail[-1].raw == "[ERROR] [vise-luau] partial line complete"

    all_lines = LogTailer(log_path).read_tail(1000)
    assert len(all_lines) == 11
    assert [line.number for line in filter_lines(all_lines, levels={"warn"})] == [5, 9, 10]
    assert [line.number for line in filter_lines(all_lines, plugins={"vise-vfs"})] == [4, 5, 10]
    assert [line.number for line in filter_lines(all_lines, search="wanted.vpatch.json")] == [5]
    assert [line.number for line in filter_lines(all_lines, search=r"patch '.*' target", regex=True)] == [5]

    try:
        bad_regex = filter_lines(all_lines, search="(", regex=True)
    except Exception as exc:  # invalid regex: either empty result or LogTailError
        assert exc.__class__.__name__ == "LogTailError"
    else:
        assert bad_regex == []

    assert log_summary(all_lines) == {
        "total": 11,
        "ERROR": 2,
        "WARN": 3,
        "INFO": 5,
        "DEBUG": 1,
        "TRACE": 0,
        "OTHER": 0,
    }

    # 6. Export and verify the sanitized bug report bundle -------------------------
    now = datetime(2026, 12, 24, 12, 0, 0, tzinfo=timezone.utc)
    report_name = default_report_name(runner, now=now)
    assert report_name == "vise-report-runner-20261224-120000.zip"

    dest = tmp_path / "reports" / report_name
    exported = export_bug_report(runner, dest, now=now, extra_notes="e2e note")
    assert Path(exported) == dest
    assert dest.is_file()

    with zipfile.ZipFile(dest) as archive:
        names = set(archive.namelist())
        assert {"vise.log", "vise-bundle.json", "report.json"} <= names
        assert "vise.ini" not in names

        log_text = archive.read("vise.log").decode("utf-8")
        manifest = json.loads(archive.read("vise-bundle.json").decode("utf-8"))
        report = json.loads(archive.read("report.json").decode("utf-8"))

    home = Path.home()
    assert str(home) not in log_text
    assert "%USERPROFILE%" in log_text
    assert "super-secret-token" not in log_text
    assert "sk-live-secret" not in log_text
    assert "REDACTED" in log_text

    assert manifest["schema"] == "vise.bundle_manifest.v1"
    assert manifest["version"] == "0.9.8"

    assert report["schema"] == DEFAULT_REPORT_SCHEMA == "vise.report_bundle.v1"
    assert report["app_version"] == APP_VERSION == "1.0.0"
    assert report["notes"] == "e2e note"
    for key in (
        "generated_at",
        "runner_dir",
        "log_summary",
        "bundled_manifest",
        "active_plugins",
        "disabled_plugins",
        "active_scripts",
        "disabled_scripts",
        "presets",
        "preset_conflicts",
        "files",
    ):
        assert key in report, f"missing report key {key}"

    generated = datetime.fromisoformat(report["generated_at"].replace("Z", "+00:00"))
    assert generated == now
    assert generated.tzinfo is not None

    if str(home) in str(runner):
        assert str(home) not in report["runner_dir"]
        assert "%USERPROFILE%" in report["runner_dir"]

    assert report["bundled_manifest"]["version"] == "0.9.8"
    assert report["log_summary"]["total"] == 11
    assert report["log_summary"]["ERROR"] == 2

    assert "extra.asi" in _basenames(report["active_plugins"])
    assert "old.asi" in _basenames(report["disabled_plugins"])
    assert "second.luau" in _basenames(report["active_scripts"])
    assert "off.luau" in _basenames(report["disabled_scripts"])

    report_presets = {item["id"]: item for item in report["presets"]}
    assert {"quiet-wanted", "loud-wanted", "drift"} <= set(report_presets)
    assert report_presets["loud-wanted"]["enabled"] is True
    assert report_presets["quiet-wanted"]["enabled"] is False
    assert report_presets["loud-wanted"]["group"] == "wanted-witness"
    assert report_presets["loud-wanted"]["title"] == "Loud Wanted"

    preset_conflicts = report["preset_conflicts"]
    if isinstance(preset_conflicts, int):
        assert preset_conflicts >= 0
    else:
        assert preset_conflicts is not None

    assert isinstance(report["files"], list)
    assert any("vise.log" in str(item) for item in report["files"])


def test_detect_runners_and_custom_runner(make_runner, tmp_path: Path) -> None:
    local = tmp_path / "local"
    appdata = tmp_path / "appdata"
    runner_dir = make_runner("local/VIctoryBogdy/launcher/versions/1.0.2.1")

    found = detect_runners(env={"LOCALAPPDATA": str(local), "APPDATA": str(appdata)})
    matches = [item for item in found if Path(item.runner_dir).resolve() == runner_dir.resolve()]
    assert len(matches) == 1
    detected = matches[0]
    assert detected.launcher == "Bogdy"
    assert detected.detected_by == "bogdy-versions"
    assert detected.id

    custom = add_custom_runner(runner_dir)
    assert custom.is_custom is True
    assert custom.launcher == "Custom"
    assert custom.detected_by == "custom"
    assert re.fullmatch(r"custom-[0-9a-f]{8}", custom.id)
    assert Path(custom.runner_dir).resolve() == runner_dir.resolve()

    custom_from_exe = add_custom_runner(runner_dir / "larp.exe")
    assert custom_from_exe.is_custom is True
    assert Path(custom_from_exe.runner_dir).resolve() == runner_dir.resolve()

    with pytest.raises(RunnerError):
        add_custom_runner(tmp_path / "not-a-runner")


def test_ini_insert_and_remove_preserve_format(tmp_path: Path) -> None:
    text = "# head\n[vise]\ntick_hz = 60\n\n[other]\nk = v\n"
    ini_file = tmp_path / "vise.ini"
    ini_file.write_text(text, encoding="utf-8", newline="")

    added = parse_ini(text).set_value("vise", "new_key", "yes")
    assert parse_ini(added).value("vise", "new_key") == "yes"
    assert "# head" in added
    assert "tick_hz = 60" in added
    assert "[other]\nk = v" in added

    removed = parse_ini(added).remove("vise", "new_key")
    assert parse_ini(removed).value("vise", "new_key") is None
    assert removed == text


def test_proxy_toggle_refuses_to_clobber_existing_proxy(make_runner) -> None:
    runner = make_runner("proxy-runner")
    assert set_proxy_enabled(runner, False) is False
    assert (runner / "xinput1_4.dll.off").is_file()

    third_party = runner / "xinput1_4.dll"
    third_party.write_bytes(b"MZ third-party proxy")
    before = third_party.read_bytes()

    with pytest.raises(ModToggleError):
        set_proxy_enabled(runner, True)

    assert third_party.read_bytes() == before
    assert (runner / "xinput1_4.dll.off").is_file()


def test_sanitize_text_redacts_home_and_secrets(tmp_path: Path) -> None:
    home = tmp_path / "home"
    text = (
        f"config at {home}\\vise.ini\n"
        "other user at C:\\Users\\OtherUser\\AppData\\VISE\n"
        "posix /home/alice/vise.ini and /Users/bob/vise.ini\n"
        "token = abc123\n"
        "Authorization: Bearer xyz789\n"
    )
    sanitized = sanitize_text(text, home=home)

    assert str(home) not in sanitized
    assert "OtherUser" not in sanitized
    assert "alice" not in sanitized
    assert "bob" not in sanitized
    assert "%USERPROFILE%" in sanitized
    assert "abc123" not in sanitized
    assert "xyz789" not in sanitized
    assert "REDACTED" in sanitized
    assert sanitize_text(sanitized, home=home) == sanitized


def test_ui_self_test_offscreen_when_available(make_runner) -> None:
    main_file = ROOT / "vise_manager" / "__main__.py"
    if not main_file.is_file():
        pytest.skip("vise_manager/__main__.py is not available yet")
    runner = make_runner("ui-runner")
    env = dict(os.environ)
    env["QT_QPA_PLATFORM"] = "offscreen"
    env["PYTHONDONTWRITEBYTECODE"] = "1"

    probe = subprocess.run(
        [sys.executable, "-c", "import vise_manager.ui, vise_manager.app"],
        cwd=str(ROOT),
        env=env,
        capture_output=True,
        text=True,
        timeout=120,
    )
    if probe.returncode != 0:
        pytest.skip("vise_manager.ui is not importable yet: " + probe.stderr.strip()[-300:])

    proc = subprocess.run(
        [sys.executable, "-m", "vise_manager", "--self-test", "--runner", str(runner)],
        cwd=str(ROOT),
        env=env,
        capture_output=True,
        text=True,
        timeout=120,
    )
    assert proc.returncode == 0, proc.stdout + proc.stderr
    assert "self-test OK" in proc.stdout
