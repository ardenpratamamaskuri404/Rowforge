# Data Pipeline and Output

## Large Dataset Ingestion

- **CSV / TSV**: Streaming delimited ingestion (`csv` + `arrow-rs`) with per-row resource bounds and column profiling before building typed Arrow `RecordBatch`es.
- **Parquet**: Native streaming `parquet` `RecordBatch` reader with bounded batch size (`65,536` rows).
- **XLSX**: Inspected for ZIP decompression ratio, entry count, and disguised `vbaProject.bin` payloads first, then read sheet-by-sheet via `calamine` into typed Arrow `RecordBatch`es; formulas are read as cached values or literal text, never evaluated.
- **Date Normalization**: Recognizes common regional and ISO formats (`31/12/2020`, `2020-12-31`, `31 Dec 2020`, `31 Des 2020`) and normalizes them into standard typed dates.
- **Initial Quality Report**: Computes row count, column count, null counts per column, inferred types, mixed-type warnings, and exact duplicate counts.

## Core Operations

| Operation | Description |
|-----------|-------------|
| `filter` | Compound boolean predicates, including date and year ranges |
| `split` | Partition by year range, column value, or fixed N rows per group |
| `deduplicate` | Drop or flag duplicates based on one or more key columns |
| `clean` | Trim whitespace, normalize case, dates, numbers, and standardize empty values |
| `columns` | Select/keep, drop, rename, and reorder columns |
| `sort` | Multi-column ascending/descending sort |
| `merge` | **Folder concatenation** (combine compatible files in a folder) **or** **two-table join** (`inner` / `left` on key column(s)) |
| `summarize` | Group and aggregate (`sum`, `avg`, `count`, `min`, `max`) by key or time period (`day`, `month`, `year`) |

## "One Clean Output File" Rules & Explicit Exceptions

- **Default**: Produce **one formatted output file** inside `output_dir`.
- **Exception 1 — `split` mode**: Can produce either **one `.xlsx` workbook with multiple named sheets** (default) or a dedicated subfolder inside `output_dir` containing one file per group (when explicitly requested by the user; subfolder name must be a sanitized single relative segment with no `..`, drive letters, or symlinks).
- **Exception 2 — Excel row limit (1,048,576 rows)**: If an `.xlsx` output exceeds Excel's per-sheet limit, Rowforge either automatically continues into `Data_2`, `Data_3`, ... sheets (with user notice) or recommends `.csv` / `.parquet`.
- **Exception 3 — Malformed rows (`issues-report.csv`)**: Mixed-type columns are flagged rather than silently coerced to nulls. Malformed rows are written to a sibling `<output_name>-issues.csv` inside `output_dir`—**always formula-sanitized and masked per `mask_columns`** before writing so no raw PII leaks.
- **Clean Formatting (`.xlsx`)**: Bold frozen header row, auto-fitted column widths, consistent date/number formats, active header AutoFilter, and a `"Process Notes"` summary sheet (command, input/output row counts, duration).
- **Formula Sanitization**: Every string cell starting with `=`, `+`, `-`, `@`, `\t`, or `\r` is prefixed with `'` when written.

## Preview & Input Safety

- Input files are **never modified**. Outputs are always new files under `output_dir`.
- `--dry-run` mode parses, validates, explains (`"I understand: ..."`), and computes affected row counts without writing files.
- **Atomic writes**: Write to a temporary `.tmp` file in `output_dir`, verify integrity, then atomically rename on success. Cancelled jobs leave zero partial output files.

## Performance Targets (Benchmarks)

| Workload | Target |
|----------|--------|
| 500,000 rows x 50 columns, filter + write `.xlsx` | < 30 seconds |
| 1,000,000 rows CSV, split by year | < 15 seconds |
| Peak RAM for a 300 MB input file | < 2 GB |
