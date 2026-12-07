"""Main PySide6 window tying together Rowforge views, shortcuts, workers, and Rust core."""

from __future__ import annotations

import json
import sys
import threading
from collections.abc import Callable
from pathlib import Path
from typing import Any

import rowforge_core
from PySide6.QtCore import Qt, QThreadPool, QTimer, QUrl
from PySide6.QtGui import QDesktopServices, QKeySequence, QShortcut
from PySide6.QtWidgets import (
    QApplication,
    QFileDialog,
    QHBoxLayout,
    QLabel,
    QMainWindow,
    QMessageBox,
    QPushButton,
    QStackedWidget,
    QVBoxLayout,
    QWidget,
)

from .command_box import StepBuilderDialog
from .i18n import tr, translate_friendly_error
from .theme import ResolvedTheme, apply_theme
from .views import (
    EmptyHomeView,
    HelpDialog,
    HistoryView,
    RecipesView,
    SaveRecipeDialog,
    SettingsView,
    WorkspaceView,
    parse_json_payload,
)
from .widgets import SecurityBadge, ToastBanner, confirm_dialog
from .workers import CoreTaskRunnable


class RowforgeMainWindow(QMainWindow):
    """Local-first PySide6 desktop window backed exclusively by `rowforge_core`."""

    def __init__(
        self,
        workspace_dir: Path | None = None,
        policy_path: Path | None = None,
        lang: str = "en",
        parent: QWidget | None = None,
    ) -> None:
        super().__init__(parent)
        self._lang = "id" if lang == "id" else "en"
        self._theme_mode: str = "light"
        self._resolved_theme: ResolvedTheme = "light"
        self._font_scale: int = 100

        base_dir = workspace_dir or (Path.home() / "RowforgeWorkspace")
        boot = parse_json_payload(rowforge_core.bootstrap_workspace(str(base_dir)))
        self.workspace_dir = Path(str(boot["workspace_dir"]))
        self.policy_path = Path(str(policy_path)) if policy_path else Path(str(boot["policy_path"]))
        self.audit_log_path = Path(str(boot["audit_log_path"]))

        self._policy_cfg: dict[str, Any] = parse_json_payload(
            rowforge_core.get_policy_config(str(self.policy_path))
        )
        self._active_input_path: str = ""
        self._confirmed_columns: dict[str, str] = {}
        self._last_preview_matched_rows: int = 0
        self._last_output_path: str | None = None
        self._task_seq = 0
        self._active_workers: dict[int, tuple[CoreTaskRunnable, threading.Event]] = {}
        self._pool = QThreadPool.globalInstance()

        self.setMinimumSize(1024, 640)
        self.setWindowTitle(tr(self._lang, "app_title"))

        central = QWidget(self)
        self.setCentralWidget(central)
        main_layout = QVBoxLayout(central)
        main_layout.setContentsMargins(0, 0, 0, 0)
        main_layout.setSpacing(0)

        # Persistent Top Bar
        self.top_bar = QWidget(central)
        self.top_bar.setObjectName("TopBar")
        top_layout = QHBoxLayout(self.top_bar)
        top_layout.setContentsMargins(14, 8, 14, 8)
        top_layout.setSpacing(8)

        brand = QLabel("Rowforge", self.top_bar)
        brand.setObjectName("SectionTitle")
        top_layout.addWidget(brand)

        self.nav_workspace_btn = QPushButton(tr(self._lang, "nav_workspace"), self.top_bar)
        self.nav_recipes_btn = QPushButton(tr(self._lang, "nav_recipes"), self.top_bar)
        self.nav_history_btn = QPushButton(tr(self._lang, "nav_history"), self.top_bar)
        self.nav_settings_btn = QPushButton(tr(self._lang, "nav_settings"), self.top_bar)
        self._nav_buttons = [
            self.nav_workspace_btn,
            self.nav_recipes_btn,
            self.nav_history_btn,
            self.nav_settings_btn,
        ]
        for idx, btn in enumerate(self._nav_buttons):
            btn.setObjectName("NavTab")
            btn.clicked.connect(lambda _c=False, i=idx: self.switch_tab(i))
            top_layout.addWidget(btn)

        top_layout.addStretch()
        self.toast = ToastBanner(self.top_bar)
        top_layout.addWidget(self.toast)
        self.offline_badge = SecurityBadge(tr(self._lang, "offline_badge"), self.top_bar)
        top_layout.addWidget(self.offline_badge)
        main_layout.addWidget(self.top_bar)

        # Views stack
        self.stack = QStackedWidget(central)
        self.home_view = EmptyHomeView(self._lang, self.stack)
        self.workspace_view = WorkspaceView(self._lang, self.stack)
        self.recipes_view = RecipesView(self._lang, self.stack)
        self.history_view = HistoryView(self._lang, self.stack)
        self.settings_view = SettingsView(self._lang, self.stack)

        self.stack.addWidget(self.home_view)  # 0
        self.stack.addWidget(self.workspace_view)  # 1
        self.stack.addWidget(self.recipes_view)  # 2
        self.stack.addWidget(self.history_view)  # 3
        self.stack.addWidget(self.settings_view)  # 4
        main_layout.addWidget(self.stack, 1)

        # Debounce timer for live preview
        self._preview_timer = QTimer(self)
        self._preview_timer.setSingleShot(True)
        self._preview_timer.setInterval(220)
        self._preview_timer.timeout.connect(self._trigger_live_preview)

        self._wire_signals()
        self._setup_shortcuts()
        self._apply_policy_to_ui()
        self.switch_tab(0)
        self._apply_current_theme()

    def _wire_signals(self) -> None:
        self.home_view.fileSelected.connect(self.open_input_file)
        self.home_view.sampleRequested.connect(self.load_sample_dataset)

        self.workspace_view.changeFileRequested.connect(self._choose_input_file)
        self.workspace_view.command_box.textChanged.connect(self._schedule_preview)
        self.workspace_view.command_box.executeRequested.connect(self.run_current_command)
        self.workspace_view.understand_card.columnConfirmed.connect(self._on_column_confirmed)
        self.workspace_view.addStepRequested.connect(self._open_step_builder)
        self.workspace_view.runRequested.connect(self.run_current_command)
        self.workspace_view.saveRecipeRequested.connect(self._open_save_recipe_dialog)
        self.workspace_view.cancelRequested.connect(self.cancel_active_tasks)
        self.workspace_view.openOutputFileRequested.connect(self._open_local_path)
        self.workspace_view.openOutputFolderRequested.connect(
            lambda p: self._open_local_path(str(Path(p).parent))
        )
        self.workspace_view.processAnotherRequested.connect(lambda: self.switch_tab(0))

        self.recipes_view.refreshRequested.connect(self.refresh_recipes)
        self.recipes_view.verifyRecipeRequested.connect(self._verify_single_recipe)
        self.recipes_view.runRecipeRequested.connect(self._run_saved_recipe)
        self.recipes_view.deleteRecipeRequested.connect(self._delete_saved_recipe)
        self.recipes_view.keygenRequested.connect(self._generate_recipe_keypair)

        self.history_view.verifyRequested.connect(self.refresh_history)

        self.settings_view.savePolicyRequested.connect(self._save_policy_updates)
        self.settings_view.appearanceChanged.connect(self._on_appearance_changed)

    def _setup_shortcuts(self) -> None:
        bindings: list[tuple[str, Callable[[], None]]] = [
            ("Ctrl+O", self._choose_input_file),
            ("Ctrl+Return", self.run_current_command),
            ("Ctrl+L", self._focus_command_box),
            ("Ctrl+S", self._open_save_recipe_dialog),
            ("Ctrl+Z", self.undo_last_run),
            ("Ctrl+H", lambda: self.switch_tab(3)),
            ("F1", self._show_help_dialog),
            ("Esc", self.cancel_active_tasks),
        ]
        self._shortcuts: list[QShortcut] = []
        for seq, handler in bindings:
            sc = QShortcut(QKeySequence(seq), self)
            sc.setContext(Qt.ShortcutContext.WindowShortcut)
            sc.activated.connect(handler)
            self._shortcuts.append(sc)

    def _apply_current_theme(self) -> None:
        app = QApplication.instance()
        if isinstance(app, QApplication):
            self._resolved_theme = apply_theme(app, self._theme_mode, self._font_scale)
            self.workspace_view.command_box.set_theme_mode(self._resolved_theme)

    def _apply_policy_to_ui(self) -> None:
        roles = dict(self._policy_cfg.get("roles", {}))
        role_name = str(roles.get("active_role", "operator")).capitalize()
        can_export = bool(roles.get("can_export", False))

        self.workspace_view.run_btn.setEnabled(can_export)
        if not can_export:
            self.workspace_view.run_btn.setToolTip(
                "Export disabled for viewer role"
                if self._lang == "en"
                else "Ekspor dinonaktifkan untuk peran viewer"
            )
        else:
            self.workspace_view.run_btn.setToolTip("")

        self.settings_view.load_policy_config(self._policy_cfg)
        self.statusBar().showMessage(
            f"Ready · Workspace: {self.workspace_dir} · Role: {role_name} · Safe Mode Active"
        )

    def switch_tab(self, index: int) -> None:
        """Switch top-level tab; tab 0 shows Workspace or EmptyHome based on loaded file."""
        nav_idx = 0
        if index in (0, 1):
            nav_idx = 0
            target = 1 if self._active_input_path else 0
            self.stack.setCurrentIndex(target)
        elif index == 2:
            nav_idx = 1
            self.stack.setCurrentIndex(2)
            self.refresh_recipes()
        elif index == 3:
            nav_idx = 2
            self.stack.setCurrentIndex(3)
            self.refresh_history()
        elif index == 4:
            nav_idx = 3
            self.stack.setCurrentIndex(4)
            self._apply_policy_to_ui()

        for i, btn in enumerate(self._nav_buttons):
            btn.setProperty("active", i == nav_idx)
            btn.style().unpolish(btn)
            btn.style().polish(btn)

    def _run_in_worker(
        self,
        fn: Callable[[], Any],
        on_success: Callable[[Any], None],
        on_error: Callable[[str], None] | None = None,
        show_progress: bool = False,
        on_cancel_cleanup: Callable[[Any], None] | None = None,
    ) -> int:
        self._task_seq += 1
        tid = self._task_seq
        cancel_ev = threading.Event()
        worker = CoreTaskRunnable(
            tid,
            fn,
            cancel_event=cancel_ev,
            on_cancel_cleanup=on_cancel_cleanup,
        )
        self._active_workers[tid] = (worker, cancel_ev)

        if show_progress:
            self.workspace_view.progress_panel.start()
            self.workspace_view.cancel_btn.setEnabled(True)

        def _cleanup() -> None:
            self._active_workers.pop(tid, None)
            if show_progress:
                self.workspace_view.progress_panel.finish()
                self.workspace_view.cancel_btn.setEnabled(False)

        def _done(_id: int, res: Any) -> None:
            _cleanup()
            on_success(res)

        def _err(_id: int, msg: str) -> None:
            _cleanup()
            if on_error is not None:
                on_error(msg)
            else:
                self.toast.show_message(translate_friendly_error(msg, self._lang))

        def _cancelled(_id: int) -> None:
            _cleanup()
            self.toast.show_message(tr(self._lang, "cancel"))

        worker.signals.finished.connect(_done)
        worker.signals.error.connect(_err)
        worker.signals.cancelled.connect(_cancelled)
        self._pool.start(worker)
        return tid

    def cancel_active_tasks(self) -> None:
        """Signal active background workers to cancel cleanly."""
        for _worker, cancel_ev in list(self._active_workers.values()):
            cancel_ev.set()
        self.workspace_view.progress_panel.finish()
        self.workspace_view.cancel_btn.setEnabled(False)

    def _choose_input_file(self) -> None:
        selected, _ = QFileDialog.getOpenFileName(
            self,
            tr(self._lang, "choose_file"),
            str(self.workspace_dir / "input"),
            "Datasets (*.xlsx *.csv *.tsv *.parquet);;All Files (*)",
        )
        if selected:
            self.open_input_file(selected)

    def open_input_file(self, path_str: str) -> None:
        """Inspect a selected dataset via `rowforge_core`, prompting to stage external files."""
        ext = Path(path_str).suffix.lower()
        if ext in {".xlsm", ".xlsb", ".xls"}:
            QMessageBox.warning(
                self,
                "Blocked",
                translate_friendly_error(f"Macro file blocked: {path_str}", self._lang),
            )
            return

        def _inspect() -> dict[str, Any]:
            raw = rowforge_core.inspect_data_file(str(self.policy_path), path_str)
            return dict(parse_json_payload(raw))

        def _on_ok(report: dict[str, Any]) -> None:
            self._finish_loading_source(path_str, report)

        def _on_err(msg: str) -> None:
            if "outside configured input_dirs" in msg.lower():
                if confirm_dialog(
                    self,
                    tr(self._lang, "choose_file"),
                    tr(self._lang, "copy_outside_prompt"),
                ):
                    self._stage_and_inspect(path_str)
                return
            QMessageBox.warning(
                self,
                "Rowforge",
                translate_friendly_error(msg, self._lang),
            )

        self._run_in_worker(_inspect, _on_ok, on_error=_on_err)

    def _stage_and_inspect(self, source_path: str) -> None:
        def _work() -> tuple[str, dict[str, Any]]:
            staged = parse_json_payload(
                rowforge_core.stage_input_file(str(self.policy_path), source_path)
            )
            canon = str(staged["path"])
            report = parse_json_payload(
                rowforge_core.inspect_data_file(str(self.policy_path), canon)
            )
            return canon, dict(report)

        self._run_in_worker(
            _work,
            lambda pair: self._finish_loading_source(pair[0], pair[1]),
        )

    def load_sample_dataset(self) -> None:
        """Provision synthetic messy CSV locally via `rowforge_core` and open workspace."""

        def _work() -> tuple[str, dict[str, Any]]:
            created = parse_json_payload(
                rowforge_core.create_sample_dataset(str(self.policy_path), 500)
            )
            sample_path = str(created["path"])
            report = parse_json_payload(
                rowforge_core.inspect_data_file(str(self.policy_path), sample_path)
            )
            return sample_path, dict(report)

        self._run_in_worker(
            _work,
            lambda pair: self._finish_loading_source(pair[0], pair[1]),
        )

    def _finish_loading_source(self, resolved_path: str, report: dict[str, Any]) -> None:
        self._active_input_path = resolved_path
        self._confirmed_columns = {}
        name = Path(resolved_path).name
        mask_cols = [str(c) for c in self._policy_cfg.get("export", {}).get("mask_columns", [])]
        self.workspace_view.populate_source_report(name, report, mask_cols)
        self.workspace_view.result_card.setVisible(False)
        self.workspace_view.understand_card.set_idle()
        self.switch_tab(1)
        self._focus_command_box()

    def _focus_command_box(self) -> None:
        if self._active_input_path:
            self.switch_tab(1)
            self.workspace_view.command_box.setFocus()

    def _schedule_preview(self) -> None:
        text = self.workspace_view.command_box.toPlainText().strip()
        if not text:
            self._preview_timer.stop()
            self.workspace_view.understand_card.set_idle()
            return
        self._preview_timer.start()

    def _trigger_live_preview(self) -> None:
        cmd = self.workspace_view.command_box.toPlainText().strip()
        if not cmd:
            return
        confirmed_json = json.dumps(self._confirmed_columns) if self._confirmed_columns else None

        def _preview() -> dict[str, Any]:
            raw = rowforge_core.preview_command_file(
                str(self.policy_path),
                cmd,
                lang=self._lang,
                confirmed_json=confirmed_json,
            )
            return dict(parse_json_payload(raw))

        def _on_ok(payload: dict[str, Any]) -> None:
            if payload.get("status") == "needs_confirmation":
                self.workspace_view.understand_card.set_ambiguous(
                    str(payload.get("typed", "")),
                    [str(c) for c in payload.get("candidates", [])],
                    str(payload.get("message", "")),
                )
                return

            prev = dict(payload.get("preview", {}))
            matched = int(prev.get("matched_rows", 0))
            total_in = int(prev.get("input_rows", 0))
            self._last_preview_matched_rows = matched
            self.workspace_view.understand_card.set_valid(str(prev.get("explanation", "")))
            self.workspace_view.preview_title_label.setText(
                f"{tr(self._lang, 'preview_heading')} · "
                f"{matched:,} matching rows out of {total_in:,}"
            )
            headers = [str(h) for h in prev.get("headers", [])]
            rows = [[str(cell) for cell in r] for r in prev.get("preview_rows", [])]
            mask_cols = {
                str(c).lower()
                for c in (
                    prev.get("masked_columns")
                    or self._policy_cfg.get("export", {}).get("mask_columns", [])
                )
            }
            self.workspace_view.preview_table.set_preview(headers, rows, mask_cols)

        def _on_err(msg: str) -> None:
            self.workspace_view.understand_card.set_error(translate_friendly_error(msg, self._lang))

        self._run_in_worker(_preview, _on_ok, on_error=_on_err)

    def _on_column_confirmed(self, typed: str, actual: str) -> None:
        self._confirmed_columns[typed] = actual
        self._trigger_live_preview()

    def _open_step_builder(self) -> None:
        cols: list[str] = []
        for idx in range(self.workspace_view.column_list.count()):
            item = self.workspace_view.column_list.item(idx)
            if item is not None:
                val = item.data(0x0100)
                if val:
                    cols.append(str(val))
        src_name = Path(self._active_input_path).name if self._active_input_path else "data.csv"
        dlg = StepBuilderDialog(cols, src_name, self._lang, self)
        if dlg.exec_() == int(HelpDialog.DialogCode.Accepted):
            self.workspace_view.command_box.setPlainText(dlg.build_command_text())

    def run_current_command(self) -> None:
        """Execute active CommandBox pipeline asynchronously with policy threshold checks."""
        if not self._policy_cfg.get("roles", {}).get("can_export", False):
            self.toast.show_message(translate_friendly_error("permission denied", self._lang))
            return
        cmd = self.workspace_view.command_box.toPlainText().strip()
        if not cmd:
            return

        threshold = int(
            self._policy_cfg.get("export", {}).get("require_confirmation_over_rows", 100000)
        )
        confirm_large = False
        if self._last_preview_matched_rows > threshold:
            if not confirm_dialog(
                self,
                tr(self._lang, "run"),
                (
                    f"{tr(self._lang, 'large_export_prompt')} "
                    f"({self._last_preview_matched_rows:,} rows)"
                ),
            ):
                return
            confirm_large = True

        self.workspace_view.command_box.push_history(cmd)
        confirmed_json = json.dumps(self._confirmed_columns) if self._confirmed_columns else None

        def _exec() -> dict[str, Any]:
            raw = rowforge_core.execute_command_file(
                str(self.policy_path),
                cmd,
                lang=self._lang,
                confirmed_json=confirmed_json,
                audit_log_path=str(self.audit_log_path),
                confirm_large_export=confirm_large,
            )
            return dict(parse_json_payload(raw))

        def _on_cancel_cleanup(payload: Any) -> None:
            if isinstance(payload, dict) and payload.get("status") == "ok":
                for p in payload.get("result", {}).get("output_paths", []):
                    try:
                        rowforge_core.remove_output_file(str(self.policy_path), str(p))
                    except ValueError:
                        pass

        def _on_ok(payload: dict[str, Any]) -> None:
            if payload.get("status") == "needs_confirmation":
                self.workspace_view.understand_card.set_ambiguous(
                    str(payload.get("typed", "")),
                    [str(c) for c in payload.get("candidates", [])],
                    str(payload.get("message", "")),
                )
                return
            res = dict(payload.get("result", {}))
            outputs = [str(p) for p in res.get("output_paths", []) if p]
            if not outputs and res.get("output_path"):
                outputs = [str(res["output_path"])]
            self._last_output_path = outputs[0] if outputs else None
            self.workspace_view.result_card.show_result(res, self._lang)
            self.toast.show_message(f"Wrote {res.get('output_rows', 0):,} rows.")

        def _on_err(msg: str) -> None:
            if "exceeds confirmation threshold" in msg.lower():
                if confirm_dialog(self, tr(self._lang, "run"), msg):
                    self._last_preview_matched_rows = threshold + 1
                    self.run_current_command()
                    return
            friendly = translate_friendly_error(msg, self._lang)
            self.workspace_view.understand_card.set_error(friendly)
            self.toast.show_message(friendly)

        self._run_in_worker(
            _exec,
            _on_ok,
            on_error=_on_err,
            show_progress=True,
            on_cancel_cleanup=_on_cancel_cleanup,
        )

    def undo_last_run(self) -> None:
        """Delete last unconsumed output file cleanly via Rust `PathGuard`."""
        if not self._last_output_path:
            self.toast.show_message(tr(self._lang, "undo_none"))
            return
        target = self._last_output_path
        try:
            removed = rowforge_core.remove_output_file(str(self.policy_path), target)
        except ValueError as exc:
            self.toast.show_message(translate_friendly_error(str(exc), self._lang))
            return
        self._last_output_path = None
        self.workspace_view.result_card.setVisible(False)
        self.toast.show_message(
            tr(self._lang, "undo_ok") if removed else tr(self._lang, "undo_none")
        )

    def _open_save_recipe_dialog(self) -> None:
        cmd = self.workspace_view.command_box.toPlainText().strip()
        if not cmd:
            return
        dlg = SaveRecipeDialog(self._lang, self)
        if dlg.exec_() != int(SaveRecipeDialog.DialogCode.Accepted):
            return
        name = dlg.name_edit.text().strip() or "workflow"
        filename = dlg.filename_edit.text().strip() or f"{name}.rfr"
        key = dlg.signing_key_edit.text().strip() or None

        try:
            rowforge_core.save_recipe_file(
                str(self.policy_path),
                cmd,
                name,
                filename,
                lang=self._lang,
                signing_key=key,
            )
            self.toast.show_message(f"Saved recipe {filename}")
        except ValueError as exc:
            QMessageBox.warning(self, "Save Recipe", translate_friendly_error(str(exc), self._lang))

    def refresh_recipes(self) -> None:
        key = self.recipes_view.verify_key_edit.text().strip() or None

        def _load() -> list[dict[str, Any]]:
            raw = rowforge_core.list_recipe_files(str(self.policy_path), verify_key=key)
            return list(parse_json_payload(raw))

        self._run_in_worker(_load, self.recipes_view.set_recipes)

    def _verify_single_recipe(self, recipe_path: str) -> None:
        key = self.recipes_view.verify_key_edit.text().strip() or None
        try:
            raw = rowforge_core.verify_recipe_file(
                str(self.policy_path), recipe_path, verify_key=key
            )
            summary = parse_json_payload(raw)
            self.toast.show_message(f"✅ {summary['name']} verified ({summary['algorithm']})")
        except ValueError as exc:
            QMessageBox.warning(self, "Verify Recipe", str(exc))
        self.refresh_recipes()

    def _run_saved_recipe(self, recipe_path: str) -> None:
        key = self.recipes_view.verify_key_edit.text().strip() or None

        def _exec() -> dict[str, Any]:
            raw = rowforge_core.execute_recipe_file(
                str(self.policy_path),
                recipe_path,
                verify_key=key,
                audit_log_path=str(self.audit_log_path),
            )
            return dict(parse_json_payload(raw))

        def _ok(payload: dict[str, Any]) -> None:
            res = dict(payload.get("result", {}))
            self.toast.show_message(f"✅ Recipe finished ({res.get('output_rows', 0):,} rows)")

        self._run_in_worker(_exec, _ok)

    def _delete_saved_recipe(self, recipe_path: str) -> None:
        if not confirm_dialog(self, tr(self._lang, "recipe_delete"), f"Delete {recipe_path}?"):
            return
        try:
            rowforge_core.delete_recipe_file(str(self.policy_path), recipe_path)
            self.refresh_recipes()
        except ValueError as exc:
            QMessageBox.warning(self, "Delete Recipe", str(exc))

    def _generate_recipe_keypair(self, algo: str) -> None:
        raw = rowforge_core.generate_recipe_keypair(algo)
        kp = parse_json_payload(raw)
        if kp.get("public_key"):
            self.recipes_view.verify_key_edit.setText(str(kp["public_key"]))
        QMessageBox.information(
            self,
            "Recipe Keypair",
            (
                f"Algorithm: {kp['algorithm']}\n\n"
                f"Public key: {kp.get('public_key')}\nSecret key: {kp['secret_key']}"
            ),
        )

    def refresh_history(self) -> None:
        def _load() -> dict[str, Any]:
            raw = rowforge_core.read_audit_entries(str(self.audit_log_path), limit=200)
            return dict(parse_json_payload(raw))

        self._run_in_worker(_load, self.history_view.set_snapshot)

    def _save_policy_updates(self, updates: dict[str, Any]) -> None:
        try:
            raw = rowforge_core.save_policy_config(str(self.policy_path), json.dumps(updates))
            self._policy_cfg = parse_json_payload(raw)
            self._apply_policy_to_ui()
            self.toast.show_message("Security policy saved.")
        except ValueError as exc:
            QMessageBox.warning(self, "Policy", translate_friendly_error(str(exc), self._lang))

    def _on_appearance_changed(self, theme_mode: str, font_scale: int, lang: str) -> None:
        self._theme_mode = theme_mode
        self._font_scale = font_scale
        self._lang = "id" if lang == "id" else "en"
        self._apply_current_theme()
        self._apply_language_to_views()

    def _apply_language_to_views(self) -> None:
        self.setWindowTitle(tr(self._lang, "app_title"))
        self.nav_workspace_btn.setText(tr(self._lang, "nav_workspace"))
        self.nav_recipes_btn.setText(tr(self._lang, "nav_recipes"))
        self.nav_history_btn.setText(tr(self._lang, "nav_history"))
        self.nav_settings_btn.setText(tr(self._lang, "nav_settings"))
        self.offline_badge.setText(tr(self._lang, "offline_badge"))
        self.home_view.set_lang(self._lang)
        self.workspace_view.set_lang(self._lang)
        self.recipes_view.set_lang(self._lang)
        self.history_view.set_lang(self._lang)
        self.settings_view.set_lang(self._lang)

    def _show_help_dialog(self) -> None:
        dlg = HelpDialog(self._lang, self)
        dlg.exec_()

    def _open_local_path(self, target: str) -> None:
        if target:
            QDesktopServices.openUrl(QUrl.fromLocalFile(target))


def launch_gui(
    workspace_dir: Path | None = None,
    policy_path: Path | None = None,
    lang: str = "en",
) -> int:
    """Create Qt application instance and launch the Rowforge desktop window."""
    existing = QApplication.instance()
    app = existing if isinstance(existing, QApplication) else QApplication(sys.argv)
    window = RowforgeMainWindow(workspace_dir=workspace_dir, policy_path=policy_path, lang=lang)
    window.show()
    return int(app.exec_())
