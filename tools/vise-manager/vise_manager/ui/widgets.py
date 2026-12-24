"""Reusable Vice Dusk widgets and small layout/typography helpers."""

from __future__ import annotations

from pathlib import Path
from typing import Sequence

from PyQt5.QtCore import QPoint, QPointF, QRectF, QSize, Qt, QTimer, pyqtSignal
from PyQt5.QtGui import QBrush, QColor, QLinearGradient, QPainter, QPen
from PyQt5.QtWidgets import (
    QAbstractButton,
    QComboBox,
    QFrame,
    QHBoxLayout,
    QLabel,
    QLayout,
    QPushButton,
    QSizePolicy,
    QVBoxLayout,
    QWidget,
)

from ..models import RunnerInstall
from . import theme
from .file_utils import same_path


def repolish(widget: QWidget) -> None:
    """Re-evaluate QSS for ``widget`` after changing a dynamic property."""
    style = widget.style()
    if style is not None:
        style.unpolish(widget)
        style.polish(widget)
    widget.update()


def clear_layout(layout: QLayout) -> None:
    """Remove and schedule deletion of every item in ``layout``."""
    while layout.count():
        item = layout.takeAt(0)
        widget = item.widget()
        if widget is not None:
            widget.setParent(None)
            widget.deleteLater()
        else:
            child_layout = item.layout()
            if child_layout is not None:
                clear_layout(child_layout)


def make_label(
    text: str = "",
    role: str = "body",
    *,
    wrap: bool = False,
    selectable: bool = False,
    object_name: str | None = None,
    align: Qt.Alignment | None = None,
) -> QLabel:
    """Create a ``QLabel`` styled through the ``role`` dynamic property."""
    label = QLabel(text)
    if role and role != "body":
        label.setProperty("role", role)
    if wrap:
        label.setWordWrap(True)
    if selectable:
        label.setTextInteractionFlags(Qt.TextSelectableByMouse)
    if object_name:
        label.setObjectName(object_name)
    if align is not None:
        label.setAlignment(align)
    return label


def make_button(
    text: str,
    *,
    variant: str | None = None,
    tooltip: str = "",
    object_name: str | None = None,
) -> QPushButton:
    """Create a styled push button (``primary`` / ``ghost`` / ``danger`` / ``pill``)."""
    button = QPushButton(text)
    if variant:
        button.setProperty("variant", variant)
    if tooltip:
        button.setToolTip(tooltip)
    if object_name:
        button.setObjectName(object_name)
    button.setCursor(Qt.PointingHandCursor)
    button.setFocusPolicy(Qt.StrongFocus)
    return button


def set_button_variant(button: QPushButton, variant: str | None) -> None:
    """Change a button's ``variant`` property and refresh its style."""
    button.setProperty("variant", variant)
    repolish(button)


def format_size(size: int | None) -> str:
    """Format a byte count for compact display."""
    try:
        value = float(size or 0)
    except (TypeError, ValueError):
        return "0 B"
    for unit in ("B", "KB", "MB", "GB"):
        if value < 1024 or unit == "GB":
            if unit == "B":
                return f"{int(value)} B"
            return f"{value:.1f} {unit}"
        value /= 1024.0
    return f"{value:.1f} GB"


class ToggleSwitch(QAbstractButton):
    """Custom-painted toggle switch in the Vice Dusk accent gradient."""

    def __init__(self, parent: QWidget | None = None, *, checked: bool = False, accessible_name: str = "") -> None:
        super().__init__(parent)
        self.setCheckable(True)
        self.setChecked(checked)
        self.setCursor(Qt.PointingHandCursor)
        self.setFocusPolicy(Qt.StrongFocus)
        self.setFixedSize(44, 24)
        if accessible_name:
            self.setAccessibleName(accessible_name)
            self.setToolTip(accessible_name)

    def sizeHint(self) -> QSize:  # noqa: N802 - Qt override
        return QSize(44, 24)

    def hitButton(self, pos: QPoint) -> bool:  # noqa: N802 - Qt override
        return self.rect().contains(pos)

    def keyPressEvent(self, event) -> None:  # noqa: N802 - Qt override
        if event.key() in (Qt.Key_Return, Qt.Key_Enter):
            self.click()
            event.accept()
            return
        super().keyPressEvent(event)

    def paintEvent(self, event) -> None:  # noqa: N802 - Qt override
        painter = QPainter(self)
        painter.setRenderHint(QPainter.Antialiasing, True)
        toks = theme.active_tokens()
        rect = QRectF(1.5, 3.0, self.width() - 3.0, self.height() - 6.0)
        radius = rect.height() / 2.0
        if not self.isEnabled():
            painter.setOpacity(0.45)

        if self.isChecked():
            gradient = QLinearGradient(rect.topLeft(), rect.topRight())
            gradient.setColorAt(0.0, QColor(toks["accent"]))
            gradient.setColorAt(1.0, QColor(toks["accent_2"]))
            painter.setBrush(QBrush(gradient))
            painter.setPen(Qt.NoPen)
        else:
            painter.setBrush(QColor(toks["toggle_off"]))
            painter.setPen(QPen(QColor(toks["border_strong"]), 1.0))
        painter.drawRoundedRect(rect, radius, radius)

        knob_d = rect.height() - 6.0
        if self.isChecked():
            knob_x = rect.right() - knob_d - 3.0
        else:
            knob_x = rect.left() + 3.0
        knob = QRectF(knob_x, rect.top() + 3.0, knob_d, knob_d)
        painter.setPen(Qt.NoPen)
        painter.setBrush(QColor("#ffffff" if self.isChecked() else toks["muted"]))
        painter.drawEllipse(knob)

        if self.hasFocus():
            painter.setBrush(Qt.NoBrush)
            painter.setPen(QPen(QColor(toks["accent_2"]), 1.4))
            painter.drawRoundedRect(QRectF(0.7, 0.7, self.width() - 1.4, self.height() - 1.4), self.height() / 2.0, self.height() / 2.0)


class StatusPill(QLabel):
    """Small rounded status pill with a tone-driven colour."""

    def __init__(self, text: str = "", tone: str = "muted", parent: QWidget | None = None) -> None:
        super().__init__(text, parent)
        self.setProperty("role", "pill")
        self.setProperty("tone", tone)
        self.setAlignment(Qt.AlignCenter)
        self.setSizePolicy(QSizePolicy.Maximum, QSizePolicy.Fixed)

    def set_status(self, text: str, tone: str = "muted") -> None:
        """Update text and tone, refreshing QSS when the tone changes."""
        self.setText(text)
        if self.property("tone") != tone:
            self.setProperty("tone", tone)
            repolish(self)


class Card(QFrame):
    """Layered dark-glass panel."""

    def __init__(self, parent: QWidget | None = None, *, role: str = "card") -> None:
        super().__init__(parent)
        self.setProperty("role", role)


class SelectableCard(Card):
    """Card that can be selected by mouse click or Enter/Space when focused."""

    clicked = pyqtSignal()

    def __init__(self, parent: QWidget | None = None, *, selected: bool = False) -> None:
        super().__init__(parent)
        self.setProperty("selected", "true" if selected else "false")
        self.setFocusPolicy(Qt.StrongFocus)
        self.setCursor(Qt.PointingHandCursor)

    def set_selected(self, selected: bool) -> None:
        """Toggle the highlighted border state."""
        value = "true" if selected else "false"
        if self.property("selected") != value:
            self.setProperty("selected", value)
            repolish(self)

    def is_selected(self) -> bool:
        """True when this card is the highlighted/selected one."""
        return self.property("selected") == "true"

    def mousePressEvent(self, event) -> None:  # noqa: N802 - Qt override
        if event.button() == Qt.LeftButton:
            self.setFocus(Qt.MouseFocusReason)
            self.clicked.emit()
        super().mousePressEvent(event)

    def keyPressEvent(self, event) -> None:  # noqa: N802 - Qt override
        if event.key() in (Qt.Key_Return, Qt.Key_Enter, Qt.Key_Space):
            self.clicked.emit()
            event.accept()
            return
        super().keyPressEvent(event)


class ErrorBanner(QLabel):
    """Inline error/warning banner that stays hidden while there is no message."""

    def __init__(self, parent: QWidget | None = None, *, tone: str = "error") -> None:
        super().__init__(parent)
        self._base_role = "errorBanner" if tone == "error" else "warningBanner"
        self.setProperty("role", self._base_role)
        self.setWordWrap(True)
        self.setTextInteractionFlags(Qt.TextSelectableByMouse)
        self.setVisible(False)

    def show_error(self, message: str) -> None:
        """Display ``message`` (hides the banner when empty)."""
        self.setText(message)
        self.setVisible(bool(message))

    def clear_error(self) -> None:
        """Hide and clear the banner."""
        self.clear()
        self.setVisible(False)


class EmptyState(QFrame):
    """Centered empty-state panel with a title and explanatory body."""

    def __init__(self, title: str = "", body: str = "", parent: QWidget | None = None) -> None:
        super().__init__(parent)
        self.setProperty("role", "cardFlat")
        layout = QVBoxLayout(self)
        layout.setContentsMargins(28, 26, 28, 26)
        layout.setSpacing(6)
        self.title_label = make_label(title, "h3", wrap=True, align=Qt.AlignCenter)
        self.body_label = make_label(body, "muted", wrap=True, align=Qt.AlignCenter)
        layout.addWidget(self.title_label)
        layout.addWidget(self.body_label)

    def set_content(self, title: str, body: str = "") -> None:
        """Replace the title/body text."""
        self.title_label.setText(title)
        self.body_label.setText(body)
        self.body_label.setVisible(bool(body))


class ComboBox(QComboBox):
    """QComboBox with a custom-drawn chevron (no grey Fusion arrow)."""

    def paintEvent(self, event) -> None:  # noqa: N802 - Qt override
        super().paintEvent(event)
        painter = QPainter(self)
        painter.setRenderHint(QPainter.Antialiasing, True)
        toks = theme.active_tokens()
        color = QColor(toks["muted_dim"] if not self.isEnabled() else toks["muted"])
        pen = QPen(color, 1.6)
        pen.setCapStyle(Qt.RoundCap)
        pen.setJoinStyle(Qt.RoundJoin)
        painter.setPen(pen)
        cx = self.width() - 16.0
        cy = self.height() / 2.0
        painter.drawPolyline(QPointF(cx - 4.0, cy - 2.0), QPointF(cx, cy + 2.5), QPointF(cx + 4.0, cy - 2.0))


class NavButton(QPushButton):
    """Sidebar navigation button with a shortcut hint painted on the right."""

    def __init__(self, text: str, hint: str, parent: QWidget | None = None) -> None:
        # Escape '&' so QPushButton renders a literal ampersand instead of a mnemonic.
        super().__init__(text.replace("&", "&&"), parent)
        self._hint = hint
        self.setCheckable(True)
        self.setCursor(Qt.PointingHandCursor)
        self.setFocusPolicy(Qt.StrongFocus)
        self.setMinimumHeight(44)
        self.setProperty("role", "nav")
        self.setToolTip(f"{text} ({hint})")

    def keyPressEvent(self, event) -> None:  # noqa: N802 - Qt override
        if event.key() in (Qt.Key_Return, Qt.Key_Enter):
            self.click()
            event.accept()
            return
        super().keyPressEvent(event)

    def paintEvent(self, event) -> None:  # noqa: N802 - Qt override
        super().paintEvent(event)
        painter = QPainter(self)
        toks = theme.active_tokens()
        color = QColor(toks["accent"] if self.isChecked() else toks["muted_dim"])
        painter.setPen(color)
        font = theme.make_font("mono", 8.0, bold=True)
        painter.setFont(font)
        painter.drawText(
            self.rect().adjusted(0, 0, -14, 0),
            Qt.AlignVCenter | Qt.AlignRight,
            self._hint,
        )


class StatusBar(QWidget):
    """Bottom status/toast bar with a tone dot, message and shortcut hints."""

    def __init__(self, parent: QWidget | None = None) -> None:
        super().__init__(parent)
        self.setObjectName("StatusBar")
        self.setAttribute(Qt.WA_StyledBackground, True)
        self.setFixedHeight(34)
        self._default_text = "Ready"
        self._clear_timer = QTimer(self)
        self._clear_timer.setSingleShot(True)
        self._clear_timer.timeout.connect(self.clear_message)

        layout = QHBoxLayout(self)
        layout.setContentsMargins(14, 0, 14, 0)
        layout.setSpacing(8)
        self.dot = QLabel("●")
        self.dot.setObjectName("StatusDot")
        self.dot.setProperty("tone", "muted")
        self.message = make_label(self._default_text, object_name="StatusText")
        self.message.setSizePolicy(QSizePolicy.Expanding, QSizePolicy.Preferred)
        self.hint = make_label("Ctrl+1/2/3 pages  ·  F5 refresh  ·  Ctrl+Q quit", object_name="StatusHint")
        layout.addWidget(self.dot)
        layout.addWidget(self.message, 1)
        layout.addWidget(self.hint)

    def set_message(self, text: str, tone: str = "info", auto_clear_ms: int = 9000) -> None:
        """Show a status/toast message; optionally reset to 'Ready' after a timeout."""
        self.message.setText(text)
        self.dot.setProperty("tone", tone)
        repolish(self.dot)
        self._clear_timer.stop()
        if auto_clear_ms > 0:
            self._clear_timer.start(auto_clear_ms)

    def clear_message(self) -> None:
        """Reset the bar to its idle state."""
        self._clear_timer.stop()
        self.message.setText(self._default_text)
        self.dot.setProperty("tone", "muted")
        repolish(self.dot)

    def stop(self) -> None:
        """Stop the auto-clear timer (used on window close)."""
        self._clear_timer.stop()


def populate_runner_combo(
    combo: QComboBox,
    installs: Sequence[RunnerInstall],
    selected_dir: str | Path | None = None,
) -> RunnerInstall | None:
    """Fill ``combo`` with runner installs preserving selection by runner directory."""
    combo.blockSignals(True)
    combo.clear()
    if not installs:
        combo.addItem("No runners detected", "")
        combo.setEnabled(False)
        combo.blockSignals(False)
        return None
    combo.setEnabled(True)
    selected_index = 0
    for index, install in enumerate(installs):
        text = f"{install.label}  ·  {install.launcher}"
        combo.addItem(text, str(install.runner_dir))
        combo.setItemData(index, str(install.runner_dir), Qt.ToolTipRole)
        if selected_dir is not None and same_path(str(install.runner_dir), selected_dir):
            selected_index = index
    combo.setCurrentIndex(selected_index)
    combo.blockSignals(False)
    return installs[selected_index]
