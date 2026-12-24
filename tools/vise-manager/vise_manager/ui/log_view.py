"""Coloured, monospace log view for ``vise.log`` lines."""

from __future__ import annotations

import html
from typing import Sequence

from PyQt5.QtGui import QTextCursor
from PyQt5.QtWidgets import QPlainTextEdit, QWidget

from ..models import LogLine
from . import theme

LEVEL_COLORS: dict[str, str] = {
    "ERROR": "#f47067",
    "WARN": "#daaa3f",
    "INFO": "#539bf5",
    "DEBUG": "#b083f0",
    "TRACE": "#a6a0b5",
    "OTHER": "#a6a0b5",
}
_LINE_NO_COLOR = "#5f5b72"
_DEFAULT_MAX_LINES = 5000


def render_log_line(line: LogLine) -> str:
    """Render one ``LogLine`` as a single HTML block for ``QPlainTextEdit``."""
    level = (line.level or "OTHER").upper()
    color = LEVEL_COLORS.get(level, LEVEL_COLORS["OTHER"])
    raw = html.escape(line.raw.replace("\t", "    "))
    number = f"{line.number:>5}" if line.number else "    ·"
    font = "font-family:'Cascadia Mono','Consolas','Courier New',monospace;"
    return (
        f'<span style="color:{_LINE_NO_COLOR}; {font}">{number}</span>'
        f'&nbsp;&nbsp;<span style="color:{color}; {font} white-space:pre;">{raw}</span>'
    )


class LogView(QPlainTextEdit):
    """Read-only log console that colours lines by severity and can auto-scroll."""

    def __init__(self, parent: QWidget | None = None, *, max_lines: int = _DEFAULT_MAX_LINES) -> None:
        super().__init__(parent)
        self.setObjectName("LogView")
        self.setProperty("role", "log")
        self.setReadOnly(True)
        self.setUndoRedoEnabled(False)
        self.setLineWrapMode(QPlainTextEdit.NoWrap)
        self.setTextInteractionFlags(self.textInteractionFlags())
        self.setMaximumBlockCount(max_lines)
        self.setFont(theme.make_font("mono", 9.5))
        self._auto_scroll = True

    @property
    def line_count(self) -> int:
        """Number of visible log lines currently rendered."""
        document = self.document()
        if document is None or document.isEmpty():
            return 0
        return self.blockCount()

    def set_auto_scroll(self, enabled: bool) -> None:
        """Enable/disable following the newest line."""
        self._auto_scroll = bool(enabled)

    def auto_scroll(self) -> bool:
        """True when the view follows the newest line."""
        return self._auto_scroll

    def append_lines(self, lines: Sequence[LogLine]) -> None:
        """Append ``lines`` with severity colours."""
        if not lines:
            return
        scrollbar = self.verticalScrollBar()
        previous_value = scrollbar.value()
        document = self.document()
        has_content = document is not None and not document.isEmpty()
        cursor = QTextCursor(document)
        cursor.movePosition(QTextCursor.End)
        cursor.beginEditBlock()
        for index, line in enumerate(lines):
            if has_content or index > 0:
                cursor.insertBlock()
            cursor.insertHtml(render_log_line(line))
        cursor.endEditBlock()
        if self._auto_scroll:
            scrollbar.setValue(scrollbar.maximum())
        else:
            scrollbar.setValue(min(previous_value, scrollbar.maximum()))

    def set_lines(self, lines: Sequence[LogLine]) -> None:
        """Replace all rendered content with ``lines``."""
        self.clear_lines()
        self.append_lines(lines)

    def clear_lines(self) -> None:
        """Remove every rendered line."""
        self.clear()
