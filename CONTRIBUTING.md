# Contributing to Rowforge

Thank you for your interest in contributing to **Rowforge**! Rowforge is a local-first, offline, deterministic data workbench built with a **Rust** core and a thin **Python** interface. Because security and determinism are core product guarantees, all contributions follow the workflow and invariants below.

---

## 1. Where to Start

1. Read the project documentation starting at [docs/README.md](docs/README.md):
   - Product & Roadmap: [PRD](docs/product/prd.md) · [Roadmap (v1 → v3)](docs/product/roadmap-v1-to-v3.md)
   - Architecture & Stack: [Rust + Python Architecture](docs/architecture/rust-python-architecture.md) · [Tech Stack](docs/architecture/tech-stack-and-dependencies.md)
   - Security Rules: [Security Architecture](docs/security/security-architecture.md) · [SECURITY.md](SECURITY.md)
2. Look for issues labeled `good first issue`—great starting points include:
   - Expanding English ([commands-en.md](docs/commands/commands-en.md)) and Indonesian ([commands-id.md](docs/commands/commands-id.md)) synonym packs
   - Regional date/number normalization test fixtures
   - Synthetic messy sample datasets (strictly fake data, zero real PII)

---

## 2. Non-Negotiable Security & Quality Rules

Every Pull Request must preserve these invariants (automatically checked in CI):

1. **Zero Network Access**: Never introduce networking crates (`reqwest`, `hyper`, `ureq`, `tokio::net`, `std::net`, `socket2`, etc.) or Python network libraries (`urllib`, `requests`, `httpx`, `aiohttp`, `socket`).
2. **Zero Dynamic Execution**: Never use `eval`, `exec`, `subprocess`, `os.system`, `pickle`, `marshal`, `ctypes`, or Rust `std::process::Command`.
3. **Memory Safety**: First-party Rust crates must include `#![forbid(unsafe_code)]`.
4. **Workspace Sandboxing**: Never bypass `rf-security` path confinement, symlink/UNC blocking, ZIP decompression caps, macro rejection, or formula sanitization.
5. **Synthetic Data Only**: Never commit real customer/employee datasets, `.xlsx`/`.csv`/`.parquet` binaries outside approved synthetic test fixtures, keys, or `.env` files.
6. **Determinism (No AI)**: Command parsing and data transformations must remain 100% deterministic—same command + same input = identical output.

---

## 3. Branch & Pull Request Workflow

Direct pushes to `main` are blocked. Always work on a feature branch:

```bash
# 1. Fork & clone the repository, then sync main
git checkout main
git pull origin main

# 2. Create a descriptive feature branch
git checkout -b feat/your-feature-name
# or: docs/..., fix/..., security/...

# 3. Make focused, tested changes and commit with clear messages
git add <files>
git commit -m "feat(core): short description of change"

# 4. Push your branch and open a Pull Request against main
git push -u origin feat/your-feature-name
```

All Pull Requests require:
- Passing **Security & Policy Hygiene** CI checks
- Passing **Dependency Review** (no moderate+ vulnerabilities)
- Passing **CodeQL** checks
- Completing the [Pull Request Template](.github/pull_request_template.md) security checklist

---

## 4. Local Development Setup

See [docs/architecture/tech-stack-and-dependencies.md](docs/architecture/tech-stack-and-dependencies.md) for the full toolchain. Once Rust and Python 3.11+ are installed (from Stage 0 onward):

```bash
# Rust checks
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test --workspace
cargo deny check
cargo audit

# Python checks
ruff check .
mypy python/
pytest
pip-audit
```

---

## 5. Adding Command Synonyms or Intents

- Update both [docs/commands/commands-en.md](docs/commands/commands-en.md) and [docs/commands/commands-id.md](docs/commands/commands-id.md) (or the relevant language pack).
- Ensure new synonyms do not create silent ambiguities—ambiguities must trigger user confirmation rather than guessing.
- Include at least 10 valid and invalid table-driven test cases.

---

## 6. Reporting Security Vulnerabilities

**Never open a public issue or Pull Request for a security vulnerability.**  
Please follow [SECURITY.md](SECURITY.md) and submit a private report via GitHub Security Advisories:  
`https://github.com/ardenpratamamaskuri404/Rowforge/security/advisories/new`

---

## 7. Code of Conduct & License

- By participating, you agree to abide by our [Code of Conduct](CODE_OF_CONDUCT.md).
- By submitting a contribution, you agree that your work will be licensed under the [Apache License 2.0](LICENSE) (see [NOTICE](NOTICE)).
