# Rowforge: Documentation Order

Rowforge is a **local-first, deterministic (non-AI)** data processing engine. Users write structured plain commands, the engine parses them via deterministic grammar rules, processes hundreds of thousands of rows offline, and writes **one clean output file** with layered, testable security.

## Reading & Build Order

| No | Document | Contents | Deliverable |
|----|----------|----------|-------------|
| 01 | `01-vision-and-scope.md` | Problem, target users, principles, explicit non-goals | Scope decisions |
| 02 | `02-architecture-rust-python.md` | Rust and Python boundary, crates, data flow | Module & boundary design |
| 03 | `03-command-engine.md` | Parser pipeline, AST, column matching, `.rfr` recipes | Engine specification |
| 04 | `04-security.md` | Threat model, `policy.toml`, anti-exfiltration, audit log | Security checklist |
| 05 | `05-data-pipeline-and-output.md` | Large reads, operations, clean-output rules, exceptions | Pipeline specification |
| 06 | `06-project-structure-and-roadmap.md` | Folder layout, Stages 0–7, Definition of Done | Engineering backlog |
| 07 | `07-testing-and-release.md` | Unit/property/fuzz tests, benchmarks, CI & release gates | Quality gates |
| 08 | `08-stage-prompts-en.md` / `08-stage-prompts-id.md` | Stage-by-stage implementation prompts (EN & ID) | Execution prompts |
| 09 | `09-ui-ux-design.md` | Desktop UI/UX (PySide6), tokens, shortcuts, accessibility | UI specification |
| 10 | `10-tech-stack-and-dependencies.md` | Frameworks, Rust crates, Python packages, security tools | Dependency blueprint |

### Language-Specific Command Dictionaries
- `commands-en.md` — English command grammar, keywords, synonyms, and examples
- `commands-id.md` — Indonesian command grammar, keywords, synonyms, and examples

## How to Use These Docs

1. Read `01` through `07`, `09`, and `10` once to align on architecture, security, and stack.
2. Pick your command language specs (`commands-en.md` / `commands-id.md`).
3. Build incrementally using `08-stage-prompts-en.md` (or `08-stage-prompts-id.md`), one stage per branch & pull request.
4. A stage is complete only when all quality and security gates in `07-testing-and-release.md` pass.

## Honest Note on Security

No software system can guarantee "100% security." These documents design **layered, testable, and auditable security controls**, while explicitly stating the boundary between what software can prevent and what lies outside software control (see `04-security.md`).
