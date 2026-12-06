#![forbid(unsafe_code)]

//! PyO3 FFI boundary exposing Rowforge's Rust core as `rowforge_core`.

use std::path::Path;

use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;

use rf_core::ENGINE_VERSION;
use rf_security::{AuditLog, Policy, SecurityError};

/// Returns the semantic version of the Rowforge Rust engine.
#[pyfunction]
fn core_version() -> &'static str {
    ENGINE_VERSION
}

/// Loads and validates a `policy.toml` file, returning a JSON summary of key policy settings.
#[pyfunction]
fn validate_policy_file(path: &str) -> PyResult<String> {
    let policy = Policy::load_from_file(Path::new(path))
        .map_err(|err| PyValueError::new_err(err.to_string()))?;

    let summary = serde_json::json!({
        "active_role": policy.roles.active_role.as_str(),
        "max_input_mb": policy.limits.max_input_mb,
        "max_rows": policy.limits.max_rows,
        "max_output_rows": policy.limits.max_output_rows,
        "block_macros": policy.files.block_macros,
        "block_unc_paths": policy.files.block_unc_paths,
        "allow_symlinks": policy.files.allow_symlinks,
        "require_recipe_signature": policy.recipes.require_signature,
    });

    serde_json::to_string(&summary).map_err(|err| PyValueError::new_err(err.to_string()))
}

/// Verifies a SHA-256 hash-chained `audit.log` file.
/// Returns `(is_valid, entry_count, error_message)`.
#[pyfunction]
fn verify_audit_log(path: &str) -> PyResult<(bool, usize, Option<String>)> {
    let log = AuditLog::new(path);
    match log.verify_chain() {
        Ok(report) => Ok((report.valid, report.entry_count, None)),
        Err(SecurityError::AuditTampered { line, reason }) => {
            Ok((false, 0, Some(format!("line {line}: {reason}"))))
        }
        Err(err) => Err(PyValueError::new_err(err.to_string())),
    }
}

/// Native Rust extension module imported by Python as `rowforge_core`.
#[pymodule]
fn rowforge_core(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(core_version, m)?)?;
    m.add_function(wrap_pyfunction!(validate_policy_file, m)?)?;
    m.add_function(wrap_pyfunction!(verify_audit_log, m)?)?;
    Ok(())
}
