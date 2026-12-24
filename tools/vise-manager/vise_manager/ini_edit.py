"""Comment/format-preserving ``vise.ini`` parser and editor.

Parsing mirrors ``core/src/core_config.cpp``:

* ``#`` and ``;`` start comments only outside quoted values. A value quoted
  with double or single quotes keeps ``#``/``;`` intact and understands
  backslash escapes (``\\"``).
* Keys that appear before any ``[section]`` header belong to ``[vise]``.
* Section and key lookup is ASCII case-insensitive (the core only folds
  ``A-Z``); the original spelling is kept in :class:`vise_manager.models.IniEntry`.

Editing is lossless: :meth:`IniDocument.set_value` rewrites only the value span
of the effective (last) assignment and :meth:`IniDocument.remove` drops only
that assignment's line. Every other byte - comments, blank lines, spacing, key
casing, section order, CRLF/LF line endings, UTF-8 BOM and the final-newline
state - is preserved verbatim.
"""

from __future__ import annotations

from dataclasses import dataclass
from typing import Optional

from .models import IniEntry, IniError

__all__ = ["IniDocument", "parse_ini", "set_ini_value", "remove_ini_key"]

DEFAULT_SECTION = "vise"
_WS = " \t\r"
_BOM = "\ufeff"


def _ascii_lower(text: str) -> str:
    """Fold only ASCII ``A-Z``, matching ``core_config.cpp`` ``to_ascii_lower``."""
    chars = [chr(ord(ch) + 32) if "A" <= ch <= "Z" else ch for ch in text]
    return "".join(chars)


def _trim_ascii(text: str) -> str:
    """Trim the same whitespace set as the core (space, tab, CR)."""
    return text.strip(_WS)


def _split_lines(text: str) -> list[tuple[str, str]]:
    """Split ``text`` into ``(content, line_ending)`` pairs.

    Only ``\\n`` terminates a line (as in the core parser), so characters such
    as U+2028 never split a value. A trailing ``\\r`` before ``\\n`` (or at the
    end of a CR-only file) is kept as part of the ending. Joining
    ``content + ending`` for every pair reproduces ``text`` byte for byte.
    """
    lines: list[tuple[str, str]] = []
    start = 0
    length = len(text)
    while start < length:
        newline = text.find("\n", start)
        if newline == -1:
            chunk = text[start:]
            if chunk.endswith("\r"):
                lines.append((chunk[:-1], "\r"))
            else:
                lines.append((chunk, ""))
            break
        chunk = text[start:newline]
        if chunk.endswith("\r"):
            lines.append((chunk[:-1], "\r\n"))
        else:
            lines.append((chunk, "\n"))
        start = newline + 1
    return lines


def _find_unescaped_quote(line: str, quote: str, start: int) -> int:
    """Index of the next unescaped ``quote`` at/after ``start``, or ``-1``."""
    index = start
    length = len(line)
    while index < length:
        ch = line[index]
        if ch == "\\" and index + 1 < length:
            index += 2
            continue
        if ch == quote:
            return index
        index += 1
    return -1


def _find_comment_start(line: str) -> int:
    """Return the index of the inline comment marker (``#``/``;``), or len(line).

    Mirrors ``strip_config_comment`` in ``core_config.cpp``: a value that starts
    with a quote protects ``#``/``;`` until a closing quote that is followed
    only by blanks, a comment marker, or the end of the line. Both double and
    single quotes are recognized and backslash escapes are honored.
    """
    length = len(line)
    comment = -1
    for index, ch in enumerate(line):
        if ch in "#;":
            comment = index
            break
    if comment == -1:
        return length

    eq = line.find("=")
    if eq == -1 or eq > comment:
        return comment

    open_index = eq + 1
    while open_index < length and line[open_index] in _WS:
        open_index += 1
    if open_index >= length or line[open_index] not in ('"', "'"):
        return comment

    quote = line[open_index]
    search_from = open_index + 1
    while True:
        close = _find_unescaped_quote(line, quote, search_from)
        if close == -1:
            # Unterminated quote: behave like the core and cut at the marker.
            return comment
        nxt = close + 1
        while nxt < length and line[nxt] in _WS:
            nxt += 1
        if nxt >= length:
            return length
        if line[nxt] in "#;":
            return nxt
        search_from = close + 1


def _was_quoted(raw: str) -> bool:
    """True when ``raw`` is wrapped in a matching pair of quotes."""
    return len(raw) >= 2 and raw[0] == raw[-1] and raw[0] in ('"', "'")


def _unquote(raw: str) -> str:
    """Return the logical value: strip surrounding quotes and decode escapes.

    ``\\"`` (or ``\\'`` for single-quoted values) and ``\\\\`` are decoded;
    inner whitespace of a quoted value is preserved so quoted padding round-trips.
    """
    if not _was_quoted(raw):
        return raw
    quote = raw[0]
    inner = raw[1:-1]
    out: list[str] = []
    index = 0
    length = len(inner)
    while index < length:
        ch = inner[index]
        if ch == "\\" and index + 1 < length and inner[index + 1] in (quote, "\\"):
            out.append(inner[index + 1])
            index += 2
            continue
        out.append(ch)
        index += 1
    return "".join(out)


def _render_value(value: str, raw_was_quoted: bool) -> str:
    """Render ``value`` for insertion/update, quoting when required."""
    needs_quotes = (
        raw_was_quoted
        or any(ch in value for ch in "#;")
        or value != value.strip()
    )
    if not needs_quotes:
        return value
    escaped = value.replace("\\", "\\\\").replace('"', '\\"')
    return f'"{escaped}"'


@dataclass(slots=True)
class _LineInfo:
    """Parsing metadata for one physical line (all indexes are full-line offsets)."""

    kind: str  # "blank" | "comment" | "section" | "entry" | "malformed"
    section: str = ""
    key: str = ""
    raw_value: str = ""
    value: str = ""
    inline_comment: Optional[str] = None
    eq_index: int = -1
    raw_start: int = -1
    raw_end: int = -1
    comment_start: int = -1
    value_region_start: int = -1
    value_region_end: int = -1


def _analyze_line(raw_line: str, line_no: int, section: str) -> _LineInfo:
    """Parse one physical line without altering it."""
    offset = 0
    content = raw_line
    if line_no == 0 and content.startswith(_BOM):
        offset = 1
        content = content[1:]

    if content.strip(_WS) == "":
        return _LineInfo(kind="blank")

    comment_start = _find_comment_start(content)
    region = content[:comment_start]
    stripped = region.strip(_WS)
    if not stripped:
        return _LineInfo(kind="comment")

    if stripped.startswith("["):
        if len(stripped) >= 2 and stripped.endswith("]"):
            inner = _trim_ascii(stripped[1:-1])
            if inner:
                return _LineInfo(kind="section", section=inner)
        return _LineInfo(kind="malformed")

    eq = region.find("=")
    if eq < 0:
        return _LineInfo(kind="malformed")
    key = _trim_ascii(region[:eq])
    if not key:
        return _LineInfo(kind="malformed")

    value_region_start = eq + 1
    raw_region = region[value_region_start:]
    raw_value = _trim_ascii(raw_region)
    if raw_value:
        leading = len(raw_region) - len(raw_region.lstrip(_WS))
        raw_start = offset + value_region_start + leading
        raw_end = raw_start + len(raw_value)
    else:
        raw_start = offset + value_region_start
        raw_end = raw_start

    abs_comment_start = offset + comment_start
    inline_comment = (
        raw_line[abs_comment_start:] if comment_start < len(content) else None
    )
    return _LineInfo(
        kind="entry",
        section=section,
        key=key,
        raw_value=raw_value,
        value=_unquote(raw_value),
        inline_comment=inline_comment,
        eq_index=offset + eq,
        raw_start=raw_start,
        raw_end=raw_end,
        comment_start=abs_comment_start,
        value_region_start=offset + value_region_start,
        value_region_end=abs_comment_start,
    )


def _validate_key(key: str) -> str:
    """Validate a key argument and return its trimmed spelling."""
    if not isinstance(key, str):
        raise IniError("INI key must be a string")
    cleaned = key.strip(" \t")
    if not cleaned:
        raise IniError("INI key must not be empty")
    if "=" in cleaned or any(ord(ch) < 0x20 or ord(ch) == 0x7F for ch in cleaned):
        raise IniError(f"Invalid INI key: {key!r}")
    return cleaned


def _validate_section(section: str) -> str:
    """Validate a section argument; empty falls back to ``[vise]``."""
    if not isinstance(section, str):
        raise IniError("INI section must be a string")
    cleaned = section.strip(" \t")
    if not cleaned:
        return DEFAULT_SECTION
    if any(ord(ch) < 0x20 or ord(ch) == 0x7F for ch in cleaned) or any(
        ch in "[]" for ch in cleaned
    ):
        raise IniError(f"Invalid INI section: {section!r}")
    return cleaned


def _validate_value(value: str) -> None:
    """Reject values that would break the single-line ``key = value`` shape."""
    if not isinstance(value, str):
        raise IniError("INI value must be a string")
    for ch in value:
        code = ord(ch)
        if ch in "\r\n" or code < 0x20 or code == 0x7F or ch in "\u2028\u2029":
            raise IniError("INI value must not contain newlines or control characters")


def _dominant_newline(lines: list[tuple[str, str]]) -> str:
    """Pick the line ending to use for inserted lines."""
    for _content, ending in lines:
        if ending:
            return ending
    return "\n"


class IniDocument:
    """Lossless view and editor over one INI document."""

    def __init__(self, text: str) -> None:
        if not isinstance(text, str):
            raise IniError("INI text must be a string")
        self._text = text
        self._lines: list[tuple[str, str]] = []
        self._parsed: list[_LineInfo] = []
        self._entries: list[IniEntry] = []
        self._reparse()

    # -- internal parsing -------------------------------------------------

    def _reparse(self) -> None:
        lines = _split_lines(self._text)
        parsed: list[_LineInfo] = []
        entries: list[IniEntry] = []
        current_section = DEFAULT_SECTION
        for line_no, (content, _ending) in enumerate(lines):
            info = _analyze_line(content, line_no, current_section)
            parsed.append(info)
            if info.kind == "section":
                current_section = info.section
            elif info.kind == "entry":
                raw = content
                if line_no == 0 and raw.startswith(_BOM):
                    raw = raw[1:]
                entries.append(
                    IniEntry(
                        section=info.section,
                        key=info.key,
                        value=info.value,
                        raw_value=info.raw_value,
                        line_no=line_no,
                        raw=raw,
                        inline_comment=info.inline_comment,
                    )
                )
        self._lines = lines
        self._parsed = parsed
        self._entries = entries

    def _find_effective(self, section: str, key: str) -> IniEntry | None:
        section_key = _ascii_lower(section.strip(_WS) or DEFAULT_SECTION)
        key_key = _ascii_lower(key.strip(_WS))
        for entry in reversed(self._entries):
            if (
                _ascii_lower(entry.section) == section_key
                and _ascii_lower(entry.key) == key_key
            ):
                return entry
        return None

    # -- read-only API ---------------------------------------------------

    @property
    def text(self) -> str:
        """Current full document text."""
        return self._text

    @property
    def entries(self) -> list[IniEntry]:
        """All parsed assignments in document order (duplicates included)."""
        return list(self._entries)

    def sections(self) -> list[str]:
        """Section names in document order, with original spelling, deduplicated.

        ``[vise]`` is included for values that appear before the first header.
        """
        seen: set[str] = set()
        result: list[str] = []
        saw_header = False
        has_preheader_entry = False
        for info in self._parsed:
            if info.kind == "section":
                saw_header = True
                lowered = _ascii_lower(info.section)
                if lowered not in seen:
                    seen.add(lowered)
                    result.append(info.section)
            elif info.kind == "entry" and not saw_header:
                has_preheader_entry = True
        if has_preheader_entry and _ascii_lower(DEFAULT_SECTION) not in seen:
            result.insert(0, DEFAULT_SECTION)
        return result

    def value(self, section: str, key: str) -> str | None:
        """Logical value (quotes stripped) of the effective assignment, or None."""
        entry = self._find_effective(section, key)
        return entry.value if entry is not None else None

    def raw_value(self, section: str, key: str) -> str | None:
        """Raw value text (trimmed, quotes kept) of the effective assignment."""
        entry = self._find_effective(section, key)
        return entry.raw_value if entry is not None else None

    # -- editing API -----------------------------------------------------

    def set_value(self, section: str, key: str, value: str) -> str:
        """Set ``section/key`` to ``value`` and return the new full text.

        The effective (last) matching assignment is updated in place, keeping
        spacing and trailing inline comments; otherwise a new line is inserted
        in the target section (or a new section is appended at EOF).
        """
        cleaned_section = _validate_section(section)
        cleaned_key = _validate_key(key)
        _validate_value(value)

        entry = self._find_effective(cleaned_section, cleaned_key)
        if entry is not None:
            line_no = entry.line_no
            info = self._parsed[line_no]
            content, ending = self._lines[line_no]
            rendered = _render_value(value, _was_quoted(info.raw_value))
            if info.raw_value:
                new_content = (
                    content[: info.raw_start] + rendered + content[info.raw_end :]
                )
            else:
                region = content[info.value_region_start : info.value_region_end]
                if not region:
                    new_content = (
                        content[: info.value_region_start]
                        + " "
                        + rendered
                        + content[info.value_region_end :]
                    )
                elif info.value_region_end < len(content):
                    # Keep a gap after '=' and before a trailing comment.
                    gap_after_eq = region[0]
                    gap_before_comment = region[1:] or " "
                    new_content = (
                        content[: info.value_region_start]
                        + gap_after_eq
                        + rendered
                        + gap_before_comment
                        + content[info.value_region_end :]
                    )
                else:
                    new_content = (
                        content[: info.value_region_start]
                        + region
                        + rendered
                        + content[info.value_region_end :]
                    )
            lines = list(self._lines)
            lines[line_no] = (new_content, ending)
            self._text = "".join(c + e for c, e in lines)
            self._reparse()
            return self._text

        return self._insert(cleaned_section, cleaned_key, value)

    def _insert(self, section: str, key: str, value: str) -> str:
        """Insert a new assignment into ``section`` (creating it if missing)."""
        lines = list(self._lines)
        rendered = _render_value(value, False)
        new_content = f"{key} = {rendered}"
        newline = _dominant_newline(lines)

        header_index: int | None = None
        for index, info in enumerate(self._parsed):
            if info.kind == "section" and _ascii_lower(info.section) == _ascii_lower(section):
                header_index = index

        if header_index is None:
            if not lines:
                lines = [(f"[{section}]", newline), (new_content, "")]
            elif lines[-1][1] == "":
                # Preserve the absent final newline.
                lines[-1] = (lines[-1][0], newline)
                lines.append((f"[{section}]", newline))
                lines.append((new_content, ""))
            else:
                lines.append((f"[{section}]", newline))
                lines.append((new_content, newline))
        else:
            next_header = len(lines)
            for index in range(header_index + 1, len(lines)):
                if self._parsed[index].kind == "section":
                    next_header = index
                    break
            insert_after = header_index
            for index in range(header_index, next_header):
                if lines[index][0].strip(_WS) != "":
                    insert_after = index
            content, ending = lines[insert_after]
            if ending == "":
                lines[insert_after] = (content, newline)
                lines.insert(insert_after + 1, (new_content, ""))
            else:
                lines.insert(insert_after + 1, (new_content, ending))

        self._text = "".join(c + e for c, e in lines)
        self._reparse()
        return self._text

    def remove(self, section: str, key: str) -> str:
        """Remove the effective assignment line for ``section/key`` and return new text.

        Everything else is preserved; a missing key is not an error.
        """
        cleaned_section = _validate_section(section)
        cleaned_key = _validate_key(key)
        entry = self._find_effective(cleaned_section, cleaned_key)
        if entry is None:
            return self._text
        lines = list(self._lines)
        del lines[entry.line_no]
        self._text = "".join(c + e for c, e in lines)
        self._reparse()
        return self._text


def parse_ini(text: str) -> IniDocument:
    """Parse ``text`` into a lossless :class:`IniDocument`."""
    return IniDocument(text)


def set_ini_value(text: str, section: str, key: str, value: str) -> str:
    """Convenience wrapper: ``IniDocument(text).set_value(section, key, value)``."""
    return IniDocument(text).set_value(section, key, value)


def remove_ini_key(text: str, section: str, key: str) -> str:
    """Convenience wrapper: ``IniDocument(text).remove(section, key)``."""
    return IniDocument(text).remove(section, key)
