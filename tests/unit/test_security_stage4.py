"""End-to-end integration tests for Stage 4 advanced security controls."""

from __future__ import annotations

import json
from pathlib import Path

import rowforge_core
from rowforge.cli import app
from typer.testing import CliRunner

runner = CliRunner()


def _write_stage4_policy(
    policy_path: Path,
    input_dir: Path,
    output_dir: Path,
    recipe_dir: Path,
    *,
    role: str = "operator",
    threshold: int = 10000,
    encryption_enabled: bool = False,
    recipient_key_file: str = "./keys/recipient.pub",
    require_policy_signature: bool = False,
) -> None:
    enc_flag = "true" if encryption_enabled else "false"
    sig_flag = "true" if require_policy_signature else "false"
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
require_policy_signature = {sig_flag}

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
require_confirmation_over_rows = {threshold}
mask_columns = ["nik", "email"]
watermark = true

[encryption]
enabled = {enc_flag}
method = "age"
recipient_key_file = "{recipient_key_file}"

[recipes]
require_signature = false
signing_algorithm = "hmac-sha256"
"""
    policy_path.write_text(content, encoding="utf-8")


def test_security_check_and_threshold_and_age_encryption(tmp_path: Path) -> None:
    in_dir = tmp_path / "in"
    out_dir = tmp_path / "out"
    recipe_dir = tmp_path / "recipes"
    keys_dir = tmp_path / "keys"
    in_dir.mkdir()
    out_dir.mkdir()
    recipe_dir.mkdir()
    keys_dir.mkdir()

    (in_dir / "people.csv").write_text(
        "id,nik,city\n"
        "1,3201010101010001,Jakarta\n"
        "2,3201010101010002,Jakarta\n"
        "3,3201010101010003,Bandung\n"
        "4,3201010101010004,Bandung\n",
        encoding="utf-8",
    )

    age_keys = json.loads(rowforge_core.generate_age_identity())
    recipient_file = keys_dir / "recipient.pub"
    recipient_file.write_text(f"{age_keys['public_recipient']}\n", encoding="utf-8")

    policy_path = tmp_path / "policy.toml"
    _write_stage4_policy(
        policy_path,
        in_dir,
        out_dir,
        recipe_dir,
        role="operator",
        threshold=2,
        encryption_enabled=True,
        recipient_key_file=recipient_file.as_posix(),
    )

    sec_res = runner.invoke(
        app,
        ["security-check", "--policy", str(policy_path), "--json"],
    )
    assert sec_res.exit_code == 0, sec_res.output
    summary = json.loads(sec_res.output)
    assert summary["active_role"] == "operator"
    assert summary["can_unmask"] is False
    assert summary["watermark"] is True
    assert summary["encryption_enabled"] is True

    cmd = 'from "people.csv" save to "sealed.csv"'

    # Blocked when rows (4) > threshold (2) without --confirm-large-export
    blocked = runner.invoke(
        app,
        ["run", cmd, "--policy", str(policy_path), "--lang", "en"],
    )
    assert blocked.exit_code == 1
    assert "confirm-large-export" in blocked.output

    # Confirmed execution produces encrypted .csv.age and leaves zero plaintext CSV
    ok = runner.invoke(
        app,
        [
            "run",
            cmd,
            "--policy",
            str(policy_path),
            "--lang",
            "en",
            "--confirm-large-export",
            "--json",
        ],
    )
    assert ok.exit_code == 0, ok.output
    exec_res = json.loads(ok.output)["result"]
    assert exec_res["encrypted"] is True
    assert exec_res["output_format"] == "csv.age"
    assert not (out_dir / "sealed.csv").exists()
    age_path = out_dir / "sealed.csv.age"
    assert age_path.exists()
    assert age_path.read_bytes().startswith(b"age-encryption.org/v1")


def test_require_policy_signature_blocks_unsigned_policy(tmp_path: Path) -> None:
    in_dir = tmp_path / "in"
    out_dir = tmp_path / "out"
    recipe_dir = tmp_path / "recipes"
    in_dir.mkdir()
    out_dir.mkdir()
    recipe_dir.mkdir()

    policy_path = tmp_path / "policy.toml"
    _write_stage4_policy(
        policy_path,
        in_dir,
        out_dir,
        recipe_dir,
        require_policy_signature=True,
    )

    res = runner.invoke(app, ["security-check", "--policy", str(policy_path)])
    assert res.exit_code == 1
