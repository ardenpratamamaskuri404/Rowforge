"""Automated Stage 6 PySide6 + pytest-qt tests covering workspace, safety UX, and themes."""

from __future__ import annotations

import json
from pathlib import Path
from typing import Any

import pytest
import rowforge_core
from PySide6.QtCore import Qt
from PySide6.QtWidgets import QMessageBox, QPushButton
from rowforge.gui.main_window import RowforgeMainWindow
from rowforge.gui.theme import generate_qss


def test_qss_themes_and_font_scaling() -> None:
    light_qss = generate_qss("light", font_scale=100)
    dark_qss = generate_qss("dark", font_scale=130)
    assert "#F8FAFC" in light_qss
    assert "#0F1419" in dark_qss
    assert "font-size: 14px;" in light_qss
    assert "font-size: 18px;" in dark_qss


def test_workspace_sample_preview_run_undo_and_history(
    qtbot: Any,
    tmp_path: Path,
) -> None:
    ws_dir = tmp_path / "ws"
    window = RowforgeMainWindow(workspace_dir=ws_dir, lang="en")
    qtbot.addWidget(window)
    window.show()

    # Empty home state active initially
    assert window.stack.currentIndex() == 0
    assert "Offline" in window.offline_badge.text()

    # Click Try Sample Messy Dataset -> populates left panel & masked preview table
    qtbot.mouseClick(window.home_view.sample_btn, Qt.MouseButton.LeftButton)
    qtbot.waitUntil(lambda: window.stack.currentIndex() == 1, timeout=5000)
    assert "sample_staff_messy.csv" in window.workspace_view.file_name_label.text()
    model = window.workspace_view.preview_table.table_model
    assert 1 <= model.rowCount() <= 20

    # Verify masked column header has lock icon & masked sample cell
    headers = [
        str(model.headerData(c, Qt.Orientation.Horizontal)) for c in range(model.columnCount())
    ]
    assert any("nik 🔒" == h for h in headers)
    nik_col = headers.index("nik 🔒")
    nik_val = str(model.data(model.index(0, nik_col)))
    assert nik_val.endswith("****")

    # Enter command -> debounce triggers live preview -> UnderstandCard turns valid
    cmd = 'from "sample_staff_messy.csv" where city = "Jakarta" save to "jakarta.csv"'
    window.workspace_view.command_box.setPlainText(cmd)
    qtbot.waitUntil(
        lambda: window.workspace_view.understand_card.property("state") == "valid",
        timeout=5000,
    )
    assert "Jakarta" in window.workspace_view.understand_card.body_label.text()

    # Execute command asynchronously via worker thread
    qtbot.mouseClick(window.workspace_view.run_btn, Qt.MouseButton.LeftButton)
    out_file = ws_dir / "output" / "jakarta.csv"
    qtbot.waitUntil(out_file.exists, timeout=5000)
    qtbot.waitUntil(window.workspace_view.result_card.isVisible, timeout=5000)

    # Command history recall via Up arrow after clearing box
    window.workspace_view.command_box.clear()
    qtbot.keyClick(window.workspace_view.command_box, Qt.Key.Key_Up)
    assert window.workspace_view.command_box.toPlainText() == cmd

    # Switch to History tab -> hash chain verified & entry listed
    window.switch_tab(3)
    qtbot.waitUntil(lambda: window.history_view.table.rowCount() >= 1, timeout=5000)
    assert not window.history_view.tamper_banner.isVisible()

    # Simulate audit log tampering -> History view displays red alert banner
    audit_path = ws_dir / "audit.log"
    original_line = audit_path.read_text(encoding="utf-8")
    tampered = original_line.replace("jakarta.csv", "tampered.csv")
    assert tampered != original_line
    audit_path.write_text(tampered, encoding="utf-8")
    qtbot.mouseClick(window.history_view.verify_btn, Qt.MouseButton.LeftButton)
    qtbot.waitUntil(window.history_view.tamper_banner.isVisible, timeout=5000)

    # Ctrl+Z / undo deletes unconsumed output cleanly
    window.undo_last_run()
    assert not out_file.exists()


def test_ambiguity_resolution_recipes_and_rbac_settings(
    qtbot: Any,
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    ws_dir = tmp_path / "admin_ws"
    boot = json.loads(rowforge_core.bootstrap_workspace(str(ws_dir)))
    policy_path = Path(boot["policy_path"])
    # Make active role admin for testing Settings + Recipes + Ambiguity
    raw_policy = policy_path.read_text(encoding="utf-8")
    policy_path.write_text(
        raw_policy.replace('active_role = "operator"', 'active_role = "admin"'),
        encoding="utf-8",
    )

    csv_path = Path(boot["input_dir"]) / "ambig.csv"
    csv_path.write_text(
        "first_name,first name,city\nAni,Ani Sari,Jakarta\nBudi,Budi Santoso,Bandung\n",
        encoding="utf-8",
    )

    window = RowforgeMainWindow(workspace_dir=ws_dir, policy_path=policy_path, lang="en")
    qtbot.addWidget(window)
    window.show()

    # Load file into workspace
    window.open_input_file(str(csv_path))
    qtbot.waitUntil(lambda: window.stack.currentIndex() == 1, timeout=5000)

    # Ambiguous normalized column `FIRST_NAME` triggers inline candidate confirmation buttons
    window.workspace_view.command_box.setPlainText(
        'from "ambig.csv" where FIRST_NAME = "Ani" save to "ani.csv"'
    )
    qtbot.waitUntil(
        lambda: window.workspace_view.understand_card.property("state") == "ambiguous",
        timeout=5000,
    )
    cand_buttons = window.workspace_view.understand_card.candidates_container.findChildren(
        QPushButton
    )
    assert len(cand_buttons) >= 2
    first_btn = next(b for b in cand_buttons if b.text() == "first_name")
    qtbot.mouseClick(first_btn, Qt.MouseButton.LeftButton)
    qtbot.waitUntil(
        lambda: window.workspace_view.understand_card.property("state") == "valid",
        timeout=5000,
    )

    # Signed recipe save + verify + run via RecipesView
    kp = json.loads(rowforge_core.generate_recipe_keypair("ed25519"))
    recipe_cmd = 'from "ambig.csv" where city = "Jakarta" save to "r_out.csv"'
    rowforge_core.save_recipe_file(
        str(policy_path),
        recipe_cmd,
        "jakarta_filter",
        "jakarta_filter.rfr",
        lang="en",
        signing_key=kp["secret_key"],
    )
    window.recipes_view.verify_key_edit.setText(kp["public_key"])
    window.switch_tab(2)
    qtbot.waitUntil(
        lambda: len(window.recipes_view.cards_container.findChildren(QPushButton)) >= 3,
        timeout=5000,
    )
    run_recipe_btn = next(
        b
        for b in window.recipes_view.cards_container.findChildren(QPushButton)
        if b.text() == "Run Recipe"
    )
    qtbot.mouseClick(run_recipe_btn, Qt.MouseButton.LeftButton)
    qtbot.waitUntil(lambda: (ws_dir / "output" / "r_out.csv").exists(), timeout=5000)

    # Settings view admin edit + theme/language switch
    window.switch_tab(4)
    assert window.settings_view.save_btn.isEnabled()
    window.settings_view.mask_cols_edit.setText("nik, phone, email, secret_note")
    qtbot.mouseClick(window.settings_view.save_btn, Qt.MouseButton.LeftButton)
    cfg_after = json.loads(rowforge_core.get_policy_config(str(policy_path)))
    assert "secret_note" in cfg_after["export"]["mask_columns"]

    # Appearance switch to dark + ID updates localized tabs cleanly
    window.settings_view.theme_combo.setCurrentText("dark")
    window.settings_view.lang_combo.setCurrentText("id")
    assert window.nav_workspace_btn.text() == "Ruang Kerja"
    assert window.nav_history_btn.text() == "Riwayat"

    # Macro-enabled extension prompt blocked cleanly without crash
    warn_calls: list[str] = []
    monkeypatch.setattr(
        QMessageBox,
        "warning",
        lambda *_args: warn_calls.append("warned") or QMessageBox.StandardButton.Ok,
    )
    window.open_input_file(str(ws_dir / "input" / "macro.xlsm"))
    assert warn_calls == ["warned"]


def test_viewer_role_disables_export_and_settings(qtbot: Any, tmp_path: Path) -> None:
    ws_dir = tmp_path / "viewer_ws"
    boot = json.loads(rowforge_core.bootstrap_workspace(str(ws_dir)))
    policy_path = Path(boot["policy_path"])
    policy_path.write_text(
        policy_path.read_text(encoding="utf-8").replace(
            'active_role = "operator"', 'active_role = "viewer"'
        ),
        encoding="utf-8",
    )

    window = RowforgeMainWindow(workspace_dir=ws_dir, policy_path=policy_path, lang="en")
    qtbot.addWidget(window)
    assert not window.workspace_view.run_btn.isEnabled()
    assert "viewer" in window.workspace_view.run_btn.toolTip().lower()
    assert not window.settings_view.save_btn.isEnabled()
