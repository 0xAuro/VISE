# -*- mode: python ; coding: utf-8 -*-
"""PyInstaller spec for VISE Manager.

Onedir, windowed (console=False) build named ``VISE-Manager``.
Entry script: ``vise_manager/__main__.py``.
Icon and package data: ``assets/vise-manager.ico`` when present.

Build through ``build.py`` so all output stays under the out-dir
(default ``D:\\Temp\\vise-manager-build``).
"""

import os

PROJECT_ROOT = SPECPATH  # noqa: F821 - injected by PyInstaller
APP_NAME = "VISE-Manager"
ENTRY_SCRIPT = os.path.join(PROJECT_ROOT, "vise_manager", "__main__.py")
ICON_PATH = os.path.join(PROJECT_ROOT, "assets", "vise-manager.ico")
APP_MODULE = os.path.join(PROJECT_ROOT, "vise_manager", "app.py")

# Include the window icon as package data (runtime asset lookup) when present.
datas = []
icon = None
if os.path.isfile(ICON_PATH):
    datas.append((ICON_PATH, "assets"))
    icon = ICON_PATH

# Pull the app module in explicitly so both source runs and the frozen entry
# always resolve the absolute ``vise_manager.app`` import.
hiddenimports = []
if os.path.isfile(APP_MODULE):
    hiddenimports.append("vise_manager.app")

runtime_hooks = []

# Only PyQt5.QtCore / QtGui / QtWidgets are needed; exclude heavy unused Qt
# modules and tkinter to keep the bundle small.
EXCLUDES = [
    "tkinter",
    "_tkinter",
    "turtle",
    "turtledemo",
    "PyQt5.QtWebEngine",
    "PyQt5.QtWebEngineCore",
    "PyQt5.QtWebEngineWidgets",
    "PyQt5.QtWebEngineQuick",
    "PyQt5.QtWebChannel",
    "PyQt5.QtWebSockets",
    "PyQt5.QtWebKit",
    "PyQt5.QtWebKitWidgets",
    "PyQt5.QtQml",
    "PyQt5.QtQuick",
    "PyQt5.QtQuickWidgets",
    "PyQt5.QtQuick3D",
    "PyQt5.QtMultimedia",
    "PyQt5.QtMultimediaWidgets",
    "PyQt5.QtSql",
    "PyQt5.QtTest",
    "PyQt5.QtBluetooth",
    "PyQt5.QtNfc",
    "PyQt5.QtPositioning",
    "PyQt5.QtSensors",
    "PyQt5.QtSerialPort",
    "PyQt5.QtXmlPatterns",
    "PyQt5.QtDesigner",
    "PyQt5.QtHelp",
    "PyQt5.QtDBus",
    "PyQt5.QtOpenGL",
    "PyQt5.QtPrintSupport",
    "PyQt5.QtSvg",
    "PyQt5.QtXml",
    "PyQt5.QAxContainer",
]

a = Analysis(
    [ENTRY_SCRIPT],
    pathex=[PROJECT_ROOT],
    binaries=[],
    datas=datas,
    hiddenimports=hiddenimports,
    hookspath=[],
    hooksconfig={},
    runtime_hooks=runtime_hooks,
    excludes=EXCLUDES,
    noarchive=False,
)

# The Qt hooks collect every platform plugin, and qwebgl.dll drags in Qt5Quick
# / Qt5Qml / Qt5WebSockets / Qt5Network even though this is a plain QWidgets app.
# Drop those binaries so the bundle really excludes the unused Qt modules.
_UNUSED_QT_BINARIES = {
    "qwebgl.dll",
    "qt5qml.dll",
    "qt5qmlmodels.dll",
    "qt5quick.dll",
    "qt5websockets.dll",
    "qt5network.dll",
    "qt5dbus.dll",
}
a.binaries = [
    entry
    for entry in a.binaries
    if os.path.basename(entry[0]).lower() not in _UNUSED_QT_BINARIES
]

pyz = PYZ(a.pure)

exe = EXE(
    pyz,
    a.scripts,
    [],
    exclude_binaries=True,
    name=APP_NAME,
    debug=False,
    bootloader_ignore_signals=False,
    strip=False,
    upx=False,
    console=False,
    argv_emulation=False,
    target_arch=None,
    codesign_identity=None,
    entitlements_file=None,
    icon=icon,
)

coll = COLLECT(
    exe,
    a.binaries,
    a.datas,
    strip=False,
    upx=False,
    upx_exclude=[],
    name=APP_NAME,
)
