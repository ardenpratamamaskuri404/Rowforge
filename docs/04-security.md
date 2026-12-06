# 04. Security Architecture

## Honest Threat Statement

No software can guarantee 100% security. Rowforge's goal is to **close all predictable software attack vectors, make every control automatically testable, and maintain a tamper-evident audit trail**. Physical actions by an authorized operator (such as taking a photo of the screen) cannot be stopped by software; Rowforge focuses on **restricting, deterring, and auditing** bulk data exfiltration and malicious input attacks.

## Threat Model

| Threat | Example | Control |
|--------|---------|---------|
| Malicious input files | ZIP bomb, XML bomb, VBA macros, dangerous formulas | Size caps, decompression ratio cap, macro rejection, safe pure-Rust parser |
| Command injection | Embedded code or shell metacharacters | Formal grammar parser -> AST whitelist; zero `eval`/shell |
| Path traversal | `../../secrets.xlsx` or absolute paths outside workspace | Canonical path resolution confined to `policy.toml` directories |
| Bulk data exfiltration | Exporting entire sensitive database | Role-based permissions, export row thresholds, masking, watermarks, audit log |
| Network leakage | Telemetry or covert HTTP exfiltration | Zero networking crates in Rust core; CI fails on network deps |
| Formula injection | Output cell starting with `=`, `+`, `-`, `@`, `\t`, `\r` | Automatic single-quote (`'`) prefix sanitization on write |
| Supply-chain compromise | Malicious crate or Python wheel | Version pinning, `cargo-deny`, `cargo-audit`, `pip-audit`, Dependency Review, SBOM |
| Log tampering | Deleting or editing audit history | SHA-256 hash-chained audit log |
| Memory exhaustion (DoS) | Malformed or gigantic file | Streaming execution and configurable row/memory limits |

## Core Security Controls

### 1. Zero Network Access
- `rf-core`, `rf-io`, and `rf-security` include **no HTTP, socket, or async networking crates**.
- CI checks `Cargo.toml`, `Cargo.lock`, and source imports—any networking crate fails the build.
- Optional OS-level isolation: Linux network namespace (`unshare -n`), Windows AppContainer, macOS sandbox profile.

### 2. Zero Dynamic Code Execution
- No `eval`, `exec`, `subprocess`, or shell calls in Python or Rust.
- Commands compile solely to a whitelisted AST.
- Input Excel formulas are **never evaluated**; `calamine` reads cached values or literal text only.

### 3. Centralized Policy (`policy.toml`)

Complete policy schema enforced by `rf-security`:

```toml
[workspace]
input_dirs = ["./data"]
output_dir = "./output"
recipe_dir = "./recipes"

[limits]
max_input_mb = 500
max_rows = 5_000_000
max_output_rows = 1_000_000
max_decompress_ratio = 50
timeout_seconds = 600

[files]
allowed_read = ["xlsx", "csv", "tsv", "parquet"]
allowed_write = ["xlsx", "csv", "parquet"]
block_macros = true

[roles]
active_role = "operator" # "viewer" | "operator" | "admin"

[roles.viewer]
can_preview = true
can_export = false
can_unmask = false
can_modify_policy = false

[roles.operator]
can_preview = true
can_export = true
max_export_rows = 100_000
can_unmask = false
can_modify_policy = false

[roles.admin]
can_preview = true
can_export = true
max_export_rows = 1_000_000
can_unmask = true
can_modify_policy = true

[export]
allow_full_export = false
require_confirmation_over_rows = 100_000
mask_columns = ["national_id", "nik", "phone", "no_hp", "email"]
watermark = true

[encryption]
enabled = false
method = "age" # "age" | "passphrase"
recipient_key_file = ""

[recipes]
require_signature = true
signing_algorithm = "ed25519" # "ed25519" | "hmac-sha256"
```

### 4. Anti-Exfiltration Controls
- **Role-based export gates**: `viewer` cannot export; `operator` is capped by `max_export_rows`; `allow_full_export` requires `admin`.
- **Sensitive column masking**: Columns listed in `mask_columns` are partially redacted (e.g., `3201********0004`) in previews and unprivileged exports.
- **Watermarking**: Output `.xlsx` files include a hidden metadata sheet (and file properties) recording `job_id`, `role`/`user`, `timestamp_utc`, and `command_hash`.
- **Locked output directory**: Outputs may only be written inside `output_dir`.
- **Optional encryption**: Outputs can be encrypted via `age` (`.xlsx.age` / `.csv.age`).

### 5. Hash-Chained Audit Log
Every command execution appends a JSON-line entry containing `timestamp_utc`, `role`, `command_redacted`, `input_files`, `row_count_in`, `row_count_out`, `output_file`, `status`, and `entry_hash`:
- `hash_n = SHA256(hash_{n-1} || canonical_json(entry_n))`
- Modifying, inserting, or deleting any line breaks the hash chain and is detected by `rowforge audit verify`.
- Audit logs **never store raw row data or unmasked PII values**.

### 6. Code Hardening
- Rust crates enforce `#![forbid(unsafe_code)]` and `cargo clippy -- -D warnings`.
- Continuous fuzzing (`cargo-fuzz`) on the command parser and file readers.
- Python layer uses strict type checking (`mypy`), linting (`ruff`), and forbids `pickle`.
- Reproducible builds, signed releases, SHA-256 checksums, and SBOM generation.

## Release Security Checklist

- [ ] Zero networking crates in `Cargo.lock` and CI dependency tree
- [ ] Parser and reader fuzzing targets run clean without crashes or panics
- [ ] Path traversal, ZIP/XML bomb, macro rejection, and formula injection tests pass
- [ ] Audit log tamper detection verified
- [ ] `cargo audit`, `cargo deny`, `pip-audit`, and GitHub Dependency Review pass
- [ ] Code review completed via Pull Request
- [ ] `SECURITY.md` and Private Vulnerability Reporting active
