# Product Requirements Document (PRD) — Rowforge v1.0 Stable

**Status:** Approved Baseline for v1.0.0  
**Owner:** Rowforge Core Team  
**License:** Apache-2.0

---

## 1. Executive Summary

Rowforge is a **local-first, offline, deterministic** data workbench for transforming large spreadsheets and delimited files (`.xlsx`, `.csv`, `.tsv`, `.parquet`) using plain structured commands in English (`--lang en`) or Indonesian (`--lang id`). Unlike AI copilots or cloud ETL tools, Rowforge uses a formal grammar parser, a Rust-native Polars execution engine, and strict security sandboxing so organizations with sensitive data can automate heavy spreadsheet workflows in seconds with verifiable determinism.

---

## 2. Target Personas & Jobs-to-be-Done

| Persona | Profile | Primary Workflow | Success Outcome |
|---------|---------|------------------|-----------------|
| **Rina — HR / Admin Staff** | Non-technical Excel user handling monthly staff exports | GUI + saved `.rfr` recipes | Cleans & filters 100k+ employee records in `< 10s` with PII masked |
| **Budi — SMB / Ops Owner** | Handles yearly sales & branch CSVs | GUI CommandBox + click-to-build helper | Splits multi-year files and merges branch folders in `<= 4 clicks` |
| **Dimas — Data Analyst** | Automates recurring multi-hundred-thousand-row jobs | Typer CLI + `--dry-run` + `.rfr` recipes | Reproducible CI/local batch jobs with audit verification |
| **SecOps / IT Admin** | Governs data compliance & exfiltration risk | `policy.toml` + RBAC + audit log verification | Guarantees zero network egress, masked exports, and tamper-evident logs |

---

## 3. Functional Requirements (v1.0.0)

### FR-1: Safe Data Ingestion & Quality Profiling
- **FR-1.1**: Read `.xlsx`, `.csv`, `.tsv`, and `.parquet` strictly from configured `input_dirs`.
- **FR-1.2**: Reject macro-enabled or legacy binary Excel formats (`.xlsm`, `.xlsb`, `.xls`) by default unless explicitly permitted by admin policy.
- **FR-1.3**: Enforce file size (`max_input_mb`), row (`max_rows`), and ZIP decompression ratio (`max_decompress_ratio`) limits before full ingestion.
- **FR-1.4**: Read Excel formulas as cached values or literal text—never evaluate formulas.
- **FR-1.5**: Generate an initial **Data Quality Report** (row count, column count, null counts, inferred column types, mixed-type warnings, exact duplicate count).

### FR-2: Deterministic Bilingual Command Engine
- **FR-2.1**: Parse structured commands deterministically (`chumsky` / `pest`) into a typed AST without AI or probabilistic guessing.
- **FR-2.2**: Support separate English ([commands-en.md](../commands/commands-en.md)) and Indonesian ([commands-id.md](../commands/commands-id.md)) keyword/synonym packs.
- **FR-2.3**: Perform 3-tier column matching (exact -> normalized -> fuzzy via `strsim`). On fuzzy or ambiguous matches, **halt and ask the user to confirm** rather than guessing.
- **FR-2.4**: Support v1.0 core operations:
  - `source` (`from`/`open`)
  - `filter` (compound `and`/`or`/`not`, comparisons, text matching, null checks, lists, date/year ranges)
  - `split` (by year range, column value, or fixed N rows)
  - `deduplicate` (drop or flag by key column(s))
  - `sort` (multi-column `asc`/`desc`)
  - `columns` (`keep`, `drop`, `rename`, reorder)
  - `clean` (`trim`, case normalization, date/number normalization, empty-value handling)
  - `merge` (folder concatenation and two-table `inner`/`left` join)
  - `summarize` (`sum`, `avg`, `count`, `min`, `max` grouped by column or time period)
  - `save` (`.xlsx`, `.csv`, `.parquet`)

### FR-3: Transparency, Preview & Safety Guarantees
- **FR-3.1**: Generate a plain-language `"I understand: ..."` (or `"Saya paham: ..."`) summary before execution.
- **FR-3.2**: Render a bounded preview showing total matching row count and up to **20 masked sample rows** in `< 1s` via lazy scan.
- **FR-3.3**: Support `--dry-run` in CLI to inspect plan and counts without writing output.
- **FR-3.4**: Never modify source input files; always write atomically via temporary files inside `output_dir`.

### FR-4: Clean Output Formatting & Exceptions
- **FR-4.1**: Produce **one formatted output file** by default (`.xlsx` with bold frozen header, auto-fit widths, AutoFilter, consistent number/date formats, and a `"Process Notes"` sheet).
- **FR-4.2**: Sanitize string cells starting with `=`, `+`, `-`, `@`, `\t`, or `\r` with a leading `'` to prevent formula injection.
- **FR-4.3**: Handle `split` as either a multi-sheet `.xlsx` (default) or a dedicated subfolder inside `output_dir` when explicitly requested.
- **FR-4.4**: Auto-continue `.xlsx` sheets past Excel's `1,048,576`-row sheet limit (or suggest `.csv`/`.parquet`), and isolate malformed mixed-type rows to `<output>-issues.csv`.

### FR-5: Signed Recipes (`.rfr`) & CLI
- **FR-5.1**: Export validated AST workflows as signed `.rfr` recipes (`Ed25519` or `HMAC-SHA256`).
- **FR-5.2**: Reject unsigned or tampered recipes when `require_signature = true`.
- **FR-5.3**: Provide Typer CLI subcommands: `run`, `dry-run`, `validate`, `recipe save`, `recipe run`, `audit verify`.

### FR-6: Desktop GUI (`PySide6`)
- **FR-6.1**: Communicate exclusively with Rust via `rowforge_core` (GUI never reads/writes raw data files directly).
- **FR-6.2**: Provide Workspace view (`CommandBox` with autocomplete & syntax highlighting, `UnderstandCard`, virtualized `PreviewTable`, `ColumnList`, `QualityBadge`), Empty Home, Progress (cancellable), Results, Recipes, Audit History, and Admin Security Settings.
- **FR-6.3**: Support light/dark/system themes from `tokens.json`, full keyboard navigation, and `100%`–`150%` font scaling.

---

## 4. Non-Functional Requirements

| Category | Requirement |
|----------|-------------|
| **Performance** | 500k rows x 50 cols filter + `.xlsx` write `< 30s`; 1M-row CSV split `< 15s`; peak RAM `< 2 GB` for 300 MB input |
| **Determinism** | Identical command/recipe + input yields byte-for-byte consistent data output |
| **Offline & Network** | Zero networking crates in Rust core (enforced by CI) |
| **Memory Safety** | `#![forbid(unsafe_code)]` across all first-party Rust crates |
| **Security & Governance** | RBAC (`viewer`/`operator`/`admin`), masking, watermarks, optional `age` encryption, SHA-256 hash-chained audit log |
| **Test Coverage** | `>= 80%` coverage on `rf-core` and `rf-security`, plus `proptest`, `cargo-fuzz`, and `pytest-qt` |

---

## 5. Release Readiness Gate for v1.0.0

v1.0.0 ships only when Stages 0–7 in [project-structure-and-stages.md](../engineering/project-structure-and-stages.md) are complete and every CI, fuzzing, benchmark, and security gate in [testing-and-release.md](../engineering/testing-and-release.md) passes.
