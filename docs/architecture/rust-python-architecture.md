# Rust + Python Architecture

## Layer Separation

| Layer | Technology | Responsibility |
|-------|------------|----------------|
| **Core Engine** | Rust (`rf-core`) | Lexer, grammar parser, schema/column matcher, whitelist validator, planner, Arrow executor |
| **Safe I/O** | Rust (`rf-io`) | Hardened reading (`.xlsx`, `.csv`, `.tsv`, `.parquet`) and atomic/sanitized writing |
| **Security** | Rust (`rf-security`) | `policy.toml` enforcement, hash-chained audit log, masking, watermarks, encryption, `.rfr` signing |
| **FFI Bindings** | Rust (`rf-py` via `PyO3` + `maturin`) | Exposes the safe Rust API to Python as module `rowforge_core` |
| **Interface** | Python (`rowforge`) | CLI (`Typer`), Desktop GUI (`PySide6`), preview rendering, recipe management |
| **Data Execution** | Rust (`arrow-rs` + `parquet`) | Zero-network columnar and streaming execution for large datasets |

**Rationale**: Rust provides memory safety and high throughput for parsing untrusted input files and commands. Python acts strictly as a thin presentation shell and never reads or writes raw data files directly.

## Data & Control Flow

```text
User Command (EN or ID)
   -> [Python] CLI (Typer) / GUI (PySide6)
   -> [Rust]   Tokenizer -> Parser -> AST
   -> [Rust]   Column Matcher (exact -> normalized -> fuzzy w/ user confirmation)
   -> [Rust]   Validator (operation whitelist, types, canonical workspace paths)
   -> [Rust]   Policy Check (role permissions, row limits, masking rules)
   -> [Rust]   Planner -> Execution Plan (ordered steps)
   -> [Python] Preview & Confirmation ("I understand: ..." + <= 20 masked rows)
   -> [Rust]   Executor (Apache Arrow streaming `RecordBatch`es)
   -> [Rust]   Writer (atomic write, formula sanitization, optional watermark/encryption)
   -> [Rust]   Audit Log (SHA-256 hash-chained entry)
```

## Design Principles

- **Rust is the single gatekeeper** to all data. Python sends command strings/config and receives structured summaries and bounded masked previews only.
- **No `eval`, `exec`, or shell invocation** anywhere in Rust or Python.
- **Lazy and streaming**: Avoid loading entire large files into memory when streaming predicates/projections suffice.
- **Sandboxed workspace**: Inputs are read exclusively from configured `input_dirs`, and outputs are written exclusively to `output_dir`.

## Rust Crate & Module Layout

```text
crates/
├── rf-core/
│   ├── lexer.rs        # Tokenizer for EN/ID command packs
│   ├── parser.rs       # Deterministic grammar (chumsky/pest) -> AST
│   ├── schema.rs       # Column metadata, types, tiered + fuzzy column matching
│   ├── validator.rs    # Whitelist operations, type checks, ambiguity rejection
│   ├── planner.rs      # AST -> validated execution plan & human explanation
│   ├── executor.rs     # Apache Arrow streaming pipeline execution
│   └── errors.rs       # User-friendly localized error types
├── rf-io/
│   ├── read.rs         # Safe CSV/TSV/Parquet/XLSX (calamine) + zip-bomb checks
│   ├── write.rs        # Atomic CSV/XLSX/Parquet writers, formatting, formula sanitization
│   └── quality.rs      # Initial data quality summary (nulls, duplicates, mixed types)
├── rf-security/
│   ├── policy.rs       # policy.toml parser and runtime enforcement
│   ├── path_guard.rs   # Canonical path confinement to workspace dirs
│   ├── masking.rs      # Sensitive column masking in previews and restricted exports
│   ├── watermark.rs    # Hidden tracking sheet / metadata injection
│   ├── crypto.rs       # Optional `age` encryption & `.rfr` recipe signing/verification
│   └── audit.rs        # Tamper-evident hash-chained audit log
└── rf-py/
    └── lib.rs          # PyO3 bindings -> Python module `rowforge_core`
```

## Supported File Formats

- **Read**: `.xlsx`, `.csv`, `.tsv`, `.parquet`.
  - **Blocked by default**: `.xlsm`, `.xlsb`, and legacy `.xls` (macro/binary exploit risk) unless explicitly allowed by an admin policy override.
- **Write**: `.xlsx`, `.csv`, `.parquet` (plus optional `.age` encrypted wrapper).

See [tech-stack-and-dependencies.md](tech-stack-and-dependencies.md) for the complete list of frameworks, crates, and Python packages.
