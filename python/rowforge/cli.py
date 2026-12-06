"""Thin Typer CLI wrapper for Rowforge.

Python never touches raw input/output datasets directly; all policy validation,
audit verification, and data operations execute inside Rust (`rowforge_core`).
"""

from __future__ import annotations

import json
from pathlib import Path
from typing import Annotated

import rowforge_core
import typer
from rich.console import Console

app = typer.Typer(
    name="rowforge",
    help="Local-first, offline, deterministic data processing from plain commands.",
    no_args_is_help=True,
)
audit_app = typer.Typer(help="Inspect and verify Rowforge tamper-evident audit logs.")
app.add_typer(audit_app, name="audit")

console = Console()


@app.command("version")
def version() -> None:
    """Print Rowforge CLI and Rust core versions."""
    core_ver = rowforge_core.core_version()
    console.print(f"rowforge 0.1.0 (rust core {core_ver})")


@app.command("validate-policy")
def validate_policy(
    policy_path: Annotated[
        Path,
        typer.Argument(..., help="Path to policy.toml file to validate."),
    ],
) -> None:
    """Validate a policy.toml file via Rust rf-security."""
    try:
        summary_json = rowforge_core.validate_policy_file(str(policy_path))
    except ValueError as exc:
        console.print(f"[red]Policy invalid:[/red] {exc}")
        raise typer.Exit(code=1) from exc

    summary = json.loads(summary_json)
    console.print("[green]Policy valid.[/green]")
    console.print(summary)


@audit_app.command("verify")
def audit_verify(
    log_path: Annotated[
        Path,
        typer.Argument(..., help="Path to audit.log file to verify."),
    ],
) -> None:
    """Verify the SHA-256 hash chain of an audit log file."""
    try:
        valid, count, error_msg = rowforge_core.verify_audit_log(str(log_path))
    except ValueError as exc:
        console.print(f"[red]Audit check error:[/red] {exc}")
        raise typer.Exit(code=1) from exc

    if not valid:
        console.print(f"[red]Audit tampering detected:[/red] {error_msg}")
        raise typer.Exit(code=2)

    console.print(f"[green]Audit log intact.[/green] Verified {count} entries.")


if __name__ == "__main__":
    app()
