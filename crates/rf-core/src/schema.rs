use std::collections::{HashMap, HashSet};

use rf_io::{ensure_no_bidi, parse_flexible_date, ColumnQuality, InferredType, QualityReport};
use serde::{Deserialize, Serialize};
use strsim::jaro_winkler;

use crate::ast::{ColumnPredicate, CommandAst, CompareOp, FilterExpr, Literal, PipelineStep};
use crate::errors::{CommandLang, CoreError};

/// Minimum Jaro-Winkler similarity to propose a fuzzy match requiring user confirmation.
const FUZZY_CONFIRM_THRESHOLD: f64 = 0.80;
/// Minimum Jaro-Winkler similarity to include a "Did you mean ...?" hint on not-found errors.
const FUZZY_HINT_THRESHOLD: f64 = 0.60;

/// Result of resolving a single typed column reference against known headers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum ColumnMatch {
    Resolved {
        typed: String,
        matched: String,
        tier: MatchTier,
    },
    NeedsConfirmation {
        typed: String,
        candidates: Vec<String>,
    },
    NotFound {
        typed: String,
        suggestion: Option<String>,
    },
}

/// Which matching tier succeeded.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MatchTier {
    Exact,
    Normalized,
    Confirmed,
}

/// Record of all column resolutions performed while binding a command to a schema.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ResolvedPipeline {
    pub ast: CommandAst,
    pub resolutions: Vec<ColumnMatch>,
    pub output_headers: Vec<String>,
}

/// Normalizes a column header for Tier 2 comparison (case-folded, separator-normalized).
#[must_use]
pub fn normalize_column_name(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    let mut last_was_space = true;
    for ch in name.trim().chars() {
        if ch.is_alphanumeric() {
            for lc in ch.to_lowercase() {
                out.push(lc);
            }
            last_was_space = false;
        } else if !last_was_space {
            out.push(' ');
            last_was_space = true;
        }
    }
    if out.ends_with(' ') {
        out.pop();
    }
    out
}

/// Resolves a single typed column name against `headers` using the 3-tier matching rule.
///
/// Never guesses silently on Tier 2 ties or Tier 3 fuzzy matches unless `confirmed` overrides it.
#[must_use]
pub fn match_column(
    typed: &str,
    headers: &[String],
    confirmed: &HashMap<String, String>,
) -> ColumnMatch {
    // Explicit user confirmation override (check exact key or lowercased key).
    if let Some(target) = confirmed
        .get(typed)
        .or_else(|| confirmed.get(&typed.to_ascii_lowercase()))
    {
        if let Some(actual) = headers.iter().find(|h| *h == target) {
            return ColumnMatch::Resolved {
                typed: typed.to_owned(),
                matched: actual.clone(),
                tier: MatchTier::Confirmed,
            };
        }
    }

    // Tier 1: Exact match.
    if let Some(actual) = headers.iter().find(|h| h.as_str() == typed) {
        return ColumnMatch::Resolved {
            typed: typed.to_owned(),
            matched: actual.clone(),
            tier: MatchTier::Exact,
        };
    }

    // Tier 2: Normalized case/whitespace/separator match.
    let norm_typed = normalize_column_name(typed);
    if !norm_typed.is_empty() {
        let norm_matches: Vec<String> = headers
            .iter()
            .filter(|h| normalize_column_name(h) == norm_typed)
            .cloned()
            .collect();

        if norm_matches.len() == 1 {
            return ColumnMatch::Resolved {
                typed: typed.to_owned(),
                matched: norm_matches[0].clone(),
                tier: MatchTier::Normalized,
            };
        }
        if norm_matches.len() > 1 {
            return ColumnMatch::NeedsConfirmation {
                typed: typed.to_owned(),
                candidates: norm_matches,
            };
        }
    }

    // Tier 3: Fuzzy matching via Jaro-Winkler — always requires explicit confirmation.
    let mut scored: Vec<(f64, String)> = headers
        .iter()
        .map(|h| {
            let score = jaro_winkler(&norm_typed, &normalize_column_name(h));
            (score, h.clone())
        })
        .collect();
    scored.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| a.1.cmp(&b.1)));

    let fuzzy_candidates: Vec<String> = scored
        .iter()
        .filter(|(score, _)| *score >= FUZZY_CONFIRM_THRESHOLD)
        .take(3)
        .map(|(_, name)| name.clone())
        .collect();

    if !fuzzy_candidates.is_empty() {
        return ColumnMatch::NeedsConfirmation {
            typed: typed.to_owned(),
            candidates: fuzzy_candidates,
        };
    }

    let suggestion = scored
        .first()
        .filter(|(score, _)| *score >= FUZZY_HINT_THRESHOLD)
        .map(|(_, name)| name.clone());

    ColumnMatch::NotFound {
        typed: typed.to_owned(),
        suggestion,
    }
}

fn resolve_or_error(
    typed: &str,
    headers: &[String],
    confirmed: &HashMap<String, String>,
    lang: CommandLang,
    resolutions: &mut Vec<ColumnMatch>,
) -> Result<String, CoreError> {
    let m = match_column(typed, headers, confirmed);
    match &m {
        ColumnMatch::Resolved { matched, .. } => {
            let out = matched.clone();
            resolutions.push(m);
            Ok(out)
        }
        ColumnMatch::NeedsConfirmation { typed, candidates } => {
            let joined = candidates
                .iter()
                .map(|c| format!("'{c}'"))
                .collect::<Vec<_>>()
                .join(", ");
            let message = match lang {
                CommandLang::En => {
                    format!("Column '{typed}' needs confirmation. Closest match(es): {joined}.")
                }
                CommandLang::Id => {
                    format!("Kolom '{typed}' perlu konfirmasi. Kecocokan terdekat: {joined}.")
                }
            };
            Err(CoreError::ColumnNeedsConfirmation {
                typed: typed.clone(),
                candidates: candidates.clone(),
                message,
            })
        }
        ColumnMatch::NotFound { typed, suggestion } => {
            let message = match (lang, suggestion) {
                (CommandLang::En, Some(sug)) => format!(
                    "Column '{typed}' was not found in the table. Did you mean '{sug}'? Available: {}",
                    headers.join(", ")
                ),
                (CommandLang::En, None) => format!(
                    "Column '{typed}' was not found in the table. Available: {}",
                    headers.join(", ")
                ),
                (CommandLang::Id, Some(sug)) => format!(
                    "Kolom '{typed}' tidak ditemukan pada tabel. Maksud Anda '{sug}'? Kolom tersedia: {}",
                    headers.join(", ")
                ),
                (CommandLang::Id, None) => format!(
                    "Kolom '{typed}' tidak ditemukan pada tabel. Kolom tersedia: {}",
                    headers.join(", ")
                ),
            };
            Err(CoreError::ColumnNotFound {
                typed: typed.clone(),
                suggestion: suggestion.clone(),
                candidates: headers.to_vec(),
                message,
            })
        }
    }
}

fn resolve_filter_expr(
    expr: &FilterExpr,
    headers: &[String],
    confirmed: &HashMap<String, String>,
    lang: CommandLang,
    resolutions: &mut Vec<ColumnMatch>,
) -> Result<FilterExpr, CoreError> {
    match expr {
        FilterExpr::And(items) => {
            let mut out = Vec::with_capacity(items.len());
            for item in items {
                out.push(resolve_filter_expr(
                    item,
                    headers,
                    confirmed,
                    lang,
                    resolutions,
                )?);
            }
            Ok(FilterExpr::And(out))
        }
        FilterExpr::Or(items) => {
            let mut out = Vec::with_capacity(items.len());
            for item in items {
                out.push(resolve_filter_expr(
                    item,
                    headers,
                    confirmed,
                    lang,
                    resolutions,
                )?);
            }
            Ok(FilterExpr::Or(out))
        }
        FilterExpr::Not(inner) => Ok(FilterExpr::Not(Box::new(resolve_filter_expr(
            inner,
            headers,
            confirmed,
            lang,
            resolutions,
        )?))),
        FilterExpr::Predicate(pred) => {
            let resolved_col =
                resolve_or_error(&pred.column, headers, confirmed, lang, resolutions)?;
            Ok(FilterExpr::Predicate(ColumnPredicate {
                column: resolved_col,
                op: pred.op.clone(),
            }))
        }
    }
}

/// Resolves all column references across the pipeline using the 3-tier matching strategy,
/// tracking active columns through `keep`, `drop`, and `rename` steps.
pub fn resolve_ast_columns(
    ast: &CommandAst,
    quality: &QualityReport,
    confirmed: &HashMap<String, String>,
) -> Result<ResolvedPipeline, CoreError> {
    let lang = ast.lang;
    let mut active_headers: Vec<String> = quality.columns.iter().map(|c| c.name.clone()).collect();
    if active_headers.is_empty() {
        return Err(CoreError::Validation(match lang {
            CommandLang::En => "Input dataset has no columns.".to_owned(),
            CommandLang::Id => "Dataset input tidak memiliki kolom.".to_owned(),
        }));
    }

    let mut resolutions = Vec::new();
    let mut resolved_steps = Vec::with_capacity(ast.steps.len());

    for step in &ast.steps {
        match step {
            PipelineStep::Filter { expr } => {
                let resolved_expr =
                    resolve_filter_expr(expr, &active_headers, confirmed, lang, &mut resolutions)?;
                resolved_steps.push(PipelineStep::Filter {
                    expr: resolved_expr,
                });
            }
            PipelineStep::KeepColumns { columns } => {
                let mut kept = Vec::with_capacity(columns.len());
                let mut seen = HashSet::new();
                for col in columns {
                    let matched =
                        resolve_or_error(col, &active_headers, confirmed, lang, &mut resolutions)?;
                    if !seen.insert(matched.clone()) {
                        return Err(CoreError::Validation(match lang {
                            CommandLang::En => {
                                format!("Duplicate column '{matched}' in keep columns step.")
                            }
                            CommandLang::Id => {
                                format!("Kolom '{matched}' duplikat pada langkah simpan kolom.")
                            }
                        }));
                    }
                    kept.push(matched);
                }
                active_headers.clone_from(&kept);
                resolved_steps.push(PipelineStep::KeepColumns { columns: kept });
            }
            PipelineStep::DropColumns { columns } => {
                let mut dropped = Vec::with_capacity(columns.len());
                let mut drop_set = HashSet::new();
                for col in columns {
                    let matched =
                        resolve_or_error(col, &active_headers, confirmed, lang, &mut resolutions)?;
                    drop_set.insert(matched.clone());
                    dropped.push(matched);
                }
                let remaining: Vec<String> = active_headers
                    .iter()
                    .filter(|h| !drop_set.contains(h.as_str()))
                    .cloned()
                    .collect();
                if remaining.is_empty() {
                    return Err(CoreError::Validation(match lang {
                        CommandLang::En => {
                            "Cannot drop all columns; at least one column must remain.".to_owned()
                        }
                        CommandLang::Id => {
                            "Tidak dapat menghapus semua kolom; minimal satu kolom harus tersisa."
                                .to_owned()
                        }
                    }));
                }
                active_headers = remaining;
                resolved_steps.push(PipelineStep::DropColumns { columns: dropped });
            }
            PipelineStep::RenameColumns { mappings } => {
                let mut resolved_mappings = Vec::with_capacity(mappings.len());
                for mapping in mappings {
                    ensure_no_bidi(&mapping.to, "rename target column")?;
                    let target = mapping.to.trim();
                    if target.is_empty() {
                        return Err(CoreError::Validation(match lang {
                            CommandLang::En => {
                                "Rename target column name cannot be empty.".to_owned()
                            }
                            CommandLang::Id => {
                                "Nama kolom tujuan rename tidak boleh kosong.".to_owned()
                            }
                        }));
                    }
                    let matched = resolve_or_error(
                        &mapping.from,
                        &active_headers,
                        confirmed,
                        lang,
                        &mut resolutions,
                    )?;
                    let collision = active_headers.iter().any(|h| h != &matched && h == target);
                    if collision {
                        return Err(CoreError::Validation(match lang {
                            CommandLang::En => format!(
                                "Cannot rename '{matched}' to '{target}': column '{target}' already exists."
                            ),
                            CommandLang::Id => format!(
                                "Tidak dapat mengubah nama '{matched}' menjadi '{target}': kolom '{target}' sudah ada."
                            ),
                        }));
                    }
                    if let Some(slot) = active_headers.iter_mut().find(|h| *h == &matched) {
                        *slot = target.to_owned();
                    }
                    resolved_mappings.push(crate::ast::ColumnRename {
                        from: matched,
                        to: target.to_owned(),
                    });
                }
                resolved_steps.push(PipelineStep::RenameColumns {
                    mappings: resolved_mappings,
                });
            }
            PipelineStep::Sort { keys } => {
                let mut resolved_keys = Vec::with_capacity(keys.len());
                for key in keys {
                    let matched = resolve_or_error(
                        &key.column,
                        &active_headers,
                        confirmed,
                        lang,
                        &mut resolutions,
                    )?;
                    resolved_keys.push(crate::ast::SortKey {
                        column: matched,
                        descending: key.descending,
                    });
                }
                resolved_steps.push(PipelineStep::Sort {
                    keys: resolved_keys,
                });
            }
        }
    }

    let mut out_ast = ast.clone();
    out_ast.steps = resolved_steps;
    Ok(ResolvedPipeline {
        ast: out_ast,
        resolutions,
        output_headers: active_headers,
    })
}

/// Validates predicate operator & literal types against the schema's inferred column types.
pub fn validate_ast_types(
    resolved_ast: &CommandAst,
    quality: &QualityReport,
) -> Result<(), CoreError> {
    let lang = resolved_ast.lang;
    let mut active_types: HashMap<String, ColumnQuality> = quality
        .columns
        .iter()
        .map(|c| (c.name.clone(), c.clone()))
        .collect();

    for step in &resolved_ast.steps {
        match step {
            PipelineStep::Filter { expr } => {
                validate_filter_expr(expr, &active_types, lang)?;
            }
            PipelineStep::KeepColumns { columns } => {
                let kept: HashSet<&str> = columns.iter().map(String::as_str).collect();
                active_types.retain(|k, _| kept.contains(k.as_str()));
            }
            PipelineStep::DropColumns { columns } => {
                for col in columns {
                    active_types.remove(col);
                }
            }
            PipelineStep::RenameColumns { mappings } => {
                for m in mappings {
                    if let Some(mut cq) = active_types.remove(&m.from) {
                        cq.name.clone_from(&m.to);
                        active_types.insert(m.to.clone(), cq);
                    }
                }
            }
            PipelineStep::Sort { .. } => {}
        }
    }

    Ok(())
}

fn validate_filter_expr(
    expr: &FilterExpr,
    types: &HashMap<String, ColumnQuality>,
    lang: CommandLang,
) -> Result<(), CoreError> {
    match expr {
        FilterExpr::And(items) | FilterExpr::Or(items) => {
            for item in items {
                validate_filter_expr(item, types, lang)?;
            }
            Ok(())
        }
        FilterExpr::Not(inner) => validate_filter_expr(inner, types, lang),
        FilterExpr::Predicate(pred) => {
            if let Some(cq) = types.get(&pred.column) {
                validate_predicate(&pred.column, &pred.op, cq.inferred_type, lang)?;
            }
            Ok(())
        }
    }
}

fn literal_kind_label(lit: &Literal) -> &'static str {
    match lit {
        Literal::Int(_) => "integer",
        Literal::Float(_) => "float",
        Literal::Bool(_) => "boolean",
        Literal::Str(_) => "string",
    }
}

fn inferred_type_label(ty: InferredType) -> &'static str {
    match ty {
        InferredType::Integer => "integer",
        InferredType::Float => "float",
        InferredType::Boolean => "boolean",
        InferredType::Date => "date",
        InferredType::String => "string",
        InferredType::Empty => "empty",
        InferredType::Mixed => "mixed",
    }
}

fn literal_is_numeric(lit: &Literal) -> bool {
    match lit {
        Literal::Int(_) | Literal::Float(_) => true,
        Literal::Bool(_) => false,
        Literal::Str(s) => s.trim().parse::<f64>().is_ok(),
    }
}

fn literal_as_f64(lit: &Literal) -> Option<f64> {
    match lit {
        Literal::Int(v) => Some(*v as f64),
        Literal::Float(v) => Some(*v),
        Literal::Bool(_) => None,
        Literal::Str(s) => s.trim().parse::<f64>().ok(),
    }
}

fn literal_is_bool(lit: &Literal) -> bool {
    match lit {
        Literal::Bool(_) => true,
        Literal::Int(_) | Literal::Float(_) => false,
        Literal::Str(s) => matches!(
            s.trim().to_ascii_lowercase().as_str(),
            "true" | "false" | "yes" | "no" | "ya" | "tidak" | "1" | "0"
        ),
    }
}

fn literal_is_date(lit: &Literal) -> bool {
    match lit {
        Literal::Str(s) => parse_flexible_date(s).is_some(),
        _ => false,
    }
}

fn type_mismatch(column: &str, expected: &str, actual: &str, lang: CommandLang) -> CoreError {
    let message = match lang {
        CommandLang::En => {
            format!("Type mismatch on column '{column}': expected {expected}, got {actual}.")
        }
        CommandLang::Id => format!(
            "Ketidakcocokan tipe pada kolom '{column}': diharapkan {expected}, menerima {actual}."
        ),
    };
    CoreError::TypeMismatch {
        column: column.to_owned(),
        expected: expected.to_owned(),
        actual: actual.to_owned(),
        message,
    }
}

fn validate_predicate(
    column: &str,
    op: &CompareOp,
    col_type: InferredType,
    lang: CommandLang,
) -> Result<(), CoreError> {
    match op {
        CompareOp::IsEmpty | CompareOp::IsNotEmpty => Ok(()),
        CompareOp::Contains(_) | CompareOp::StartsWith(_) | CompareOp::EndsWith(_) => {
            if col_type == InferredType::Boolean {
                return Err(type_mismatch(
                    column,
                    "string/text",
                    inferred_type_label(col_type),
                    lang,
                ));
            }
            Ok(())
        }
        CompareOp::YearBetween(start, end) => {
            if start > end {
                return Err(CoreError::Validation(match lang {
                    CommandLang::En => {
                        format!("Invalid year range {start}..{end} on column '{column}'.")
                    }
                    CommandLang::Id => {
                        format!("Rentang tahun tidak valid {start}..{end} pada kolom '{column}'.")
                    }
                }));
            }
            if matches!(col_type, InferredType::Boolean | InferredType::Float) {
                return Err(type_mismatch(
                    column,
                    "date",
                    inferred_type_label(col_type),
                    lang,
                ));
            }
            Ok(())
        }
        CompareOp::Eq(lit) | CompareOp::Ne(lit) => {
            validate_literal_for_col(column, lit, col_type, false, lang)
        }
        CompareOp::Gt(lit) | CompareOp::Lt(lit) | CompareOp::Ge(lit) | CompareOp::Le(lit) => {
            if col_type == InferredType::Boolean {
                return Err(type_mismatch(
                    column,
                    "numeric or date",
                    inferred_type_label(col_type),
                    lang,
                ));
            }
            validate_literal_for_col(column, lit, col_type, true, lang)
        }
        CompareOp::Between(lo, hi) => {
            if col_type == InferredType::Boolean {
                return Err(type_mismatch(
                    column,
                    "numeric or date",
                    inferred_type_label(col_type),
                    lang,
                ));
            }
            validate_literal_for_col(column, lo, col_type, true, lang)?;
            validate_literal_for_col(column, hi, col_type, true, lang)?;
            if let (Some(a), Some(b)) = (literal_as_f64(lo), literal_as_f64(hi)) {
                if a > b {
                    return Err(CoreError::Validation(match lang {
                        CommandLang::En => format!(
                            "Invalid between range: lower bound {} exceeds upper bound {}.",
                            lo.display_text(),
                            hi.display_text()
                        ),
                        CommandLang::Id => format!(
                            "Rentang 'antara' tidak valid: batas bawah {} lebih besar dari batas atas {}.",
                            lo.display_text(),
                            hi.display_text()
                        ),
                    }));
                }
            }
            Ok(())
        }
        CompareOp::In(list) => {
            for lit in list {
                validate_literal_for_col(column, lit, col_type, false, lang)?;
            }
            Ok(())
        }
    }
}

fn validate_literal_for_col(
    column: &str,
    lit: &Literal,
    col_type: InferredType,
    is_ordering: bool,
    lang: CommandLang,
) -> Result<(), CoreError> {
    match col_type {
        InferredType::Integer | InferredType::Float => {
            if !literal_is_numeric(lit) {
                return Err(type_mismatch(
                    column,
                    inferred_type_label(col_type),
                    literal_kind_label(lit),
                    lang,
                ));
            }
        }
        InferredType::Boolean => {
            if !literal_is_bool(lit) {
                return Err(type_mismatch(
                    column,
                    "boolean",
                    literal_kind_label(lit),
                    lang,
                ));
            }
        }
        InferredType::Date => {
            if !literal_is_date(lit) {
                return Err(type_mismatch(
                    column,
                    "date (YYYY-MM-DD or DD/MM/YYYY)",
                    literal_kind_label(lit),
                    lang,
                ));
            }
        }
        InferredType::String => {
            if is_ordering && matches!(lit, Literal::Int(_) | Literal::Float(_) | Literal::Bool(_))
            {
                return Err(type_mismatch(
                    column,
                    "string/date",
                    literal_kind_label(lit),
                    lang,
                ));
            }
        }
        InferredType::Empty | InferredType::Mixed => {}
    }
    Ok(())
}
