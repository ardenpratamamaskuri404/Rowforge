#![forbid(unsafe_code)]

//! Security enforcement crate for Rowforge:
//! - `policy`: `policy.toml` parser and validator
//! - `path_guard`: canonical workspace confinement with symlink & UNC blocking
//! - `audit`: SHA-256 hash-chained tamper-evident audit log & literal redaction

pub mod audit;
pub mod errors;
pub mod path_guard;
pub mod policy;

pub use audit::{
    redact_command_literals, AuditEntryPayload, AuditEvent, AuditLog, AuditRecord,
    AuditVerification,
};
pub use errors::SecurityError;
pub use path_guard::PathGuard;
pub use policy::{Policy, Role, RolePermissions};
