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


@app.command("inspect")
def inspect_file(
    input_path: Annotated[
        Path,
        typer.Argument(..., help="Input CSV/TSV/XLSX/Parquet file inside input_dirs."),
    ],
    policy_path: Annotated[
        Path,
        typer.Option("--policy", "-p", help="Path to policy.toml."),
    ] = Path("policy.toml"),
) -> None:
    """Inspect a dataset safely and print its initial data quality report."""
    try:
        raw_json = rowforge_core.inspect_data_file(str(policy_path), str(input_path))
    except ValueError as exc:
        console.print(f"[red]Inspect blocked:[/red] {exc}")
        raise typer.Exit(code=1) from exc

    report = json.loads(raw_json)
    quality = report["quality"]
    console.print(
        f"[green]Format:[/green] {report['format']} | "
        f"[green]Rows:[/green] {quality['row_count']} | "
        f"[green]Columns:[/green] {quality['column_count']} | "
        f"[green]Duplicates:[/green] {quality['duplicate_row_count']}"
    )
    for warn in quality["warnings"]:
        console.print(f"[yellow]Warning:[/yellow] {warn}")


@app.command("convert")
def convert_file(
    input_path: Annotated[
        Path,
        typer.Argument(..., help="Input file inside workspace input_dirs."),
    ],
    output_path: Annotated[
        Path,
        typer.Argument(..., help="Output file inside workspace output_dir."),
    ],
    policy_path: Annotated[
        Path,
        typer.Option("--policy", "-p", help="Path to policy.toml."),
    ] = Path("policy.toml"),
    audit_log: Annotated[
        Path | None,
        typer.Option("--audit-log", help="Optional path to append audit log entry."),
    ] = None,
) -> None:
    """Read, formula-sanitize, and atomically write a clean output file."""
    try:
        raw_json = rowforge_core.convert_data_file(
            str(policy_path),
            str(input_path),
            str(output_path),
            str(audit_log) if audit_log is not None else None,
        )
    except ValueError as exc:
        console.print(f"[red]Convert failed:[/red] {exc}")
        raise typer.Exit(code=1) from exc

    summary = json.loads(raw_json)
    console.print(
        f"[green]Done![/green] Wrote {summary['rows_written']} rows "
        f"({summary['sanitized_cells']} formula cells sanitized) -> {summary['output_path']}"
    )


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
