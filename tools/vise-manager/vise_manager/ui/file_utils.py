"""Small filesystem helpers shared by the UI (atomic writes, path comparison)."""

from __future__ import annotations

import os
from pathlib import Path


def same_path(left: str | Path | None, right: str | Path | None) -> bool:
    """Case-insensitive, resolved path comparison that tolerates missing paths."""
    if not left or not right:
        return False
    try:
        a = os.path.normcase(str(Path(left).resolve()))
    except OSError:
        a = os.path.normcase(os.path.abspath(str(left)))
    try:
        b = os.path.normcase(str(Path(right).resolve()))
    except OSError:
        b = os.path.normcase(os.path.abspath(str(right)))
    return a == b


def read_text_preserving(path: str | Path, *, encoding: str = "utf-8") -> str:
    """Read text without newline translation so CRLF/LF and BOM survive a round-trip."""
    with Path(path).open("r", encoding=encoding, errors="surrogateescape", newline="") as handle:
        return handle.read()


def atomic_write_text(
    path: str | Path,
    text: str,
    *,
    encoding: str = "utf-8",
    errors: str = "surrogateescape",
    fsync: bool = True,
) -> Path:
    """Write ``text`` to ``path`` atomically: temp file in the same folder, then ``os.replace``."""
    target = Path(path)
    target.parent.mkdir(parents=True, exist_ok=True)
    tmp = target.with_name(target.name + ".tmp")
    try:
        with tmp.open("w", encoding=encoding, errors=errors, newline="") as handle:
            handle.write(text)
            handle.flush()
            if fsync:
                os.fsync(handle.fileno())
        os.replace(tmp, target)
    except Exception:
        try:
            tmp.unlink()
        except OSError:
            pass
        raise
    return target
