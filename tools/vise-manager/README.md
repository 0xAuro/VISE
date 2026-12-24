# VISE Manager (v1.0 companion)

Standalone Windows desktop app for **VISE** (*VI Script Extender*). It gives players and
modders one lightweight window to manage VISE installs, configs, mods, tuning presets,
logs, and support reports without touching a terminal.

Built with Python 3.13 + **PyQt5** (Vice Dusk theme) and packaged with PyInstaller as a
windowed `VISE-Manager.exe` (one folder, no console, no runtime dependencies beyond
Windows).

## Features

| Area | What it does |
| :--- | :--- |
| **Runners & Updates** | Detects VIctory/Bogdy (`%LOCALAPPDATA%\VIctoryBogdy\launcher\versions\*`), VODKA (`%APPDATA%\app.skuza.vodka\launcher-config.json`), ReVictory, Darner / Darner Native (`native\`), LarpSandwich_Native / Fidelity-Hustler (`hustler*.exe`, `hustler_game.dll`), AmericasLauncher, Ignition, XSEmu, and custom folders. Reads `vise-bundle.json`, toggles the VISE proxy (`xinput1_4.dll` ⇄ `.off`), launches or opens the runner folder, checks for both **VISE** and **VISE Manager** updates automatically on startup (toggleable), updates atomically with running-process guard, backup, rollback, and full `SHA256SUMS.txt` verification (including `ViceHook.dll`, `plugins/locales/*.json`, and `scripts/lib/*.luau`), and supports clean Uninstall with pre-VISE `xinput1_4.dll` restore. User `vise.ini`, `mods/`, `packages/`, user `scripts/`, custom plugins, runner executables, and saves are never overwritten or deleted. |
| **Config & Presets** | Comment/format-preserving `vise.ini` editor (quoted `#`/`;` kept intact, CRLF/LF and BOM preserved). Enable/disable `.asi` plugins and `.luau` scripts via `plugins/.disabled/` and `scripts/.disabled/`. Drag-and-drop or browse to install `.asi`, `.luau`, `.dgtex`, `.vpatch.json`, streaming assets, or `.zip` mod packs. Manages `vise.xml_preset.v1` tuning presets (`mods/patches/*/preset.json` → atomic `mods/.vise_presets.json`) with radio-group mutual exclusion and `.vpatch.json` conflict detection matching `tools/vpatch_check.py`. |
| **Logs & Reports** | Live `vise.log` tailer with severity + plugin filters and search. One-click sanitized bug report zip (`vise.log`, `vise-bundle.json`, `report.json` with active plugins/scripts/presets) — user paths and tokens are redacted. |

## Requirements

- Windows 10/11 x64
- To run from source: Python 3.10+ (developed on 3.13) with `PyQt5`
- To build the exe: `pytest` and `pyinstaller` (6.x) on the same Python

## Run from source

```powershell
cd tools/vise-manager
python -m vise_manager
```

Useful flags:

```powershell
python -m vise_manager --version      # print version
python -m vise_manager --self-test    # offscreen construction smoke test (exit 0)
python -m vise_manager --runner "C:\path\to\runner"
```

## Keyboard shortcuts

| Shortcut | Action |
| :--- | :--- |
| `Ctrl+1` / `Ctrl+2` / `Ctrl+3` | Runners & Updates / Config & Presets / Logs & Reports |
| `F5` | Refresh the current page |
| `Ctrl+Q` | Quit |
| `Tab` / arrow keys / `Enter` / `Space` | Standard focus navigation and activation |

## Tests

```powershell
cd tools/vise-manager
$env:PYTHONDONTWRITEBYTECODE = '1'
python -m pytest -q
```

All tests are offline; network calls are injected/mocked.

## Build the Windows app

Build output goes **only** to `D:\Temp\vise-manager-build` by default, with parallelism
capped to 2 cores:

```powershell
cd tools/vise-manager
python build.py              # tests -> PyInstaller -> exe --self-test
python build.py --dry-run    # show planned commands/env only
```

Result: `D:\Temp\vise-manager-build\dist\VISE-Manager\VISE-Manager.exe`.

`build.py` redirects `PYINSTALLER_CONFIG_DIR`, `TMP`/`TEMP`, and PyInstaller's work/dist
paths under the build directory, and pins `OMP_NUM_THREADS=2`,
`OPENBLAS_NUM_THREADS=2`, `MAKEFLAGS=-j2`, `CMAKE_BUILD_PARALLEL_LEVEL=2`.

## Layout

```text
tools/vise-manager/
├─ vise_manager/
│  ├─ app.py, __main__.py        # entry point, --version / --self-test / --runner
│  ├─ models.py                  # shared dataclasses + error types
│  ├─ runners.py, updater.py     # runner detection + GitHub atomic updater
│  ├─ ini_edit.py, mods.py, presets.py
│  ├─ log_tail.py, bundle.py     # log tailer + sanitized report bundle
│  ├─ settings.py                # %LOCALAPPDATA%\VISE\manager-settings.json
│  └─ ui/                        # PyQt5 Vice Dusk shell & pages
├─ assets/vise-manager.ico       # generated app icon
├─ tests/                        # pytest suite (offline)
├─ ARCHITECTURE.md               # v1.0 build contract & safety rules
├─ build.py, VISE-Manager.spec   # PyInstaller pipeline
```

## Safety model

- **No telemetry:** GitHub is contacted only for release/update checks (toggleable via
  *Auto-check updates* in the sidebar, or manually via *Check for updates*).
- **Non-destructive updates:** staged writes with rollback, SHA-256 verification of every
  listed bundle file, pre-update backup directory, and strict preservation of user config,
  mods, scripts, packages, custom plugins, and runner files.
- **Sanitized reports:** exported bundles redact user-profile paths, bearer tokens, and
  `token = ...` values; raw `vise.ini` is never included.

See [`ARCHITECTURE.md`](ARCHITECTURE.md) for the full module contracts.
