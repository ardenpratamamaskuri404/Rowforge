#![forbid(unsafe_code)]

use std::sync::Arc;

use arrow_array::{Int64Array, RecordBatch, StringArray};
use arrow_schema::{DataType, Field, Schema};
use proptest::prelude::*;
use rf_core::ops::{apply_deduplicate, apply_split};
use rf_core::{parse_command, CommandLang, SplitMode, SplitSpec};
use rf_io::{ColumnQuality, FileFormat, InferredType, LoadedTable, QualityReport};

fn build_batch_and_table(cities: &[String], amounts: &[i64]) -> (RecordBatch, LoadedTable) {
    let schema = Arc::new(Schema::new(vec![
        Field::new("city", DataType::Utf8, true),
        Field::new("amount", DataType::Int64, true),
    ]));
    let city_refs: Vec<Option<&str>> = cities.iter().map(|s| Some(s.as_str())).collect();
    let city_arr = Arc::new(StringArray::from(city_refs));
    let amt_arr = Arc::new(Int64Array::from(amounts.to_vec()));

    let batch = RecordBatch::try_new(schema.clone(), vec![city_arr, amt_arr])
        .unwrap_or_else(|_| RecordBatch::new_empty(schema.clone()));

    let table = LoadedTable {
        headers: vec!["city".to_owned(), "amount".to_owned()],
        schema,
        batches: vec![batch.clone()],
        quality: QualityReport {
            row_count: batch.num_rows() as u64,
            column_count: 2,
            duplicate_row_count: 0,
            columns: vec![
                ColumnQuality {
                    name: "city".to_owned(),
                    inferred_type: InferredType::String,
                    null_count: 0,
                    non_null_count: batch.num_rows() as u64,
                    mixed_type_count: 0,
                    formula_like_count: 0,
                },
                ColumnQuality {
                    name: "amount".to_owned(),
                    inferred_type: InferredType::Integer,
                    null_count: 0,
                    non_null_count: batch.num_rows() as u64,
                    mixed_type_count: 0,
                    formula_like_count: 0,
                },
            ],
            warnings: vec![],
        },
        source_format: FileFormat::Csv,
    };

    (batch, table)
}

proptest! {
    #[test]
    fn split_by_column_conserves_total_row_count(
        rows in prop::collection::vec(("[a-c]{1,4}", 0i64..1000i64), 0..80)
    ) {
        let cities: Vec<String> = rows.iter().map(|(c, _)| c.clone()).collect();
        let amounts: Vec<i64> = rows.iter().map(|(_, a)| *a).collect();
        let (batch, table) = build_batch_and_table(&cities, &amounts);

        let groups = apply_split(
            &table,
            &batch,
            &SplitSpec {
                mode: SplitMode::Column { column: "city".to_owned() },
            },
        );
        prop_assert!(groups.is_ok());
        if let Ok(parts) = groups {
            let sum_rows: u64 = parts.iter().map(|(_, t)| t.total_rows()).sum();
            prop_assert_eq!(sum_rows, table.total_rows());
        }
    }

    #[test]
    fn split_by_chunk_size_conserves_total_row_count(
        count in 0usize..100,
        chunk in 1usize..25,
    ) {
        let cities: Vec<String> = (0..count).map(|i| format!("c{}", i % 5)).collect();
        let amounts: Vec<i64> = (0..count).map(|i| i as i64).collect();
        let (batch, table) = build_batch_and_table(&cities, &amounts);

        let groups = apply_split(
            &table,
            &batch,
            &SplitSpec {
                mode: SplitMode::ChunkRows { rows: chunk },
            },
        );
        prop_assert!(groups.is_ok());
        if let Ok(parts) = groups {
            let sum_rows: u64 = parts.iter().map(|(_, t)| t.total_rows()).sum();
            prop_assert_eq!(sum_rows, table.total_rows());
        }
    }

    #[test]
    fn deduplicate_is_idempotent(
        rows in prop::collection::vec(("[a-z]{1,2}", 0i64..20i64), 0..60)
    ) {
        let cities: Vec<String> = rows.iter().map(|(c, _)| c.clone()).collect();
        let amounts: Vec<i64> = rows.iter().map(|(_, a)| *a).collect();
        let (batch, _) = build_batch_and_table(&cities, &amounts);

        let keys = vec!["city".to_owned()];
        let once = apply_deduplicate(&batch, &keys);
        prop_assert!(once.is_ok());
        if let Ok(b1) = once {
            let twice = apply_deduplicate(&b1, &keys);
            prop_assert!(twice.is_ok());
            if let Ok(b2) = twice {
                prop_assert_eq!(b1.num_rows(), b2.num_rows());
                prop_assert!(b2.num_rows() <= batch.num_rows());
            }
        }
    }

    #[test]
    fn parser_handles_arbitrary_strings_without_panicking(raw in "\\PC{0,120}") {
        let _ = parse_command(&raw, CommandLang::En);
        let _ = parse_command(&raw, CommandLang::Id);
    }
}
