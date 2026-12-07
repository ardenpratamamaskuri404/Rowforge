"""Background worker infrastructure executing `rowforge_core` calls off the UI thread."""

from __future__ import annotations

import threading
from collections.abc import Callable
from typing import Any

from PySide6.QtCore import QObject, QRunnable, Signal


class WorkerSignals(QObject):
    """Qt signals emitted by `CoreTaskRunnable`."""

    finished = Signal(int, object)
    error = Signal(int, str)
    cancelled = Signal(int)
    stage_changed = Signal(int, str)


class CoreTaskRunnable(QRunnable):
    """Run heavy Rust core operations cleanly on `QThreadPool` with cancellation support."""

    def __init__(
        self,
        task_id: int,
        fn: Callable[[], Any],
        cancel_event: threading.Event | None = None,
        on_cancel_cleanup: Callable[[Any], None] | None = None,
    ) -> None:
        super().__init__()
        self.task_id = task_id
        self.fn = fn
        self.cancel_event = cancel_event or threading.Event()
        self.on_cancel_cleanup = on_cancel_cleanup
        self.signals = WorkerSignals()

    def run(self) -> None:
        """Execute task inside thread pool and emit result unless cancelled."""
        try:
            self.signals.stage_changed.emit(self.task_id, "Running Rust core task...")
            result = self.fn()
            if self.cancel_event.is_set():
                if self.on_cancel_cleanup is not None:
                    self.on_cancel_cleanup(result)
                self.signals.cancelled.emit(self.task_id)
                return
            self.signals.finished.emit(self.task_id, result)
        except Exception as exc:
            if self.cancel_event.is_set():
                self.signals.cancelled.emit(self.task_id)
            else:
                self.signals.error.emit(self.task_id, str(exc))
