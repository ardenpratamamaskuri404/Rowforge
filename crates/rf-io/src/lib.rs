#![forbid(unsafe_code)]

//! Hardened file I/O crate for Rowforge.
//! Stage 0 establishes crate boundaries and formula-sanitization helpers;
//! Stage 1 implements CSV/TSV/XLSX/Parquet readers and atomic writers.

use thiserror::Error;

/// Errors returned by hardened file readers and writers.
#[derive(Debug, Error)]
pub enum IoError {
    #[error("security check failed: {0}")]
    Security(#[from] rf_security::SecurityError),

    #[error("unsupported or blocked file format: {0}")]
    UnsupportedFormat(String),
}

/// Neutralizes spreadsheet formula injection on string cells starting with dangerous prefixes.
#[must_use]
pub fn sanitize_formula_cell(value: &str) -> String {
    if value.starts_with(['=', '+', '-', '@', '\t', '\r']) {
        format!("'{value}")
    } else {
        value.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formula_prefixes_are_sanitized() {
        assert_eq!(
            sanitize_formula_cell("=HYPERLINK(\"http://x\")"),
            "'=HYPERLINK(\"http://x\")"
        );
        assert_eq!(
            sanitize_formula_cell("+cmd|'/C calc'!A0"),
            "'+cmd|'/C calc'!A0"
        );
        assert_eq!(sanitize_formula_cell("-2+3"), "'-2+3");
        assert_eq!(sanitize_formula_cell("@SUM(1,2)"), "'@SUM(1,2)");
        assert_eq!(sanitize_formula_cell("\t=1"), "'\t=1");
        assert_eq!(sanitize_formula_cell("normal text"), "normal text");
    }
}
