"""End-to-end offline integration tests for VISE Manager WebView2 bridge."""

from __future__ import annotations

import json
import zipfile
from pathlib import Path

from vise_manager.bridge import ManagerBridge
from vise_manager.models import ReleaseInfo, RunnerInstall, UpdateResult
from vise_manager.settings import ManagerSettings
from vise_manager.updater import UninstallResult


def test_e2e_update_guard_update_all_and_uninstall(tmp_path: Path, make_runner) -> None:
    r1 = make_runner("bogdy_a", version="0.9.8")
    r2 = make_runner("bogdy_b", version="0.9.7")
    installs = [
        RunnerInstall(id="a", launcher="Bogdy", label="VIctory/Bogdy v3.0.0", runner_dir=r1),
        RunnerInstall(id="b", launcher="Bogdy", label="VIctory/Bogdy v2.5.0", runner_dir=r2),
    ]
    release = ReleaseInfo(
        tag="v1.0.0",
        version="1.0.0",
        asset_name="VISE-Runner-Bundle-1.0.0-windows-x64.zip",
    )

    running = ["victory-amd.exe"]
    updated_dirs: list[Path] = []
    uninstalled_dirs: list[Path] = []

    def fake_update(plan, *, work_dir, progress=None, running_processes_fn=None):
        updated_dirs.append(plan.runner_dir)
        (plan.runner_dir / "vise-bundle.json").write_text(
            json.dumps({"schema": "vise.bundle_manifest.v1", "version": plan.latest_version}),
            encoding="utf-8",
        )
        if progress:
            progress(f"Applied {plan.latest_version}")
        return UpdateResult(ok=True, updated=True, from_version=plan.current_version, to_version=plan.latest_version)

    def fake_uninstall(runner_dir, *, progress=None, running_processes_fn=None):
        uninstalled_dirs.append(runner_dir)
        (runner_dir / "vise-bundle.json").unlink(missing_ok=True)
        (runner_dir / "xinput1_4.dll").unlink(missing_ok=True)
        return UninstallResult(ok=True, removed=["xinput1_4.dll"])

    bridge = ManagerBridge(
        settings=ManagerSettings(),
        persist_settings=False,
        work_dir=tmp_path / "work",
        detect_fn=lambda _env=None: list(installs),
        fetch_release_fn=lambda: release,
        fetch_manager_release_fn=lambda: None,
        perform_update_fn=fake_update,
        uninstall_fn=fake_uninstall,
        running_processes_fn=lambda _dir: list(running),
    )

    # Blocked while game is running
    blocked = bridge.update_runner("a", synchronous=True)
    assert blocked["ok"] is False
    assert "victory-amd.exe" in blocked["error"]

    blocked_uninst = bridge.uninstall_runner("a", synchronous=True)
    assert blocked_uninst["ok"] is False
    assert "victory-amd.exe" in blocked_uninst["error"]

    # Game closes -> Update All succeeds across both runners
    running.clear()
    all_res = bridge.update_all_runners(synchronous=True)
    assert all_res["ok"] is True
    assert all_res["updated"] == 2
    assert len(updated_dirs) == 2

    # Uninstall succeeds
    un_res = bridge.uninstall_runner("b", synchronous=True)
    assert un_res["ok"] is True
    assert uninstalled_dirs == [r2]


def test_e2e_presets_conflicts_config_and_support_bundle(tmp_path: Path, make_runner) -> None:
    runner_dir = make_runner("full_runner", version="1.0.0")
    ini_path = runner_dir / "vise.ini"
    ini_path.write_bytes(
        b"; keep my custom comment\r\n"
        b"[vise]\r\n"
        b"log_level = info\r\n"
        b"tick_hz = 60\r\n"
        b"enable_overlay = true\r\n"
    )
    (runner_dir / "vise.log").write_text(
        "[INFO] [vise-core] Booted VISE 1.0.0\n"
        "[WARN] [vise-vfs] Overlap in handling.meta\n"
        "[ERROR] [vise-textures] Missing optional texture\n",
        encoding="utf-8",
    )

    # Create two presets in the same radio group + conflicting patch
    p1 = runner_dir / "mods" / "patches" / "drift"
    p2 = runner_dir / "mods" / "patches" / "grip"
    p1.mkdir(parents=True)
    p2.mkdir(parents=True)
    (p1 / "preset.json").write_text(
        json.dumps(
            {
                "schema": "vise.xml_preset.v1",
                "id": "drift",
                "title": "Arcade Drift",
                "description": "Loose tail",
                "group": "handling",
                "default_enabled": True,
                "patches": ["drift.vpatch.json"],
            }
        ),
        encoding="utf-8",
    )
    (p1 / "drift.vpatch.json").write_text(
        json.dumps(
            {
                "schema": "vise.xml_patch.v1",
                "target": "common:/data/handling.meta",
                "ops": [{"op": "set_attr", "path": "//Item/fMass", "attr": "value", "value": "1200"}],
            }
        ),
        encoding="utf-8",
    )
    (p2 / "preset.json").write_text(
        json.dumps(
            {
                "schema": "vise.xml_preset.v1",
                "id": "grip",
                "title": "Street Grip",
                "description": "High traction",
                "group": "handling",
                "default_enabled": False,
                "patches": ["grip.vpatch.json"],
            }
        ),
        encoding="utf-8",
    )
    (p2 / "grip.vpatch.json").write_text(
        json.dumps(
            {
                "schema": "vise.xml_patch.v1",
                "target": "common:/data/handling.meta",
                "ops": [{"op": "set_attr", "path": "//Item/fMass", "attr": "value", "value": "1600"}],
            }
        ),
        encoding="utf-8",
    )

    install = RunnerInstall(id="full", launcher="Bogdy", label="VIctory/Bogdy v3.0.0", runner_dir=runner_dir)
    bridge = ManagerBridge(
        settings=ManagerSettings(),
        persist_settings=False,
        work_dir=tmp_path / "work",
        detect_fn=lambda _env=None: [install],
    )

    # Presets radio-group mutual exclusion
    pdata = bridge.get_presets()
    by_id = {p["id"]: p for p in pdata["presets"]}
    assert by_id["drift"]["enabled"] is True
    assert by_id["grip"]["enabled"] is False

    toggled = bridge.toggle_preset("grip", True)
    assert toggled["ok"] is True
    by_id = {p["id"]: p for p in toggled["data"]["presets"]}
    assert by_id["grip"]["enabled"] is True
    assert by_id["drift"]["enabled"] is False

    # Lossless guided vise.ini save preserves comments & CRLF
    cfg = bridge.get_config()
    assert cfg["values"]["vise.log_level"] == "info"
    saved = bridge.save_config_guided({"vise.log_level": "debug", "vise.tick_hz": "120"})
    assert saved["ok"] is True
    raw_disk = ini_path.read_bytes().decode("utf-8")
    assert "; keep my custom comment\r\n" in raw_disk
    assert "log_level = debug\r\n" in raw_disk
    assert "tick_hz = 120\r\n" in raw_disk

    # Logs & support bundle export
    logs = bridge.get_logs()
    assert logs["exists"] is True
    assert logs["summary"]["ERROR"] == 1
    assert logs["summary"]["WARN"] == 1

    zip_dest = tmp_path / "bug-report.zip"
    exp = bridge.export_support_bundle(dest_path=str(zip_dest))
    assert exp["ok"] is True
    assert zip_dest.is_file()
    with zipfile.ZipFile(zip_dest, "r") as zf:
        names = set(zf.namelist())
        assert {"vise.log", "report.json"}.issubset(names)
        assert "vise.ini" not in names
