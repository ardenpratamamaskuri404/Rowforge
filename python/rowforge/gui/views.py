"""Primary screens and secondary views for Rowforge Desktop GUI."""

from __future__ import annotations

import json
from typing import Any

from PySide6.QtCore import Qt, Signal
from PySide6.QtGui import QDragEnterEvent, QDropEvent
from PySide6.QtWidgets import (
    QCheckBox,
    QComboBox,
    QDialog,
    QDialogButtonBox,
    QFileDialog,
    QFormLayout,
    QFrame,
    QGroupBox,
    QHBoxLayout,
    QHeaderView,
    QLabel,
    QLineEdit,
    QListWidget,
    QListWidgetItem,
    QPushButton,
    QScrollArea,
    QSpinBox,
    QSplitter,
    QTableWidget,
    QTableWidgetItem,
    QTextBrowser,
    QVBoxLayout,
    QWidget,
)

from .command_box import CommandBox
from .i18n import HELP_DICTIONARY_HTML, suggest_example_commands, tr
from .widgets import (
    PreviewTable,
    ProgressPanel,
    QualityBadge,
    ResultSummaryCard,
    SecurityBadge,
    UnderstandCard,
)


class EmptyHomeView(QWidget):
    """Empty home onboarding screen with drag-and-drop, file chooser, and synthetic sample."""

    fileSelected = Signal(str)
    sampleRequested = Signal()

    def __init__(self, lang: str = "en", parent: QWidget | None = None) -> None:
        super().__init__(parent)
        self._lang = lang
        self.setAcceptDrops(True)

        outer = QVBoxLayout(self)
        outer.setContentsMargins(32, 32, 32, 32)
        outer.addStretch()

        self.drop_zone = QFrame(self)
        self.drop_zone.setObjectName("DropZone")
        self.drop_zone.setProperty("dragActive", False)
        dz_layout = QVBoxLayout(self.drop_zone)
        dz_layout.setContentsMargins(32, 36, 32, 36)
        dz_layout.setSpacing(14)
        dz_layout.setAlignment(Qt.AlignmentFlag.AlignCenter)

        self.title_label = QLabel(tr(lang, "drop_title"), self.drop_zone)
        self.title_label.setObjectName("HeroTitle")
        self.title_label.setAlignment(Qt.AlignmentFlag.AlignCenter)

        self.subtitle_label = QLabel(tr(lang, "drop_subtitle"), self.drop_zone)
        self.subtitle_label.setObjectName("MutedText")
        self.subtitle_label.setAlignment(Qt.AlignmentFlag.AlignCenter)

        btn_row = QHBoxLayout()
        btn_row.setSpacing(12)
        btn_row.setAlignment(Qt.AlignmentFlag.AlignCenter)

        self.choose_btn = QPushButton(tr(lang, "choose_file"), self.drop_zone)
        self.choose_btn.setObjectName("PrimaryButton")
        self.choose_btn.clicked.connect(self._browse_file)

        self.sample_btn = QPushButton(tr(lang, "try_sample"), self.drop_zone)
        self.sample_btn.clicked.connect(self.sampleRequested.emit)

        btn_row.addWidget(self.choose_btn)
        btn_row.addWidget(self.sample_btn)

        self.offline_note = SecurityBadge(tr(lang, "offline_banner"), self.drop_zone)
        self.offline_note.setAlignment(Qt.AlignmentFlag.AlignCenter)

        dz_layout.addWidget(self.title_label)
        dz_layout.addWidget(self.subtitle_label)
        dz_layout.addLayout(btn_row)
        dz_layout.addWidget(self.offline_note, alignment=Qt.AlignmentFlag.AlignCenter)

        outer.addWidget(self.drop_zone)
        outer.addStretch()

    def set_lang(self, lang: str) -> None:
        self._lang = lang
        self.title_label.setText(tr(lang, "drop_title"))
        self.subtitle_label.setText(tr(lang, "drop_subtitle"))
        self.choose_btn.setText(tr(lang, "choose_file"))
        self.sample_btn.setText(tr(lang, "try_sample"))
        self.offline_note.setText(tr(lang, "offline_banner"))

    def _browse_file(self) -> None:
        selected, _ = QFileDialog.getOpenFileName(
            self,
            tr(self._lang, "choose_file"),
            "",
            "Datasets (*.xlsx *.csv *.tsv *.parquet);;All Files (*)",
        )
        if selected:
            self.fileSelected.emit(selected)

    def dragEnterEvent(self, event: QDragEnterEvent) -> None:
        if event.mimeData().hasUrls():
            event.acceptProposedAction()
            self.drop_zone.setProperty("dragActive", True)
            self.drop_zone.style().unpolish(self.drop_zone)
            self.drop_zone.style().polish(self.drop_zone)
        else:
            event.ignore()

    def dragLeaveEvent(self, event: object) -> None:
        self.drop_zone.setProperty("dragActive", False)
        self.drop_zone.style().unpolish(self.drop_zone)
        self.drop_zone.style().polish(self.drop_zone)

    def dropEvent(self, event: QDropEvent) -> None:
        self.drop_zone.setProperty("dragActive", False)
        self.drop_zone.style().unpolish(self.drop_zone)
        self.drop_zone.style().polish(self.drop_zone)
        urls = event.mimeData().urls()
        if urls:
            local = urls[0].toLocalFile()
            if local:
                self.fileSelected.emit(local)


class WorkspaceView(QWidget):
    """Split-pane main workspace: left source/quality/columns + right command/preview/actions."""

    changeFileRequested = Signal()
    addStepRequested = Signal()
    runRequested = Signal()
    saveRecipeRequested = Signal()
    cancelRequested = Signal()
    openOutputFileRequested = Signal(str)
    openOutputFolderRequested = Signal(str)
    processAnotherRequested = Signal()

    def __init__(self, lang: str = "en", parent: QWidget | None = None) -> None:
        super().__init__(parent)
        self._lang = lang
        self._masked_columns: set[str] = set()
        self._source_name: str = ""
        self._total_rows: int = 0

        root = QVBoxLayout(self)
        root.setContentsMargins(12, 12, 12, 12)
        root.setSpacing(10)

        self.splitter = QSplitter(Qt.Orientation.Horizontal, self)

        # Left Data & Quality panel
        self.left_panel = QFrame(self.splitter)
        self.left_panel.setObjectName("LeftPanel")
        self.left_panel.setMinimumWidth(250)
        self.left_panel.setMaximumWidth(360)
        left_layout = QVBoxLayout(self.left_panel)
        left_layout.setContentsMargins(12, 12, 12, 12)
        left_layout.setSpacing(8)

        src_hdr = QHBoxLayout()
        self.source_heading = QLabel(tr(lang, "data_source"), self.left_panel)
        self.source_heading.setObjectName("MutedText")
        self.change_file_btn = QPushButton(tr(lang, "open_another"), self.left_panel)
        self.change_file_btn.clicked.connect(self.changeFileRequested.emit)
        src_hdr.addWidget(self.source_heading)
        src_hdr.addStretch()
        src_hdr.addWidget(self.change_file_btn)
        left_layout.addLayout(src_hdr)

        self.file_name_label = QLabel("—", self.left_panel)
        self.file_name_label.setObjectName("SectionTitle")
        self.file_name_label.setWordWrap(True)
        self.file_stats_label = QLabel("", self.left_panel)
        self.file_stats_label.setObjectName("MutedText")
        left_layout.addWidget(self.file_name_label)
        left_layout.addWidget(self.file_stats_label)

        self.quality_heading = QLabel(tr(lang, "quality_heading"), self.left_panel)
        self.quality_heading.setObjectName("MutedText")
        self.quality_badge = QualityBadge("—", self.left_panel)
        self.quality_warnings_label = QLabel("", self.left_panel)
        self.quality_warnings_label.setObjectName("MutedText")
        self.quality_warnings_label.setWordWrap(True)
        left_layout.addWidget(self.quality_heading)
        left_layout.addWidget(self.quality_badge)
        left_layout.addWidget(self.quality_warnings_label)

        self.columns_heading = QLabel(tr(lang, "columns_heading"), self.left_panel)
        self.columns_heading.setObjectName("MutedText")
        self.column_list = QListWidget(self.left_panel)
        self.column_list.setAccessibleName("Dataset Columns List")
        self.column_list.itemClicked.connect(self._on_column_clicked)
        left_layout.addWidget(self.columns_heading)
        left_layout.addWidget(self.column_list, 1)

        # Right Command / Understand / Preview / Result panel
        right_widget = QWidget(self.splitter)
        right_layout = QVBoxLayout(right_widget)
        right_layout.setContentsMargins(12, 0, 0, 0)
        right_layout.setSpacing(10)

        cmd_header = QHBoxLayout()
        self.cmd_label = QLabel(tr(lang, "enter_command"), right_widget)
        self.cmd_label.setObjectName("SectionTitle")
        self.add_step_btn = QPushButton(tr(lang, "add_step"), right_widget)
        self.add_step_btn.clicked.connect(self.addStepRequested.emit)
        cmd_header.addWidget(self.cmd_label)
        cmd_header.addStretch()
        cmd_header.addWidget(self.add_step_btn)
        right_layout.addLayout(cmd_header)

        self.command_box = CommandBox(right_widget)
        right_layout.addWidget(self.command_box)

        chips_row = QHBoxLayout()
        self.examples_label = QLabel(tr(lang, "examples_label"), right_widget)
        self.examples_label.setObjectName("MutedText")
        chips_row.addWidget(self.examples_label)
        self.chips_layout = QHBoxLayout()
        self.chips_layout.setSpacing(6)
        chips_row.addLayout(self.chips_layout)
        chips_row.addStretch()
        right_layout.addLayout(chips_row)

        self.understand_card = UnderstandCard(lang, right_widget)
        right_layout.addWidget(self.understand_card)

        self.preview_title_label = QLabel(tr(lang, "preview_heading"), right_widget)
        self.preview_title_label.setObjectName("MutedText")
        right_layout.addWidget(self.preview_title_label)

        self.preview_table = PreviewTable(right_widget)
        right_layout.addWidget(self.preview_table, 1)

        self.preview_cap_label = QLabel(tr(lang, "preview_rows_cap"), right_widget)
        self.preview_cap_label.setObjectName("MutedText")
        right_layout.addWidget(self.preview_cap_label)

        self.progress_panel = ProgressPanel(lang, right_widget)
        self.progress_panel.cancelRequested.connect(self.cancelRequested.emit)
        right_layout.addWidget(self.progress_panel)

        self.result_card = ResultSummaryCard(lang, right_widget)
        self.result_card.openFileRequested.connect(self.openOutputFileRequested.emit)
        self.result_card.openFolderRequested.connect(self.openOutputFolderRequested.emit)
        self.result_card.saveRecipeRequested.connect(self.saveRecipeRequested.emit)
        self.result_card.processAnotherRequested.connect(self.processAnotherRequested.emit)
        right_layout.addWidget(self.result_card)

        action_bar = QHBoxLayout()
        action_bar.addStretch()
        self.cancel_btn = QPushButton(tr(lang, "cancel"), right_widget)
        self.cancel_btn.setEnabled(False)
        self.cancel_btn.clicked.connect(self.cancelRequested.emit)
        self.save_recipe_btn = QPushButton(tr(lang, "save_recipe"), right_widget)
        self.save_recipe_btn.clicked.connect(self.saveRecipeRequested.emit)
        self.run_btn = QPushButton(tr(lang, "run"), right_widget)
        self.run_btn.setObjectName("PrimaryButton")
        self.run_btn.clicked.connect(self.runRequested.emit)
        action_bar.addWidget(self.cancel_btn)
        action_bar.addWidget(self.save_recipe_btn)
        action_bar.addWidget(self.run_btn)
        right_layout.addLayout(action_bar)

        self.splitter.setSizes([280, 740])
        root.addWidget(self.splitter)

    def set_lang(self, lang: str) -> None:
        self._lang = lang
        self.source_heading.setText(tr(lang, "data_source"))
        self.change_file_btn.setText(tr(lang, "open_another"))
        self.quality_heading.setText(tr(lang, "quality_heading"))
        self.columns_heading.setText(tr(lang, "columns_heading"))
        self.cmd_label.setText(tr(lang, "enter_command"))
        self.add_step_btn.setText(tr(lang, "add_step"))
        self.examples_label.setText(tr(lang, "examples_label"))
        self.preview_cap_label.setText(tr(lang, "preview_rows_cap"))
        self.cancel_btn.setText(tr(lang, "cancel"))
        self.save_recipe_btn.setText(tr(lang, "save_recipe"))
        self.run_btn.setText(tr(lang, "run"))
        self.understand_card.set_lang(lang)

    def populate_source_report(
        self,
        source_name: str,
        report: dict[str, Any],
        mask_columns: list[str],
    ) -> None:
        """Populate left panel, dynamic example chips, and initial 20-row masked preview."""
        self._source_name = source_name
        self._masked_columns = {c.strip().lower() for c in mask_columns if c.strip()}
        quality = dict(report.get("quality", {}))
        self._total_rows = int(quality.get("row_count", 0))
        col_count = int(quality.get("column_count", 0))
        dupes = int(quality.get("duplicate_row_count", 0))
        columns: list[dict[str, Any]] = list(quality.get("columns", []))
        null_total = sum(int(c.get("null_count", 0)) for c in columns)

        self.file_name_label.setText(f"📄 {source_name}")
        self.file_stats_label.setText(f"{self._total_rows:,} rows · {col_count} columns")
        self.quality_badge.setText(f"⚠ {null_total:,} nulls · {dupes:,} duplicates")
        warnings = [str(w) for w in quality.get("warnings", [])]
        self.quality_warnings_label.setText("\n".join(f"• {w}" for w in warnings[:4]))

        self.column_list.clear()
        col_names: list[str] = []
        for col in columns:
            name = str(col.get("name", ""))
            col_names.append(name)
            dtype = str(col.get("inferred_type", ""))
            badge = " 🔒" if name.lower() in self._masked_columns else ""
            item = QListWidgetItem(f"{name}{badge}  ({dtype})")
            item.setData(Qt.ItemDataRole.UserRole, name)
            self.column_list.addItem(item)

        self.command_box.set_columns(col_names)
        self._rebuild_example_chips(source_name, columns)

        # Render initial 20-row masked preview from inspect report
        raw_preview: list[list[str]] = list(report.get("preview_rows", []))
        if col_names:
            masked_rows = self._mask_rows_for_display(col_names, raw_preview)
            self.preview_title_label.setText(
                f"{tr(self._lang, 'preview_heading')} · {self._total_rows:,} rows"
            )
            self.preview_table.set_preview(col_names, masked_rows, self._masked_columns)

    def _mask_rows_for_display(
        self,
        headers: list[str],
        rows: list[list[str]],
    ) -> list[list[str]]:
        masked_indices = {i for i, h in enumerate(headers) if h.lower() in self._masked_columns}
        out: list[list[str]] = []
        for row in rows[:20]:
            rendered = []
            for idx, val in enumerate(row):
                s = str(val)
                if idx in masked_indices and s:
                    prefix = s[:4] if len(s) > 4 else s[:1]
                    rendered.append(f"{prefix}****")
                else:
                    rendered.append(s)
            out.append(rendered)
        return out

    def _rebuild_example_chips(self, source_name: str, columns: list[dict[str, Any]]) -> None:
        while self.chips_layout.count():
            item = self.chips_layout.takeAt(0)
            w = item.widget() if item is not None else None
            if w is not None:
                w.deleteLater()

        for label, cmd in suggest_example_commands(source_name, columns, self._lang):
            chip = QPushButton(label, self)
            chip.setObjectName("ChipButton")
            chip.clicked.connect(lambda _checked=False, c=cmd: self.command_box.setPlainText(c))
            self.chips_layout.addWidget(chip)

    def _on_column_clicked(self, item: QListWidgetItem) -> None:
        col_name = item.data(Qt.ItemDataRole.UserRole)
        if col_name:
            self.command_box.insert_text_at_cursor(str(col_name))


class RecipesView(QWidget):
    """Saved `.rfr` signed recipes manager."""

    refreshRequested = Signal()
    verifyRecipeRequested = Signal(str)
    runRecipeRequested = Signal(str)
    deleteRecipeRequested = Signal(str)
    keygenRequested = Signal(str)

    def __init__(self, lang: str = "en", parent: QWidget | None = None) -> None:
        super().__init__(parent)
        self._lang = lang

        layout = QVBoxLayout(self)
        layout.setContentsMargins(16, 16, 16, 16)
        layout.setSpacing(12)

        top = QHBoxLayout()
        self.heading = QLabel(tr(lang, "recipes_heading"), self)
        self.heading.setObjectName("SectionTitle")
        self.keygen_btn = QPushButton(tr(lang, "recipes_keygen"), self)
        self.keygen_btn.clicked.connect(lambda: self.keygenRequested.emit("ed25519"))
        self.refresh_btn = QPushButton(tr(lang, "recipes_refresh"), self)
        self.refresh_btn.clicked.connect(self.refreshRequested.emit)
        top.addWidget(self.heading)
        top.addStretch()
        top.addWidget(self.keygen_btn)
        top.addWidget(self.refresh_btn)
        layout.addLayout(top)

        key_row = QHBoxLayout()
        self.key_label = QLabel(tr(lang, "recipes_verify_key"), self)
        self.verify_key_edit = QLineEdit(self)
        self.verify_key_edit.setPlaceholderText("hex key or path to .pub / .key")
        key_row.addWidget(self.key_label)
        key_row.addWidget(self.verify_key_edit, 1)
        layout.addLayout(key_row)

        self.scroll_area = QScrollArea(self)
        self.scroll_area.setWidgetResizable(True)
        self.cards_container = QWidget(self.scroll_area)
        self.cards_layout = QVBoxLayout(self.cards_container)
        self.cards_layout.setSpacing(10)
        self.cards_layout.addStretch()
        self.scroll_area.setWidget(self.cards_container)
        layout.addWidget(self.scroll_area, 1)

    def set_lang(self, lang: str) -> None:
        self._lang = lang
        self.heading.setText(tr(lang, "recipes_heading"))
        self.keygen_btn.setText(tr(lang, "recipes_keygen"))
        self.refresh_btn.setText(tr(lang, "recipes_refresh"))
        self.key_label.setText(tr(lang, "recipes_verify_key"))

    def set_recipes(self, cards: list[dict[str, Any]]) -> None:
        """Render `.rfr` recipe cards cleanly from `rowforge_core.list_recipe_files`."""
        while self.cards_layout.count():
            item = self.cards_layout.takeAt(0)
            w = item.widget() if item is not None else None
            if w is not None:
                w.deleteLater()

        if not cards:
            empty = QLabel("No saved .rfr recipes found in workspace recipe_dir.", self)
            empty.setObjectName("MutedText")
            self.cards_layout.addWidget(empty)
            self.cards_layout.addStretch()
            return

        for rec in cards:
            card = QFrame(self.cards_container)
            card.setObjectName("Card")
            c_layout = QVBoxLayout(card)
            c_layout.setContentsMargins(12, 10, 12, 10)
            c_layout.setSpacing(6)

            hdr = QHBoxLayout()
            title = QLabel(f"📜 {rec.get('name', 'recipe')} ({rec.get('algorithm', '')})", card)
            title.setObjectName("SectionTitle")
            verified = bool(rec.get("verified", False))
            badge = QLabel("✅ Verified" if verified else "⛔ Invalid / Key Needed", card)
            badge.setObjectName("SuccessBadge" if verified else "QualityBadge")
            hdr.addWidget(title)
            hdr.addStretch()
            hdr.addWidget(badge)
            c_layout.addLayout(hdr)

            summary_text = str(rec.get("explanation") or rec.get("error") or "")
            summary = QLabel(summary_text, card)
            summary.setWordWrap(True)
            c_layout.addWidget(summary)

            path_str = str(rec.get("recipe_path", ""))
            btn_row = QHBoxLayout()
            verify_btn = QPushButton(tr(self._lang, "recipe_verify"), card)
            run_btn = QPushButton(tr(self._lang, "recipe_run"), card)
            run_btn.setObjectName("PrimaryButton")
            del_btn = QPushButton(tr(self._lang, "recipe_delete"), card)
            del_btn.setObjectName("DangerButton")

            verify_btn.clicked.connect(
                lambda _c=False, p=path_str: self.verifyRecipeRequested.emit(p)
            )
            run_btn.clicked.connect(lambda _c=False, p=path_str: self.runRecipeRequested.emit(p))
            del_btn.clicked.connect(lambda _c=False, p=path_str: self.deleteRecipeRequested.emit(p))

            btn_row.addWidget(verify_btn)
            btn_row.addWidget(run_btn)
            btn_row.addWidget(del_btn)
            btn_row.addStretch()
            c_layout.addLayout(btn_row)
            self.cards_layout.addWidget(card)

        self.cards_layout.addStretch()


class HistoryView(QWidget):
    """Human-readable audit log table + hash-chain integrity verifier."""

    verifyRequested = Signal()

    def __init__(self, lang: str = "en", parent: QWidget | None = None) -> None:
        super().__init__(parent)
        self._lang = lang

        layout = QVBoxLayout(self)
        layout.setContentsMargins(16, 16, 16, 16)
        layout.setSpacing(10)

        hdr = QHBoxLayout()
        self.heading = QLabel(tr(lang, "history_heading"), self)
        self.heading.setObjectName("SectionTitle")
        self.status_badge = QLabel(tr(lang, "integrity_ok"), self)
        self.status_badge.setObjectName("SuccessBadge")
        self.verify_btn = QPushButton(tr(lang, "verify_integrity"), self)
        self.verify_btn.clicked.connect(self.verifyRequested.emit)
        hdr.addWidget(self.heading)
        hdr.addStretch()
        hdr.addWidget(self.status_badge)
        hdr.addWidget(self.verify_btn)
        layout.addLayout(hdr)

        self.tamper_banner = QFrame(self)
        self.tamper_banner.setObjectName("BannerAlert")
        tb_layout = QHBoxLayout(self.tamper_banner)
        self.tamper_label = QLabel(tr(lang, "integrity_bad"), self.tamper_banner)
        tb_layout.addWidget(self.tamper_label)
        self.tamper_banner.setVisible(False)
        layout.addWidget(self.tamper_banner)

        self.table = QTableWidget(0, 7, self)
        self.table.setHorizontalHeaderLabels(
            [
                "#",
                "Timestamp (UTC)",
                "Role",
                "Redacted Command",
                "Inputs",
                "Rows (In→Out)",
                "Output",
            ]
        )
        self.table.horizontalHeader().setSectionResizeMode(QHeaderView.ResizeMode.Interactive)
        self.table.horizontalHeader().setStretchLastSection(True)
        self.table.setEditTriggers(QTableWidget.EditTrigger.NoEditTriggers)
        layout.addWidget(self.table, 1)

    def set_lang(self, lang: str) -> None:
        self._lang = lang
        self.heading.setText(tr(lang, "history_heading"))
        self.verify_btn.setText(tr(lang, "verify_integrity"))

    def set_snapshot(self, snapshot: dict[str, Any]) -> None:
        """Render audit log records and integrity status from `read_audit_entries`."""
        valid = bool(snapshot.get("valid", True))
        count = int(snapshot.get("entry_count", 0))
        err = snapshot.get("error")

        self.tamper_banner.setVisible(not valid)
        if valid:
            self.status_badge.setText(f"{tr(self._lang, 'integrity_ok')} ({count})")
            self.status_badge.setObjectName("SuccessBadge")
        else:
            self.status_badge.setText(tr(self._lang, "integrity_bad"))
            self.status_badge.setObjectName("QualityBadge")
            self.tamper_label.setText(f"{tr(self._lang, 'integrity_bad')} — {err or ''}")
        self.status_badge.style().unpolish(self.status_badge)
        self.status_badge.style().polish(self.status_badge)

        entries: list[dict[str, Any]] = list(snapshot.get("entries", []))
        entries.reverse()
        self.table.setRowCount(len(entries))
        for r_idx, record in enumerate(entries):
            payload = dict(record.get("payload", {}))
            cells = [
                str(payload.get("seq", "")),
                str(payload.get("timestamp_utc", "")),
                str(payload.get("role", "")),
                str(payload.get("command_redacted", "")),
                ", ".join(str(x) for x in payload.get("input_files", [])),
                f"{payload.get('row_count_in', 0)} → {payload.get('row_count_out', 0)}",
                str(payload.get("output_file", "")),
            ]
            for c_idx, val in enumerate(cells):
                self.table.setItem(r_idx, c_idx, QTableWidgetItem(val))


class SettingsView(QWidget):
    """Workspace, RBAC Security Settings, and Appearance view."""

    savePolicyRequested = Signal(dict)
    appearanceChanged = Signal(str, int, str)

    def __init__(self, lang: str = "en", parent: QWidget | None = None) -> None:
        super().__init__(parent)
        self._lang = lang

        layout = QVBoxLayout(self)
        layout.setContentsMargins(16, 16, 16, 16)
        layout.setSpacing(12)

        self.heading = QLabel(tr(lang, "settings_heading"), self)
        self.heading.setObjectName("SectionTitle")
        layout.addWidget(self.heading)

        # Appearance group (always editable locally)
        appear_box = QGroupBox("Appearance & Language", self)
        appear_form = QFormLayout(appear_box)
        self.theme_combo = QComboBox(appear_box)
        self.theme_combo.addItems(["light", "dark", "system"])
        self.font_scale_spin = QSpinBox(appear_box)
        self.font_scale_spin.setRange(100, 150)
        self.font_scale_spin.setSingleStep(10)
        self.font_scale_spin.setSuffix("%")
        self.lang_combo = QComboBox(appear_box)
        self.lang_combo.addItems(["en", "id"])
        appear_form.addRow("Theme:", self.theme_combo)
        appear_form.addRow("Font scale:", self.font_scale_spin)
        appear_form.addRow("Command & UI language:", self.lang_combo)
        layout.addWidget(appear_box)

        for w in (self.theme_combo, self.lang_combo):
            w.currentTextChanged.connect(lambda _v: self._emit_appearance())
        self.font_scale_spin.valueChanged.connect(lambda _v: self._emit_appearance())

        # Security & Workspace policy group (admin only)
        self.policy_box = QGroupBox("Security & Workspace Policy (policy.toml)", self)
        p_form = QFormLayout(self.policy_box)

        self.role_banner = QLabel(tr(lang, "admin_only_note"), self.policy_box)
        self.role_banner.setObjectName("QualityBadge")
        p_form.addRow(self.role_banner)

        self.input_dirs_edit = QLineEdit(self.policy_box)
        self.output_dir_edit = QLineEdit(self.policy_box)
        self.recipe_dir_edit = QLineEdit(self.policy_box)
        self.mask_cols_edit = QLineEdit(self.policy_box)
        self.confirm_rows_spin = QSpinBox(self.policy_box)
        self.confirm_rows_spin.setRange(1, 5_000_000)
        self.watermark_chk = QCheckBox(
            "Write hidden tracking watermark into XLSX outputs", self.policy_box
        )
        self.full_export_chk = QCheckBox(
            "Allow full unmasked exports (Admin only)", self.policy_box
        )
        self.enc_enabled_chk = QCheckBox(
            "Enable age encryption on exported outputs", self.policy_box
        )
        self.enc_key_edit = QLineEdit(self.policy_box)
        self.recipe_sig_chk = QCheckBox("Require signed .rfr recipes", self.policy_box)

        p_form.addRow("Input folder(s):", self.input_dirs_edit)
        p_form.addRow("Output folder:", self.output_dir_edit)
        p_form.addRow("Recipe folder:", self.recipe_dir_edit)
        p_form.addRow("Sensitive mask columns:", self.mask_cols_edit)
        p_form.addRow("Confirm export over rows:", self.confirm_rows_spin)
        p_form.addRow("", self.watermark_chk)
        p_form.addRow("", self.full_export_chk)
        p_form.addRow("", self.enc_enabled_chk)
        p_form.addRow("Age recipient key file:", self.enc_key_edit)
        p_form.addRow("", self.recipe_sig_chk)
        layout.addWidget(self.policy_box)

        btn_row = QHBoxLayout()
        btn_row.addStretch()
        self.save_btn = QPushButton(tr(lang, "save_settings"), self)
        self.save_btn.setObjectName("PrimaryButton")
        self.save_btn.clicked.connect(self._on_save_clicked)
        btn_row.addWidget(self.save_btn)
        layout.addLayout(btn_row)
        layout.addStretch()

    def set_lang(self, lang: str) -> None:
        self._lang = lang
        self.heading.setText(tr(lang, "settings_heading"))
        self.save_btn.setText(tr(lang, "save_settings"))
        self.role_banner.setText(tr(lang, "admin_only_note"))

    def load_policy_config(self, cfg: dict[str, Any]) -> None:
        """Populate security controls cleanly from `rowforge_core.get_policy_config`."""
        ws = dict(cfg.get("workspace", {}))
        roles = dict(cfg.get("roles", {}))
        exp = dict(cfg.get("export", {}))
        enc = dict(cfg.get("encryption", {}))
        rec = dict(cfg.get("recipes", {}))

        self.input_dirs_edit.setText(", ".join(str(p) for p in ws.get("input_dirs", [])))
        self.output_dir_edit.setText(str(ws.get("output_dir", "")))
        self.recipe_dir_edit.setText(str(ws.get("recipe_dir", "")))
        self.mask_cols_edit.setText(", ".join(str(c) for c in exp.get("mask_columns", [])))
        self.confirm_rows_spin.setValue(int(exp.get("require_confirmation_over_rows", 100000)))
        self.watermark_chk.setChecked(bool(exp.get("watermark", True)))
        self.full_export_chk.setChecked(bool(exp.get("allow_full_export", False)))
        self.enc_enabled_chk.setChecked(bool(enc.get("enabled", False)))
        self.enc_key_edit.setText(str(enc.get("recipient_key_file", "")))
        self.recipe_sig_chk.setChecked(bool(rec.get("require_signature", True)))

        can_edit = bool(roles.get("can_modify_policy", False)) and not bool(
            roles.get("require_policy_signature", False)
        )
        for widget in (
            self.input_dirs_edit,
            self.output_dir_edit,
            self.recipe_dir_edit,
            self.mask_cols_edit,
            self.confirm_rows_spin,
            self.watermark_chk,
            self.full_export_chk,
            self.enc_enabled_chk,
            self.enc_key_edit,
            self.recipe_sig_chk,
            self.save_btn,
        ):
            widget.setEnabled(can_edit)
        self.role_banner.setVisible(not can_edit)

    def _emit_appearance(self) -> None:
        self.appearanceChanged.emit(
            self.theme_combo.currentText(),
            self.font_scale_spin.value(),
            self.lang_combo.currentText(),
        )

    def _on_save_clicked(self) -> None:
        input_dirs = [p.strip() for p in self.input_dirs_edit.text().split(",") if p.strip()]
        mask_cols = [c.strip() for c in self.mask_cols_edit.text().split(",") if c.strip()]
        updates = {
            "input_dirs": input_dirs,
            "output_dir": self.output_dir_edit.text().strip(),
            "recipe_dir": self.recipe_dir_edit.text().strip(),
            "mask_columns": mask_cols,
            "allow_full_export": self.full_export_chk.isChecked(),
            "require_confirmation_over_rows": self.confirm_rows_spin.value(),
            "watermark": self.watermark_chk.isChecked(),
            "encryption_enabled": self.enc_enabled_chk.isChecked(),
            "recipient_key_file": self.enc_key_edit.text().strip(),
            "require_recipe_signature": self.recipe_sig_chk.isChecked(),
        }
        self.savePolicyRequested.emit(updates)


class SaveRecipeDialog(QDialog):
    """Modal prompt to save the current command into a signed `.rfr` recipe file."""

    def __init__(self, lang: str = "en", parent: QWidget | None = None) -> None:
        super().__init__(parent)
        self.setWindowTitle(tr(lang, "save_recipe"))
        self.setMinimumWidth(400)
        layout = QVBoxLayout(self)
        form = QFormLayout()

        self.name_edit = QLineEdit(self)
        self.name_edit.setPlaceholderText("monthly_clean_staff")
        self.filename_edit = QLineEdit(self)
        self.filename_edit.setPlaceholderText("monthly_clean_staff.rfr")
        self.signing_key_edit = QLineEdit(self)
        self.signing_key_edit.setPlaceholderText("Ed25519 / HMAC hex or file (optional)")

        form.addRow("Recipe name:", self.name_edit)
        form.addRow("File name (.rfr):", self.filename_edit)
        form.addRow("Signing key:", self.signing_key_edit)
        layout.addLayout(form)

        buttons = QDialogButtonBox(
            QDialogButtonBox.StandardButton.Ok | QDialogButtonBox.StandardButton.Cancel,
            self,
        )
        buttons.accepted.connect(self.accept)
        buttons.rejected.connect(self.reject)
        layout.addWidget(buttons)

        self.name_edit.textChanged.connect(
            lambda txt: self.filename_edit.setText(
                f"{txt.strip().replace(' ', '_')}.rfr" if txt.strip() else ""
            )
        )


class HelpDialog(QDialog):
    """F1 Help & Bilingual Command Dictionary modal."""

    def __init__(self, lang: str = "en", parent: QWidget | None = None) -> None:
        super().__init__(parent)
        self.setWindowTitle(tr(lang, "help_title"))
        self.resize(620, 460)
        layout = QVBoxLayout(self)
        browser = QTextBrowser(self)
        browser.setHtml(HELP_DICTIONARY_HTML.get(lang, HELP_DICTIONARY_HTML["en"]))
        layout.addWidget(browser)
        btn = QPushButton("OK", self)
        btn.clicked.connect(self.accept)
        layout.addWidget(btn, alignment=Qt.AlignmentFlag.AlignRight)


def parse_json_payload(raw: str) -> Any:
    """Typed helper wrapping `json.loads` cleanly for strict mypy."""
    return json.loads(raw)
