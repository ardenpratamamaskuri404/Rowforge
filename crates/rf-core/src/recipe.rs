use std::collections::HashMap;
use std::io::Write;
use std::path::Path;

use rf_security::{
    redact_command_literals, restrict_file_permissions, sha256_hex, sign_bytes_ed25519,
    sign_bytes_hmac_sha256, verify_bytes_ed25519, verify_bytes_hmac_sha256, PathGuard, Policy,
    SecurityError,
};
use serde::{Deserialize, Serialize};
use tempfile::NamedTempFile;

use crate::ast::CommandAst;
use crate::errors::{CommandLang, CoreError};
use crate::executor::{
    execute_ast_with_options, preview_ast, ExecutionOptions, ExecutionResult, PreviewResult,
};
use crate::parser::parse_command;
use crate::planner::explain_ast;

const RECIPE_FORMAT_VERSION: u32 = 1;

/// Canonical serialized recipe payload covered by `ast_sha256` and cryptographic signature.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RecipePayload {
    pub format_version: u32,
    pub name: String,
    pub lang: CommandLang,
    pub raw_command: String,
    pub ast: CommandAst,
    pub explanation: String,
    pub ast_sha256: String,
}

/// Signed Rowforge recipe (`.rfr`) persisted inside `policy.workspace.recipe_dir`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SignedRecipe {
    pub payload: RecipePayload,
    pub algorithm: String,
    pub signature: Option<String>,
}

/// Metadata returned when saving a `.rfr` recipe.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SavedRecipeSummary {
    pub recipe_path: String,
    pub name: String,
    pub lang: CommandLang,
    pub algorithm: String,
    pub signed: bool,
    pub ast_sha256: String,
    pub explanation: String,
}

/// Metadata returned after verifying an existing `.rfr` recipe file.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VerifiedRecipeSummary {
    pub recipe_path: String,
    pub name: String,
    pub lang: CommandLang,
    pub algorithm: String,
    pub signed: bool,
    pub ast_sha256: String,
    pub explanation: String,
}

fn canonical_ast_sha256(ast: &CommandAst) -> Result<String, CoreError> {
    let bytes = serde_json::to_vec(ast)
        .map_err(|e| CoreError::Execution(format!("failed to serialize canonical AST: {e}")))?;
    Ok(sha256_hex(&bytes))
}

fn canonical_payload_bytes(payload: &RecipePayload) -> Result<Vec<u8>, CoreError> {
    serde_json::to_vec(payload).map_err(|e| {
        CoreError::Execution(format!("failed to serialize canonical recipe payload: {e}"))
    })
}

fn resolve_key_material(key_or_path: Option<&str>) -> Result<Option<String>, CoreError> {
    let raw = match key_or_path {
        Some(s) if !s.trim().is_empty() => s.trim().to_owned(),
        _ => match std::env::var("ROWFORGE_RECIPE_KEY") {
            Ok(v) if !v.trim().is_empty() => v.trim().to_owned(),
            _ => return Ok(None),
        },
    };

    let candidate = Path::new(&raw);
    if candidate.is_file() {
        let content = std::fs::read_to_string(candidate)?;
        for line in content.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            return Ok(Some(trimmed.to_owned()));
        }
        return Err(CoreError::Security(SecurityError::SignatureInvalid(
            format!(
                "key file '{}' contains no key material",
                candidate.display()
            ),
        )));
    }

    Ok(Some(raw))
}

/// Compiles a natural-language command into canonical AST JSON, signs it with the configured
/// Ed25519 or HMAC-SHA256 secret key, and atomically saves `.rfr` inside `recipe_dir`.
pub fn save_recipe(
    raw_command: &str,
    lang: CommandLang,
    recipe_name: &str,
    recipe_path: &Path,
    signing_key_or_path: Option<&str>,
    policy: &Policy,
    guard: &PathGuard,
) -> Result<SavedRecipeSummary, CoreError> {
    rf_io::ensure_no_bidi(recipe_name, "recipe name")?;
    let trimmed_name = recipe_name.trim();
    if trimmed_name.is_empty() {
        return Err(CoreError::Validation(
            "Recipe name cannot be empty.".to_owned(),
        ));
    }

    let canonical_out =
        guard.validate_recipe_path(&policy.workspace.recipe_dir, recipe_path, true)?;
    let ast = parse_command(raw_command, lang)?;
    let explanation = explain_ast(&ast);
    let ast_sha256 = canonical_ast_sha256(&ast)?;
    let redacted_cmd = redact_command_literals(raw_command, &policy.export.mask_columns);

    let payload = RecipePayload {
        format_version: RECIPE_FORMAT_VERSION,
        name: trimmed_name.to_owned(),
        lang,
        raw_command: redacted_cmd,
        ast,
        explanation: explanation.clone(),
        ast_sha256: ast_sha256.clone(),
    };

    let algo = policy.recipes.signing_algorithm.to_ascii_lowercase();
    let key_opt = resolve_key_material(signing_key_or_path)?;

    let signature = match key_opt {
        Some(secret_hex) => {
            let payload_bytes = canonical_payload_bytes(&payload)?;
            let sig = match algo.as_str() {
                "ed25519" => sign_bytes_ed25519(&secret_hex, &payload_bytes)?,
                "hmac-sha256" => sign_bytes_hmac_sha256(&secret_hex, &payload_bytes)?,
                other => {
                    return Err(CoreError::Security(SecurityError::PolicyInvalid(format!(
                        "unsupported recipes.signing_algorithm '{other}'"
                    ))));
                }
            };
            Some(sig)
        }
        None => {
            if policy.recipes.require_signature {
                return Err(CoreError::Security(SecurityError::SignatureInvalid(
                    "policy.recipes.require_signature = true requires a signing key (`--key` or ROWFORGE_RECIPE_KEY)"
                        .to_owned(),
                )));
            }
            None
        }
    };

    let signed = signature.is_some();
    let recipe = SignedRecipe {
        payload,
        algorithm: algo.clone(),
        signature,
    };

    let json_pretty = serde_json::to_string_pretty(&recipe)
        .map_err(|e| CoreError::Execution(format!("failed to encode recipe JSON: {e}")))?;

    let parent = canonical_out.parent().ok_or_else(|| {
        CoreError::Execution("recipe output path must have a parent directory".to_owned())
    })?;
    let mut temp = NamedTempFile::new_in(parent)?;
    temp.write_all(json_pretty.as_bytes())?;
    temp.write_all(b"\n")?;
    temp.flush()?;
    temp.persist(&canonical_out)
        .map_err(|e| CoreError::Io(rf_io::IoError::Io(e.error)))?;
    restrict_file_permissions(&canonical_out)?;

    Ok(SavedRecipeSummary {
        recipe_path: canonical_out.display().to_string(),
        name: trimmed_name.to_owned(),
        lang,
        algorithm: algo,
        signed,
        ast_sha256,
        explanation,
    })
}

/// Reads and verifies a `.rfr` recipe's canonical AST digest and cryptographic signature.
pub fn verify_and_load_recipe(
    recipe_path: &Path,
    verify_key_or_path: Option<&str>,
    policy: &Policy,
    guard: &PathGuard,
) -> Result<(SignedRecipe, VerifiedRecipeSummary), CoreError> {
    let canonical_in =
        guard.validate_recipe_path(&policy.workspace.recipe_dir, recipe_path, false)?;
    let raw = std::fs::read_to_string(&canonical_in)?;
    let recipe: SignedRecipe = serde_json::from_str(&raw).map_err(|e| {
        CoreError::Security(SecurityError::SignatureInvalid(format!(
            "corrupted recipe file '{}': {e}",
            canonical_in.display()
        )))
    })?;

    if recipe.payload.format_version != RECIPE_FORMAT_VERSION {
        return Err(CoreError::Security(SecurityError::SignatureInvalid(
            format!(
                "unsupported recipe format version {}; expected {}",
                recipe.payload.format_version, RECIPE_FORMAT_VERSION
            ),
        )));
    }

    let recomputed_ast_hash = canonical_ast_sha256(&recipe.payload.ast)?;
    if recomputed_ast_hash != recipe.payload.ast_sha256 {
        return Err(CoreError::Security(SecurityError::SignatureInvalid(
            "recipe canonical AST digest mismatch (file was tampered)".to_owned(),
        )));
    }

    let algo = recipe.algorithm.to_ascii_lowercase();
    if policy.recipes.require_signature
        && algo != policy.recipes.signing_algorithm.to_ascii_lowercase()
    {
        return Err(CoreError::Security(SecurityError::SignatureInvalid(
            format!(
                "recipe algorithm '{}' does not match policy '{}'",
                recipe.algorithm, policy.recipes.signing_algorithm
            ),
        )));
    }

    let signed = match &recipe.signature {
        Some(sig) => {
            let key_hex = resolve_key_material(verify_key_or_path)?.ok_or_else(|| {
                CoreError::Security(SecurityError::SignatureInvalid(
                    "signed recipe requires a verification key (`--key` or ROWFORGE_RECIPE_KEY)"
                        .to_owned(),
                ))
            })?;
            let payload_bytes = canonical_payload_bytes(&recipe.payload)?;
            match algo.as_str() {
                "ed25519" => verify_bytes_ed25519(&key_hex, &payload_bytes, sig)?,
                "hmac-sha256" => verify_bytes_hmac_sha256(&key_hex, &payload_bytes, sig)?,
                other => {
                    return Err(CoreError::Security(SecurityError::SignatureInvalid(
                        format!("unsupported recipe signing algorithm '{other}'"),
                    )));
                }
            }
            true
        }
        None => {
            if policy.recipes.require_signature {
                return Err(CoreError::Security(SecurityError::SignatureInvalid(
                    "unsigned recipe rejected because policy.recipes.require_signature = true"
                        .to_owned(),
                )));
            }
            false
        }
    };

    let summary = VerifiedRecipeSummary {
        recipe_path: canonical_in.display().to_string(),
        name: recipe.payload.name.clone(),
        lang: recipe.payload.lang,
        algorithm: algo,
        signed,
        ast_sha256: recipe.payload.ast_sha256.clone(),
        explanation: recipe.payload.explanation.clone(),
    };

    Ok((recipe, summary))
}

/// Verifies a `.rfr` recipe and previews its deterministic plan without writing outputs.
pub fn preview_recipe(
    recipe_path: &Path,
    verify_key_or_path: Option<&str>,
    policy: &Policy,
    guard: &PathGuard,
    confirmed_columns: &HashMap<String, String>,
) -> Result<PreviewResult, CoreError> {
    let (recipe, _) = verify_and_load_recipe(recipe_path, verify_key_or_path, policy, guard)?;
    preview_ast(&recipe.payload.ast, policy, guard, confirmed_columns)
}

/// Verifies a signed `.rfr` recipe and executes its canonical AST deterministically.
pub fn execute_recipe(
    recipe_path: &Path,
    verify_key_or_path: Option<&str>,
    policy: &Policy,
    guard: &PathGuard,
    confirmed_columns: &HashMap<String, String>,
    audit_log_path: Option<&Path>,
    options: ExecutionOptions,
) -> Result<ExecutionResult, CoreError> {
    let (recipe, _) = verify_and_load_recipe(recipe_path, verify_key_or_path, policy, guard)?;
    let display_cmd = format!(
        "recipe '{}' ({}): {}",
        recipe.payload.name, recipe.algorithm, recipe.payload.raw_command
    );
    execute_ast_with_options(
        &recipe.payload.ast,
        &display_cmd,
        policy,
        guard,
        confirmed_columns,
        audit_log_path,
        options,
    )
}
