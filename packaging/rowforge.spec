# -*- mode: python ; coding: utf-8 -*-
"""Cross-platform PyInstaller specification for Rowforge CLI + PySide6 Desktop GUI."""

from pathlib import Path

from PyInstaller.utils.hooks import collect_dynamic_libs, collect_submodules

ROOT = Path(SPECPATH).resolve().parent

datas = [
    (str(ROOT / "python" / "rowforge" / "gui" / "tokens.json"), "rowforge/gui"),
    (str(ROOT / "policy.example.toml"), "."),
    (str(ROOT / "LICENSE"), "."),
    (str(ROOT / "NOTICE"), "."),
]
binaries = collect_dynamic_libs("rowforge_core")
hiddenimports = [
    *collect_submodules("rowforge"),
    *collect_submodules("rowforge_core"),
]

a = Analysis(
    [str(ROOT / "packaging" / "launcher.py")],
    pathex=[str(ROOT / "python")],
    binaries=binaries,
    datas=datas,
    hiddenimports=hiddenimports,
    hookspath=[],
    hooksconfig={},
    runtime_hooks=[],
    excludes=[],
    noarchive=False,
)
pyz = PYZ(a.pure)

exe = EXE(
    pyz,
    a.scripts,
    a.binaries,
    a.datas,
    [],
    name="rowforge",
    debug=False,
    bootloader_ignore_signals=False,
    strip=False,
    upx=False,
    console=False,
    disable_windowed_traceback=False,
    argv_emulation=False,
    target_arch=None,
)
