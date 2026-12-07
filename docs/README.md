# Rowforge Documentation

Rowforge is a **local-first, offline, deterministic (non-AI)** data processing engine. Users write structured plain commands, Rowforge compiles them via formal grammar rules, processes hundreds of thousands of rows safely offline, and writes **one clean output file** with layered, testable security.

---

## Documentation Map

### 1. Product (`docs/product/`)
| Document | Purpose |
|----------|---------|
| [quickstart.md](quickstart.md) | 1-page Quickstart Guide for non-technical desktop & CLI users |
| [vision-and-scope.md](product/vision-and-scope.md) | Problem statement, core principles, target users, explicit non-goals |
| [prd.md](product/prd.md) | Product Requirements Document for **v1.0.0 Stable** |
| [roadmap-v1-to-v3.md](product/roadmap-v1-to-v3.md) | Long-term multi-version product roadmap (**v1.0**, **v2.0**, **v3.0**) |

### 2. Architecture (`docs/architecture/`)
| Document | Purpose |
|----------|---------|
| [rust-python-architecture.md](architecture/rust-python-architecture.md) | Rust (`rf-*`) + Python (`rowforge`) boundary, data flow, module layout |
| [command-engine.md](architecture/command-engine.md) | Deterministic parser, 3-tier column matching, AST, signed `.rfr` recipes |
| [data-pipeline-and-output.md](architecture/data-pipeline-and-output.md) | Streaming reads, core operations, one-file output rules, benchmarks |
| [tech-stack-and-dependencies.md](architecture/tech-stack-and-dependencies.md) | Frameworks, Rust crates, Python packages, and security tooling |

### 3. Security (`docs/security/`)
| Document | Purpose |
|----------|---------|
| [security-architecture.md](security/security-architecture.md) | Threat model, `policy.toml` schema (RBAC, masking, encryption), hash-chained audit log |

### 4. Command Specifications (`docs/commands/`)
| Document | Language |
|----------|----------|
| [commands-en.md](commands/commands-en.md) | English command grammar, keywords, synonyms, and examples (`--lang en`) |
| [commands-id.md](commands/commands-id.md) | Indonesian command grammar, keywords, synonyms, and examples (`--lang id`) |

### 5. UI/UX Design (`docs/design/`)
| Document | Purpose |
|----------|---------|
| [ui-ux-design.md](design/ui-ux-design.md) | PySide6 desktop UX, wireframe, `tokens.json`, keyboard shortcuts, accessibility |

### 6. Engineering & Delivery (`docs/engineering/`)
| Document | Purpose |
|----------|---------|
| [project-structure-and-stages.md](engineering/project-structure-and-stages.md) | Repository layout, Stages 0–7 execution plan, Definition of Done |
| [testing-and-release.md](engineering/testing-and-release.md) | Unit, property, fuzz, security CI gates, release checklist |
| [stage-prompts-en.md](engineering/stage-prompts-en.md) | Stage-by-stage implementation prompts (English) |
| [stage-prompts-id.md](engineering/stage-prompts-id.md) | Stage-by-stage implementation prompts (Indonesian) |

---

## Recommended Reading & Build Order

1. **Product alignment**: Read `docs/product/` (`vision-and-scope.md`, `prd.md`, `roadmap-v1-to-v3.md`).
2. **System design & security**: Read `docs/architecture/`, `docs/security/`, and `docs/design/`.
3. **Command grammar**: Pick `docs/commands/commands-en.md` and/or `docs/commands/commands-id.md`.
4. **Execution**: Build Stage 0 through Stage 7 on feature branches using `docs/engineering/stage-prompts-en.md` (or `stage-prompts-id.md`) and verify every Pull Request against `docs/engineering/testing-and-release.md`.

## Honest Note on Security

No software system can guarantee "100% security." These specifications define **layered, testable, and auditable security controls**, while stating clearly what lies outside software boundaries (see [security-architecture.md](security/security-architecture.md)).
