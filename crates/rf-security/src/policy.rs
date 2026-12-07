use std::collections::HashSet;
use std::io::Write;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use tempfile::NamedTempFile;

use crate::errors::SecurityError;
use crate::path_guard::PathGuard;

const MACRO_EXTENSIONS: &[&str] = &["xlsm", "xlsb", "xls", "xltm", "xlam"];

/// Execution role governing preview, export, unmask, and policy permissions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    Viewer,
    Operator,
    Admin,
}

impl Role {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Viewer => "viewer",
            Self::Operator => "operator",
            Self::Admin => "admin",
        }
    }
}

/// Mutable subset of policy fields editable by an admin via desktop Settings UI.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PolicyUpdates {
    pub input_dirs: Option<Vec<PathBuf>>,
    pub output_dir: Option<PathBuf>,
    pub recipe_dir: Option<PathBuf>,
    pub mask_columns: Option<Vec<String>>,
    pub allow_full_export: Option<bool>,
    pub require_confirmation_over_rows: Option<u64>,
    pub watermark: Option<bool>,
    pub encryption_enabled: Option<bool>,
    pub encryption_method: Option<String>,
    pub recipient_key_file: Option<String>,
    pub require_recipe_signature: Option<bool>,
    pub signing_algorithm: Option<String>,
}

/// Complete `policy.toml` configuration structure.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Policy {
    pub workspace: WorkspacePolicy,
    pub limits: LimitsPolicy,
    pub files: FilesPolicy,
    pub roles: RolesPolicy,
    pub export: ExportPolicy,
    pub encryption: EncryptionPolicy,
    pub recipes: RecipesPolicy,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkspacePolicy {
    pub input_dirs: Vec<PathBuf>,
    pub output_dir: PathBuf,
    pub recipe_dir: PathBuf,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LimitsPolicy {
    pub max_input_mb: u64,
    pub max_rows: u64,
    pub max_output_rows: u64,
    pub max_columns: usize,
    pub max_cell_chars: usize,
    pub max_decompress_ratio: u64,
    pub max_total_uncompressed_mb: u64,
    pub max_zip_entries: usize,
    pub timeout_seconds: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FilesPolicy {
    pub allowed_read: Vec<String>,
    pub allowed_write: Vec<String>,
    pub block_macros: bool,
    pub allow_symlinks: bool,
    pub block_unc_paths: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RolesPolicy {
    pub active_role: Role,
    pub require_policy_signature: bool,
    pub viewer: RolePermissions,
    pub operator: RolePermissions,
    pub admin: RolePermissions,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RolePermissions {
    pub can_preview: bool,
    pub can_export: bool,
    pub max_export_rows: u64,
    pub can_unmask: bool,
    pub can_modify_policy: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExportPolicy {
    pub allow_full_export: bool,
    pub require_confirmation_over_rows: u64,
    pub mask_columns: Vec<String>,
    pub watermark: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EncryptionPolicy {
    pub enabled: bool,
    pub method: String,
    pub recipient_key_file: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecipesPolicy {
    pub require_signature: bool,
    pub signing_algorithm: String,
}

impl Policy {
    /// Parses a TOML string and runs strict security validation.
    pub fn from_toml_str(toml_content: &str) -> Result<Self, SecurityError> {
        let policy: Self = toml::from_str(toml_content)?;
        policy.validate()?;
        Ok(policy)
    }

    /// Loads and validates `policy.toml` from disk, verifying outside-workspace rules and
    /// detached Ed25519 signature when `require_policy_signature = true`.
    pub fn load_from_file(path: &Path) -> Result<Self, SecurityError> {
        let raw = std::fs::read_to_string(path)?;
        let policy = Self::from_toml_str(&raw)?;
        policy.ensure_policy_outside_data_dirs(path)?;
        if policy.roles.require_policy_signature {
            crate::crypto::verify_policy_signature_file(path, &raw)?;
        }
        Ok(policy)
    }

    /// Builds a default workspace policy with safe defaults for first-launch provisioning.
    pub fn default_for_workspace(
        input_dir: PathBuf,
        output_dir: PathBuf,
        recipe_dir: PathBuf,
    ) -> Result<Self, SecurityError> {
        let mut policy = Self::from_toml_str(include_str!("../../../policy.example.toml"))?;
        policy.workspace.input_dirs = vec![input_dir];
        policy.workspace.output_dir = output_dir;
        policy.workspace.recipe_dir = recipe_dir;
        policy.validate()?;
        Ok(policy)
    }

    /// Validates and atomically persists `policy.toml` outside input/output data dirs.
    pub fn save_to_file(&self, path: &Path) -> Result<(), SecurityError> {
        self.validate()?;
        self.ensure_policy_outside_data_dirs(path)?;

        let encoded = toml::to_string_pretty(self)
            .map_err(|err| SecurityError::PolicyInvalid(format!("failed to encode TOML: {err}")))?;
        let parent = path.parent().ok_or_else(|| {
            SecurityError::PolicyInvalid("policy path must have a parent directory".to_owned())
        })?;
        if !parent.exists() {
            std::fs::create_dir_all(parent)?;
        }

        let mut tmp = NamedTempFile::new_in(parent)?;
        tmp.write_all(encoded.as_bytes())?;
        tmp.flush()?;
        tmp.persist(path).map_err(|err| err.error)?;
        crate::crypto::restrict_file_permissions(path)?;
        Ok(())
    }

    /// Enforces `can_modify_policy`, applies validated updates, and persists atomically.
    pub fn apply_updates_and_save(
        &mut self,
        path: &Path,
        updates: PolicyUpdates,
    ) -> Result<(), SecurityError> {
        if !self.active_permissions().can_modify_policy {
            return Err(SecurityError::PolicyInvalid(format!(
                "modifying policy settings requires an admin role (active role: '{}')",
                self.roles.active_role.as_str()
            )));
        }
        if self.roles.require_policy_signature {
            return Err(SecurityError::PolicyInvalid(
                "policy is cryptographically locked (`require_policy_signature = true`); edit and re-sign externally"
                    .to_owned(),
            ));
        }

        if let Some(dirs) = updates.input_dirs {
            for dir in &dirs {
                PathGuard::normalize_lexical(dir)?;
                std::fs::create_dir_all(dir)?;
            }
            self.workspace.input_dirs = dirs;
        }
        if let Some(out) = updates.output_dir {
            PathGuard::normalize_lexical(&out)?;
            std::fs::create_dir_all(&out)?;
            self.workspace.output_dir = out;
        }
        if let Some(rec) = updates.recipe_dir {
            PathGuard::normalize_lexical(&rec)?;
            std::fs::create_dir_all(&rec)?;
            self.workspace.recipe_dir = rec;
        }
        if let Some(cols) = updates.mask_columns {
            self.export.mask_columns = cols
                .into_iter()
                .map(|c| c.trim().to_owned())
                .filter(|c| !c.is_empty())
                .collect();
        }
        if let Some(v) = updates.allow_full_export {
            self.export.allow_full_export = v;
        }
        if let Some(v) = updates.require_confirmation_over_rows {
            self.export.require_confirmation_over_rows = v;
        }
        if let Some(v) = updates.watermark {
            self.export.watermark = v;
        }
        if let Some(v) = updates.encryption_enabled {
            self.encryption.enabled = v;
        }
        if let Some(v) = updates.encryption_method {
            self.encryption.method = v.trim().to_ascii_lowercase();
        }
        if let Some(v) = updates.recipient_key_file {
            self.encryption.recipient_key_file = v.trim().to_owned();
        }
        if let Some(v) = updates.require_recipe_signature {
            self.recipes.require_signature = v;
        }
        if let Some(v) = updates.signing_algorithm {
            self.recipes.signing_algorithm = v.trim().to_ascii_lowercase();
        }

        self.save_to_file(path)
    }

    /// Returns permissions for the currently active role.
    #[must_use]
    pub fn active_permissions(&self) -> &RolePermissions {
        match self.roles.active_role {
            Role::Viewer => &self.roles.viewer,
            Role::Operator => &self.roles.operator,
            Role::Admin => &self.roles.admin,
        }
    }

    /// Validates invariants across limits, formats, paths, roles, and crypto settings.
    pub fn validate(&self) -> Result<(), SecurityError> {
        if self.workspace.input_dirs.is_empty() {
            return Err(SecurityError::PolicyInvalid(
                "workspace.input_dirs must contain at least one directory".to_owned(),
            ));
        }

        if self.limits.max_input_mb == 0
            || self.limits.max_rows == 0
            || self.limits.max_output_rows == 0
            || self.limits.max_columns == 0
            || self.limits.max_cell_chars == 0
            || self.limits.max_decompress_ratio == 0
            || self.limits.max_total_uncompressed_mb == 0
            || self.limits.max_zip_entries == 0
            || self.limits.timeout_seconds == 0
        {
            return Err(SecurityError::PolicyInvalid(
                "all numeric resource limits must be greater than 0".to_owned(),
            ));
        }

        if self.limits.max_output_rows > self.limits.max_rows {
            return Err(SecurityError::PolicyInvalid(
                "limits.max_output_rows cannot exceed limits.max_rows".to_owned(),
            ));
        }

        if self.files.allowed_read.is_empty() || self.files.allowed_write.is_empty() {
            return Err(SecurityError::PolicyInvalid(
                "files.allowed_read and files.allowed_write must not be empty".to_owned(),
            ));
        }

        if self.files.block_macros {
            for ext in &self.files.allowed_read {
                let normalized = ext.trim_start_matches('.').to_ascii_lowercase();
                if MACRO_EXTENSIONS.contains(&normalized.as_str()) {
                    return Err(SecurityError::PolicyInvalid(format!(
                        "macro-capable extension '{ext}' cannot be in allowed_read while block_macros = true"
                    )));
                }
            }
        }

        if self.roles.viewer.can_export || self.roles.viewer.can_unmask {
            return Err(SecurityError::PolicyInvalid(
                "viewer role must never hold export or unmask permissions".to_owned(),
            ));
        }

        if self.export.allow_full_export && self.roles.active_role != Role::Admin {
            return Err(SecurityError::PolicyInvalid(
                "export.allow_full_export = true requires active_role = \"admin\"".to_owned(),
            ));
        }

        match self.encryption.method.as_str() {
            "age" | "passphrase" => {}
            other => {
                return Err(SecurityError::PolicyInvalid(format!(
                    "unsupported encryption.method '{other}' (expected 'age' or 'passphrase')"
                )));
            }
        }

        if self.encryption.enabled
            && self.encryption.method == "age"
            && self.encryption.recipient_key_file.trim().is_empty()
        {
            return Err(SecurityError::PolicyInvalid(
                "encryption.recipient_key_file is required when encryption.enabled = true with method = 'age'"
                    .to_owned(),
            ));
        }

        match self.recipes.signing_algorithm.as_str() {
            "ed25519" | "hmac-sha256" => {}
            other => {
                return Err(SecurityError::PolicyInvalid(format!(
                    "unsupported recipes.signing_algorithm '{other}'"
                )));
            }
        }

        // Prevent output_dir from matching an input_dir literally (prevents overwriting source datasets).
        let output_norm = PathGuard::normalize_lexical(&self.workspace.output_dir)?;
        let mut seen_inputs = HashSet::new();
        for dir in &self.workspace.input_dirs {
            let in_norm = PathGuard::normalize_lexical(dir)?;
            if in_norm == output_norm {
                return Err(SecurityError::PolicyInvalid(
                    "workspace.output_dir must not overlap with workspace.input_dirs".to_owned(),
                ));
            }
            seen_inputs.insert(in_norm);
        }

        Ok(())
    }

    fn ensure_policy_outside_data_dirs(&self, policy_path: &Path) -> Result<(), SecurityError> {
        let policy_norm = PathGuard::normalize_lexical(policy_path)?;
        let out_norm = PathGuard::normalize_lexical(&self.workspace.output_dir)?;
        if policy_norm.starts_with(&out_norm) {
            return Err(SecurityError::PolicyInvalid(
                "policy.toml must not reside inside workspace.output_dir".to_owned(),
            ));
        }
        for dir in &self.workspace.input_dirs {
            let in_norm = PathGuard::normalize_lexical(dir)?;
            if policy_norm.starts_with(&in_norm) {
                return Err(SecurityError::PolicyInvalid(
                    "policy.toml must not reside inside workspace.input_dirs".to_owned(),
                ));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    const EXAMPLE_POLICY: &str = include_str!("../../../policy.example.toml");

    #[test]
    fn example_policy_parses_and_validates() {
        let policy = Policy::from_toml_str(EXAMPLE_POLICY).unwrap();
        assert_eq!(policy.roles.active_role, Role::Operator);
        assert!(policy.files.block_macros);
        assert!(policy.files.block_unc_paths);
        assert!(!policy.files.allow_symlinks);
    }

    #[test]
    fn zero_limits_are_rejected() {
        let bad = EXAMPLE_POLICY.replace("max_decompress_ratio = 50", "max_decompress_ratio = 0");
        let err = Policy::from_toml_str(&bad).unwrap_err();
        assert!(matches!(err, SecurityError::PolicyInvalid(_)));
    }

    #[test]
    fn macro_extension_rejected_when_block_macros_enabled() {
        let bad = EXAMPLE_POLICY.replace(
            "allowed_read = [\"xlsx\", \"csv\", \"tsv\", \"parquet\"]",
            "allowed_read = [\"xlsx\", \"xlsm\"]",
        );
        let err = Policy::from_toml_str(&bad).unwrap_err();
        assert!(matches!(err, SecurityError::PolicyInvalid(_)));
    }

    #[test]
    fn overlapping_input_and_output_dirs_rejected() {
        let bad = EXAMPLE_POLICY.replace("output_dir = \"./output\"", "output_dir = \"./data\"");
        let err = Policy::from_toml_str(&bad).unwrap_err();
        assert!(matches!(err, SecurityError::PolicyInvalid(_)));
    }

    #[test]
    fn full_export_requires_admin_role() {
        let bad = EXAMPLE_POLICY.replace("allow_full_export = false", "allow_full_export = true");
        let err = Policy::from_toml_str(&bad).unwrap_err();
        assert!(matches!(err, SecurityError::PolicyInvalid(_)));
    }

    #[test]
    fn policy_inside_input_dir_is_rejected() {
        let policy = Policy::from_toml_str(EXAMPLE_POLICY).unwrap();
        let err = policy
            .ensure_policy_outside_data_dirs(Path::new("./data/policy.toml"))
            .unwrap_err();
        assert!(matches!(err, SecurityError::PolicyInvalid(_)));
    }

    #[test]
    fn signed_policy_requires_valid_ed25519_signature() {
        let tmp = tempfile::tempdir().unwrap();
        let kp = crate::crypto::generate_ed25519_keypair();
        let policy_path = tmp.path().join("policy.toml");
        let sig_path = tmp.path().join("policy.toml.sig");
        let pub_path = tmp.path().join("policy.pub");

        let signed_toml = EXAMPLE_POLICY.replace(
            "require_policy_signature = false",
            "require_policy_signature = true",
        );
        let sig =
            crate::crypto::sign_bytes_ed25519(&kp.secret_hex, signed_toml.as_bytes()).unwrap();
        std::fs::write(&policy_path, &signed_toml).unwrap();
        std::fs::write(&sig_path, sig).unwrap();
        std::fs::write(&pub_path, &kp.public_hex).unwrap();

        let loaded = Policy::load_from_file(&policy_path).unwrap();
        assert!(loaded.roles.require_policy_signature);

        // Tampering active_role must fail verification loudly
        let tampered = signed_toml.replace("active_role = \"operator\"", "active_role = \"admin\"");
        std::fs::write(&policy_path, tampered).unwrap();
        let err = Policy::load_from_file(&policy_path).unwrap_err();
        assert!(matches!(err, SecurityError::SignatureInvalid(_)));
    }
}
