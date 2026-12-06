# Project Structure and Build Stages (v1.0.0)

## Repository Layout

```text
Rowforge/
├── Cargo.toml                     # Rust workspace manifest
├── crates/
│   ├── rf-core/                   # Engine: lexer, parser, schema, validator, planner, executor
│   ├── rf-io/                     # Hardened CSV/TSV/XLSX/Parquet readers & atomic writers
│   ├── rf-security/               # policy.toml, path guard, masking, watermark, crypto, audit log
│   └── rf-py/                     # PyO3 bindings -> Python module `rowforge_core`
├── pyproject.toml                 # Maturin + Python package configuration
├── python/
│   └── rowforge/
│       ├── __init__.py
│       ├── cli.py                 # Typer CLI (`run`, `dry-run`, `validate`, `recipe`, `audit`)
│       ├── recipes.py             # Signed .rfr recipe helpers
│       └── gui/                   # PySide6 desktop app & tokens.json
├── policy.example.toml            # Documented default security policy
├── samples/                       # Synthetic messy sample datasets (no real PII)
├── tests/
│   ├── unit/
│   ├── integration/
│   ├── security/
│   └── fuzz/
├── docs/                          # Structured docs (product/, architecture/, security/, commands/, design/, engineering/)
├── SECURITY.md
├── LICENSE                        # Apache-2.0
├── README.md
└── .github/
    ├── dependabot.yml
    ├── pull_request_template.md
    ├── ISSUE_TEMPLATE/
    └── workflows/
```

## Build Stages (v1.0.0 Stable)

*(For the long-term v1.0 -> v2.0 -> v3.0 product evolution, see [roadmap-v1-to-v3.md](../product/roadmap-v1-to-v3.md).)*

| Stage | Scope | Estimate |
|-------|-------|----------|
| **0. Foundation** | Rust + Python workspace (`maturin`), CI gates, `policy.example.toml` + loader, hash-chained audit log | 1 week |
| **1. Safe Read/Write** | CSV/TSV/XLSX/Parquet readers, size & decompression caps, `.xlsm` rejection, quality report, formula-safe atomic writers | 1–2 weeks |
| **2. Command Engine v1** | Lexer & parser (`en`/`id`): `source`, `filter`, `columns`, `sort`, `save` + `"I understand"` + 20-row masked preview | 2 weeks |
| **3. Advanced Operations** | `split` (year/column/N rows), `deduplicate`, `clean`, `merge` (folder & join), `summarize` + property tests & benchmarks | 2 weeks |
| **4. Advanced Security** | Column masking, watermarks, RBAC roles, export thresholds, `age` encryption, OS network sandbox, fuzzing, zero-net CI check | 2 weeks |
| **5. Recipes & Final CLI** | Signed `.rfr` recipes, final `Typer` CLI (`run`, `dry-run`, `validate`, `recipe`, `audit verify`), determinism checks | 1 week |
| **6. Desktop GUI** | `PySide6` workspace, `CommandBox` autocomplete/highlighting, masked `PreviewTable`, recipes, audit viewer, policy settings, `pytest-qt` | 2–3 weeks |
| **7. Release** | Cross-platform builds (Windows/macOS/Linux), SHA-256 checksums, SBOM, 1-page quickstart, final security audit | 1–2 weeks |

## Definition of Done (Per Stage)

A stage is complete only when:
1. All unit, integration, and security tests pass via Pull Request into `main`.
2. Stage performance benchmarks meet targets (from Stage 3 onward).
3. The stage security checklist passes (`cargo audit`, `cargo deny`, `pip-audit`, Dependency Review).
4. Documentation and `docs/` specifications are updated to match the implementation.

## Open Source Strategy

- **License**: Apache License 2.0 (matching `LICENSE`).
- **Contributor-friendly**: `good first issue` labels for synonym packs, domain command templates (HR, finance, warehouse), and regional date formats.
- **Synthetic samples**: `samples/` provides realistic messy test files with before/after outputs—strictly synthetic data, zero real PII.
- **Private vulnerability reporting**: Enabled via GitHub Security Advisories (`SECURITY.md`).
