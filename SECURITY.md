# Security Policy

Rowforge is designed as a **local-first, offline, deterministic** data processing engine with security as a core architectural constraint.

## Supported Versions

Rowforge is currently in pre-release / specification and early implementation (`0.x`). Security fixes will be applied directly to the `main` branch via reviewed pull requests.

| Version | Supported |
| ------- | --------- |
| `main` (unreleased) | Yes |

## Reporting a Vulnerability

**Please do not report security vulnerabilities through public GitHub issues, discussions, or pull requests.**

Instead, please report them privately using GitHub's **Private Vulnerability Reporting** feature on this repository:

- Go to the repository's **Security** tab -> **Advisories** -> **Report a vulnerability**, or visit:
  `https://github.com/ardenpratamamaskuri404/Rowforge/security/advisories/new`

Please include:
1. A clear description of the vulnerability and potential impact.
2. Steps to reproduce or a minimal proof-of-concept (e.g., malformed CSV/XLSX input, crafted command string, or path bypass).
3. Any suggested remediation if known.

We aim to acknowledge reports within **72 hours** and provide a status update or remediation timeline within **7 days**.

## Security Guarantees and Scope

Rowforge enforces layered, testable security controls implemented across `rf-security`, `rf-io`, `rf-core`, and `rf-py`:

1. **Zero Network Access & OS Sandboxing**: The Rust core (`rf-core`, `rf-io`, `rf-security`), `tests/fuzz`, and Python layers forbid networking crates/APIs (enforced in CI via `deny.toml` and pattern gates). Offline sandbox wrappers are provided under `scripts/sandbox/` for Linux (`bwrap`/`unshare`), macOS (`sandbox-exec` + `rowforge.sb`), and Windows (`rowforge-offline.ps1`).
2. **No Dynamic Code Execution**: Zero `eval`, `exec`, `subprocess`, `pickle`, or shell execution. Commands compile strictly into a whitelisted AST; Excel input formulas are never evaluated as executable code.
3. **Workspace Sandboxing & Signed Policy**: All file paths are canonicalized and confined to `input_dirs` and `output_dir` in `policy.toml` (rejecting symlinks, NTFS junctions, Windows UNC paths, and reserved device names). When `require_policy_signature = true`, `rf-security` verifies a detached Ed25519 `policy.toml.sig` before honoring roles or limits.
4. **Input Hardening & Fuzzing**: Macro-enabled workbooks (`.xlsm`, `.xlsb`, `.xls`) are rejected by default. File size, row count, ZIP/XML decompression ratios, and cell sizes are bounded, with `cargo-fuzz` targets covering the command parser, CSV reader, and XLSX inspector (`tests/fuzz/`).
5. **Output Formula Sanitization & Watermarking**: Cells starting with `=`, `+`, `-`, `@`, `\t`, or `\r` are prefixed with `'` on write. When `export.watermark = true`, `.xlsx` outputs include a hidden `_rf_watermark` tracking worksheet and workbook properties (`job_id`, `role`, `command_hash`).
6. **Anti-Exfiltration, Encryption & Auditability**: RBAC roles (`viewer`, `operator`, `admin`), export row confirmation thresholds (`--confirm-large-export`), partial PII masking (`mask_columns`) across previews, unprivileged exports, and `-issues.csv`, optional X25519 `age` output encryption (`.age`), restrictive `0o600` file permissions on Unix logs/keys, and tamper-evident SHA-256 hash-chained `audit.log` files.
7. **Memory Safety**: `#![forbid(unsafe_code)]` across all first-party Rust crates and fuzz harnesses.

## Out of Scope / Honest Limitations

No software can guarantee 100% security. An authorized user who is permitted to view data on screen can still photograph the screen or transcribe visible preview rows. Rowforge is designed to **restrict, deter, and audit** bulk data exfiltration and malicious file/command attacks, not prevent physical screen capture by an authorized operator.
