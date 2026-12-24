#!/usr/bin/env python3
"""Build orchestrator for VISE Manager (pytest -> PyInstaller -> exe self-test).

Run from ``tools/vise-manager``::

    python build.py [--out-dir DIR] [--skip-tests] [--skip-exe] [--dry-run] [--no-clean]

All build artifacts are written under the output directory, which defaults to
``D:\\Temp\\vise-manager-build``. Real builds refuse to write to ``C:`` or inside
the source tree. ``--dry-run`` prints the planned commands and environment without
executing anything or creating any directories.
"""

from __future__ import annotations

import argparse
import os
import shutil
import subprocess
import sys
import zipfile
from dataclasses import dataclass
from pathlib import Path
from typing import Mapping, Sequence

DEFAULT_BUILD_DIR = r"D:\Temp\vise-manager-build"

PROJECT_ROOT = Path(__file__).resolve().parent
SPEC_FILE = "VISE-Manager.spec"
APP_DIR_NAME = "VISE-Manager"
EXE_NAME = "VISE-Manager.exe"
SELFTEST_TIMEOUT_SECONDS = 120
PYTEST_TIMEOUT_SECONDS = 900

THREAD_CAPS: dict[str, str] = {
    "OMP_NUM_THREADS": "2",
    "OPENBLAS_NUM_THREADS": "2",
    "MAKEFLAGS": "-j2",
    "CMAKE_BUILD_PARALLEL_LEVEL": "2",
}

# Environment keys shown in --dry-run output (other inherited variables are
# passed through untouched but never printed, to avoid leaking secrets).
PLAN_ENV_KEYS: tuple[str, ...] = (
    "CMAKE_BUILD_PARALLEL_LEVEL",
    "MAKEFLAGS",
    "OMP_NUM_THREADS",
    "OPENBLAS_NUM_THREADS",
    "PYINSTALLER_CONFIG_DIR",
    "PYTHONDONTWRITEBYTECODE",
    "TEMP",
    "TMP",
)


@dataclass(frozen=True)
class BuildPaths:
    """Resolved output locations for one build invocation."""

    out_dir: Path
    dist_dir: Path
    work_dir: Path
    cache_dir: Path
    temp_dir: Path
    exe_path: Path


@dataclass(frozen=True)
class StepResult:
    """Outcome of one build step, printed in the final summary."""

    name: str
    status: str  # "passed" | "failed" | "skipped" | "done"
    detail: str = ""


def resolve_paths(out_dir: Path | str) -> BuildPaths:
    """Return all build output paths for ``out_dir``."""
    root = Path(out_dir)
    dist = root / "dist"
    return BuildPaths(
        out_dir=root,
        dist_dir=dist,
        work_dir=root / "work",
        cache_dir=root / "pyinstaller-cache",
        temp_dir=root / "tmp",
        exe_path=dist / APP_DIR_NAME / EXE_NAME,
    )


def _caps_env(base: Mapping[str, str]) -> dict[str, str]:
    """Copy ``base`` and apply the 2-core caps plus no-bytecode policy."""
    env: dict[str, str] = {str(key): str(value) for key, value in base.items()}
    env.update(THREAD_CAPS)
    env["PYTHONDONTWRITEBYTECODE"] = "1"
    return env


def build_env(
    base: Mapping[str, str] | None = None,
    build_dir: Path = Path(DEFAULT_BUILD_DIR),
) -> dict[str, str]:
    """Return a child-process environment with 2-core caps and out-dir redirection.

    ``base`` defaults to ``os.environ`` and is never mutated. PyInstaller's
    config dir and the temp dir are redirected under ``build_dir``.
    """
    source = os.environ if base is None else base
    env = _caps_env(source)
    out_dir = Path(build_dir)
    # Drop case-variant duplicates of the keys we redirect (Windows env is
    # case-insensitive, plain dicts are not).
    for key in list(env):
        if key.upper() in {"TMP", "TEMP", "PYINSTALLER_CONFIG_DIR"}:
            del env[key]
    env["PYINSTALLER_CONFIG_DIR"] = str(out_dir / "pyinstaller-cache")
    env["TMP"] = str(out_dir / "tmp")
    env["TEMP"] = str(out_dir / "tmp")
    return env


def _pytest_command() -> list[str]:
    return [sys.executable, "-m", "pytest", "-q"]


def _pyinstaller_command(paths: BuildPaths) -> list[str]:
    return [
        sys.executable,
        "-m",
        "PyInstaller",
        "--noconfirm",
        "--distpath",
        str(paths.dist_dir),
        "--workpath",
        str(paths.work_dir),
        SPEC_FILE,
    ]


def _selftest_command(paths: BuildPaths) -> list[str]:
    return [str(paths.exe_path), "--self-test"]


def _display_command(command: Sequence[str]) -> str:
    return subprocess.list2cmdline([str(part) for part in command])


def _check_write_target(out_dir: Path) -> str | None:
    """Return an error message when ``out_dir`` must not be written to."""
    resolved = out_dir.resolve()
    drive = os.path.splitdrive(str(resolved))[0].upper()
    if drive == "C:":
        return (
            f"refusing to write build artifacts to C: ({resolved}); "
            f"use the default {DEFAULT_BUILD_DIR!r} or another drive"
        )
    root = PROJECT_ROOT.resolve()
    try:
        resolved.relative_to(root)
    except ValueError:
        return None
    return f"refusing to write build artifacts inside the source tree ({resolved})"


def _check_source_tree_target(out_dir: Path) -> str | None:
    resolved = out_dir.resolve()
    root = PROJECT_ROOT.resolve()
    try:
        resolved.relative_to(root)
    except ValueError:
        return None
    return f"refusing to write build artifacts inside the source tree ({resolved})"


def package_dist_zip(app_dir: Path, zip_path: Path) -> int:
    """Pack ``app_dir`` (``VISE-Manager/``) into a deterministic release ZIP."""
    src = Path(app_dir).resolve()
    if not src.is_dir():
        raise FileNotFoundError(f"App bundle folder not found: {src}")
    out = Path(zip_path).resolve()
    out.parent.mkdir(parents=True, exist_ok=True)
    count = 0
    with zipfile.ZipFile(out, "w", compression=zipfile.ZIP_DEFLATED) as zf:
        for file_path in sorted(src.rglob("*"), key=lambda p: p.as_posix().lower()):
            if not file_path.is_file():
                continue
            arcname = f"{APP_DIR_NAME}/{file_path.relative_to(src).as_posix()}"
            zf.write(file_path, arcname)
            count += 1
    return count


def _print_plan(paths: BuildPaths, env: Mapping[str, str], args: argparse.Namespace) -> None:
    print("[dry-run] VISE Manager build plan")
    print(f"  project root : {PROJECT_ROOT}")
    print(f"  out dir      : {paths.out_dir}")
    print("  environment  :")
    for key in PLAN_ENV_KEYS:
        print(f"    {key}={env[key]}")
    print("    (other inherited variables passed through unchanged)")
    print("  steps        :")
    if args.skip_tests:
        print("    1. tests      : skipped (--skip-tests)")
    else:
        print(
            f"    1. tests      : {_display_command(_pytest_command())} "
            f"(cwd={PROJECT_ROOT}; 2-core caps + PYTHONDONTWRITEBYTECODE=1)"
        )
    if args.skip_exe:
        print("    2. clean      : skipped (--skip-exe)")
        print("    3. pyinstaller: skipped (--skip-exe)")
        print("    4. verify     : skipped (--skip-exe)")
        print("    5. self-test  : skipped (--skip-exe)")
    else:
        if args.clean:
            stale = ", ".join(
                str(path)
                for path in (paths.out_dir / "pyinstaller", paths.work_dir, paths.dist_dir)
            )
            print(f"    2. clean      : remove {stale}")
        else:
            print("    2. clean      : skipped (--no-clean)")
        print(
            f"    3. pyinstaller: {_display_command(_pyinstaller_command(paths))} "
            f"(cwd={PROJECT_ROOT})"
        )
        print(f"    4. verify     : {paths.exe_path} exists")
        print(
            f"    5. self-test  : {_display_command(_selftest_command(paths))} "
            f"(QT_QPA_PLATFORM=offscreen, timeout={SELFTEST_TIMEOUT_SECONDS}s)"
        )


def _clean_outputs(paths: BuildPaths) -> list[str]:
    removed: list[str] = []
    for stale in (paths.out_dir / "pyinstaller", paths.work_dir, paths.dist_dir):
        if stale.exists():
            shutil.rmtree(stale)
            removed.append(str(stale))
    return removed


def _print_summary(results: Sequence[StepResult], paths: BuildPaths) -> bool:
    ok = all(result.status in ("passed", "done", "skipped") for result in results)
    print("")
    print("=" * 64)
    print("VISE Manager build summary")
    print(f"  project root : {PROJECT_ROOT}")
    print(f"  out dir      : {paths.out_dir}")
    for result in results:
        suffix = f" ({result.detail})" if result.detail else ""
        print(f"  {result.name:<13}: {result.status}{suffix}")
    print(f"  result       : {'SUCCESS' if ok else 'FAILURE'}")
    print("=" * 64)
    return ok


def main(argv: Sequence[str] | None = None) -> int:
    """Entry point: parse flags, run build steps, return 0 on success else 1."""
    parser = argparse.ArgumentParser(
        prog="build.py", description="Build and verify VISE Manager."
    )
    parser.add_argument(
        "--out-dir",
        default=DEFAULT_BUILD_DIR,
        help=f"build output directory (default: {DEFAULT_BUILD_DIR})",
    )
    parser.add_argument("--skip-tests", action="store_true", help="skip running pytest")
    parser.add_argument(
        "--skip-exe",
        action="store_true",
        help="skip the PyInstaller build, exe verification and self-test",
    )
    parser.add_argument(
        "--dry-run",
        action="store_true",
        help="print planned commands and environment without executing or writing",
    )
    parser.add_argument(
        "--clean",
        action=argparse.BooleanOptionalAction,
        default=True,
        help="clean dist/work/pyinstaller output before building (default: on)",
    )
    parser.add_argument(
        "--zip",
        dest="zip_path",
        default=None,
        help="optional destination path for VISE-Manager-<ver>-windows-x64.zip",
    )
    parser.add_argument(
        "--allow-c-drive",
        action="store_true",
        help="allow building under C: (for hosted CI runners only)",
    )
    args = parser.parse_args(list(argv) if argv is not None else None)

    paths = resolve_paths(args.out_dir)
    env = build_env(os.environ, paths.out_dir)

    if args.dry_run:
        _print_plan(paths, env, args)
        return 0

    error = (
        _check_source_tree_target(paths.out_dir)
        if args.allow_c_drive
        else _check_write_target(paths.out_dir)
    )
    if error is not None:
        print(f"error: {error}", file=sys.stderr)
        return 1

    paths.out_dir.mkdir(parents=True, exist_ok=True)
    paths.temp_dir.mkdir(parents=True, exist_ok=True)

    results: list[StepResult] = []

    # 1. Tests (2-core caps + no bytecode; pytest's tmp_path stays on the
    # system temp dir as runtime test data, per the architecture ground rules).
    if args.skip_tests:
        results.append(StepResult("tests", "skipped", "--skip-tests"))
    else:
        command = _pytest_command()
        print(f"[build] running tests: {_display_command(command)}")
        try:
            completed = subprocess.run(
                command,
                cwd=str(PROJECT_ROOT),
                env=_caps_env(os.environ),
                timeout=PYTEST_TIMEOUT_SECONDS,
            )
        except subprocess.TimeoutExpired:
            results.append(
                StepResult("tests", "failed", f"timeout after {PYTEST_TIMEOUT_SECONDS}s")
            )
            _print_summary(results, paths)
            return 1
        results.append(
            StepResult(
                "tests",
                "passed" if completed.returncode == 0 else "failed",
                f"exit {completed.returncode}",
            )
        )
        if completed.returncode != 0:
            _print_summary(results, paths)
            return 1

    if args.skip_exe:
        for name in ("clean", "pyinstaller", "verify", "self-test"):
            results.append(StepResult(name, "skipped", "--skip-exe"))
        return 0 if _print_summary(results, paths) else 1

    # 2. Clean
    if args.clean:
        removed = _clean_outputs(paths)
        results.append(
            StepResult("clean", "done", ", ".join(removed) if removed else "nothing to remove")
        )
    else:
        results.append(StepResult("clean", "skipped", "--no-clean"))

    # 3. PyInstaller
    spec_path = PROJECT_ROOT / SPEC_FILE
    if not spec_path.is_file():
        results.append(StepResult("pyinstaller", "failed", f"missing {spec_path}"))
        _print_summary(results, paths)
        return 1
    command = _pyinstaller_command(paths)
    print(f"[build] running PyInstaller: {_display_command(command)}")
    completed = subprocess.run(
        command,
        cwd=str(PROJECT_ROOT),
        env=env,
    )
    results.append(
        StepResult(
            "pyinstaller",
            "passed" if completed.returncode == 0 else "failed",
            f"exit {completed.returncode}",
        )
    )
    if completed.returncode != 0:
        _print_summary(results, paths)
        return 1

    # 4. Verify exe exists
    if paths.exe_path.is_file():
        results.append(StepResult("verify", "passed", str(paths.exe_path)))
    else:
        results.append(StepResult("verify", "failed", f"missing {paths.exe_path}"))
        _print_summary(results, paths)
        return 1

    # 5. Self-test (offscreen, ~120s timeout, expect exit 0)
    selftest_env = dict(env)
    selftest_env["QT_QPA_PLATFORM"] = "offscreen"
    selftest_command = _selftest_command(paths)
    print(f"[build] running self-test: {_display_command(selftest_command)}")
    try:
        proc = subprocess.run(
            selftest_command,
            cwd=str(paths.exe_path.parent),
            env=selftest_env,
            timeout=SELFTEST_TIMEOUT_SECONDS,
            capture_output=True,
            text=True,
            encoding="utf-8",
            errors="replace",
        )
    except subprocess.TimeoutExpired:
        results.append(
            StepResult("self-test", "failed", f"timeout after {SELFTEST_TIMEOUT_SECONDS}s")
        )
    except OSError as exc:
        results.append(StepResult("self-test", "failed", str(exc)))
    else:
        if proc.stdout:
            print(proc.stdout.rstrip())
        if proc.stderr:
            print(proc.stderr.rstrip(), file=sys.stderr)
        results.append(
            StepResult(
                "self-test",
                "passed" if proc.returncode == 0 else "failed",
                f"exit {proc.returncode}",
            )
        )
        if proc.returncode != 0:
            return 0 if _print_summary(results, paths) else 1

    if args.zip_path:
        try:
            packed = package_dist_zip(paths.dist_dir / APP_DIR_NAME, Path(args.zip_path))
            results.append(StepResult("zip", "passed", f"{packed} file(s) -> {args.zip_path}"))
        except Exception as exc:
            results.append(StepResult("zip", "failed", str(exc)))

    return 0 if _print_summary(results, paths) else 1


if __name__ == "__main__":
    raise SystemExit(main())
