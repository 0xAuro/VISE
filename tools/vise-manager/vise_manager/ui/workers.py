"""Background ``QThread`` workers so network and update work never freezes the UI."""

from __future__ import annotations

import time
from typing import Any, Callable

from PyQt5.QtCore import QCoreApplication, QEventLoop, QObject, QThread, pyqtSignal

from ..models import ViseManagerError

ProgressCallback = Callable[[str], None]
JobFunction = Callable[[ProgressCallback], Any]


def friendly_error(exc: BaseException) -> str:
    """Turn an exception into a short user-readable message."""
    if isinstance(exc, ViseManagerError):
        text = str(exc).strip()
        return text or exc.__class__.__name__
    if isinstance(exc, NotImplementedError):
        return "This feature is not available yet."
    text = str(exc).strip()
    if text:
        return f"{exc.__class__.__name__}: {text}"
    return exc.__class__.__name__


class TaskWorker(QThread):
    """Runs ``fn(progress)`` on a worker thread and reports through signals."""

    succeeded = pyqtSignal(object)
    failed = pyqtSignal(str)
    progress = pyqtSignal(str)

    def __init__(self, fn: JobFunction, *, parent: QObject | None = None, label: str = "") -> None:
        super().__init__(parent)
        self._fn = fn
        self.label = label

    def run(self) -> None:  # noqa: D401 - Qt override
        try:
            result = self._fn(self.progress.emit)
        except Exception as exc:  # noqa: BLE001 - never let a worker thread crash the app
            self.failed.emit(friendly_error(exc))
        else:
            self.succeeded.emit(result)


class TaskManager(QObject):
    """Owns background workers, tracks their lifetime and shuts them down cleanly."""

    def __init__(self, parent: QObject | None = None) -> None:
        super().__init__(parent)
        self._workers: list[TaskWorker] = []

    def start(
        self,
        fn: JobFunction,
        *,
        on_success: Callable[[Any], None] | None = None,
        on_error: Callable[[str], None] | None = None,
        on_progress: Callable[[str], None] | None = None,
        label: str = "",
    ) -> TaskWorker:
        """Start ``fn`` in a new worker thread and connect optional callbacks."""
        worker = TaskWorker(fn, parent=self, label=label)
        self._workers.append(worker)
        if on_success is not None:
            worker.succeeded.connect(on_success)
        if on_error is not None:
            worker.failed.connect(on_error)
        if on_progress is not None:
            worker.progress.connect(on_progress)
        worker.finished.connect(lambda w=worker: self._finish(w))
        worker.start()
        return worker

    def _finish(self, worker: TaskWorker) -> None:
        if worker in self._workers:
            self._workers.remove(worker)
        worker.deleteLater()

    def active_count(self) -> int:
        """Number of workers still running."""
        return len(self._workers)

    def is_busy(self) -> bool:
        """True while at least one worker is active."""
        return bool(self._workers)

    def wait_for_idle(self, timeout_ms: int = 15000) -> bool:
        """Process Qt events until all workers finish or ``timeout_ms`` elapses."""
        deadline = time.monotonic() + timeout_ms / 1000.0
        app = QCoreApplication.instance()
        while self._workers and time.monotonic() < deadline:
            if app is not None:
                app.processEvents(QEventLoop.AllEvents, 50)
            time.sleep(0.01)
        if app is not None:
            app.processEvents()
        return not self._workers

    def shutdown(self, wait_ms: int = 1500) -> None:
        """Request interruption without terminating a filesystem transaction.

        The window defers closing until workers finish. Other callers may wait
        briefly here, but a live worker always stays owned by this manager.
        """
        workers = list(self._workers)
        for worker in workers:
            worker.requestInterruption()
        for worker in workers:
            if worker.isRunning():
                worker.wait(wait_ms)
            if not worker.isRunning() and worker in self._workers:
                self._workers.remove(worker)
