use std::fs::File;
use std::io::BufWriter;
use std::path::{Path, PathBuf};

use arrow_array::{Array, BooleanArray, Date32Array, Float64Array, Int64Array, RecordBatch};
use arrow_cast::display::array_value_to_string;
use arrow_schema::DataType;
use jiff::{civil::Date, Span, Timestamp};
use parquet::arrow::ArrowWriter;
use parquet::file::properties::WriterProperties;
use rf_security::{PathGuard, Policy};
use rust_xlsxwriter::{DocProperties, ExcelDateTime, Format, Workbook, Worksheet};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tempfile::NamedTempFile;

use crate::errors::IoError;
use crate::inspect::FileFormat;
use crate::quality::sanitize_formula_cell;
use crate::read::LoadedTable;

const EXCEL_MAX_DATA_ROWS_PER_SHEET: usize = 1_048_575; // 1 header + 1,048,575 data = 1,048,576 Excel limit
const UNIX_EPOCH_DATE: Date = Date::constant(1970, 1, 1);

/// Execution metadata written to `"Process Notes"` and hidden `"_rf_watermark"` sheets in `.xlsx` outputs.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProcessNotes {
    pub command: String,
    pub input_files: Vec<String>,
    pub rows_in: u64,
    pub rows_out: u64,
    pub duration_ms: u64,
    pub timestamp_utc: String,
    #[serde(default)]
    pub job_id: String,
    #[serde(default)]
    pub role: String,
    #[serde(default)]
    pub command_hash: String,
    #[serde(default)]
    pub watermark_enabled: bool,
}

impl ProcessNotes {
    #[must_use]
    pub fn new(
        command: impl Into<String>,
        input_files: Vec<String>,
        rows_in: u64,
        rows_out: u64,
    ) -> Self {
        let cmd_str = command.into();
        let timestamp_utc = Timestamp::now().to_string();
        let command_hash = sha256_hex(cmd_str.as_bytes());
        let job_seed = format!("{timestamp_utc}|{command_hash}|{rows_in}|{rows_out}");
        let job_id = format!("rf-{}", &sha256_hex(job_seed.as_bytes())[..16]);

        Self {
            command: cmd_str,
            input_files,
            rows_in,
            rows_out,
            duration_ms: 0,
            timestamp_utc,
            job_id,
            role: "operator".to_owned(),
            command_hash,
            watermark_enabled: false,
        }
    }

    /// Attaches active RBAC role and watermark toggle from `Policy`.
    #[must_use]
    pub fn with_security_context(
        mut self,
        role: impl Into<String>,
        watermark_enabled: bool,
    ) -> Self {
        self.role = role.into();
        self.watermark_enabled = watermark_enabled;
        self
    }
}

fn sha256_hex(data: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(data);
    hex::encode(hasher.finalize())
}

/// Summary returned after an atomic write succeeds.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WriteSummary {
    pub output_path: PathBuf,
    pub format: String,
    pub rows_written: u64,
    pub sheets_written: usize,
    pub sanitized_cells: u64,
}

/// Atomically writes a `LoadedTable` to CSV, TSV, XLSX, or Parquet inside `output_dir`.
///
/// Enforces:
/// - `PathGuard::validate_write_path` (confinement inside `output_dir`, no symlinks/UNC/device names)
/// - Role export permissions (`can_export` & `max_export_rows`) and `limits.max_output_rows`
/// - Spreadsheet formula injection sanitization (`'=` etc.) on CSV/TSV/XLSX string cells and headers
/// - Atomic temp-file write + rename (aborted/failed writes leave zero partial output files)
pub fn write_table(
    table: &LoadedTable,
    output_path: &Path,
    policy: &Policy,
    guard: &PathGuard,
    notes: &ProcessNotes,
) -> Result<WriteSummary, IoError> {
    let canonical_out = guard.validate_write_path(output_path)?;
    let format = FileFormat::from_path(&canonical_out)?;
    let rows_out = table.total_rows();
    validate_export_policy(rows_out, format, policy)?;

    match format {
        FileFormat::Csv => write_delimited_atomic(table, &canonical_out, b',', FileFormat::Csv),
        FileFormat::Tsv => write_delimited_atomic(table, &canonical_out, b'\t', FileFormat::Tsv),
        FileFormat::Xlsx => write_xlsx_atomic(table, &canonical_out, notes),
        FileFormat::Parquet => write_parquet_atomic(table, &canonical_out),
    }
}

/// Atomically writes multiple named tables into one `.xlsx` workbook (each group as a formatted sheet)
/// plus a `"Process Notes"` sheet.
pub fn write_multi_sheet_xlsx(
    sheets: &[(String, LoadedTable)],
    output_path: &Path,
    policy: &Policy,
    guard: &PathGuard,
    notes: &ProcessNotes,
) -> Result<WriteSummary, IoError> {
    let canonical_out = guard.validate_write_path(output_path)?;
    let format = FileFormat::from_path(&canonical_out)?;
    if format != FileFormat::Xlsx {
        return Err(IoError::UnsupportedFormat(format!(
            "multi-sheet split requires .xlsx output, got '.{}'",
            format.as_str()
        )));
    }

    let total_rows: u64 = sheets.iter().map(|(_, t)| t.total_rows()).sum();
    validate_export_policy(total_rows, format, policy)?;

    let parent = canonical_out.parent().ok_or_else(|| {
        IoError::InvalidInput("output path must have a parent directory".to_owned())
    })?;
    let temp = NamedTempFile::new_in(parent)?;
    let temp_path = temp.into_temp_path();

    let mut workbook = Workbook::new();
    let header_fmt = Format::new().set_bold();
    let date_fmt = Format::new().set_num_format("yyyy-mm-dd");
    let int_fmt = Format::new().set_num_format("#,##0");
    let float_fmt = Format::new().set_num_format("#,##0.##");

    let mut sanitized_cells: u64 = 0;
    let mut used_names = std::collections::HashSet::new();
    used_names.insert("process notes".to_owned());
    let mut total_sheets_written: usize = 0;

    if sheets.is_empty() {
        let ws = workbook.add_worksheet();
        ws.set_name("Empty")
            .map_err(|e| IoError::Xlsx(e.to_string()))?;
        total_sheets_written = 1;
    } else {
        for (raw_name, table) in sheets {
            let base_name = unique_xlsx_sheet_name(raw_name, &mut used_names);
            let mut part_idx: usize = 1;
            let mut sheet_row_idx: u32 = 1;
            let num_cols = table.headers.len();
            let mut col_widths: Vec<f64> = vec![10.0; num_cols];

            let mut worksheet = workbook.add_worksheet();
            worksheet
                .set_name(&base_name)
                .map_err(|e| IoError::Xlsx(e.to_string()))?;
            total_sheets_written += 1;
            sanitized_cells +=
                init_sheet_headers(worksheet, &table.headers, &header_fmt, &mut col_widths)?;

            for batch in &table.batches {
                for r in 0..batch.num_rows() {
                    if sheet_row_idx as usize > EXCEL_MAX_DATA_ROWS_PER_SHEET {
                        finalize_sheet(worksheet, sheet_row_idx - 1, &col_widths)?;
                        part_idx += 1;
                        let part_name = unique_xlsx_sheet_name(
                            &format!("{base_name}_{part_idx}"),
                            &mut used_names,
                        );
                        worksheet = workbook.add_worksheet();
                        worksheet
                            .set_name(&part_name)
                            .map_err(|e| IoError::Xlsx(e.to_string()))?;
                        total_sheets_written += 1;
                        col_widths.fill(10.0);
                        sanitized_cells += init_sheet_headers(
                            worksheet,
                            &table.headers,
                            &header_fmt,
                            &mut col_widths,
                        )?;
                        sheet_row_idx = 1;
                    }

                    sanitized_cells += write_batch_row_to_xlsx(
                        worksheet,
                        batch,
                        r,
                        sheet_row_idx,
                        &date_fmt,
                        &int_fmt,
                        &float_fmt,
                        &mut col_widths,
                    )?;
                    sheet_row_idx += 1;
                }
            }

            let last_data_row = sheet_row_idx.saturating_sub(1);
            finalize_sheet(worksheet, last_data_row, &col_widths)?;
        }
    }

    write_process_notes_sheet(&mut workbook, notes, sanitized_cells, &header_fmt)?;
    write_watermark_if_enabled(&mut workbook, notes)?;
    workbook
        .save(&temp_path)
        .map_err(|e| IoError::Xlsx(e.to_string()))?;

    let _ = File::open(&temp_path)?;
    temp_path
        .persist(&canonical_out)
        .map_err(|e| IoError::Io(e.error))?;

    Ok(WriteSummary {
        output_path: canonical_out,
        format: FileFormat::Xlsx.as_str().to_owned(),
        rows_written: total_rows,
        sheets_written: total_sheets_written,
        sanitized_cells,
    })
}

/// Atomically writes one file per split group inside a single sanitized subfolder under `output_dir`.
pub fn write_split_folder(
    groups: &[(String, LoadedTable)],
    folder_name: &str,
    format: FileFormat,
    policy: &Policy,
    guard: &PathGuard,
    notes: &ProcessNotes,
) -> Result<Vec<WriteSummary>, IoError> {
    let folder_path = guard.validate_single_output_subdir(folder_name)?;
    let total_rows: u64 = groups.iter().map(|(_, t)| t.total_rows()).sum();
    validate_export_policy(total_rows, format, policy)?;

    std::fs::create_dir_all(&folder_path)?;
    let ext = format.as_str();
    let mut used_stems = std::collections::HashSet::new();
    let mut summaries = Vec::with_capacity(groups.len());

    for (idx, (raw_group, table)) in groups.iter().enumerate() {
        let stem = unique_file_stem(raw_group, idx + 1, &mut used_stems);
        let file_path = folder_path.join(format!("{stem}.{ext}"));
        let mut group_notes = notes.clone();
        group_notes.rows_out = table.total_rows();
        let summary = write_table(table, &file_path, policy, guard, &group_notes)?;
        summaries.push(summary);
    }

    Ok(summaries)
}

fn validate_export_policy(
    rows_out: u64,
    format: FileFormat,
    policy: &Policy,
) -> Result<(), IoError> {
    let allowed = policy.files.allowed_write.iter().any(|item| {
        item.trim_start_matches('.')
            .eq_ignore_ascii_case(format.as_str())
    });
    if !allowed {
        return Err(IoError::UnsupportedFormat(format!(
            "format '{}' is not enabled in policy.files.allowed_write",
            format.as_str()
        )));
    }

    let perms = policy.active_permissions();
    if !perms.can_export {
        return Err(IoError::ExportDenied(format!(
            "active role '{}' is not permitted to export files",
            policy.roles.active_role.as_str()
        )));
    }

    if rows_out > perms.max_export_rows {
        return Err(IoError::ExportDenied(format!(
            "output row count ({rows_out}) exceeds role '{}' max_export_rows ({})",
            policy.roles.active_role.as_str(),
            perms.max_export_rows
        )));
    }
    if rows_out > policy.limits.max_output_rows {
        return Err(IoError::RowLimitExceeded {
            actual_rows: rows_out,
            max_rows: policy.limits.max_output_rows,
        });
    }
    Ok(())
}

fn unique_xlsx_sheet_name(raw: &str, used: &mut std::collections::HashSet<String>) -> String {
    let cleaned: String = raw
        .trim()
        .chars()
        .map(|c| {
            if matches!(c, '[' | ']' | '*' | '?' | '/' | '\\' | ':') || c.is_control() {
                '_'
            } else {
                c
            }
        })
        .collect();
    let trimmed = cleaned.trim_matches('\'').trim();
    let base = if trimmed.is_empty() {
        "Group".to_owned()
    } else {
        trimmed.chars().take(26).collect()
    };

    let mut candidate = base.clone();
    let mut suffix = 2usize;
    while !used.insert(candidate.to_ascii_lowercase()) {
        let tag = format!("_{suffix}");
        let prefix_len = 31_usize.saturating_sub(tag.len());
        let prefix: String = base.chars().take(prefix_len).collect();
        candidate = format!("{prefix}{tag}");
        suffix += 1;
    }
    candidate
}

fn unique_file_stem(
    raw: &str,
    fallback_idx: usize,
    used: &mut std::collections::HashSet<String>,
) -> String {
    let mut cleaned: String = raw
        .trim()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '_' | '-') {
                c
            } else {
                '_'
            }
        })
        .collect();
    while cleaned.contains("__") {
        cleaned = cleaned.replace("__", "_");
    }
    let cleaned = cleaned.trim_matches('_').to_owned();
    let base = if cleaned.is_empty() {
        format!("group_{fallback_idx}")
    } else {
        cleaned.chars().take(64).collect()
    };

    let mut candidate = base.clone();
    let mut suffix = 2usize;
    while !used.insert(candidate.to_ascii_lowercase()) {
        candidate = format!("{base}_{suffix}");
        suffix += 1;
    }
    candidate
}

fn write_delimited_atomic(
    table: &LoadedTable,
    canonical_out: &Path,
    delimiter: u8,
    format: FileFormat,
) -> Result<WriteSummary, IoError> {
    let parent = canonical_out.parent().ok_or_else(|| {
        IoError::InvalidInput("output path must have a parent directory".to_owned())
    })?;
    let temp = NamedTempFile::new_in(parent)?;
    let mut sanitized_cells: u64 = 0;

    {
        let writer_io = BufWriter::new(temp.as_file());
        let mut csv_writer = csv::WriterBuilder::new()
            .delimiter(delimiter)
            .from_writer(writer_io);

        let sanitized_headers: Vec<String> = table
            .headers
            .iter()
            .map(|h| {
                let s = sanitize_formula_cell(h);
                if s != *h {
                    sanitized_cells += 1;
                }
                s
            })
            .collect();
        csv_writer
            .write_record(&sanitized_headers)
            .map_err(|e| IoError::Csv(e.to_string()))?;

        for batch in &table.batches {
            for row_idx in 0..batch.num_rows() {
                let mut record = Vec::with_capacity(batch.num_columns());
                for col_idx in 0..batch.num_columns() {
                    let col = batch.column(col_idx);
                    if col.is_null(row_idx) {
                        record.push(String::new());
                    } else {
                        let raw = array_value_to_string(col.as_ref(), row_idx)
                            .map_err(|e| IoError::Arrow(e.to_string()))?;
                        let safe = sanitize_formula_cell(&raw);
                        if safe != raw {
                            sanitized_cells += 1;
                        }
                        record.push(safe);
                    }
                }
                csv_writer
                    .write_record(&record)
                    .map_err(|e| IoError::Csv(e.to_string()))?;
            }
        }
        csv_writer
            .flush()
            .map_err(|e| IoError::Csv(e.to_string()))?;
    }

    temp.persist(canonical_out)
        .map_err(|e| IoError::Io(e.error))?;

    Ok(WriteSummary {
        output_path: canonical_out.to_path_buf(),
        format: format.as_str().to_owned(),
        rows_written: table.total_rows(),
        sheets_written: 0,
        sanitized_cells,
    })
}

fn write_parquet_atomic(
    table: &LoadedTable,
    canonical_out: &Path,
) -> Result<WriteSummary, IoError> {
    let parent = canonical_out.parent().ok_or_else(|| {
        IoError::InvalidInput("output path must have a parent directory".to_owned())
    })?;
    let temp = NamedTempFile::new_in(parent)?;

    {
        let file_clone = temp.as_file().try_clone()?;
        let props = WriterProperties::builder().build();
        let mut writer = ArrowWriter::try_new(file_clone, table.schema.clone(), Some(props))
            .map_err(|e| IoError::Parquet(e.to_string()))?;

        for batch in &table.batches {
            writer
                .write(batch)
                .map_err(|e| IoError::Parquet(e.to_string()))?;
        }
        writer
            .close()
            .map_err(|e| IoError::Parquet(e.to_string()))?;
    }

    temp.persist(canonical_out)
        .map_err(|e| IoError::Io(e.error))?;

    Ok(WriteSummary {
        output_path: canonical_out.to_path_buf(),
        format: FileFormat::Parquet.as_str().to_owned(),
        rows_written: table.total_rows(),
        sheets_written: 0,
        sanitized_cells: 0,
    })
}

fn write_xlsx_atomic(
    table: &LoadedTable,
    canonical_out: &Path,
    notes: &ProcessNotes,
) -> Result<WriteSummary, IoError> {
    let parent = canonical_out.parent().ok_or_else(|| {
        IoError::InvalidInput("output path must have a parent directory".to_owned())
    })?;
    let temp = NamedTempFile::new_in(parent)?;
    let temp_path = temp.into_temp_path();

    let mut workbook = Workbook::new();
    let header_fmt = Format::new().set_bold();
    let date_fmt = Format::new().set_num_format("yyyy-mm-dd");
    let int_fmt = Format::new().set_num_format("#,##0");
    let float_fmt = Format::new().set_num_format("#,##0.##");

    let mut sanitized_cells: u64 = 0;
    let num_cols = table.headers.len();

    let mut sheet_index: usize = 1;
    let mut sheet_row_idx: u32 = 1; // row 0 is header
    let mut col_widths: Vec<f64> = vec![10.0; num_cols];

    let mut worksheet = workbook.add_worksheet();
    worksheet
        .set_name("Data")
        .map_err(|e| IoError::Xlsx(e.to_string()))?;
    sanitized_cells += init_sheet_headers(worksheet, &table.headers, &header_fmt, &mut col_widths)?;

    for batch in &table.batches {
        for r in 0..batch.num_rows() {
            if sheet_row_idx as usize > EXCEL_MAX_DATA_ROWS_PER_SHEET {
                finalize_sheet(worksheet, sheet_row_idx - 1, &col_widths)?;
                sheet_index += 1;
                worksheet = workbook.add_worksheet();
                worksheet
                    .set_name(format!("Data_{sheet_index}"))
                    .map_err(|e| IoError::Xlsx(e.to_string()))?;
                col_widths.fill(10.0);
                sanitized_cells +=
                    init_sheet_headers(worksheet, &table.headers, &header_fmt, &mut col_widths)?;
                sheet_row_idx = 1;
            }

            sanitized_cells += write_batch_row_to_xlsx(
                worksheet,
                batch,
                r,
                sheet_row_idx,
                &date_fmt,
                &int_fmt,
                &float_fmt,
                &mut col_widths,
            )?;
            sheet_row_idx += 1;
        }
    }

    let last_data_row = sheet_row_idx.saturating_sub(1);
    finalize_sheet(worksheet, last_data_row, &col_widths)?;

    write_process_notes_sheet(&mut workbook, notes, sanitized_cells, &header_fmt)?;
    write_watermark_if_enabled(&mut workbook, notes)?;

    workbook
        .save(&temp_path)
        .map_err(|e| IoError::Xlsx(e.to_string()))?;

    // Verify written file can be opened back cleanly before promoting into final output path.
    let _ = File::open(&temp_path)?;
    temp_path
        .persist(canonical_out)
        .map_err(|e| IoError::Io(e.error))?;

    Ok(WriteSummary {
        output_path: canonical_out.to_path_buf(),
        format: FileFormat::Xlsx.as_str().to_owned(),
        rows_written: table.total_rows(),
        sheets_written: sheet_index,
        sanitized_cells,
    })
}

fn init_sheet_headers(
    worksheet: &mut Worksheet,
    headers: &[String],
    header_fmt: &Format,
    col_widths: &mut [f64],
) -> Result<u64, IoError> {
    let mut sanitized = 0u64;
    worksheet
        .set_freeze_panes(1, 0)
        .map_err(|e| IoError::Xlsx(e.to_string()))?;

    for (c, h) in headers.iter().enumerate() {
        let safe = sanitize_formula_cell(h);
        if safe != *h {
            sanitized += 1;
        }
        let col_u16 = u16::try_from(c).map_err(|_| IoError::ColumnLimitExceeded {
            actual_cols: headers.len(),
            max_cols: usize::from(u16::MAX),
        })?;
        worksheet
            .write_string_with_format(0, col_u16, &safe, header_fmt)
            .map_err(|e| IoError::Xlsx(e.to_string()))?;
        let width = (safe.chars().count() as f64 + 4.0).clamp(10.0, 50.0);
        if width > col_widths[c] {
            col_widths[c] = width;
        }
    }
    Ok(sanitized)
}

#[allow(clippy::too_many_arguments)]
fn write_batch_row_to_xlsx(
    worksheet: &mut Worksheet,
    batch: &RecordBatch,
    batch_row: usize,
    sheet_row: u32,
    date_fmt: &Format,
    int_fmt: &Format,
    float_fmt: &Format,
    col_widths: &mut [f64],
) -> Result<u64, IoError> {
    let mut sanitized = 0u64;

    for (c, col_width) in col_widths.iter_mut().enumerate().take(batch.num_columns()) {
        let col = batch.column(c);
        if col.is_null(batch_row) {
            continue;
        }
        let col_u16 = u16::try_from(c).map_err(|_| IoError::ColumnLimitExceeded {
            actual_cols: batch.num_columns(),
            max_cols: usize::from(u16::MAX),
        })?;

        let rendered_len: usize = match col.data_type() {
            DataType::Int64 => {
                if let Some(arr) = col.as_any().downcast_ref::<Int64Array>() {
                    let v = arr.value(batch_row);
                    worksheet
                        .write_number_with_format(sheet_row, col_u16, v as f64, int_fmt)
                        .map_err(|e| IoError::Xlsx(e.to_string()))?;
                    v.to_string().len()
                } else {
                    0
                }
            }
            DataType::Float64 => {
                if let Some(arr) = col.as_any().downcast_ref::<Float64Array>() {
                    let v = arr.value(batch_row);
                    worksheet
                        .write_number_with_format(sheet_row, col_u16, v, float_fmt)
                        .map_err(|e| IoError::Xlsx(e.to_string()))?;
                    v.to_string().len()
                } else {
                    0
                }
            }
            DataType::Boolean => {
                if let Some(arr) = col.as_any().downcast_ref::<BooleanArray>() {
                    let v = arr.value(batch_row);
                    worksheet
                        .write_boolean(sheet_row, col_u16, v)
                        .map_err(|e| IoError::Xlsx(e.to_string()))?;
                    if v {
                        4
                    } else {
                        5
                    }
                } else {
                    0
                }
            }
            DataType::Date32 => {
                if let Some(arr) = col.as_any().downcast_ref::<Date32Array>() {
                    let days = arr.value(batch_row);
                    if let Ok(date) = UNIX_EPOCH_DATE.checked_add(Span::new().days(i64::from(days)))
                    {
                        if let Ok(excel_dt) = ExcelDateTime::from_ymd(
                            date.year() as u16,
                            date.month() as u8,
                            date.day() as u8,
                        ) {
                            worksheet
                                .write_datetime_with_format(sheet_row, col_u16, &excel_dt, date_fmt)
                                .map_err(|e| IoError::Xlsx(e.to_string()))?;
                        } else {
                            worksheet
                                .write_string(sheet_row, col_u16, date.to_string())
                                .map_err(|e| IoError::Xlsx(e.to_string()))?;
                        }
                    }
                    10
                } else {
                    0
                }
            }
            _ => {
                let raw = array_value_to_string(col.as_ref(), batch_row)
                    .map_err(|e| IoError::Arrow(e.to_string()))?;
                let safe = sanitize_formula_cell(&raw);
                if safe != raw {
                    sanitized += 1;
                }
                let len = safe.chars().count();
                worksheet
                    .write_string(sheet_row, col_u16, &safe)
                    .map_err(|e| IoError::Xlsx(e.to_string()))?;
                len
            }
        };

        let width = (rendered_len as f64 + 3.0).clamp(10.0, 50.0);
        if width > *col_width {
            *col_width = width;
        }
    }

    Ok(sanitized)
}

fn finalize_sheet(
    worksheet: &mut Worksheet,
    last_row: u32,
    col_widths: &[f64],
) -> Result<(), IoError> {
    if !col_widths.is_empty() {
        let last_col =
            u16::try_from(col_widths.len() - 1).map_err(|_| IoError::ColumnLimitExceeded {
                actual_cols: col_widths.len(),
                max_cols: usize::from(u16::MAX),
            })?;
        worksheet
            .autofilter(0, 0, last_row, last_col)
            .map_err(|e| IoError::Xlsx(e.to_string()))?;
        for (idx, width) in col_widths.iter().enumerate() {
            let col_u16 = u16::try_from(idx).map_err(|_| IoError::ColumnLimitExceeded {
                actual_cols: col_widths.len(),
                max_cols: usize::from(u16::MAX),
            })?;
            worksheet
                .set_column_width(col_u16, *width)
                .map_err(|e| IoError::Xlsx(e.to_string()))?;
        }
    }
    Ok(())
}

fn write_process_notes_sheet(
    workbook: &mut Workbook,
    notes: &ProcessNotes,
    sanitized_cells: u64,
    header_fmt: &Format,
) -> Result<(), IoError> {
    let sheet = workbook.add_worksheet();
    sheet
        .set_name("Process Notes")
        .map_err(|e| IoError::Xlsx(e.to_string()))?;

    sheet
        .write_string_with_format(0, 0, "Field", header_fmt)
        .map_err(|e| IoError::Xlsx(e.to_string()))?;
    sheet
        .write_string_with_format(0, 1, "Value", header_fmt)
        .map_err(|e| IoError::Xlsx(e.to_string()))?;

    let entries = [
        ("Command", sanitize_formula_cell(&notes.command)),
        (
            "Input Files",
            sanitize_formula_cell(&notes.input_files.join(", ")),
        ),
        ("Rows In", notes.rows_in.to_string()),
        ("Rows Out", notes.rows_out.to_string()),
        ("Duration (ms)", notes.duration_ms.to_string()),
        ("Timestamp (UTC)", notes.timestamp_utc.clone()),
        ("Sanitized Formula Cells", sanitized_cells.to_string()),
    ];

    for (idx, (k, v)) in entries.iter().enumerate() {
        let row = (idx + 1) as u32;
        sheet
            .write_string(row, 0, *k)
            .map_err(|e| IoError::Xlsx(e.to_string()))?;
        sheet
            .write_string(row, 1, v)
            .map_err(|e| IoError::Xlsx(e.to_string()))?;
    }

    sheet
        .set_column_width(0, 26.0)
        .map_err(|e| IoError::Xlsx(e.to_string()))?;
    sheet
        .set_column_width(1, 60.0)
        .map_err(|e| IoError::Xlsx(e.to_string()))?;

    Ok(())
}

fn write_watermark_if_enabled(
    workbook: &mut Workbook,
    notes: &ProcessNotes,
) -> Result<(), IoError> {
    if !notes.watermark_enabled {
        return Ok(());
    }

    let props = DocProperties::new()
        .set_keywords("rowforge-watermarked")
        .set_comment(format!(
            "rowforge_job={} role={} command_hash={}",
            notes.job_id, notes.role, notes.command_hash
        ));
    workbook.set_properties(&props);

    let sheet = workbook.add_worksheet();
    sheet
        .set_name("_rf_watermark")
        .map_err(|e| IoError::Xlsx(e.to_string()))?;
    sheet.set_hidden(true);

    let rows = [
        ("job_id", notes.job_id.as_str()),
        ("role", notes.role.as_str()),
        ("timestamp_utc", notes.timestamp_utc.as_str()),
        ("command_hash", notes.command_hash.as_str()),
    ];

    for (idx, (k, v)) in rows.iter().enumerate() {
        let row_u32 = idx as u32;
        sheet
            .write_string(row_u32, 0, *k)
            .map_err(|e| IoError::Xlsx(e.to_string()))?;
        sheet
            .write_string(row_u32, 1, *v)
            .map_err(|e| IoError::Xlsx(e.to_string()))?;
    }

    sheet
        .write_string(4, 0, "rows_in")
        .map_err(|e| IoError::Xlsx(e.to_string()))?;
    sheet
        .write_number(4, 1, notes.rows_in as f64)
        .map_err(|e| IoError::Xlsx(e.to_string()))?;
    sheet
        .write_string(5, 0, "rows_out")
        .map_err(|e| IoError::Xlsx(e.to_string()))?;
    sheet
        .write_number(5, 1, notes.rows_out as f64)
        .map_err(|e| IoError::Xlsx(e.to_string()))?;

    Ok(())
}
