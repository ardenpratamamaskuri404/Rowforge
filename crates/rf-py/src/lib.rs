#![forbid(unsafe_code)]

//! PyO3 FFI boundary exposing Rowforge's Rust core as `rowforge_core`.

use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};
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
    PathGuard, Policy, PolicyUpdates, SecurityError,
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

fn policy_config_json(policy: &Policy) -> PyResult<String> {
    let perms = policy.active_permissions();
    let payload = serde_json::json!({
        "workspace": {
            "input_dirs": policy.workspace.input_dirs,
            "output_dir": policy.workspace.output_dir,
            "recipe_dir": policy.workspace.recipe_dir,
        },
        "limits": {
            "max_input_mb": policy.limits.max_input_mb,
            "max_rows": policy.limits.max_rows,
            "max_output_rows": policy.limits.max_output_rows,
        },
        "files": {
            "allowed_read": policy.files.allowed_read,
            "allowed_write": policy.files.allowed_write,
            "block_macros": policy.files.block_macros,
            "allow_symlinks": policy.files.allow_symlinks,
            "block_unc_paths": policy.files.block_unc_paths,
        },
        "roles": {
            "active_role": policy.roles.active_role.as_str(),
            "require_policy_signature": policy.roles.require_policy_signature,
            "can_preview": perms.can_preview,
            "can_export": perms.can_export,
            "max_export_rows": perms.max_export_rows,
            "can_unmask": perms.can_unmask,
            "can_modify_policy": perms.can_modify_policy,
        },
        "export": {
            "allow_full_export": policy.export.allow_full_export,
            "require_confirmation_over_rows": policy.export.require_confirmation_over_rows,
            "mask_columns": policy.export.mask_columns,
            "watermark": policy.export.watermark,
        },
        "encryption": {
            "enabled": policy.encryption.enabled,
            "method": policy.encryption.method,
            "recipient_key_file": policy.encryption.recipient_key_file,
        },
        "recipes": {
            "require_signature": policy.recipes.require_signature,
            "signing_algorithm": policy.recipes.signing_algorithm,
        },
    });
    serde_json::to_string(&payload).map_err(|err| PyValueError::new_err(err.to_string()))
}

/// Provisions `base_dir/{input,output,recipes}` and default `policy.toml` on first launch.
#[pyfunction]
fn bootstrap_workspace(base_dir: &str) -> PyResult<String> {
    let base = Path::new(base_dir);
    let input_dir = base.join("input");
    let output_dir = base.join("output");
    let recipe_dir = base.join("recipes");
    let policy_path = base.join("policy.toml");
    let audit_log_path = base.join("audit.log");

    std::fs::create_dir_all(&input_dir).map_err(|err| PyValueError::new_err(err.to_string()))?;
    std::fs::create_dir_all(&output_dir).map_err(|err| PyValueError::new_err(err.to_string()))?;
    std::fs::create_dir_all(&recipe_dir).map_err(|err| PyValueError::new_err(err.to_string()))?;

    if !policy_path.exists() {
        let policy = Policy::default_for_workspace(
            input_dir.clone(),
            output_dir.clone(),
            recipe_dir.clone(),
        )
        .map_err(|err| PyValueError::new_err(err.to_string()))?;
        policy
            .save_to_file(&policy_path)
            .map_err(|err| PyValueError::new_err(err.to_string()))?;
    } else {
        let _ = Policy::load_from_file(&policy_path)
            .map_err(|err| PyValueError::new_err(err.to_string()))?;
    }

    let payload = serde_json::json!({
        "workspace_dir": base,
        "policy_path": policy_path,
        "input_dir": input_dir,
        "output_dir": output_dir,
        "recipe_dir": recipe_dir,
        "audit_log_path": audit_log_path,
    });
    serde_json::to_string(&payload).map_err(|err| PyValueError::new_err(err.to_string()))
}

/// Returns structured workspace, role, export, encryption, and recipe configuration from `policy.toml`.
#[pyfunction]
fn get_policy_config(policy_path: &str) -> PyResult<String> {
    let policy = Policy::load_from_file(Path::new(policy_path))
        .map_err(|err| PyValueError::new_err(err.to_string()))?;
    policy_config_json(&policy)
}

/// Validates role (`admin` only) and atomically updates `policy.toml` settings.
#[pyfunction]
fn save_policy_config(policy_path: &str, updates_json: &str) -> PyResult<String> {
    let mut policy = Policy::load_from_file(Path::new(policy_path))
        .map_err(|err| PyValueError::new_err(err.to_string()))?;
    let updates: PolicyUpdates = serde_json::from_str(updates_json)
        .map_err(|err| PyValueError::new_err(format!("invalid policy updates JSON: {err}")))?;
    policy
        .apply_updates_and_save(Path::new(policy_path), updates)
        .map_err(|err| PyValueError::new_err(err.to_string()))?;
    policy_config_json(&policy)
}

/// Reads hash-chain integrity status and recent sanitized entries from `audit.log`.
#[pyfunction]
#[pyo3(signature = (audit_log_path, limit=200))]
fn read_audit_entries(audit_log_path: &str, limit: usize) -> PyResult<String> {
    let snapshot = AuditLog::new(audit_log_path)
        .read_snapshot(limit)
        .map_err(|err| PyValueError::new_err(err.to_string()))?;
    serde_json::to_string(&snapshot).map_err(|err| PyValueError::new_err(err.to_string()))
}

/// Lists and verifies `.rfr` recipes inside `policy.workspace.recipe_dir`.
#[pyfunction]
#[pyo3(signature = (policy_path, verify_key=None))]
fn list_recipe_files(policy_path: &str, verify_key: Option<&str>) -> PyResult<String> {
    let (policy, guard) = load_policy_and_guard(policy_path)?;
    if !policy.workspace.recipe_dir.exists() {
        return Ok("[]".to_owned());
    }

    let mut entries: Vec<PathBuf> = std::fs::read_dir(&policy.workspace.recipe_dir)
        .map_err(|err| PyValueError::new_err(err.to_string()))?
        .filter_map(|res| res.ok().map(|e| e.path()))
        .filter(|p| {
            p.is_file()
                && p.extension()
                    .and_then(|s| s.to_str())
                    .is_some_and(|e| e.eq_ignore_ascii_case("rfr"))
        })
        .collect();
    entries.sort();

    let mut cards = Vec::with_capacity(entries.len());
    for path in entries {
        match verify_and_load_recipe(&path, verify_key, &policy, &guard) {
            Ok((signed_recipe, summary)) => {
                cards.push(serde_json::json!({
                    "recipe_path": summary.recipe_path,
                    "name": summary.name,
                    "lang": summary.lang,
                    "algorithm": summary.algorithm,
                    "signed": summary.signed,
                    "verified": true,
                    "ast_sha256": summary.ast_sha256,
                    "explanation": summary.explanation,
                    "raw_command": signed_recipe.payload.raw_command,
                    "error": serde_json::Value::Null,
                }));
            }
            Err(err) => {
                let fallback_name = path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("recipe")
                    .to_owned();
                cards.push(serde_json::json!({
                    "recipe_path": path.display().to_string(),
                    "name": fallback_name,
                    "lang": "en",
                    "algorithm": policy.recipes.signing_algorithm,
                    "signed": false,
                    "verified": false,
                    "ast_sha256": "",
                    "explanation": "",
                    "raw_command": "",
                    "error": err.to_string(),
                }));
            }
        }
    }

    serde_json::to_string(&cards).map_err(|err| PyValueError::new_err(err.to_string()))
}

/// Safely deletes an existing `.rfr` recipe inside `policy.workspace.recipe_dir`.
#[pyfunction]
fn delete_recipe_file(policy_path: &str, recipe_path: &str) -> PyResult<bool> {
    let (policy, guard) = load_policy_and_guard(policy_path)?;
    let canonical = guard
        .validate_recipe_path(&policy.workspace.recipe_dir, Path::new(recipe_path), false)
        .map_err(|err| PyValueError::new_err(err.to_string()))?;
    std::fs::remove_file(canonical).map_err(|err| PyValueError::new_err(err.to_string()))?;
    Ok(true)
}

/// Safely deletes an unconsumed output file inside `policy.workspace.output_dir` (Undo helper).
#[pyfunction]
fn remove_output_file(policy_path: &str, output_path: &str) -> PyResult<bool> {
    let (_policy, guard) = load_policy_and_guard(policy_path)?;
    let canonical = guard
        .validate_write_path(Path::new(output_path))
        .map_err(|err| PyValueError::new_err(err.to_string()))?;
    if !canonical.exists() {
        return Ok(false);
    }
    std::fs::remove_file(canonical).map_err(|err| PyValueError::new_err(err.to_string()))?;
    Ok(true)
}

/// Verifies an external file (no symlinks/UNC/macros/oversize) and copies it into `input_dirs[0]`.
#[pyfunction]
fn stage_input_file(policy_path: &str, source_path: &str) -> PyResult<String> {
    let (policy, guard) = load_policy_and_guard(policy_path)?;
    let src = Path::new(source_path);
    if let Ok(canon) = guard.validate_read_path(src) {
        let payload = serde_json::json!({
            "staged": false,
            "path": canon.display().to_string(),
        });
        return serde_json::to_string(&payload)
            .map_err(|err| PyValueError::new_err(err.to_string()));
    }

    let safe_src = guard
        .validate_external_import_file(src)
        .map_err(|err| PyValueError::new_err(err.to_string()))?;

    let ext = safe_src
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    if policy.files.block_macros
        && matches!(ext.as_str(), "xlsm" | "xlsb" | "xls" | "xltm" | "xlam")
    {
        return Err(PyValueError::new_err(
            "Macro-enabled files are blocked for security. Re-save as .xlsx.",
        ));
    }
    let allowed = policy
        .files
        .allowed_read
        .iter()
        .any(|e| e.trim_start_matches('.').eq_ignore_ascii_case(&ext));
    if !allowed {
        return Err(PyValueError::new_err(format!(
            "unsupported file extension '.{ext}'; allowed: {}",
            policy.files.allowed_read.join(", ")
        )));
    }

    let meta =
        std::fs::metadata(&safe_src).map_err(|err| PyValueError::new_err(err.to_string()))?;
    let max_bytes = policy.limits.max_input_mb.saturating_mul(1024 * 1024);
    if meta.len() > max_bytes {
        return Err(PyValueError::new_err(format!(
            "file exceeds policy max_input_mb ({} MB)",
            policy.limits.max_input_mb
        )));
    }

    let input_root = guard
        .input_roots()
        .first()
        .ok_or_else(|| PyValueError::new_err("workspace has no configured input_dirs"))?;
    let file_name = safe_src
        .file_name()
        .ok_or_else(|| PyValueError::new_err("source file must have a valid file name"))?;
    let dest = input_root.join(file_name);
    std::fs::copy(&safe_src, &dest).map_err(|err| PyValueError::new_err(err.to_string()))?;
    let canonical_dest = guard
        .validate_read_path(&dest)
        .map_err(|err| PyValueError::new_err(err.to_string()))?;

    let payload = serde_json::json!({
        "staged": true,
        "path": canonical_dest.display().to_string(),
    });
    serde_json::to_string(&payload).map_err(|err| PyValueError::new_err(err.to_string()))
}

/// Generates a synthetic messy CSV inside `workspace.input_dirs[0]` for offline onboarding.
#[pyfunction]
#[pyo3(signature = (policy_path, row_count=500))]
fn create_sample_dataset(policy_path: &str, row_count: usize) -> PyResult<String> {
    let (_policy, guard) = load_policy_and_guard(policy_path)?;
    let input_root = guard
        .input_roots()
        .first()
        .ok_or_else(|| PyValueError::new_err("workspace has no configured input_dirs"))?;

    let capped = row_count.clamp(10, 50_000);
    let sample_path = input_root.join("sample_staff_messy.csv");
    let mut file = std::fs::File::create(&sample_path)
        .map_err(|err| PyValueError::new_err(err.to_string()))?;
    writeln!(file, "id,name,nik,email,city,status,join_date,salary")
        .map_err(|err| PyValueError::new_err(err.to_string()))?;

    let cities = ["Jakarta", "Bandung", "Surabaya", "Medan"];
    let statuses = ["active", "inactive", "on_leave"];
    for idx in 1..=capped {
        // Inject intentional synthetic messy artifacts: duplicate rows every 25, blank email every 15, mixed dates.
        let effective_idx = if idx % 25 == 0 { idx - 1 } else { idx };
        let city = cities[effective_idx % cities.len()];
        let status = statuses[effective_idx % statuses.len()];
        let year = 2015 + (effective_idx % 10);
        let month = 1 + (effective_idx % 12);
        let day = 1 + (effective_idx % 28);
        let date_str = if effective_idx % 3 == 0 {
            format!("{day:02}/{month:02}/{year}")
        } else {
            format!("{year}-{month:02}-{day:02}")
        };
        let email = if effective_idx % 15 == 0 {
            String::new()
        } else {
            format!("staff{effective_idx}@example.local")
        };
        let salary = 5_000_000 + (effective_idx % 20) * 350_000;
        let line = format!(
            "{effective_idx},Staff {effective_idx},3201010101{:06},{email},{city},{status},{date_str},{salary}",
            effective_idx
        );
        writeln!(file, "{line}").map_err(|err| PyValueError::new_err(err.to_string()))?;
    }
    file.flush()
        .map_err(|err| PyValueError::new_err(err.to_string()))?;

    let canonical = guard
        .validate_read_path(&sample_path)
        .map_err(|err| PyValueError::new_err(err.to_string()))?;
    let payload = serde_json::json!({
        "path": canonical.display().to_string(),
        "rows": capped,
    });
    serde_json::to_string(&payload).map_err(|err| PyValueError::new_err(err.to_string()))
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
    m.add_function(wrap_pyfunction!(bootstrap_workspace, m)?)?;
    m.add_function(wrap_pyfunction!(get_policy_config, m)?)?;
    m.add_function(wrap_pyfunction!(save_policy_config, m)?)?;
    m.add_function(wrap_pyfunction!(read_audit_entries, m)?)?;
    m.add_function(wrap_pyfunction!(list_recipe_files, m)?)?;
    m.add_function(wrap_pyfunction!(delete_recipe_file, m)?)?;
    m.add_function(wrap_pyfunction!(remove_output_file, m)?)?;
    m.add_function(wrap_pyfunction!(stage_input_file, m)?)?;
    m.add_function(wrap_pyfunction!(create_sample_dataset, m)?)?;
    Ok(())
}
