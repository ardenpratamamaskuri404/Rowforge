# Security Architecture

## Honest Threat Statement

No software can guarantee 100% security. Rowforge's goal is to **close all predictable software attack vectors, make every control automatically testable, prevent accidental data leaks without creating user friction, and maintain a tamper-evident audit trail**. Physical actions by an authorized operator (such as photographing a screen) cannot be stopped by software; Rowforge focuses on **restricting, deterring, and auditing** bulk data exfiltration, malware/macro delivery, and injection attacks.

## Threat Model

| Threat | Example | Control |
|--------|---------|---------|
| Malicious input files | ZIP bomb, nested archives, XML bomb, VBA macros, dangerous formulas | File size cap, decompression ratio + cumulative uncompressed MB + ZIP entry caps, macro rejection, pure-Rust parser |
| Command & BiDi spoofing | Embedded code, shell metacharacters, or Trojan Source BiDi chars (`U+202E`) | Formal grammar parser -> AST whitelist; zero `eval`/shell; BiDi character rejection |
| Path traversal & UNC leaks | `../../secrets.xlsx`, symlinks, NTFS junctions, Windows UNC `\\evil\share` | Canonical path check + symlink/junction/UNC/device rejection + TOCTOU-safe open confined to `policy.toml` |
| Role/policy tampering | Lower-privileged user editing `policy.toml` (`active_role = "admin"`) | Policy stored outside `input_dirs`/`output_dir`, optional signed `policy.toml.sig` / OS ACL lock |
| Bulk data exfiltration | Exporting entire sensitive database or unmasked `issues.csv` | RBAC permissions, export row caps, masking before preview & `issues.csv`, watermarks, audit log |
| Sensitive literal leakage | Audit log or crash message recording `filter nik = "3201..."` | Strict redaction of `mask_columns` literals in `audit.log`, error messages, and GUI history |
| Network leakage | Telemetry, covert HTTP, or OS-level SMB/NTLM connection | Zero networking crates in Rust core; CI fails on network deps; UNC/remote paths blocked |
| Formula injection | Output cell starting with `=`, `+`, `-`, `@`, `\t`, `\r` | Automatic single-quote (`'`) prefix sanitization on write |
| Supply-chain & malware | Malicious crate/wheel, hijacked GitHub Action tag, trojanized release binary | SHA-pinned CI actions, `cargo-deny`, `cargo-audit`, `pip-audit`, ClamAV scan, SLSA provenance, code signing |
| Log tampering | Deleting or editing audit history | SHA-256 hash-chained audit log |
| Memory exhaustion (DoS) | Gigantic single-line CSV, excessive columns, or huge workbook | Streaming chunks, `max_cell_chars`, `max_columns`, `max_rows`, timeout |

## Core Security Controls

### 1. Zero Network Access
- `rf-core`, `rf-io`, and `rf-security` include **no HTTP, socket, or async networking crates** and **no `std::process::Command`**.
- CI checks `Cargo.toml`, `Cargo.lock`, Rust crates, and Python modules—any networking, shell, or unsafe deserialization API fails the build.
- Windows UNC paths (`\\server\share`) and network drives (`DRIVE_REMOTE`) are explicitly blocked in `path_guard.rs` so the OS never initiates outbound SMB/NTLM connections.
- Optional OS-level isolation: Linux network namespace (`unshare -n`), Windows AppContainer, macOS sandbox profile.

### 2. Zero Dynamic Code Execution
- No `eval`, `exec`, `subprocess`, `os.system`, `pickle`, `marshal`, or `ctypes` in Python.
- Commands compile solely to a whitelisted AST.
- Input Excel formulas are **never evaluated**; `calamine` reads cached values or literal text only.

### 3. Hardened Path Guard & Input Caps (`rf-security` + `rf-io`)
- **No symlinks or NTFS junctions**: `path_guard.rs` inspects file attributes/reparse points and rejects symlinks, junctions, Windows device names (`CON`, `PRN`, `NUL`, `COM1`–`COM9`, `LPT1`–`LPT9`), and UNC prefixes (`\\`).
- **TOCTOU mitigation**: Validate parent directory identity and reopen files safely without following links.
- **Zip/XML bomb defense**: Check individual entry decompression ratio (`max_decompress_ratio`), cumulative uncompressed bytes (`max_total_uncompressed_mb`), and maximum archive entry count (`max_zip_entries`) before streaming sheets.
- **Malformed CSV/text bounds**: Enforce `max_columns` and `max_cell_chars`, and strip/reject Unicode BiDi control characters (`U+202A`–`U+202E`, `U+2066`–`U+2069`).

### 4. Centralized Policy (`policy.toml`) & Anti-Tampering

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
max_columns = 2_000
max_cell_chars = 32_768
max_decompress_ratio = 50
max_total_uncompressed_mb = 2_048
max_zip_entries = 1_000
timeout_seconds = 600

[files]
allowed_read = ["xlsx", "csv", "tsv", "parquet"]
allowed_write = ["xlsx", "csv", "parquet"]
block_macros = true
allow_symlinks = false
block_unc_paths = true

[roles]
active_role = "operator" # "viewer" | "operator" | "admin"
require_policy_signature = false # true in managed/multi-user environments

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

- **Policy protection**: `policy.toml` must reside outside `input_dirs` and `output_dir`. In managed deployments (`require_policy_signature = true`), `rf-security` verifies a detached `policy.toml.sig` signed by an admin key before honoring `active_role` or elevated limits.

### 5. Anti-Exfiltration & Zero-Leak Controls
- **Role-based export gates**: `viewer` cannot export; `operator` is capped by `max_export_rows`; `allow_full_export` requires `admin`.
- **Masking everywhere**: Columns listed in `mask_columns` are partially redacted (e.g., `3201********0004`) in **all** previews, unprivileged exports, AND `<output>-issues.csv` malformed-row reports.
- **Sensitive literal redaction**: Filter literals targeting `mask_columns` (e.g., `nik = "3201..."`) are automatically redacted (`nik = "[REDACTED]"`) in `audit.log`, error messages, and persisted command history.
- **Watermarking**: Output `.xlsx` files include a hidden metadata sheet (and file properties) recording `job_id`, `role`/`user`, `timestamp_utc`, and `command_hash`.
- **Locked output directory & clean temp files**: Outputs, split subfolders, and `issues.csv` may only be written inside `output_dir`. Atomic `.tmp` files are deleted immediately on cancellation or error, with user-only file permissions (`0600` on Unix / user-only ACL on Windows) for logs and keys.
- **Optional encryption**: Outputs can be encrypted via `age` (`.xlsx.age` / `.csv.age`).

### 6. Hash-Chained Audit Log
Every command execution appends a JSON-line entry containing `timestamp_utc`, `role`, `command_redacted`, `input_files`, `row_count_in`, `row_count_out`, `output_file`, `status`, and `entry_hash`:
- `hash_n = SHA256(hash_{n-1} || canonical_json(entry_n))`
- Modifying, inserting, or deleting any line breaks the hash chain and is detected by `rowforge audit verify`.
- Audit logs **never store raw row data or unmasked PII values**.

### 7. Frictionless Security UX ("Safe by Default, Never Annoying")
- **Zero-config workspace onboarding**: On first launch, Rowforge auto-creates `RowforgeWorkspace/{input,output,recipes}` with safe defaults—no manual TOML editing required for everyday users.
- **One-click folder authorization (when permitted)**: Picking a file outside `input_dirs` in the GUI prompts cleanly to copy or authorize that folder rather than failing with a dead-end error.
- **Smart confirmation**: Extra confirmation dialogs trigger only for high-risk actions (`> 100,000` rows, unmasking, overwriting an existing file); normal jobs run smoothly in 1 click after preview.
- **Verified reproducible CI releases**: Official releases are built solely in ephemeral GitHub Actions runners with fail-closed ClamAV + Trivy scans, SLSA build provenance (`actions/attest-build-provenance`), SHA-256 checksums, and CycloneDX/SPDX SBOMs (`gh attestation verify` replaces commercial OS publisher certificates).

### 8. Code Hardening
- Rust crates enforce `#![forbid(unsafe_code)]` and `cargo clippy -- -D warnings`.
- Continuous fuzzing (`cargo-fuzz`) on the command parser and file readers.
- Python layer uses strict type checking (`mypy`), linting (`ruff`), and forbids `pickle`.
- Reproducible builds, SHA-pinned CI actions, signed releases, SHA-256 checksums, and SBOM generation.

## Release Security Checklist (v1.0.1 Sign-Off)

- [x] Zero networking crates or process-spawn APIs in `Cargo.lock` and CI dependency tree (`security.yml` + `cargo deny check`)
- [x] Parser and reader fuzzing targets (`tests/fuzz/`) compile and in-crate fuzz corpus tests pass without crashes or panics
- [x] Path traversal, symlink/UNC block, ZIP/XML bomb, macro rejection, and formula injection tests pass
- [x] `mask_columns` redaction verified across previews, `issues.csv`, error messages, and `audit.log`
- [x] Audit log tamper detection and `policy.toml` isolation verified
- [x] `cargo audit`, `cargo deny`, `pip-audit`, and GitHub Dependency Review pass
- [x] Release binaries and GHCR OCI container scanned fail-closed (ClamAV + Trivy `vuln,secret`) and published with SLSA provenance + `SHA256SUMS.txt` + CycloneDX/SPDX SBOMs
- [x] `SECURITY.md` and Private Vulnerability Reporting active
