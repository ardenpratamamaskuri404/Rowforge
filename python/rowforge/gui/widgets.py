"""Reusable UI widgets and virtualized preview table for Rowforge GUI."""

from __future__ import annotations

from typing import Any

from PySide6.QtCore import QAbstractTableModel, QModelIndex, QPersistentModelIndex, Qt, Signal
from PySide6.QtGui import QFont
from PySide6.QtWidgets import (
    QFrame,
    QHBoxLayout,
    QHeaderView,
    QLabel,
    QMessageBox,
    QProgressBar,
    QPushButton,
    QTableView,
    QVBoxLayout,
    QWidget,
)

from .i18n import tr


class SecurityBadge(QLabel):
    """High-contrast security indicator pill (e.g., Offline / Verified / Role)."""

    def __init__(self, text: str, parent: QWidget | None = None) -> None:
        super().__init__(text, parent)
        self.setObjectName("SecurityBadge")
        self.setAccessibleName(text)


class QualityBadge(QLabel):
    """Data quality warning badge paired with warning glyph + clear count."""

    def __init__(self, text: str, parent: QWidget | None = None) -> None:
        super().__init__(text, parent)
        self.setObjectName("QualityBadge")
        self.setAccessibleName(text)


class PreviewTableModel(QAbstractTableModel):
    """Virtualized Qt table model backed purely by Rust-masked preview rows."""

    _ROOT_INDEX = QModelIndex()

    def __init__(self, parent: QWidget | None = None) -> None:
        super().__init__(parent)
        self._headers: list[str] = []
        self._rows: list[list[str]] = []
        self._masked_columns: set[str] = set()
        self._mono = QFont("JetBrains Mono")
        self._mono.setStyleHint(QFont.StyleHint.Monospace)

    def update_data(
        self,
        headers: list[str],
        rows: list[list[str]],
        masked_columns: set[str] | None = None,
    ) -> None:
        """Replace preview buffer atomically with up to 20 masked rows from `rowforge_core`."""
        self.beginResetModel()
        self._headers = list(headers)
        self._rows = [list(r) for r in rows[:20]]
        self._masked_columns = {c.lower() for c in (masked_columns or set())}
        self.endResetModel()

    def rowCount(
        self,
        parent: QModelIndex | QPersistentModelIndex = _ROOT_INDEX,
    ) -> int:
        if parent.isValid():
            return 0
        return len(self._rows)

    def columnCount(
        self,
        parent: QModelIndex | QPersistentModelIndex = _ROOT_INDEX,
    ) -> int:
        if parent.isValid():
            return 0
        return len(self._headers)

    def data(
        self,
        index: QModelIndex | QPersistentModelIndex,
        role: int = Qt.ItemDataRole.DisplayRole,
    ) -> Any:
        if not index.isValid():
            return None
        r, c = index.row(), index.column()
        if r < 0 or r >= len(self._rows) or c < 0 or c >= len(self._headers):
            return None
        val = self._rows[r][c] if c < len(self._rows[r]) else ""
        if role == Qt.ItemDataRole.DisplayRole:
            return val
        if role == Qt.ItemDataRole.FontRole and val.replace(".", "", 1).isdigit():
            return self._mono
        return None

    def headerData(
        self,
        section: int,
        orientation: Qt.Orientation,
        role: int = Qt.ItemDataRole.DisplayRole,
    ) -> Any:
        if role != Qt.ItemDataRole.DisplayRole:
            return None
        if orientation == Qt.Orientation.Horizontal and 0 <= section < len(self._headers):
            col = self._headers[section]
            return f"{col} 🔒" if col.lower() in self._masked_columns else col
        if orientation == Qt.Orientation.Vertical:
            return str(section + 1)
        return None


class PreviewTable(QTableView):
    """Virtualized `QTableView` displaying masked preview rows."""

    def __init__(self, parent: QWidget | None = None) -> None:
        super().__init__(parent)
        self.setObjectName("PreviewTable")
        self.setAlternatingRowColors(True)
        self.setEditTriggers(QTableView.EditTrigger.NoEditTriggers)
        self.setSelectionBehavior(QTableView.SelectionBehavior.SelectRows)
        self.setSelectionMode(QTableView.SelectionMode.SingleSelection)
        self.verticalHeader().setDefaultSectionSize(32)
        self.horizontalHeader().setSectionResizeMode(QHeaderView.ResizeMode.Interactive)
        self.horizontalHeader().setStretchLastSection(True)
        self.table_model = PreviewTableModel(self)
        self.setModel(self.table_model)
        self.setAccessibleName("Masked Data Preview Table")

    def set_preview(
        self,
        headers: list[str],
        rows: list[list[str]],
        masked_columns: set[str] | None = None,
    ) -> None:
        """Populate preview table cleanly and resize columns to contents."""
        self.table_model.update_data(headers, rows, masked_columns)
        self.resizeColumnsToContents()


class UnderstandCard(QFrame):
    """Plain-language explanation card with inline column ambiguity resolution."""

    columnConfirmed = Signal(str, str)

    def __init__(self, lang: str = "en", parent: QWidget | None = None) -> None:
        super().__init__(parent)
        self.setObjectName("UnderstandCard")
        self.setProperty("state", "idle")
        self._lang = lang

        layout = QVBoxLayout(self)
        layout.setContentsMargins(12, 10, 12, 10)
        layout.setSpacing(8)

        self.title_label = QLabel(f"ℹ️ {tr(lang, 'understand_heading')}", self)
        self.title_label.setObjectName("MutedText")
        self.body_label = QLabel(tr(lang, "understand_idle"), self)
        self.body_label.setWordWrap(True)
        self.body_label.setTextInteractionFlags(Qt.TextInteractionFlag.TextSelectableByMouse)

        self.candidates_row = QHBoxLayout()
        self.candidates_container = QWidget(self)
        self.candidates_container.setLayout(self.candidates_row)
        self.candidates_container.setVisible(False)

        layout.addWidget(self.title_label)
        layout.addWidget(self.body_label)
        layout.addWidget(self.candidates_container)

    def set_lang(self, lang: str) -> None:
        self._lang = lang
        if self.property("state") == "idle":
            self.set_idle()

    def _apply_state(self, state: str) -> None:
        self.setProperty("state", state)
        self.style().unpolish(self)
        self.style().polish(self)

    def _clear_candidates(self) -> None:
        while self.candidates_row.count():
            item = self.candidates_row.takeAt(0)
            widget = item.widget() if item is not None else None
            if widget is not None:
                widget.deleteLater()
        self.candidates_container.setVisible(False)

    def set_idle(self) -> None:
        self._apply_state("idle")
        self.title_label.setText(f"ℹ️ {tr(self._lang, 'understand_heading')}")
        self.body_label.setText(tr(self._lang, "understand_idle"))
        self._clear_candidates()

    def set_valid(self, explanation: str) -> None:
        self._apply_state("valid")
        self.title_label.setText(f"✅ {tr(self._lang, 'understand_heading')}")
        self.body_label.setText(explanation)
        self._clear_candidates()

    def set_ambiguous(self, typed: str, candidates: list[str], message: str) -> None:
        self._apply_state("ambiguous")
        self.title_label.setText(f"⚠️ {tr(self._lang, 'which_column')}")
        self.body_label.setText(message)
        self._clear_candidates()

        prompt = QLabel(tr(self._lang, "which_column"), self)
        self.candidates_row.addWidget(prompt)
        for cand in candidates:
            btn = QPushButton(cand, self)
            btn.setObjectName("ChipButton")
            btn.clicked.connect(
                lambda _checked=False, t=typed, c=cand: self.columnConfirmed.emit(t, c)
            )
            self.candidates_row.addWidget(btn)
        self.candidates_row.addStretch()
        self.candidates_container.setVisible(True)

    def set_error(self, message: str) -> None:
        self._apply_state("error")
        self.title_label.setText(f"⛔ {tr(self._lang, 'understand_heading')}")
        self.body_label.setText(message)
        self._clear_candidates()


class ProgressPanel(QFrame):
    """Real-time progress indicator with always-enabled Cancel button."""

    cancelRequested = Signal()

    def __init__(self, lang: str = "en", parent: QWidget | None = None) -> None:
        super().__init__(parent)
        self.setObjectName("Card")
        self._lang = lang

        layout = QVBoxLayout(self)
        layout.setContentsMargins(12, 10, 12, 10)
        layout.setSpacing(8)

        self.stage_label = QLabel(tr(lang, "running_stage"), self)
        self.progress_bar = QProgressBar(self)
        self.progress_bar.setRange(0, 0)

        row = QHBoxLayout()
        row.addWidget(self.stage_label)
        row.addStretch()
        self.cancel_btn = QPushButton(tr(lang, "cancel"), self)
        self.cancel_btn.setObjectName("DangerButton")
        self.cancel_btn.clicked.connect(self.cancelRequested.emit)
        row.addWidget(self.cancel_btn)

        layout.addLayout(row)
        layout.addWidget(self.progress_bar)
        self.setVisible(False)

    def start(self, stage_text: str | None = None) -> None:
        self.stage_label.setText(stage_text or tr(self._lang, "running_stage"))
        self.progress_bar.setRange(0, 0)
        self.setVisible(True)

    def finish(self) -> None:
        self.setVisible(False)


class ResultSummaryCard(QFrame):
    """Summary card displayed after successful pipeline execution."""

    openFileRequested = Signal(str)
    openFolderRequested = Signal(str)
    saveRecipeRequested = Signal()
    processAnotherRequested = Signal()

    def __init__(self, lang: str = "en", parent: QWidget | None = None) -> None:
        super().__init__(parent)
        self.setObjectName("Card")
        self._lang = lang
        self._last_output = ""

        layout = QVBoxLayout(self)
        layout.setContentsMargins(12, 10, 12, 10)
        layout.setSpacing(8)

        self.heading_label = QLabel(f"✅ {tr(lang, 'results_heading')}", self)
        self.heading_label.setObjectName("SectionTitle")
        self.summary_label = QLabel(self)
        self.summary_label.setWordWrap(True)

        actions = QHBoxLayout()
        self.open_file_btn = QPushButton(tr(lang, "open_file"), self)
        self.open_folder_btn = QPushButton(tr(lang, "open_folder"), self)
        self.save_recipe_btn = QPushButton(tr(lang, "save_recipe"), self)
        self.another_btn = QPushButton(tr(lang, "process_another"), self)

        self.open_file_btn.clicked.connect(lambda: self.openFileRequested.emit(self._last_output))
        self.open_folder_btn.clicked.connect(
            lambda: self.openFolderRequested.emit(self._last_output)
        )
        self.save_recipe_btn.clicked.connect(self.saveRecipeRequested.emit)
        self.another_btn.clicked.connect(self.processAnotherRequested.emit)

        for btn in (
            self.open_file_btn,
            self.open_folder_btn,
            self.save_recipe_btn,
            self.another_btn,
        ):
            actions.addWidget(btn)
        actions.addStretch()

        layout.addWidget(self.heading_label)
        layout.addWidget(self.summary_label)
        layout.addLayout(actions)
        self.setVisible(False)

    def show_result(self, result: dict[str, Any], lang: str) -> None:
        self._lang = lang
        self.heading_label.setText(f"✅ {tr(lang, 'results_heading')}")
        outputs = [str(p) for p in result.get("output_paths", []) if p]
        if not outputs and result.get("output_path"):
            outputs = [str(result["output_path"])]
        self._last_output = outputs[0] if outputs else ""
        rows_in = int(result.get("input_rows", 0))
        rows_out = int(result.get("output_rows", 0))
        dur = int(result.get("duration_ms", 0))
        sanitized = int(result.get("sanitized_cells", 0))
        issues_path = result.get("issues_path")

        lines = [
            f"Input rows: {rows_in:,}  →  Output rows: {rows_out:,}  ({dur} ms)",
            f"Outputs: {', '.join(outputs) if outputs else 'None'}",
            f"Sanitized formula cells: {sanitized}",
        ]
        if issues_path:
            lines.append(f"Issues sidecar: {issues_path}")
        self.summary_label.setText("\n".join(lines))
        self.open_file_btn.setEnabled(bool(self._last_output))
        self.open_folder_btn.setEnabled(bool(self._last_output))
        self.setVisible(True)


class ToastBanner(QLabel):
    """Non-blocking inline status toast."""

    def __init__(self, parent: QWidget | None = None) -> None:
        super().__init__(parent)
        self.setObjectName("ToastBanner")
        self.setVisible(False)

    def show_message(self, text: str) -> None:
        self.setText(text)
        self.setVisible(True)


def confirm_dialog(parent: QWidget, title: str, text: str) -> bool:
    """Friendly confirmation prompt with explicit Yes/Cancel buttons."""
    box = QMessageBox(parent)
    box.setWindowTitle(title)
    box.setText(text)
    box.setIcon(QMessageBox.Icon.Question)
    box.setStandardButtons(QMessageBox.StandardButton.Yes | QMessageBox.StandardButton.Cancel)
    box.setDefaultButton(QMessageBox.StandardButton.Cancel)
    return box.exec_() == int(QMessageBox.StandardButton.Yes)
