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

1. Commands containing `../` or absolute paths outside `input_dirs`/`output_dir` are rejected.
2. XLSX/ZIP inputs exceeding `max_decompress_ratio` are rejected before full inflation.
3. Input cell `=HYPERLINK(...)` or `+cmd|...` is neutralized with `'` in written outputs.
4. Macro-enabled files (`.xlsm`, `.xlsb`, `.xls`) are rejected by default.
5. Full exports without `admin` permission or above `max_export_rows` are blocked.
6. Modifying, deleting, or inserting a single line in the audit log is detected by `audit verify`.
7. Dependency tree (`Cargo.lock` & source) contains zero networking crates or `eval`/`subprocess` calls.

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

1. Tag release using Semantic Versioning (`vX.Y.Z`) and generate changelog.
2. Automated cross-platform builds:
   - Windows (`.exe` / installer)
   - macOS (`.app` / `.dmg`)
   - Linux (`AppImage` / Python wheel)
3. Publish SHA-256 checksums and release signatures.
4. Attach CycloneDX/SPDX Software Bill of Materials (SBOM).
5. Include a 1-page quickstart guide for non-technical users.
