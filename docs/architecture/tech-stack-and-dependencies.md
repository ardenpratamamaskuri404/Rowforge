# Tech Stack, Frameworks, and Dependencies

Rowforge is a **local-first desktop & CLI application** (no web server or cloud backend framework is required). All dependencies are selected for memory safety, streaming throughput, offline guarantees, and permissive licensing (`Apache-2.0` / `MIT`).

---

## 1. Frameworks & Core Runtimes

| Layer | Framework / Runtime | Purpose |
|-------|---------------------|---------|
| **Core Engine & I/O** | **Rust** (stable toolchain, 2021/2024 edition) | Memory-safe data engine, command parser, sandbox, cryptography |
| **DataFrame / Columnar Engine** | **Apache Arrow (`arrow-rs`) + `parquet`** | Streaming columnar filtering, sorting, joins, aggregations with zero networking crates |
| **FFI Bridge** | **PyO3** + **Maturin** | Compiles Rust crates into native Python extension module `rowforge_core` |
| **CLI Framework** | **Typer** (+ `Rich`) | Clean CLI (`run`, `dry-run`, `validate`, `recipe`, `audit`) |
| **Desktop GUI Framework** | **PySide6** (Qt 6 for Python) | Cross-platform native desktop GUI (`QMainWindow`, virtual tables, QSS theming) |

---

## 2. Rust Crates (`Cargo.toml`)

> **Strict Security Rule**: Zero networking crates (`reqwest`, `hyper`, `ureq`, `tokio`, `mio`, `socket2`, `object_store`, etc.) are permitted anywhere in the Rust dependency tree. Enforced by CI (`cargo-deny` + `security.yml`). *(Rowforge uses Apache Arrow `arrow-rs` + `parquet` directly rather than `polars`, because `polars >= 0.46` transitively pulls `tokio`/`object_store`/`reqwest`.)*

### Engine & Parsing (`rf-core`)
| Crate | Purpose |
|-------|---------|
| `arrow-array`, `arrow-schema`, `arrow-select`, `arrow-ord`, `arrow-cast` | Columnar `RecordBatch` execution (filtering, sorting, slicing, casting, joins, aggregations) |
| `chumsky` *(or `pest`)* | Deterministic grammar parser for EN/ID command packs -> AST |
| `strsim` | Fuzzy string similarity (Jaro-Winkler / Levenshtein) for column-name suggestions |
| `jiff` | Regional date parsing, UTC timestamps, and normalization |
| `serde` + `serde_json` | AST serialization and `.rfr` recipe encoding |
| `thiserror` | Structured, human-friendly error types |

### Safe File I/O (`rf-io`)
| Crate | Purpose |
|-------|---------|
| `calamine` | Pure-Rust XLSX/ODS reader (reads values/text only; never executes VBA macros or formulas) |
| `csv` | Streaming delimited CSV/TSV reader and formula-safe writer |
| `parquet` | Streaming Apache Parquet reader and writer |
| `rust_xlsxwriter` | Pure-Rust XLSX writer (frozen headers, column auto-fit, AutoFilter, hidden watermark sheets, formula-safe strings) |
| `zip` | Pre-parse ZIP inspection to enforce decompression ratio caps and block disguised `vbaProject.bin` macros |

### Security, Policy & Audit (`rf-security`)
| Crate | Purpose |
|-------|---------|
| `toml` | Parsing and validating `policy.toml` |
| `sha2` + `hex` | SHA-256 hash-chained audit logs (`audit.log`) and checksums |
| `ed25519-dalek` *(or `hmac`)* | Cryptographic signing and verification of `.rfr` recipes |
| `age` | Optional passphrase or public-key encryption for exported result files |
| `zeroize` | Safely wiping sensitive key/passphrase material from memory |

### Python Bindings (`rf-py`)
| Crate | Purpose |
|-------|---------|
| `pyo3` | Safe Rust-to-Python bindings (`rowforge_core`) |

### Rust Testing, Fuzzing & Security Tooling
| Crate / Tool | Purpose |
|--------------|---------|
| `proptest` | Property-based testing (row conservation & determinism invariants) |
| `criterion` | Performance benchmarks (100k / 500k / 1M row suites) |
| `cargo-fuzz` | LibFuzzer harnesses for command parser and file readers |
| `tempfile` | Isolated temporary directories for atomic write & security tests |
| `cargo-deny` | License compliance and dependency ban checks (e.g., blocking network crates) |
| `cargo-audit` | RustSec vulnerability advisory scanning |

---

## 3. Python Libraries & Tooling (`pyproject.toml`)

> **Strict Security Rule**: Python is a thin presentation layer only. `pickle`, `eval`, `exec`, and `subprocess` for command processing are forbidden.

| Package | Category | Purpose |
|---------|----------|---------|
| `maturin` | Build | Builds `rf-py` Rust crate into a Python wheel |
| `typer` | CLI | Command-line interface framework |
| `rich` | CLI | Readable terminal tables, previews, and progress bars |
| `PySide6` | GUI | Qt 6 desktop UI framework |
| `pytest` | Testing | Integration & CLI test runner |
| `pytest-qt` | GUI Testing | Automated Qt signal, shortcut, and workflow tests |
| `mypy` | Static Typing | Strict type checking across Python wrapper code |
| `ruff` | Linting / Formatting | Fast Python linter and formatter |
| `pip-audit` | Security | Python dependency vulnerability audit |
| `pyinstaller` *(Stage 7)* | Packaging | Standalone Windows `.exe` / macOS / Linux bundles |

---

## 4. Prerequisite Local Environment Tools

To start **Stage 0 (Foundation)** locally, ensure these tools are installed:
1. **Rust Toolchain** (`rustup`, `rustc`, `cargo`)
2. **Python 3.11+** (with `venv` / `pip`)
3. **Maturin** (`pip install maturin`)
4. **Git + GitHub CLI (`gh`)** (for feature-branch + Pull Request workflow)
5. **Security CLI tools** (`cargo install cargo-deny cargo-audit`, `pip install pip-audit ruff mypy pytest`)
