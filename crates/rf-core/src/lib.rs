#![forbid(unsafe_code)]

//! Core engine crate for Rowforge (lexer, parser, schema matcher, validator, planner, executor).
//! Stage 0 provides workspace foundation types; Stage 2+ implements command parsing and execution.

use thiserror::Error;

/// Crate semantic version matching workspace package version.
pub const ENGINE_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Supported command dictionary languages.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommandLang {
    En,
    Id,
}

/// Top-level errors emitted by the deterministic command engine.
#[derive(Debug, Error)]
pub enum CoreError {
    #[error("security policy rejected operation: {0}")]
    Security(#[from] rf_security::SecurityError),

    #[error("I/O error: {0}")]
    Io(#[from] rf_io::IoError),

    #[error("operation not yet implemented in foundation stage: {0}")]
    NotImplemented(&'static str),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn engine_version_is_non_empty() {
        assert!(!ENGINE_VERSION.is_empty());
    }
}
