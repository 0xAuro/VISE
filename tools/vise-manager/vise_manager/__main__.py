"""Allow ``python -m vise_manager`` and the frozen ``VISE-Manager.exe`` entry."""

from __future__ import annotations

import sys

if not __package__ and not getattr(sys, "frozen", False):
    from pathlib import Path
    sys.path.insert(0, str(Path(__file__).resolve().parent.parent))

from vise_manager.app import main

raise SystemExit(main())
