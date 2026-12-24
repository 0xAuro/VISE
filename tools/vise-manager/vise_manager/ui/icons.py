"""Small geometric icons rendered at double resolution."""
from PyQt5.QtCore import Qt, QRectF, QPointF
from PyQt5.QtGui import QColor, QIcon, QPainter, QPainterPath, QPen, QPixmap


def icon(name: str, color: str = "#A5AFC2", size: int = 20) -> QIcon:
    pix = QPixmap(size * 2, size * 2)
    pix.setDevicePixelRatio(2.0)
    pix.fill(Qt.transparent)
    p = QPainter(pix)
    p.setRenderHint(QPainter.Antialiasing)
    p.scale(size / 24, size / 24)
    p.setPen(QPen(QColor(color), 1.65, Qt.SolidLine, Qt.RoundCap, Qt.RoundJoin))

    def lines(points):
        path = QPainterPath(QPointF(*points[0]))
        for point in points[1:]:
            path.lineTo(*point)
        p.drawPath(path)

    if name == "overview":
        for x, y, h in ((4, 4, 7), (14, 4, 11), (4, 15, 5), (14, 19, 1)):
            p.drawRoundedRect(QRectF(x, y, 6, h), 1, 1)
    elif name in ("mods", "box"):
        lines([(12, 3), (21, 8), (21, 17), (12, 22), (3, 17), (3, 8), (12, 3)])
        lines([(3, 8), (12, 13), (21, 8)])
        lines([(12, 13), (12, 22)])
        lines([(7, 6), (16, 11)])
    elif name == "settings":
        import math
        p.drawEllipse(QRectF(5, 5, 14, 14))
        p.drawEllipse(QRectF(9, 9, 6, 6))
        for angle in range(0, 360, 45):
            a = math.radians(angle)
            lines([(12 + 7 * math.cos(a), 12 + 7 * math.sin(a)),
                   (12 + 10 * math.cos(a), 12 + 10 * math.sin(a))])
    elif name == "presets":
        for x, cy in ((5, 8), (12, 16), (19, 9)):
            lines([(x, 3), (x, cy - 3)])
            lines([(x, cy + 3), (x, 21)])
            p.drawEllipse(QPointF(x, cy), 2.6, 2.6)
    elif name == "logs":
        p.drawRoundedRect(QRectF(3, 4, 18, 16), 2, 2)
        lines([(7, 9), (10, 12), (7, 15)])
        lines([(13, 15), (17, 15)])
    elif name == "play":
        lines([(8, 4), (20, 12), (8, 20), (8, 4)])
    elif name in ("download", "upload"):
        if name == "download":
            lines([(12, 3), (12, 15)])
            lines([(7, 10), (12, 15), (17, 10)])
        else:
            lines([(12, 16), (12, 4)])
            lines([(7, 9), (12, 4), (17, 9)])
        lines([(4, 16), (4, 21), (20, 21), (20, 16)])
    elif name == "folder":
        lines([(3, 7), (3, 5), (10, 5), (12, 8), (21, 8), (21, 20), (3, 20), (3, 7)])
    elif name == "copy":
        p.drawRoundedRect(QRectF(8, 8, 12, 13), 2, 2)
        lines([(15, 5), (15, 3), (4, 3), (4, 16), (5, 16)])
    elif name == "refresh":
        p.drawArc(QRectF(4, 4, 16, 16), 45 * 16, 280 * 16)
        lines([(20, 3), (20, 9), (14, 9)])
    elif name == "plus":
        lines([(12, 5), (12, 19)])
        lines([(5, 12), (19, 12)])
    elif name == "more":
        p.setBrush(QColor(color))
        for x in (5, 12, 19):
            p.drawEllipse(QPointF(x, 12), 1, 1)
    elif name == "chevron":
        lines([(8, 5), (15, 12), (8, 19)])
    elif name == "check":
        lines([(5, 12), (10, 17), (20, 6)])
    elif name == "close":
        lines([(6, 6), (18, 18)])
        lines([(6, 18), (18, 6)])
    elif name == "search":
        p.drawEllipse(QRectF(3, 3, 13, 13))
        lines([(15, 15), (21, 21)])
    elif name == "script":
        lines([(8, 6), (3, 12), (8, 18)])
        lines([(16, 6), (21, 12), (16, 18)])
        lines([(14, 3), (10, 21)])
    elif name == "external":
        lines([(13, 3), (21, 3), (21, 11)])
        lines([(21, 3), (10, 14)])
        lines([(8, 5), (3, 5), (3, 21), (19, 21), (19, 16)])
    elif name == "activity":
        lines([(2, 12), (6, 12), (9, 5), (14, 19), (18, 12), (22, 12)])
    elif name == "warning":
        lines([(12, 3), (22, 21), (2, 21), (12, 3)])
        lines([(12, 9), (12, 14)])
        p.drawPoint(QPointF(12, 18))
    elif name == "trash":
        lines([(4, 6), (20, 6)])
        lines([(7, 6), (8, 21), (16, 21), (17, 6)])
        lines([(9, 6), (9, 3), (15, 3), (15, 6)])
    else:
        lines([(3, 5), (10, 20), (14, 20), (21, 5)])
        lines([(8, 5), (12, 14), (16, 5)])
    p.end()
    return QIcon(pix)
