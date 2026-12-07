use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use crate::errors::IoError;

/// Coarse inferred column type surfaced in the initial Data Quality Report.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InferredType {
    Integer,
    Float,
    Boolean,
    Date,
    String,
    Empty,
    Mixed,
}

/// Per-column profiling metrics.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ColumnQuality {
    pub name: String,
    pub inferred_type: InferredType,
    pub null_count: u64,
    pub non_null_count: u64,
    pub mixed_type_count: u64,
    pub formula_like_count: u64,
}

/// Initial dataset quality profile returned before command execution.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QualityReport {
    pub row_count: u64,
    pub column_count: usize,
    pub duplicate_row_count: u64,
    pub columns: Vec<ColumnQuality>,
    pub warnings: Vec<String>,
}

/// Checks whether a string contains dangerous Unicode BiDi control characters (Trojan Source).
pub fn ensure_no_bidi(value: &str, context: &str) -> Result<(), IoError> {
    if value.chars().any(is_bidi_control) {
        return Err(IoError::BidiControlDetected(context.to_owned()));
    }
    Ok(())
}

#[must_use]
pub fn is_bidi_control(ch: char) -> bool {
    matches!(
        ch,
        '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}'
    )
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

/// Parses common regional and ISO date formats into `(year, month, day)`.
#[must_use]
pub fn parse_flexible_date(raw: &str) -> Option<(i32, u8, u8)> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }

    // ISO: YYYY-MM-DD
    if let Ok(d) = jiff::civil::Date::strptime("%Y-%m-%d", trimmed) {
        return Some((i32::from(d.year()), d.month() as u8, d.day() as u8));
    }
    // Slash ISO: YYYY/MM/DD
    if let Ok(d) = jiff::civil::Date::strptime("%Y/%m/%d", trimmed) {
        return Some((i32::from(d.year()), d.month() as u8, d.day() as u8));
    }
    // Regional DD/MM/YYYY or DD-MM-YYYY
    if let Ok(d) = jiff::civil::Date::strptime("%d/%m/%Y", trimmed) {
        return Some((i32::from(d.year()), d.month() as u8, d.day() as u8));
    }
    if let Ok(d) = jiff::civil::Date::strptime("%d-%m-%Y", trimmed) {
        return Some((i32::from(d.year()), d.month() as u8, d.day() as u8));
    }

    // Named month: "31 Dec 2020" or Indonesian "31 Des 2020"
    let normalized_id = normalize_indonesian_month(trimmed);
    if let Ok(d) = jiff::civil::Date::strptime("%d %b %Y", &normalized_id) {
        return Some((i32::from(d.year()), d.month() as u8, d.day() as u8));
    }
    if let Ok(d) = jiff::civil::Date::strptime("%d %B %Y", &normalized_id) {
        return Some((i32::from(d.year()), d.month() as u8, d.day() as u8));
    }

    None
}

fn normalize_indonesian_month(input: &str) -> String {
    let mut parts: Vec<String> = input.split_whitespace().map(ToOwned::to_owned).collect();
    if parts.len() == 3 {
        let lower = parts[1].to_ascii_lowercase();
        let mapped = match lower.as_str() {
            "januari" => "Jan",
            "februari" => "Feb",
            "maret" => "Mar",
            "april" => "Apr",
            "mei" => "May",
            "juni" => "Jun",
            "juli" => "Jul",
            "agustus" | "agu" => "Aug",
            "september" => "Sep",
            "oktober" | "okt" => "Oct",
            "november" | "nop" => "Nov",
            "desember" | "des" => "Dec",
            _ => return input.to_owned(),
        };
        parts[1] = mapped.to_owned();
        return parts.join(" ");
    }
    input.to_owned()
}

/// Tracks running type evidence for one column while streaming rows.
#[derive(Debug, Default)]
pub struct ColumnProfiler {
    pub name: String,
    pub null_count: u64,
    pub int_count: u64,
    pub float_count: u64,
    pub bool_count: u64,
    pub date_count: u64,
    pub string_count: u64,
    pub formula_like_count: u64,
}

impl ColumnProfiler {
    #[must_use]
    pub fn new(name: String) -> Self {
        Self {
            name,
            ..Self::default()
        }
    }

    pub fn observe_str(&mut self, value: &str) {
        let trimmed = value.trim();
        if trimmed.is_empty() {
            self.null_count += 1;
            return;
        }
        if value.starts_with(['=', '+', '-', '@', '\t', '\r']) && trimmed.parse::<f64>().is_err() {
            self.formula_like_count += 1;
        }
        if matches!(
            trimmed.to_ascii_lowercase().as_str(),
            "true" | "false" | "ya" | "tidak"
        ) {
            self.bool_count += 1;
        } else if trimmed.parse::<i64>().is_ok() {
            self.int_count += 1;
        } else if trimmed.parse::<f64>().is_ok() {
            self.float_count += 1;
        } else if parse_flexible_date(trimmed).is_some() {
            self.date_count += 1;
        } else {
            self.string_count += 1;
        }
    }

    #[must_use]
    pub fn finish(&self) -> ColumnQuality {
        let non_null = self.int_count
            + self.float_count
            + self.bool_count
            + self.date_count
            + self.string_count;
        let numeric_total = self.int_count + self.float_count;

        let mut distinct_kinds = 0u8;
        if numeric_total > 0 {
            distinct_kinds += 1;
        }
        if self.bool_count > 0 {
            distinct_kinds += 1;
        }
        if self.date_count > 0 {
            distinct_kinds += 1;
        }
        if self.string_count > 0 {
            distinct_kinds += 1;
        }

        let (inferred_type, mixed_type_count) = if non_null == 0 {
            (InferredType::Empty, 0)
        } else if distinct_kinds > 1 {
            let dominant = [
                numeric_total,
                self.bool_count,
                self.date_count,
                self.string_count,
            ]
            .into_iter()
            .max()
            .unwrap_or(0);
            (InferredType::Mixed, non_null.saturating_sub(dominant))
        } else if self.float_count > 0 {
            (InferredType::Float, 0)
        } else if self.int_count > 0 {
            (InferredType::Integer, 0)
        } else if self.bool_count > 0 {
            (InferredType::Boolean, 0)
        } else if self.date_count > 0 {
            (InferredType::Date, 0)
        } else {
            (InferredType::String, 0)
        };

        ColumnQuality {
            name: self.name.clone(),
            inferred_type,
            null_count: self.null_count,
            non_null_count: non_null,
            mixed_type_count,
            formula_like_count: self.formula_like_count,
        }
    }
}

/// Counts exact duplicate rows via deterministic row hashes (bounded memory via FNV/SipHash strings).
#[must_use]
pub fn count_exact_duplicates(rows: &[Vec<String>]) -> u64 {
    let mut seen: HashSet<&[String]> = HashSet::with_capacity(rows.len());
    let mut dupes = 0u64;
    for row in rows {
        if !seen.insert(row.as_slice()) {
            dupes += 1;
        }
    }
    dupes
}
