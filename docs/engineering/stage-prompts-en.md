# Stage-by-Stage Implementation Prompts (English)

How to use: start a fresh session or feature branch per stage. Reference `docs/product/`, `docs/architecture/`, `docs/security/`, `docs/design/`, `docs/engineering/`, and `docs/commands/commands-en.md` / `commands-id.md`, then use the corresponding stage prompt below. Do not skip stages.

---

## Opening Prompt (Always prepend at the start of a session)

```text
We are building "Rowforge": a local-first, offline, deterministic (non-AI) data
workbench with a Rust core (Polars, calamine, rust_xlsxwriter) and a thin Python
interface (PyO3 + maturin + Typer + PySide6). Users enter structured plain commands
(in English or Indonesian), Rowforge compiles them into an AST via a deterministic
grammar parser, validates against a strict operation whitelist, and processes hundreds
of thousands of rows into one clean formatted output file.

Mandatory security invariants:
- Zero networking crates or network calls
- Zero eval/exec/subprocess/shell execution
- Canonical workspace path sandboxing (input_dirs / output_dir)
- Anti-exfiltration controls (RBAC roles, export row limits, masking, watermark, optional age encryption)
- Tamper-evident SHA-256 hash-chained audit log
- #![forbid(unsafe_code)] in all first-party Rust crates

Follow the attached documentation. Implement only the requested stage, write complete
runnable code with unit/integration/security tests, and briefly explain the security
decisions made.
```

---

## Stage 0: Foundation

```text
Create the Cargo workspace (crates: rf-core, rf-io, rf-security, rf-py) and Python
package `rowforge` built with maturin (exposing `rowforge_core`). Set up GitHub Actions
CI (cargo fmt, clippy -D warnings, test, cargo-deny, cargo-audit, pip-audit, ruff, mypy),
`policy.example.toml` with full schema parsing and validation (workspace, limits, files,
roles, export, encryption, recipes), and the SHA-256 hash-chained audit log with tests
proving single-line tampering is detected.
```

## Stage 1: Safe Read / Write

```text
Implement hardened CSV/TSV/XLSX/Parquet readers (calamine + polars) with file size caps,
ZIP decompression ratio checks, default .xlsm/.xlsb/.xls rejection, and an initial
data quality report (nulls, duplicates, mixed types). Implement atomic XLSX/CSV/Parquet
writers with formula-injection sanitization (prefixing =, +, -, @, tab, CR), frozen
bold headers, auto-fitted column widths, AutoFilter, and a "Process Notes" sheet.
Include security tests for ZIP bombs, path traversal, macro rejection, and formula injection.
```

## Stage 2: Command Engine v1

```text
Build the lexer and deterministic parser (chumsky or pest) supporting both English
(`docs/commands/commands-en.md`) and Indonesian (`docs/commands/commands-id.md`) dictionaries for v1 intents:
source, filter, columns (keep/drop/rename), sort, and save. Add synonym normalization,
3-tier column matching (exact, normalized, fuzzy via strsim with explicit ambiguity
prompts), whitelist validator, "I understand: ..." explanation output, and 20-row
masked preview with matching row count. Add localized friendly error messages, table-driven
command tests, and initial parser fuzzing.
```

## Stage 3: Advanced Operations

```text
Add advanced pipeline operations: split (by year range, column value, or N rows),
deduplicate, clean (trim, case, dates, numbers, nulls), merge (folder concatenation and
two-table inner/left join), and summarize by column/period. Ensure lazy/streaming execution
on large datasets and isolate malformed rows into `<output>-issues.csv`. Add `proptest`
invariants verifying split row conservation and `criterion` benchmarks for 500k and 1M rows.
```

## Stage 4: Advanced Security

```text
Implement sensitive column masking, hidden tracking watermarks in .xlsx outputs, RBAC role
enforcement (viewer/operator/admin), export row thresholds and confirmations, optional `age`
encryption, and OS-level no-network sandbox wrappers where supported. Expand `cargo-fuzz`
harnesses for the command parser and file readers, and enforce CI checks that fail if any
networking dependency appears in `Cargo.lock` or source. Update `SECURITY.md`.
```

## Stage 5: Signed Recipes & Final CLI

```text
Implement signed Rowforge recipes (`.rfr`): canonical AST serialization signed with local
Ed25519/HMAC-SHA256 keys, signature verification before execution, and tamper rejection.
Finalize the Typer CLI (`run`, `dry-run`, `validate`, `recipe save/run`, `audit verify`)
with `--lang en|id`. Verify identical outputs across repeated CLI and recipe runs
(strict determinism).
```

## Stage 6: Desktop GUI (PySide6)

```text
Build the PySide6 desktop GUI per `docs/design/ui-ux-design.md`: Workspace layout (left data/quality
panel, CommandBox with autocomplete & syntax highlighting, UnderstandCard, virtualized
masked PreviewTable, action bar), empty home screen, cancellable progress panel, results
summary, recipes view, audit history view, and admin security settings. Generate light/dark
QSS themes from `tokens.json`. GUI must communicate solely through `rowforge_core`, run
heavy work in worker threads, and support full keyboard navigation. Include `pytest-qt` tests.
```

## Stage 7: Release

```text
Prepare the release pipeline: cross-platform builds (Windows/macOS/Linux), PyInstaller or
native installers, SHA-256 checksums, CycloneDX/SPDX SBOM, changelog, README with
before/after examples, a 1-page quickstart guide for non-technical users, and final
release security checklist sign-off.
```

---

## Helper Prompts

**Security Review:**
```text
Review the following code as a penetration tester. Check for path traversal, command or
formula injection, data exfiltration bypasses, unsafe Rust, dynamic code execution, and
risky dependencies. List findings ordered by severity along with concrete fixes.
```

**Add New Command Intent:**
```text
Add a new command intent "<name>" with English keywords "<en_keywords>" and Indonesian
keywords "<id_keywords>" to the grammar, validator, "I understand" generator, and
table-driven tests with at least 10 valid and invalid examples per language.
```
