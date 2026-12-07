use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};

use rf_io::{read_table, FileFormat, LoadedTable};
use rf_security::{PathGuard, Policy, SecurityError};
use serde::{Deserialize, Serialize};

use crate::ast::{CommandAst, CompareOp, FilterExpr, OutputSpec, PipelineStep, SourceSpec};
use crate::errors::{CommandLang, CoreError};
use crate::parser::parse_command;
use crate::schema::{resolve_ast_columns, validate_ast_types, ColumnMatch};

/// Validated, schema-bound execution plan ready for preview or atomic execution.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ValidatedPlan {
    pub ast: CommandAst,
    pub explanation: String,
    pub input_path: PathBuf,
    pub output_path: Option<PathBuf>,
    pub resolutions: Vec<ColumnMatch>,
    pub output_headers: Vec<String>,
    pub requires_large_export_confirmation: bool,
}

/// Generates a deterministic, localized explanation of the parsed AST
/// (`"I understand: ..."` or `"Saya paham: ..."`).
#[must_use]
pub fn explain_ast(ast: &CommandAst) -> String {
    let mut parts = Vec::new();

    let SourceSpec::File { path } = &ast.source;
    parts.push(match ast.lang {
        CommandLang::En => format!("Read '{path}'"),
        CommandLang::Id => format!("Baca '{path}'"),
    });

    for step in &ast.steps {
        parts.push(explain_step(step, ast.lang));
    }

    if let Some(OutputSpec { path, format }) = &ast.output {
        let fmt_upper = format.to_ascii_uppercase();
        parts.push(match ast.lang {
            CommandLang::En => format!("save as {fmt_upper} to '{path}'"),
            CommandLang::Id => format!("simpan sebagai {fmt_upper} ke '{path}'"),
        });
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

/// Parses, security-checks, loads the input dataset, and binds/validates the command AST.
pub fn build_plan(
    raw_command: &str,
    lang: CommandLang,
    policy: &Policy,
    guard: &PathGuard,
    confirmed_columns: &HashMap<String, String>,
    for_execution: bool,
) -> Result<(ValidatedPlan, LoadedTable), CoreError> {
    let perms = policy.active_permissions();
    if !perms.can_preview {
        return Err(CoreError::Security(SecurityError::PolicyInvalid(format!(
            "role '{}' cannot preview datasets",
            policy.roles.active_role.as_str()
        ))));
    }

    let ast = parse_command(raw_command, lang)?;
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

    let SourceSpec::File { path: raw_src } = &ast.source;
    let resolved_input = resolve_guarded_input_path(raw_src, policy, guard)?;

    let resolved_output = if let Some(OutputSpec { path: raw_out, .. }) = &ast.output {
        let candidate = resolve_guarded_output_path(raw_out, policy, guard)?;
        let fmt = FileFormat::from_path(&candidate)?;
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
        Some(candidate)
    } else {
        None
    };

    let loaded = read_table(&resolved_input, policy, guard, None)?;
    let resolved_pipeline = resolve_ast_columns(&ast, &loaded.quality, confirmed_columns)?;
    validate_ast_types(&resolved_pipeline.ast, &loaded.quality)?;

    let explanation = explain_ast(&resolved_pipeline.ast);
    let plan = ValidatedPlan {
        ast: resolved_pipeline.ast,
        explanation,
        input_path: resolved_input,
        output_path: resolved_output,
        resolutions: resolved_pipeline.resolutions,
        output_headers: resolved_pipeline.output_headers,
        requires_large_export_confirmation: loaded.total_rows()
            > policy.export.require_confirmation_over_rows,
    };

    Ok((plan, loaded))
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

fn resolve_guarded_input_path(
    raw: &str,
    policy: &Policy,
    guard: &PathGuard,
) -> Result<PathBuf, CoreError> {
    let candidate = Path::new(raw);
    if has_parent_dir(candidate) {
        // Let PathGuard fail loudly with PathViolation/Io rather than joining onto input_dirs.
        return Ok(guard.validate_read_path(candidate)?);
    }

    if candidate.is_absolute() || !is_single_normal_filename(candidate) {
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

    // Fallback to direct guard call so standard IO / PathViolation error surfaces.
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
