"""Unit tests for the VISE Manager build orchestrator (build.py)."""

from __future__ import annotations

import os
import subprocess
import sys
from pathlib import Path

import pytest

import build

ROOT = Path(__file__).resolve().parents[1]
DEFAULT_DIR = r"D:\Temp\vise-manager-build"


def _artifact_snapshot(root: Path) -> set[str]:
    """Paths that would indicate build/bytecode artifacts leaked into the tree."""
    found: set[str] = set()
    for path in root.rglob("*"):
        rel = path.relative_to(root)
        if set(rel.parts) & {"build", "dist", "__pycache__", ".pytest_cache"}:
            found.add(rel.as_posix())
        elif path.suffix in {".pyc", ".pyo"}:
            found.add(rel.as_posix())
    return found


def _tree_snapshot(directory: Path) -> set[str] | None:
    if not directory.exists():
        return None
    return {p.relative_to(directory).as_posix() for p in directory.rglob("*")}


# ---------------------------------------------------------------------------
# build_env()
# ---------------------------------------------------------------------------


def test_build_env_caps_and_preserves_base() -> None:
    base = {
        "PATH": r"C:\Windows\System32",
        "PYTHONIOENCODING": "utf-8",
        "OMP_NUM_THREADS": "16",
    }
    env = build.build_env(base, Path(DEFAULT_DIR))

    assert env["OMP_NUM_THREADS"] == "2"
    assert env["OPENBLAS_NUM_THREADS"] == "2"
    assert env["MAKEFLAGS"] == "-j2"
    assert env["CMAKE_BUILD_PARALLEL_LEVEL"] == "2"
    assert env["PYTHONDONTWRITEBYTECODE"] == "1"
    assert env["PATH"] == base["PATH"]
    assert env["PYTHONIOENCODING"] == "utf-8"

    # Base mapping must not be mutated.
    assert base["OMP_NUM_THREADS"] == "16"
    assert "PYINSTALLER_CONFIG_DIR" not in base
    assert "MAKEFLAGS" not in base


def test_build_env_redirects_temp_and_pyinstaller_config() -> None:
    out_dir = Path(r"D:\Temp\vise-manager-build")
    env = build.build_env({}, out_dir)

    assert env["PYINSTALLER_CONFIG_DIR"] == str(out_dir / "pyinstaller-cache")
    assert env["TMP"] == str(out_dir / "tmp")
    assert env["TEMP"] == str(out_dir / "tmp")
    for key in ("PYINSTALLER_CONFIG_DIR", "TMP", "TEMP"):
        assert not env[key].upper().startswith("C:")


def test_build_env_default_build_dir_is_d_temp() -> None:
    assert build.DEFAULT_BUILD_DIR == DEFAULT_DIR
    env = build.build_env({"TEMP": r"C:\Windows\Temp"})

    assert env["PYINSTALLER_CONFIG_DIR"] == str(Path(DEFAULT_DIR) / "pyinstaller-cache")
    assert env["TMP"] == str(Path(DEFAULT_DIR) / "tmp")
    assert env["TEMP"] == str(Path(DEFAULT_DIR) / "tmp")
    assert "C:\\Windows\\Temp" not in env.values()


def test_build_env_custom_build_dir(tmp_path: Path) -> None:
    out_dir = tmp_path / "custom-build"
    env = build.build_env({}, out_dir)

    assert env["PYINSTALLER_CONFIG_DIR"] == str(out_dir / "pyinstaller-cache")
    assert env["TMP"] == str(out_dir / "tmp")
    assert env["TEMP"] == str(out_dir / "tmp")


def test_build_env_case_variant_keys_are_replaced() -> None:
    env = build.build_env({"temp": r"C:\old", "Tmp": r"C:\old", "PyInstaller_Config_Dir": r"C:\old"})

    assert env["TEMP"] == str(Path(DEFAULT_DIR) / "tmp")
    assert env["TMP"] == str(Path(DEFAULT_DIR) / "tmp")
    assert "temp" not in env
    assert "Tmp" not in env
    assert "PyInstaller_Config_Dir" not in env


# ---------------------------------------------------------------------------
# --dry-run
# ---------------------------------------------------------------------------


def test_dry_run_main_prints_default_plan(capsys: pytest.CaptureFixture[str]) -> None:
    default_dir = Path(DEFAULT_DIR)
    before_default = _tree_snapshot(default_dir)
    before_artifacts = _artifact_snapshot(ROOT)

    rc = build.main(["--dry-run"])
    output = capsys.readouterr().out

    assert rc == 0
    assert DEFAULT_DIR in output
    assert "OMP_NUM_THREADS=2" in output
    assert "OPENBLAS_NUM_THREADS=2" in output
    assert "MAKEFLAGS=-j2" in output
    assert "CMAKE_BUILD_PARALLEL_LEVEL=2" in output
    assert "PYTHONDONTWRITEBYTECODE=1" in output
    assert str(default_dir / "pyinstaller-cache") in output
    assert str(default_dir / "tmp") in output
    assert "pytest" in output
    assert "PyInstaller" in output
    assert "VISE-Manager.spec" in output
    assert str(default_dir / "dist" / "VISE-Manager" / "VISE-Manager.exe") in output
    assert "--self-test" in output
    assert "QT_QPA_PLATFORM=offscreen" in output

    assert _tree_snapshot(default_dir) == before_default
    assert _artifact_snapshot(ROOT) == before_artifacts


def test_dry_run_custom_out_dir_writes_nothing(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    out_dir = tmp_path / "planned-build"

    rc = build.main(["--dry-run", "--out-dir", str(out_dir)])
    output = capsys.readouterr().out

    assert rc == 0
    assert not out_dir.exists()
    lines = output.splitlines()
    assert f"  out dir      : {out_dir}" in lines
    assert str(out_dir / "dist" / "VISE-Manager" / "VISE-Manager.exe") in output
    assert f"  out dir      : {DEFAULT_DIR}" not in lines


def test_dry_run_skip_flags(capsys: pytest.CaptureFixture[str]) -> None:
    rc = build.main(["--dry-run", "--skip-tests", "--skip-exe"])
    output = capsys.readouterr().out

    assert rc == 0
    assert "skipped (--skip-tests)" in output
    assert "skipped (--skip-exe)" in output
    assert "PyInstaller" not in output


def test_dry_run_no_clean(capsys: pytest.CaptureFixture[str]) -> None:
    rc = build.main(["--dry-run", "--no-clean"])
    output = capsys.readouterr().out

    assert rc == 0
    assert "skipped (--no-clean)" in output


def test_dry_run_subprocess_exits_zero_and_writes_nothing() -> None:
    before_artifacts = _artifact_snapshot(ROOT)
    before_default = _tree_snapshot(Path(DEFAULT_DIR))
    env = dict(os.environ)
    env["PYTHONDONTWRITEBYTECODE"] = "1"

    proc = subprocess.run(
        [sys.executable, str(ROOT / "build.py"), "--dry-run"],
        cwd=str(ROOT),
        env=env,
        capture_output=True,
        text=True,
        timeout=120,
    )

    assert proc.returncode == 0, proc.stdout + proc.stderr
    assert DEFAULT_DIR in proc.stdout
    assert _artifact_snapshot(ROOT) == before_artifacts
    assert _tree_snapshot(Path(DEFAULT_DIR)) == before_default


# ---------------------------------------------------------------------------
# Safety guards
# ---------------------------------------------------------------------------


def test_refuses_c_drive_out_dir(
    capsys: pytest.CaptureFixture[str],
) -> None:
    target = Path(r"C:\Temp\vise-manager-build-must-not-exist")
    existed = target.exists()
    assert not existed

    rc = build.main(["--out-dir", str(target), "--skip-tests", "--skip-exe"])
    captured = capsys.readouterr()

    assert rc == 1
    assert "refusing" in captured.err.lower()
    assert not target.exists()


def test_refuses_worktree_out_dir(
    capsys: pytest.CaptureFixture[str],
) -> None:
    target = ROOT / "build-output-must-not-exist"

    rc = build.main(["--out-dir", str(target), "--skip-tests", "--skip-exe"])
    captured = capsys.readouterr()

    assert rc == 1
    assert "refusing" in captured.err.lower()
    assert not target.exists()


def test_main_orchestrates_steps_in_order(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
) -> None:
    out_dir = tmp_path / "build-out"
    exe = build.resolve_paths(out_dir).exe_path
    calls: list[tuple[list[str], dict]] = []

    def fake_run(command, **kwargs):
        calls.append((list(command), kwargs))
        if "PyInstaller" in command:
            exe.parent.mkdir(parents=True, exist_ok=True)
            exe.write_bytes(b"MZ fake")
            return subprocess.CompletedProcess(command, 0)
        if command and command[0] == str(exe):
            return subprocess.CompletedProcess(
                command, 0, stdout="self-test OK\n", stderr=""
            )
        return subprocess.CompletedProcess(command, 0)

    monkeypatch.setattr(build, "_check_write_target", lambda path: None)
    monkeypatch.setattr(build.subprocess, "run", fake_run)

    rc = build.main(["--out-dir", str(out_dir)])
    output = capsys.readouterr().out

    assert rc == 0
    assert len(calls) == 3
    assert "self-test OK" in output
    assert "result       : SUCCESS" in output

    pytest_cmd, pytest_kwargs = calls[0]
    assert pytest_cmd == [sys.executable, "-m", "pytest", "-q"]
    assert pytest_kwargs["env"]["OMP_NUM_THREADS"] == "2"
    assert pytest_kwargs["env"]["OPENBLAS_NUM_THREADS"] == "2"
    assert pytest_kwargs["env"]["MAKEFLAGS"] == "-j2"
    assert pytest_kwargs["env"]["CMAKE_BUILD_PARALLEL_LEVEL"] == "2"
    assert pytest_kwargs["env"]["PYTHONDONTWRITEBYTECODE"] == "1"

    pyi_cmd, pyi_kwargs = calls[1]
    assert "PyInstaller" in pyi_cmd
    assert "--noconfirm" in pyi_cmd
    assert "--distpath" in pyi_cmd and str(out_dir / "dist") in pyi_cmd
    assert "--workpath" in pyi_cmd and str(out_dir / "work") in pyi_cmd
    assert pyi_cmd[-1] == "VISE-Manager.spec"
    assert pyi_kwargs["env"]["PYINSTALLER_CONFIG_DIR"] == str(
        out_dir / "pyinstaller-cache"
    )
    assert pyi_kwargs["env"]["TMP"] == str(out_dir / "tmp")
    assert pyi_kwargs["env"]["TEMP"] == str(out_dir / "tmp")

    selftest_cmd, selftest_kwargs = calls[2]
    assert selftest_cmd == [str(exe), "--self-test"]
    assert selftest_kwargs["env"]["QT_QPA_PLATFORM"] == "offscreen"
    assert selftest_kwargs["timeout"] == 120


def test_main_stops_after_pytest_failure(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    calls: list[list[str]] = []

    def fake_run(command, **kwargs):
        calls.append(list(command))
        return subprocess.CompletedProcess(command, 1)

    monkeypatch.setattr(build, "_check_write_target", lambda path: None)
    monkeypatch.setattr(build.subprocess, "run", fake_run)

    rc = build.main(["--out-dir", str(tmp_path / "out")])

    assert rc == 1
    assert len(calls) == 1
    assert calls[0] == [sys.executable, "-m", "pytest", "-q"]


def test_main_reports_selftest_failure(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
) -> None:
    out_dir = tmp_path / "out"
    exe = build.resolve_paths(out_dir).exe_path

    def fake_run(command, **kwargs):
        if "PyInstaller" in command:
            exe.parent.mkdir(parents=True, exist_ok=True)
            exe.write_bytes(b"MZ fake")
            return subprocess.CompletedProcess(command, 0)
        if command and command[0] == str(exe):
            return subprocess.CompletedProcess(
                command, 1, stdout="self-test FAILED\n", stderr=""
            )
        return subprocess.CompletedProcess(command, 0)

    monkeypatch.setattr(build, "_check_write_target", lambda path: None)
    monkeypatch.setattr(build.subprocess, "run", fake_run)

    rc = build.main(["--out-dir", str(out_dir), "--skip-tests"])
    output = capsys.readouterr().out

    assert rc == 1
    assert "self-test    : failed (exit 1)" in output
    assert "result       : FAILURE" in output


def test_clean_removes_stale_dist_and_work(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    out_dir = tmp_path / "out"
    (out_dir / "dist" / "VISE-Manager").mkdir(parents=True)
    (out_dir / "dist" / "VISE-Manager" / "stale.txt").write_text("stale")
    (out_dir / "work").mkdir(parents=True)
    (out_dir / "pyinstaller").mkdir(parents=True)
    exe = build.resolve_paths(out_dir).exe_path
    stale_state: dict[str, bool] = {}

    def fake_run(command, **kwargs):
        if "PyInstaller" in command:
            stale_state["dist"] = (out_dir / "dist").exists()
            stale_state["work"] = (out_dir / "work").exists()
            stale_state["pyinstaller"] = (out_dir / "pyinstaller").exists()
            exe.parent.mkdir(parents=True, exist_ok=True)
            exe.write_bytes(b"MZ fake")
            return subprocess.CompletedProcess(command, 0)
        return subprocess.CompletedProcess(command, 0, stdout="", stderr="")

    monkeypatch.setattr(build, "_check_write_target", lambda path: None)
    monkeypatch.setattr(build.subprocess, "run", fake_run)

    rc = build.main(["--out-dir", str(out_dir), "--skip-tests"])

    assert rc == 0
    assert stale_state == {"dist": False, "work": False, "pyinstaller": False}


def test_spec_file_declares_windowed_onedir_build() -> None:
    spec = (ROOT / "VISE-Manager.spec").read_text(encoding="utf-8")

    assert 'APP_NAME = "VISE-Manager"' in spec
    assert 'ENTRY_SCRIPT = os.path.join(PROJECT_ROOT, "vise_manager", "__main__.py")' in spec
    assert "console=False" in spec
    assert "COLLECT(" in spec
    assert "assets" in spec and "vise-manager.ico" in spec
    assert "hiddenimports" in spec
    assert "QtWebEngine" in spec
    assert "tkinter" in spec
