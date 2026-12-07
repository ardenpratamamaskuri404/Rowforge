<p align="center">
  <img src="assets/rowforge-banner.jpg" alt="Rowforge — Local-first data processing from plain commands" width="100%" />
</p>

# <img src="assets/rowforge-logo.jpg" alt="Rowforge Logo" width="34" align="absmiddle" /> Rowforge `v1.0.0`

> **Release `v1.0.0`** · **Zero-Network Rust Core (`#![forbid(unsafe_code)]`)** · **PySide6 Desktop GUI + Typer CLI** · **[Quickstart](docs/quickstart.md)** · **[Wiki](https://github.com/ardenpratamamaskuri404/Rowforge/wiki)** · **[Changelog](CHANGELOG.md)**

**Describe the job. Get clean data. Entirely offline.**

Local-first data processing from plain commands. Filter, split, clean, and merge huge Excel/CSV files, safely and offline.

Rowforge is a deterministic, **non-AI** data workbench built with a **Rust** core (`Apache Arrow / arrow-rs`, `parquet`, `calamine`, `rust_xlsxwriter`) and a thin **Python** interface (`PyO3`, `Typer`, `PySide6`). Users type structured plain commands (available in both **English** and **Indonesian**), Rowforge parses them into a whitelisted AST, explains what it understood (`"I understand: ..."`), shows a masked 20-row preview, and writes **one clean output file** locally—with zero network access and tamper-evident audit logging.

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

## Before & After Example

Given a messy HR CSV (`staff.csv`) with duplicate rows, mixed regional dates, and an Excel formula payload:

**Before (`input/staff.csv`):**
```csv
id,name,nik,status,join_date,notes
1,  Budi ,32010101010001,active,15/03/2021,=HYPERLINK("http://evil")
1,  Budi ,32010101010001,active,15/03/2021,=HYPERLINK("http://evil")
2,  Siti ,32010101010002,inactive,2022-07-04,ok
```

**Command:**
```text
remove duplicates by id, clean trim name, clean normalize date join_date from "staff.csv" save to "clean_staff.csv"
```

**Preview (always masked on `nik`):**
```text
1 | Budi | 3201**** | active   | 2021-03-15 | '=HYPERLINK("http://evil")
2 | Siti | 3201**** | inactive | 2022-07-04 | ok
```

**After (`output/clean_staff.csv`):**
- Duplicate rows removed deterministically, whitespace trimmed, dates standardized to ISO-8601 (`2021-03-15`, `2022-07-04`), and formula cells neutralized (`'=HYPERLINK(...)`)—with a verifiable hash-chained entry appended to `audit.log`.

---

## Quickstart & Installation

See the **[1-Page Non-Technical Quickstart Guide](docs/quickstart.md)**, **[Project Wiki](https://github.com/ardenpratamamaskuri404/Rowforge/wiki)**, and **[CHANGELOG](CHANGELOG.md)**.

### Option A: Download Prebuilt Desktop App (Windows / macOS / Linux)
1. Download the archive or wheel for your OS from **[GitHub Releases (`v1.0.0`)](https://github.com/ardenpratamamaskuri404/Rowforge/releases/tag/v1.0.0)**.
2. Verify integrity using the published checksums & SBOM:
   ```bash
   sha256sum -c SHA256SUMS.txt
   ```
3. Run the bundled desktop executable (or `rowforge gui` from terminal).

### Option B: Build & Run from Source (Python 3.11+ & Rust Toolchain)
```bash
pip install ".[gui]"
maturin develop --release --manifest-path crates/rf-py/Cargo.toml
rowforge gui
```

### Signed Workflow Recipes & CLI
```bash
rowforge recipe keygen --algorithm ed25519
rowforge validate 'from "staff.csv" where city = "Jakarta" save to "jkt.xlsx"' --policy policy.toml
rowforge dry-run  'from "staff.csv" where city = "Jakarta" save to "jkt.xlsx"' --policy policy.toml
rowforge recipe save monthly_jkt 'from "staff.csv" where city = "Jakarta" save to "jkt.xlsx"' monthly_jkt.rfr --policy policy.toml --key <secret_hex>
rowforge recipe run monthly_jkt.rfr --policy policy.toml --key <public_hex> --audit-log audit.log
rowforge audit verify audit.log
```

### Release Artifacts & Verification
Every tagged release publishes:
- Cross-platform wheels & standalone PyInstaller desktop bundles (**Linux**, **macOS**, **Windows**)
- **CycloneDX v1.5** (`*.cdx.json`) & **SPDX v2.3** (`*.spdx.json`) Software Bills of Materials (SBOMs)
- Combined **`SHA256SUMS.txt`** and GitHub **SLSA Build Provenance** attestations (`gh attestation verify`)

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
   -> [Rust]   Executor (Apache Arrow streaming RecordBatches)
   -> [Rust]   Atomic Writer (1 clean file + formula sanitization + optional watermark/encryption)
   -> [Rust]   Hash-Chained Audit Log
```

---

## Documentation Index

Start with [docs/README.md](docs/README.md) for the full documentation map and build order:

| Folder | Key Documents |
|--------|---------------|
| **Product** | [Vision & Scope](docs/product/vision-and-scope.md) · [PRD (v1.0)](docs/product/prd.md) · [Roadmap (v1 → v3)](docs/product/roadmap-v1-to-v3.md) |
| **Architecture** | [Rust + Python Architecture](docs/architecture/rust-python-architecture.md) · [Command Engine](docs/architecture/command-engine.md) · [Data Pipeline & Output](docs/architecture/data-pipeline-and-output.md) · [Tech Stack & Dependencies](docs/architecture/tech-stack-and-dependencies.md) |
| **Security** | [Security Architecture & `policy.toml`](docs/security/security-architecture.md) · [SECURITY.md](SECURITY.md) |
| **Design** | [Desktop UI/UX Design (PySide6)](docs/design/ui-ux-design.md) |
| **Engineering** | [Project Structure & Stages 0–7](docs/engineering/project-structure-and-stages.md) · [Testing & Release Gates](docs/engineering/testing-and-release.md) |

### Language-Specific Command & Prompt Files
- **Commands**: [English (`commands-en.md`)](docs/commands/commands-en.md) | [Indonesian (`commands-id.md`)](docs/commands/commands-id.md)
- **Stage Prompts**: [English (`stage-prompts-en.md`)](docs/engineering/stage-prompts-en.md) | [Indonesian (`stage-prompts-id.md`)](docs/engineering/stage-prompts-id.md)

---

## Security & Contributing

- **Vulnerability reports**: Please read [SECURITY.md](SECURITY.md) and use GitHub Private Vulnerability Reporting—never open public issues for security bugs.
- **Contributing**: See [CONTRIBUTING.md](CONTRIBUTING.md) and our [Code of Conduct](CODE_OF_CONDUCT.md). `main` is protected; all changes must go through feature branches and Pull Requests with security checks passing.
- **License**: [Apache License 2.0](LICENSE) · [NOTICE](NOTICE)
