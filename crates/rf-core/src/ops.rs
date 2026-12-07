use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use arrow_array::{
    new_null_array, Array, ArrayRef, Date32Array, Float64Array, Int64Array, RecordBatch,
    StringArray, UInt32Array,
};
use arrow_cast::display::array_value_to_string;
use arrow_schema::{DataType, Field, Schema};
use arrow_select::take::take;
use jiff::{civil::Date, Span};
use rf_io::{parse_flexible_date, ColumnQuality, InferredType, LoadedTable, QualityReport};

use crate::ast::{
    AggFunc, AggSpec, CleanRule, GroupKey, JoinKind, SplitMode, SplitSpec, TimePeriod,
};
use crate::errors::CoreError;

const UNIX_EPOCH_DATE: Date = Date::constant(1970, 1, 1);

/// Collects malformed rows encountered during strict cleaning/normalization for `<output>-issues.csv`.
#[derive(Debug, Clone, Default)]
pub struct IssueRecorder {
    pub headers: Vec<String>,
    pub rows: Vec<Vec<String>>,
}

impl IssueRecorder {
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    #[must_use]
    pub fn len(&self) -> u64 {
        self.rows.len() as u64
    }

    pub fn record_batch_row(
        &mut self,
        batch: &RecordBatch,
        row_idx: usize,
        reason: String,
    ) -> Result<(), CoreError> {
        if self.headers.is_empty() {
            self.headers = batch
                .schema()
                .fields()
                .iter()
                .map(|f| f.name().clone())
                .collect();
            self.headers.push("issue_reason".to_owned());
        }
        let mut row = Vec::with_capacity(batch.num_columns() + 1);
        for col_idx in 0..batch.num_columns() {
            let col = batch.column(col_idx);
            if col.is_null(row_idx) {
                row.push(String::new());
            } else {
                let s = array_value_to_string(col.as_ref(), row_idx)
                    .map_err(|e| CoreError::Execution(e.to_string()))?;
                row.push(s);
            }
        }
        row.push(reason);
        self.rows.push(row);
        Ok(())
    }

    pub fn into_loaded_table(self) -> Result<LoadedTable, CoreError> {
        let row_count = self.rows.len() as u64;
        let col_count = self.headers.len();
        let fields: Vec<Field> = self
            .headers
            .iter()
            .map(|h| Field::new(h, DataType::Utf8, true))
            .collect();
        let schema = Arc::new(Schema::new(fields));

        let mut arrays: Vec<ArrayRef> = Vec::with_capacity(col_count);
        for c in 0..col_count {
            let col_vals: Vec<Option<&str>> = self
                .rows
                .iter()
                .map(|r| r.get(c).map(String::as_str))
                .collect();
            arrays.push(Arc::new(StringArray::from(col_vals)));
        }

        let batch = RecordBatch::try_new(schema.clone(), arrays)
            .map_err(|e| CoreError::Execution(format!("failed building issues batch: {e}")))?;

        let columns_quality = self
            .headers
            .iter()
            .map(|h| ColumnQuality {
                name: h.clone(),
                inferred_type: InferredType::String,
                null_count: 0,
                non_null_count: row_count,
                mixed_type_count: 0,
                formula_like_count: 0,
            })
            .collect();

        Ok(LoadedTable {
            headers: self.headers,
            schema,
            batches: vec![batch],
            quality: QualityReport {
                row_count,
                column_count: col_count,
                duplicate_row_count: 0,
                columns: columns_quality,
                warnings: vec![],
            },
            source_format: rf_io::FileFormat::Csv,
        })
    }
}

fn cell_key_string(
    batch: &RecordBatch,
    col_idx: usize,
    row_idx: usize,
) -> Result<String, CoreError> {
    let col = batch.column(col_idx);
    if col.is_null(row_idx) {
        return Ok("\x00".to_owned());
    }
    let s = array_value_to_string(col.as_ref(), row_idx)
        .map_err(|e| CoreError::Execution(e.to_string()))?;
    Ok(s.trim().to_owned())
}

/// Executes an inner or left hash-join between `left` and `right` batches on key columns.
pub fn apply_join(
    left: &RecordBatch,
    right: &RecordBatch,
    kind: JoinKind,
    left_keys: &[String],
    right_keys: &[String],
) -> Result<RecordBatch, CoreError> {
    let left_schema = left.schema();
    let right_schema = right.schema();

    let mut left_key_indices = Vec::with_capacity(left_keys.len());
    for k in left_keys {
        left_key_indices.push(
            left_schema
                .index_of(k)
                .map_err(|e| CoreError::Execution(format!("missing left join key '{k}': {e}")))?,
        );
    }

    let mut right_key_indices = Vec::with_capacity(right_keys.len());
    let mut right_key_set = HashSet::new();
    for k in right_keys {
        let idx = right_schema
            .index_of(k)
            .map_err(|e| CoreError::Execution(format!("missing right join key '{k}': {e}")))?;
        right_key_indices.push(idx);
        right_key_set.insert(idx);
    }

    // Index right rows by composite join key.
    let mut right_index: HashMap<String, Vec<u32>> = HashMap::new();
    for r in 0..right.num_rows() {
        let mut composite = String::new();
        let mut has_null = false;
        for &idx in &right_key_indices {
            let k = cell_key_string(right, idx, r)?;
            if k == "\x00" {
                has_null = true;
                break;
            }
            composite.push_str(&k);
            composite.push('\x1f');
        }
        if !has_null {
            right_index.entry(composite).or_default().push(r as u32);
        }
    }

    let mut left_take: Vec<u32> = Vec::new();
    let mut right_take: Vec<Option<u32>> = Vec::new();

    for l in 0..left.num_rows() {
        let mut composite = String::new();
        let mut has_null = false;
        for &idx in &left_key_indices {
            let k = cell_key_string(left, idx, l)?;
            if k == "\x00" {
                has_null = true;
                break;
            }
            composite.push_str(&k);
            composite.push('\x1f');
        }
        if !has_null {
            if let Some(matches) = right_index.get(&composite) {
                for &r_idx in matches {
                    left_take.push(l as u32);
                    right_take.push(Some(r_idx));
                }
                continue;
            }
        }
        if kind == JoinKind::Left {
            left_take.push(l as u32);
            right_take.push(None);
        }
    }

    let left_idx_arr = UInt32Array::from(left_take);
    let right_idx_arr = UInt32Array::from(right_take);

    let mut out_fields = Vec::new();
    let mut out_arrays = Vec::new();
    let mut seen_names = HashSet::new();

    for (idx, field) in left_schema.fields().iter().enumerate() {
        seen_names.insert(field.name().clone());
        out_fields.push(field.as_ref().clone());
        let taken = take(left.column(idx).as_ref(), &left_idx_arr, None)
            .map_err(|e| CoreError::Execution(format!("join take left failed: {e}")))?;
        out_arrays.push(taken);
    }

    for (idx, field) in right_schema.fields().iter().enumerate() {
        if right_key_set.contains(&idx) {
            continue;
        }
        let mut col_name = field.name().clone();
        if !seen_names.insert(col_name.clone()) {
            col_name = format!("right_{col_name}");
            seen_names.insert(col_name.clone());
        }
        out_fields.push(Field::new(&col_name, field.data_type().clone(), true));
        let col = right.column(idx);
        let taken = if right.num_rows() == 0 {
            new_null_array(field.data_type(), right_idx_arr.len())
        } else {
            take(col.as_ref(), &right_idx_arr, None)
                .map_err(|e| CoreError::Execution(format!("join take right failed: {e}")))?
        };
        out_arrays.push(taken);
    }

    let out_schema = Arc::new(Schema::new(out_fields));
    RecordBatch::try_new(out_schema, out_arrays)
        .map_err(|e| CoreError::Execution(format!("join batch build failed: {e}")))
}

/// Deterministically keeps the first row for each distinct key tuple (preserving batch order).
pub fn apply_deduplicate(batch: &RecordBatch, keys: &[String]) -> Result<RecordBatch, CoreError> {
    if batch.num_rows() <= 1 {
        return Ok(batch.clone());
    }

    let schema = batch.schema();
    let key_indices: Vec<usize> = if keys.is_empty() {
        (0..batch.num_columns()).collect()
    } else {
        let mut idxs = Vec::with_capacity(keys.len());
        for k in keys {
            idxs.push(
                schema
                    .index_of(k)
                    .map_err(|e| CoreError::Execution(format!("missing dedup key '{k}': {e}")))?,
            );
        }
        idxs
    };

    let mut seen: HashSet<String> = HashSet::with_capacity(batch.num_rows());
    let mut keep_indices: Vec<u32> = Vec::with_capacity(batch.num_rows());

    for row_idx in 0..batch.num_rows() {
        let mut composite = String::new();
        for &col_idx in &key_indices {
            composite.push_str(&cell_key_string(batch, col_idx, row_idx)?);
            composite.push('\x1f');
        }
        if seen.insert(composite) {
            keep_indices.push(row_idx as u32);
        }
    }

    let take_arr = UInt32Array::from(keep_indices);
    let cols: Result<Vec<ArrayRef>, _> = batch
        .columns()
        .iter()
        .map(|col| {
            take(col.as_ref(), &take_arr, None)
                .map_err(|e| CoreError::Execution(format!("dedup take failed: {e}")))
        })
        .collect();

    RecordBatch::try_new(schema, cols?)
        .map_err(|e| CoreError::Execution(format!("dedup batch build failed: {e}")))
}

/// Applies deterministic cleaning rules and isolates rows with unparseable dates/numbers into `issues`.
pub fn apply_clean(
    batch: &RecordBatch,
    rules: &[CleanRule],
    issues: &mut IssueRecorder,
) -> Result<RecordBatch, CoreError> {
    if batch.num_rows() == 0 {
        return Ok(batch.clone());
    }

    let mut schema = batch.schema();
    let mut columns: Vec<ArrayRef> = batch.columns().to_vec();
    let mut row_valid = vec![true; batch.num_rows()];

    for rule in rules {
        match rule {
            CleanRule::TrimAll => {
                for col in &mut columns {
                    if *col.data_type() == DataType::Utf8 {
                        *col = transform_utf8_col(col.as_ref(), collapse_spaces_trim)?;
                    }
                }
            }
            CleanRule::TrimColumn { column } => {
                let idx = schema_index(&schema, column)?;
                columns[idx] =
                    transform_utf8_or_string_col(columns[idx].as_ref(), collapse_spaces_trim)?;
                replace_field_type(&mut schema, idx, DataType::Utf8);
            }
            CleanRule::Lowercase { column } => {
                let idx = schema_index(&schema, column)?;
                columns[idx] =
                    transform_utf8_or_string_col(columns[idx].as_ref(), str::to_lowercase)?;
                replace_field_type(&mut schema, idx, DataType::Utf8);
            }
            CleanRule::Uppercase { column } => {
                let idx = schema_index(&schema, column)?;
                columns[idx] =
                    transform_utf8_or_string_col(columns[idx].as_ref(), str::to_uppercase)?;
                replace_field_type(&mut schema, idx, DataType::Utf8);
            }
            CleanRule::Titlecase { column } => {
                let idx = schema_index(&schema, column)?;
                columns[idx] = transform_utf8_or_string_col(columns[idx].as_ref(), to_titlecase)?;
                replace_field_type(&mut schema, idx, DataType::Utf8);
            }
            CleanRule::FillEmpty { column, value } => {
                let idx = schema_index(&schema, column)?;
                let col = &columns[idx];
                let mut out: Vec<Option<String>> = Vec::with_capacity(batch.num_rows());
                for r in 0..batch.num_rows() {
                    if col.is_null(r) {
                        out.push(Some(value.clone()));
                    } else {
                        let s = array_value_to_string(col.as_ref(), r)
                            .map_err(|e| CoreError::Execution(e.to_string()))?;
                        if s.trim().is_empty() {
                            out.push(Some(value.clone()));
                        } else {
                            out.push(Some(s));
                        }
                    }
                }
                let refs: Vec<Option<&str>> = out.iter().map(|o| o.as_deref()).collect();
                columns[idx] = Arc::new(StringArray::from(refs));
                replace_field_type(&mut schema, idx, DataType::Utf8);
            }
            CleanRule::NormalizeDate { column } => {
                let idx = schema_index(&schema, column)?;
                let col = &columns[idx];
                if *col.data_type() == DataType::Date32 {
                    continue;
                }
                let mut parsed_days: Vec<Option<i32>> = Vec::with_capacity(batch.num_rows());
                for (r, is_valid) in row_valid.iter_mut().enumerate().take(batch.num_rows()) {
                    if !*is_valid || col.is_null(r) {
                        parsed_days.push(None);
                        continue;
                    }
                    let raw = array_value_to_string(col.as_ref(), r)
                        .map_err(|e| CoreError::Execution(e.to_string()))?;
                    let trimmed = raw.trim();
                    if trimmed.is_empty() {
                        parsed_days.push(None);
                    } else if let Some((y, m, d)) = parse_flexible_date(trimmed) {
                        if let Ok(date) = Date::new(y as i16, m as i8, d as i8) {
                            let span = date
                                .since(UNIX_EPOCH_DATE)
                                .map_err(|e| CoreError::Execution(e.to_string()))?;
                            parsed_days.push(Some(span.get_days()));
                        } else {
                            *is_valid = false;
                            parsed_days.push(None);
                            issues.record_batch_row(
                                batch,
                                r,
                                format!("invalid date in column '{column}': '{trimmed}'"),
                            )?;
                        }
                    } else {
                        *is_valid = false;
                        parsed_days.push(None);
                        issues.record_batch_row(
                            batch,
                            r,
                            format!("unparseable date in column '{column}': '{trimmed}'"),
                        )?;
                    }
                }
                columns[idx] = Arc::new(Date32Array::from(parsed_days));
                replace_field_type(&mut schema, idx, DataType::Date32);
            }
            CleanRule::NormalizeNumber { column } => {
                let idx = schema_index(&schema, column)?;
                let col = &columns[idx];
                if matches!(col.data_type(), DataType::Int64 | DataType::Float64) {
                    continue;
                }
                let mut parsed_nums: Vec<Option<f64>> = Vec::with_capacity(batch.num_rows());
                for (r, is_valid) in row_valid.iter_mut().enumerate().take(batch.num_rows()) {
                    if !*is_valid || col.is_null(r) {
                        parsed_nums.push(None);
                        continue;
                    }
                    let raw = array_value_to_string(col.as_ref(), r)
                        .map_err(|e| CoreError::Execution(e.to_string()))?;
                    let trimmed = raw.trim();
                    if trimmed.is_empty() {
                        parsed_nums.push(None);
                    } else if let Some(val) = parse_clean_number(trimmed) {
                        parsed_nums.push(Some(val));
                    } else {
                        *is_valid = false;
                        parsed_nums.push(None);
                        issues.record_batch_row(
                            batch,
                            r,
                            format!("unparseable number in column '{column}': '{trimmed}'"),
                        )?;
                    }
                }
                columns[idx] = Arc::new(Float64Array::from(parsed_nums));
                replace_field_type(&mut schema, idx, DataType::Float64);
            }
        }
    }

    let rebuilt = RecordBatch::try_new(schema, columns)
        .map_err(|e| CoreError::Execution(format!("clean batch rebuild failed: {e}")))?;

    if row_valid.iter().all(|v| *v) {
        Ok(rebuilt)
    } else {
        let mask = arrow_array::BooleanArray::from(row_valid);
        arrow_select::filter::filter_record_batch(&rebuilt, &mask)
            .map_err(|e| CoreError::Execution(format!("clean issue isolation failed: {e}")))
    }
}

fn schema_index(schema: &Schema, column: &str) -> Result<usize, CoreError> {
    schema
        .index_of(column)
        .map_err(|e| CoreError::Execution(format!("missing column '{column}': {e}")))
}

fn replace_field_type(schema: &mut Arc<Schema>, idx: usize, new_ty: DataType) {
    let mut fields: Vec<Field> = schema.fields().iter().map(|f| f.as_ref().clone()).collect();
    if let Some(slot) = fields.get_mut(idx) {
        *slot = Field::new(slot.name(), new_ty, true);
    }
    *schema = Arc::new(Schema::new(fields));
}

fn transform_utf8_col<F>(col: &dyn Array, f: F) -> Result<ArrayRef, CoreError>
where
    F: Fn(&str) -> String,
{
    let arr = col
        .as_any()
        .downcast_ref::<StringArray>()
        .ok_or_else(|| CoreError::Execution("expected StringArray".to_owned()))?;
    let transformed: Vec<Option<String>> = (0..arr.len())
        .map(|i| {
            if arr.is_null(i) {
                None
            } else {
                Some(f(arr.value(i)))
            }
        })
        .collect();
    let refs: Vec<Option<&str>> = transformed.iter().map(|o| o.as_deref()).collect();
    Ok(Arc::new(StringArray::from(refs)))
}

fn transform_utf8_or_string_col<F>(col: &dyn Array, f: F) -> Result<ArrayRef, CoreError>
where
    F: Fn(&str) -> String,
{
    let mut out: Vec<Option<String>> = Vec::with_capacity(col.len());
    for i in 0..col.len() {
        if col.is_null(i) {
            out.push(None);
        } else {
            let s =
                array_value_to_string(col, i).map_err(|e| CoreError::Execution(e.to_string()))?;
            out.push(Some(f(&s)));
        }
    }
    let refs: Vec<Option<&str>> = out.iter().map(|o| o.as_deref()).collect();
    Ok(Arc::new(StringArray::from(refs)))
}

fn collapse_spaces_trim(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn to_titlecase(s: &str) -> String {
    collapse_spaces_trim(s)
        .split(' ')
        .map(|word| {
            let mut chars = word.chars();
            match chars.next() {
                Some(first) => {
                    let up: String = first.to_uppercase().collect();
                    let rest: String = chars.as_str().to_lowercase();
                    format!("{up}{rest}")
                }
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn parse_clean_number(raw: &str) -> Option<f64> {
    let mut stripped = raw.trim().to_owned();
    for prefix in ["Rp.", "Rp", "IDR", "USD", "$"] {
        if let Some(rest) = stripped.strip_prefix(prefix) {
            stripped = rest.trim().to_owned();
        }
    }
    stripped = stripped.replace(' ', "");
    if stripped.is_empty() {
        return None;
    }
    // Handle Indonesian thousands separators ("1.250.000" or "1.250,50") vs US ("1,250.50").
    if stripped.contains('.') && stripped.contains(',') {
        let last_dot = stripped.rfind('.');
        let last_comma = stripped.rfind(',');
        if last_comma > last_dot {
            stripped = stripped.replace('.', "").replace(',', ".");
        } else {
            stripped = stripped.replace(',', "");
        }
    } else if stripped.matches('.').count() > 1 {
        stripped = stripped.replace('.', "");
    } else if stripped.matches(',').count() > 1 {
        stripped = stripped.replace(',', "");
    } else if let Some((_, frac)) = stripped.split_once(',') {
        if frac.len() == 3 && frac.chars().all(|c| c.is_ascii_digit()) {
            stripped = stripped.replace(',', "");
        } else {
            stripped = stripped.replace(',', ".");
        }
    }
    stripped.parse::<f64>().ok().filter(|v| v.is_finite())
}

#[derive(Debug, Clone)]
enum AggState {
    Count(i64),
    SumAvg { sum: f64, count: i64 },
    MinMaxNum { val: Option<f64> },
}

/// Groups rows deterministically and computes aggregations (`sum`, `avg`, `count`, `min`, `max`).
pub fn apply_summarize(
    batch: &RecordBatch,
    aggs: &[AggSpec],
    group_by: &[GroupKey],
) -> Result<RecordBatch, CoreError> {
    let in_schema = batch.schema();
    let mut group_col_indices = Vec::with_capacity(group_by.len());
    for g in group_by {
        group_col_indices.push((schema_index(&in_schema, &g.column)?, g.period));
    }

    let mut agg_col_indices = Vec::with_capacity(aggs.len());
    for a in aggs {
        let col_idx = match &a.column {
            Some(c) => Some(schema_index(&in_schema, c)?),
            None => None,
        };
        agg_col_indices.push((a.func, col_idx));
    }

    let mut group_order: Vec<Vec<Option<String>>> = Vec::new();
    let mut group_map: HashMap<Vec<String>, usize> = HashMap::new();
    let mut states: Vec<Vec<AggState>> = Vec::new();

    // Ensure non-empty global summary row even when group_by is empty and batch has rows
    if batch.num_rows() == 0 && group_by.is_empty() {
        let mut fields = Vec::new();
        let mut arrays: Vec<ArrayRef> = Vec::new();
        for a in aggs {
            let dt = match a.func {
                AggFunc::Count => DataType::Int64,
                _ => DataType::Float64,
            };
            fields.push(Field::new(&a.alias, dt.clone(), true));
            arrays.push(new_null_array(&dt, 0));
        }
        return RecordBatch::try_new(Arc::new(Schema::new(fields)), arrays)
            .map_err(|e| CoreError::Execution(format!("empty summarize failed: {e}")));
    }

    for r in 0..batch.num_rows() {
        let mut key_display: Vec<Option<String>> = Vec::with_capacity(group_col_indices.len());
        let mut key_lookup: Vec<String> = Vec::with_capacity(group_col_indices.len());

        for &(col_idx, period_opt) in &group_col_indices {
            let val_opt = extract_group_bucket(batch.column(col_idx).as_ref(), r, period_opt)?;
            key_lookup.push(val_opt.clone().unwrap_or_else(|| "\x00".to_owned()));
            key_display.push(val_opt);
        }

        let g_idx = if let Some(&idx) = group_map.get(&key_lookup) {
            idx
        } else {
            let idx = group_order.len();
            group_map.insert(key_lookup, idx);
            group_order.push(key_display);
            let init_states = agg_col_indices
                .iter()
                .map(|(func, _)| match func {
                    AggFunc::Count => AggState::Count(0),
                    AggFunc::Sum | AggFunc::Avg => AggState::SumAvg { sum: 0.0, count: 0 },
                    AggFunc::Min | AggFunc::Max => AggState::MinMaxNum { val: None },
                })
                .collect();
            states.push(init_states);
            idx
        };

        let row_states = &mut states[g_idx];
        for (a_i, &(func, col_idx_opt)) in agg_col_indices.iter().enumerate() {
            match (&mut row_states[a_i], func, col_idx_opt) {
                (AggState::Count(cnt), AggFunc::Count, None) => {
                    *cnt += 1;
                }
                (AggState::Count(cnt), AggFunc::Count, Some(col_idx)) => {
                    if !batch.column(col_idx).is_null(r) {
                        *cnt += 1;
                    }
                }
                (AggState::SumAvg { sum, count }, AggFunc::Sum | AggFunc::Avg, Some(col_idx)) => {
                    if let Some(num) = read_cell_as_f64(batch.column(col_idx).as_ref(), r)? {
                        *sum += num;
                        *count += 1;
                    }
                }
                (AggState::MinMaxNum { val }, AggFunc::Min, Some(col_idx)) => {
                    if let Some(num) = read_cell_as_f64(batch.column(col_idx).as_ref(), r)? {
                        *val = Some(val.map_or(num, |cur| cur.min(num)));
                    }
                }
                (AggState::MinMaxNum { val }, AggFunc::Max, Some(col_idx)) => {
                    if let Some(num) = read_cell_as_f64(batch.column(col_idx).as_ref(), r)? {
                        *val = Some(val.map_or(num, |cur| cur.max(num)));
                    }
                }
                _ => {}
            }
        }
    }

    let mut out_fields = Vec::with_capacity(group_by.len() + aggs.len());
    let mut out_arrays: Vec<ArrayRef> = Vec::with_capacity(group_by.len() + aggs.len());

    for (g_i, g) in group_by.iter().enumerate() {
        out_fields.push(Field::new(&g.alias, DataType::Utf8, true));
        let vals: Vec<Option<&str>> = group_order.iter().map(|row| row[g_i].as_deref()).collect();
        out_arrays.push(Arc::new(StringArray::from(vals)));
    }

    for (a_i, a) in aggs.iter().enumerate() {
        match a.func {
            AggFunc::Count => {
                out_fields.push(Field::new(&a.alias, DataType::Int64, false));
                let vals: Vec<i64> = states
                    .iter()
                    .map(|row| match row[a_i] {
                        AggState::Count(c) => c,
                        _ => 0,
                    })
                    .collect();
                out_arrays.push(Arc::new(Int64Array::from(vals)));
            }
            AggFunc::Sum => {
                out_fields.push(Field::new(&a.alias, DataType::Float64, true));
                let vals: Vec<Option<f64>> = states
                    .iter()
                    .map(|row| match row[a_i] {
                        AggState::SumAvg { sum, count } => {
                            if count > 0 {
                                Some(sum)
                            } else {
                                None
                            }
                        }
                        _ => None,
                    })
                    .collect();
                out_arrays.push(Arc::new(Float64Array::from(vals)));
            }
            AggFunc::Avg => {
                out_fields.push(Field::new(&a.alias, DataType::Float64, true));
                let vals: Vec<Option<f64>> = states
                    .iter()
                    .map(|row| match row[a_i] {
                        AggState::SumAvg { sum, count } => {
                            if count > 0 {
                                Some(sum / (count as f64))
                            } else {
                                None
                            }
                        }
                        _ => None,
                    })
                    .collect();
                out_arrays.push(Arc::new(Float64Array::from(vals)));
            }
            AggFunc::Min | AggFunc::Max => {
                out_fields.push(Field::new(&a.alias, DataType::Float64, true));
                let vals: Vec<Option<f64>> = states
                    .iter()
                    .map(|row| match row[a_i] {
                        AggState::MinMaxNum { val } => val,
                        _ => None,
                    })
                    .collect();
                out_arrays.push(Arc::new(Float64Array::from(vals)));
            }
        }
    }

    let out_schema = Arc::new(Schema::new(out_fields));
    RecordBatch::try_new(out_schema, out_arrays)
        .map_err(|e| CoreError::Execution(format!("summarize batch build failed: {e}")))
}

fn extract_group_bucket(
    col: &dyn Array,
    row_idx: usize,
    period: Option<TimePeriod>,
) -> Result<Option<String>, CoreError> {
    if col.is_null(row_idx) {
        return Ok(None);
    }
    if let Some(p) = period {
        let ymd = extract_cell_ymd(col, row_idx)?;
        return Ok(ymd.map(|(y, m, d)| match p {
            TimePeriod::Year => format!("{y:04}"),
            TimePeriod::Month => format!("{y:04}-{m:02}"),
            TimePeriod::Day => format!("{y:04}-{m:02}-{d:02}"),
        }));
    }
    let s = array_value_to_string(col, row_idx).map_err(|e| CoreError::Execution(e.to_string()))?;
    Ok(Some(s))
}

fn extract_cell_ymd(col: &dyn Array, row_idx: usize) -> Result<Option<(i32, u8, u8)>, CoreError> {
    if col.is_null(row_idx) {
        return Ok(None);
    }
    if *col.data_type() == DataType::Date32 {
        if let Some(arr) = col.as_any().downcast_ref::<Date32Array>() {
            if let Ok(date) = UNIX_EPOCH_DATE.checked_add(Span::new().days(arr.value(row_idx))) {
                return Ok(Some((
                    i32::from(date.year()),
                    date.month() as u8,
                    date.day() as u8,
                )));
            }
        }
        return Ok(None);
    }
    let s = array_value_to_string(col, row_idx).map_err(|e| CoreError::Execution(e.to_string()))?;
    Ok(parse_flexible_date(&s))
}

fn read_cell_as_f64(col: &dyn Array, row_idx: usize) -> Result<Option<f64>, CoreError> {
    if col.is_null(row_idx) {
        return Ok(None);
    }
    match col.data_type() {
        DataType::Int64 => Ok(col
            .as_any()
            .downcast_ref::<Int64Array>()
            .map(|a| a.value(row_idx) as f64)),
        DataType::Float64 => Ok(col
            .as_any()
            .downcast_ref::<Float64Array>()
            .map(|a| a.value(row_idx))),
        _ => {
            let s = array_value_to_string(col, row_idx)
                .map_err(|e| CoreError::Execution(e.to_string()))?;
            Ok(parse_clean_number(&s))
        }
    }
}

/// Partitions a `RecordBatch` into named groups for multi-sheet XLSX or split folder export.
pub fn apply_split(
    table: &LoadedTable,
    batch: &RecordBatch,
    spec: &SplitSpec,
) -> Result<Vec<(String, LoadedTable)>, CoreError> {
    let schema = batch.schema();
    let n = batch.num_rows();
    let mut group_order: Vec<String> = Vec::new();
    let mut group_rows: HashMap<String, Vec<u32>> = HashMap::new();

    match &spec.mode {
        SplitMode::ChunkRows { rows } => {
            let chunk_size = (*rows).max(1);
            let mut part = 1usize;
            let mut start = 0usize;
            while start < n {
                let end = (start + chunk_size).min(n);
                let label = format!("part_{part}");
                group_order.push(label.clone());
                group_rows.insert(label, (start as u32..end as u32).collect());
                start = end;
                part += 1;
            }
        }
        SplitMode::Column { column } => {
            let idx = schema_index(&schema, column)?;
            let col = batch.column(idx);
            for r in 0..n {
                let label = if col.is_null(r) {
                    "Empty".to_owned()
                } else {
                    let s = array_value_to_string(col.as_ref(), r)
                        .map_err(|e| CoreError::Execution(e.to_string()))?;
                    let trimmed = s.trim();
                    if trimmed.is_empty() {
                        "Empty".to_owned()
                    } else {
                        trimmed.to_owned()
                    }
                };
                if !group_rows.contains_key(&label) {
                    group_order.push(label.clone());
                }
                group_rows.entry(label).or_default().push(r as u32);
            }
        }
        SplitMode::YearRange { column, start, end } => {
            let idx = schema_index(&schema, column)?;
            let col = batch.column(idx);
            for r in 0..n {
                let year_opt = if let Some((y, _, _)) = extract_cell_ymd(col.as_ref(), r)? {
                    Some(y)
                } else if *col.data_type() == DataType::Int64 && !col.is_null(r) {
                    col.as_any()
                        .downcast_ref::<Int64Array>()
                        .and_then(|a| i32::try_from(a.value(r)).ok())
                } else {
                    None
                };

                if let Some(y) = year_opt {
                    if start.is_some_and(|s| y < s) || end.is_some_and(|e| y > e) {
                        continue;
                    }
                    let label = format!("{y:04}");
                    if !group_rows.contains_key(&label) {
                        group_order.push(label.clone());
                    }
                    group_rows.entry(label).or_default().push(r as u32);
                } else if start.is_none() && end.is_none() {
                    let label = "Unknown".to_owned();
                    if !group_rows.contains_key(&label) {
                        group_order.push(label.clone());
                    }
                    group_rows.entry(label).or_default().push(r as u32);
                }
            }
            group_order.sort();
        }
    }

    let mut out = Vec::with_capacity(group_order.len());
    for label in group_order {
        let indices = group_rows.remove(&label).unwrap_or_default();
        let take_arr = UInt32Array::from(indices);
        let cols: Result<Vec<ArrayRef>, _> = batch
            .columns()
            .iter()
            .map(|c| {
                take(c.as_ref(), &take_arr, None)
                    .map_err(|e| CoreError::Execution(format!("split take failed: {e}")))
            })
            .collect();
        let group_batch = RecordBatch::try_new(schema.clone(), cols?)
            .map_err(|e| CoreError::Execution(format!("split batch rebuild failed: {e}")))?;
        let group_table = LoadedTable {
            headers: table.headers.clone(),
            schema: schema.clone(),
            batches: vec![group_batch.clone()],
            quality: QualityReport {
                row_count: group_batch.num_rows() as u64,
                column_count: table.headers.len(),
                duplicate_row_count: 0,
                columns: table.quality.columns.clone(),
                warnings: vec![],
            },
            source_format: table.source_format,
        };
        out.push((label, group_table));
    }

    Ok(out)
}
