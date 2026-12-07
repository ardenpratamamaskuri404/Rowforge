"""End-to-end integration tests for Stage 5 signed .rfr recipes, finalized CLI, and determinism."""

from __future__ import annotations

import hashlib
import json
from pathlib import Path

from rowforge.cli import app
from typer.testing import CliRunner

runner = CliRunner()


def _write_recipe_policy(
    policy_path: Path,
    input_dir: Path,
    output_dir: Path,
    recipe_dir: Path,
    *,
    algo: str = "ed25519",
    require_signature: bool = True,
) -> None:
    sig_flag = "true" if require_signature else "false"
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
active_role = "operator"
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
require_signature = {sig_flag}
signing_algorithm = "{algo}"
"""
    policy_path.write_text(content, encoding="utf-8")


def test_final_cli_dry_run_validate_and_determinism_with_ed25519_recipe(tmp_path: Path) -> None:
    in_dir = tmp_path / "in"
    out_dir = tmp_path / "out"
    recipe_dir = tmp_path / "recipes"
    in_dir.mkdir()
    out_dir.mkdir()
    recipe_dir.mkdir()

    (in_dir / "sales.csv").write_text(
        "id,nik,city,amount\n"
        "3,3201010101010003,Jakarta,300\n"
        "1,3201010101010001,Jakarta,100\n"
        "2,3201010101010002,Bandung,200\n",
        encoding="utf-8",
    )
    policy_path = tmp_path / "policy.toml"
    _write_recipe_policy(policy_path, in_dir, out_dir, recipe_dir, algo="ed25519")

    cmd = 'from "sales.csv" where city = "Jakarta" sort by id asc save to "jkt.csv"'

    # dry-run & validate
    dr = runner.invoke(
        app,
        ["dry-run", cmd, "--policy", str(policy_path), "--lang", "en", "--json"],
    )
    assert dr.exit_code == 0, dr.output
    assert json.loads(dr.output)["preview"]["matched_rows"] == 2
    assert not (out_dir / "jkt.csv").exists()

    val = runner.invoke(app, ["validate", cmd, "--policy", str(policy_path), "--lang", "en"])
    assert val.exit_code == 0, val.output
    assert "Valid command." in val.output

    # Repeated CLI run #1 and run #2 must produce byte-identical outputs
    run1 = runner.invoke(app, ["run", cmd, "--policy", str(policy_path), "--lang", "en", "--json"])
    assert run1.exit_code == 0, run1.output
    hash1 = hashlib.sha256((out_dir / "jkt.csv").read_bytes()).hexdigest()

    (out_dir / "jkt.csv").unlink()
    run2 = runner.invoke(app, ["run", cmd, "--policy", str(policy_path), "--lang", "en", "--json"])
    assert run2.exit_code == 0, run2.output
    hash2 = hashlib.sha256((out_dir / "jkt.csv").read_bytes()).hexdigest()
    assert hash1 == hash2

    # Keygen -> Recipe save -> verify -> run must produce identical SHA-256 bytes
    kg = runner.invoke(app, ["recipe", "keygen", "--algo", "ed25519", "--json"])
    assert kg.exit_code == 0, kg.output
    keys = json.loads(kg.output)

    recipe_file = recipe_dir / "jakarta_sales.rfr"
    sv = runner.invoke(
        app,
        [
            "recipe",
            "save",
            cmd,
            str(recipe_file),
            "--name",
            "Jakarta Sales",
            "--lang",
            "en",
            "--policy",
            str(policy_path),
            "--key",
            keys["secret_key"],
            "--json",
        ],
    )
    assert sv.exit_code == 0, sv.output
    assert json.loads(sv.output)["signed"] is True

    vr = runner.invoke(
        app,
        [
            "recipe",
            "verify",
            str(recipe_file),
            "--policy",
            str(policy_path),
            "--key",
            keys["public_key"],
            "--json",
        ],
    )
    assert vr.exit_code == 0, vr.output
    assert json.loads(vr.output)["signed"] is True

    (out_dir / "jkt.csv").unlink()
    audit_path = tmp_path / "audit.log"
    rr = runner.invoke(
        app,
        [
            "recipe",
            "run",
            str(recipe_file),
            "--policy",
            str(policy_path),
            "--key",
            keys["public_key"],
            "--audit-log",
            str(audit_path),
            "--json",
        ],
    )
    assert rr.exit_code == 0, rr.output
    hash_recipe = hashlib.sha256((out_dir / "jkt.csv").read_bytes()).hexdigest()
    assert hash_recipe == hash1

    aud = runner.invoke(app, ["audit", "verify", str(audit_path)])
    assert aud.exit_code == 0, aud.output

    # Tampered recipe is rejected before executing
    (out_dir / "jkt.csv").unlink()
    tampered = recipe_file.read_text(encoding="utf-8").replace("Jakarta", "Bandung")
    recipe_file.write_text(tampered, encoding="utf-8")
    bad = runner.invoke(
        app,
        [
            "recipe",
            "run",
            str(recipe_file),
            "--policy",
            str(policy_path),
            "--key",
            keys["public_key"],
        ],
    )
    assert bad.exit_code == 1
    assert not (out_dir / "jkt.csv").exists()


def test_hmac_recipe_and_id_language_flow(tmp_path: Path) -> None:
    in_dir = tmp_path / "in"
    out_dir = tmp_path / "out"
    recipe_dir = tmp_path / "recipes"
    in_dir.mkdir()
    out_dir.mkdir()
    recipe_dir.mkdir()

    (in_dir / "pegawai.csv").write_text(
        "id,kota,gaji\n1,Bandung,5000\n2,Surabaya,7000\n",
        encoding="utf-8",
    )
    policy_path = tmp_path / "policy.toml"
    _write_recipe_policy(policy_path, in_dir, out_dir, recipe_dir, algo="hmac-sha256")

    kg = runner.invoke(app, ["recipe", "keygen", "--algo", "hmac-sha256", "--json"])
    assert kg.exit_code == 0
    secret = json.loads(kg.output)["secret_key"]

    cmd_id = 'dari "pegawai.csv" jika kota = "Bandung" simpan ke "bandung.csv"'
    recipe_file = recipe_dir / "bandung.rfr"
    sv = runner.invoke(
        app,
        [
            "recipe",
            "save",
            cmd_id,
            str(recipe_file),
            "--name",
            "Filter Bandung",
            "--lang",
            "id",
            "--policy",
            str(policy_path),
            "--key",
            secret,
        ],
    )
    assert sv.exit_code == 0, sv.output

    rr = runner.invoke(
        app,
        [
            "recipe",
            "run",
            str(recipe_file),
            "--policy",
            str(policy_path),
            "--key",
            secret,
            "--json",
        ],
    )
    assert rr.exit_code == 0, rr.output
    assert json.loads(rr.output)["result"]["output_rows"] == 1
    assert (out_dir / "bandung.csv").exists()
