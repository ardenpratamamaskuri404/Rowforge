use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

use arrow_array::{
    Array, ArrayRef, BooleanArray, Date32Array, Float64Array, Int64Array, RecordBatch, StringArray,
};
use arrow_cast::display::array_value_to_string;
use arrow_ord::sort::{lexsort_to_indices, SortColumn, SortOptions};
use arrow_schema::{DataType, Field, Schema};
use arrow_select::concat::concat_batches;
use arrow_select::filter::filter_record_batch;
use arrow_select::take::take;
use jiff::{civil::Date, Span};
use rf_io::{
    parse_flexible_date, write_multi_sheet_xlsx, write_split_folder, write_table, ColumnQuality,
    FileFormat, InferredType, LoadedTable, ProcessNotes, QualityReport,
};
use rf_security::{
    encrypt_file_age, redact_command_literals, AuditEvent, AuditLog, PathGuard, Policy,
    SecurityError,
};
use serde::{Deserialize, Serialize};

use crate::ast::{CommandAst, CompareOp, FilterExpr, Literal, PipelineStep, SourceSpec};
use crate::errors::{CommandLang, CoreError};
use crate::ops::{
    apply_clean, apply_deduplicate, apply_join, apply_split, apply_summarize, IssueRecorder,
};
use crate::planner::{build_plan_from_ast, PlannedInputs, ValidatedPlan};
use crate::schema::ColumnMatch;

const PREVIEW_ROW_LIMIT: usize = 20;
const UNIX_EPOCH_DATE: Date = Date::constant(1970, 1, 1);

/// Result of planning and previewing a command without writing an output file.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PreviewResult {
    pub explanation: String,
    pub ast_json: String,
    pub input_rows: u64,
    pub matched_rows: u64,
    pub issues_rows: u64,
    pub headers: Vec<String>,
    pub preview_rows: Vec<Vec<String>>,
    pub masked_columns: Vec<String>,
    pub split_group_counts: Vec<(String, u64)>,
    pub requires_large_export_confirmation: bool,
    pub resolutions: Vec<ColumnMatch>,
}

/// Execution flags controlling interactive threshold confirmations.
#[derive(Debug, Clone, Copy, Default)]
pub struct ExecutionOptions {
    pub confirm_large_export: bool,
}

/// Result of executing a command and writing an atomic output file (or split folder/sheets).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExecutionResult {
    pub explanation: String,
    pub ast_json: String,
    pub input_rows: u64,
    pub output_rows: u64,
    pub output_path: String,
    pub output_paths: Vec<String>,
    pub output_format: String,
    pub sanitized_cells: u64,
    pub sheets_written: usize,
    pub split_groups: usize,
    pub encrypted: bool,
    pub issues_path: Option<String>,
    pub issues_rows: u64,
    pub headers: Vec<String>,
    pub preview_rows: Vec<Vec<String>>,
    pub duration_ms: u64,
}

/// Parses, binds, validates, executes in-memory, and returns up to 20 masked preview rows.
pub fn preview_command(
    raw_command: &str,
    lang: CommandLang,
    policy: &Policy,
    guard: &PathGuard,
    confirmed_columns: &HashMap<String, String>,
) -> Result<PreviewResult, CoreError> {
    let ast = crate::parser::parse_command(raw_command, lang)?;
    preview_ast(&ast, policy, guard, confirmed_columns)
}

/// Binds, validates, executes in-memory, and returns up to 20 masked preview rows for a `CommandAst`.
pub fn preview_ast(
    ast: &CommandAst,
    policy: &Policy,
    guard: &PathGuard,
    confirmed_columns: &HashMap<String, String>,
) -> Result<PreviewResult, CoreError> {
    let (plan, inputs) = build_plan_from_ast(ast, policy, guard, confirmed_columns, false)?;
    let input_rows = inputs.primary.total_rows();
    let mut issues = IssueRecorder::default();
    let transformed = apply_pipeline(&inputs, &plan, &mut issues)?;
    let matched_rows = transformed.total_rows();
    let issues_rows = issues.len();

    let split_group_counts = if let Some(split_spec) = &plan.ast.split {
        let batch = coalesce_batches(&transformed)?;
        apply_split(&transformed, &batch, split_spec)?
            .into_iter()
            .map(|(name, t)| (name, t.total_rows()))
            .collect()
    } else {
        Vec::new()
    };

    let ast_json = serde_json::to_string_pretty(&plan.ast)
        .map_err(|e| CoreError::Execution(format!("failed to serialize AST: {e}")))?;

    let (masked_columns, preview_rows) =
        build_masked_preview(&transformed, policy, PREVIEW_ROW_LIMIT)?;

    Ok(PreviewResult {
        explanation: plan.explanation,
        ast_json,
        input_rows,
        matched_rows,
        issues_rows,
        headers: transformed.headers,
        preview_rows,
        masked_columns,
        split_group_counts,
        requires_large_export_confirmation: plan.requires_large_export_confirmation,
        resolutions: plan.resolutions,
    })
}

/// Executes a validated command end-to-end with default options.
pub fn execute_command(
    raw_command: &str,
    lang: CommandLang,
    policy: &Policy,
    guard: &PathGuard,
    confirmed_columns: &HashMap<String, String>,
    audit_log_path: Option<&Path>,
) -> Result<ExecutionResult, CoreError> {
    execute_command_with_options(
        raw_command,
        lang,
        policy,
        guard,
        confirmed_columns,
        audit_log_path,
        ExecutionOptions::default(),
    )
}

/// Parses and executes a command string end-to-end under `Policy` and `ExecutionOptions`.
pub fn execute_command_with_options(
    raw_command: &str,
    lang: CommandLang,
    policy: &Policy,
    guard: &PathGuard,
    confirmed_columns: &HashMap<String, String>,
    audit_log_path: Option<&Path>,
    options: ExecutionOptions,
) -> Result<ExecutionResult, CoreError> {
    let ast = crate::parser::parse_command(raw_command, lang)?;
    execute_ast_with_options(
        &ast,
        raw_command,
        policy,
        guard,
        confirmed_columns,
        audit_log_path,
        options,
    )
}

/// Executes a pre-parsed/signed canonical `CommandAst` end-to-end with RBAC export masking,
/// threshold gating, optional `age` encryption, hidden `.xlsx` watermarks, and audit logging.
pub fn execute_ast_with_options(
    ast: &CommandAst,
    display_command: &str,
    policy: &Policy,
    guard: &PathGuard,
    confirmed_columns: &HashMap<String, String>,
    audit_log_path: Option<&Path>,
    options: ExecutionOptions,
) -> Result<ExecutionResult, CoreError> {
    let started = Instant::now();
    let lang = ast.lang;
    let raw_command = display_command;
    let (plan, inputs) = build_plan_from_ast(ast, policy, guard, confirmed_columns, true)?;
    let input_rows = inputs.primary.total_rows();
    let mut issues = IssueRecorder::default();
    let transformed = apply_pipeline(&inputs, &plan, &mut issues)?;
    let output_rows = transformed.total_rows();
    let issues_rows = issues.len();

    if output_rows > policy.export.require_confirmation_over_rows && !options.confirm_large_export {
        let limit = policy.export.require_confirmation_over_rows;
        return Err(CoreError::Validation(match lang {
            CommandLang::En => format!(
                "Export confirmation required: {output_rows} rows exceeds policy.export.require_confirmation_over_rows ({limit}). Re-run with `--confirm-large-export`."
            ),
            CommandLang::Id => format!(
                "Konfirmasi ekspor diperlukan: {output_rows} baris melebihi batas require_confirmation_over_rows ({limit}). Jalankan ulang dengan `--confirm-large-export`."
            ),
        }));
    }

    let output_path = plan.output_path.as_ref().ok_or_else(|| {
        CoreError::Validation(match lang {
            CommandLang::En => "Missing output destination path.".to_owned(),
            CommandLang::Id => "Path tujuan output tidak ditemukan.".to_owned(),
        })
    })?;

    let export_table = if !policy.active_permissions().can_unmask {
        mask_table_for_export(&transformed, policy)?
    } else {
        transformed.clone()
    };

    let input_files_str: Vec<String> = plan
        .input_paths
        .iter()
        .map(|p| p.display().to_string())
        .collect();
    let mut notes = ProcessNotes::new(
        redact_command_literals(raw_command, &policy.export.mask_columns),
        input_files_str.clone(),
        input_rows,
        output_rows,
    )
    .with_security_context(policy.roles.active_role.as_str(), policy.export.watermark);
    notes.duration_ms = started.elapsed().as_millis() as u64;

    let (primary_out, all_out_paths, out_format, sanitized_cells, sheets_written, split_groups) =
        if let Some(split_spec) = &plan.ast.split {
            let batch = coalesce_batches(&export_table)?;
            let groups = apply_split(&export_table, &batch, split_spec)?;
            let group_count = groups.len();
            if plan.output_is_folder {
                let folder_name = plan
                    .ast
                    .output
                    .as_ref()
                    .map(|o| o.path.as_str())
                    .unwrap_or("split_output");
                let summaries = write_split_folder(
                    &groups,
                    folder_name,
                    FileFormat::Csv,
                    policy,
                    guard,
                    &notes,
                )?;
                let mut paths = Vec::with_capacity(summaries.len());
                let mut total_sanitized = 0u64;
                for s in &summaries {
                    paths.push(s.output_path.display().to_string());
                    total_sanitized += s.sanitized_cells;
                }
                (
                    output_path.display().to_string(),
                    paths,
                    "csv_folder".to_owned(),
                    total_sanitized,
                    0,
                    group_count,
                )
            } else {
                let summary = write_multi_sheet_xlsx(&groups, output_path, policy, guard, &notes)?;
                let p_str = summary.output_path.display().to_string();
                (
                    p_str.clone(),
                    vec![p_str],
                    summary.format,
                    summary.sanitized_cells,
                    summary.sheets_written,
                    group_count,
                )
            }
        } else {
            let summary = write_table(&export_table, output_path, policy, guard, &notes)?;
            let p_str = summary.output_path.display().to_string();
            (
                p_str.clone(),
                vec![p_str],
                summary.format,
                summary.sanitized_cells,
                summary.sheets_written,
                0,
            )
        };

    let mut issues_path = if !issues.is_empty() {
        let written = write_masked_issues_csv(issues, output_path, policy, guard, &notes)?;
        Some(written.display().to_string())
    } else {
        None
    };

    let (final_primary_out, final_all_paths, encrypted) = if policy.encryption.enabled {
        if !policy.encryption.method.eq_ignore_ascii_case("age") {
            return Err(CoreError::Security(SecurityError::CryptoError(format!(
                "unsupported encryption method '{}'; only 'age' is supported",
                policy.encryption.method
            ))));
        }
        let recipient_path = Path::new(&policy.encryption.recipient_key_file);
        let mut enc_paths = Vec::with_capacity(all_out_paths.len());
        for plain in &all_out_paths {
            let plain_path = Path::new(plain);
            let age_path = append_age_extension(plain_path);
            encrypt_file_age(plain_path, recipient_path, &age_path)?;
            std::fs::remove_file(plain_path)?;
            enc_paths.push(age_path.display().to_string());
        }
        if let Some(ref mut ip) = issues_path {
            let plain_ip = Path::new(ip);
            let age_ip = append_age_extension(plain_ip);
            encrypt_file_age(plain_ip, recipient_path, &age_ip)?;
            std::fs::remove_file(plain_ip)?;
            *ip = age_ip.display().to_string();
        }
        let primary_display = if plan.output_is_folder {
            primary_out
        } else {
            enc_paths.first().cloned().unwrap_or(primary_out)
        };
        (primary_display, enc_paths, true)
    } else {
        (primary_out, all_out_paths, false)
    };

    let duration_ms = started.elapsed().as_millis() as u64;

    if let Some(log_path) = audit_log_path {
        let log = AuditLog::new(log_path);
        log.append(AuditEvent {
            role: policy.roles.active_role.as_str(),
            raw_command,
            mask_columns: &policy.export.mask_columns,
            input_files: input_files_str,
            row_count_in: input_rows,
            row_count_out: output_rows,
            output_file: &final_primary_out,
            status: "success",
        })?;
    }

    let ast_json = serde_json::to_string_pretty(&plan.ast)
        .map_err(|e| CoreError::Execution(format!("failed to serialize AST: {e}")))?;

    let (_, preview_rows) = build_masked_preview(&transformed, policy, PREVIEW_ROW_LIMIT)?;

    Ok(ExecutionResult {
        explanation: plan.explanation,
        ast_json,
        input_rows,
        output_rows,
        output_path: final_primary_out,
        output_paths: final_all_paths,
        output_format: if encrypted {
            format!("{out_format}.age")
        } else {
            out_format
        },
        sanitized_cells,
        sheets_written,
        split_groups,
        encrypted,
        issues_path,
        issues_rows,
        headers: transformed.headers,
        preview_rows,
        duration_ms,
    })
}

fn append_age_extension(path: &Path) -> std::path::PathBuf {
    let mut os = path.as_os_str().to_os_string();
    os.push(".age");
    std::path::PathBuf::from(os)
}

/// Returns a copy of `table` where all `policy.export.mask_columns` are partially redacted.
pub fn mask_table_for_export(
    table: &LoadedTable,
    policy: &Policy,
) -> Result<LoadedTable, CoreError> {
    if policy.export.mask_columns.is_empty() {
        return Ok(table.clone());
    }

    let batch = coalesce_batches(table)?;
    let mask_flags: Vec<bool> = table
        .headers
        .iter()
        .map(|h| {
            policy
                .export
                .mask_columns
                .iter()
                .any(|m| m.eq_ignore_ascii_case(h))
        })
        .collect();

    if !mask_flags.iter().any(|b| *b) {
        return Ok(table.clone());
    }

    let mut fields: Vec<Field> = batch
        .schema()
        .fields()
        .iter()
        .map(|f| f.as_ref().clone())
        .collect();
    let mut columns: Vec<ArrayRef> = batch.columns().to_vec();

    for (idx, should_mask) in mask_flags.iter().enumerate() {
        if !*should_mask {
            continue;
        }
        let col = &columns[idx];
        let mut masked_vals: Vec<Option<String>> = Vec::with_capacity(batch.num_rows());
        for r in 0..batch.num_rows() {
            if col.is_null(r) {
                masked_vals.push(None);
            } else {
                let s = array_value_to_string(col.as_ref(), r)
                    .map_err(|e| CoreError::Execution(e.to_string()))?;
                masked_vals.push(Some(mask_sensitive_value(&s)));
            }
        }
        let refs: Vec<Option<&str>> = masked_vals.iter().map(|o| o.as_deref()).collect();
        columns[idx] = Arc::new(StringArray::from(refs));
        fields[idx] = Field::new(fields[idx].name(), DataType::Utf8, true);
    }

    let new_schema = Arc::new(Schema::new(fields));
    let new_batch = RecordBatch::try_new(new_schema.clone(), columns)
        .map_err(|e| CoreError::Execution(format!("export column masking failed: {e}")))?;

    Ok(LoadedTable {
        headers: table.headers.clone(),
        schema: new_schema,
        batches: vec![new_batch],
        quality: table.quality.clone(),
        source_format: table.source_format,
    })
}

fn write_masked_issues_csv(
    mut issues: IssueRecorder,
    primary_output: &Path,
    policy: &Policy,
    guard: &PathGuard,
    notes: &ProcessNotes,
) -> Result<std::path::PathBuf, CoreError> {
    if !policy.active_permissions().can_unmask && !policy.export.mask_columns.is_empty() {
        let mask_idxs: Vec<usize> = issues
            .headers
            .iter()
            .enumerate()
            .filter(|(_, h)| {
                policy
                    .export
                    .mask_columns
                    .iter()
                    .any(|m| m.eq_ignore_ascii_case(h))
            })
            .map(|(idx, _)| idx)
            .collect();
        for row in &mut issues.rows {
            for &idx in &mask_idxs {
                if let Some(cell) = row.get_mut(idx) {
                    if !cell.is_empty() {
                        *cell = mask_sensitive_value(cell);
                    }
                }
            }
        }
    }

    let stem = primary_output
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("output");
    let issues_file = policy
        .workspace
        .output_dir
        .join(format!("{stem}-issues.csv"));
    let issues_table = issues.into_loaded_table()?;
    let summary = write_table(&issues_table, &issues_file, policy, guard, notes)?;
    Ok(summary.output_path)
}

fn build_masked_preview(
    table: &LoadedTable,
    policy: &Policy,
    limit: usize,
) -> Result<(Vec<String>, Vec<Vec<String>>), CoreError> {
    let mut rows = table.preview_rows(limit)?;
    let should_mask = !policy.active_permissions().can_unmask;
    if !should_mask || policy.export.mask_columns.is_empty() {
        return Ok((Vec::new(), rows));
    }

    let mut mask_indices = Vec::new();
    let mut masked_names = Vec::new();
    for (idx, header) in table.headers.iter().enumerate() {
        let is_sensitive = policy
            .export
            .mask_columns
            .iter()
            .any(|m| m.eq_ignore_ascii_case(header));
        if is_sensitive {
            mask_indices.push(idx);
            masked_names.push(header.clone());
        }
    }

    if !mask_indices.is_empty() {
        for row in &mut rows {
            for &idx in &mask_indices {
                if let Some(cell) = row.get_mut(idx) {
                    if !cell.is_empty() {
                        *cell = mask_sensitive_value(cell);
                    }
                }
            }
        }
    }

    Ok((masked_names, rows))
}

/// Applies fixed-width partial masking to sensitive preview cells (never alters written exports).
#[must_use]
pub fn mask_sensitive_value(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }

    if let Some((local, domain)) = trimmed.split_once('@') {
        let mut chars = local.chars();
        let prefix: String = chars.by_ref().take(2).collect();
        return format!("{prefix}***@{domain}");
    }

    let chars: Vec<char> = trimmed.chars().collect();
    if chars.len() <= 4 {
        return "*".repeat(chars.len());
    }
    if chars.len() <= 8 {
        let first: String = chars[..2].iter().collect();
        let last: String = chars[chars.len() - 2..].iter().collect();
        return format!("{first}{}{last}", "*".repeat(chars.len() - 4));
    }

    let first: String = chars[..4].iter().collect();
    let last: String = chars[chars.len() - 4..].iter().collect();
    format!("{first}{}{last}", "*".repeat(chars.len() - 8))
}

fn coalesce_batches(table: &LoadedTable) -> Result<RecordBatch, CoreError> {
    if table.batches.is_empty() {
        return Ok(RecordBatch::new_empty(table.schema.clone()));
    }
    if table.batches.len() == 1 {
        return Ok(table.batches[0].clone());
    }
    concat_batches(&table.schema, &table.batches)
        .map_err(|e| CoreError::Execution(format!("failed to merge record batches: {e}")))
}

fn apply_pipeline(
    inputs: &PlannedInputs,
    plan: &ValidatedPlan,
    issues: &mut IssueRecorder,
) -> Result<LoadedTable, CoreError> {
    let mut batch = coalesce_batches(&inputs.primary)?;

    if let (
        SourceSpec::Join {
            join_kind, keys, ..
        },
        Some((right_table, right_keys)),
    ) = (&plan.ast.source, &inputs.secondary)
    {
        let right_batch = coalesce_batches(right_table)?;
        batch = apply_join(&batch, &right_batch, *join_kind, keys, right_keys)?;
    }

    for step in &plan.ast.steps {
        batch = match step {
            PipelineStep::Filter { expr } => apply_filter(&batch, expr)?,
            PipelineStep::KeepColumns { columns } => apply_keep_columns(&batch, columns)?,
            PipelineStep::DropColumns { columns } => apply_drop_columns(&batch, columns)?,
            PipelineStep::RenameColumns { mappings } => apply_rename_columns(&batch, mappings)?,
            PipelineStep::Deduplicate { keys } => apply_deduplicate(&batch, keys)?,
            PipelineStep::Clean { rules } => apply_clean(&batch, rules, issues)?,
            PipelineStep::Summarize { aggs, group_by } => apply_summarize(&batch, aggs, group_by)?,
            PipelineStep::Sort { keys } => apply_sort(&batch, keys)?,
        };
    }

    let schema = batch.schema();
    let headers: Vec<String> = schema.fields().iter().map(|f| f.name().clone()).collect();
    let row_count = batch.num_rows() as u64;
    let columns_quality: Vec<ColumnQuality> = schema
        .fields()
        .iter()
        .enumerate()
        .map(|(idx, field)| {
            let col = batch.column(idx);
            let null_count = col.null_count() as u64;
            let non_null_count = row_count.saturating_sub(null_count);
            ColumnQuality {
                name: field.name().clone(),
                inferred_type: arrow_to_inferred_type(field.data_type()),
                null_count,
                non_null_count,
                mixed_type_count: 0,
                formula_like_count: 0,
            }
        })
        .collect();

    Ok(LoadedTable {
        headers: headers.clone(),
        schema,
        batches: vec![batch],
        quality: QualityReport {
            row_count,
            column_count: headers.len(),
            duplicate_row_count: 0,
            columns: columns_quality,
            warnings: inputs.primary.quality.warnings.clone(),
        },
        source_format: inputs.primary.source_format,
    })
}

fn arrow_to_inferred_type(dt: &DataType) -> InferredType {
    match dt {
        DataType::Int8
        | DataType::Int16
        | DataType::Int32
        | DataType::Int64
        | DataType::UInt8
        | DataType::UInt16
        | DataType::UInt32
        | DataType::UInt64 => InferredType::Integer,
        DataType::Float16 | DataType::Float32 | DataType::Float64 => InferredType::Float,
        DataType::Boolean => InferredType::Boolean,
        DataType::Date32 | DataType::Date64 => InferredType::Date,
        _ => InferredType::String,
    }
}

fn apply_keep_columns(batch: &RecordBatch, columns: &[String]) -> Result<RecordBatch, CoreError> {
    let schema = batch.schema();
    let mut fields = Vec::with_capacity(columns.len());
    let mut arrays = Vec::with_capacity(columns.len());

    for col_name in columns {
        let idx = schema
            .index_of(col_name)
            .map_err(|e| CoreError::Execution(format!("missing column '{col_name}': {e}")))?;
        fields.push(schema.field(idx).clone());
        arrays.push(batch.column(idx).clone());
    }

    let new_schema = Arc::new(Schema::new(fields));
    RecordBatch::try_new(new_schema, arrays)
        .map_err(|e| CoreError::Execution(format!("keep columns failed: {e}")))
}

fn apply_drop_columns(batch: &RecordBatch, columns: &[String]) -> Result<RecordBatch, CoreError> {
    let drop_set: HashSet<&str> = columns.iter().map(String::as_str).collect();
    let schema = batch.schema();
    let mut fields = Vec::new();
    let mut arrays = Vec::new();

    for (idx, field) in schema.fields().iter().enumerate() {
        if !drop_set.contains(field.name().as_str()) {
            fields.push(field.as_ref().clone());
            arrays.push(batch.column(idx).clone());
        }
    }

    let new_schema = Arc::new(Schema::new(fields));
    RecordBatch::try_new(new_schema, arrays)
        .map_err(|e| CoreError::Execution(format!("drop columns failed: {e}")))
}

fn apply_rename_columns(
    batch: &RecordBatch,
    mappings: &[crate::ast::ColumnRename],
) -> Result<RecordBatch, CoreError> {
    let mut rename_map: HashMap<&str, &str> = HashMap::new();
    for m in mappings {
        rename_map.insert(m.from.as_str(), m.to.as_str());
    }

    let schema = batch.schema();
    let fields: Vec<Field> = schema
        .fields()
        .iter()
        .map(|f| {
            if let Some(&new_name) = rename_map.get(f.name().as_str()) {
                Field::new(new_name, f.data_type().clone(), f.is_nullable())
            } else {
                f.as_ref().clone()
            }
        })
        .collect();

    let new_schema = Arc::new(Schema::new(fields));
    RecordBatch::try_new(new_schema, batch.columns().to_vec())
        .map_err(|e| CoreError::Execution(format!("rename columns failed: {e}")))
}

fn apply_sort(batch: &RecordBatch, keys: &[crate::ast::SortKey]) -> Result<RecordBatch, CoreError> {
    if batch.num_rows() <= 1 || keys.is_empty() {
        return Ok(batch.clone());
    }

    let schema = batch.schema();
    let mut sort_cols = Vec::with_capacity(keys.len());
    for key in keys {
        let idx = schema.index_of(&key.column).map_err(|e| {
            CoreError::Execution(format!("missing sort column '{}': {e}", key.column))
        })?;
        sort_cols.push(SortColumn {
            values: batch.column(idx).clone(),
            options: Some(SortOptions {
                descending: key.descending,
                nulls_first: false,
            }),
        });
    }

    let indices = lexsort_to_indices(&sort_cols, None)
        .map_err(|e| CoreError::Execution(format!("sort failed: {e}")))?;

    let mut taken_cols: Vec<ArrayRef> = Vec::with_capacity(batch.num_columns());
    for col in batch.columns() {
        let sorted = take(col.as_ref(), &indices, None)
            .map_err(|e| CoreError::Execution(format!("sort take failed: {e}")))?;
        taken_cols.push(sorted);
    }

    RecordBatch::try_new(schema, taken_cols)
        .map_err(|e| CoreError::Execution(format!("sort batch rebuild failed: {e}")))
}

fn apply_filter(batch: &RecordBatch, expr: &FilterExpr) -> Result<RecordBatch, CoreError> {
    if batch.num_rows() == 0 {
        return Ok(batch.clone());
    }
    let mask = eval_filter_mask(batch, expr)?;
    let filter_arr = BooleanArray::from(mask);
    filter_record_batch(batch, &filter_arr)
        .map_err(|e| CoreError::Execution(format!("filter failed: {e}")))
}

fn eval_filter_mask(batch: &RecordBatch, expr: &FilterExpr) -> Result<Vec<bool>, CoreError> {
    let n = batch.num_rows();
    match expr {
        FilterExpr::And(items) => {
            let mut acc = vec![true; n];
            for item in items {
                let sub = eval_filter_mask(batch, item)?;
                for (a, b) in acc.iter_mut().zip(sub) {
                    *a = *a && b;
                }
            }
            Ok(acc)
        }
        FilterExpr::Or(items) => {
            let mut acc = vec![false; n];
            for item in items {
                let sub = eval_filter_mask(batch, item)?;
                for (a, b) in acc.iter_mut().zip(sub) {
                    *a = *a || b;
                }
            }
            Ok(acc)
        }
        FilterExpr::Not(inner) => {
            let mut sub = eval_filter_mask(batch, inner)?;
            for b in &mut sub {
                *b = !*b;
            }
            Ok(sub)
        }
        FilterExpr::Predicate(pred) => eval_predicate(batch, &pred.column, &pred.op),
    }
}

fn eval_predicate(
    batch: &RecordBatch,
    column: &str,
    op: &CompareOp,
) -> Result<Vec<bool>, CoreError> {
    let idx = batch
        .schema()
        .index_of(column)
        .map_err(|e| CoreError::Execution(format!("missing filter column '{column}': {e}")))?;
    let col = batch.column(idx);
    let n = batch.num_rows();
    let mut out = vec![false; n];

    if matches!(op, CompareOp::IsEmpty | CompareOp::IsNotEmpty) {
        let want_empty = matches!(op, CompareOp::IsEmpty);
        let str_opt = col.as_any().downcast_ref::<StringArray>();
        for (row_idx, slot) in out.iter_mut().enumerate() {
            let is_empty = if col.is_null(row_idx) {
                true
            } else if let Some(arr) = str_opt {
                arr.value(row_idx).trim().is_empty()
            } else {
                false
            };
            *slot = if want_empty { is_empty } else { !is_empty };
        }
        return Ok(out);
    }

    match col.data_type() {
        DataType::Int64 => {
            let arr = col
                .as_any()
                .downcast_ref::<Int64Array>()
                .ok_or_else(|| CoreError::Execution("expected Int64Array".to_owned()))?;
            for (row_idx, slot) in out.iter_mut().enumerate() {
                if !arr.is_null(row_idx) {
                    *slot = eval_int64(arr.value(row_idx), op);
                }
            }
        }
        DataType::Float64 => {
            let arr = col
                .as_any()
                .downcast_ref::<Float64Array>()
                .ok_or_else(|| CoreError::Execution("expected Float64Array".to_owned()))?;
            for (row_idx, slot) in out.iter_mut().enumerate() {
                if !arr.is_null(row_idx) {
                    *slot = eval_f64(arr.value(row_idx), op);
                }
            }
        }
        DataType::Boolean => {
            let arr = col
                .as_any()
                .downcast_ref::<BooleanArray>()
                .ok_or_else(|| CoreError::Execution("expected BooleanArray".to_owned()))?;
            for (row_idx, slot) in out.iter_mut().enumerate() {
                if !arr.is_null(row_idx) {
                    *slot = eval_bool(arr.value(row_idx), op);
                }
            }
        }
        DataType::Date32 => {
            let arr = col
                .as_any()
                .downcast_ref::<Date32Array>()
                .ok_or_else(|| CoreError::Execution("expected Date32Array".to_owned()))?;
            for (row_idx, slot) in out.iter_mut().enumerate() {
                if !arr.is_null(row_idx) {
                    if let Some(ymd) = date32_to_ymd(arr.value(row_idx)) {
                        *slot = eval_date_ymd(ymd, op);
                    }
                }
            }
        }
        _ => {
            for (row_idx, slot) in out.iter_mut().enumerate() {
                if !col.is_null(row_idx) {
                    let s = array_value_to_string(col.as_ref(), row_idx)
                        .map_err(|e| CoreError::Execution(e.to_string()))?;
                    *slot = eval_str(&s, op);
                }
            }
        }
    }

    Ok(out)
}

fn date32_to_ymd(days: i32) -> Option<(i32, u8, u8)> {
    let date = UNIX_EPOCH_DATE.checked_add(Span::new().days(days)).ok()?;
    Some((i32::from(date.year()), date.month() as u8, date.day() as u8))
}

fn literal_to_i64(lit: &Literal) -> Option<i64> {
    match lit {
        Literal::Int(v) => Some(*v),
        Literal::Float(v) if v.fract() == 0.0 => Some(*v as i64),
        Literal::Str(s) => s.trim().parse::<i64>().ok(),
        _ => None,
    }
}

fn literal_to_f64(lit: &Literal) -> Option<f64> {
    match lit {
        Literal::Int(v) => Some(*v as f64),
        Literal::Float(v) => Some(*v),
        Literal::Str(s) => s.trim().parse::<f64>().ok(),
        Literal::Bool(_) => None,
    }
}

fn literal_to_bool(lit: &Literal) -> Option<bool> {
    match lit {
        Literal::Bool(b) => Some(*b),
        Literal::Str(s) => match s.trim().to_ascii_lowercase().as_str() {
            "true" | "yes" | "ya" | "1" => Some(true),
            "false" | "no" | "tidak" | "0" => Some(false),
            _ => None,
        },
        _ => None,
    }
}

fn literal_to_ymd(lit: &Literal) -> Option<(i32, u8, u8)> {
    match lit {
        Literal::Str(s) => parse_flexible_date(s),
        _ => None,
    }
}

fn eval_int64(val: i64, op: &CompareOp) -> bool {
    match op {
        CompareOp::Eq(l) => literal_to_i64(l)
            .map(|x| val == x)
            .or_else(|| literal_to_f64(l).map(|x| (val as f64 - x).abs() < f64::EPSILON))
            .unwrap_or(false),
        CompareOp::Ne(l) => literal_to_i64(l)
            .map(|x| val != x)
            .or_else(|| literal_to_f64(l).map(|x| (val as f64 - x).abs() >= f64::EPSILON))
            .unwrap_or(false),
        CompareOp::Gt(l) => literal_to_i64(l)
            .map(|x| val > x)
            .or_else(|| literal_to_f64(l).map(|x| (val as f64) > x))
            .unwrap_or(false),
        CompareOp::Lt(l) => literal_to_i64(l)
            .map(|x| val < x)
            .or_else(|| literal_to_f64(l).map(|x| (val as f64) < x))
            .unwrap_or(false),
        CompareOp::Ge(l) => literal_to_i64(l)
            .map(|x| val >= x)
            .or_else(|| literal_to_f64(l).map(|x| (val as f64) >= x))
            .unwrap_or(false),
        CompareOp::Le(l) => literal_to_i64(l)
            .map(|x| val <= x)
            .or_else(|| literal_to_f64(l).map(|x| (val as f64) <= x))
            .unwrap_or(false),
        CompareOp::Between(lo, hi) => {
            if let (Some(a), Some(b)) = (literal_to_i64(lo), literal_to_i64(hi)) {
                val >= a && val <= b
            } else if let (Some(a), Some(b)) = (literal_to_f64(lo), literal_to_f64(hi)) {
                let vf = val as f64;
                vf >= a && vf <= b
            } else {
                false
            }
        }
        CompareOp::In(list) => list.iter().any(|l| literal_to_i64(l) == Some(val)),
        CompareOp::Contains(sub) => val.to_string().to_lowercase().contains(&sub.to_lowercase()),
        CompareOp::StartsWith(pre) => val
            .to_string()
            .to_lowercase()
            .starts_with(&pre.to_lowercase()),
        CompareOp::EndsWith(suf) => val
            .to_string()
            .to_lowercase()
            .ends_with(&suf.to_lowercase()),
        CompareOp::YearBetween(y1, y2) => val >= i64::from(*y1) && val <= i64::from(*y2),
        CompareOp::IsEmpty | CompareOp::IsNotEmpty => false,
    }
}

fn eval_f64(val: f64, op: &CompareOp) -> bool {
    match op {
        CompareOp::Eq(l) => literal_to_f64(l).is_some_and(|x| (val - x).abs() < 1e-9),
        CompareOp::Ne(l) => literal_to_f64(l).is_some_and(|x| (val - x).abs() >= 1e-9),
        CompareOp::Gt(l) => literal_to_f64(l).is_some_and(|x| val > x),
        CompareOp::Lt(l) => literal_to_f64(l).is_some_and(|x| val < x),
        CompareOp::Ge(l) => literal_to_f64(l).is_some_and(|x| val >= x),
        CompareOp::Le(l) => literal_to_f64(l).is_some_and(|x| val <= x),
        CompareOp::Between(lo, hi) => match (literal_to_f64(lo), literal_to_f64(hi)) {
            (Some(a), Some(b)) => val >= a && val <= b,
            _ => false,
        },
        CompareOp::In(list) => list
            .iter()
            .any(|l| literal_to_f64(l).is_some_and(|x| (val - x).abs() < 1e-9)),
        CompareOp::Contains(sub) => val.to_string().to_lowercase().contains(&sub.to_lowercase()),
        CompareOp::StartsWith(pre) => val
            .to_string()
            .to_lowercase()
            .starts_with(&pre.to_lowercase()),
        CompareOp::EndsWith(suf) => val
            .to_string()
            .to_lowercase()
            .ends_with(&suf.to_lowercase()),
        CompareOp::YearBetween(_, _) | CompareOp::IsEmpty | CompareOp::IsNotEmpty => false,
    }
}

fn eval_bool(val: bool, op: &CompareOp) -> bool {
    match op {
        CompareOp::Eq(l) => literal_to_bool(l) == Some(val),
        CompareOp::Ne(l) => literal_to_bool(l).is_some_and(|b| val != b),
        CompareOp::In(list) => list.iter().any(|l| literal_to_bool(l) == Some(val)),
        _ => false,
    }
}

fn eval_date_ymd(val: (i32, u8, u8), op: &CompareOp) -> bool {
    match op {
        CompareOp::Eq(l) => literal_to_ymd(l) == Some(val),
        CompareOp::Ne(l) => literal_to_ymd(l).is_some_and(|d| val != d),
        CompareOp::Gt(l) => literal_to_ymd(l).is_some_and(|d| val > d),
        CompareOp::Lt(l) => literal_to_ymd(l).is_some_and(|d| val < d),
        CompareOp::Ge(l) => literal_to_ymd(l).is_some_and(|d| val >= d),
        CompareOp::Le(l) => literal_to_ymd(l).is_some_and(|d| val <= d),
        CompareOp::Between(lo, hi) => match (literal_to_ymd(lo), literal_to_ymd(hi)) {
            (Some(a), Some(b)) => val >= a && val <= b,
            _ => false,
        },
        CompareOp::YearBetween(y1, y2) => val.0 >= *y1 && val.0 <= *y2,
        CompareOp::In(list) => list.iter().any(|l| literal_to_ymd(l) == Some(val)),
        CompareOp::Contains(sub) => {
            let formatted = format!("{:04}-{:02}-{:02}", val.0, val.1, val.2);
            formatted.contains(sub.trim())
        }
        CompareOp::StartsWith(pre) => {
            let formatted = format!("{:04}-{:02}-{:02}", val.0, val.1, val.2);
            formatted.starts_with(pre.trim())
        }
        CompareOp::EndsWith(suf) => {
            let formatted = format!("{:04}-{:02}-{:02}", val.0, val.1, val.2);
            formatted.ends_with(suf.trim())
        }
        CompareOp::IsEmpty | CompareOp::IsNotEmpty => false,
    }
}

fn eval_str(raw: &str, op: &CompareOp) -> bool {
    let val = raw.trim();
    match op {
        CompareOp::Eq(l) => val == l.raw_text().trim(),
        CompareOp::Ne(l) => val != l.raw_text().trim(),
        CompareOp::Gt(l) => compare_str_or_date_or_num(val, l, std::cmp::Ordering::Greater),
        CompareOp::Lt(l) => compare_str_or_date_or_num(val, l, std::cmp::Ordering::Less),
        CompareOp::Ge(l) => {
            compare_str_or_date_or_num(val, l, std::cmp::Ordering::Greater)
                || compare_str_or_date_or_num(val, l, std::cmp::Ordering::Equal)
        }
        CompareOp::Le(l) => {
            compare_str_or_date_or_num(val, l, std::cmp::Ordering::Less)
                || compare_str_or_date_or_num(val, l, std::cmp::Ordering::Equal)
        }
        CompareOp::Between(lo, hi) => {
            if let (Some(dv), Some(da), Some(db)) = (
                parse_flexible_date(val),
                literal_to_ymd(lo),
                literal_to_ymd(hi),
            ) {
                return dv >= da && dv <= db;
            }
            let a = lo.raw_text();
            let b = hi.raw_text();
            val >= a.trim() && val <= b.trim()
        }
        CompareOp::YearBetween(y1, y2) => {
            parse_flexible_date(val).is_some_and(|(y, _, _)| y >= *y1 && y <= *y2)
        }
        CompareOp::In(list) => list.iter().any(|l| val == l.raw_text().trim()),
        CompareOp::Contains(sub) => val.to_lowercase().contains(&sub.to_lowercase()),
        CompareOp::StartsWith(pre) => val.to_lowercase().starts_with(&pre.to_lowercase()),
        CompareOp::EndsWith(suf) => val.to_lowercase().ends_with(&suf.to_lowercase()),
        CompareOp::IsEmpty | CompareOp::IsNotEmpty => false,
    }
}

fn compare_str_or_date_or_num(val: &str, lit: &Literal, want: std::cmp::Ordering) -> bool {
    if let (Some(dv), Some(dl)) = (parse_flexible_date(val), literal_to_ymd(lit)) {
        return dv.cmp(&dl) == want;
    }
    if let (Ok(nv), Some(nl)) = (val.parse::<f64>(), literal_to_f64(lit)) {
        if let Some(ord) = nv.partial_cmp(&nl) {
            return ord == want;
        }
    }
    let lit_s = lit.raw_text();
    val.cmp(lit_s.trim()) == want
}
