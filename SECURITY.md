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
  `https://github.com/ardenpratamamaskuri404/Rowforge-/security/advisories/new`

Please include:
1. A clear description of the vulnerability and potential impact.
2. Steps to reproduce or a minimal proof-of-concept (e.g., malformed CSV/XLSX input, crafted command string, or path bypass).
3. Any suggested remediation if known.

We aim to acknowledge reports within **72 hours** and provide a status update or remediation timeline within **7 days**.

## Security Guarantees and Scope

Rowforge enforces layered, testable security controls:

1. **Zero Network Access**: The Rust core (`rf-core`, `rf-io`, `rf-security`) forbids networking crates, verified automatically in CI.
2. **No Code Execution**: No `eval`, `exec`, `subprocess`, or shell execution. Commands compile strictly into a whitelisted AST. Excel input formulas are never evaluated as executable code.
3. **Workspace Sandboxing**: All file paths are canonicalized and restricted to configured `input_dirs` and `output_dir` in `policy.toml` to prevent path traversal.
4. **Input Hardening**: Macro-enabled workbooks (`.xlsm`, `.xlsb`, legacy `.xls`) are rejected by default. File size, row count, and ZIP/XML decompression ratios are bounded.
5. **Output Formula Sanitization**: Cells starting with `=`, `+`, `-`, or `@` (or tab/CR prefixes) are neutralized to prevent spreadsheet formula injection.
6. **Anti-Exfiltration & Auditability**: Role-based export limits, column masking, hidden tracking watermarks, optional result encryption (`age`), and tamper-evident hash-chained audit logs.
7. **Memory Safety**: `#![forbid(unsafe_code)]` across all first-party Rust crates.

## Out of Scope / Honest Limitations

No software can guarantee 100% security. An authorized user who is permitted to view data on screen can still photograph the screen or transcribe visible preview rows. Rowforge is designed to **restrict, deter, and audit** bulk data exfiltration and malicious file/command attacks, not prevent physical screen capture by an authorized operator.
