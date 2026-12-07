use thiserror::Error;

/// Errors returned by hardened file readers and atomic writers in `rf-io`.
#[derive(Debug, Error)]
pub enum IoError {
    #[error("security check failed: {0}")]
    Security(#[from] rf_security::SecurityError),

    #[error("filesystem I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("unsupported or disallowed file format: {0}")]
    UnsupportedFormat(String),

    #[error("macro-enabled file '{0}' is blocked for security; re-save as .xlsx")]
    MacroBlocked(String),

    #[error("input file size ({actual_mb} MB) exceeds policy limit ({max_mb} MB)")]
    SizeLimitExceeded { actual_mb: u64, max_mb: u64 },

    #[error("row count ({actual_rows}) exceeds policy limit ({max_rows})")]
    RowLimitExceeded { actual_rows: u64, max_rows: u64 },

    #[error("column count ({actual_cols}) exceeds policy limit ({max_cols})")]
    ColumnLimitExceeded { actual_cols: usize, max_cols: usize },

    #[error("cell in column '{col}' ({len} chars) exceeds limit ({max_chars} chars)")]
    CellLimitExceeded {
        col: String,
        len: usize,
        max_chars: usize,
    },

    #[error("potential ZIP/XML bomb rejected: {0}")]
    ZipBombDetected(String),

    #[error("hidden Unicode BiDi control character detected in {0}")]
    BidiControlDetected(String),

    #[error("invalid input structure: {0}")]
    InvalidInput(String),

    #[error("CSV processing error: {0}")]
    Csv(String),

    #[error("XLSX processing error: {0}")]
    Xlsx(String),

    #[error("Parquet processing error: {0}")]
    Parquet(String),

    #[error("Arrow processing error: {0}")]
    Arrow(String),

    #[error("export blocked by role policy: {0}")]
    ExportDenied(String),
}
