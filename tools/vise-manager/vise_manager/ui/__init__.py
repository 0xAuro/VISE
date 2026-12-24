"""PyQt5 user interface package for VISE Manager.

Exports :class:`MainWindow` for ``vise_manager.app`` and tests. Submodules are kept
small and single-purpose:

- :mod:`vise_manager.ui.theme` - Vice Dusk / Midnight colour tokens and QSS
- :mod:`vise_manager.ui.widgets` - custom-painted controls and small widget factories
- :mod:`vise_manager.ui.workers` - background ``QThread`` task manager
- :mod:`vise_manager.ui.log_view` - coloured monospace log view
- :mod:`vise_manager.ui.runners_page` - page 1, Runners & Updates
- :mod:`vise_manager.ui.config_page` - page 2, Config & Presets
- :mod:`vise_manager.ui.logs_page` - page 3, Logs & Reports
- :mod:`vise_manager.ui.main_window` - shell, sidebar navigation and shortcuts
"""

from __future__ import annotations

from .main_window import MainWindow

__all__ = ["MainWindow"]
