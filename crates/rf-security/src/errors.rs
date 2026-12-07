use thiserror::Error;

/// Security and policy validation errors emitted by `rf-security`.
#[derive(Debug, Error)]
pub enum SecurityError {
    #[error("I/O error while processing security state: {0}")]
    Io(#[from] std::io::Error),

    #[error("failed to parse policy TOML: {0}")]
    PolicyParse(#[from] toml::de::Error),

    #[error("invalid policy configuration: {0}")]
    PolicyInvalid(String),

    #[error("path rejected by workspace guard: {0}")]
    PathViolation(String),

    #[error("audit log error: {0}")]
    AuditError(String),

    #[error("audit log tampering detected at line {line}: {reason}")]
    AuditTampered { line: usize, reason: String },

    #[error("cryptographic signature invalid or missing: {0}")]
    SignatureInvalid(String),

    #[error("encryption/decryption error: {0}")]
    CryptoError(String),

    #[error("serialization error: {0}")]
    Serialization(#[from] serde_json::Error),
}
