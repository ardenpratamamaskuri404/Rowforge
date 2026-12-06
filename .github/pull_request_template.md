## Summary
<!-- Describe the purpose of this pull request and which roadmap stage or issue it addresses. -->

## Type of Change
- [ ] Documentation / Specification
- [ ] Feature (Core / IO / Security / CLI / GUI)
- [ ] Bug fix
- [ ] Security hardening / CI

## Security Checklist
- [ ] No networking dependencies or network calls introduced
- [ ] No `eval`, `exec`, `subprocess`, or shell invocation added
- [ ] File paths are canonicalized and confined to configured workspace directories
- [ ] Spreadsheet formula injection sanitization and macro blocking remain intact
- [ ] No real/sensitive datasets, credentials, keys, or `.env` files are committed
- [ ] Rust code adheres to `#![forbid(unsafe_code)]` (when applicable)

## Verification
<!-- List tests, linters, or checks run before opening this PR. -->
- [ ] Docs/links reviewed and consistent
- [ ] Automated checks pass
