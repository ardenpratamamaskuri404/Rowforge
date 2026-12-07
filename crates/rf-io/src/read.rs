use std::collections::HashSet;
use std::fs::File;
use std::path::Path;
use std::sync::Arc;

use arrow_array::{
    Array, ArrayRef, BooleanArray, Date32Array, Float64Array, Int64Array, RecordBatch, StringArray,
};
use arrow_cast::display::array_value_to_string;
use arrow_schema::{DataType, Field, Schema};
use calamine::{open_workbook, Data, Reader, Xlsx};
use jiff::{civil::Date, Span};
use parquet::arrow::arrow_reader::ParquetRecordBatchReaderBuilder;
use rf_security::{PathGuard, Policy};

use crate::errors::IoError;
use crate::inspect::{inspect_input_file, FileFormat};
use crate::quality::{
    count_exact_duplicates, ensure_no_bidi, parse_flexible_date, ColumnProfiler, ColumnQuality,
    InferredType, QualityReport,
};

const BATCH_SIZE: usize = 65_536;
const EXCEL_DATE_BASE: Date = Date::constant(1899, 12, 30);
const UNIX_EPOCH_DATE: Date = Date::constant(1970, 1, 1);

/// In-memory columnar dataset (backed by Apache Arrow `RecordBatch`es) and its quality profile.
#[derive(Debug, Clone)]
pub struct LoadedTable {
    pub headers: Vec<String>,
    pub schema: Arc<Schema>,
    pub batches: Vec<RecordBatch>,
    pub quality: QualityReport,
    pub source_format: FileFormat,
}

impl LoadedTable {
    #[must_use]
    pub fn total_rows(&self) -> u64 {
        self.quality.row_count
    }

    /// Formats up to `limit` sample rows as strings for bounded previews.
    pub fn preview_rows(&self, limit: usize) -> Result<Vec<Vec<String>>, IoError> {
        let mut out = Vec::new();

        for batch in &self.batches {
            let num_rows = batch.num_rows();
            let num_cols = batch.num_columns();
            for row_idx in 0..num_rows {
                if out.len() >= limit {
                    return Ok(out);
                }
                let mut row = Vec::with_capacity(num_cols);
                for col_idx in 0..num_cols {
                    let col = batch.column(col_idx);
                    if col.is_null(row_idx) {
                        row.push(String::new());
                    } else {
                        let s = array_value_to_string(col.as_ref(), row_idx)
                            .map_err(|e| IoError::Arrow(e.to_string()))?;
                        row.push(s);
                    }
                }
                out.push(row);
            }
        }
        Ok(out)
    }
}

/// Reads and validates a CSV, TSV, XLSX, or Parquet dataset under `Policy` and `PathGuard`.
pub fn read_table(
    path: &Path,
    policy: &Policy,
    guard: &PathGuard,
    sheet_name: Option<&str>,
) -> Result<LoadedTable, IoError> {
    let meta = inspect_input_file(path, policy, guard)?;
    match meta.format {
        FileFormat::Csv => read_delimited(&meta.canonical_path, b',', FileFormat::Csv, policy),
        FileFormat::Tsv => read_delimited(&meta.canonical_path, b'\t', FileFormat::Tsv, policy),
        FileFormat::Xlsx => read_xlsx(&meta.canonical_path, sheet_name, policy),
        FileFormat::Parquet => read_parquet(&meta.canonical_path, policy),
    }
}

fn read_delimited(
    path: &Path,
    delimiter: u8,
    format: FileFormat,
    policy: &Policy,
) -> Result<LoadedTable, IoError> {
    let file = File::open(path)?;
    let mut reader = csv::ReaderBuilder::new()
        .delimiter(delimiter)
        .flexible(true)
        .from_reader(file);

    let raw_headers = reader
        .headers()
        .map_err(|e| IoError::Csv(e.to_string()))?
        .clone();

    let headers: Vec<String> = raw_headers.iter().map(ToOwned::to_owned).collect();
    validate_headers(&headers, policy)?;

    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut profilers: Vec<ColumnProfiler> =
        headers.iter().cloned().map(ColumnProfiler::new).collect();

    for (row_idx, record_res) in reader.records().enumerate() {
        let record = record_res.map_err(|e| IoError::Csv(format!("row {}: {e}", row_idx + 1)))?;
        let next_count = (rows.len() as u64) + 1;
        if next_count > policy.limits.max_rows {
            return Err(IoError::RowLimitExceeded {
                actual_rows: next_count,
                max_rows: policy.limits.max_rows,
            });
        }
        if record.len() > headers.len() && record.len() > policy.limits.max_columns {
            return Err(IoError::ColumnLimitExceeded {
                actual_cols: record.len(),
                max_cols: policy.limits.max_columns,
            });
        }

        let mut row = Vec::with_capacity(headers.len());
        for (col_idx, col_name) in headers.iter().enumerate() {
            let val = record.get(col_idx).unwrap_or("");
            validate_cell(val, col_name, policy)?;
            profilers[col_idx].observe_str(val);
            row.push(val.to_owned());
        }
        rows.push(row);
    }

    build_loaded_table_from_rows(headers, rows, profilers, format)
}

fn read_xlsx(
    path: &Path,
    sheet_name: Option<&str>,
    policy: &Policy,
) -> Result<LoadedTable, IoError> {
    let mut workbook: Xlsx<std::io::BufReader<File>> =
        open_workbook(path).map_err(|e: calamine::XlsxError| IoError::Xlsx(e.to_string()))?;

    let target_sheet = match sheet_name {
        Some(name) => name.to_owned(),
        None => workbook
            .sheet_names()
            .first()
            .cloned()
            .ok_or_else(|| IoError::Xlsx("workbook contains no worksheets".to_owned()))?,
    };

    let range = workbook
        .worksheet_range(&target_sheet)
        .map_err(|e| IoError::Xlsx(e.to_string()))?;

    let mut iter = range.rows();
    let header_row = iter
        .next()
        .ok_or_else(|| IoError::InvalidInput(format!("sheet '{target_sheet}' is empty")))?;

    let headers: Vec<String> = header_row
        .iter()
        .enumerate()
        .map(|(i, cell)| {
            let s = excel_cell_to_string(cell);
            if s.trim().is_empty() {
                format!("column_{}", i + 1)
            } else {
                s
            }
        })
        .collect();
    validate_headers(&headers, policy)?;

    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut profilers: Vec<ColumnProfiler> =
        headers.iter().cloned().map(ColumnProfiler::new).collect();

    for raw_row in iter {
        let next_count = (rows.len() as u64) + 1;
        if next_count > policy.limits.max_rows {
            return Err(IoError::RowLimitExceeded {
                actual_rows: next_count,
                max_rows: policy.limits.max_rows,
            });
        }

        let mut row = Vec::with_capacity(headers.len());
        for (col_idx, col_name) in headers.iter().enumerate() {
            let val = raw_row
                .get(col_idx)
                .map(excel_cell_to_string)
                .unwrap_or_default();
            validate_cell(&val, col_name, policy)?;
            profilers[col_idx].observe_str(&val);
            row.push(val);
        }
        rows.push(row);
    }

    build_loaded_table_from_rows(headers, rows, profilers, FileFormat::Xlsx)
}

fn read_parquet(path: &Path, policy: &Policy) -> Result<LoadedTable, IoError> {
    let file = File::open(path)?;
    let builder = ParquetRecordBatchReaderBuilder::try_new(file)
        .map_err(|e| IoError::Parquet(e.to_string()))?
        .with_batch_size(BATCH_SIZE);

    let schema = builder.schema().clone();
    let headers: Vec<String> = schema.fields().iter().map(|f| f.name().clone()).collect();
    validate_headers(&headers, policy)?;

    let reader = builder
        .build()
        .map_err(|e| IoError::Parquet(e.to_string()))?;
    let mut batches = Vec::new();
    let mut total_rows: u64 = 0;
    let mut profilers: Vec<ColumnProfiler> =
        headers.iter().cloned().map(ColumnProfiler::new).collect();
    let mut row_hashes: HashSet<String> = HashSet::new();
    let mut duplicate_row_count: u64 = 0;

    for batch_res in reader {
        let batch = batch_res.map_err(|e| IoError::Parquet(e.to_string()))?;
        total_rows = total_rows.saturating_add(batch.num_rows() as u64);
        if total_rows > policy.limits.max_rows {
            return Err(IoError::RowLimitExceeded {
                actual_rows: total_rows,
                max_rows: policy.limits.max_rows,
            });
        }

        for row_idx in 0..batch.num_rows() {
            let mut row_key = String::new();
            for (col_idx, col_name) in headers.iter().enumerate() {
                let col = batch.column(col_idx);
                let cell_str = if col.is_null(row_idx) {
                    String::new()
                } else {
                    array_value_to_string(col.as_ref(), row_idx)
                        .map_err(|e| IoError::Arrow(e.to_string()))?
                };
                validate_cell(&cell_str, col_name, policy)?;
                profilers[col_idx].observe_str(&cell_str);
                row_key.push_str(&cell_str);
                row_key.push('\x1f');
            }
            if !row_hashes.insert(row_key) {
                duplicate_row_count += 1;
            }
        }
        batches.push(batch);
    }

    let columns: Vec<ColumnQuality> = profilers.iter().map(ColumnProfiler::finish).collect();
    let warnings = build_quality_warnings(&columns);

    Ok(LoadedTable {
        headers: headers.clone(),
        schema,
        batches,
        quality: QualityReport {
            row_count: total_rows,
            column_count: headers.len(),
            duplicate_row_count,
            columns,
            warnings,
        },
        source_format: FileFormat::Parquet,
    })
}

fn build_loaded_table_from_rows(
    headers: Vec<String>,
    rows: Vec<Vec<String>>,
    profilers: Vec<ColumnProfiler>,
    format: FileFormat,
) -> Result<LoadedTable, IoError> {
    let columns_quality: Vec<ColumnQuality> =
        profilers.iter().map(ColumnProfiler::finish).collect();
    let warnings = build_quality_warnings(&columns_quality);
    let duplicate_row_count = count_exact_duplicates(&rows);
    let row_count = rows.len() as u64;

    let fields: Vec<Field> = columns_quality
        .iter()
        .map(|cq| Field::new(&cq.name, inferred_to_arrow_type(cq.inferred_type), true))
        .collect();
    let schema = Arc::new(Schema::new(fields));

    let mut batches = Vec::new();
    for chunk in rows.chunks(BATCH_SIZE) {
        let mut arrays: Vec<ArrayRef> = Vec::with_capacity(columns_quality.len());
        for (col_idx, cq) in columns_quality.iter().enumerate() {
            let array = build_arrow_column(chunk, col_idx, cq.inferred_type)?;
            arrays.push(array);
        }
        let batch = RecordBatch::try_new(schema.clone(), arrays)
            .map_err(|e| IoError::Arrow(e.to_string()))?;
        batches.push(batch);
    }

    Ok(LoadedTable {
        headers: headers.clone(),
        schema,
        batches,
        quality: QualityReport {
            row_count,
            column_count: headers.len(),
            duplicate_row_count,
            columns: columns_quality,
            warnings,
        },
        source_format: format,
    })
}

fn build_arrow_column(
    rows: &[Vec<String>],
    col_idx: usize,
    inferred: InferredType,
) -> Result<ArrayRef, IoError> {
    match inferred {
        InferredType::Integer => {
            let vals: Vec<Option<i64>> = rows
                .iter()
                .map(|r| {
                    let s = r[col_idx].trim();
                    if s.is_empty() {
                        Ok(None)
                    } else {
                        s.parse::<i64>()
                            .map(Some)
                            .map_err(|e| IoError::Arrow(format!("invalid integer '{s}': {e}")))
                    }
                })
                .collect::<Result<Vec<Option<i64>>, IoError>>()?;
            Ok(Arc::new(Int64Array::from(vals)))
        }
        InferredType::Float => {
            let vals: Vec<Option<f64>> = rows
                .iter()
                .map(|r| {
                    let s = r[col_idx].trim();
                    if s.is_empty() {
                        Ok(None)
                    } else {
                        s.parse::<f64>()
                            .map(Some)
                            .map_err(|e| IoError::Arrow(format!("invalid float '{s}': {e}")))
                    }
                })
                .collect::<Result<Vec<Option<f64>>, IoError>>()?;
            Ok(Arc::new(Float64Array::from(vals)))
        }
        InferredType::Boolean => {
            let vals: Vec<Option<bool>> = rows
                .iter()
                .map(|r| {
                    let s = r[col_idx].trim().to_ascii_lowercase();
                    match s.as_str() {
                        "" => None,
                        "true" | "ya" => Some(true),
                        "false" | "tidak" => Some(false),
                        _ => None,
                    }
                })
                .collect();
            Ok(Arc::new(BooleanArray::from(vals)))
        }
        InferredType::Date => {
            let vals: Vec<Option<i32>> = rows
                .iter()
                .map(|r| {
                    let s = r[col_idx].trim();
                    if s.is_empty() {
                        Ok(None)
                    } else if let Some((y, m, d)) = parse_flexible_date(s) {
                        let date = Date::new(y as i16, m as i8, d as i8)
                            .map_err(|e| IoError::Arrow(e.to_string()))?;
                        let span = date
                            .since(UNIX_EPOCH_DATE)
                            .map_err(|e| IoError::Arrow(e.to_string()))?;
                        Ok(Some(span.get_days()))
                    } else {
                        Ok(None)
                    }
                })
                .collect::<Result<Vec<Option<i32>>, IoError>>()?;
            Ok(Arc::new(Date32Array::from(vals)))
        }
        InferredType::String | InferredType::Empty | InferredType::Mixed => {
            let vals: Vec<Option<&str>> = rows
                .iter()
                .map(|r| {
                    let s = r[col_idx].as_str();
                    if s.is_empty() {
                        None
                    } else {
                        Some(s)
                    }
                })
                .collect();
            Ok(Arc::new(StringArray::from(vals)))
        }
    }
}

fn inferred_to_arrow_type(inferred: InferredType) -> DataType {
    match inferred {
        InferredType::Integer => DataType::Int64,
        InferredType::Float => DataType::Float64,
        InferredType::Boolean => DataType::Boolean,
        InferredType::Date => DataType::Date32,
        InferredType::String | InferredType::Empty | InferredType::Mixed => DataType::Utf8,
    }
}

fn validate_headers(headers: &[String], policy: &Policy) -> Result<(), IoError> {
    if headers.is_empty() {
        return Err(IoError::InvalidInput(
            "file has no header columns".to_owned(),
        ));
    }
    if headers.len() > policy.limits.max_columns {
        return Err(IoError::ColumnLimitExceeded {
            actual_cols: headers.len(),
            max_cols: policy.limits.max_columns,
        });
    }
    for (idx, h) in headers.iter().enumerate() {
        ensure_no_bidi(h, &format!("header column #{idx} ('{h}')"))?;
        if h.chars().count() > policy.limits.max_cell_chars {
            return Err(IoError::CellLimitExceeded {
                col: h.clone(),
                len: h.chars().count(),
                max_chars: policy.limits.max_cell_chars,
            });
        }
    }
    Ok(())
}

fn validate_cell(value: &str, col_name: &str, policy: &Policy) -> Result<(), IoError> {
    ensure_no_bidi(value, &format!("column '{col_name}'"))?;
    let char_len = value.chars().count();
    if char_len > policy.limits.max_cell_chars {
        return Err(IoError::CellLimitExceeded {
            col: col_name.to_owned(),
            len: char_len,
            max_chars: policy.limits.max_cell_chars,
        });
    }
    Ok(())
}

fn build_quality_warnings(columns: &[ColumnQuality]) -> Vec<String> {
    let mut warnings = Vec::new();
    for col in columns {
        if col.inferred_type == InferredType::Mixed {
            warnings.push(format!(
                "column '{}' has mixed data types ({} non-dominant cells); preserved as text",
                col.name, col.mixed_type_count
            ));
        }
        if col.formula_like_count > 0 {
            warnings.push(format!(
                "column '{}' contains {} formula-like text cells (will be sanitized on write)",
                col.name, col.formula_like_count
            ));
        }
    }
    warnings
}

fn excel_cell_to_string(cell: &Data) -> String {
    match cell {
        Data::Empty => String::new(),
        Data::String(s) => s.clone(),
        Data::Int(i) => i.to_string(),
        Data::Float(f) => {
            if f.fract() == 0.0 && f.abs() < 9_007_199_254_740_992.0 {
                format!("{:.0}", f)
            } else {
                f.to_string()
            }
        }
        Data::Bool(b) => b.to_string(),
        Data::DateTime(dt) => {
            let days = dt.as_f64().trunc() as i64;
            if let Ok(date) = EXCEL_DATE_BASE.checked_add(Span::new().days(days)) {
                date.to_string()
            } else {
                dt.to_string()
            }
        }
        Data::DateTimeIso(s) | Data::DurationIso(s) => s.clone(),
        Data::Error(err) => format!("#ERR:{err:?}"),
    }
}
