#![forbid(unsafe_code)]

//! PyO3 FFI boundary exposing Rowforge's Rust core as `rowforge_core`.

use std::collections::HashMap;
use std::path::Path;
use std::time::Instant;

use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;

use rf_core::{
    execute_command_with_options, execute_recipe, preview_command, preview_recipe, save_recipe,
    verify_and_load_recipe, CommandLang, CoreError, ExecutionOptions, ENGINE_VERSION,
};
use rf_io::{read_table, write_table, ProcessNotes};
use rf_security::{
    generate_age_keypair, generate_ed25519_keypair, generate_hmac_key, AuditEvent, AuditLog,
    PathGuard, Policy, SecurityError,
};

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

fn parse_lang_and_confirmations(
    lang: &str,
    confirmed_json: Option<&str>,
) -> PyResult<(CommandLang, HashMap<String, String>)> {
    let parsed_lang = CommandLang::parse_code(lang).ok_or_else(|| {
        PyValueError::new_err(format!(
            "unsupported command language '{lang}'; expected 'en' or 'id'"
        ))
    })?;
    let confirmed = match confirmed_json {
        Some(raw) if !raw.trim().is_empty() => serde_json::from_str::<HashMap<String, String>>(raw)
            .map_err(|err| PyValueError::new_err(format!("invalid confirmation map: {err}")))?,
        _ => HashMap::new(),
    };
    Ok((parsed_lang, confirmed))
}

fn load_policy_and_guard(policy_path: &str) -> PyResult<(Policy, PathGuard)> {
    let policy = Policy::load_from_file(Path::new(policy_path))
        .map_err(|err| PyValueError::new_err(err.to_string()))?;
    let guard = PathGuard::new(
        &policy.workspace.input_dirs,
        &policy.workspace.output_dir,
        policy.files.allow_symlinks,
        policy.files.block_unc_paths,
    )
    .map_err(|err| PyValueError::new_err(err.to_string()))?;
    Ok((policy, guard))
}

/// Parses, validates, and generates a dry-run `"I understand: ..."` plan + 20-row masked preview.
#[pyfunction]
#[pyo3(signature = (policy_path, command, lang="en", confirmed_json=None))]
fn preview_command_file(
    policy_path: &str,
    command: &str,
    lang: &str,
    confirmed_json: Option<&str>,
) -> PyResult<String> {
    let (parsed_lang, confirmed) = parse_lang_and_confirmations(lang, confirmed_json)?;
    let (policy, guard) = load_policy_and_guard(policy_path)?;

    match preview_command(command, parsed_lang, &policy, &guard, &confirmed) {
        Ok(preview) => {
            let payload = serde_json::json!({
                "status": "ok",
                "preview": preview,
            });
            serde_json::to_string(&payload).map_err(|err| PyValueError::new_err(err.to_string()))
        }
        Err(CoreError::ColumnNeedsConfirmation {
            typed,
            candidates,
            message,
        }) => {
            let payload = serde_json::json!({
                "status": "needs_confirmation",
                "typed": typed,
                "candidates": candidates,
                "message": message,
            });
            serde_json::to_string(&payload).map_err(|err| PyValueError::new_err(err.to_string()))
        }
        Err(err) => Err(PyValueError::new_err(err.to_string())),
    }
}

/// Validates and atomically executes a natural-language data command under `policy.toml`.
#[pyfunction]
#[pyo3(signature = (policy_path, command, lang="en", confirmed_json=None, audit_log_path=None, confirm_large_export=false))]
fn execute_command_file(
    policy_path: &str,
    command: &str,
    lang: &str,
    confirmed_json: Option<&str>,
    audit_log_path: Option<&str>,
    confirm_large_export: bool,
) -> PyResult<String> {
    let (parsed_lang, confirmed) = parse_lang_and_confirmations(lang, confirmed_json)?;
    let (policy, guard) = load_policy_and_guard(policy_path)?;
    let audit_path = audit_log_path.map(Path::new);

    match execute_command_with_options(
        command,
        parsed_lang,
        &policy,
        &guard,
        &confirmed,
        audit_path,
        ExecutionOptions {
            confirm_large_export,
        },
    ) {
        Ok(exec_res) => {
            let payload = serde_json::json!({
                "status": "ok",
                "result": exec_res,
            });
            serde_json::to_string(&payload).map_err(|err| PyValueError::new_err(err.to_string()))
        }
        Err(CoreError::ColumnNeedsConfirmation {
            typed,
            candidates,
            message,
        }) => {
            let payload = serde_json::json!({
                "status": "needs_confirmation",
                "typed": typed,
                "candidates": candidates,
                "message": message,
            });
            serde_json::to_string(&payload).map_err(|err| PyValueError::new_err(err.to_string()))
        }
        Err(err) => Err(PyValueError::new_err(err.to_string())),
    }
}

/// Generates an `age` X25519 `(public_recipient, secret_identity)` pair as JSON.
#[pyfunction]
fn generate_age_identity() -> PyResult<String> {
    let kp = generate_age_keypair();
    let payload = serde_json::json!({
        "public_recipient": kp.public_recipient,
        "secret_identity": kp.secret_identity,
    });
    serde_json::to_string(&payload).map_err(|err| PyValueError::new_err(err.to_string()))
}

/// Validates `policy.toml` (including signature check if required) and optional audit chain status.
#[pyfunction]
#[pyo3(signature = (policy_path, audit_log_path=None))]
fn security_audit_summary(policy_path: &str, audit_log_path: Option<&str>) -> PyResult<String> {
    let policy = Policy::load_from_file(Path::new(policy_path))
        .map_err(|err| PyValueError::new_err(err.to_string()))?;
    let perms = policy.active_permissions();

    let (audit_valid, audit_entries, audit_error) = if let Some(log_path) = audit_log_path {
        let log = AuditLog::new(log_path);
        match log.verify_chain() {
            Ok(report) => (Some(report.valid), report.entry_count, None),
            Err(err) => (Some(false), 0, Some(err.to_string())),
        }
    } else {
        (None, 0, None)
    };

    let payload = serde_json::json!({
        "active_role": policy.roles.active_role.as_str(),
        "can_export": perms.can_export,
        "can_unmask": perms.can_unmask,
        "max_export_rows": perms.max_export_rows,
        "require_policy_signature": policy.roles.require_policy_signature,
        "block_macros": policy.files.block_macros,
        "allow_symlinks": policy.files.allow_symlinks,
        "block_unc_paths": policy.files.block_unc_paths,
        "mask_columns": policy.export.mask_columns,
        "watermark": policy.export.watermark,
        "require_confirmation_over_rows": policy.export.require_confirmation_over_rows,
        "encryption_enabled": policy.encryption.enabled,
        "encryption_method": policy.encryption.method,
        "audit_valid": audit_valid,
        "audit_entries": audit_entries,
        "audit_error": audit_error,
    });
    serde_json::to_string(&payload).map_err(|err| PyValueError::new_err(err.to_string()))
}

/// Generates a local recipe signing key (`ed25519` or `hmac-sha256`) as JSON.
#[pyfunction]
#[pyo3(signature = (algorithm="ed25519"))]
fn generate_recipe_keypair(algorithm: &str) -> PyResult<String> {
    let payload = match algorithm.trim().to_ascii_lowercase().as_str() {
        "ed25519" => {
            let kp = generate_ed25519_keypair();
            serde_json::json!({
                "algorithm": "ed25519",
                "public_key": kp.public_hex,
                "secret_key": kp.secret_hex,
            })
        }
        "hmac-sha256" => {
            let secret = generate_hmac_key();
            serde_json::json!({
                "algorithm": "hmac-sha256",
                "public_key": serde_json::Value::Null,
                "secret_key": secret,
            })
        }
        other => {
            return Err(PyValueError::new_err(format!(
                "unsupported recipe signing algorithm '{other}'; expected 'ed25519' or 'hmac-sha256'"
            )));
        }
    };
    serde_json::to_string(&payload).map_err(|err| PyValueError::new_err(err.to_string()))
}

/// Saves a signed canonical `.rfr` recipe inside `policy.workspace.recipe_dir`.
#[pyfunction]
#[pyo3(signature = (policy_path, command, recipe_name, recipe_path, lang="en", signing_key=None))]
fn save_recipe_file(
    policy_path: &str,
    command: &str,
    recipe_name: &str,
    recipe_path: &str,
    lang: &str,
    signing_key: Option<&str>,
) -> PyResult<String> {
    let parsed_lang = CommandLang::parse_code(lang).ok_or_else(|| {
        PyValueError::new_err(format!(
            "unsupported command language '{lang}'; expected 'en' or 'id'"
        ))
    })?;
    let (policy, guard) = load_policy_and_guard(policy_path)?;
    let summary = save_recipe(
        command,
        parsed_lang,
        recipe_name,
        Path::new(recipe_path),
        signing_key,
        &policy,
        &guard,
    )
    .map_err(|err| PyValueError::new_err(err.to_string()))?;
    serde_json::to_string(&summary).map_err(|err| PyValueError::new_err(err.to_string()))
}

/// Verifies a `.rfr` recipe's canonical AST seal and cryptographic signature.
#[pyfunction]
#[pyo3(signature = (policy_path, recipe_path, verify_key=None))]
fn verify_recipe_file(
    policy_path: &str,
    recipe_path: &str,
    verify_key: Option<&str>,
) -> PyResult<String> {
    let (policy, guard) = load_policy_and_guard(policy_path)?;
    let (_, summary) = verify_and_load_recipe(Path::new(recipe_path), verify_key, &policy, &guard)
        .map_err(|err| PyValueError::new_err(err.to_string()))?;
    serde_json::to_string(&summary).map_err(|err| PyValueError::new_err(err.to_string()))
}

/// Verifies and previews a `.rfr` recipe without writing outputs.
#[pyfunction]
#[pyo3(signature = (policy_path, recipe_path, verify_key=None, confirmed_json=None))]
fn preview_recipe_file(
    policy_path: &str,
    recipe_path: &str,
    verify_key: Option<&str>,
    confirmed_json: Option<&str>,
) -> PyResult<String> {
    let (_, confirmed) = parse_lang_and_confirmations("en", confirmed_json)?;
    let (policy, guard) = load_policy_and_guard(policy_path)?;
    match preview_recipe(
        Path::new(recipe_path),
        verify_key,
        &policy,
        &guard,
        &confirmed,
    ) {
        Ok(preview) => {
            let payload = serde_json::json!({
                "status": "ok",
                "preview": preview,
            });
            serde_json::to_string(&payload).map_err(|err| PyValueError::new_err(err.to_string()))
        }
        Err(CoreError::ColumnNeedsConfirmation {
            typed,
            candidates,
            message,
        }) => {
            let payload = serde_json::json!({
                "status": "needs_confirmation",
                "typed": typed,
                "candidates": candidates,
                "message": message,
            });
            serde_json::to_string(&payload).map_err(|err| PyValueError::new_err(err.to_string()))
        }
        Err(err) => Err(PyValueError::new_err(err.to_string())),
    }
}

/// Verifies signature and atomically executes a `.rfr` recipe deterministically under `policy.toml`.
#[pyfunction]
#[pyo3(signature = (policy_path, recipe_path, verify_key=None, confirmed_json=None, audit_log_path=None, confirm_large_export=false))]
fn execute_recipe_file(
    policy_path: &str,
    recipe_path: &str,
    verify_key: Option<&str>,
    confirmed_json: Option<&str>,
    audit_log_path: Option<&str>,
    confirm_large_export: bool,
) -> PyResult<String> {
    let (_, confirmed) = parse_lang_and_confirmations("en", confirmed_json)?;
    let (policy, guard) = load_policy_and_guard(policy_path)?;
    let audit_path = audit_log_path.map(Path::new);

    match execute_recipe(
        Path::new(recipe_path),
        verify_key,
        &policy,
        &guard,
        &confirmed,
        audit_path,
        ExecutionOptions {
            confirm_large_export,
        },
    ) {
        Ok(exec_res) => {
            let payload = serde_json::json!({
                "status": "ok",
                "result": exec_res,
            });
            serde_json::to_string(&payload).map_err(|err| PyValueError::new_err(err.to_string()))
        }
        Err(CoreError::ColumnNeedsConfirmation {
            typed,
            candidates,
            message,
        }) => {
            let payload = serde_json::json!({
                "status": "needs_confirmation",
                "typed": typed,
                "candidates": candidates,
                "message": message,
            });
            serde_json::to_string(&payload).map_err(|err| PyValueError::new_err(err.to_string()))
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
    m.add_function(wrap_pyfunction!(inspect_data_file, m)?)?;
    m.add_function(wrap_pyfunction!(convert_data_file, m)?)?;
    m.add_function(wrap_pyfunction!(preview_command_file, m)?)?;
    m.add_function(wrap_pyfunction!(execute_command_file, m)?)?;
    m.add_function(wrap_pyfunction!(generate_age_identity, m)?)?;
    m.add_function(wrap_pyfunction!(security_audit_summary, m)?)?;
    m.add_function(wrap_pyfunction!(generate_recipe_keypair, m)?)?;
    m.add_function(wrap_pyfunction!(save_recipe_file, m)?)?;
    m.add_function(wrap_pyfunction!(verify_recipe_file, m)?)?;
    m.add_function(wrap_pyfunction!(preview_recipe_file, m)?)?;
    m.add_function(wrap_pyfunction!(execute_recipe_file, m)?)?;
    Ok(())
}
