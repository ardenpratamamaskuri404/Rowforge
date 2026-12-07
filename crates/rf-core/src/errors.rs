use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Supported command dictionary languages.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CommandLang {
    En,
    Id,
}

impl CommandLang {
    #[must_use]
    pub fn parse_code(code: &str) -> Option<Self> {
        match code.trim().to_ascii_lowercase().as_str() {
            "en" | "english" | "inggris" => Some(Self::En),
            "id" | "indonesian" | "indonesia" => Some(Self::Id),
            _ => None,
        }
    }
}

/// Top-level localized errors emitted by the deterministic command engine.
#[derive(Debug, Error)]
pub enum CoreError {
    #[error("security policy rejected operation: {0}")]
    Security(#[from] rf_security::SecurityError),

    #[error("I/O error: {0}")]
    Io(#[from] rf_io::IoError),

    #[error("{message}")]
    ParseError {
        lang: CommandLang,
        message: String,
        position: usize,
        hint: String,
    },

    #[error("{message}")]
    ColumnNotFound {
        typed: String,
        suggestion: Option<String>,
        candidates: Vec<String>,
        message: String,
    },

    #[error("{message}")]
    ColumnNeedsConfirmation {
        typed: String,
        candidates: Vec<String>,
        message: String,
    },

    #[error("{message}")]
    TypeMismatch {
        column: String,
        expected: String,
        actual: String,
        message: String,
    },

    #[error("{0}")]
    Validation(String),

    #[error("execution error: {0}")]
    Execution(String),
}

impl CoreError {
    #[must_use]
    pub fn parse(
        lang: CommandLang,
        position: usize,
        msg_en: &str,
        msg_id: &str,
        hint_en: &str,
        hint_id: &str,
    ) -> Self {
        let (message, hint) = match lang {
            CommandLang::En => (msg_en.to_owned(), hint_en.to_owned()),
            CommandLang::Id => (msg_id.to_owned(), hint_id.to_owned()),
        };
        Self::ParseError {
            lang,
            message: format!("{message} ({hint})"),
            position,
            hint,
        }
    }
}

impl From<std::io::Error> for CoreError {
    fn from(err: std::io::Error) -> Self {
        Self::Io(rf_io::IoError::Io(err))
    }
}
