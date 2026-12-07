"""CommandBox with QCompleter autocomplete, QSyntaxHighlighter, history, and + Add step builder."""

from __future__ import annotations

import re

from PySide6.QtCore import QStringListModel, Qt, Signal
from PySide6.QtGui import (
    QColor,
    QFont,
    QKeyEvent,
    QSyntaxHighlighter,
    QTextCharFormat,
    QTextCursor,
    QTextDocument,
)
from PySide6.QtWidgets import (
    QComboBox,
    QCompleter,
    QDialog,
    QDialogButtonBox,
    QFormLayout,
    QLabel,
    QLineEdit,
    QPlainTextEdit,
    QVBoxLayout,
    QWidget,
)

from .theme import ResolvedTheme, get_palette

_KEYWORDS = [
    "from",
    "open",
    "filter",
    "where",
    "and",
    "or",
    "not",
    "year",
    "between",
    "split",
    "by",
    "into",
    "folder",
    "remove",
    "duplicates",
    "deduplicate",
    "clean",
    "trim",
    "normalize",
    "date",
    "number",
    "sort",
    "asc",
    "desc",
    "keep",
    "drop",
    "columns",
    "rename",
    "merge",
    "join",
    "left",
    "inner",
    "with",
    "on",
    "summarize",
    "sum",
    "avg",
    "count",
    "min",
    "max",
    "save",
    "to",
    "dari",
    "buka",
    "saring",
    "dan",
    "atau",
    "bukan",
    "tahun",
    "antara",
    "sampai",
    "pisah",
    "per",
    "jadi",
    "hapus",
    "duplikat",
    "berdasarkan",
    "rapikan",
    "tanggal",
    "angka",
    "urutkan",
    "naik",
    "turun",
    "ambil",
    "buang",
    "kolom",
    "ganti",
    "nama",
    "gabung",
    "gabungkan",
    "dengan",
    "ringkas",
    "total",
    "hitung",
    "simpan",
    "ke",
]


class CommandSyntaxHighlighter(QSyntaxHighlighter):
    """Syntax highlighter coloring keywords, known dataset columns, and quoted literals."""

    def __init__(self, document: QTextDocument, mode: ResolvedTheme = "light") -> None:
        super().__init__(document)
        self._columns: set[str] = set()
        self._kw_fmt = QTextCharFormat()
        self._col_fmt = QTextCharFormat()
        self._str_fmt = QTextCharFormat()
        self._num_fmt = QTextCharFormat()
        self.set_theme_mode(mode)

    def set_theme_mode(self, mode: ResolvedTheme) -> None:
        """Update highlight colors cleanly from design tokens."""
        pal = get_palette(mode)
        self._kw_fmt = QTextCharFormat()
        self._kw_fmt.setForeground(QColor(pal["info"]))
        self._kw_fmt.setFontWeight(QFont.Weight.Bold)

        self._col_fmt = QTextCharFormat()
        self._col_fmt.setForeground(QColor(pal["success"]))
        self._col_fmt.setFontWeight(QFont.Weight.DemiBold)

        self._str_fmt = QTextCharFormat()
        self._str_fmt.setForeground(QColor(pal["warning"]))

        self._num_fmt = QTextCharFormat()
        self._num_fmt.setForeground(QColor(pal["secure"]))
        self.rehighlight()

    def set_columns(self, columns: list[str]) -> None:
        """Update dataset columns highlighted inside the editor."""
        self._columns = {c.lower() for c in columns if c}
        self.rehighlight()

    def highlightBlock(self, text: str) -> None:
        """Apply token colors to one block of command text."""
        kw_set = set(_KEYWORDS)
        for match in re.finditer(r"\b[A-Za-z_][A-Za-z0-9_]*\b", text):
            word = match.group(0).lower()
            start, length = match.start(), match.end() - match.start()
            if word in kw_set:
                self.setFormat(start, length, self._kw_fmt)
            elif word in self._columns:
                self.setFormat(start, length, self._col_fmt)

        for match in re.finditer(r"\b\d+(?:\.\d+)?\b", text):
            self.setFormat(match.start(), match.end() - match.start(), self._num_fmt)

        for match in re.finditer(r'"[^"]*"|\'[^\']*\'', text):
            self.setFormat(match.start(), match.end() - match.start(), self._str_fmt)


class CommandBox(QPlainTextEdit):
    """Multi-line command editor with keyword/column autocomplete and Up/Down history."""

    executeRequested = Signal()

    def __init__(self, parent: QWidget | None = None) -> None:
        super().__init__(parent)
        self.setObjectName("CommandBox")
        self.setMinimumHeight(84)
        self.setMaximumHeight(140)
        self.setTabChangesFocus(True)
        self.setAccessibleName("Command Editor")
        self.setAccessibleDescription(
            "Type plain English or Indonesian data commands. Press Ctrl+Enter to run."
        )

        self._columns: list[str] = []
        self._history: list[str] = []
        self._history_idx: int = -1

        self.highlighter = CommandSyntaxHighlighter(self.document(), "light")
        self._model = QStringListModel(_KEYWORDS, self)
        self._completer = QCompleter(self._model, self)
        self._completer.setWidget(self)
        self._completer.setCompletionMode(QCompleter.CompletionMode.PopupCompletion)
        self._completer.setCaseSensitivity(Qt.CaseSensitivity.CaseInsensitive)
        self._completer.activated.connect(self._insert_completion)

    def set_columns(self, columns: list[str]) -> None:
        """Refresh autocomplete and highlighter with current dataset schema columns."""
        self._columns = list(columns)
        combined = sorted(set(_KEYWORDS) | set(self._columns), key=str.lower)
        self._model.setStringList(combined)
        self.highlighter.set_columns(self._columns)

    def set_theme_mode(self, mode: ResolvedTheme) -> None:
        """Switch highlighter palette when light/dark theme toggles."""
        self.highlighter.set_theme_mode(mode)

    def push_history(self, command: str) -> None:
        """Record an executed command into Up/Down history."""
        cleaned = command.strip()
        if cleaned and (not self._history or self._history[-1] != cleaned):
            self._history.append(cleaned)
        self._history_idx = len(self._history)

    def insert_text_at_cursor(self, snippet: str) -> None:
        """Insert a column name or snippet safely at current cursor position."""
        cursor = self.textCursor()
        if cursor.position() > 0:
            doc_text = self.toPlainText()
            if cursor.position() <= len(doc_text) and not doc_text[cursor.position() - 1].isspace():
                cursor.insertText(" ")
        cursor.insertText(snippet)
        self.setTextCursor(cursor)
        self.setFocus()

    def _word_under_cursor(self) -> str:
        cursor = self.textCursor()
        cursor.select(QTextCursor.SelectionType.WordUnderCursor)
        return cursor.selectedText()

    def _insert_completion(self, completion: str) -> None:
        cursor = self.textCursor()
        prefix_len = len(self._word_under_cursor())
        if prefix_len > 0:
            cursor.movePosition(
                QTextCursor.MoveOperation.Left,
                QTextCursor.MoveMode.KeepAnchor,
                prefix_len,
            )
        cursor.insertText(completion)
        self.setTextCursor(cursor)

    def keyPressEvent(self, event: QKeyEvent) -> None:
        """Handle Ctrl+Enter run, Up/Down history, and completer popup navigation."""
        popup = self._completer.popup()
        if popup is not None and popup.isVisible():
            if event.key() in (
                Qt.Key.Key_Enter,
                Qt.Key.Key_Return,
                Qt.Key.Key_Escape,
                Qt.Key.Key_Tab,
                Qt.Key.Key_Backtab,
            ):
                event.ignore()
                return

        if event.modifiers() & Qt.KeyboardModifier.ControlModifier and event.key() in (
            Qt.Key.Key_Return,
            Qt.Key.Key_Enter,
        ):
            self.executeRequested.emit()
            event.accept()
            return

        if event.key() == Qt.Key.Key_Up and not self.toPlainText().strip():
            self._cycle_history(-1)
            event.accept()
            return
        if event.key() == Qt.Key.Key_Up and self.textCursor().blockNumber() == 0 and self._history:
            if self._history_idx > 0 or self._history_idx == len(self._history):
                self._cycle_history(-1)
                event.accept()
                return
        if (
            event.key() == Qt.Key.Key_Down
            and self.textCursor().blockNumber() == self.blockCount() - 1
            and self._history
        ):
            self._cycle_history(1)
            event.accept()
            return

        super().keyPressEvent(event)

        prefix = self._word_under_cursor()
        if len(prefix) >= 2:
            if prefix != self._completer.completionPrefix():
                self._completer.setCompletionPrefix(prefix)
                if popup is not None and self._completer.model() is not None:
                    popup.setCurrentIndex(self._completer.model().index(0, 0))
            rect = self.cursorRect()
            rect.setWidth(220)
            self._completer.complete(rect)
        elif popup is not None:
            popup.hide()

    def _cycle_history(self, delta: int) -> None:
        if not self._history:
            return
        if self._history_idx == -1:
            self._history_idx = len(self._history)
        next_idx = max(0, min(len(self._history), self._history_idx + delta))
        self._history_idx = next_idx
        if next_idx < len(self._history):
            self.setPlainText(self._history[next_idx])
        else:
            self.clear()


class StepBuilderDialog(QDialog):
    """Beginner-friendly '+ Add step' visual builder emitting valid EN/ID command text."""

    def __init__(
        self,
        columns: list[str],
        source_name: str,
        lang: str = "en",
        parent: QWidget | None = None,
    ) -> None:
        super().__init__(parent)
        self._source_name = source_name or "data.csv"
        self._lang = lang
        self.setWindowTitle("Add Pipeline Step" if lang == "en" else "Tambah Langkah Pipeline")
        self.setMinimumWidth(440)

        layout = QVBoxLayout(self)
        form = QFormLayout()

        self.action_combo = QComboBox(self)
        self.action_combo.addItems(
            [
                "Filter rows",
                "Remove duplicates",
                "Clean & normalize",
                "Sort rows",
                "Split by column",
                "Save output",
            ]
        )

        self.column_combo = QComboBox(self)
        self.column_combo.setEditable(True)
        self.column_combo.addItems(columns or ["status"])

        self.operator_combo = QComboBox(self)
        self.operator_combo.addItems(
            ["=", "!=", "contains", ">", "<", "trim", "date", "asc", "desc"]
        )

        self.value_edit = QLineEdit(self)
        self.value_edit.setPlaceholderText("e.g. inactive or result.xlsx")

        self.output_edit = QLineEdit(self)
        self.output_edit.setText("result.xlsx")

        form.addRow("Action:" if lang == "en" else "Aksi:", self.action_combo)
        form.addRow("Column:" if lang == "en" else "Kolom:", self.column_combo)
        form.addRow("Rule / Mode:" if lang == "en" else "Aturan:", self.operator_combo)
        form.addRow("Value:" if lang == "en" else "Nilai:", self.value_edit)
        form.addRow("Save to:" if lang == "en" else "Simpan ke:", self.output_edit)

        self.preview_label = QLabel(self)
        self.preview_label.setObjectName("MutedText")
        self.preview_label.setWordWrap(True)

        buttons = QDialogButtonBox(
            QDialogButtonBox.StandardButton.Ok | QDialogButtonBox.StandardButton.Cancel,
            self,
        )
        buttons.accepted.connect(self.accept)
        buttons.rejected.connect(self.reject)

        layout.addLayout(form)
        layout.addWidget(self.preview_label)
        layout.addWidget(buttons)

        for widget in (self.action_combo, self.column_combo, self.operator_combo):
            widget.currentTextChanged.connect(self._update_preview)
        self.value_edit.textChanged.connect(self._update_preview)
        self.output_edit.textChanged.connect(self._update_preview)
        self._update_preview()

    def build_command_text(self) -> str:
        """Generate a valid Rowforge command from the selected visual controls."""
        action = self.action_combo.currentText()
        col = self.column_combo.currentText().strip() or "status"
        op = self.operator_combo.currentText().strip()
        val = self.value_edit.text().strip() or "active"
        out = self.output_edit.text().strip() or "result.xlsx"
        src = f'"{self._source_name}"'

        if self._lang == "id":
            if action == "Filter rows":
                clause = f'filter {col} {op} "{val}"'
            elif action == "Remove duplicates":
                clause = f"hapus duplikat berdasarkan {col}"
            elif action == "Clean & normalize":
                mode = "tanggal" if op == "date" else "trim"
                clause = f"rapikan {mode} {col}"
            elif action == "Sort rows":
                direction = "turun" if op == "desc" else "naik"
                clause = f"urutkan {col} {direction}"
            elif action == "Split by column":
                clause = f'pisah {src} per {col} simpan ke "{out}"'
                return clause
            else:
                clause = ""
            prefix = f"dari {src}"
            body = f"{prefix}, {clause}" if clause else prefix
            return f'{body} simpan ke "{out}"'

        if action == "Filter rows":
            clause = f'filter {col} {op} "{val}"'
        elif action == "Remove duplicates":
            clause = f"remove duplicates by {col}"
        elif action == "Clean & normalize":
            if op == "date":
                clause = f"clean normalize date {col}"
            else:
                clause = f"clean trim {col}"
        elif action == "Sort rows":
            direction = "desc" if op == "desc" else "asc"
            clause = f"sort by {col} {direction}"
        elif action == "Split by column":
            return f'split {src} by {col} save to "{out}"'
        else:
            clause = ""

        base = f"from {src}"
        body = f"{base} {clause}" if clause else base
        return f'{body} save to "{out}"'

    def _update_preview(self) -> None:
        self.preview_label.setText(self.build_command_text())
