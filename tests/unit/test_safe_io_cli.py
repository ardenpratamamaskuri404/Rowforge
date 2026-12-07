"""Stage 1 end-to-end tests for safe I/O, formula sanitization, ZIP bomb, and macro rejection."""

from __future__ import annotations

import zipfile
from pathlib import Path

from rowforge.cli import app
from typer.testing import CliRunner

runner = CliRunner()


def _create_workspace(tmp_path: Path) -> tuple[Path, Path, Path]:
    in_dir = tmp_path / "data"
    out_dir = tmp_path / "output"
    recipes_dir = tmp_path / "recipes"
    in_dir.mkdir()
    out_dir.mkdir()
    recipes_dir.mkdir()

    example = Path(__file__).resolve().parents[2] / "policy.example.toml"
    text = example.read_text(encoding="utf-8")
    text = text.replace("./data", in_dir.as_posix())
    text = text.replace("./output", out_dir.as_posix())
    text = text.replace("./recipes", recipes_dir.as_posix())

    policy_file = tmp_path / "policy.toml"
    policy_file.write_text(text, encoding="utf-8")
    return policy_file, in_dir, out_dir


def test_cli_inspect_and_convert_csv_to_xlsx_with_audit(tmp_path: Path) -> None:
    policy_file, in_dir, out_dir = _create_workspace(tmp_path)
    src_csv = in_dir / "staff.csv"
    src_csv.write_text(
        'name,note,amount\nAlice,"=HYPERLINK(""http://evil.local"")",100\nBob,+cmd|calc,200\n',
        encoding="utf-8",
    )

    inspect_res = runner.invoke(app, ["inspect", str(src_csv), "--policy", str(policy_file)])
    assert inspect_res.exit_code == 0
    assert "Rows: 2" in inspect_res.stdout
    assert "formula-like" in inspect_res.stdout

    out_xlsx = out_dir / "clean.xlsx"
    audit_log = tmp_path / "audit.log"
    conv_res = runner.invoke(
        app,
        [
            "convert",
            str(src_csv),
            str(out_xlsx),
            "--policy",
            str(policy_file),
            "--audit-log",
            str(audit_log),
        ],
    )
    assert conv_res.exit_code == 0
    assert "2 formula cells sanitized" in conv_res.stdout
    assert out_xlsx.exists()

    verify_res = runner.invoke(app, ["audit", "verify", str(audit_log)])
    assert verify_res.exit_code == 0
    assert "Verified 1 entries." in verify_res.stdout


def test_cli_blocks_xlsm_zip_bomb_and_traversal(tmp_path: Path) -> None:
    policy_file, in_dir, out_dir = _create_workspace(tmp_path)

    # 1. Macro extension rejected
    xlsm = in_dir / "bad.xlsm"
    xlsm.write_bytes(b"macro")
    res_macro = runner.invoke(app, ["inspect", str(xlsm), "--policy", str(policy_file)])
    assert res_macro.exit_code == 1
    assert "blocked for security" in res_macro.stdout

    # 2. ZIP bomb rejected
    bomb = in_dir / "bomb.xlsx"
    with zipfile.ZipFile(bomb, "w", compression=zipfile.ZIP_DEFLATED) as zf:
        zf.writestr("xl/worksheets/sheet1.xml", b"0" * (512 * 1024))
    res_bomb = runner.invoke(app, ["inspect", str(bomb), "--policy", str(policy_file)])
    assert res_bomb.exit_code == 1
    assert "ZIP/XML bomb" in res_bomb.stdout

    # 3. Path traversal rejected on write
    good_csv = in_dir / "good.csv"
    good_csv.write_text("a\n1\n", encoding="utf-8")
    escape_out = out_dir / ".." / "escape.csv"
    res_esc = runner.invoke(
        app,
        ["convert", str(good_csv), str(escape_out), "--policy", str(policy_file)],
    )
    assert res_esc.exit_code == 1
    assert "Convert failed" in res_esc.stdout
