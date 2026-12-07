"""Design tokens loader and QSS theme generator for Rowforge Desktop GUI."""

from __future__ import annotations

import json
from pathlib import Path
from typing import Any, Literal

from PySide6.QtCore import Qt
from PySide6.QtGui import QFont, QGuiApplication
from PySide6.QtWidgets import QApplication

ThemeMode = Literal["light", "dark", "system"]
ResolvedTheme = Literal["light", "dark"]

_TOKENS_PATH = Path(__file__).with_name("tokens.json")


def load_tokens() -> dict[str, Any]:
    """Load design tokens cleanly from packaged `tokens.json`."""
    raw = _TOKENS_PATH.read_text(encoding="utf-8")
    data: dict[str, Any] = json.loads(raw)
    return data


def resolve_theme_mode(mode: str, app: QGuiApplication | None = None) -> ResolvedTheme:
    """Resolve `light`, `dark`, or `system` into a concrete palette key."""
    normalized = mode.strip().lower()
    if normalized == "dark":
        return "dark"
    if normalized == "light":
        return "light"
    target = app or QGuiApplication.instance()
    if isinstance(target, QGuiApplication):
        try:
            if target.styleHints().colorScheme() == Qt.ColorScheme.Dark:
                return "dark"
        except AttributeError:
            pass
    return "light"


def get_palette(mode: ResolvedTheme) -> dict[str, str]:
    """Return concrete hex color dictionary for the given resolved theme."""
    tokens = load_tokens()
    colors: dict[str, dict[str, str]] = tokens["colors"]
    return dict(colors[mode])


def _scaled_px(base_px: int, font_scale: int) -> int:
    clamped = max(100, min(150, font_scale))
    return max(10, round(base_px * clamped / 100))


def generate_qss(mode: ResolvedTheme, font_scale: int = 100) -> str:
    """Compile QSS stylesheet deterministically from `tokens.json`."""
    tokens = load_tokens()
    c = tokens["colors"][mode]
    scale = tokens["typography"]["scale"]
    radius = tokens["radius"]

    caption_px = _scaled_px(int(scale["caption"]), font_scale)
    body_px = _scaled_px(int(scale["body"]), font_scale)
    cmd_px = _scaled_px(int(scale["command"]), font_scale)
    section_px = _scaled_px(int(scale["section"]), font_scale)
    hero_px = _scaled_px(int(scale["hero"]), font_scale)

    ui_fonts = ", ".join(f'"{f}"' for f in tokens["typography"]["ui_font"])
    mono_fonts = ", ".join(f'"{f}"' for f in tokens["typography"]["mono_font"])

    card_r = int(radius["card"])
    btn_r = int(radius["button"])

    return f"""
QWidget {{
    background-color: {c["bg"]};
    color: {c["text"]};
    font-family: {ui_fonts};
    font-size: {body_px}px;
}}

QMainWindow, QDialog {{
    background-color: {c["bg"]};
}}

QFrame#TopBar {{
    background-color: {c["surface"]};
    border-bottom: 1px solid {c["border"]};
}}

QStatusBar {{
    background-color: {c["surface"]};
    border-top: 1px solid {c["border"]};
    color: {c["text-muted"]};
    font-size: {caption_px}px;
    padding: 4px 12px;
}}

QFrame#Card, QFrame#LeftPanel, QFrame#DropZone {{
    background-color: {c["surface"]};
    border: 1px solid {c["border"]};
    border-radius: {card_r}px;
}}

QFrame#DropZone[dragActive="true"] {{
    border: 2px dashed {c["primary"]};
    background-color: {c["surface_alt"]};
}}

QFrame#UnderstandCard {{
    background-color: {c["surface"]};
    border: 1px solid {c["border"]};
    border-left: 4px solid {c["border"]};
    border-radius: {card_r}px;
}}

QFrame#UnderstandCard[state="valid"] {{
    border-left: 4px solid {c["success"]};
    background-color: {c["surface"]};
}}

QFrame#UnderstandCard[state="ambiguous"] {{
    border-left: 4px solid {c["warning"]};
    background-color: {c["warning_bg"]};
}}

QFrame#UnderstandCard[state="error"] {{
    border-left: 4px solid {c["danger"]};
    background-color: {c["danger_bg"]};
}}

QFrame#BannerAlert {{
    background-color: {c["danger_bg"]};
    border: 1px solid {c["danger"]};
    border-radius: {card_r}px;
    padding: 8px 12px;
}}

QLabel#SectionTitle {{
    font-size: {section_px}px;
    font-weight: 700;
    background-color: transparent;
}}

QLabel#HeroTitle {{
    font-size: {hero_px}px;
    font-weight: 700;
    background-color: transparent;
}}

QLabel#MutedText {{
    color: {c["text-muted"]};
    font-size: {caption_px}px;
    background-color: transparent;
}}

QLabel#SecurityBadge {{
    background-color: {c["secure_bg"]};
    color: {c["secure"]};
    border: 1px solid {c["secure"]};
    border-radius: {btn_r}px;
    padding: 4px 10px;
    font-size: {caption_px}px;
    font-weight: 600;
}}

QLabel#SuccessBadge {{
    background-color: {c["success_bg"]};
    color: {c["success"]};
    border: 1px solid {c["success"]};
    border-radius: {btn_r}px;
    padding: 4px 10px;
    font-size: {caption_px}px;
    font-weight: 600;
}}

QLabel#QualityBadge {{
    background-color: {c["warning_bg"]};
    color: {c["warning"]};
    border: 1px solid {c["warning"]};
    border-radius: {btn_r}px;
    padding: 4px 8px;
    font-size: {caption_px}px;
    font-weight: 600;
}}

QLabel#ToastBanner {{
    background-color: {c["surface_alt"]};
    border: 1px solid {c["border"]};
    border-left: 4px solid {c["primary"]};
    border-radius: {btn_r}px;
    padding: 6px 12px;
    font-size: {caption_px}px;
}}

QPushButton {{
    background-color: {c["surface"]};
    color: {c["text"]};
    border: 1px solid {c["border"]};
    border-radius: {btn_r}px;
    padding: 6px 14px;
    min-height: 32px;
    font-weight: 500;
}}

QPushButton:hover {{
    background-color: {c["surface_alt"]};
    border-color: {c["primary"]};
}}

QPushButton:focus {{
    border: 2px solid {c["info"]};
}}

QPushButton:disabled {{
    color: {c["text-muted"]};
    background-color: {c["surface_alt"]};
    border-color: {c["border"]};
}}

QPushButton#NavTab {{
    background-color: transparent;
    border: none;
    border-bottom: 2px solid transparent;
    border-radius: 0px;
    padding: 6px 14px;
    font-weight: 600;
}}

QPushButton#NavTab[active="true"] {{
    color: {c["primary"]};
    border-bottom: 2px solid {c["primary"]};
}}

QPushButton#PrimaryButton {{
    background-color: {c["primary"]};
    color: {c["primary_text"]};
    border: 1px solid {c["primary"]};
    font-weight: 700;
}}

QPushButton#PrimaryButton:hover {{
    background-color: {c["primary_hover"]};
}}

QPushButton#PrimaryButton:disabled {{
    background-color: {c["surface_alt"]};
    color: {c["text-muted"]};
    border-color: {c["border"]};
}}

QPushButton#DangerButton {{
    background-color: {c["danger_bg"]};
    color: {c["danger"]};
    border: 1px solid {c["danger"]};
    font-weight: 600;
}}

QPushButton#ChipButton {{
    background-color: {c["surface_alt"]};
    color: {c["text"]};
    border: 1px solid {c["border"]};
    border-radius: 14px;
    padding: 4px 12px;
    min-height: 32px;
    font-size: {caption_px}px;
}}

QPushButton#ChipButton:hover {{
    border-color: {c["primary"]};
}}

QPlainTextEdit#CommandBox {{
    background-color: {c["surface"]};
    color: {c["text"]};
    border: 1px solid {c["border"]};
    border-radius: {card_r}px;
    padding: 8px 10px;
    font-family: {mono_fonts};
    font-size: {cmd_px}px;
}}

QPlainTextEdit#CommandBox:focus {{
    border: 2px solid {c["primary"]};
}}

QLineEdit, QSpinBox, QComboBox {{
    background-color: {c["surface"]};
    color: {c["text"]};
    border: 1px solid {c["border"]};
    border-radius: {btn_r}px;
    padding: 4px 8px;
    min-height: 32px;
}}

QLineEdit:focus, QSpinBox:focus, QComboBox:focus {{
    border: 2px solid {c["primary"]};
}}

QTableView, QListWidget {{
    background-color: {c["surface"]};
    alternate-background-color: {c["surface_alt"]};
    border: 1px solid {c["border"]};
    border-radius: {card_r}px;
    gridline-color: {c["border"]};
    selection-background-color: {c["surface_alt"]};
    selection-color: {c["text"]};
}}

QHeaderView::section {{
    background-color: {c["surface_alt"]};
    color: {c["text"]};
    border: none;
    border-right: 1px solid {c["border"]};
    border-bottom: 1px solid {c["border"]};
    padding: 6px 8px;
    font-weight: 600;
}}

QProgressBar {{
    background-color: {c["surface_alt"]};
    border: 1px solid {c["border"]};
    border-radius: {btn_r}px;
    min-height: 18px;
    text-align: center;
}}

QProgressBar::chunk {{
    background-color: {c["primary"]};
    border-radius: {btn_r}px;
}}
"""


def apply_theme(app: QApplication, mode: str, font_scale: int = 100) -> ResolvedTheme:
    """Resolve theme mode, apply QSS stylesheet, and set scaled base font."""
    resolved = resolve_theme_mode(mode, app)
    qss = generate_qss(resolved, font_scale=font_scale)
    tokens = load_tokens()
    base_px = _scaled_px(int(tokens["typography"]["scale"]["body"]), font_scale)
    font = QFont(tokens["typography"]["ui_font"][0])
    font.setPixelSize(base_px)
    app.setFont(font)
    app.setStyleSheet(qss)
    return resolved
