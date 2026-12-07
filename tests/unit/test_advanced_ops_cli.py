"""End-to-end integration tests for Stage 3 advanced operations via Typer CLI."""

from __future__ import annotations

import json
from pathlib import Path

from rowforge.cli import app
from typer.testing import CliRunner

runner = CliRunner()


def _write_test_policy(
    policy_path: Path,
    input_dir: Path,
    output_dir: Path,
    recipe_dir: Path,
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
require_signature = false
signing_algorithm = "hmac-sha256"
"""
    policy_path.write_text(content, encoding="utf-8")


def test_cli_merge_folder_clean_dedup_summarize_with_masked_issues(tmp_path: Path) -> None:
    in_dir = tmp_path / "in"
    branches = in_dir / "branches"
    out_dir = tmp_path / "out"
    recipe_dir = tmp_path / "recipes"
    branches.mkdir(parents=True)
    out_dir.mkdir()
    recipe_dir.mkdir()

    (branches / "b1.csv").write_text(
        "order_id,nik,order_date,region,amount\n"
        "1,3201010101010001,2024-01-10,East,Rp 1.500\n"
        "2,3201010101010002,not-a-date,West,Rp 2.000\n",
        encoding="utf-8",
    )
    (branches / "b2.csv").write_text(
        "order_id,nik,order_date,region,amount\n"
        "3,3201010101010003,15/02/2024,East,3500\n"
        "3,3201010101010003,15/02/2024,East,3500\n",
        encoding="utf-8",
    )

    policy_path = tmp_path / "policy.toml"
    _write_test_policy(policy_path, in_dir, out_dir, recipe_dir)

    cmd = (
        'merge folder branches/ into one, remove duplicates by order_id, '
        'clean normalize date order_date, normalize number amount, '
        'summarize sum amount, count order_id by month(order_date), region '
        'save to "monthly.xlsx"'
    )
    res = runner.invoke(
        app,
        ["run", cmd, "--policy", str(policy_path), "--lang", "en", "--json"],
    )
    assert res.exit_code == 0, res.output
    payload = json.loads(res.output)
    result = payload["result"]
    assert result["output_rows"] == 2
    assert result["issues_rows"] == 1
    issues_path = Path(result["issues_path"])
    assert issues_path.exists()
    issues_text = issues_path.read_text(encoding="utf-8")
    assert "3201********0002" in issues_text
    assert "3201010101010002" not in issues_text


def test_cli_join_and_split_id_commands(tmp_path: Path) -> None:
    in_dir = tmp_path / "in"
    out_dir = tmp_path / "out"
    recipe_dir = tmp_path / "recipes"
    in_dir.mkdir()
    out_dir.mkdir()
    recipe_dir.mkdir()

    (in_dir / "pesanan.csv").write_text(
        "id_pesanan,id_pelanggan,kota,tanggal,total\n"
        "10,P1,Jakarta,2023-05-01,1000\n"
        "11,P2,Bandung,2024-06-01,2500\n",
        encoding="utf-8",
    )
    (in_dir / "pelanggan.csv").write_text(
        "id_pelanggan,nama\nP1,Siti\nP2,Budi\n",
        encoding="utf-8",
    )

    policy_path = tmp_path / "policy.toml"
    _write_test_policy(policy_path, in_dir, out_dir, recipe_dir)

    join_cmd = (
        "left join pesanan.csv dengan pelanggan.csv berdasarkan id_pelanggan, "
        'ambil kolom id_pesanan, nama, kota, tanggal simpan ke "gabungan.csv"'
    )
    res_join = runner.invoke(
        app,
        ["run", join_cmd, "--policy", str(policy_path), "--lang", "id", "--json"],
    )
    assert res_join.exit_code == 0, res_join.output
    join_result = json.loads(res_join.output)["result"]
    assert join_result["explanation"].startswith("Saya paham: ")
    assert join_result["output_rows"] == 2
    assert (out_dir / "gabungan.csv").exists()

    split_cmd = 'pisah pesanan.csv per kota jadi folder hasil_kota/'
    res_split = runner.invoke(
        app,
        ["run", split_cmd, "--policy", str(policy_path), "--lang", "id", "--json"],
    )
    assert res_split.exit_code == 0, res_split.output
    split_result = json.loads(res_split.output)["result"]
    assert split_result["split_groups"] == 2
    assert len(split_result["output_paths"]) == 2
    assert (out_dir / "hasil_kota" / "Jakarta.csv").exists()
    assert (out_dir / "hasil_kota" / "Bandung.csv").exists()
