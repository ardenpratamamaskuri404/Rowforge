<p align="center">
  <img src="assets/rowforge-banner.jpg" alt="Rowforge — Local-first data processing from plain commands" width="100%" />
</p>

# <img src="assets/rowforge-logo.jpg" alt="Rowforge Logo" width="34" align="absmiddle" /> Rowforge

**Describe the job. Get clean data. Entirely offline.**

Local-first data processing from plain commands. Filter, split, clean, and merge huge Excel/CSV files, safely and offline.

Rowforge is a deterministic, **non-AI** data workbench built with a **Rust** core (`polars`, `calamine`, `rust_xlsxwriter`) and a thin **Python** interface (`PyO3`, `Typer`, `PySide6`). Users type structured plain commands (available in both **English** and **Indonesian**), Rowforge parses them into a whitelisted AST, explains what it understood (`"I understand: ..."`), shows a masked 20-row preview, and writes **one clean output file** locally—with zero network access and tamper-evident audit logging.

---

## Why Rowforge?

- **Deterministic, not AI**: Same command + same data = identical output every time. No hallucinations or silent guesswork.
- **Built for huge files**: Lazy and streaming execution targets 500,000+ rows x 50 columns in seconds rather than minutes.
- **Offline & private by design**: Zero networking dependencies in the Rust core (enforced by CI). Sensitive customer, HR, or financial data never leaves your machine.
- **Security-first architecture**:
  - Rust (`#![forbid(unsafe_code)]`) is the sole gateway to raw data; Python never touches raw input files.
  - Strict workspace path sandboxing (anti path-traversal).
  - Macro-enabled Excel files (`.xlsm`, `.xlsb`, `.xls`) blocked by default.
  - Bounded decompression ratio (anti ZIP/XML bomb).
  - Automatic spreadsheet formula-injection sanitization (`=`, `+`, `-`, `@`).
  - Role-based export limits, column masking, hidden watermarks, optional `age` encryption, and hash-chained audit logs.
- **Bilingual command support**: Separate English and Indonesian command grammars & keyword dictionaries.

---

## Example Commands

### English
```text
filter status = "inactive" and join_year 2015 to 2018 from employees.xlsx save to out.xlsx
split sales.csv by year column order_date from 2020 to 2024 save to out_2020_2024.xlsx
remove duplicates by national_id, sort name asc, keep columns name, national_id, city save to clean.xlsx
merge folder branches/ into one, then summarize total sales by month save to monthly.xlsx
```

### Indonesian
```text
filter status = "tidak aktif" dan tahun masuk 2015 sampai 2018 dari pegawai.xlsx simpan ke hasil.xlsx
pisah data.csv per tahun kolom tanggal dari 2015 sampai 2018 simpan ke pisah.xlsx
hapus duplikat berdasarkan nik, urutkan nama naik, ambil kolom nama, nik, kota simpan ke bersih.xlsx
gabung folder cabang/ jadi satu, lalu ringkas total penjualan per bulan simpan ke bulanan.xlsx
```

---

## Architecture Overview

```text
User Command (EN / ID)
   -> [Python] CLI (Typer) / GUI (PySide6)
   -> [Rust]   Lexer -> Parser -> AST
   -> [Rust]   Validator (operation whitelist, column matching, workspace paths)
   -> [Rust]   Policy Check (roles, row limits, masking rules)
   -> [Rust]   Planner -> Execution Plan
   -> Preview + User Confirmation ("I understand: ..." + up to 20 masked rows)
   -> [Rust]   Executor (Polars lazy / streaming)
   -> [Rust]   Atomic Writer (1 clean file + formula sanitization + optional watermark/encryption)
   -> [Rust]   Hash-Chained Audit Log
```

---

## Documentation Index

Start with [docs/00-README-order.md](docs/00-README-order.md) for the full reading and build order:

| Doc | Topic |
|-----|-------|
| [00-README-order.md](docs/00-README-order.md) | Document reading & execution order |
| [01-vision-and-scope.md](docs/01-vision-and-scope.md) | Problem, vision, principles, explicit non-goals |
| [02-architecture-rust-python.md](docs/02-architecture-rust-python.md) | Rust + Python boundary, crates, data flow |
| [03-command-engine.md](docs/03-command-engine.md) | Deterministic parser, column matching, AST, signed `.rfr` recipes |
| [04-security.md](docs/04-security.md) | Threat model, `policy.toml` schema, anti-exfiltration, audit chain |
| [05-data-pipeline-and-output.md](docs/05-data-pipeline-and-output.md) | Streaming reads, core operations, one-file output rules, benchmarks |
| [06-project-structure-and-roadmap.md](docs/06-project-structure-and-roadmap.md) | Repository layout, Stages 0–7 roadmap, DoD |
| [07-testing-and-release.md](docs/07-testing-and-release.md) | Unit, property, fuzz, security CI gates, release checklist |
| [09-ui-ux-design.md](docs/09-ui-ux-design.md) | PySide6 desktop UX, wireframe, tokens, accessibility |
| [10-tech-stack-and-dependencies.md](docs/10-tech-stack-and-dependencies.md) | Frameworks, Rust crates, Python libraries, and tooling |

### Language-Specific Command & Prompt Files
- **Commands**: [docs/commands-en.md](docs/commands-en.md) (English) | [docs/commands-id.md](docs/commands-id.md) (Indonesian)
- **Stage Prompts**: [docs/08-stage-prompts-en.md](docs/08-stage-prompts-en.md) (English) | [docs/08-stage-prompts-id.md](docs/08-stage-prompts-id.md) (Indonesian)

---

## Security & Contributing

- **Vulnerability reports**: Please read [SECURITY.md](SECURITY.md) and use GitHub Private Vulnerability Reporting—never open public issues for security bugs.
- **Branch workflow**: `main` is protected; all changes must go through feature branches and Pull Requests with security checks passing.
- **License**: [Apache License 2.0](LICENSE)
