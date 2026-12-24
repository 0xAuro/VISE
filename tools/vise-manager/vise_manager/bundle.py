"""Sanitized crash/bug report bundle export.

Follows Contract 3 of ``ARCHITECTURE.md``: redact user profile paths and
credentials, then write ``vise.log``, ``vise-bundle.json`` (when present) and
``report.json`` into an atomically replaced zip archive. Raw ``vise.ini`` is
never included.
"""

from __future__ import annotations

import json
import os
import re
import zipfile
from datetime import datetime, timezone
from pathlib import Path
from typing import Any, Sequence

from .log_tail import log_summary, parse_log_line
from .models import (
    APP_NAME,
    APP_VERSION,
    PRESET_MANIFEST_SCHEMA,
    LogTailError,
)

DEFAULT_REPORT_SCHEMA = "vise.report_bundle.v1"

_HOME_PLACEHOLDER = "%USERPROFILE%"
_REDACTED = "REDACTED"

_QUOTED_VALUE = r"\"(?:[^\"\\\r\n]|\\.)*\"|'(?:[^'\\\r\n]|\\.)*'"
_UNQUOTED_VALUE = r"[^\s,;\"']+"
_VALUE_PATTERN = r"(?:" + _QUOTED_VALUE + r"|" + _UNQUOTED_VALUE + r")"

_AUTH_RE = re.compile(
    r"\b(authorization)([ \t]*[:=][ \t]*)([^\r\n]+)",
    re.IGNORECASE,
)
_BEARER_RE = re.compile(
    r"\b(bearer)([ \t]+)(" + _QUOTED_VALUE + r"|" + _UNQUOTED_VALUE + r")",
    re.IGNORECASE,
)
_SECRET_KEY_RE = re.compile(
    r"\b((?:[A-Za-z0-9-]+_)?token|api[_-]?key|password|passwd|secret)"
    r"([ \t]*[=:][ \t]*)(" + _VALUE_PATTERN + r")",
    re.IGNORECASE,
)
_JSON_SECRET_RE = re.compile(
    r'("(?:[A-Za-z0-9-]+_)?(?:token|authorization|api[_-]?key|password|passwd|secret)"'
    r'[ \t]*:[ \t]*)("(?:[^"\\\r\n]|\\.)*"|[^\s,;}\]\r\n]+)',
    re.IGNORECASE,
)
_JSON_SECRET_KEY_RE = re.compile(
    r"^(?:(?:[A-Za-z0-9-]+_)?token|authorization|api[_-]?key|password|passwd|secret)$",
    re.IGNORECASE,
)

_WINDOWS_USERS_RE = re.compile(
    r"(?<![A-Za-z0-9_])[A-Za-z]:[\\/]+Users[\\/]+[^\\/\s\"'<>|:;,)\]}{]+",
    re.IGNORECASE,
)
_POSIX_HOME_RE = re.compile(
    r"(?<![A-Za-z0-9_./\\])/(?:home|Users)/[^/\s\"'<>|:;,)\]}{]+",
    re.IGNORECASE,
)


def _home_prefix_pattern(home: Path) -> re.Pattern[str] | None:
    """Build a case-insensitive pattern matching ``home`` as a path prefix."""
    text = str(home).strip()
    if not text:
        return None
    normalized = re.sub(r"[\\/]+", "/", text).rstrip("/")
    if not normalized:
        return None
    parts = normalized.split("/")
    body = r"[\\/]+".join(re.escape(part) for part in parts)
    if not body:
        return None
    return re.compile(
        r"(?<![A-Za-z0-9_])" + body + r"(?![A-Za-z0-9_.-])",
        re.IGNORECASE,
    )


def sanitize_text(
    text: str,
    *,
    home: Path | None = None,
    extra_secrets: Sequence[str] = (),
) -> str:
    """Redact home directories, credentials and caller-supplied secrets.

    * The supplied ``home`` (and the current user's home) plus any
      ``C:\\Users\\<name>``, ``/home/<name>`` or ``/Users/<name>`` prefix is
      replaced with ``%USERPROFILE%``.
    * ``token = ...`` / ``token=...``, ``Authorization: ...``, ``Bearer ...``
      and ``password``/``secret``/``api_key`` values become ``REDACTED``.
    * Every non-empty string in ``extra_secrets`` is replaced literally with
      ``REDACTED`` (longest strings first).

    The operation is idempotent and leaves unrelated text untouched.
    """
    if not text:
        return text
    result = text

    if isinstance(extra_secrets, str):
        extra_secrets = [extra_secrets]
    secrets = sorted(
        {str(secret) for secret in extra_secrets if secret is not None and str(secret)},
        key=len,
        reverse=True,
    )
    for secret in secrets:
        lowered = secret.lower()
        if lowered in _REDACTED.lower() or lowered in _HOME_PLACEHOLDER.lower():
            continue
        if secret in result:
            result = result.replace(secret, _REDACTED)

    home_candidates: list[Path] = []
    if home is not None:
        home_candidates.append(Path(home))
    try:
        actual_home = Path.home()
    except (RuntimeError, OSError):
        actual_home = None
    if actual_home is not None:
        home_candidates.append(actual_home)

    seen_patterns: set[str] = set()
    for candidate in home_candidates:
        pattern = _home_prefix_pattern(candidate)
        if pattern is None:
            continue
        key = pattern.pattern.lower()
        if key in seen_patterns:
            continue
        seen_patterns.add(key)
        result = pattern.sub(_HOME_PLACEHOLDER, result)

    result = _WINDOWS_USERS_RE.sub(_HOME_PLACEHOLDER, result)
    result = _POSIX_HOME_RE.sub(_HOME_PLACEHOLDER, result)
    result = _AUTH_RE.sub(r"\1\2" + _REDACTED, result)
    result = _BEARER_RE.sub(r"\1\2" + _REDACTED, result)
    result = _SECRET_KEY_RE.sub(r"\1\2" + _REDACTED, result)
    result = _JSON_SECRET_RE.sub(r'\1"REDACTED"', result)
    return result


def sanitize_line(
    line: str,
    *,
    home: Path | None = None,
    extra_secrets: Sequence[str] = (),
) -> str:
    """Sanitize a single log line (same rules as :func:`sanitize_text`)."""
    return sanitize_text(line, home=home, extra_secrets=extra_secrets)


def default_report_name(runner_dir: Path, now: datetime | None = None) -> str:
    """Return the default report filename for ``runner_dir``."""
    stamp = (now or datetime.now()).strftime("%Y%m%d-%H%M%S")
    name = Path(runner_dir).name or "runner"
    return f"vise-report-{name}-{stamp}.zip"


def _utc_timestamp(now: datetime | None) -> str:
    """Format ``now`` (or the current time) as ISO UTC with a trailing ``Z``."""
    if now is None:
        current = datetime.now(timezone.utc)
    elif now.tzinfo is None:
        current = now.replace(tzinfo=timezone.utc)
    else:
        current = now.astimezone(timezone.utc)
    return current.strftime("%Y-%m-%dT%H:%M:%SZ")


def _sanitize_json_value(value: Any) -> Any:
    """Recursively sanitize string values (and secret keys) inside JSON data."""
    if isinstance(value, str):
        return sanitize_text(value)
    if isinstance(value, dict):
        result: dict[str, Any] = {}
        for key, item in value.items():
            key_text = str(key)
            if (
                _JSON_SECRET_KEY_RE.match(key_text)
                and isinstance(item, str)
                and item
            ):
                result[key_text] = _REDACTED
            else:
                result[key_text] = _sanitize_json_value(item)
        return result
    if isinstance(value, list):
        return [_sanitize_json_value(item) for item in value]
    return value


def _read_log_text(log_path: Path) -> str | None:
    """Read the log as text with replacement; return ``None`` when absent/unreadable."""
    try:
        data = log_path.read_bytes()
    except OSError:
        return None
    return data.decode("utf-8", errors="replace")


def _read_manifest(runner_dir: Path) -> tuple[dict[str, Any], str | None]:
    """Return ``(parsed manifest, sanitized raw text)`` for ``vise-bundle.json``."""
    manifest_path = runner_dir / "vise-bundle.json"
    if not manifest_path.is_file():
        return {}, None
    try:
        raw_text = manifest_path.read_bytes().decode("utf-8", errors="replace")
    except OSError:
        return {}, None
    try:
        parsed_any: Any = json.loads(raw_text.lstrip("\ufeff"))
        valid_json = True
    except ValueError:
        parsed_any = {}
        valid_json = False
    sanitized = sanitize_text(raw_text)
    if valid_json:
        try:
            json.loads(sanitized.lstrip("\ufeff"))
        except ValueError:
            # Sanitization changed the structure of a JSON document (e.g. a
            # header-style value inside a string); re-serialize cleanly.
            sanitized = (
                json.dumps(_sanitize_json_value(parsed_any), indent=2, ensure_ascii=False)
                + "\n"
            )
    parsed_dict = parsed_any if isinstance(parsed_any, dict) else {}
    return parsed_dict, sanitized


def _split_items(items: Any) -> tuple[list[str], list[str]]:
    """Split sibling inventory items into ``(active, disabled)`` names."""
    active: list[str] = []
    disabled: list[str] = []
    if not items:
        return active, disabled
    try:
        iterable = list(items)
    except TypeError:
        return active, disabled
    for item in iterable:
        name = getattr(item, "name", None)
        if name is None and isinstance(item, dict):
            name = item.get("name")
        if name is None and isinstance(item, str):
            name = item
        if not name:
            continue
        enabled = getattr(item, "enabled", None)
        if enabled is None and isinstance(item, dict):
            enabled = item.get("enabled", True)
        if enabled is None:
            enabled = True
        (active if bool(enabled) else disabled).append(str(name))
    return active, disabled


def _scan_inventory(runner_dir: Path, folder: str, suffix: str) -> tuple[list[str], list[str]]:
    """Fallback filesystem scan for plugins/scripts when siblings are stubs."""
    active_dir = runner_dir / folder
    disabled_dir = active_dir / ".disabled"

    def _names(directory: Path) -> list[str]:
        try:
            entries = [
                entry.name
                for entry in directory.iterdir()
                if entry.is_file() and entry.name.lower().endswith(suffix)
            ]
        except OSError:
            return []
        return sorted(entries, key=str.lower)

    return _names(active_dir), _names(disabled_dir)


def _plugin_lists(runner_dir: Path) -> tuple[list[str], list[str]]:
    """Inventory plugins via ``mods.list_plugins`` with a filesystem fallback."""
    try:
        from . import mods as mods_module

        active, disabled = _split_items(mods_module.list_plugins(runner_dir))
        if active or disabled:
            return active, disabled
    except Exception:
        pass
    return _scan_inventory(runner_dir, "plugins", ".asi")


def _script_lists(runner_dir: Path) -> tuple[list[str], list[str]]:
    """Inventory scripts via ``mods.list_scripts`` with a filesystem fallback."""
    try:
        from . import mods as mods_module

        active, disabled = _split_items(mods_module.list_scripts(runner_dir))
        if active or disabled:
            return active, disabled
    except Exception:
        pass
    return _scan_inventory(runner_dir, "scripts", ".luau")


def _fallback_presets(mods_root: Path) -> list[dict[str, Any]]:
    """Lightweight preset scan used when ``presets.scan_presets`` is unavailable."""
    patches_root = mods_root / "patches"
    if not patches_root.is_dir():
        return []
    state_enabled: dict[str, bool] = {}
    state_path = mods_root / ".vise_presets.json"
    try:
        state = json.loads(state_path.read_bytes().decode("utf-8", errors="replace"))
        if isinstance(state, dict) and isinstance(state.get("enabled"), dict):
            for key, value in state["enabled"].items():
                if isinstance(key, str) and isinstance(value, bool):
                    state_enabled[key] = value
    except (OSError, ValueError):
        pass
    try:
        candidates = sorted(patches_root.rglob("preset.json"), key=lambda p: str(p).lower())
    except OSError:
        return []
    entries: list[dict[str, Any]] = []
    seen: set[str] = set()
    for manifest_path in candidates:
        try:
            relative_parts = manifest_path.relative_to(patches_root).parts[:-1]
            if any(part.startswith(".") for part in relative_parts) or len(relative_parts) > 8:
                continue
            data = json.loads(manifest_path.read_bytes().decode("utf-8", errors="replace"))
            if not isinstance(data, dict):
                continue
            if data.get("schema") != PRESET_MANIFEST_SCHEMA:
                continue
            preset_id = data.get("id")
            if not isinstance(preset_id, str) or not preset_id.strip() or preset_id in seen:
                continue
            seen.add(preset_id)
            default_enabled = data.get("default_enabled", True)
            if not isinstance(default_enabled, bool):
                default_enabled = True
            enabled = state_enabled.get(preset_id, default_enabled)
            entries.append(
                {
                    "id": preset_id,
                    "title": sanitize_text(str(data.get("title") or preset_id)),
                    "enabled": bool(enabled),
                    "group": sanitize_text(str(data.get("group") or "")),
                }
            )
        except (OSError, ValueError):
            continue
    return entries


def _preset_entries(runner_dir: Path) -> list[dict[str, Any]]:
    """Return ``[{id, title, enabled, group}]`` via ``presets.scan_presets``."""
    mods_root = runner_dir / "mods"
    entries: list[dict[str, Any]] = []
    try:
        from . import presets as presets_module

        items = presets_module.scan_presets(mods_root)
        for item in items or []:
            entries.append(
                {
                    "id": str(getattr(item, "id", "")),
                    "title": sanitize_text(str(getattr(item, "title", "") or "")),
                    "enabled": bool(getattr(item, "enabled", False)),
                    "group": sanitize_text(str(getattr(item, "group", "") or "")),
                }
            )
    except Exception:
        entries = []
    if entries:
        return entries
    return _fallback_presets(mods_root)


def _preset_conflict_count(runner_dir: Path) -> int:
    """Count preset patch conflicts via ``presets.detect_patch_conflicts``."""
    try:
        from . import presets as presets_module

        conflicts = presets_module.detect_patch_conflicts(runner_dir / "mods")
        return len(list(conflicts or []))
    except Exception:
        return 0


def export_bug_report(
    runner_dir: Path,
    dest_zip: Path,
    *,
    now: datetime | None = None,
    app_version: str = APP_VERSION,
    extra_notes: str = "",
    log_limit: int | None = None,
) -> Path:
    """Write a sanitized bug report zip to ``dest_zip`` and return its path.

    Archive contents:

    * ``vise.log`` -- sanitized log copy (or a short placeholder note when the
      log is missing). ``log_limit`` keeps only the last N lines.
    * ``vise-bundle.json`` -- sanitized copy of the installed manifest when present.
    * ``report.json`` -- UTF-8 JSON with schema ``vise.report_bundle.v1``,
      ISO UTC timestamp, app version, sanitized runner dir, log summary, manifest
      summary, active/disabled plugins and scripts, presets, conflict count,
      notes and the list of included files.

    Raw ``vise.ini`` is never included. The archive is written to a sibling
    ``.tmp`` file and moved into place with :func:`os.replace`.
    """
    runner_path = Path(runner_dir)
    if not runner_path.is_dir():
        raise LogTailError(f"runner directory not found: {runner_path}")
    dest_path = Path(dest_zip)

    log_text = _read_log_text(runner_path / "vise.log")
    if log_text is None:
        sanitized_log = f"{APP_NAME}: vise.log was not found in the runner directory.\n"
        summary = log_summary([])
    else:
        if log_limit is None:
            raw_lines = log_text.splitlines()
            sanitized_log = sanitize_text(log_text)
        else:
            try:
                limit = max(0, int(log_limit))
            except (TypeError, ValueError):
                limit = 0
            all_lines = log_text.splitlines()
            raw_lines = all_lines[-limit:] if limit > 0 else []
            selected = "\n".join(raw_lines)
            if selected:
                selected += "\n"
            sanitized_log = sanitize_text(selected)
        summary = log_summary(
            [parse_log_line(raw, index + 1) for index, raw in enumerate(raw_lines)]
        )

    manifest_data, manifest_text = _read_manifest(runner_path)
    active_plugins, disabled_plugins = _plugin_lists(runner_path)
    active_scripts, disabled_scripts = _script_lists(runner_path)
    presets = _preset_entries(runner_path)
    conflict_count = _preset_conflict_count(runner_path)

    files = ["vise.log"]
    if manifest_text is not None:
        files.append("vise-bundle.json")
    files.append("report.json")

    report: dict[str, Any] = {
        "schema": DEFAULT_REPORT_SCHEMA,
        "generated_at": _utc_timestamp(now),
        "app_version": app_version,
        "runner_dir": sanitize_text(str(runner_path.resolve())),
        "log_summary": summary,
        "bundled_manifest": _sanitize_json_value(manifest_data),
        "active_plugins": active_plugins,
        "disabled_plugins": disabled_plugins,
        "active_scripts": active_scripts,
        "disabled_scripts": disabled_scripts,
        "presets": presets,
        "preset_conflicts": conflict_count,
        "notes": sanitize_text(extra_notes) if extra_notes else "",
        "files": files,
    }
    report_text = json.dumps(report, indent=2, ensure_ascii=False) + "\n"

    tmp_path = dest_path.with_name(dest_path.name + ".tmp")
    try:
        dest_path.parent.mkdir(parents=True, exist_ok=True)
        if tmp_path.exists():
            try:
                tmp_path.unlink()
            except OSError:
                pass
        with zipfile.ZipFile(tmp_path, "w", compression=zipfile.ZIP_DEFLATED) as archive:
            archive.writestr("vise.log", sanitized_log.encode("utf-8"))
            if manifest_text is not None:
                archive.writestr("vise-bundle.json", manifest_text.encode("utf-8"))
            archive.writestr("report.json", report_text.encode("utf-8"))
        os.replace(tmp_path, dest_path)
    except (OSError, ValueError, zipfile.BadZipFile) as exc:
        try:
            if tmp_path.exists():
                tmp_path.unlink()
        except OSError:
            pass
        raise LogTailError(f"could not write bug report bundle: {exc}") from exc
    return dest_path
