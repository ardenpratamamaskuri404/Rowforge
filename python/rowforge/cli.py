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
from rich.table import Table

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


def _parse_confirm_pairs(items: list[str] | None) -> str | None:
    if not items:
        return None
    mapping: dict[str, str] = {}
    for pair in items:
        if "=" not in pair:
            console.print(
                f"[red]Invalid --confirm-column value '{pair}': expected 'typed=actual'.[/red]"
            )
            raise typer.Exit(code=1)
        typed, actual = pair.split("=", 1)
        mapping[typed.strip()] = actual.strip()
    return json.dumps(mapping)


def _render_preview(headers: list[str], rows: list[list[str]], title: str) -> None:
    table = Table(title=title, show_lines=False)
    for col in headers:
        table.add_column(col)
    for row in rows:
        table.add_row(*row)
    console.print(table)


@app.command("plan")
def plan_command(
    command: Annotated[
        str,
        typer.Argument(..., help="Natural-language data command (EN or ID)."),
    ],
    policy_path: Annotated[
        Path,
        typer.Option("--policy", "-p", help="Path to policy.toml."),
    ] = Path("policy.toml"),
    lang: Annotated[
        str,
        typer.Option("--lang", "-l", help="Command dictionary language ('en' or 'id')."),
    ] = "en",
    confirm_column: Annotated[
        list[str] | None,
        typer.Option(
            "--confirm-column",
            "-c",
            help="Explicit column mapping for fuzzy matches (typed=actual).",
        ),
    ] = None,
    json_output: Annotated[
        bool,
        typer.Option("--json", help="Print full machine-readable JSON output."),
    ] = False,
) -> None:
    """Parse, validate, explain ('I understand: ...'), and show a 20-row masked preview."""
    confirmed_json = _parse_confirm_pairs(confirm_column)
    try:
        raw_json = rowforge_core.preview_command_file(
            str(policy_path), command, lang, confirmed_json
        )
    except ValueError as exc:
        console.print(f"[red]Plan rejected:[/red] {exc}")
        raise typer.Exit(code=1) from exc

    payload = json.loads(raw_json)
    if payload.get("status") == "needs_confirmation":
        if json_output:
            typer.echo(raw_json)
        else:
            console.print(f"[yellow]{payload['message']}[/yellow]")
            candidates = payload.get("candidates", [])
            if candidates:
                typed = payload["typed"]
                console.print(f"Re-run with `--confirm-column \"{typed}={candidates[0]}\"`.")
        raise typer.Exit(code=2)

    preview = payload["preview"]
    if json_output:
        typer.echo(raw_json)
        return

    console.print(f"[cyan]{preview['explanation']}[/cyan]")
    console.print(
        f"Rows: {preview['input_rows']} input -> {preview['matched_rows']} matched "
        f"(showing up to 20 preview rows)"
    )
    if preview["masked_columns"]:
        masked_list = ", ".join(preview["masked_columns"])
        console.print(f"[yellow]Masked PII columns:[/yellow] {masked_list}")
    if preview.get("issues_rows", 0) > 0:
        console.print(
            f"[yellow]Malformed rows isolated:[/yellow] {preview['issues_rows']} -> -issues.csv"
        )
    if preview.get("split_group_counts"):
        groups_summary = ", ".join(f"{name}: {cnt}" for name, cnt in preview["split_group_counts"])
        console.print(f"[green]Split groups:[/green] {groups_summary}")
    if preview["requires_large_export_confirmation"]:
        console.print(
            "[yellow]Warning:[/yellow] Dataset exceeds require_confirmation_over_rows limit."
        )
    _render_preview(preview["headers"], preview["preview_rows"], "Masked Preview")


@app.command("run")
def run_command(
    command: Annotated[
        str,
        typer.Argument(..., help="Natural-language data command (EN or ID)."),
    ],
    policy_path: Annotated[
        Path,
        typer.Option("--policy", "-p", help="Path to policy.toml."),
    ] = Path("policy.toml"),
    lang: Annotated[
        str,
        typer.Option("--lang", "-l", help="Command dictionary language ('en' or 'id')."),
    ] = "en",
    dry_run: Annotated[
        bool,
        typer.Option(
            "--dry-run",
            help="Plan and show 20-row masked preview without writing output.",
        ),
    ] = False,
    confirm_column: Annotated[
        list[str] | None,
        typer.Option(
            "--confirm-column",
            "-c",
            help="Explicit column mapping for fuzzy matches (typed=actual).",
        ),
    ] = None,
    audit_log: Annotated[
        Path | None,
        typer.Option("--audit-log", help="Optional path to append audit log entry."),
    ] = None,
    confirm_large_export: Annotated[
        bool,
        typer.Option(
            "--confirm-large-export",
            help="Explicitly confirm exports exceeding require_confirmation_over_rows.",
        ),
    ] = False,
    json_output: Annotated[
        bool,
        typer.Option("--json", help="Print full machine-readable JSON output."),
    ] = False,
) -> None:
    """Plan and atomically execute a natural-language command under policy.toml."""
    if dry_run:
        plan_command(
            command=command,
            policy_path=policy_path,
            lang=lang,
            confirm_column=confirm_column,
            json_output=json_output,
        )
        return

    confirmed_json = _parse_confirm_pairs(confirm_column)
    try:
        raw_json = rowforge_core.execute_command_file(
            str(policy_path),
            command,
            lang,
            confirmed_json,
            str(audit_log) if audit_log is not None else None,
            confirm_large_export,
        )
    except ValueError as exc:
        console.print(f"[red]Run failed:[/red] {exc}")
        raise typer.Exit(code=1) from exc

    payload = json.loads(raw_json)
    if payload.get("status") == "needs_confirmation":
        if json_output:
            typer.echo(raw_json)
        else:
            console.print(f"[yellow]{payload['message']}[/yellow]")
            candidates = payload.get("candidates", [])
            if candidates:
                typed = payload["typed"]
                console.print(f"Re-run with `--confirm-column \"{typed}={candidates[0]}\"`.")
        raise typer.Exit(code=2)

    result = payload["result"]
    if json_output:
        typer.echo(raw_json)
        return

    console.print(f"[cyan]{result['explanation']}[/cyan]")
    console.print(
        f"[green]Done![/green] {result['input_rows']} -> {result['output_rows']} rows "
        f"({result['sanitized_cells']} formula cells sanitized) -> {result['output_path']} "
        f"({result['duration_ms']} ms)"
    )
    if result.get("encrypted"):
        console.print("[green]Encryption:[/green] Protected via age X25519 (.age)")
    if result.get("split_groups", 0) > 0:
        console.print(
            f"[green]Split groups written:[/green] {result['split_groups']} "
            f"({len(result.get('output_paths', []))} file(s))"
        )
    if result.get("issues_path"):
        console.print(
            f"[yellow]Malformed rows isolated ({result['issues_rows']}):[/yellow] "
            f"{result['issues_path']}"
        )


@app.command("security-check")
def security_check(
    policy_path: Annotated[
        Path,
        typer.Option("--policy", "-p", help="Path to policy.toml."),
    ] = Path("policy.toml"),
    audit_log: Annotated[
        Path | None,
        typer.Option("--audit-log", help="Optional audit.log path to verify hash chain."),
    ] = None,
    json_output: Annotated[
        bool,
        typer.Option("--json", help="Print machine-readable JSON security posture report."),
    ] = False,
) -> None:
    """Verify policy hardening, RBAC role restrictions, encryption, and audit log integrity."""
    try:
        raw_json = rowforge_core.security_audit_summary(
            str(policy_path),
            str(audit_log) if audit_log is not None else None,
        )
    except ValueError as exc:
        console.print(f"[red]Security check failed:[/red] {exc}")
        raise typer.Exit(code=1) from exc

    summary = json.loads(raw_json)
    if summary.get("audit_valid") is False:
        if json_output:
            typer.echo(raw_json)
        else:
            console.print(f"[red]Audit chain tampered:[/red] {summary.get('audit_error')}")
        raise typer.Exit(code=2)

    if json_output:
        typer.echo(raw_json)
        return

    console.print(
        f"[green]Security OK[/green] | Role: {summary['active_role']} "
        f"| Unmask: {summary['can_unmask']} "
        f"| Watermark: {summary['watermark']} "
        f"| Encryption: {summary['encryption_enabled']} ({summary['encryption_method']})"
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
