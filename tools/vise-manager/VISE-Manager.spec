# -*- mode: python ; coding: utf-8 -*-
"""PyInstaller spec for VISE Manager (native Windows Edge WebView2).

Onedir, windowed (console=False) build named ``VISE-Manager``.
Entry script: ``vise_manager/__main__.py``.
Bundles ``assets/vise-manager.ico``, ``vise_manager/web/``, and the
``pywebview`` / ``pythonnet`` / ``clr_loader`` WebView2 interop libraries.

Build through ``build.py`` so all output stays under the out-dir
(default ``D:\\Temp\\vise-manager-build``).
"""

import os

from PyInstaller.utils.hooks import collect_data_files, collect_dynamic_libs

PROJECT_ROOT = SPECPATH  # noqa: F821 - injected by PyInstaller
APP_NAME = "VISE-Manager"
ENTRY_SCRIPT = os.path.join(PROJECT_ROOT, "vise_manager", "__main__.py")
ICON_PATH = os.path.join(PROJECT_ROOT, "assets", "vise-manager.ico")
WEB_DIR = os.path.join(PROJECT_ROOT, "vise_manager", "web")
APP_MODULE = os.path.join(PROJECT_ROOT, "vise_manager", "app.py")

datas = []
binaries = []
icon = None
if os.path.isfile(ICON_PATH):
    datas.append((ICON_PATH, "assets"))
    icon = ICON_PATH

if os.path.isdir(WEB_DIR):
    for root, _dirs, files in os.walk(WEB_DIR):
        rel = os.path.relpath(root, WEB_DIR)
        dest = "web" if rel == "." else os.path.join("web", rel)
        for name in files:
            datas.append((os.path.join(root, name), dest))

# Include pywebview / pythonnet / clr_loader runtime DLLs & assets.
for pkg in ("webview", "pythonnet", "clr_loader"):
    datas += collect_data_files(pkg, include_py_files=False)
    binaries += collect_dynamic_libs(pkg)

# Drop unused Android/x86 interop blobs to keep the x64 Windows bundle lean.
_DROP_FILES = {"pywebview-android.jar"}
datas = [entry for entry in datas if os.path.basename(entry[0]).lower() not in _DROP_FILES]
binaries = [entry for entry in binaries if os.path.basename(entry[0]).lower() not in _DROP_FILES]

hiddenimports = [
    "webview.platforms.winforms",
    "webview.platforms.edgechromium",
    "bottle",
    "clr",
    "pythonnet",
    "clr_loader",
]
if os.path.isfile(APP_MODULE):
    hiddenimports.append("vise_manager.app")

runtime_hooks = []

# Exclude Qt, tkinter, and heavy optional packages pulled transitively by bottle/webview.
EXCLUDES = [
    "tkinter",
    "_tkinter",
    "turtle",
    "turtledemo",
    "PyQt5",
    "PyQt5.QtCore",
    "PyQt5.QtGui",
    "PyQt5.QtWidgets",
    "PyQt5.QtWebEngine",
    "PyQt5.QtWebEngineCore",
    "PyQt5.QtWebEngineWidgets",
    "PyQt6",
    "PySide2",
    "PySide6",
    "cefpython3",
    "numpy",
    "scipy",
    "matplotlib",
    "PIL",
    "Pillow",
    "cryptography",
    "OpenSSL",
    "bcrypt",
    "nacl",
    "jinja2",
    "mako",
    "pygments",
    "psutil",
    "yaml",
    "setuptools",
    "pkg_resources",
]

a = Analysis(
    [ENTRY_SCRIPT],
    pathex=[PROJECT_ROOT],
    binaries=binaries,
    datas=datas,
    hiddenimports=hiddenimports,
    hookspath=[],
    hooksconfig={},
    runtime_hooks=runtime_hooks,
    excludes=EXCLUDES,
    noarchive=False,
)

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
