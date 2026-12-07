use std::fs::{File, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};

use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::errors::SecurityError;

const GENESIS_HASH: &str = "0000000000000000000000000000000000000000000000000000000000000000";
const HASH_DOMAIN: &str = "rowforge-audit-v1";

/// Input metadata describing an executed command event to record in `audit.log`.
#[derive(Debug, Clone)]
pub struct AuditEvent<'a> {
    pub role: &'a str,
    pub raw_command: &'a str,
    pub mask_columns: &'a [String],
    pub input_files: Vec<String>,
    pub row_count_in: u64,
    pub row_count_out: u64,
    pub output_file: &'a str,
    pub status: &'a str,
}

/// Payload of a single audit log entry (never holds raw data rows or unmasked PII literals).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuditEntryPayload {
    pub seq: u64,
    pub timestamp_utc: String,
    pub role: String,
    pub command_redacted: String,
    pub input_files: Vec<String>,
    pub row_count_in: u64,
    pub row_count_out: u64,
    pub output_file: String,
    pub status: String,
}

/// Complete hash-chained record serialized as one JSON line in `audit.log`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuditRecord {
    pub prev_hash: String,
    pub payload: AuditEntryPayload,
    pub entry_hash: String,
}

/// Result of verifying the hash chain across an entire `audit.log` file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuditVerification {
    pub valid: bool,
    pub entry_count: usize,
    pub head_hash: String,
}

/// Snapshot returned to audit UI/CLI consumers: integrity verification + recent entries.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuditLogSnapshot {
    pub valid: bool,
    pub entry_count: usize,
    pub head_hash: String,
    pub error: Option<String>,
    pub entries: Vec<AuditRecord>,
}

/// Tamper-evident append-only SHA-256 hash-chained audit log.
#[derive(Debug, Clone)]
pub struct AuditLog {
    path: PathBuf,
}

impl AuditLog {
    #[must_use]
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Appends a new entry after verifying the existing chain tail.
    pub fn append(&self, event: AuditEvent<'_>) -> Result<AuditRecord, SecurityError> {
        let (prev_hash, next_seq) = if self.path.exists() {
            let verification = self.verify_chain()?;
            (verification.head_hash, verification.entry_count as u64 + 1)
        } else {
            (GENESIS_HASH.to_owned(), 1)
        };

        let payload = AuditEntryPayload {
            seq: next_seq,
            timestamp_utc: Timestamp::now().to_string(),
            role: event.role.to_owned(),
            command_redacted: redact_command_literals(event.raw_command, event.mask_columns),
            input_files: event.input_files,
            row_count_in: event.row_count_in,
            row_count_out: event.row_count_out,
            output_file: event.output_file.to_owned(),
            status: event.status.to_owned(),
        };

        let entry_hash = compute_record_hash(&prev_hash, &payload)?;
        let record = AuditRecord {
            prev_hash,
            payload,
            entry_hash,
        };

        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)?;
        let line = serde_json::to_string(&record)?;
        writeln!(file, "{line}")?;
        file.flush()?;
        crate::crypto::restrict_file_permissions(&self.path)?;

        Ok(record)
    }

    /// Verifies the cryptographic hash chain from line 1 through EOF.
    pub fn verify_chain(&self) -> Result<AuditVerification, SecurityError> {
        if !self.path.exists() {
            return Ok(AuditVerification {
                valid: true,
                entry_count: 0,
                head_hash: GENESIS_HASH.to_owned(),
            });
        }

        let file = File::open(&self.path)?;
        let reader = BufReader::new(file);

        let mut expected_prev = GENESIS_HASH.to_owned();
        let mut count: usize = 0;

        for (idx, line_res) in reader.lines().enumerate() {
            let line_no = idx + 1;
            let expected_seq = (idx as u64) + 1;
            let line = line_res?;
            if line.trim().is_empty() {
                return Err(SecurityError::AuditTampered {
                    line: line_no,
                    reason: "unexpected blank line in hash chain".to_owned(),
                });
            }

            let record: AuditRecord =
                serde_json::from_str(&line).map_err(|err| SecurityError::AuditTampered {
                    line: line_no,
                    reason: format!("corrupted JSON record: {err}"),
                })?;

            if record.prev_hash != expected_prev {
                return Err(SecurityError::AuditTampered {
                    line: line_no,
                    reason: "prev_hash mismatch (insertion, deletion, or reorder detected)"
                        .to_owned(),
                });
            }

            if record.payload.seq != expected_seq {
                return Err(SecurityError::AuditTampered {
                    line: line_no,
                    reason: format!(
                        "sequence mismatch: expected {expected_seq}, found {}",
                        record.payload.seq
                    ),
                });
            }

            let recomputed = compute_record_hash(&record.prev_hash, &record.payload)?;
            if recomputed != record.entry_hash {
                return Err(SecurityError::AuditTampered {
                    line: line_no,
                    reason: "entry_hash mismatch (record contents were modified)".to_owned(),
                });
            }

            expected_prev = record.entry_hash;
            count += 1;
        }

        Ok(AuditVerification {
            valid: true,
            entry_count: count,
            head_hash: expected_prev,
        })
    }

    /// Reads up to `limit` most recent parsed entries while reporting cryptographic chain validity.
    pub fn read_snapshot(&self, limit: usize) -> Result<AuditLogSnapshot, SecurityError> {
        if !self.path.exists() {
            return Ok(AuditLogSnapshot {
                valid: true,
                entry_count: 0,
                head_hash: GENESIS_HASH.to_owned(),
                error: None,
                entries: Vec::new(),
            });
        }

        let mut records = Vec::new();
        let file = File::open(&self.path)?;
        let reader = BufReader::new(file);
        for line_res in reader.lines() {
            let line = line_res?;
            if let Ok(record) = serde_json::from_str::<AuditRecord>(&line) {
                records.push(record);
            }
        }

        if limit > 0 && records.len() > limit {
            records = records.split_off(records.len() - limit);
        }

        match self.verify_chain() {
            Ok(verif) => Ok(AuditLogSnapshot {
                valid: verif.valid,
                entry_count: verif.entry_count,
                head_hash: verif.head_hash,
                error: None,
                entries: records,
            }),
            Err(SecurityError::AuditTampered { line, reason }) => Ok(AuditLogSnapshot {
                valid: false,
                entry_count: records.len(),
                head_hash: GENESIS_HASH.to_owned(),
                error: Some(format!("line {line}: {reason}")),
                entries: records,
            }),
            Err(err) => Err(err),
        }
    }
}

/// Redacts quoted string literals immediately following sensitive column predicates.
#[must_use]
pub fn redact_command_literals(command: &str, mask_columns: &[String]) -> String {
    if mask_columns.is_empty() {
        return command.to_owned();
    }

    let mut out = command.to_owned();
    let lower_masks: Vec<String> = mask_columns
        .iter()
        .map(|c| c.trim().to_ascii_lowercase())
        .filter(|c| !c.is_empty())
        .collect();

    for col in &lower_masks {
        let lower = out.to_ascii_lowercase();
        let mut search_from = 0usize;
        while let Some(rel_idx) = lower[search_from..].find(col.as_str()) {
            let abs_idx = search_from + rel_idx;
            let after_col = abs_idx + col.len();
            let boundary_ok = abs_idx == 0
                || (!lower.as_bytes()[abs_idx - 1].is_ascii_alphanumeric()
                    && lower.as_bytes()[abs_idx - 1] != b'_');
            if !boundary_ok {
                search_from = after_col;
                continue;
            }

            // Look ahead past spaces and comparison operator for a quoted literal `"..."`.
            if let Some(quote_start_rel) = out[after_col..].find('"') {
                let prefix_between = &out[after_col..after_col + quote_start_rel];
                let looks_like_predicate = prefix_between
                    .chars()
                    .all(|ch| ch.is_ascii_whitespace() || matches!(ch, '=' | '!' | '<' | '>'))
                    && prefix_between.contains(['=', '<', '>']);

                let quote_start = after_col + quote_start_rel;
                if looks_like_predicate {
                    if let Some(quote_end_rel) = out[quote_start + 1..].find('"') {
                        let quote_end = quote_start + 1 + quote_end_rel;
                        out.replace_range(quote_start + 1..quote_end, "[REDACTED]");
                        search_from = quote_start + "[REDACTED]".len() + 2;
                        continue;
                    }
                }
            }
            search_from = after_col;
        }
    }

    out
}

fn compute_record_hash(
    prev_hash: &str,
    payload: &AuditEntryPayload,
) -> Result<String, SecurityError> {
    let payload_json = serde_json::to_string(payload)?;
    let mut hasher = Sha256::new();
    hasher.update(HASH_DOMAIN.as_bytes());
    hasher.update(b"|");
    hasher.update(prev_hash.as_bytes());
    hasher.update(b"|");
    hasher.update(payload_json.as_bytes());
    Ok(hex::encode(hasher.finalize()))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn hash_chain_appends_and_verifies() {
        let dir = TempDir::new().unwrap();
        let log = AuditLog::new(dir.path().join("audit.log"));
        let masks = vec!["nik".to_owned(), "email".to_owned()];

        let r1 = log
            .append(AuditEvent {
                role: "operator",
                raw_command: "filter nik = \"3201012345670001\" and status = \"active\" from staff.xlsx save to out.xlsx",
                mask_columns: &masks,
                input_files: vec!["staff.xlsx".to_owned()],
                row_count_in: 500,
                row_count_out: 12,
                output_file: "out.xlsx",
                status: "ok",
            })
            .unwrap();
        assert!(r1.payload.command_redacted.contains("\"[REDACTED]\""));
        assert!(!r1.payload.command_redacted.contains("3201012345670001"));
        assert!(r1.payload.command_redacted.contains("\"active\""));

        log.append(AuditEvent {
            role: "admin",
            raw_command: "sort name asc from staff.xlsx save to sorted.xlsx",
            mask_columns: &masks,
            input_files: vec!["staff.xlsx".to_owned()],
            row_count_in: 500,
            row_count_out: 500,
            output_file: "sorted.xlsx",
            status: "ok",
        })
        .unwrap();

        let status = log.verify_chain().unwrap();
        assert!(status.valid);
        assert_eq!(status.entry_count, 2);
    }

    #[test]
    fn single_line_modification_is_detected() {
        let dir = TempDir::new().unwrap();
        let log_path = dir.path().join("audit.log");
        let log = AuditLog::new(&log_path);

        log.append(AuditEvent {
            role: "operator",
            raw_command: "filter status = \"active\"",
            mask_columns: &[],
            input_files: vec!["a.csv".to_owned()],
            row_count_in: 100,
            row_count_out: 10,
            output_file: "b.csv",
            status: "ok",
        })
        .unwrap();
        log.append(AuditEvent {
            role: "operator",
            raw_command: "sort id asc",
            mask_columns: &[],
            input_files: vec!["a.csv".to_owned()],
            row_count_in: 100,
            row_count_out: 100,
            output_file: "c.csv",
            status: "ok",
        })
        .unwrap();

        let original = std::fs::read_to_string(&log_path).unwrap();
        let tampered = original.replacen("\"row_count_out\":10", "\"row_count_out\":99", 1);
        std::fs::write(&log_path, tampered).unwrap();

        let err = log.verify_chain().unwrap_err();
        assert!(matches!(err, SecurityError::AuditTampered { line: 1, .. }));
    }

    #[test]
    fn line_deletion_is_detected() {
        let dir = TempDir::new().unwrap();
        let log_path = dir.path().join("audit.log");
        let log = AuditLog::new(&log_path);

        for i in 0..3 {
            let cmd = format!("filter id = {i}");
            log.append(AuditEvent {
                role: "operator",
                raw_command: &cmd,
                mask_columns: &[],
                input_files: vec!["a.csv".to_owned()],
                row_count_in: 10,
                row_count_out: 1,
                output_file: "out.csv",
                status: "ok",
            })
            .unwrap();
        }

        let lines: Vec<String> = std::fs::read_to_string(&log_path)
            .unwrap()
            .lines()
            .map(ToOwned::to_owned)
            .collect();
        // Delete middle line (line 2)
        let truncated = format!("{}\n{}\n", lines[0], lines[2]);
        std::fs::write(&log_path, truncated).unwrap();

        let err = log.verify_chain().unwrap_err();
        assert!(matches!(err, SecurityError::AuditTampered { line: 2, .. }));
    }
}
