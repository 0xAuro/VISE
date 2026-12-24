"""Allow ``python -m vise_manager`` and the frozen ``VISE-Manager.exe`` entry."""

from __future__ import annotations

from vise_manager.app import main

raise SystemExit(main())
