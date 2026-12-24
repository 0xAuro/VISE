"""Incremental ``vise.log`` tailer, line parser and filters.

VISE writes ``vise.log`` lines as ``[LEVEL] message`` (see
``core/src/log_writer.cpp`` and ``log_level_label`` in ``core/src/core_dll.cpp``).
Messages often begin with a source tag such as ``[vise-vfs] ...``.
"""

from __future__ import annotations

import os
import re
from pathlib import Path
from typing import Sequence

from .models import LogLine, LogTailError

KNOWN_LEVELS: tuple[str, ...] = ("ERROR", "WARN", "INFO", "DEBUG", "TRACE")
OTHER_LEVEL = "OTHER"
_KNOWN_LEVELS_SET = frozenset(KNOWN_LEVELS)

# ``[LEVEL] message`` - leading spaces/tabs tolerated, level is normalized later.
_LEVEL_PREFIX_RE = re.compile(r"^[ \t]*\[([^\[\]\r\n]+)\][ \t]*(.*)$")
# A source tag right after the level, e.g. ``[vise-vfs]``, ``[stream:registered_addon]``.
_PLUGIN_TAG_RE = re.compile(r"^\[([A-Za-z][A-Za-z0-9_.:+-]{0,63})\][ \t]*(.*)$")
_BOM = "\ufeff"


def _looks_like_plugin_id(token: str) -> bool:
    """True when a bracket token looks like a module/plugin source tag.

    Plain all-uppercase words (``FATAL``, ``WARNING``, ``LOW``) are treated as
    unknown levels or ordinary message text, not as plugins.
    """
    if not _PLUGIN_TAG_RE.match(f"[{token}]"):
        return False
    upper = token.upper()
    if upper in _KNOWN_LEVELS_SET or upper == OTHER_LEVEL:
        return False
    if token.isupper() and not any(ch in token for ch in "-_.:"):
        return False
    return True


def _extract_plugin_tag(text: str) -> tuple[str, str, bool]:
    """Return ``(plugin, remainder, extracted)`` for a leading bracketed tag."""
    match = _PLUGIN_TAG_RE.match(text)
    if match is None:
        return "", text, False
    token = match.group(1)
    if not _looks_like_plugin_id(token):
        return "", text, False
    return token, match.group(2), True


def parse_log_line(raw: str, number: int = 0) -> LogLine:
    """Parse one raw log line into a :class:`LogLine`.

    The level is the first ``[LEVEL]`` bracket token at the start of the line
    (case-insensitive). Unknown or missing levels become ``"OTHER"``.

    When the text after the level starts with a source tag such as
    ``[vise-vfs]``, ``[stream:registered_addon]`` or ``[fault-guard]``, that
    tag is stored in ``plugin`` and stripped from ``message``. A line that
    starts with such a tag but has no level is parsed as ``"OTHER"`` with the
    tag stored in ``plugin``. ``raw`` is always preserved verbatim.
    """
    raw_text = raw if isinstance(raw, str) else str(raw)
    text = raw_text.rstrip("\r\n").lstrip(_BOM)

    level_match = _LEVEL_PREFIX_RE.match(text)
    if level_match is not None:
        candidate = level_match.group(1).strip().upper()
        if candidate in _KNOWN_LEVELS_SET:
            remainder = level_match.group(2)
            plugin, message, extracted = _extract_plugin_tag(remainder)
            if not extracted:
                message = remainder
            return LogLine(
                number=number,
                raw=raw_text,
                level=candidate,
                plugin=plugin,
                message=message.strip(),
            )

    plugin, message, extracted = _extract_plugin_tag(text.lstrip())
    if extracted:
        return LogLine(
            number=number,
            raw=raw_text,
            level=OTHER_LEVEL,
            plugin=plugin,
            message=message.strip(),
        )
    return LogLine(
        number=number,
        raw=raw_text,
        level=OTHER_LEVEL,
        plugin="",
        message=text.strip(),
    )


def _split_log_bytes(data: bytes) -> list[bytes]:
    """Split raw log bytes into lines, stripping ``\\r`` from CRLF endings."""
    if not data:
        return []
    parts = data.split(b"\n")
    if parts and parts[-1] == b"":
        parts.pop()
    return [part[:-1] if part.endswith(b"\r") else part for part in parts]


def _decode_line(data: bytes, encoding: str) -> str:
    """Decode one line of log bytes, replacing undecodable bytes."""
    try:
        return data.decode(encoding, errors="replace")
    except LookupError as exc:
        raise LogTailError(f"unknown log encoding: {encoding}") from exc


class LogTailer:
    """Incrementally follow an append-only ``vise.log`` file.

    ``poll()`` only returns complete newline-terminated lines; a partial
    trailing line is buffered until its newline arrives. File rotation
    (identity change) or truncation (file shrinks) resets the position and
    re-reads from line 1. Missing files simply yield no lines.
    """

    def __init__(self, path: Path, encoding: str = "utf-8") -> None:
        self._path = Path(path)
        self._encoding = encoding or "utf-8"
        self._offset = 0
        self._line_number = 0
        self._pending = b""
        self._identity: tuple[int, int] | None = None

    @property
    def path(self) -> Path:
        """Path of the followed log file."""
        return self._path

    def reset(self) -> None:
        """Forget read state so the next :meth:`poll` starts at line 1."""
        self._offset = 0
        self._line_number = 0
        self._pending = b""
        self._identity = None

    def poll(self) -> list[LogLine]:
        """Return complete lines appended since the previous call."""
        try:
            stat = os.stat(self._path)
        except OSError:
            return []

        identity = (int(stat.st_dev), int(stat.st_ino))
        rotated = False
        if self._identity is not None and identity != self._identity:
            rotated = True
        if stat.st_size < self._offset:
            rotated = True
        if rotated:
            self._offset = 0
            self._line_number = 0
            self._pending = b""
        if self._identity is None or rotated:
            self._identity = identity

        try:
            with self._path.open("rb") as handle:
                handle.seek(self._offset)
                data = handle.read()
                new_offset = handle.tell()
        except OSError:
            return []

        if not data:
            self._offset = new_offset
            return []

        combined = self._pending + data
        last_newline = combined.rfind(b"\n")
        if last_newline == -1:
            # Only a partial trailing line is available; keep it buffered.
            self._pending = combined
            self._offset = new_offset
            return []

        complete = combined[: last_newline + 1]
        pending = combined[last_newline + 1 :]

        result: list[LogLine] = []
        line_number = self._line_number
        for line_bytes in _split_log_bytes(complete):
            line_number += 1
            raw = _decode_line(line_bytes, self._encoding)
            result.append(parse_log_line(raw, line_number))

        self._pending = pending
        self._offset = new_offset
        self._line_number = line_number
        return result

    def read_tail(self, max_lines: int = 500) -> list[LogLine]:
        """Return the last ``max_lines`` lines without changing poll state.

        Line numbers reflect the actual 1-based position in the file. A
        trailing line without a newline is included for display purposes.
        """
        try:
            limit = int(max_lines)
        except (TypeError, ValueError):
            limit = 500
        if limit <= 0:
            return []
        try:
            data = self._path.read_bytes()
        except OSError:
            return []

        all_lines = _split_log_bytes(data)
        if not all_lines:
            return []
        start = max(0, len(all_lines) - limit)
        result: list[LogLine] = []
        for index in range(start, len(all_lines)):
            raw = _decode_line(all_lines[index], self._encoding)
            result.append(parse_log_line(raw, index + 1))
        return result


def filter_lines(
    lines: Sequence[LogLine],
    *,
    levels: set[str] | None = None,
    plugins: set[str] | None = None,
    search: str = "",
    regex: bool = False,
) -> list[LogLine]:
    """Filter log lines, AND-combining every supplied criterion.

    ``levels`` is matched case-insensitively against the parsed level;
    ``plugins`` is matched case-insensitively as an exact plugin tag.
    Passing ``None`` disables that filter (an empty collection matches
    nothing). ``search`` is matched case-insensitively against the raw line:
    as a substring by default, or as a regular expression when ``regex`` is
    true. An invalid regular expression returns an empty list instead of
    raising. Order is preserved.
    """
    wanted_levels: set[str] | None = None
    if levels is not None:
        wanted_levels = {str(level).upper() for level in levels}
    wanted_plugins: set[str] | None = None
    if plugins is not None:
        wanted_plugins = {str(plugin).lower() for plugin in plugins}

    pattern: re.Pattern[str] | None = None
    needle = ""
    if search:
        if regex:
            try:
                pattern = re.compile(search, re.IGNORECASE)
            except re.error:
                return []
        else:
            needle = search.lower()

    result: list[LogLine] = []
    for line in lines:
        level = (line.level or "").upper()
        if level not in _KNOWN_LEVELS_SET:
            level = OTHER_LEVEL
        if wanted_levels is not None and level not in wanted_levels:
            continue
        if wanted_plugins is not None and (line.plugin or "").lower() not in wanted_plugins:
            continue
        if search:
            target = line.raw if line.raw else line.message
            if pattern is not None:
                if pattern.search(target) is None:
                    continue
            elif needle not in target.lower():
                continue
        result.append(line)
    return result


def log_summary(lines: Sequence[LogLine]) -> dict[str, int]:
    """Count lines per level.

    Returns exactly ``{"total", "ERROR", "WARN", "INFO", "DEBUG", "TRACE",
    "OTHER"}``; unknown or missing levels count as ``"OTHER"``.
    """
    summary: dict[str, int] = {"total": 0}
    for level in KNOWN_LEVELS:
        summary[level] = 0
    summary[OTHER_LEVEL] = 0
    for line in lines:
        summary["total"] += 1
        level = (line.level or "").upper()
        if level not in _KNOWN_LEVELS_SET:
            level = OTHER_LEVEL
        summary[level] += 1
    return summary
