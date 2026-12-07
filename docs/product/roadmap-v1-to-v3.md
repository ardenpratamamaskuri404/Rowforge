# Product & Release Roadmap (v1.0 → v3.0)

Rowforge is designed as a long-lived, high-reliability local data platform. Because **v1.0.0** already carries a rich, production-grade feature set, the roadmap separates **v1.0 Stable** (core workbench, security, CLI, and GUI) from **v2.0** (power automation & ecosystem) and **v3.0** (extreme local scale & sandboxed extensibility).

Every major version preserves Rowforge's non-negotiable invariants: **100% offline, deterministic (non-AI), Rust-gated data access, and verifiable auditability.**

---

## Release Overview

| Version | Theme | Target Milestone |
|---------|-------|------------------|
| **v1.0.0 (Stable)** | Complete Deterministic Workbench, Security Baseline, CLI & Desktop GUI | Stages 0–7 (Initial GA Release) |
| **v2.0.0** | Multi-Step Automation, Advanced Analytics & Enterprise Governance | Post-GA Ecosystem Expansion |
| **v3.0.0** | 10M+ Row Out-of-Core Engine, Sandboxed WASM Plugins & Visual Flow Builder | High-Scale Platform Evolution |

---

## v1.0.0 — Stable Release (Core Workbench)

> **Goal:** Deliver a complete, rock-solid offline workbench replacing manual Excel work for 90% of day-to-day filtering, splitting, cleaning, merging, and summarizing tasks.

- **Build Phases**: Executed sequentially across **Stages 0–7** (see [project-structure-and-stages.md](../engineering/project-structure-and-stages.md)).
- **Core Capabilities**:
  - Hardened I/O for `.xlsx`, `.csv`, `.tsv`, `.parquet` (ZIP bomb caps, macro rejection, formula sanitization, atomic writes).
  - Bilingual deterministic command parser (`en` & `id`) with 11 core intents, 3-tier + fuzzy column confirmation, `"I understand: ..."` explanation, and 20-row masked preview.
  - Apache Arrow (`arrow-rs`) streaming execution targeting 500k–1M row datasets under 2 GB RAM.
  - Full security suite: `policy.toml`, workspace sandboxing, RBAC (`viewer`/`operator`/`admin`), sensitive column masking, hidden `.xlsx` watermarks, optional `age` encryption, signed `.rfr` recipes, and SHA-256 hash-chained audit logs.
  - `Typer` CLI + `PySide6` Desktop GUI (light/dark tokens, virtualized preview, recipe manager, audit verifier).
  - Cross-platform release bundles (Windows/macOS/Linux), SHA-256 checksums, SBOM, and 1-page quickstart.

### Post-v1.0 Patch Track (`v1.0.x` / `v1.1.x`)
- Expand EN/ID synonym dictionaries from real user usability testing (`09` / [ui-ux-design.md](../design/ui-ux-design.md)).
- Add regional date/currency parsers and polish `.xlsx` formatting presets.
- Harden OS network sandbox wrappers (Linux `unshare`, Windows AppContainer, macOS sandbox profile).

---

## v2.0.0 — Power Automation & Ecosystem

> **Goal:** Turn Rowforge from a single-command workbench into a repeatable local automation suite with richer analytics, local format coverage, and enterprise policy tooling—still 100% offline.

### 1. Multi-Step Workflows & Local Batch Automation
- **Chained Command Scripts & Variables**: Support named intermediate steps in a single script/recipe (e.g., load two inputs -> clean both -> join -> split -> summarize).
- **Local Folder Watcher & Offline Scheduler**: Optional local daemon/CLI trigger to automatically process newly dropped files in an authorized `input_dirs` inbox using a signed `.rfr` recipe.

### 2. Expanded Deterministic Operations
- **Cross-File Diff / Reconciliation**: Compare two spreadsheets (`compare old.xlsx with new.xlsx by id`) and emit a clean diff report (added, removed, changed rows/columns).
- **Pivot / Unpivot & Window Calculations**: Deterministic `pivot`, `unpivot`, running totals, and rank-over-partition intents.
- **Structured Pattern Extraction**: Safe, linear-time (ReDoS-immune, `regex-automata` / deterministic finite automata) text extraction & validation without backtracking risk.
- **Report Styling Templates**: Reusable `.xlsx` corporate header/theme templates (logos, column currency presets, summary KPI sheet).

### 3. Ecosystem & Additional Local Formats
- **Community Language & Domain Packs**: Versioned, hash-verified TOML packs for additional command languages and industry templates (HR, Finance, Logistics, Healthcare).
- **New Local File Readers**: `.ods` (LibreOffice Calc), `.jsonl` / NDJSON, and read-only local SQLite / DuckDB file extraction (strictly local file paths, zero network).

### 4. Enterprise Governance Upgrades
- **OS Keychain / Hardware-Backed Signing**: Store `.rfr` signing keys in Windows DPAPI/CNG, macOS Keychain, or Linux Secret Service.
- **Compliance Audit Exports**: Export verified audit trails as signed PDF/CSV compliance bundles with chain-verification proofs.

---

## v3.0.0 — High-Scale Local Engine & Sandboxed Extensibility

> **Goal:** Handle multi-million-row enterprise workloads on standard laptops and allow safe third-party custom transforms without compromising Rowforge's zero-trust security model.

### 1. Out-of-Core 10M+ Row Engine
- **Disk-Spilled Streaming & Partitioned Staging**: Automatic Parquet-backed temporary spill directories inside a locked workspace cache so 10M+ row joins, sorts, and aggregations complete reliably on 8 GB RAM machines.
- **Parallel Multi-File Ingestion**: Parallelized ingestion and schema validation across hundreds of branch files with deterministic merge ordering.

### 2. Sandboxed WASM Custom Transforms (Zero-Trust Plugins)
- **Signed WASM Transform Modules (`wasmtime`)**: Allow organizations to run custom deterministic row/column logic (e.g., local tax rules, custom checksum validators) compiled to WebAssembly.
- **Strict Capability Sandbox**: WASM modules receive **zero filesystem, zero network, zero clock/env access**, plus strict memory and CPU fuel caps—eliminating arbitrary Python/shell plugin risks.

### 3. Visual Flow Canvas (Bidirectional Sync with Text Commands)
- **Visual Node/Card Pipeline Builder** in PySide6: Drag-and-drop transformation steps that stay **1:1 synchronized** with Rowforge's plain text command syntax and AST—making complex multi-step `.rfr` workflows approachable for non-technical users without sacrificing inspectability.

### 4. Portable Air-Gapped Team Bundles (`.rfbundle`)
- **Signed & Encrypted Offline Bundles**: Package a `policy.toml` profile, signed `.rfr` recipes, custom formatting templates, and synthetic sample fixtures into one encrypted `.rfbundle` file for air-gapped teams and multi-branch distribution.
