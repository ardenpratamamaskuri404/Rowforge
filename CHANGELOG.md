# Changelog

All notable changes to **Rowforge** are documented in this file.

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [1.0.1] - 2026-12-07

### Security & Release Hardening
- **Fail-Closed ClamAV Antivirus Gate**: Fixed `clamav-freshclam` daemon log-lock conflict on Ubuntu runners and removed silent fallback so `clamscan` strictly scans all release artifacts before publishing.
- **Trivy Vulnerability & Secret Scanning**: Added pinned `aquasecurity/trivy-action` scans across release filesystems (`assembled/`) and the GHCR OCI container image (blocking push on fixable `CRITICAL`/`HIGH` vulnerabilities or leaked secrets), plus Debian base upgrades inside `Dockerfile`.
- **OCI Container SLSA Build Provenance**: Enabled `actions/attest-build-provenance` (`push-to-registry: true`) on `ghcr.io/ardenpratamamaskuri404/rowforge` container digests (`gh attestation verify oci://...`).

## [1.0.0] - 2026-12-07

### Added
- **Stage 0 — Security Foundation & CI Gates**:
  - Rust workspace (`rf-security`, `rf-core`, `rf-io`, `rf-py`) enforcing `#![forbid(unsafe_code)]`, `clippy --all-targets -- -D warnings`, `cargo-deny`, `cargo-audit`, `ruff`, `mypy --strict`, `pip-audit`, and zero-network/zero-shell CI hygiene checks.
  - `policy.toml` configuration loader (`policy.example.toml`), canonical `PathGuard` blocking traversal/symlinks/UNC/reserved Windows device names, and SHA-256 hash-chained tamper-evident `audit.log` (`rowforge audit verify`).
- **Stage 1 — Safe File I/O & Formula Protection**:
  - Streaming CSV, TSV, XLSX (`calamine`), and Apache Parquet readers and atomic writers (`rust_xlsxwriter` with frozen headers, auto-fit columns, AutoFilter).
  - Pre-flight ZIP/XML bomb limits (`max_decompress_ratio`, `max_total_uncompressed_mb`, `max_zip_entries`), `.xlsm`/`.xlsb`/legacy `.xls` macro rejection, data quality profiler, and spreadsheet formula-injection neutralization (`=`, `+`, `-`, `@`).
- **Stage 2 — Bilingual Command Engine (`--lang en` / `--lang id`)**:
  - Deterministic tokenizer, AST parser, 3-tier exact/normalized/fuzzy column matcher (never guesses silently on ambiguity), type validator, plain-language `"I understand: ..."` / `"Saya paham: ..."` planner, 20-row masked preview (`rowforge plan`), and Apache Arrow streaming execution (`rowforge run`).
- **Stage 3 — Advanced Tabular Operations**:
  - `split` (by year/month/column/chunk size into multi-sheet XLSX or subfolder), `deduplicate`, `clean` (trim & regional date/number normalization isolating unparseable values to `<output>-issues.csv`), `merge folder`, two-table `join` (`inner` / `left`), and `summarize` (`sum`, `avg`, `count`, `min`, `max`), plus `proptest` invariants and `criterion` benchmarks.
- **Stage 4 — Advanced Security & Fuzzing**:
  - RBAC roles (`viewer`, `operator`, `admin`), export masking (`mask_columns`), `<output>-issues.csv` redaction, hidden XLSX tracking watermark (`_rowforge_meta`), row-count confirmation thresholds, `age` encryption (`rowforge security keygen`), detached `Ed25519` signed policy verification, and `cargo-fuzz` targets.
- **Stage 5 — Signed `.rfr` Recipes & Final CLI**:
  - Canonical AST SHA-256 + Ed25519 / constant-time HMAC-SHA256 `.rfr` workflow recipes with pre-execution tamper rejection, `dry-run`, `validate`, `recipe keygen/save/verify/run`, and byte-for-byte determinism across repeated runs.
- **Stage 6 — PySide6 Desktop GUI (`rowforge gui`)**:
  - Light/Dark/System QSS themes and scalable typography generated from `tokens.json`.
  - Onboarding empty home with drag-and-drop and 500-row synthetic messy sample dataset, split workspace with autocomplete + syntax-highlighted `CommandBox`, beginner `+ Add step` visual builder, `UnderstandCard` with inline ambiguity buttons, virtualized 20-row masked `PreviewTable`, cancellable `QThreadPool` workers, signed `.rfr` recipe manager, audit log tamper viewer, admin-gated policy settings, and keyboard shortcuts.
- **Stage 7 — Cross-Platform Release Pipeline**:
  - Multi-OS release workflow (Linux x86_64, macOS arm64, Windows x86_64) producing native wheels, PyInstaller desktop bundles, CycloneDX v1.5 & SPDX v2.3 SBOMs, `SHA256SUMS.txt`, SLSA build provenance, CHANGELOG, README before/after showcase, and 1-page non-technical quickstart guide.
