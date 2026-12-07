<p align="center">
  <img src="assets/rowforge-banner.jpg" alt="Rowforge — Local-first data processing from plain commands" width="100%" />
</p>

# <img src="assets/rowforge-logo.jpg" alt="Rowforge Logo" width="34" align="absmiddle" /> Rowforge `v1.0.1`

> **Release `v1.0.1`** · **Zero-Network Rust Core (`#![forbid(unsafe_code)]`)** · **PySide6 Desktop GUI + Typer CLI** · **[1-Page Quickstart](docs/quickstart.md)** · **[Wiki](https://github.com/ardenpratamamaskuri404/Rowforge/wiki)** · **[Changelog](CHANGELOG.md)**

**Describe the job. Get clean data. Entirely offline.**

Rowforge is a deterministic, **non-AI** data processing workbench built with a **Rust** core (`Apache Arrow / arrow-rs`, `parquet`, `calamine`, `rust_xlsxwriter`) and a thin **Python** interface (`PyO3`, `Typer`, `PySide6`). Users write plain structured commands in **English** or **Indonesian**, review Rowforge's plain-language explanation (`"I understand: ..."` / `"Saya paham: ..."`) and a **20-row masked preview**, and export **one clean output file** atomically on their own machine—with zero cloud uploads and a tamper-evident audit log.

---

## Table of Contents

- [Why Rowforge?](#why-rowforge)
- [Installation Guide (Complete)](#installation-guide-complete)
- [Complete Usage Guide](#complete-usage-guide)
  - [1. Workspace & Security Policy Setup](#1-workspace--security-policy-setup)
  - [2. Desktop GUI (`rowforge gui`)](#2-desktop-gui-rowforge-gui)
  - [3. Command-Line Interface (`rowforge`)](#3-command-line-interface-rowforge)
  - [4. Signed Workflow Recipes (`.rfr`)](#4-signed-workflow-recipes-rfr)
- [Before & After Example](#before--after-example)
- [How the System Works (Architecture & Pipeline)](#how-the-system-works-architecture--pipeline)
- [Security Model & Public Verification](#security-model--public-verification)
- [Documentation Index & Wiki](#documentation-index--wiki)
- [Security & Contributing](#security--contributing)

---

## Why Rowforge?

- **Deterministic, not AI**: Identical input + identical command = identical byte-for-byte output every time. No AI guesswork or silent column assumptions.
- **Built for large datasets**: Streamed and columnar execution via Apache Arrow (`arrow-rs`) + Parquet handles large spreadsheets in seconds with low memory overhead.
- **100% offline & zero network**: Zero networking crates (`reqwest`, `hyper`, `tokio`, `std::net`, etc.) in `Cargo.lock` and zero network/shell/dynamic-exec APIs in `python/`—verified automatically in CI.
- **Defense-in-depth security**:
  - Rust (`#![forbid(unsafe_code)]`) is the sole gateway to raw data files; Python never reads or writes raw datasets directly.
  - Strict workspace sandboxing (`PathGuard`) rejects `../`, symlinks, NTFS junctions, Windows UNC paths (`\\server\share`), and reserved Windows device names (`CON`, `NUL`, etc.).
  - Macro-enabled Excel files (`.xlsm`, `.xlsb`, `.xls`) and disguised `vbaProject.bin` payloads are blocked by default.
  - Pre-flight ZIP/XML decompression caps block ZIP bombs before inflation.
  - Output spreadsheets automatically sanitize spreadsheet formula prefixes (`=`, `+`, `-`, `@`, tab, CR).
  - RBAC roles (`viewer`, `operator`, `admin`), sensitive column masking (`nik`, `phone`, `email`), hidden XLSX watermarks, optional `age` encryption, Ed25519/HMAC-SHA256 `.rfr` signed recipes, and SHA-256 hash-chained audit logs.

---

## Installation Guide (Complete)

### Method 1: Prebuilt Standalone Desktop App (Recommended for End Users)

Prebuilt bundles include Python, PySide6 Desktop GUI, and the compiled Rust `rowforge_core` engine with **no Rust or Python setup required**.

1. Download the package for your operating system from **[GitHub Releases (`v1.0.1`)](https://github.com/ardenpratamamaskuri404/Rowforge/releases/tag/v1.0.1)**:
   - **Windows (`x86_64`)**: `rowforge-desktop-windows-x86_64.zip`
   - **macOS (`arm64`)**: `rowforge-desktop-macos-arm64.tar.gz`
   - **Linux (`x86_64`)**: `rowforge-desktop-linux-x86_64.tar.gz`
2. *(Recommended)* Verify file checksums and SLSA provenance:
   ```bash
   # Linux / macOS
   sha256sum -c SHA256SUMS.txt

   # Windows (PowerShell)
   Get-FileHash .\rowforge-desktop-windows-x86_64.zip -Algorithm SHA256

   # Optional: Verify GitHub SLSA Build Provenance
   gh attestation verify rowforge-desktop-windows-x86_64.zip --repo ardenpratamamaskuri404/Rowforge
   ```
3. Extract the archive and launch:
   - **Windows**: Extract the `.zip` and double-click `rowforge.exe` (opens the Desktop GUI) or invoke CLI subcommands in terminal (`.\rowforge.exe --help`).
   - **macOS / Linux**:
     ```bash
     tar -xzf rowforge-desktop-*.tar.gz
     ./rowforge        # Double-click or run with no arguments to open GUI
     ./rowforge --help # Run with flags/subcommands for CLI
     ```
   > **Linux runtime note**: Qt 6 requires system OpenGL/font libraries (`libegl1`, `libgl1`, `libxkbcommon0`, `libdbus-1-3`, `libfontconfig1`).

---

### Method 2: Install Python Wheel (`pip`)

Use this if you have **Python 3.11+** and want `rowforge` + `rowforge gui` directly inside an environment.

1. Download the wheel (`.whl`) matching your OS and Python version from Releases (`v1.0.1`) and install:
   ```bash
   # CLI only
   pip install rowforge-1.0.1-*.whl

   # CLI + PySide6 Desktop GUI
   pip install rowforge-1.0.1-*.whl "PySide6-Essentials>=6.8,<7.0"
   ```
2. Verify installation:
   ```bash
   rowforge version
   # -> rowforge 1.0.1 (rust core 1.0.1)
   ```

---

### Method 3: Offline Docker / OCI Package (GitHub Packages)

Run the containerized Rowforge CLI cleanly with zero network access (`--network=none`) and verify its SLSA provenance:
```bash
gh attestation verify oci://ghcr.io/ardenpratamamaskuri404/rowforge:1.0.1 --owner ardenpratamamaskuri404
docker pull ghcr.io/ardenpratamamaskuri404/rowforge:1.0.1
docker run --rm --network=none -v "$PWD:/workspace" ghcr.io/ardenpratamamaskuri404/rowforge:1.0.1 \
  run 'from "staff.csv" where city = "Jakarta" save to "jkt.xlsx"' --policy /workspace/policy.toml
```

---

### Method 4: Build & Install from Source (Developers / Contributors)

**Prerequisites:**
- **Rust toolchain** (`1.88+` stable via `rustup`)
- **Python 3.11+** (tested on Python 3.13)
- **Git** and C linker (GCC/Clang on Linux/macOS, MSVC or MinGW-w64 on Windows)

```bash
git clone https://github.com/ardenpratamamaskuri404/Rowforge.git
cd Rowforge

python -m venv .venv
# Linux/macOS:
source .venv/bin/activate
# Windows (PowerShell):
# .\.venv\Scripts\Activate.ps1

pip install --upgrade pip
pip install ".[gui,dev]"
maturin develop --release --manifest-path crates/rf-py/Cargo.toml

# Verify CLI, Rust core, and tests
rowforge version
cargo test --workspace
QT_QPA_PLATFORM=offscreen pytest -v
```

---

## Complete Usage Guide

### 1. Workspace & Security Policy Setup

Rowforge enforces strict directory sandboxing so commands can **never** read system files or write outside your designated output folder.

- **In Desktop GUI (`rowforge gui`)**: First launch automatically provisions `~/RowforgeWorkspace/` with:
  - `input/` — authorized input folder for `.xlsx`, `.csv`, `.tsv`, `.parquet`
  - `output/` — clean processed output files (`.xlsx`, `.csv`, `.parquet`, optional `.age`) and `*-issues.csv`
  - `recipes/` — saved signed `.rfr` workflow recipes
  - `policy.toml` — workspace security rules (placed *outside* `input/` and `output/`)
  - `audit.log` — SHA-256 hash-chained log of every run
- **In CLI**: Create a `workspace/` directory, place `policy.toml` (copied from [policy.example.toml](policy.example.toml)) next to `input/`, `output/`, and `recipes/` (*never* inside `input/` or `output/`), and validate it:
  ```bash
  rowforge validate-policy policy.toml
  ```

Key `policy.toml` settings you can customize:
- `[roles]`: `active_role = "viewer" | "operator" | "admin"` (`viewer` previews only, `operator` exports masked rows up to `max_export_rows`, `admin` can unmask/modify policy).
- `[export]`: `mask_columns = ["national_id", "nik", "phone", "no_hp", "email"]`, `watermark = true`, `require_confirmation_over_rows = 100_000`.
- `[encryption]`: Enable `age` public-key or passphrase encryption on output files.
- `[recipes]`: `require_signature = true`, `signing_algorithm = "ed25519" | "hmac-sha256"`.

---

### 2. Desktop GUI (`rowforge gui`)

Launch the desktop interface:
```bash
rowforge gui
# Optional flags:
# rowforge gui --workspace ./my_workspace --lang id
```

**Step-by-step workflow in the GUI:**
1. **Home Screen**: Drag and drop a `.csv`, `.xlsx`, `.tsv`, or `.parquet` file, click **Choose File**, or click **Try Sample Messy Dataset (500 rows)** to generate synthetic test data locally.
   - If you select a file outside `input/`, Rowforge prompts cleanly to copy a working copy into `workspace/input/`.
   - Attempting to drop `.xlsm` / `.xlsb` / `.xls` is immediately blocked with a clear warning.
2. **Left Panel (Data & Quality)**: Inspect row/column totals, null & duplicate counts, and detected columns (`🔒` marks columns masked by policy). Clicking any column name inserts it at your cursor in the command editor.
3. **CommandBox & `+ Add step`**: Type plain **English** or **Indonesian** commands with live keyword/column autocomplete, syntax highlighting, and `Up`/`Down` command history—or click **`+ Add step`** to assemble steps visually via dropdowns.
4. **UnderstandCard & Masked Preview**: As you type, Rust parses and previews up to **20 masked rows** (`3201****` on sensitive columns) in `< 1s` inside a background worker thread—showing `"I understand: ..."` (or `"Saya paham: ..."`). If a column name is ambiguous or has a typo, clickable candidate buttons (`Which column did you mean?`) let you pick the exact column.
5. **Run, Undo & Result Summary**: Click **`▶ Run`** (`Ctrl+Enter`). Results show rows in/out, sanitized formula cells, `[ Open File ]`, `[ Open Folder ]`, `[ Save Recipe ]`, and any `<output>-issues.csv` quarantine report. Press `Ctrl+Z` to undo and safely delete an unconsumed output file.
6. **Secondary Tabs**:
   - **Recipes**: Generate Ed25519 keys, verify signatures, and execute `.rfr` workflows.
   - **History**: Inspect redacted command history and click **Verify Log Integrity** (triggers a high-visibility red alert banner if even 1 byte of `audit.log` was altered).
   - **Settings**: Switch **Light / Dark / System** themes, scale font size (`100%–150%`), switch UI/command language (`EN` / `ID`), and *(when `active_role = "admin"`)* edit `policy.toml` security controls.

**Keyboard Shortcuts:**
| Shortcut | Action | Shortcut | Action |
|----------|--------|----------|--------|
| `Ctrl+O` | Open input file | `Ctrl+Z` | Undo last run (delete unconsumed output) |
| `Ctrl+Enter` | Execute command | `Ctrl+H` | Open Audit History tab |
| `Ctrl+L` | Focus CommandBox | `F1` | Open Help & Command Dictionary |
| `Ctrl+S` | Save command as `.rfr` recipe | `Esc` | Cancel running task / close dialog |

---

### 3. Command-Line Interface (`rowforge`)

```bash
# Inspect file quality & schema safely without writing anything
rowforge inspect input/staff.csv --policy policy.toml

# Validate syntax, column resolution, and policy permissions
rowforge validate 'from "staff.csv" where city = "Jakarta" save to "jkt.xlsx"' --policy policy.toml --lang en

# Dry-run: print "I understand: ..." and 20-row masked preview table
rowforge dry-run 'from "staff.csv" where city = "Jakarta" save to "jkt.xlsx"' --policy policy.toml --lang en

# Execute deterministically and record hash-chained audit entry
rowforge run 'from "staff.csv" where city = "Jakarta" save to "jkt.xlsx"' \
  --policy policy.toml --lang en --audit-log audit.log

# Resolve ambiguous columns explicitly in automation
rowforge run 'from "staff.csv" where nm = "Ani" save to "ani.csv"' \
  --policy policy.toml --confirm-column "nm=full_name" --audit-log audit.log

# Indonesian (--lang id) pipeline
rowforge run 'hapus duplikat berdasarkan nik, rapikan tanggal tgl_masuk dari "pegawai.csv" simpan ke "bersih.xlsx"' \
  --policy policy.toml --lang id --audit-log audit.log

# Security diagnostics & audit chain verification
rowforge security check --policy policy.toml --audit-log audit.log
rowforge security keygen            # Generate age X25519 recipient + identity keypair
rowforge audit verify audit.log     # Exit non-zero immediately if tampered
```

*(Add `--json` to `validate`, `dry-run`, `run`, `security check`, and `recipe` commands for machine-readable JSON automation.)*

---

### 4. Signed Workflow Recipes (`.rfr`)

Save vetted commands as cryptographically sealed `.rfr` files inside `workspace.recipe_dir` so teams can re-run repeatable pipelines safely:

```bash
# 1. Generate a signing keypair (ed25519 or hmac-sha256)
rowforge recipe keygen --algorithm ed25519

# 2. Save a canonical, AST-hashed & signed recipe
rowforge recipe save monthly_jkt \
  'from "staff.csv" where city = "Jakarta" sort by id asc save to "jkt.xlsx"' \
  monthly_jkt.rfr --policy policy.toml --lang en --key <secret_hex_or_file>

# 3. Verify signature & AST digest before running (rejects any tampering)
rowforge recipe verify monthly_jkt.rfr --policy policy.toml --key <public_hex_or_file>

# 4. Execute deterministically (add --dry-run to preview without writing)
rowforge recipe run monthly_jkt.rfr --policy policy.toml --key <public_hex_or_file> --audit-log audit.log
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

**Preview (sensitive column `nik` masked):**
```text
1 | Budi | 3201**** | active   | 2021-03-15 | '=HYPERLINK("http://evil")
2 | Siti | 3201**** | inactive | 2022-07-04 | ok
```

**After (`output/clean_staff.csv`):**
- Duplicate rows removed deterministically, whitespace trimmed, regional dates normalized to ISO-8601 (`2021-03-15`, `2022-07-04`), and formula payloads neutralized (`'=HYPERLINK(...)`)—with a verifiable hash-chained entry appended to `audit.log`.

---

## How the System Works (Architecture & Pipeline)

Rowforge separates **untrusted UI presentation** (Python) from **all data processing, cryptography, and filesystem access** (Rust):

```text
  [1] User Input (EN / ID Command or .rfr Recipe)
       │  via Typer CLI or PySide6 Desktop GUI (QThreadPool workers)
       ▼
  [2] PyO3 FFI Bridge (crates/rf-py -> module `rowforge_core`)
       │  Python passes only strings & file paths; never reads raw rows
       ▼
  [3] Lexer & Deterministic AST Parser (rf-core: lexer.rs, parser.rs)
       │  Tokenizes EN/ID synonyms into a strict whitelisted CommandAst
       │  (rejects BiDi Trojan-Source control chars & arbitrary code)
       ▼
  [4] Security Sandbox & Policy Enforcement (rf-security: policy.rs, path_guard.rs)
       │  • Loads policy.toml (and detached Ed25519 signature if enforced)
       │  • Canonicalizes paths inside input_dirs / output_dir / recipe_dir
       │  • Blocks traversal, symlinks, UNC shares, reserved devices, .xlsm/.xlsb macros
       │  • Verifies ZIP bomb decompression & entry limits before parsing
       ▼
  [5] Column Binding & Execution Planner (rf-core: schema.rs, planner.rs)
       │  • 3-tier matching: Exact -> Normalized -> Fuzzy (never guesses silently;
       │    halts with ColumnNeedsConfirmation candidates if ambiguous)
       │  • Validates filter/clean/join/aggregate types against actual Arrow schema
       │  • Emits human-readable explanation ("I understand: ...") + 20 masked preview rows
       ▼
  [6] Apache Arrow Columnar Executor (rf-core: executor.rs, ops.rs)
       │  • Streams Arrow RecordBatches through filter, split, deduplicate, clean
       │    (isolating invalid cells to *-issues.csv), sort, merge, join, summarize
       │  • Masks PII columns on unprivileged roles & enforces row threshold gates
       ▼
  [7] Formula-Safe Atomic Writer (rf-io: write.rs, rf-security: crypto.rs)
       │  • Neutralizes leading = + - @ \t \r cells against Excel formula injection
       │  • Writes via NamedTempFile -> atomic persist -> 0600 permissions
       │  • Injects optional hidden _rowforge_meta XLSX watermark & `age` encryption
       ▼
  [8] Tamper-Evident Audit Log (rf-security: audit.rs)
       │  • Redacts literal filter values touching mask_columns (e.g. nik = "[REDACTED]")
       │  • Appends SHA-256 hash-chained JSON line: H_n = SHA256(H_{n-1} || payload_n)
```

### Crate & Module Structure

| Component | Path | Responsibility |
|-----------|------|----------------|
| **Security Core** | [crates/rf-security](crates/rf-security) | `policy.toml` validation, `PathGuard`, masking, Ed25519/HMAC-SHA256/.rfr & `age` crypto, SHA-256 hash-chained audit log |
| **Hardened I/O** | [crates/rf-io](crates/rf-io) | CSV/TSV/XLSX/Parquet readers, ZIP bomb & macro blocking, quality profiler, formula-safe atomic writers, XLSX watermarks |
| **Command Engine** | [crates/rf-core](crates/rf-core) | EN/ID lexer & AST parser, 3-tier schema resolver, planner, Arrow streaming executor, `.rfr` recipe engine |
| **PyO3 Bridge** | [crates/rf-py](crates/rf-py) | Safe FFI functions exported to Python as `rowforge_core` |
| **Desktop & CLI** | [python/rowforge](python/rowforge) | Thin `Typer` CLI, `PySide6` Desktop GUI, QSS theme engine (`tokens.json`), EN/ID UI helpers |
| **Release Tooling** | [packaging](packaging) | PyInstaller bundle spec, unified launcher, CycloneDX 1.5 & SPDX 2.3 SBOM + `SHA256SUMS.txt` generator |

---

## Security Model & Public Verification

Rowforge is designed under a **Fail-Closed, Zero-Trust Input** security model so users and security reviewers can inspect and verify every guarantee independently.

### 1. Why Rowforge Blocks Certain Files & Behaviors (No Misunderstandings)

| Behavior Users Notice | Security Reason Behind It |
|-----------------------|---------------------------|
| **No telemetry, updates, or cloud login (`🔒 Offline`)** | Rowforge contains **zero networking crates** in Rust and **zero HTTP/socket APIs** in Python—proven by `cargo deny check` and regex hygiene checks in CI. Your data never leaves disk. |
| **Blocks `.xlsm`, `.xlsb`, and legacy `.xls`** | Macro-capable spreadsheets can execute hidden VBA malware. Rowforge uses pure-Rust `calamine` (data-only) and inspects ZIP entries to reject disguised `vbaProject.bin` payloads. Re-save trusted files as `.xlsx`. |
| **Rejects paths outside `input_dirs` / `output_dir`** | Prevents path traversal (`../`), symlink/junction escapes, Windows UNC shares (`\\server\share`), and device-name writes (`CON`, `NUL`). In the GUI, picking an external file prompts cleanly to copy it into `workspace/input/`. |
| **Asks `"Which column did you mean?"` on ambiguity** | Instead of AI-guessing, Rowforge refuses to run if two columns normalize identically or a typo only matches fuzzily, preventing accidental modification of the wrong financial/HR column. |
| **Masks columns (`3201****`) in preview & `issues.csv`** | Protects sensitive PII (`nik`, `national_id`, `phone`, `email`) from shoulder-surfing or leakage in unprivileged exports and quarantine files. Literal values on masked columns are redacted as `[REDACTED]` inside `audit.log`. |
| **Prefixes `'` before `=`, `+`, `-`, `@` cells** | Stops malicious spreadsheet formula injection (`=HYPERLINK(...)`, `+cmd\|...`) from executing when cleaned outputs are opened in Excel or LibreOffice. |
| **Rejects `.rfr` recipes with missing or invalid signatures** | Ensures saved automation workflows cannot be silently altered before re-execution (`Ed25519` or constant-time `HMAC-SHA256` over canonical AST SHA-256). |
| **Disables full export / policy edits for `viewer`/`operator`** | Enforces Role-Based Access Control (RBAC) in Rust (`rf-security`), not just disabled UI buttons; `policy.toml` must sit outside data folders and supports detached Ed25519 signing. |

### 2. Automated Verification Run on Every Change (CI Gates)

Every Pull Request and release is checked automatically in public GitHub Actions ([ci.yml](.github/workflows/ci.yml), [security.yml](.github/workflows/security.yml), and CodeQL):
- **Rust Memory & Supply-Chain Safety**: `#![forbid(unsafe_code)]`, `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test --workspace`, `cargo deny check`, and `cargo audit`.
- **Zero-Network / Zero-Dynamic-Code Hygiene**: Fails CI if networking crates, `std::process::Command`, `unsafe {}`, `eval(`, `exec(`, `pickle`, `subprocess`, `ctypes`, `requests`, or Unicode BiDi (Trojan Source) characters appear.
- **Python Strictness & Packaging**: `ruff check`, `mypy --strict`, `pytest -v` (including `pytest-qt`), `pip-audit --local`, and GitHub Dependency Review.
- **Release Integrity**: Cross-platform builds attach **CycloneDX v1.5** (`*.cdx.json`) and **SPDX v2.3** (`*.spdx.json`) SBOMs, `SHA256SUMS.txt`, fail-closed ClamAV antivirus scans, **Trivy** vulnerability & secret scans, and GitHub **SLSA Build Provenance** attestations for both release binaries and the GHCR OCI container image.

### 3. Verify Everything Locally Yourself

```bash
# Audit dependencies, Rust core, Python types, and security tests
cargo deny check && cargo audit
cargo test --workspace
ruff check python/ packaging/ tests/ && mypy python/ packaging/
QT_QPA_PLATFORM=offscreen pytest -v
pip-audit --local

# Verify local workspace policy and tamper-evident audit chain
rowforge security check --policy policy.toml --audit-log audit.log
rowforge audit verify audit.log

# Verify downloaded v1.0.1 release package & GHCR container authenticity
sha256sum -c SHA256SUMS.txt
gh attestation verify rowforge-desktop-*.tar.gz --repo ardenpratamamaskuri404/Rowforge
gh attestation verify oci://ghcr.io/ardenpratamamaskuri404/rowforge:1.0.1 --owner ardenpratamamaskuri404
```

---

## Documentation Index & Wiki

- **Online Wiki**: **[Rowforge GitHub Wiki](https://github.com/ardenpratamamaskuri404/Rowforge/wiki)**
- **Quickstart**: [1-Page Quickstart Guide](docs/quickstart.md) · [Changelog](CHANGELOG.md)
- **Full Repo Docs**: [docs/README.md](docs/README.md)

| Folder | Key Documents |
|--------|---------------|
| **Product** | [Vision & Scope](docs/product/vision-and-scope.md) · [PRD (v1.0)](docs/product/prd.md) · [Roadmap (v1 → v3)](docs/product/roadmap-v1-to-v3.md) |
| **Architecture** | [Rust + Python Architecture](docs/architecture/rust-python-architecture.md) · [Command Engine](docs/architecture/command-engine.md) · [Data Pipeline & Output](docs/architecture/data-pipeline-and-output.md) · [Tech Stack & Dependencies](docs/architecture/tech-stack-and-dependencies.md) |
| **Security** | [Security Architecture & `policy.toml`](docs/security/security-architecture.md) · [SECURITY.md](SECURITY.md) |
| **Design** | [Desktop UI/UX Design (PySide6)](docs/design/ui-ux-design.md) |
| **Engineering** | [Project Structure & Stages 0–7](docs/engineering/project-structure-and-stages.md) · [Testing & Release Gates](docs/engineering/testing-and-release.md) |
| **Commands** | [English (`commands-en.md`)](docs/commands/commands-en.md) · [Indonesian (`commands-id.md`)](docs/commands/commands-id.md) |

---

## Security & Contributing

- **Vulnerability reports**: Read [SECURITY.md](SECURITY.md) and report via GitHub Private Vulnerability Reporting—never open public issues for security bugs.
- **Contributing**: See [CONTRIBUTING.md](CONTRIBUTING.md) and [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md). `main` is protected; all changes require feature branches, Pull Requests, and green security/lint/test gates.
- **License**: [Apache License 2.0](LICENSE) · [NOTICE](NOTICE)
