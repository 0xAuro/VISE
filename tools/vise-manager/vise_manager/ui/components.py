"""Shared controls and layout primitives."""
from PyQt5.QtCore import Qt, QRectF, QSize, QPropertyAnimation, QEasingCurve, pyqtProperty, pyqtSignal
from PyQt5.QtGui import QColor, QPainter, QPen
from PyQt5.QtWidgets import (QAbstractButton, QApplication, QButtonGroup, QComboBox, QFrame, QHBoxLayout,
                            QLabel, QPushButton, QScrollArea, QSizePolicy, QVBoxLayout, QWidget)
from .icons import icon


def label(text="", role="", wrap=False):
    result = QLabel(text)
    result.setTextFormat(Qt.PlainText)
    result.setProperty("role", role)
    result.setWordWrap(wrap)
    return result


def button(text, glyph=None, callback=None, variant="", tooltip=""):
    result = QPushButton(text)
    result.setProperty("variant", variant)
    result.setCursor(Qt.PointingHandCursor)
    if glyph:
        result.setIcon(icon(glyph, "#0B0E14" if variant == "primary" else "#A5AFC2"))
        result.setIconSize(QSize(18, 18))
    if not text:
        result.setFixedSize(34, 34)
        result.setStyleSheet("padding: 6px;")
    result.setToolTip(tooltip or text)
    result.setAccessibleName(tooltip or text)
    if callback:
        result.clicked.connect(lambda checked=False: callback())
    return result


def card(name="card", padding=20):
    frame = QFrame()
    frame.setObjectName(name)
    layout = QVBoxLayout(frame)
    layout.setContentsMargins(padding, padding, padding, padding)
    layout.setSpacing(14)
    return frame, layout


def row(*widgets, spacing=10):
    layout = QHBoxLayout()
    layout.setSpacing(spacing)
    for widget in widgets:
        if widget is None:
            layout.addStretch()
        elif isinstance(widget, QWidget):
            layout.addWidget(widget)
        else:
            layout.addLayout(widget)
    return layout


def clear_layout(layout):
    while layout.count():
        item = layout.takeAt(0)
        if item.widget():
            item.widget().hide()
            item.widget().deleteLater()
        elif item.layout():
            clear_layout(item.layout())


def scroll_column():
    area = QScrollArea()
    area.setWidgetResizable(True)
    area.setHorizontalScrollBarPolicy(Qt.ScrollBarAlwaysOff)
    host = QWidget()
    layout = QVBoxLayout(host)
    layout.setContentsMargins(0, 0, 6, 0)
    layout.setSpacing(10)
    area.setWidget(host)
    return area, layout


class ElidedLabel(QLabel):
    def __init__(self, text="", parent=None):
        super().__init__(parent)
        self.full_text = text
        self.setToolTip(text)
        self.setMinimumWidth(0)
        self.setSizePolicy(QSizePolicy.Ignored, QSizePolicy.Preferred)

    def setText(self, text):
        self.full_text = text
        self.setToolTip(text)
        self.update()

    def paintEvent(self, event):
        p = QPainter(self)
        p.setPen(self.palette().windowText().color())
        p.drawText(self.rect(), Qt.AlignVCenter, self.fontMetrics().elidedText(self.full_text, Qt.ElideMiddle, self.width()))


class SelectBox(QComboBox):
    def paintEvent(self, event):
        super().paintEvent(event)
        p = QPainter(self)
        p.setRenderHint(QPainter.Antialiasing)
        p.setPen(QPen(QColor("#8996AD"), 1.4, Qt.SolidLine, Qt.RoundCap))
        x, y = self.width() - 16, self.height() / 2
        from PyQt5.QtCore import QPointF
        p.drawLine(QPointF(x - 3, y - 2), QPointF(x, y + 1))
        p.drawLine(QPointF(x, y + 1), QPointF(x + 3, y - 2))


class ToggleSwitch(QAbstractButton):
    def __init__(self, checked=False, name="Toggle", parent=None):
        super().__init__(parent)
        self.setCheckable(True)
        self.setChecked(checked)
        self.setFixedSize(42, 26)
        self.setCursor(Qt.PointingHandCursor)
        self.setFocusPolicy(Qt.StrongFocus)
        self.setAccessibleName(name)
        self.setToolTip(name)
        self._position = float(checked)
        self.animation = QPropertyAnimation(self, b"position", self)
        self.animation.setDuration(140)
        self.animation.setEasingCurve(QEasingCurve.InOutCubic)
        self.toggled.connect(self._animate)

    @pyqtProperty(float)
    def position(self):
        return self._position

    @position.setter
    def position(self, value):
        self._position = value
        self.update()

    def _animate(self, checked):
        self.animation.stop()
        self.animation.setStartValue(self._position)
        self.animation.setEndValue(float(checked))
        self.animation.start()

    def paintEvent(self, event):
        p = QPainter(self)
        p.setRenderHint(QPainter.Antialiasing)
        accent = QApplication.instance().property("accent") or "#FF5478"
        color = QColor(accent if self.isChecked() else "#364157")
        if self.underMouse():
            color = color.lighter(115)
        if not self.isEnabled():
            p.setOpacity(0.35)
        p.setPen(Qt.NoPen)
        p.setBrush(color)
        p.drawRoundedRect(QRectF(1, 3, 40, 20), 10, 10)
        p.setBrush(QColor("#080B12"))
        p.setOpacity(0.2 if self.isEnabled() else 0.1)
        p.drawEllipse(QRectF(4 + 18 * self._position, 6, 16, 16))
        p.setOpacity(1 if self.isEnabled() else 0.35)
        p.setBrush(QColor("#F4F6FB"))
        p.drawEllipse(QRectF(4 + 18 * self._position, 5, 16, 16))
        if self.hasFocus():
            p.setBrush(Qt.NoBrush)
            p.setPen(QPen(QColor("#A5AFC2"), 1))
            p.drawRoundedRect(QRectF(0.5, 0.5, 41, 25), 12, 12)


class SegmentedControl(QFrame):
    changed = pyqtSignal(int)

    def __init__(self, names, parent=None):
        super().__init__(parent)
        self.setObjectName("segments")
        layout = QHBoxLayout(self)
        layout.setContentsMargins(3, 3, 3, 3)
        layout.setSpacing(2)
        self.group = QButtonGroup(self)
        self.buttons = []
        for index, name in enumerate(names):
            b = button(name, variant="segment")
            b.setCheckable(True)
            self.group.addButton(b, index)
            layout.addWidget(b)
            self.buttons.append(b)
        self.buttons[0].setChecked(True)
        self.group.buttonClicked[int].connect(self.changed)

    def currentIndex(self):
        return self.group.checkedId()

    def setCurrentIndex(self, index):
        self.buttons[index].setChecked(True)
        self.changed.emit(index)


class StatusPill(QLabel):
    def __init__(self, text="", tone="muted"):
        super().__init__()
        self.set_status(text, tone)

    def set_status(self, text, tone="muted"):
        color = {"good": "#61D995", "warn": "#F5BC61", "info": "#6CCEF8", "error": "#FF7F88"}.get(tone, "#96A3BA")
        self.setText("●  " + text)
        self.setStyleSheet(f"color: {color}; background: transparent; font-size: 12px;")


class DropZone(QFrame):
    filesDropped = pyqtSignal(list)
    browseRequested = pyqtSignal()

    def __init__(self):
        super().__init__()
        self.setAcceptDrops(True)
        self.setMinimumHeight(94)
        layout = QHBoxLayout(self)
        layout.setContentsMargins(20, 16, 20, 16)
        glyph = QLabel()
        glyph.setPixmap(icon("upload", "#6CCEF8", 26).pixmap(26, 26))
        layout.addWidget(glyph)
        words = QVBoxLayout()
        words.addWidget(label("Make it yours. Drop a mod here.", "heading"))
        words.addWidget(label(".asi, .luau, .dgtex, .vpatch.json, streaming assets or .zip packs", "muted", True))
        layout.addLayout(words, 1)
        layout.addWidget(button("Browse…", "plus", self.browseRequested.emit, "primary"))
        self._style(False)

    def _style(self, active):
        self.setStyleSheet("DropZone { background: #111D2A; border: 1px dashed " + ("#38BDF8" if active else "#33465D") + "; border-radius: 12px; }")

    def dragEnterEvent(self, event):
        if event.mimeData().hasUrls() and all(u.isLocalFile() for u in event.mimeData().urls()):
            event.acceptProposedAction()
            self._style(True)

    def dragLeaveEvent(self, event):
        self._style(False)
        event.accept()

    def dropEvent(self, event):
        self._style(False)
        paths = [u.toLocalFile() for u in event.mimeData().urls() if u.isLocalFile()]
        if paths:
            self.filesDropped.emit(paths)
            event.acceptProposedAction()


class Page(QWidget):
    def __init__(self, title, subtitle):
        super().__init__()
        self.layout = QVBoxLayout(self)
        self.layout.setContentsMargins(30, 27, 26, 20)
        self.layout.setSpacing(20)
        titles = QVBoxLayout()
        titles.setSpacing(5)
        titles.addWidget(label(title, "title"))
        titles.addWidget(label(subtitle, "muted"))
        self.header = row(titles, None)
        self.layout.addLayout(self.header)


def empty_state(title, detail, glyph="box"):
    frame, layout = card(padding=32)
    mark = QLabel()
    mark.setPixmap(icon(glyph, "#667B9A", 36).pixmap(36, 36))
    mark.setAlignment(Qt.AlignCenter)
    layout.addWidget(mark)
    for text, role in ((title, "heading"), (detail, "muted")):
        item = label(text, role, True)
        item.setAlignment(Qt.AlignCenter)
        layout.addWidget(item)
    return frame
