# Testing and Release Gates

## Testing Layers

| Layer | Tool | Coverage |
|-------|------|----------|
| Rust Unit Tests | `cargo test` | Lexer, parser, column matcher, validator, planner, each data operation |
| Property-Based Tests | `proptest` | Conservation invariants (e.g., `sum(split groups) == total rows`, deterministic repeats) |
| Fuzzing | `cargo-fuzz` | Command parser (EN & ID) and XLSX/CSV readers |
| Integration Tests | `pytest` | End-to-end CLI workflows with synthetic sample datasets |
| Security Suite | Dedicated tests | Path traversal, ZIP/XML bomb, formula injection, `.xlsm` macros, memory caps, tamper detection |
| Performance Benchmarks | `criterion` | 100k, 500k, and 1M row workloads |
| GUI Tests | `pytest-qt` | File open -> command -> preview -> execute user flows & keyboard navigation |

## Mandatory Security Tests (Automated in CI)

1. Commands containing `../`, symlinks, NTFS junctions, Windows UNC paths (`\\server\share`), or absolute paths outside `input_dirs`/`output_dir` are rejected.
2. XLSX/ZIP inputs exceeding `max_decompress_ratio`, `max_total_uncompressed_mb`, or `max_zip_entries` are rejected before full inflation.
3. Input cell `=HYPERLINK(...)` or `+cmd|...` is neutralized with `'` in written outputs (including `<output>-issues.csv`).
4. Macro-enabled files (`.xlsm`, `.xlsb`, `.xls`) are rejected by default.
5. Full exports without `admin` permission or above `max_export_rows` are blocked, and `mask_columns` literals are redacted from `audit.log` and error strings.
6. Modifying, deleting, or inserting a single line in the audit log is detected by `audit verify`.
7. Dependency tree (`Cargo.lock`, Rust crates, Python modules) contains zero networking crates, `std::process::Command`, `unsafe` blocks, `eval`/`subprocess`, or `pickle`.

## CI Quality Gates

Every Pull Request targeting `main` must pass:
- `cargo fmt --check`
- `cargo clippy --all-targets -- -D warnings`
- `cargo test --workspace`
- `cargo deny check` & `cargo audit`
- `ruff check` & `mypy`
- `pytest`
- `pip-audit` & GitHub Dependency Review
- Minimum **80% test coverage** on `rf-core` and `rf-security`

## Release Process

1. Tag release using Semantic Versioning (`vX.Y.Z`) and update [CHANGELOG.md](../../CHANGELOG.md).
2. Automated cross-platform builds (pinned GitHub Actions SHAs) in `.github/workflows/release.yml`:
   - Windows (`x86_64`): PyInstaller desktop bundle (`.zip`) + native Python/Rust wheel (`.whl`)
   - macOS (`arm64`): PyInstaller desktop bundle (`.tar.gz`) + native Python/Rust wheel (`.whl`)
   - Linux (`x86_64`): PyInstaller desktop bundle (`.tar.gz`), native wheel (`.whl`), and non-root OCI container (`ghcr.io/ardenpratamamaskuri404/rowforge`)
   *(Note: paid Authenticode EV / Apple Developer ID notarization require external commercial signing certificates; users verify binary origin via SLSA Build Provenance below.)*
3. Automated fail-closed CI security scans before publishing:
   - Fail-closed ClamAV antivirus scan (`clamscan -r --infected`) across all assembled release artifacts
   - Trivy vulnerability & secret scan (`aquasecurity/trivy-action`, failing on fixable `CRITICAL`/`HIGH`) across both release archives and the OCI container image
4. Publish `SHA256SUMS.txt` checksums and **SLSA Build Provenance** (`actions/attest-build-provenance`) for both release archives and the GHCR OCI container digest.
5. Attach CycloneDX v1.5 (`*.cdx.json`) and SPDX v2.3 (`*.spdx.json`) Software Bills of Materials (SBOMs).
6. Maintain a 1-page quickstart guide (`docs/quickstart.md`) for non-technical users.
