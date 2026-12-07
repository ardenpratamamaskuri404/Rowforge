#![forbid(unsafe_code)]

//! Security enforcement crate for Rowforge:
//! - `policy`: `policy.toml` parser and validator
//! - `path_guard`: canonical workspace confinement with symlink & UNC blocking
//! - `audit`: SHA-256 hash-chained tamper-evident audit log & literal redaction

pub mod audit;
pub mod crypto;
pub mod errors;
pub mod path_guard;
pub mod policy;

pub use audit::{
    redact_command_literals, AuditEntryPayload, AuditEvent, AuditLog, AuditLogSnapshot,
    AuditRecord, AuditVerification,
};
pub use crypto::{
    decrypt_bytes_age, encrypt_bytes_age, encrypt_file_age, generate_age_keypair,
    generate_ed25519_keypair, generate_hmac_key, load_age_recipient_from_file,
    restrict_file_permissions, sha256_hex, sign_bytes_ed25519, sign_bytes_hmac_sha256,
    verify_bytes_ed25519, verify_bytes_hmac_sha256, verify_policy_signature_file, AgeKeypair,
    Ed25519Keypair,
};
pub use errors::SecurityError;
pub use path_guard::PathGuard;
pub use policy::{Policy, PolicyUpdates, Role, RolePermissions};
