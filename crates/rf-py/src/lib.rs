#![forbid(unsafe_code)]

//! PyO3 FFI boundary exposing Rowforge's Rust core as `rowforge_core`.

use std::path::Path;
use std::time::Instant;

use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;

use rf_core::ENGINE_VERSION;
use rf_io::{read_table, write_table, ProcessNotes};
use rf_security::{AuditEvent, AuditLog, PathGuard, Policy, SecurityError};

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

/// Inspects an input CSV/TSV/XLSX/Parquet file safely under `policy.toml` and returns
/// a JSON report containing the quality profile and up to 20 sample rows.
#[pyfunction]
fn inspect_data_file(policy_path: &str, input_path: &str) -> PyResult<String> {
    let policy = Policy::load_from_file(Path::new(policy_path))
        .map_err(|err| PyValueError::new_err(err.to_string()))?;
    let guard = PathGuard::new(
        &policy.workspace.input_dirs,
        &policy.workspace.output_dir,
        policy.files.allow_symlinks,
        policy.files.block_unc_paths,
    )
    .map_err(|err| PyValueError::new_err(err.to_string()))?;

    let loaded = read_table(Path::new(input_path), &policy, &guard, None)
        .map_err(|err| PyValueError::new_err(err.to_string()))?;
    let preview_rows = loaded
        .preview_rows(20)
        .map_err(|err| PyValueError::new_err(err.to_string()))?;

    let payload = serde_json::json!({
        "format": loaded.source_format.as_str(),
        "quality": loaded.quality,
        "preview_rows": preview_rows,
    });

    serde_json::to_string(&payload).map_err(|err| PyValueError::new_err(err.to_string()))
}

/// Safely reads an input file, sanitizes formula-like cells, and atomically writes a clean
/// output file inside `output_dir`, optionally appending a hash-chained audit entry.
#[pyfunction]
#[pyo3(signature = (policy_path, input_path, output_path, audit_log_path=None))]
fn convert_data_file(
    policy_path: &str,
    input_path: &str,
    output_path: &str,
    audit_log_path: Option<&str>,
) -> PyResult<String> {
    let start = Instant::now();
    let policy = Policy::load_from_file(Path::new(policy_path))
        .map_err(|err| PyValueError::new_err(err.to_string()))?;
    let guard = PathGuard::new(
        &policy.workspace.input_dirs,
        &policy.workspace.output_dir,
        policy.files.allow_symlinks,
        policy.files.block_unc_paths,
    )
    .map_err(|err| PyValueError::new_err(err.to_string()))?;

    let loaded = read_table(Path::new(input_path), &policy, &guard, None)
        .map_err(|err| PyValueError::new_err(err.to_string()))?;
    let rows_in = loaded.total_rows();

    let mut notes = ProcessNotes::new(
        format!("convert {input_path} -> {output_path}"),
        vec![input_path.to_owned()],
        rows_in,
        rows_in,
    );
    notes.duration_ms = start.elapsed().as_millis() as u64;

    let summary = write_table(&loaded, Path::new(output_path), &policy, &guard, &notes)
        .map_err(|err| PyValueError::new_err(err.to_string()))?;

    if let Some(log_path) = audit_log_path {
        let log = AuditLog::new(log_path);
        log.append(AuditEvent {
            role: policy.roles.active_role.as_str(),
            raw_command: &notes.command,
            mask_columns: &policy.export.mask_columns,
            input_files: vec![input_path.to_owned()],
            row_count_in: rows_in,
            row_count_out: summary.rows_written,
            output_file: output_path,
            status: "ok",
        })
        .map_err(|err| PyValueError::new_err(err.to_string()))?;
    }

    serde_json::to_string(&summary).map_err(|err| PyValueError::new_err(err.to_string()))
}

/// Native Rust extension module imported by Python as `rowforge_core`.
#[pymodule]
fn rowforge_core(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(core_version, m)?)?;
    m.add_function(wrap_pyfunction!(validate_policy_file, m)?)?;
    m.add_function(wrap_pyfunction!(verify_audit_log, m)?)?;
    m.add_function(wrap_pyfunction!(inspect_data_file, m)?)?;
    m.add_function(wrap_pyfunction!(convert_data_file, m)?)?;
    Ok(())
}
