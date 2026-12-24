# VISE Manager — v1.0 Build Contract

VISE Manager is a standalone Windows desktop companion app for **VISE** (GTA VI `1.0.2.1`
script extender). It detects runner installs, updates VISE from GitHub releases, edits
`vise.ini` without losing comments, manages `.asi` plugins / `.luau` scripts and
`vise.xml_preset.v1` tuning presets, tails `vise.log` live, and exports sanitized bug
report bundles.

## Ground Rules (all subagents)

- **Worktree:** `F:\vise-worktrees\vise-manager` (branch `feat/vise-manager`). Session
  working directory is already the worktree root.
- **Source root:** `tools/vise-manager/`. Only create/edit files owned by your subagent
  (see ownership table). Never edit files owned by another subagent, repo-root files, or
  anything outside `tools/vise-manager/`.
- **Do not commit, do not push, do not touch `main`.** The orchestrator commits.
- **Stack (already installed, use only these):** Python 3.13 stdlib + PyQt5 5.15 for the
  UI, pytest 9 for tests, PyInstaller 6.20 for packaging. No new pip/npm/cargo installs.
  No network access in tests; inject fetchers/openers instead.
- **Build output:** ONLY inside `D:\Temp\vise-manager-build`. Never write build
  artifacts to `C:\` or into the worktree. Runtime test data goes in pytest `tmp_path`.
- **Build parallelism:** cap at 2 cores (`MAKEFLAGS=-j2`,
  `CMAKE_BUILD_PARALLEL_LEVEL=2`, `OMP_NUM_THREADS=2`, pytest serial or `-n 2` max).
- **Bytecode:** run Python with `PYTHONDONTWRITEBYTECODE=1` where practical.
- **Python style:** `from __future__ import annotations`, type hints, dataclasses from
  `vise_manager.models`, docstrings on public functions. Keep imports side-effect free.
- **Errors:** raise subclasses of `ViseManagerError` from `vise_manager.models`
  (`RunnerError`, `UpdateError`, `IniError`, `ModToggleError`, `PresetError`,
  `LogTailError`) with short user-readable messages.
- **Do not change** `vise_manager/models.py`, `vise_manager/__init__.py`,
  `tests/conftest.py`, `pytest.ini`, or this file. If the contract is missing something,
  add helpers inside your own module.
- **Tests:** run from `tools/vise-manager` with
  `python -m pytest tests/test_<yours>.py -q`. Use the `make_runner` fixture in
  `tests/conftest.py` (creates a fake runner dir with `vise-bundle.json`, `vise_core.dll`,
  `xinput1_4.dll`, `plugins/`, `scripts/`, `vise.ini`, `vise.log`).

### File Ownership

| Owner | Files |
| :--- | :--- |
| Orchestrator | `ARCHITECTURE.md`, `README.md`, `vise_manager/__init__.py`, `vise_manager/models.py`, `tests/conftest.py`, `pytest.ini` |
| Subagent 1 | `vise_manager/runners.py`, `vise_manager/updater.py`, `tests/test_runners.py`, `tests/test_updater.py` |
| Subagent 2 | `vise_manager/ini_edit.py`, `vise_manager/mods.py`, `vise_manager/presets.py`, `tests/test_ini_edit.py`, `tests/test_mods.py`, `tests/test_presets.py` |
| Subagent 3 | `vise_manager/log_tail.py`, `vise_manager/bundle.py`, `tests/test_log_tail.py`, `tests/test_bundle.py` |
| Subagent 4 | `vise_manager/ui/**`, `vise_manager/app.py`, `vise_manager/__main__.py`, `vise_manager/settings.py`, `assets/vise-manager.ico`, `tests/test_ui_smoke.py` |
| Subagent 5 | `build.py`, `VISE-Manager.spec`, `tests/test_e2e_integration.py`, `tests/test_build_script.py`, optional `run-build.ps1` |

Backend modules (`runners.py`, `updater.py`, `ini_edit.py`, `mods.py`, `presets.py`,
`log_tail.py`, `bundle.py`) currently exist as tiny **stubs** so the UI can import during
parallel work. The owning subagent must replace its stub file with the full
implementation, keeping the public names and signatures below.

---

## Contract 1 — Runner Detection (`vise_manager/runners.py`) & Updater (`vise_manager/updater.py`)

### `runners.py`

```python
detect_runners(env: Mapping[str, str] | None = None) -> list[RunnerInstall]
```
Auto-detects installs using `env` (defaults to `os.environ`) — never read real user
folders in tests; inject `env={"LOCALAPPDATA": str(tmp), "APPDATA": str(tmp)}`.
- **Bogdy / VIctoryBogdy**: `%LOCALAPPDATA%\VIctoryBogdy\launcher\versions\*`
  (see `scripts/Install-VISE.cmd` lines ~799-920: `VIctoryBogdy\launcher`, `versions`,
  optional `config.json` `selected` version). Each version folder that contains a runner
  executable and/or VISE files is an install (`launcher="Bogdy"`, `detected_by="bogdy-versions"`).
- **VODKA**: `%APPDATA%\app.skuza.vodka\launcher-config.json` -> `paths.larpExe`; the
  containing directory is the runner dir (`launcher="VODKA"`, `detected_by="vodka-config"`).
  Reject malformed/missing config silently. Also check sibling `vodka*.exe`-style layouts.
- **ReVictory**: scan plausible roots under `%LOCALAPPDATA%` / `%APPDATA%` (e.g.
  `ReVictory`, `VIctory`, `revictory`, `victory`) for a runner dir containing
  `xinput1_4.dll`, `xinput1_4.dll.off`, `vise_core.dll`, `vise-bundle.json`, or a
  `*victory*.exe`. `launcher="ReVictory"`, `detected_by="revictory"`.
- Dedupe by resolved `runner_dir`; deterministic order (Bogdy, VODKA, ReVictory). Missing
  folders are skipped, never raise. `id` must be a stable slug (`bogdy-<version>`, `vodka`,
  `revictory`, `custom-<8hex>`), `label` human friendly.

```python
find_runner_exe(runner_dir: Path) -> Path | None
inspect_install(runner_dir: Path) -> InstalledBundle
add_custom_runner(path: str | Path) -> RunnerInstall
```
- `inspect_install`: reads `<runner_dir>/vise-bundle.json` (version/abi/target_build/
  platform/manifest); `enabled` = `xinput1_4.dll` exists; counts active
  `plugins/*.asi` & `plugins/.disabled/*.asi`, active `scripts/*.luau` &
  `scripts/.disabled/*.luau`; `has_ini`, `has_log`. Missing/invalid manifest -> fields
  `None`, `error` message, no exception.
- `add_custom_runner(path)`: accepts a runner folder, a runner exe path, or a folder whose
  obvious subfolder (`bin/`, `target/release/`) is the runner folder. Validates it looks
  like a runner dir (has runner exe, `xinput1_4.dll(.off)`, `vise_core.dll`, or
  `vise-bundle.json`), else raise `RunnerError`. Returns `RunnerInstall(is_custom=True,
  launcher="Custom", detected_by="custom", id="custom-<sha1(path)[:8]>")`.

### `updater.py`

```python
GITHUB_API_URL = "https://api.github.com/repos/letilav0/VISE/releases/latest"
WINDOWS_ASSET_RE = re.compile(r"^VISE-Runner-Bundle-(\d+(?:\.\d+){1,3})-windows-x64\.zip$")

fetch_latest_release(timeout: float = 15.0, opener: Callable[..., Any] | None = None) -> ReleaseInfo
plan_update(install: RunnerInstall, bundle: InstalledBundle | None, release: ReleaseInfo) -> UpdatePlan
perform_update(plan: UpdatePlan, *, work_dir: Path,
               fetch_bytes: Callable[[ReleaseInfo], bytes] | None = None,
               progress: Callable[[str], None] | None = None) -> UpdateResult
```
- `fetch_latest_release`: GET `GITHUB_API_URL` with `Accept: application/vnd.github+json`
  and a User-Agent; select the Windows x64 asset matching `WINDOWS_ASSET_RE`; strip leading
  `v` from `tag_name` for `version`. Raise `UpdateError` on network/HTTP/JSON errors or
  when no Windows bundle asset exists. `opener` is injectable (urllib `OpenerDirector`-like
  `.open(request, timeout=...)` returning a context-manager response with `.read()`).
- `plan_update`: compare semantic versions numerically (`0.9.10 > 0.9.8`); `needs_update`
  true when bundle manifest missing, current version unparseable/lower, or ABI/build differs
  and newer release exists. Reason string for the UI.
- `perform_update`: full safe atomic upgrade:
  1. `fetch_bytes(plan.release)` (injectable; default downloads `asset_url` via urllib with
     the release's asset). Save zip under `work_dir/downloads/`.
  2. Reject zip entries with absolute paths, drive letters, `..`, backslashes escaping, or
     symlink entries. Locate `SHA256SUMS.txt` (root or single top-level dir), parse
     `<64hex>  <relative posix path>` lines, verify every listed file's SHA-256 against the
     extracted bytes; reject on mismatch/missing. Reject archives with no `SHA256SUMS.txt`.
  3. Read new `vise-bundle.json` from archive (must be `vise.bundle_manifest.v1`).
  4. **Preserve unconditionally:** `vise.ini` (+ any `*.ini` in `preserved_user_files`),
     `mods/**`, `packages/**` (incl `.disabled`), `scripts/**` (existing files; never
     overwrite or delete user scripts), `plugins/vise-menu-settings.json`,
     `plugins/vise-mnk.ini`, all paths in old or new `preserved_user_files`, third-party
     plugins not listed in old/new `bundled_plugins`, runner executables, `SDL3.dll`,
     `*.toml`, `data/`, `saves/`.
  5. Runtime files allowed to update: `xinput1_4.dll` (or `xinput1_4.dll.off` when VISE is
     disabled), `vise_core.dll`, `vise-bundle.json`, `profiles/**`, `plugins/**` only for
     old/new bundled plugins, `tools/**`, `README*`, `SHA256SUMS.txt`. Never delete
     unknown/user files.
  6. Backup every existing file that will be replaced to
     `work_dir/backups/<UTC timestamp>-<install_id>/<relative path>` (copy2). Stage new
     files next to their destination and `os.replace` them one by one; on any error roll
     back from backup (restore or remove newly created files) and return
     `UpdateResult(ok=False, error=...)` — runner dir must be byte-identical to before.
  7. Call `progress(message)` as it goes if provided; append to `result.log`; fill
     `files_written`, `files_preserved`, `backup_dir`, `downloaded_asset`. Never raise for
     expected failures; return `UpdateResult(ok=False, error=str(exc))`.
  8. Even when the bundle lists `vise.ini` or `mods/**` in the archive, do not overwrite
     them (skip + record in `files_preserved`).

Tests must cover: version compare, asset selection, SHA mismatch rejection (no runner
changes), zip traversal rejection, preserved `vise.ini`/`mods/`/user script/custom plugin,
disabled-proxy `.off` update, backup creation + rollback, mock opener/fetch (offline).

---

## Contract 2 — `vise.ini`, Plugins/Scripts, Presets

### `vise_manager/ini_edit.py`

Lossless comment/format-preserving INI parser/editor matching VISE's `core_config.cpp`
rules. Read `core/src/core_config.cpp` (and `scripts/vise-manage.py` helpers) for exact
comment/quote/trim/case semantics.

```python
class IniDocument:
    def __init__(self, text: str) -> None: ...
    @property
    def text(self) -> str: ...            # current full text
    @property
    def entries(self) -> list[IniEntry]: ...
    def sections(self) -> list[str]: ...
    def value(self, section: str, key: str) -> str | None: ...   # logical unquoted value
    def raw_value(self, section: str, key: str) -> str | None: ...
    def set_value(self, section: str, key: str, value: str) -> str: ...  # returns new full text
    def remove(self, section: str, key: str) -> str: ...

def parse_ini(text: str) -> IniDocument
def set_ini_value(text: str, section: str, key: str, value: str) -> str
def remove_ini_key(text: str, section: str, key: str) -> str
```
Requirements:
- Preserve every untouched byte: comments (full-line and inline), blank lines, spacing,
  key casing, section order, CRLF vs LF (per line / document), UTF-8 BOM, final newline
  presence (or absence). Editing a value changes only the value span on that line.
- `#` and `;` start inline comments only **outside** quotes; quoted `"ab#cd;"` stays
  intact. Value unquoting handles surrounding double/single quotes and `\"` escapes.
- Keys before any `[section]` header belong to `[vise]`. Section/key lookup case-insensitive
  if core does so — match core; store the original spelling in `entries`.
- `set_value`: updates the effective (last) matching assignment in place keeping
  surrounding spacing and trailing inline comment; if absent, inserts inside the target
  section (after its last non-blank line; creates `[section]` at EOF if needed). When the
  new value contains `#`, `;`, leading/trailing whitespace, or the existing raw value was
  quoted, emit a double-quoted value (escape `\` and `"`). Reject newlines/control chars in
  values with `IniError`.
- `remove`: removes only matching assignment line(s) (effective one) preserving everything
  else; no error if absent.
- Malformed lines are preserved and ignored, never crash.

### `vise_manager/mods.py`

```python
def list_plugins(runner_dir: Path) -> list[PluginItem]
def toggle_plugin(runner_dir: Path, name: str, enabled: bool) -> PluginItem
def list_scripts(runner_dir: Path) -> list[ScriptItem]
def toggle_script(runner_dir: Path, name: str, enabled: bool) -> ScriptItem
def is_proxy_enabled(runner_dir: Path) -> bool
def set_proxy_enabled(runner_dir: Path, enabled: bool) -> bool
```
- Plugins: top-level `plugins/*.asi` (enabled) and `plugins/.disabled/*.asi` (disabled).
- Scripts: top-level `scripts/*.luau` (enabled) and `scripts/.disabled/*.luau` (disabled).
  Do not list `scripts/lib/**` modules.
- Toggle = move file between active dir and `.disabled/` (create dir if needed, `name`
  must be a bare basename, refuse traversal and refuse to clobber an existing destination;
  missing source raises `ModToggleError`). Enabled=True moves disabled -> active.
- Proxy toggle follows `docs/launcher-integration.md`: disable renames `xinput1_4.dll` ->
  `xinput1_4.dll.off`; enable renames `.off` -> `xinput1_4.dll` but never clobbers an
  existing `xinput1_4.dll` (raise `ModToggleError`). Return resulting enabled state.

### `vise_manager/presets.py`

Formats (see `examples/tuning-presets-demo/` and
`plugins/vise-vfs/src/xml_preset_registry.hpp`):
- Manifest `mods/patches/<dir>/preset.json`: `schema="vise.xml_preset.v1"`, `id` slug,
  `title`, optional `description`, optional `group` slug, optional `conflicts_with`
  (list of ids, advisory), optional `default_enabled` (default `true`), non-empty `patches`
  list of `*.vpatch.json` filenames in the same folder.
- State `mods/.vise_presets.json`: compact JSON
  `{"schema":"vise.xml_preset_state.v1","enabled":{"<id>":true,...}}` with ids sorted.
- Radio groups: at most one enabled preset per `group`; explicit-on from state wins
  (lowest id if several), otherwise lowest id among the enabled stays on. Replicate
  `detail::enforce_radio_groups` exactly.

```python
def scan_presets(mods_root: Path) -> list[PresetInfo]
def save_preset_state(mods_root: Path, presets: Sequence[PresetInfo]) -> Path
def set_preset_enabled(mods_root: Path, preset_id: str, enabled: bool) -> list[PresetInfo]
def detect_patch_conflicts(mods_root: Path, *, enabled_only: bool = False) -> list[PresetConflict]

def patch_conflicts(documents: Sequence[tuple[str, dict[str, Any]]]) -> list[PresetConflict]
```
- `scan_presets`: recursively discover `preset.json` under `mods_root` (skip dot dirs,
  symlinks, depth > 8, bad manifests, duplicate ids — skip silently, keep valid ones).
  Validate like the C++ registry (64 KiB cap, slug rules, patch filename rules). Overlay
  state, then enforce radio groups. `relative_dir` is relative to `mods_root` with `/`.
  `missing_patches` lists declared files not present on disk.
- `save_preset_state`: atomic write via `mods/.vise_presets.json.tmp` + `os.replace`,
  compact separators `(",",":")`, sorted ids, exactly the schema above.
- `set_preset_enabled`: scans, finds id (unknown -> `PresetError`), sets enabled and turns
  off every other enabled preset in the same group when enabling, saves state, returns the
  refreshed list.
- `detect_patch_conflicts`: match `tools/vpatch_check.py conflicts` semantics and ordering
  exactly (priority, mod, source path; disabled patches skipped when enabled_only and
  owned by a disabled preset; standalone `.vpatch.json` always active; `set_attr`
  same path+attr, `set_text` same path (`field="#text"`), `remove_node` vs written/removed
  (`field="#node"`), overlapping `bitset_set`/`bitset_clear` masks on same path/attr
  (`detail="bitset overlap"`), etc.). Read `tools/vpatch_check.py` implementation; test
  parity against it directly (import it by path) on the repo examples and synthetic data.

---

## Contract 3 — Log Tailer (`vise_manager/log_tail.py`) & Bug Report Bundle (`vise_manager/bundle.py`)

VISE writes `vise.log` lines like `[LEVEL] message` (`ERROR|WARN|INFO|DEBUG|TRACE`,
see `core/src/log_writer.cpp` / `log_level_label` in `core_dll.cpp`). Messages often start
with a source tag such as `[vise-vfs] ...` or `loaded plugin '...'`.

```python
# log_tail.py
def parse_log_line(raw: str, number: int = 0) -> LogLine
class LogTailer:
    def __init__(self, path: Path, encoding: str = "utf-8") -> None: ...
    def poll(self) -> list[LogLine]        # incremental: only new complete lines
    def read_tail(self, max_lines: int = 500) -> list[LogLine]
    def reset(self) -> None
    @property
    def path(self) -> Path: ...
def filter_lines(lines: Sequence[LogLine], *, levels: set[str] | None = None,
                 plugins: set[str] | None = None, search: str = "",
                 regex: bool = False) -> list[LogLine]
def log_summary(lines: Sequence[LogLine]) -> dict[str, int]
```
- Parser: case-insensitive level bracket at line start; unknown/missing -> `"OTHER"`.
  Plugin: first bracket token right after the level when it looks like a module/plugin id
  (e.g. `[vise-vfs]`, `[vise-menu]`, `[stream:...]`? keep sensible: leading `[token]`
  that is not a level). `message` is the remainder trimmed; `raw` untouched.
- `LogTailer.poll()` handles: missing file (return []), append-only updates, file
  truncation/rotation (re-read from start when size shrinks or inode/identity changes),
  partial last line buffered until newline, encoding errors replaced. `read_tail` returns
  last N lines regardless of poll position.
- `filter_lines`: all filters AND-combined; levels case-insensitive; plugins exact match
  case-insensitive; search substring or regex (invalid regex -> no crash, empty or raise
  LogTailError — pick and document); preserves order.
- `log_summary`: counts per level plus `"total"` and `"plugins"` dict? Keep contract
  concrete: returns `{"total": int, "ERROR": int, "WARN": int, "INFO": int,
  "DEBUG": int, "TRACE": int, "OTHER": int}`.

```python
# bundle.py
DEFAULT_REPORT_SCHEMA = "vise.report_bundle.v1"

def sanitize_text(text: str, *, home: Path | None = None,
                  extra_secrets: Sequence[str] = ()) -> str
def sanitize_line(line: str, *, home: Path | None = None,
                  extra_secrets: Sequence[str] = ()) -> str
def default_report_name(runner_dir: Path, now: datetime | None = None) -> str
def export_bug_report(runner_dir: Path, dest_zip: Path, *, now: datetime | None = None,
                      app_version: str = APP_VERSION, extra_notes: str = "",
                      log_limit: int | None = None) -> Path
```
- Sanitization: replace the user's home directory / `C:\Users\<name>` (and POSIX
  `/home/<name>`, `/Users/<name>`) with `%USERPROFILE%`; redact `token = ...`,
  `Bearer ...`, `authorization: ...` values as `REDACTED`; also accept `extra_secrets`
  strings to replace. Idempotent, never touches unrelated text.
- `export_bug_report` writes zip atomically (`.tmp` then replace; create parent dirs) with:
  - `vise.log` — sanitized copy of the runner's `vise.log` (if missing, include a short
    placeholder note instead of failing);
  - `vise-bundle.json` — copy of the installed manifest if present;
  - `report.json` — UTF-8 JSON with `schema`, `generated_at` (ISO UTC), `app_version`,
    `runner_dir` (sanitized display), `log_summary`, `bundled_manifest`,
    `active_plugins`, `disabled_plugins`, `active_scripts`, `disabled_scripts`,
    `presets` (list of `{id,title,enabled,group}` from `mods/patches`), `preset_conflicts`
    (count/details optional), `notes`, `files`.
  - Include `vise.ini`? NO raw config (may contain tokens); optionally a `config_summary`
    of non-secret keys only — keep it simple and safe.
- `default_report_name`: e.g. `vise-report-<runner-folder-name>-<YYYYMMDD-HHMMSS>.zip`.
- Use `mods.list_plugins/list_scripts` and `presets.scan_presets` if available; wrap
  import errors gracefully so bundling still works standalone.

---

## Contract 4 — Desktop UI (`vise_manager/ui/**`, `app.py`, `__main__.py`, `settings.py`, `assets/`)

Stack: PyQt5 (Widgets), no QML/WebEngine. Target: sleek, lightweight native Windows
window with the **Vice Dusk** aesthetic borrowed from `site/styles.css`:
- Background `#1d202e`; layered "dark glass" panels (`#242838`–`#2a2e42`) with subtle
  1px borders; accent gradient/duo **`#f08a4b`** → **`#ff6b9d`**; text `#f5f2f8`, muted
  `#a6a0b5`; status colors red `#f47067`, yellow `#daaa3f`, green `#6bc46d`, blue
  `#539bf5`. Typography: display/headers Outfit/Oswald if present else
  Segoe UI Variable / Segoe UI; monospace Cascadia Mono / Consolas. Sharp minimal corners
  (small radius, 6-10px), generous spacing, tasteful hover/focus states. No default
  Windows-grey Qt look anywhere.
- Keyboard navigation: `Ctrl+1/2/3` switch pages, `F5` refresh current page, `Ctrl+Q`
  quit, arrow/tab focus traversal, Enter/Space activation, visible focus ring. Sidebar
  nav buttons; status/toast area for feedback.
- Window/app icon: generate a multi-size `assets/vise-manager.ico` (16–256 px) with Pillow
  (installed) matching the Vice Dusk palette; set `QApplication` window icon too.
- Pages (left sidebar + `QStackedWidget`):
  1. **Runners & Updates** — auto-detected installs (`detect_runners()` + saved custom
     dirs), each card/row: label, path, version/ABI/target build, VISE enabled state
     (proxy on/off toggle -> `set_proxy_enabled`), plugin/script counts from
     `inspect_install`, runner exe. Buttons: `Refresh`, `Add custom folder...`
     (`QFileDialog.getExistingDirectory` + `add_custom_runner`), `Check for updates`
     (`fetch_latest_release` + `plan_update` in background thread, shows latest version,
     release notes, update availability), `Update` (`perform_update` in background thread
     with `work_dir` under `%LOCALAPPDATA%\VISE\manager-updates`, live progress log, refresh
     after). Keep the UI responsive; no network on startup.
  2. **Config & Presets** — runner selector combo; sub-tabs or sections:
     - **vise.ini**: structured table of entries (section / key / value) + edit field +
       Apply -> `IniDocument.set_value` -> atomic save (temp + replace), showing raw text
       preview so comments/formatting visibly stay intact; shows "file missing" state.
     - **Plugins & Scripts**: two lists with enabled/disabled pills and toggle buttons
       (`list_plugins`/`toggle_plugin`, `list_scripts`/`toggle_script`), counts summary.
     - **Tuning Presets**: presets from `scan_presets` with title, id, group badge,
       description, enabled toggle (`set_preset_enabled`, radio group exclusion visible);
       conflict panel from `detect_patch_conflicts` listing mods/target/path/detail.
       Refresh button. Graceful empty states when no `mods/patches`.
  3. **Logs & Reports** — runner selector; live `vise.log` view (monospace, colored by
     level) driven by `QTimer` (~400ms) + `LogTailer.poll()`; severity filter (multi-toggle
     or combo incl. ERROR/WARN/INFO/DEBUG/TRACE/OTHER), plugin filter combo, search box
     (`filter_lines`), Pause/Resume, Clear view, auto-scroll toggle, line stats.
     **Export bug report** button -> `QFileDialog.getSaveFileName` with
     `default_report_name` -> `export_bug_report` -> shows resulting path toast. Also
     expose a method the tests can call without a dialog
     (`export_report_to(path)` or similar).
  - Sidebar footer: app version `v1.0.0`, small "VISE Manager" wordmark, maybe theme
    toggle (Vice Dusk default, optional Midnight variant).
- `app.py`:
  ```python
  def main(argv: Sequence[str] | None = None) -> int
  ```
  Flags: `--version` (print `VISE Manager <ver>`, return 0), `--self-test` (construct
  `QApplication` + `MainWindow` without blocking, process events, close, print
  `self-test OK`, return 0), `--runner <dir>` (optional preselected runner). High-DPI
  friendly; call `QApplication.setStyle("Fusion")` + custom QSS/palette. On Windows,
  enable dark title bar via `DwmSetWindowAttribute` (attribute 20) if available (best-effort).
- `vise_manager/__main__.py`: `raise SystemExit(main())`.
- `settings.py`: `ManagerSettings` dataclass (`last_runner`, `custom_runners: list[str]`,
  `theme`, `window_geometry` optional str, `export_dir`), `load_settings(path=None)` /
  `save_settings(settings, path=None)` persisted as JSON at
  `%LOCALAPPDATA%\VISE\manager-settings.json` (fallback `~/.vise-manager/settings.json`),
  atomic write; `path=None` resolves env at call time.
- Backend modules are being implemented in parallel (currently stubs). Code strictly
  against the contracts above. Catch `ViseManagerError` (and unexpected `Exception` at
  action boundaries) and show a friendly inline error/toast — never crash or freeze.
- Tests (`tests/test_ui_smoke.py`): set `QT_QPA_PLATFORM=offscreen` before creating
  `QApplication`; build a window with a `make_runner` dir (monkeypatch/override runner
  list as needed), switch all pages, exercise page refresh methods, ensure no exceptions;
  keep timers stopped/cleanup. No modal dialogs in tests.

---

## Contract 5 — Automated Tests & Build Verification (`build.py`, `VISE-Manager.spec`)

```python
# build.py (run from tools/vise-manager)
DEFAULT_BUILD_DIR = r"D:\Temp\vise-manager-build"
def build_env(base: Mapping[str, str] | None = None, build_dir: Path = ...) -> dict[str, str]
def main(argv: Sequence[str] | None = None) -> int
```
- CLI: `python build.py [--out-dir DIR] [--skip-tests] [--skip-exe] [--dry-run]`.
  Default out-dir **`D:\Temp\vise-manager-build`** (never C:). Steps:
  1. run pytest (`sys.executable -m pytest -q`) unless `--skip-tests`;
  2. clean `<out>/pyinstaller`/`<out>/dist` if requested (`--clean` default on);
  3. run PyInstaller with `VISE-Manager.spec`, `--noconfirm`, `--distpath <out>/dist`,
     `--workpath <out>/work`; child env from `build_env()` setting
     `PYINSTALLER_CONFIG_DIR=<out>/pyinstaller-cache`, `TMP`/`TEMP=<out>/tmp`,
     `PYTHONDONTWRITEBYTECODE=1`, `OMP_NUM_THREADS=2`, `OPENBLAS_NUM_THREADS=2`,
     `MAKEFLAGS=-j2`, `CMAKE_BUILD_PARALLEL_LEVEL=2`. Build artifacts only under out-dir;
  4. verify `dist\VISE-Manager\VISE-Manager.exe` exists; smoke-run
     `VISE-Manager.exe --self-test` with `QT_QPA_PLATFORM=offscreen`, timeout ~120s,
     expect exit code 0;
  5. print clear summary and exit 0/1.
- `--dry-run` prints planned commands/env without executing (used by unit tests; never
  hardcode a C: build path).
- `VISE-Manager.spec`: onedir windowed (`console=False`), name `VISE-Manager`, entry
  `vise_manager/__main__.py` (pathex `['.']`), icon `assets/vise-manager.ico` if present,
  excludes heavy unused Qt modules to keep size down (QtWebEngine*, QtQml, QtQuick,
  QtMultimedia, QtSql, QtTest, QtBluetooth, QtNfc, QtPositioning, QtSensors, QtSerialPort,
  QtWebSockets, QtXmlPatterns, tkinter). Include package data only if needed.
- `tests/test_e2e_integration.py`: one realistic flow across real modules (fake runner
  with `vise.ini` comments, `.asi`/`.luau` files, preset folders with radio group +
  conflicting patches, `vise.log`) — inspect, edit ini preserving comments, toggle
  plugin/script, toggle radio presets, detect conflicts, tails+filter logs, export report
  zip, assert sanitized contents. UI smoke optional/guarded offscreen.
- `tests/test_build_script.py`: `build_env()` caps + out-dir defaults; `--dry-run` exits 0
  and prints `D:\Temp\vise-manager-build`; no writes outside tmp.
- After the other subagents finish, the orchestrator will run the full suite and ask
  Subagent 5 to finalize a clean end-to-end build in `D:\Temp\vise-manager-build`.
