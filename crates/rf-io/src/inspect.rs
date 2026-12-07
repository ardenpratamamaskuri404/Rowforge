use std::fs::File;
use std::path::{Path, PathBuf};

use rf_security::{PathGuard, Policy};
use zip::ZipArchive;

use crate::errors::IoError;

const MACRO_EXTENSIONS: &[&str] = &["xlsm", "xlsb", "xls", "xltm", "xlam"];
const SMALL_XML_RATIO_GRACE_BYTES: u64 = 64 * 1024;

/// Supported input and output tabular formats.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileFormat {
    Csv,
    Tsv,
    Xlsx,
    Parquet,
}

impl FileFormat {
    /// Parses format from a file path extension.
    pub fn from_path(path: &Path) -> Result<Self, IoError> {
        let ext = path
            .extension()
            .and_then(|s| s.to_str())
            .map(str::to_ascii_lowercase)
            .ok_or_else(|| {
                IoError::UnsupportedFormat(format!("file '{}' has no extension", path.display()))
            })?;

        match ext.as_str() {
            "csv" => Ok(Self::Csv),
            "tsv" => Ok(Self::Tsv),
            "xlsx" => Ok(Self::Xlsx),
            "parquet" => Ok(Self::Parquet),
            other if MACRO_EXTENSIONS.contains(&other) => Err(IoError::MacroBlocked(format!(
                ".{other} ({})",
                path.display()
            ))),
            other => Err(IoError::UnsupportedFormat(format!(
                ".{other} ({})",
                path.display()
            ))),
        }
    }

    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Csv => "csv",
            Self::Tsv => "tsv",
            Self::Xlsx => "xlsx",
            Self::Parquet => "parquet",
        }
    }
}

/// Verified metadata produced by pre-flight inspection before full ingestion.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InputMetadata {
    pub canonical_path: PathBuf,
    pub format: FileFormat,
    pub file_size_bytes: u64,
    pub zip_entries: Option<usize>,
    pub total_uncompressed_bytes: Option<u64>,
}

/// Performs security pre-flight checks on an input file before parsing:
/// - Canonical workspace path confinement (`PathGuard`)
/// - Macro extension & policy allow-list check
/// - File size cap (`limits.max_input_mb`)
/// - For `.xlsx`: ZIP entry cap, decompression ratio cap, total uncompressed cap, and `vbaProject.bin` macro smuggling check
pub fn inspect_input_file(
    path: &Path,
    policy: &Policy,
    guard: &PathGuard,
) -> Result<InputMetadata, IoError> {
    let canonical = guard.validate_read_path(path)?;
    let ext_raw = canonical
        .extension()
        .and_then(|s| s.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();

    if policy.files.block_macros && MACRO_EXTENSIONS.contains(&ext_raw.as_str()) {
        return Err(IoError::MacroBlocked(format!(
            ".{ext_raw} ({})",
            path.display()
        )));
    }

    let format = FileFormat::from_path(&canonical)?;
    let allowed = policy.files.allowed_read.iter().any(|item| {
        item.trim_start_matches('.')
            .eq_ignore_ascii_case(format.as_str())
    });
    if !allowed {
        return Err(IoError::UnsupportedFormat(format!(
            "format '{}' is not enabled in policy.files.allowed_read",
            format.as_str()
        )));
    }

    let meta = std::fs::metadata(&canonical)?;
    if !meta.is_file() {
        return Err(IoError::InvalidInput(format!(
            "'{}' is not a regular file",
            path.display()
        )));
    }

    let file_size_bytes = meta.len();
    let max_bytes = policy.limits.max_input_mb.saturating_mul(1024 * 1024);
    if file_size_bytes > max_bytes {
        return Err(IoError::SizeLimitExceeded {
            actual_mb: file_size_bytes.div_ceil(1024 * 1024),
            max_mb: policy.limits.max_input_mb,
        });
    }

    if format == FileFormat::Xlsx {
        let (entries, total_uncompressed) = inspect_xlsx_zip(&canonical, policy)?;
        return Ok(InputMetadata {
            canonical_path: canonical,
            format,
            file_size_bytes,
            zip_entries: Some(entries),
            total_uncompressed_bytes: Some(total_uncompressed),
        });
    }

    Ok(InputMetadata {
        canonical_path: canonical,
        format,
        file_size_bytes,
        zip_entries: None,
        total_uncompressed_bytes: None,
    })
}

fn inspect_xlsx_zip(path: &Path, policy: &Policy) -> Result<(usize, u64), IoError> {
    let file = File::open(path)?;
    let mut archive = ZipArchive::new(file)
        .map_err(|err| IoError::Xlsx(format!("invalid XLSX/ZIP container: {err}")))?;

    let entry_count = archive.len();
    if entry_count > policy.limits.max_zip_entries {
        return Err(IoError::ZipBombDetected(format!(
            "archive contains {entry_count} entries, exceeding max_zip_entries ({})",
            policy.limits.max_zip_entries
        )));
    }

    let max_total_bytes = policy
        .limits
        .max_total_uncompressed_mb
        .saturating_mul(1024 * 1024);
    let max_ratio = policy.limits.max_decompress_ratio;
    let mut total_uncompressed: u64 = 0;

    for idx in 0..entry_count {
        let entry = archive
            .by_index_raw(idx)
            .map_err(|err| IoError::Xlsx(format!("corrupted ZIP entry at index {idx}: {err}")))?;

        let entry_name = entry
            .name()
            .map_err(|err| IoError::Xlsx(format!("invalid ZIP entry name at index {idx}: {err}")))?
            .into_owned();
        let entry_name_lower = entry_name.to_ascii_lowercase();
        if policy.files.block_macros && entry_name_lower.ends_with("vbaproject.bin") {
            return Err(IoError::MacroBlocked(format!(
                "embedded VBA macro payload '{entry_name}' found inside '{}'",
                path.display()
            )));
        }

        let uncompressed = entry.size();
        let compressed = entry.compressed_size();

        if uncompressed > SMALL_XML_RATIO_GRACE_BYTES
            && (compressed == 0 || uncompressed > compressed.saturating_mul(max_ratio))
        {
            return Err(IoError::ZipBombDetected(format!(
                "entry '{entry_name}' decompression ratio exceeds max_decompress_ratio ({max_ratio}x): {uncompressed}B from {compressed}B",
            )));
        }

        total_uncompressed = total_uncompressed.saturating_add(uncompressed);
        if total_uncompressed > max_total_bytes {
            return Err(IoError::ZipBombDetected(format!(
                "total uncompressed size ({} MB) exceeds max_total_uncompressed_mb ({} MB)",
                total_uncompressed.div_ceil(1024 * 1024),
                policy.limits.max_total_uncompressed_mb
            )));
        }
    }

    Ok((entry_count, total_uncompressed))
}
