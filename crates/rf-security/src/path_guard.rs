use std::path::{Component, Path, PathBuf, Prefix};

use crate::errors::SecurityError;

const WINDOWS_RESERVED_DEVICES: &[&str] = &[
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

/// Workspace path confinement guard blocking traversal, symlinks, Windows UNC paths, and device names.
#[derive(Debug, Clone)]
pub struct PathGuard {
    input_roots: Vec<PathBuf>,
    output_root: PathBuf,
    allow_symlinks: bool,
    block_unc_paths: bool,
}

impl PathGuard {
    /// Builds a `PathGuard` by canonicalizing configured workspace directories.
    pub fn new(
        input_dirs: &[PathBuf],
        output_dir: &Path,
        allow_symlinks: bool,
        block_unc_paths: bool,
    ) -> Result<Self, SecurityError> {
        let mut input_roots = Vec::with_capacity(input_dirs.len());
        for dir in input_dirs {
            Self::reject_dangerous_raw_path(dir, block_unc_paths)?;
            let canon = std::fs::canonicalize(dir)?;
            Self::reject_dangerous_raw_path(&canon, block_unc_paths)?;
            input_roots.push(canon);
        }

        Self::reject_dangerous_raw_path(output_dir, block_unc_paths)?;
        let output_root = std::fs::canonicalize(output_dir)?;
        Self::reject_dangerous_raw_path(&output_root, block_unc_paths)?;

        Ok(Self {
            input_roots,
            output_root,
            allow_symlinks,
            block_unc_paths,
        })
    }

    #[must_use]
    pub fn input_roots(&self) -> &[PathBuf] {
        &self.input_roots
    }

    #[must_use]
    pub fn output_root(&self) -> &Path {
        &self.output_root
    }

    /// Resolves and verifies an existing external file selected via GUI picker before staging into `input_dirs`.
    pub fn validate_external_import_file(
        &self,
        candidate: &Path,
    ) -> Result<PathBuf, SecurityError> {
        Self::reject_dangerous_raw_path(candidate, self.block_unc_paths)?;
        if !self.allow_symlinks {
            Self::reject_symlinks_along_path(candidate)?;
        }
        let canonical = std::fs::canonicalize(candidate)?;
        Self::reject_dangerous_raw_path(&canonical, self.block_unc_paths)?;
        if !canonical.is_file() {
            return Err(SecurityError::PathViolation(format!(
                "source '{}' is not a regular file",
                candidate.display()
            )));
        }
        Ok(canonical)
    }

    /// Resolves and verifies an existing input path resides inside `input_dirs` without symlinks.
    pub fn validate_read_path(&self, candidate: &Path) -> Result<PathBuf, SecurityError> {
        Self::reject_dangerous_raw_path(candidate, self.block_unc_paths)?;
        if !self.allow_symlinks {
            Self::reject_symlinks_along_path(candidate)?;
        }

        let canonical = std::fs::canonicalize(candidate)?;
        Self::reject_dangerous_raw_path(&canonical, self.block_unc_paths)?;

        if self
            .input_roots
            .iter()
            .any(|root| canonical.starts_with(root))
        {
            Ok(canonical)
        } else {
            Err(SecurityError::PathViolation(format!(
                "read path '{}' is outside configured input_dirs",
                candidate.display()
            )))
        }
    }

    /// Resolves and verifies a target output path resides inside `output_dir`.
    pub fn validate_write_path(&self, candidate: &Path) -> Result<PathBuf, SecurityError> {
        Self::reject_dangerous_raw_path(candidate, self.block_unc_paths)?;

        let file_name = candidate.file_name().ok_or_else(|| {
            SecurityError::PathViolation("output path must end with a file name".to_owned())
        })?;
        Self::reject_reserved_device_name(file_name.to_string_lossy().as_ref())?;

        let parent = candidate.parent().unwrap_or_else(|| Path::new("."));
        let parent_canon = if parent.as_os_str().is_empty() {
            self.output_root.clone()
        } else {
            if !self.allow_symlinks {
                Self::reject_symlinks_along_path(parent)?;
            }
            std::fs::canonicalize(parent)?
        };
        Self::reject_dangerous_raw_path(&parent_canon, self.block_unc_paths)?;

        if !parent_canon.starts_with(&self.output_root) {
            return Err(SecurityError::PathViolation(format!(
                "output path '{}' escapes configured output_dir",
                candidate.display()
            )));
        }

        if candidate.exists() && !self.allow_symlinks {
            let meta = std::fs::symlink_metadata(candidate)?;
            if meta.file_type().is_symlink() {
                return Err(SecurityError::PathViolation(
                    "refusing to overwrite symlink in output_dir".to_owned(),
                ));
            }
        }

        Ok(parent_canon.join(file_name))
    }

    /// Validates a single relative subfolder name inside `output_dir` (used by `split into folder`).
    pub fn validate_single_output_subdir(
        &self,
        folder_name: &str,
    ) -> Result<PathBuf, SecurityError> {
        let trimmed = folder_name.trim().trim_end_matches(['/', '\\']);
        if trimmed.is_empty() {
            return Err(SecurityError::PathViolation(
                "output subfolder name cannot be empty".to_owned(),
            ));
        }
        let path = Path::new(trimmed);
        let mut components = path.components();
        match (components.next(), components.next()) {
            (Some(Component::Normal(seg)), None) => {
                let seg_str = seg.to_string_lossy();
                Self::reject_reserved_device_name(&seg_str)?;
                if seg_str.contains(':') || seg_str.contains('\0') {
                    return Err(SecurityError::PathViolation(
                        "invalid character in output subfolder name".to_owned(),
                    ));
                }
                Ok(self.output_root.join(seg))
            }
            _ => Err(SecurityError::PathViolation(
                "split output folder must be a single relative folder name inside output_dir"
                    .to_owned(),
            )),
        }
    }

    /// Resolves and verifies a `.rfr` recipe file resides inside `recipe_dir`.
    pub fn validate_recipe_path(
        &self,
        recipe_dir: &Path,
        candidate: &Path,
        for_write: bool,
    ) -> Result<PathBuf, SecurityError> {
        Self::reject_dangerous_raw_path(recipe_dir, self.block_unc_paths)?;
        Self::reject_dangerous_raw_path(candidate, self.block_unc_paths)?;

        if !recipe_dir.exists() && for_write {
            std::fs::create_dir_all(recipe_dir)?;
        }
        let recipe_root = std::fs::canonicalize(recipe_dir)?;
        Self::reject_dangerous_raw_path(&recipe_root, self.block_unc_paths)?;

        let ext_ok = candidate
            .extension()
            .and_then(|s| s.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("rfr"));
        if !ext_ok {
            return Err(SecurityError::PathViolation(format!(
                "recipe file '{}' must end with '.rfr'",
                candidate.display()
            )));
        }

        let effective = if candidate.is_absolute() {
            candidate.to_path_buf()
        } else if !candidate.exists()
            && !candidate
                .components()
                .any(|c| matches!(c, Component::ParentDir))
            && candidate.parent().is_none_or(|p| p.as_os_str().is_empty())
        {
            recipe_root.join(candidate)
        } else {
            candidate.to_path_buf()
        };

        if for_write {
            let file_name = effective.file_name().ok_or_else(|| {
                SecurityError::PathViolation("recipe path must end with a file name".to_owned())
            })?;
            Self::reject_reserved_device_name(file_name.to_string_lossy().as_ref())?;
            let parent = effective.parent().unwrap_or(&recipe_root);
            if !self.allow_symlinks {
                Self::reject_symlinks_along_path(parent)?;
            }
            let parent_canon = std::fs::canonicalize(parent)?;
            if !parent_canon.starts_with(&recipe_root) {
                return Err(SecurityError::PathViolation(format!(
                    "recipe path '{}' escapes configured recipe_dir",
                    candidate.display()
                )));
            }
            if effective.exists() && !self.allow_symlinks {
                let meta = std::fs::symlink_metadata(&effective)?;
                if meta.file_type().is_symlink() {
                    return Err(SecurityError::PathViolation(
                        "refusing to overwrite symlink in recipe_dir".to_owned(),
                    ));
                }
            }
            Ok(parent_canon.join(file_name))
        } else {
            if !self.allow_symlinks {
                Self::reject_symlinks_along_path(&effective)?;
            }
            let canonical = std::fs::canonicalize(&effective)?;
            if !canonical.starts_with(&recipe_root) {
                return Err(SecurityError::PathViolation(format!(
                    "recipe path '{}' is outside configured recipe_dir",
                    candidate.display()
                )));
            }
            Ok(canonical)
        }
    }

    /// Lexical normalization for policy comparison before directories exist on disk.
    pub fn normalize_lexical(path: &Path) -> Result<PathBuf, SecurityError> {
        Self::reject_dangerous_raw_path(path, true)?;
        let mut out = PathBuf::new();
        for comp in path.components() {
            match comp {
                Component::CurDir => {}
                Component::ParentDir => {
                    if !out.pop() {
                        return Err(SecurityError::PathViolation(format!(
                            "parent traversal escapes root in '{}'",
                            path.display()
                        )));
                    }
                }
                other => out.push(other.as_os_str()),
            }
        }
        Ok(out)
    }

    fn is_windows_verbatim_disk(raw: &str) -> bool {
        let bytes = raw.as_bytes();
        bytes.len() >= 6
            && bytes.starts_with(br"\\?\")
            && bytes[4].is_ascii_alphabetic()
            && bytes[5] == b':'
    }

    fn reject_dangerous_raw_path(path: &Path, block_unc_paths: bool) -> Result<(), SecurityError> {
        let raw = path.to_string_lossy();
        if raw.trim().is_empty() {
            return Err(SecurityError::PathViolation("empty path".to_owned()));
        }
        if raw.contains('\0') {
            return Err(SecurityError::PathViolation("null byte in path".to_owned()));
        }
        if block_unc_paths
            && (raw.starts_with("//")
                || (raw.starts_with(r"\\") && !Self::is_windows_verbatim_disk(&raw)))
        {
            return Err(SecurityError::PathViolation(format!(
                "UNC / network paths are blocked: '{raw}'"
            )));
        }

        for comp in path.components() {
            match comp {
                Component::Prefix(prefix) if block_unc_paths => {
                    if matches!(
                        prefix.kind(),
                        Prefix::UNC(..)
                            | Prefix::VerbatimUNC(..)
                            | Prefix::DeviceNS(..)
                            | Prefix::Verbatim(..)
                    ) {
                        return Err(SecurityError::PathViolation(format!(
                            "UNC / device paths are blocked: '{raw}'"
                        )));
                    }
                }
                Component::ParentDir => {
                    return Err(SecurityError::PathViolation(format!(
                        "parent directory traversal '..' is forbidden in '{raw}'"
                    )));
                }
                Component::Normal(name) => {
                    Self::reject_reserved_device_name(name.to_string_lossy().as_ref())?;
                }
                _ => {}
            }
        }
        Ok(())
    }

    fn reject_reserved_device_name(name: &str) -> Result<(), SecurityError> {
        let stem = name.split('.').next().unwrap_or(name).to_ascii_uppercase();
        if WINDOWS_RESERVED_DEVICES.contains(&stem.as_str()) {
            return Err(SecurityError::PathViolation(format!(
                "reserved OS device name '{name}' is forbidden"
            )));
        }
        Ok(())
    }

    fn reject_symlinks_along_path(path: &Path) -> Result<(), SecurityError> {
        let mut acc = PathBuf::new();
        for comp in path.components() {
            acc.push(comp.as_os_str());
            if matches!(
                comp,
                Component::Prefix(_) | Component::RootDir | Component::CurDir
            ) {
                continue;
            }
            if acc.exists() {
                let meta = std::fs::symlink_metadata(&acc)?;
                if meta.file_type().is_symlink() {
                    return Err(SecurityError::PathViolation(format!(
                        "symlink detected at '{}' and allow_symlinks = false",
                        acc.display()
                    )));
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn traversal_and_unc_and_device_names_are_rejected() {
        let root = TempDir::new().unwrap();
        let in_dir = root.path().join("data");
        let out_dir = root.path().join("output");
        std::fs::create_dir_all(&in_dir).unwrap();
        std::fs::create_dir_all(&out_dir).unwrap();

        let guard = PathGuard::new(std::slice::from_ref(&in_dir), &out_dir, false, true).unwrap();

        let traversal = in_dir.join("..").join("output").join("secret.xlsx");
        assert!(matches!(
            guard.validate_read_path(&traversal),
            Err(SecurityError::PathViolation(_))
        ));

        let unc = Path::new(r"\\attacker-smb\share\steal.xlsx");
        assert!(matches!(
            guard.validate_read_path(unc),
            Err(SecurityError::PathViolation(_))
        ));

        let verbatim_unc = Path::new(r"\\?\UNC\attacker-smb\share\steal.xlsx");
        assert!(matches!(
            guard.validate_read_path(verbatim_unc),
            Err(SecurityError::PathViolation(_))
        ));

        let dev = out_dir.join("CON.csv");
        assert!(matches!(
            guard.validate_write_path(&dev),
            Err(SecurityError::PathViolation(_))
        ));

        assert!(matches!(
            guard.validate_single_output_subdir("../escape"),
            Err(SecurityError::PathViolation(_))
        ));
        assert!(matches!(
            guard.validate_single_output_subdir("a/b"),
            Err(SecurityError::PathViolation(_))
        ));
        assert!(guard.validate_single_output_subdir("cities/").is_ok());
    }

    #[test]
    fn valid_workspace_paths_succeed() {
        let root = TempDir::new().unwrap();
        let in_dir = root.path().join("data");
        let out_dir = root.path().join("output");
        std::fs::create_dir_all(&in_dir).unwrap();
        std::fs::create_dir_all(&out_dir).unwrap();

        let sample = in_dir.join("sales.csv");
        std::fs::write(&sample, "id,amount\n1,100\n").unwrap();

        let guard = PathGuard::new(&[in_dir], &out_dir, false, true).unwrap();
        assert!(guard.validate_read_path(&sample).is_ok());
        assert!(guard
            .validate_write_path(&out_dir.join("clean.xlsx"))
            .is_ok());
    }
}
