#![forbid(unsafe_code)]

use std::sync::Arc;

use arrow_array::{Int64Array, RecordBatch, StringArray};
use arrow_schema::{DataType, Field, Schema};
use criterion::{black_box, criterion_group, criterion_main, Criterion};
use rf_core::ops::{apply_deduplicate, apply_split, apply_summarize};
use rf_core::{AggFunc, AggSpec, GroupKey, SplitMode, SplitSpec, TimePeriod};
use rf_io::{ColumnQuality, FileFormat, InferredType, LoadedTable, QualityReport};

fn build_benchmark_table(num_rows: usize) -> (LoadedTable, RecordBatch) {
    let schema = Arc::new(Schema::new(vec![
        Field::new("id", DataType::Int64, false),
        Field::new("region", DataType::Utf8, false),
        Field::new("order_date", DataType::Utf8, false),
        Field::new("amount", DataType::Int64, false),
    ]));

    let ids: Vec<i64> = (0..num_rows).map(|i| (i % 50_000) as i64).collect();
    let regions_pool = ["Jakarta", "Bandung", "Surabaya", "Medan", "Makassar"];
    let dates_pool = ["2021-03-10", "2022-07-15", "2023-11-20", "2024-02-05"];
    let regions: Vec<&str> = (0..num_rows)
        .map(|i| regions_pool[i % regions_pool.len()])
        .collect();
    let dates: Vec<&str> = (0..num_rows)
        .map(|i| dates_pool[i % dates_pool.len()])
        .collect();
    let amounts: Vec<i64> = (0..num_rows).map(|i| ((i % 1000) + 10) as i64).collect();

    let batch = RecordBatch::try_new(
        schema.clone(),
        vec![
            Arc::new(Int64Array::from(ids)),
            Arc::new(StringArray::from(regions)),
            Arc::new(StringArray::from(dates)),
            Arc::new(Int64Array::from(amounts)),
        ],
    )
    .unwrap_or_else(|_| RecordBatch::new_empty(schema.clone()));

    let table = LoadedTable {
        headers: vec![
            "id".to_owned(),
            "region".to_owned(),
            "order_date".to_owned(),
            "amount".to_owned(),
        ],
        schema,
        batches: vec![batch.clone()],
        quality: QualityReport {
            row_count: num_rows as u64,
            column_count: 4,
            duplicate_row_count: 0,
            columns: vec![
                ColumnQuality {
                    name: "id".to_owned(),
                    inferred_type: InferredType::Integer,
                    null_count: 0,
                    non_null_count: num_rows as u64,
                    mixed_type_count: 0,
                    formula_like_count: 0,
                },
                ColumnQuality {
                    name: "region".to_owned(),
                    inferred_type: InferredType::String,
                    null_count: 0,
                    non_null_count: num_rows as u64,
                    mixed_type_count: 0,
                    formula_like_count: 0,
                },
                ColumnQuality {
                    name: "order_date".to_owned(),
                    inferred_type: InferredType::Date,
                    null_count: 0,
                    non_null_count: num_rows as u64,
                    mixed_type_count: 0,
                    formula_like_count: 0,
                },
                ColumnQuality {
                    name: "amount".to_owned(),
                    inferred_type: InferredType::Integer,
                    null_count: 0,
                    non_null_count: num_rows as u64,
                    mixed_type_count: 0,
                    formula_like_count: 0,
                },
            ],
            warnings: vec![],
        },
        source_format: FileFormat::Csv,
    };

    (table, batch)
}

fn bench_500k_dedup_and_summarize(c: &mut Criterion) {
    let (_table, batch) = build_benchmark_table(500_000);
    let keys = vec!["id".to_owned()];
    let aggs = vec![AggSpec {
        func: AggFunc::Sum,
        column: Some("amount".to_owned()),
        alias: "sum_amount".to_owned(),
    }];
    let group_by = vec![GroupKey {
        column: "order_date".to_owned(),
        period: Some(TimePeriod::Month),
        alias: "month_order_date".to_owned(),
    }];

    c.bench_function("500k_dedup_by_id", |b| {
        b.iter(|| apply_deduplicate(black_box(&batch), black_box(&keys)));
    });
    c.bench_function("500k_summarize_by_month", |b| {
        b.iter(|| apply_summarize(black_box(&batch), black_box(&aggs), black_box(&group_by)));
    });
}

fn bench_1m_split_by_year(c: &mut Criterion) {
    let (table, batch) = build_benchmark_table(1_000_000);
    let spec = SplitSpec {
        mode: SplitMode::YearRange {
            column: "order_date".to_owned(),
            start: Some(2021),
            end: Some(2024),
        },
    };
    c.bench_function("1m_split_by_year", |b| {
        b.iter(|| apply_split(black_box(&table), black_box(&batch), black_box(&spec)));
    });
}

criterion_group!(
    benches,
    bench_500k_dedup_and_summarize,
    bench_1m_split_by_year
);
criterion_main!(benches);
