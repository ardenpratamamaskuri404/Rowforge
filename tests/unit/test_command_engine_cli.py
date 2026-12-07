"""End-to-end integration tests for the Stage 2 deterministic command engine via Python CLI."""

from __future__ import annotations

import json
from pathlib import Path

import rowforge_core
from rowforge.cli import app
from typer.testing import CliRunner

runner = CliRunner()


def _write_test_policy(
    policy_path: Path,
    input_dir: Path,
    output_dir: Path,
    recipe_dir: Path,
    role: str = "operator",
) -> None:
    content = f"""
[workspace]
input_dirs = ["{input_dir.as_posix()}"]
output_dir = "{output_dir.as_posix()}"
recipe_dir = "{recipe_dir.as_posix()}"

[limits]
max_input_mb = 50
max_rows = 100000
max_output_rows = 100000
max_columns = 100
max_cell_chars = 8192
max_decompress_ratio = 50
max_total_uncompressed_mb = 200
max_zip_entries = 1000
timeout_seconds = 60

[files]
allowed_read = ["xlsx", "csv", "tsv", "parquet"]
allowed_write = ["xlsx", "csv", "tsv", "parquet"]
block_macros = true
allow_symlinks = false
block_unc_paths = true

[roles]
active_role = "{role}"
require_policy_signature = false

[roles.viewer]
can_preview = true
can_export = false
max_export_rows = 0
can_unmask = false
can_modify_policy = false

[roles.operator]
can_preview = true
can_export = true
max_export_rows = 100000
can_unmask = false
can_modify_policy = false

[roles.admin]
can_preview = true
can_export = true
max_export_rows = 100000
can_unmask = true
can_modify_policy = true

[export]
allow_full_export = false
require_confirmation_over_rows = 10000
mask_columns = ["nik", "email"]
watermark = true

[encryption]
enabled = false
method = "age"
recipient_key_file = "./keys/recipient.pub"

[recipes]
require_signature = false
signing_algorithm = "hmac-sha256"
"""
    policy_path.write_text(content, encoding="utf-8")


def _seed_customers_csv(path: Path) -> None:
    lines = ["id,nik,email,city,amount,joined_at"]
    for i in range(1, 26):
        city = "Jakarta" if i <= 22 else "Surabaya"
        yr = 2024 if i % 2 == 0 else 2019
        lines.append(
            f"{i},320101010101{i:04d},user{i}@example.com,{city},{i * 100},{yr}-06-15"
        )
    path.write_text("\n".join(lines) + "\n", encoding="utf-8")


def test_plan_en_masks_pii_and_caps_preview_at_twenty_rows(tmp_path: Path) -> None:
    in_dir = tmp_path / "in"
    out_dir = tmp_path / "out"
    recipe_dir = tmp_path / "recipes"
    in_dir.mkdir()
    out_dir.mkdir()
    recipe_dir.mkdir()

    _seed_customers_csv(in_dir / "customers.csv")
    policy_path = tmp_path / "policy.toml"
    _write_test_policy(policy_path, in_dir, out_dir, recipe_dir)

    cmd = 'from "customers.csv" where city = "Jakarta" sort by amount desc'
    res = runner.invoke(
        app,
        ["plan", cmd, "--policy", str(policy_path), "--lang", "en", "--json"],
    )
    assert res.exit_code == 0, res.output
    payload = json.loads(res.output)
    assert payload["status"] == "ok"
    preview = payload["preview"]
    assert preview["explanation"].startswith("I understand: ")
    assert preview["input_rows"] == 25
    assert preview["matched_rows"] == 22
    assert len(preview["preview_rows"]) == 20
    assert preview["preview_rows"][0][1] == "3201********0022"
    assert preview["preview_rows"][0][2] == "us***@example.com"


def test_run_id_executes_and_writes_verified_audit_log(tmp_path: Path) -> None:
    in_dir = tmp_path / "in"
    out_dir = tmp_path / "out"
    recipe_dir = tmp_path / "recipes"
    in_dir.mkdir()
    out_dir.mkdir()
    recipe_dir.mkdir()

    _seed_customers_csv(in_dir / "customers.csv")
    policy_path = tmp_path / "policy.toml"
    _write_test_policy(policy_path, in_dir, out_dir, recipe_dir)
    audit_path = tmp_path / "audit.log"

    cmd = (
        'dari "customers.csv" ambil baris jika city = "Jakarta" dan joined_at tahun 2020..2025 '
        'simpan kolom id, nik, city, amount urutkan menurut amount turun simpan ke "clean_jkt.xlsx"'
    )
    res = runner.invoke(
        app,
        [
            "run",
            cmd,
            "--policy",
            str(policy_path),
            "--lang",
            "id",
            "--audit-log",
            str(audit_path),
            "--json",
        ],
    )
    assert res.exit_code == 0, res.output
    payload = json.loads(res.output)
    assert payload["status"] == "ok"
    result = payload["result"]
    assert result["explanation"].startswith("Saya paham: ")
    assert result["output_rows"] == 11
    assert result["output_format"] == "xlsx"
    assert (out_dir / "clean_jkt.xlsx").exists()

    valid, count, err = rowforge_core.verify_audit_log(str(audit_path))
    assert valid is True
    assert count == 1
    assert err is None


def test_fuzzy_column_requires_confirmation_then_succeeds(tmp_path: Path) -> None:
    in_dir = tmp_path / "in"
    out_dir = tmp_path / "out"
    recipe_dir = tmp_path / "recipes"
    in_dir.mkdir()
    out_dir.mkdir()
    recipe_dir.mkdir()

    _seed_customers_csv(in_dir / "customers.csv")
    policy_path = tmp_path / "policy.toml"
    _write_test_policy(policy_path, in_dir, out_dir, recipe_dir)

    cmd = 'from "customers.csv" where ammount > 2000'
    res = runner.invoke(
        app,
        ["plan", cmd, "--policy", str(policy_path), "--lang", "en", "--json"],
    )
    assert res.exit_code == 2
    payload = json.loads(res.output)
    assert payload["status"] == "needs_confirmation"
    assert "amount" in payload["candidates"]

    confirmed_res = runner.invoke(
        app,
        [
            "plan",
            cmd,
            "--policy",
            str(policy_path),
            "--lang",
            "en",
            "--confirm-column",
            "ammount=amount",
            "--json",
        ],
    )
    assert confirmed_res.exit_code == 0, confirmed_res.output
    confirmed_payload = json.loads(confirmed_res.output)
    assert confirmed_payload["preview"]["matched_rows"] == 5
