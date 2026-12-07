"""Stage 0 integration tests for Rowforge CLI and Rust PyO3 bridge."""

from __future__ import annotations

import hashlib
import json
from pathlib import Path

from rowforge.cli import app
from typer.testing import CliRunner

runner = CliRunner()


def _make_audit_line(prev_hash: str, seq: int, row_out: int) -> tuple[str, str]:
    payload = {
        "seq": seq,
        "timestamp_utc": "2026-12-06T00:00:00Z",
        "role": "operator",
        "command_redacted": 'filter status = "active"',
        "input_files": ["staff.xlsx"],
        "row_count_in": 100,
        "row_count_out": row_out,
        "output_file": "out.xlsx",
        "status": "ok",
    }
    payload_json = json.dumps(payload, separators=(",", ":"))
    digest = hashlib.sha256(
        f"rowforge-audit-v1|{prev_hash}|{payload_json}".encode()
    ).hexdigest()
    record = {"prev_hash": prev_hash, "payload": payload, "entry_hash": digest}
    return json.dumps(record, separators=(",", ":")), digest


def test_cli_version() -> None:
    result = runner.invoke(app, ["version"])
    assert result.exit_code == 0
    assert "rowforge 1.0.0" in result.stdout
    assert "rust core 1.0.0" in result.stdout


def test_cli_validate_example_policy(tmp_path: Path) -> None:
    example = Path(__file__).resolve().parents[2] / "policy.example.toml"
    policy_copy = tmp_path / "policy.toml"
    policy_copy.write_text(example.read_text(encoding="utf-8"), encoding="utf-8")

    result = runner.invoke(app, ["validate-policy", str(policy_copy)])
    assert result.exit_code == 0
    assert "Policy valid." in result.stdout


def test_cli_rejects_invalid_policy(tmp_path: Path) -> None:
    bad_policy = tmp_path / "bad.toml"
    bad_policy.write_text("[workspace]\ninput_dirs = []\n", encoding="utf-8")

    result = runner.invoke(app, ["validate-policy", str(bad_policy)])
    assert result.exit_code == 1
    assert "Policy invalid" in result.stdout


def test_cli_audit_verify_empty_log(tmp_path: Path) -> None:
    log_file = tmp_path / "audit.log"
    log_file.write_text("", encoding="utf-8")

    result = runner.invoke(app, ["audit", "verify", str(log_file)])
    assert result.exit_code == 0
    assert "Audit log intact." in result.stdout


def test_cli_audit_verify_detects_tampering(tmp_path: Path) -> None:
    genesis = "0" * 64
    line1, hash1 = _make_audit_line(genesis, seq=1, row_out=10)
    line2, _ = _make_audit_line(hash1, seq=2, row_out=20)

    log_file = tmp_path / "audit.log"
    log_file.write_text(f"{line1}\n{line2}\n", encoding="utf-8")

    ok_res = runner.invoke(app, ["audit", "verify", str(log_file)])
    assert ok_res.exit_code == 0
    assert "Verified 2 entries." in ok_res.stdout

    # Tamper line 1 row_count_out from 10 to 99
    tampered = log_file.read_text(encoding="utf-8").replace(
        '"row_count_out":10', '"row_count_out":99'
    )
    log_file.write_text(tampered, encoding="utf-8")

    bad_res = runner.invoke(app, ["audit", "verify", str(log_file)])
    assert bad_res.exit_code == 2
    assert "Audit tampering detected" in bad_res.stdout
