use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};

use arrow_select::concat::concat_batches;
use rf_io::{read_table, ColumnQuality, FileFormat, InferredType, LoadedTable, QualityReport};
use rf_security::{PathGuard, Policy, SecurityError};
use serde::{Deserialize, Serialize};

use crate::ast::{
    CleanRule, CommandAst, CompareOp, FilterExpr, JoinKind, OutputSpec, PipelineStep, SourceSpec,
    SplitMode, SplitSpec,
};
use crate::errors::{CommandLang, CoreError};
use crate::parser::parse_command;
use crate::schema::{resolve_ast_columns, resolve_or_error, validate_ast_types, ColumnMatch};

/// Validated, schema-bound execution plan ready for preview or atomic execution.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ValidatedPlan {
    pub ast: CommandAst,
    pub explanation: String,
    pub input_paths: Vec<PathBuf>,
    pub output_path: Option<PathBuf>,
    pub output_is_folder: bool,
    pub resolutions: Vec<ColumnMatch>,
    pub output_headers: Vec<String>,
    pub requires_large_export_confirmation: bool,
}

/// Loaded input datasets bound to a validated plan (secondary populated only for 2-table joins).
#[derive(Debug, Clone)]
pub struct PlannedInputs {
    pub primary: LoadedTable,
    pub secondary: Option<(LoadedTable, Vec<String>)>,
}

/// Generates a deterministic, localized explanation of the parsed AST
/// (`"I understand: ..."` or `"Saya paham: ..."`).
#[must_use]
pub fn explain_ast(ast: &CommandAst) -> String {
    let mut parts = Vec::new();

    match &ast.source {
        SourceSpec::File { path } => parts.push(match ast.lang {
            CommandLang::En => format!("Read '{path}'"),
            CommandLang::Id => format!("Baca '{path}'"),
        }),
        SourceSpec::Folder { path } => parts.push(match ast.lang {
            CommandLang::En => format!("Merge compatible files in folder '{path}'"),
            CommandLang::Id => format!("Gabung file sejenis dari folder '{path}'"),
        }),
        SourceSpec::Join {
            left,
            right,
            join_kind,
            keys,
        } => {
            let k_label = match join_kind {
                JoinKind::Inner => "inner join",
                JoinKind::Left => "left join",
            };
            let keys_str = keys.join(", ");
            parts.push(match ast.lang {
                CommandLang::En => format!("{k_label} '{left}' with '{right}' on [{keys_str}]"),
                CommandLang::Id => {
                    format!("{k_label} '{left}' dengan '{right}' berdasarkan [{keys_str}]")
                }
            });
        }
    }

    for step in &ast.steps {
        parts.push(explain_step(step, ast.lang));
    }

    if let Some(split) = &ast.split {
        parts.push(explain_split(split, ast.lang));
    }

    if let Some(OutputSpec {
        path,
        format,
        is_folder,
    }) = &ast.output
    {
        if *is_folder {
            parts.push(match ast.lang {
                CommandLang::En => format!("write separated files into folder '{path}/'"),
                CommandLang::Id => format!("tulis file terpisah ke dalam folder '{path}/'"),
            });
        } else {
            let fmt_upper = format.to_ascii_uppercase();
            parts.push(match ast.lang {
                CommandLang::En => format!("save as {fmt_upper} to '{path}'"),
                CommandLang::Id => format!("simpan sebagai {fmt_upper} ke '{path}'"),
            });
        }
    } else {
        parts.push(match ast.lang {
            CommandLang::En => "preview only (no output file)".to_owned(),
            CommandLang::Id => "pratinjau saja (tanpa file output)".to_owned(),
        });
    }

    let prefix = match ast.lang {
        CommandLang::En => "I understand: ",
        CommandLang::Id => "Saya paham: ",
    };

    format!("{prefix}{}.", parts.join("; "))
}

fn explain_split(split: &SplitSpec, lang: CommandLang) -> String {
    match &split.mode {
        SplitMode::Column { column } => match lang {
            CommandLang::En => format!("split by column '{column}'"),
            CommandLang::Id => format!("pisah berdasarkan kolom '{column}'"),
        },
        SplitMode::YearRange { column, start, end } => match (lang, start, end) {
            (CommandLang::En, Some(a), Some(b)) => {
                format!("split by year({column}) from {a} to {b}")
            }
            (CommandLang::Id, Some(a), Some(b)) => {
                format!("pisah berdasarkan tahun({column}) dari {a} sampai {b}")
            }
            (CommandLang::En, _, _) => format!("split by year({column})"),
            (CommandLang::Id, _, _) => format!("pisah berdasarkan tahun({column})"),
        },
        SplitMode::ChunkRows { rows } => match lang {
            CommandLang::En => format!("split into chunks of {rows} rows"),
            CommandLang::Id => format!("pisah per {rows} baris"),
        },
    }
}

fn explain_step(step: &PipelineStep, lang: CommandLang) -> String {
    match step {
        PipelineStep::Filter { expr } => {
            let rendered = explain_filter(expr, lang);
            match lang {
                CommandLang::En => format!("keep rows where {rendered}"),
                CommandLang::Id => format!("ambil baris di mana {rendered}"),
            }
        }
        PipelineStep::KeepColumns { columns } => {
            let joined = columns.join(", ");
            match lang {
                CommandLang::En => format!("keep only columns [{joined}]"),
                CommandLang::Id => format!("simpan hanya kolom [{joined}]"),
            }
        }
        PipelineStep::DropColumns { columns } => {
            let joined = columns.join(", ");
            match lang {
                CommandLang::En => format!("drop columns [{joined}]"),
                CommandLang::Id => format!("hapus kolom [{joined}]"),
            }
        }
        PipelineStep::RenameColumns { mappings } => {
            let pairs = mappings
                .iter()
                .map(|m| format!("{} -> {}", m.from, m.to))
                .collect::<Vec<_>>()
                .join(", ");
            match lang {
                CommandLang::En => format!("rename columns ({pairs})"),
                CommandLang::Id => format!("ubah nama kolom ({pairs})"),
            }
        }
        PipelineStep::Deduplicate { keys } => {
            if keys.is_empty() {
                match lang {
                    CommandLang::En => "remove duplicate rows (all columns)".to_owned(),
                    CommandLang::Id => "hapus baris duplikat (semua kolom)".to_owned(),
                }
            } else {
                let joined = keys.join(", ");
                match lang {
                    CommandLang::En => format!("remove duplicates by [{joined}]"),
                    CommandLang::Id => format!("hapus duplikat berdasarkan [{joined}]"),
                }
            }
        }
        PipelineStep::Clean { rules } => {
            let items: Vec<String> = rules
                .iter()
                .map(|r| match (lang, r) {
                    (CommandLang::En, CleanRule::TrimAll) => "trim all columns".to_owned(),
                    (CommandLang::Id, CleanRule::TrimAll) => "rapikan spasi semua kolom".to_owned(),
                    (_, CleanRule::TrimColumn { column }) => format!("trim({column})"),
                    (_, CleanRule::Lowercase { column }) => format!("lower({column})"),
                    (_, CleanRule::Uppercase { column }) => format!("upper({column})"),
                    (_, CleanRule::Titlecase { column }) => format!("title({column})"),
                    (CommandLang::En, CleanRule::NormalizeDate { column }) => {
                        format!("normalize date({column})")
                    }
                    (CommandLang::Id, CleanRule::NormalizeDate { column }) => {
                        format!("samakan tanggal({column})")
                    }
                    (CommandLang::En, CleanRule::NormalizeNumber { column }) => {
                        format!("normalize number({column})")
                    }
                    (CommandLang::Id, CleanRule::NormalizeNumber { column }) => {
                        format!("samakan angka({column})")
                    }
                    (_, CleanRule::FillEmpty { column, value }) => {
                        format!("fill empty {column} -> \"{value}\"")
                    }
                })
                .collect();
            match lang {
                CommandLang::En => format!("clean [{}]", items.join(", ")),
                CommandLang::Id => format!("rapikan [{}]", items.join(", ")),
            }
        }
        PipelineStep::Summarize { aggs, group_by } => {
            let agg_list = aggs
                .iter()
                .map(|a| match &a.column {
                    Some(c) => format!("{}({c})", a.func.as_str()),
                    None => format!("{}(*)", a.func.as_str()),
                })
                .collect::<Vec<_>>()
                .join(", ");
            let grp_list = group_by
                .iter()
                .map(|g| match g.period {
                    Some(p) => format!("{}({})", p.as_str(), g.column),
                    None => g.column.clone(),
                })
                .collect::<Vec<_>>()
                .join(", ");
            if group_by.is_empty() {
                match lang {
                    CommandLang::En => format!("summarize [{agg_list}]"),
                    CommandLang::Id => format!("ringkas [{agg_list}]"),
                }
            } else {
                match lang {
                    CommandLang::En => format!("summarize [{agg_list}] by [{grp_list}]"),
                    CommandLang::Id => format!("ringkas [{agg_list}] per [{grp_list}]"),
                }
            }
        }
        PipelineStep::Sort { keys } => {
            let list = keys
                .iter()
                .map(|k| {
                    let dir = match (lang, k.descending) {
                        (CommandLang::En, true) => "desc",
                        (CommandLang::En, false) => "asc",
                        (CommandLang::Id, true) => "turun",
                        (CommandLang::Id, false) => "naik",
                    };
                    format!("{} {dir}", k.column)
                })
                .collect::<Vec<_>>()
                .join(", ");
            match lang {
                CommandLang::En => format!("sort by [{list}]"),
                CommandLang::Id => format!("urutkan menurut [{list}]"),
            }
        }
    }
}

fn explain_filter(expr: &FilterExpr, lang: CommandLang) -> String {
    match expr {
        FilterExpr::And(items) => {
            let sep = match lang {
                CommandLang::En => " and ",
                CommandLang::Id => " dan ",
            };
            items
                .iter()
                .map(|e| match e {
                    FilterExpr::Or(_) => format!("({})", explain_filter(e, lang)),
                    _ => explain_filter(e, lang),
                })
                .collect::<Vec<_>>()
                .join(sep)
        }
        FilterExpr::Or(items) => {
            let sep = match lang {
                CommandLang::En => " or ",
                CommandLang::Id => " atau ",
            };
            items
                .iter()
                .map(|e| explain_filter(e, lang))
                .collect::<Vec<_>>()
                .join(sep)
        }
        FilterExpr::Not(inner) => match lang {
            CommandLang::En => format!("not ({})", explain_filter(inner, lang)),
            CommandLang::Id => format!("bukan ({})", explain_filter(inner, lang)),
        },
        FilterExpr::Predicate(pred) => {
            let col = &pred.column;
            match &pred.op {
                CompareOp::Eq(v) => format!("{col} = {}", v.display_text()),
                CompareOp::Ne(v) => format!("{col} != {}", v.display_text()),
                CompareOp::Gt(v) => format!("{col} > {}", v.display_text()),
                CompareOp::Lt(v) => format!("{col} < {}", v.display_text()),
                CompareOp::Ge(v) => format!("{col} >= {}", v.display_text()),
                CompareOp::Le(v) => format!("{col} <= {}", v.display_text()),
                CompareOp::Contains(s) => match lang {
                    CommandLang::En => format!("{col} contains \"{s}\""),
                    CommandLang::Id => format!("{col} mengandung \"{s}\""),
                },
                CompareOp::StartsWith(s) => match lang {
                    CommandLang::En => format!("{col} starts with \"{s}\""),
                    CommandLang::Id => format!("{col} diawali \"{s}\""),
                },
                CompareOp::EndsWith(s) => match lang {
                    CommandLang::En => format!("{col} ends with \"{s}\""),
                    CommandLang::Id => format!("{col} diakhiri \"{s}\""),
                },
                CompareOp::IsEmpty => match lang {
                    CommandLang::En => format!("{col} is empty"),
                    CommandLang::Id => format!("{col} kosong"),
                },
                CompareOp::IsNotEmpty => match lang {
                    CommandLang::En => format!("{col} is not empty"),
                    CommandLang::Id => format!("{col} tidak kosong"),
                },
                CompareOp::In(list) => {
                    let vals = list
                        .iter()
                        .map(crate::ast::Literal::display_text)
                        .collect::<Vec<_>>()
                        .join(", ");
                    match lang {
                        CommandLang::En => format!("{col} in [{vals}]"),
                        CommandLang::Id => format!("{col} dalam [{vals}]"),
                    }
                }
                CompareOp::Between(a, b) => match lang {
                    CommandLang::En => {
                        format!(
                            "{col} between {} and {}",
                            a.display_text(),
                            b.display_text()
                        )
                    }
                    CommandLang::Id => {
                        format!("{col} antara {} dan {}", a.display_text(), b.display_text())
                    }
                },
                CompareOp::YearBetween(y1, y2) => match lang {
                    CommandLang::En => format!("year({col}) in {y1}..{y2}"),
                    CommandLang::Id => format!("tahun({col}) pada {y1}..{y2}"),
                },
            }
        }
    }
}

/// Parses, security-checks, loads input dataset(s), and binds/validates the command AST.
pub fn build_plan(
    raw_command: &str,
    lang: CommandLang,
    policy: &Policy,
    guard: &PathGuard,
    confirmed_columns: &HashMap<String, String>,
    for_execution: bool,
) -> Result<(ValidatedPlan, PlannedInputs), CoreError> {
    let ast = parse_command(raw_command, lang)?;
    build_plan_from_ast(&ast, policy, guard, confirmed_columns, for_execution)
}

/// Security-checks, loads input dataset(s), and binds/validates a pre-parsed canonical `CommandAst`.
pub fn build_plan_from_ast(
    ast: &CommandAst,
    policy: &Policy,
    guard: &PathGuard,
    confirmed_columns: &HashMap<String, String>,
    for_execution: bool,
) -> Result<(ValidatedPlan, PlannedInputs), CoreError> {
    let lang = ast.lang;
    let perms = policy.active_permissions();
    if !perms.can_preview {
        return Err(CoreError::Security(SecurityError::PolicyInvalid(format!(
            "role '{}' cannot preview datasets",
            policy.roles.active_role.as_str()
        ))));
    }

    if for_execution && ast.output.is_none() {
        return Err(CoreError::Validation(match lang {
            CommandLang::En => {
                "Execution requires an output clause (e.g., `save to \"output.xlsx\"`).".to_owned()
            }
            CommandLang::Id => {
                "Eksekusi membutuhkan klausa output (misal, `simpan ke \"hasil.xlsx\"`).".to_owned()
            }
        }));
    }

    if for_execution && ast.output.is_some() && !perms.can_export {
        return Err(CoreError::Security(SecurityError::PolicyInvalid(format!(
            "role '{}' does not have export permission",
            policy.roles.active_role.as_str()
        ))));
    }

    if ast.output.as_ref().is_some_and(|o| o.is_folder) && ast.split.is_none() {
        return Err(CoreError::Validation(match lang {
            CommandLang::En => {
                "`into folder <name>` can only be used together with a `split` operation."
                    .to_owned()
            }
            CommandLang::Id => {
                "`jadi folder <nama>` hanya dapat digunakan bersama operasi `pisah`.".to_owned()
            }
        }));
    }

    let (resolved_output, output_is_folder) = if let Some(out) = &ast.output {
        if out.is_folder {
            let folder_path = guard.validate_single_output_subdir(&out.path)?;
            (Some(folder_path), true)
        } else {
            let candidate = resolve_guarded_output_path(&out.path, policy, guard)?;
            let fmt = FileFormat::from_path(&candidate)?;
            if ast.split.is_some() && fmt != FileFormat::Xlsx {
                return Err(CoreError::Validation(match lang {
                    CommandLang::En => {
                        "Multi-sheet split into a single file requires an `.xlsx` output path (or use `into folder <name>`)."
                            .to_owned()
                    }
                    CommandLang::Id => {
                        "Pisah menjadi satu file membutuhkan ekstensi `.xlsx` (atau gunakan `jadi folder <nama>`)."
                            .to_owned()
                    }
                }));
            }
            let ext_allowed = policy
                .files
                .allowed_write
                .iter()
                .any(|e| e.trim_start_matches('.').eq_ignore_ascii_case(fmt.as_str()));
            if !ext_allowed {
                return Err(CoreError::Security(SecurityError::PolicyInvalid(format!(
                    "output format '.{}' is not allowed by policy.files.allowed_write",
                    fmt.as_str()
                ))));
            }
            (Some(candidate), false)
        }
    } else {
        (None, false)
    };

    let (inputs, combined_quality, input_paths, right_key_resolutions) = match &ast.source {
        SourceSpec::File { path: raw_src } => {
            let resolved_input = resolve_guarded_input_path(raw_src, policy, guard)?;
            let loaded = read_table(&resolved_input, policy, guard, None)?;
            let q = loaded.quality.clone();
            (
                PlannedInputs {
                    primary: loaded,
                    secondary: None,
                },
                q,
                vec![resolved_input],
                Vec::new(),
            )
        }
        SourceSpec::Folder { path: raw_dir } => {
            let (merged, paths) = load_folder_tables(raw_dir, lang, policy, guard)?;
            let q = merged.quality.clone();
            (
                PlannedInputs {
                    primary: merged,
                    secondary: None,
                },
                q,
                paths,
                Vec::new(),
            )
        }
        SourceSpec::Join {
            left, right, keys, ..
        } => {
            let left_path = resolve_guarded_input_path(left, policy, guard)?;
            let right_path = resolve_guarded_input_path(right, policy, guard)?;
            let left_table = read_table(&left_path, policy, guard, None)?;
            let right_table = read_table(&right_path, policy, guard, None)?;

            let mut extra_res = Vec::new();
            let mut right_resolved_keys = Vec::with_capacity(keys.len());
            for key in keys {
                right_resolved_keys.push(resolve_or_error(
                    key,
                    &right_table.headers,
                    confirmed_columns,
                    lang,
                    &mut extra_res,
                )?);
            }

            let merged_q = combined_join_quality(&left_table, &right_table, &right_resolved_keys);
            (
                PlannedInputs {
                    primary: left_table,
                    secondary: Some((right_table, right_resolved_keys)),
                },
                merged_q,
                vec![left_path, right_path],
                extra_res,
            )
        }
    };

    let mut resolved_pipeline = resolve_ast_columns(ast, &combined_quality, confirmed_columns)?;
    validate_ast_types(&resolved_pipeline.ast, &combined_quality)?;

    let mut all_resolutions = right_key_resolutions;
    all_resolutions.append(&mut resolved_pipeline.resolutions);

    let explanation = explain_ast(&resolved_pipeline.ast);
    let total_in_rows =
        inputs.primary.total_rows() + inputs.secondary.as_ref().map_or(0, |(t, _)| t.total_rows());

    let plan = ValidatedPlan {
        ast: resolved_pipeline.ast,
        explanation,
        input_paths,
        output_path: resolved_output,
        output_is_folder,
        resolutions: all_resolutions,
        output_headers: resolved_pipeline.output_headers,
        requires_large_export_confirmation: total_in_rows
            > policy.export.require_confirmation_over_rows,
    };

    Ok((plan, inputs))
}

fn combined_join_quality(
    left: &LoadedTable,
    right: &LoadedTable,
    right_keys: &[String],
) -> QualityReport {
    let mut columns: Vec<ColumnQuality> = left.quality.columns.clone();
    let mut seen: std::collections::HashSet<String> =
        columns.iter().map(|c| c.name.clone()).collect();

    for cq in &right.quality.columns {
        if right_keys.iter().any(|k| k == &cq.name) {
            continue;
        }
        let mut renamed = cq.clone();
        if !seen.insert(renamed.name.clone()) {
            renamed.name = format!("right_{}", cq.name);
            seen.insert(renamed.name.clone());
        }
        columns.push(renamed);
    }

    QualityReport {
        row_count: left.quality.row_count,
        column_count: columns.len(),
        duplicate_row_count: left.quality.duplicate_row_count,
        columns,
        warnings: left.quality.warnings.clone(),
    }
}

fn load_folder_tables(
    raw_dir: &str,
    lang: CommandLang,
    policy: &Policy,
    guard: &PathGuard,
) -> Result<(LoadedTable, Vec<PathBuf>), CoreError> {
    let clean_raw = raw_dir.trim_end_matches(['/', '\\']);
    let dir_path = resolve_guarded_folder_path(clean_raw, policy)?;

    let mut candidate_files: Vec<PathBuf> = Vec::new();
    for entry_res in std::fs::read_dir(&dir_path)? {
        let entry = entry_res?;
        let file_type = entry.file_type()?;
        if !policy.files.allow_symlinks && file_type.is_symlink() {
            return Err(CoreError::Security(SecurityError::PathViolation(format!(
                "symlink rejected inside merge folder '{}'",
                entry.path().display()
            ))));
        }
        if !file_type.is_file() {
            continue;
        }
        let path = entry.path();
        let name = entry.file_name();
        if name.to_string_lossy().starts_with('.') {
            continue;
        }
        let validated = guard.validate_read_path(&path)?;
        candidate_files.push(validated);
    }
    candidate_files.sort();

    if candidate_files.is_empty() {
        return Err(CoreError::Validation(match lang {
            CommandLang::En => format!("Folder '{raw_dir}' contains no readable data files."),
            CommandLang::Id => {
                format!("Folder '{raw_dir}' tidak berisi file data yang bisa dibaca.")
            }
        }));
    }

    let mut merged: Option<LoadedTable> = None;
    let mut loaded_paths = Vec::with_capacity(candidate_files.len());

    for file_path in candidate_files {
        let next = read_table(&file_path, policy, guard, None)?;
        loaded_paths.push(file_path);

        match &mut merged {
            None => {
                merged = Some(next);
            }
            Some(base) => {
                if base.headers != next.headers {
                    return Err(CoreError::Validation(match lang {
                        CommandLang::En => format!(
                            "Folder merge schema mismatch: expected headers [{}], got [{}].",
                            base.headers.join(", "),
                            next.headers.join(", ")
                        ),
                        CommandLang::Id => format!(
                            "Skema kolom file dalam folder tidak sama: diharapkan [{}], ditemukan [{}].",
                            base.headers.join(", "),
                            next.headers.join(", ")
                        ),
                    }));
                }
                let next_total = base.quality.row_count + next.quality.row_count;
                if next_total > policy.limits.max_rows {
                    return Err(CoreError::Io(rf_io::IoError::RowLimitExceeded {
                        actual_rows: next_total,
                        max_rows: policy.limits.max_rows,
                    }));
                }
                let next_batches = if base.schema == next.schema {
                    next.batches
                } else {
                    let unified_fields: Vec<arrow_schema::Field> = base
                        .schema
                        .fields()
                        .iter()
                        .zip(next.schema.fields())
                        .map(|(bf, nf)| {
                            let dt = unify_arrow_type(bf.data_type(), nf.data_type());
                            arrow_schema::Field::new(bf.name(), dt, true)
                        })
                        .collect();
                    let unified_schema =
                        std::sync::Arc::new(arrow_schema::Schema::new(unified_fields));
                    base.schema = unified_schema.clone();
                    let mut rebasing = Vec::with_capacity(base.batches.len());
                    for b in base.batches.drain(..) {
                        rebasing.push(cast_batch_to_schema(&b, &unified_schema)?);
                    }
                    base.batches = rebasing;
                    let mut next_casted = Vec::with_capacity(next.batches.len());
                    for b in next.batches {
                        next_casted.push(cast_batch_to_schema(&b, &unified_schema)?);
                    }
                    next_casted
                };
                let mut combined_batches =
                    Vec::with_capacity(base.batches.len() + next_batches.len());
                combined_batches.append(&mut base.batches);
                combined_batches.extend(next_batches);
                let merged_batch =
                    concat_batches(&base.schema, &combined_batches).map_err(|e| {
                        CoreError::Execution(format!("folder merge concat failed: {e}"))
                    })?;
                base.batches = vec![merged_batch];
                base.quality.row_count = next_total;
                for (b_cq, n_cq) in base.quality.columns.iter_mut().zip(&next.quality.columns) {
                    b_cq.null_count += n_cq.null_count;
                    b_cq.non_null_count += n_cq.non_null_count;
                    b_cq.formula_like_count += n_cq.formula_like_count;
                    if b_cq.inferred_type != n_cq.inferred_type {
                        b_cq.inferred_type = InferredType::Mixed;
                    }
                }
            }
        }
    }

    let table = merged.ok_or_else(|| CoreError::Execution("empty merged folder".to_owned()))?;
    Ok((table, loaded_paths))
}

fn unify_arrow_type(
    a: &arrow_schema::DataType,
    b: &arrow_schema::DataType,
) -> arrow_schema::DataType {
    use arrow_schema::DataType;
    if a == b {
        return a.clone();
    }
    match (a, b) {
        (DataType::Int64, DataType::Float64) | (DataType::Float64, DataType::Int64) => {
            DataType::Float64
        }
        _ => DataType::Utf8,
    }
}

fn cast_batch_to_schema(
    batch: &arrow_array::RecordBatch,
    target: &std::sync::Arc<arrow_schema::Schema>,
) -> Result<arrow_array::RecordBatch, CoreError> {
    if batch.schema() == *target {
        return Ok(batch.clone());
    }
    let cols: Result<Vec<_>, _> = batch
        .columns()
        .iter()
        .zip(target.fields())
        .map(|(arr, field)| {
            if arr.data_type() == field.data_type() {
                Ok(arr.clone())
            } else {
                arrow_cast::cast(arr, field.data_type())
                    .map_err(|e| CoreError::Execution(format!("schema cast failed: {e}")))
            }
        })
        .collect();
    arrow_array::RecordBatch::try_new(target.clone(), cols?)
        .map_err(|e| CoreError::Execution(format!("schema batch rebuild failed: {e}")))
}

fn has_parent_dir(path: &Path) -> bool {
    path.components().any(|c| matches!(c, Component::ParentDir))
}

fn is_single_normal_filename(path: &Path) -> bool {
    let mut comps = path.components();
    matches!(
        (comps.next(), comps.next()),
        (Some(Component::Normal(_)), None)
    )
}

fn resolve_guarded_folder_path(raw: &str, policy: &Policy) -> Result<PathBuf, CoreError> {
    let candidate = Path::new(raw);
    if has_parent_dir(candidate) {
        return Err(CoreError::Security(SecurityError::PathViolation(format!(
            "folder path '{raw}' cannot contain '..'"
        ))));
    }
    if candidate.is_absolute() && candidate.is_dir() {
        let canon = std::fs::canonicalize(candidate)?;
        ensure_inside_input_dirs(&canon, policy)?;
        return Ok(canon);
    }
    if candidate.is_dir() {
        let canon = std::fs::canonicalize(candidate)?;
        ensure_inside_input_dirs(&canon, policy)?;
        return Ok(canon);
    }
    for dir in &policy.workspace.input_dirs {
        let joined = dir.join(candidate);
        if joined.is_dir() {
            let canon = std::fs::canonicalize(&joined)?;
            ensure_inside_input_dirs(&canon, policy)?;
            return Ok(canon);
        }
    }
    Err(CoreError::Security(SecurityError::PathViolation(format!(
        "merge folder '{raw}' was not found inside configured input_dirs"
    ))))
}

fn ensure_inside_input_dirs(canon: &Path, policy: &Policy) -> Result<(), CoreError> {
    for root in &policy.workspace.input_dirs {
        if let Ok(root_canon) = std::fs::canonicalize(root) {
            if canon.starts_with(&root_canon) {
                return Ok(());
            }
        }
    }
    Err(CoreError::Security(SecurityError::PathViolation(format!(
        "path '{}' is outside configured input_dirs",
        canon.display()
    ))))
}

fn resolve_guarded_input_path(
    raw: &str,
    policy: &Policy,
    guard: &PathGuard,
) -> Result<PathBuf, CoreError> {
    let candidate = Path::new(raw);
    if has_parent_dir(candidate) || candidate.is_absolute() {
        return Ok(guard.validate_read_path(candidate)?);
    }

    if candidate.exists() {
        return Ok(guard.validate_read_path(candidate)?);
    }

    for dir in &policy.workspace.input_dirs {
        let joined = dir.join(candidate);
        if joined.exists() {
            return Ok(guard.validate_read_path(&joined)?);
        }
    }

    Ok(guard.validate_read_path(candidate)?)
}

fn resolve_guarded_output_path(
    raw: &str,
    policy: &Policy,
    guard: &PathGuard,
) -> Result<PathBuf, CoreError> {
    let candidate = Path::new(raw);
    if has_parent_dir(candidate) {
        return Ok(guard.validate_write_path(candidate)?);
    }

    if !candidate.is_absolute() && is_single_normal_filename(candidate) {
        let joined = policy.workspace.output_dir.join(candidate);
        return Ok(guard.validate_write_path(&joined)?);
    }

    Ok(guard.validate_write_path(candidate)?)
}
